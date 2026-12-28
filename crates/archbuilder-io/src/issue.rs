//! Coordination issues (`archbuilder.issue`): a title, a note, a status, the elements and the
//! place. Made by hand or from a clash check, exchanged with other tools as BCF 2.1 (read: 2.1 and
//! 3.0). Elements are named in the file by their IFC `GlobalId`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

use arc_base::id::Identifier;
use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use arc_io_common::ReadOptions;
use arc_io_common::xml::{Event, XmlReader};
use arc_io_common::zip::{Method, ZipArchive, write_archive};
use arc_io_ifc::write::global_id;
use archbuilder_commands::export_file;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ISSUE, issue as field};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::clash::{CheckParams, check};
use crate::error::codes;

/// Creates an issue.
pub const ISSUE_CREATE: &str = "archbuilder.issue.create";
/// Changes an issue's title, note or status.
pub const ISSUE_SET: &str = "archbuilder.issue.set";
/// Deletes an issue.
pub const ISSUE_DELETE: &str = "archbuilder.issue.delete";
/// Records an issue for each clash that has none yet.
pub const ISSUE_FROM_CLASHES: &str = "archbuilder.issue.from_clashes";
/// The identifier of the command that makes issues of what is in the way of a wheelchair.
pub const ISSUE_FROM_ACCESS: &str = "archbuilder.issue.from_access";
/// Records an issue for each information requirement the model fails.
pub const ISSUE_FROM_IDS: &str = "archbuilder.issue.from_ids";
/// Records what differs from another saved model as issues, one each for added, changed and
/// removed objects.
pub const ISSUE_FROM_COMPARE: &str = "archbuilder.issue.from_compare";
/// Writes the issues as a BCF file.
pub const EXPORT_BCF: &str = "archbuilder.file.export_bcf";
/// Reads a BCF file into issues.
pub const IMPORT_BCF: &str = "archbuilder.file.import_bcf";
/// The longest title.
const MAX_TITLE: usize = 200;
/// The longest note.
const MAX_NOTE: usize = 4000;
/// The most elements one issue names.
const MAX_ELEMENTS: usize = 100;

/// A message of the catalog, named by identifier.
pub(crate) struct Msg {
    pub(crate) message_id: &'static str,
}

/// Parameters of `archbuilder.issue.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateIssue {
    /// The title.
    pub title: String,
    /// The note.
    #[serde(default)]
    pub note: Option<String>,
    /// The elements it is about; the selection when absent.
    #[serde(default)]
    pub elements: Option<Vec<IdParam>>,
    /// The place, `[x, y, z]` in meters.
    #[serde(default)]
    pub point: Option<[f64; 3]>,
}

/// Parameters of `archbuilder.issue.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetIssue {
    /// The issue.
    pub issue: IdParam,
    /// The new title.
    #[serde(default)]
    pub title: Option<String>,
    /// The new note.
    #[serde(default)]
    pub note: Option<String>,
    /// `open` or `closed`.
    #[serde(default)]
    pub status: Option<String>,
}

/// Parameters naming one issue.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueRef {
    /// The issue.
    pub issue: IdParam,
}

/// The issues a command made or changed.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Issued {
    /// The issues.
    pub issues: Vec<IdParam>,
}

/// Parameters of the BCF commands.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BcfFile {
    /// The `.bcf` or `.bcfzip` file.
    pub path: String,
}

/// What an issue says, as it is recorded.
#[derive(Debug, Default, Clone)]
struct Record {
    title: String,
    note: String,
    status: String,
    elements: Vec<ObjectId>,
    point: Option<[f64; 3]>,
    guid: Option<String>,
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn create_record(ctx: &mut Context<'_>, r: &Record) -> Result<ObjectId> {
    if r.title.is_empty() || r.point.is_some_and(|p| !p.iter().all(|v| v.abs() < 1e6)) {
        return Err(Error::new(codes::ISSUE_INVALID));
    }
    let ids: Vec<String> = r
        .elements
        .iter()
        .take(MAX_ELEMENTS)
        .map(ToString::to_string)
        .collect();
    let mut values = vec![None; field::GUID + 1];
    values[field::NAME] = Some(Value::String(r.title.clone()));
    values[field::NOTE] = Some(Value::String(r.note.clone()));
    values[field::STATUS] = Some(Value::String(r.status.clone()));
    values[field::ELEMENTS] = Some(Value::String(ids.join(" ")));
    let [x, y, z] = r
        .point
        .map_or([const { None }; 3], |p| p.map(|v| Some(types::length(v))));
    values[field::X] = x;
    values[field::Y] = y;
    values[field::Z] = z;
    values[field::GUID] = r.guid.clone().map(Value::String);
    let project = spatial::project(ctx.snapshot())
        .ok_or_else(|| Error::new(codes::NO_STRUCTURE))?
        .id;
    archbuilder_commands::structure::create_record(ctx, ISSUE, project, values)
}

/// The elements an issue record names.
#[must_use]
pub fn elements_of(values: &[Option<Value>]) -> Vec<ObjectId> {
    types::text(values, field::ELEMENTS)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect()
}

fn record_of(values: &[Option<Value>]) -> Record {
    let text = |at| types::text(values, at).unwrap_or_default().to_owned();
    let point = [field::X, field::Y, field::Z].map(|at| types::meters(values, at));
    Record {
        title: text(field::NAME),
        note: text(field::NOTE),
        status: text(field::STATUS),
        elements: elements_of(values),
        point: match point {
            [Some(x), Some(y), Some(z)] => Some([x, y, z]),
            _ => None,
        },
        guid: types::text(values, field::GUID).map(str::to_owned),
    }
}

fn issue_id(snapshot: &Snapshot, id: ObjectId) -> Result<ObjectId> {
    (spatial::type_of(snapshot, id).as_deref() == Some(ISSUE))
        .then_some(id)
        .ok_or_else(|| Error::new(codes::ISSUE_INVALID))
}

fn create(ctx: &mut Context<'_>, p: CreateIssue) -> Result<Issued> {
    ctx.checkpoint()?;
    let elements = p.elements.map_or_else(
        || ctx.selection().to_vec(),
        |l| l.into_iter().map(|i| i.0).collect(),
    );
    let id = create_record(
        ctx,
        &Record {
            title: clip(&p.title, MAX_TITLE),
            note: clip(p.note.as_deref().unwrap_or_default(), MAX_NOTE),
            status: "open".to_owned(),
            elements,
            point: p.point,
            guid: None,
        },
    )?;
    Ok(Issued {
        issues: vec![IdParam(id)],
    })
}

fn modify_text(ctx: &mut Context<'_>, id: ObjectId, name: &str, value: String) -> Result<()> {
    ctx.txn()?
        .modify(id, FieldPath::new(name), Some(Value::String(value)))
}

fn set(ctx: &mut Context<'_>, p: SetIssue) -> Result<Issued> {
    ctx.checkpoint()?;
    let id = issue_id(ctx.snapshot(), p.issue.0)?;
    if let Some(title) = p.title {
        let title = clip(&title, MAX_TITLE);
        if title.is_empty() {
            return Err(Error::new(codes::ISSUE_INVALID));
        }
        modify_text(ctx, id, "name", title)?;
    }
    if let Some(note) = p.note {
        modify_text(ctx, id, "note", clip(&note, MAX_NOTE))?;
    }
    if let Some(status) = p.status {
        if status != "open" && status != "closed" {
            return Err(Error::new(codes::ISSUE_INVALID));
        }
        modify_text(ctx, id, "status", status)?;
    }
    Ok(Issued {
        issues: vec![IdParam(id)],
    })
}

fn delete(ctx: &mut Context<'_>, p: IssueRef) -> Result<Issued> {
    ctx.checkpoint()?;
    let id = issue_id(ctx.snapshot(), p.issue.0)?;
    ctx.txn()?.delete(id)?;
    Ok(Issued {
        issues: vec![IdParam(id)],
    })
}

fn name_of(snapshot: &Snapshot, id: ObjectId, kind: &str) -> String {
    spatial::get(snapshot, id)
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| kind.to_owned())
}

fn from_clashes(ctx: &mut Context<'_>, p: CheckParams) -> Result<Issued> {
    ctx.checkpoint()?;
    let found = check(ctx, ctx.snapshot(), &p)?;
    let mut known: BTreeSet<Vec<ObjectId>> = spatial::objects(ctx.snapshot(), ISSUE)
        .iter()
        .map(|o| {
            let mut ids = elements_of(&o.values);
            ids.sort_unstable();
            ids
        })
        .collect();
    let mut made = Vec::new();
    for clash in found.clashes {
        let mut ids = vec![clash.a.0, clash.b.0];
        ids.sort_unstable();
        if !known.insert(ids.clone()) {
            continue;
        }
        let title = format!(
            "{} \u{d7} {}",
            name_of(ctx.snapshot(), clash.a.0, &clash.kinds[0]),
            name_of(ctx.snapshot(), clash.b.0, &clash.kinds[1]),
        );
        let record = Record {
            title: clip(&title, MAX_TITLE),
            note: String::new(),
            status: "open".to_owned(),
            elements: ids,
            point: Some(clash.point),
            guid: None,
        };
        made.push(IdParam(create_record(ctx, &record)?));
    }
    Ok(Issued { issues: made })
}

/// Parameters of `archbuilder.issue.from_access`, in meters; the usual values when absent
/// ([`archbuilder_model::travel::Rules`]).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccessParams {
    /// The least width of a door; 0.9.
    #[serde(default)]
    pub door: Option<f64>,
    /// The least clear width of the way to a room; 0.9.
    #[serde(default)]
    pub way: Option<f64>,
    /// The turning circle in a bathroom, a WC and a hall; 1.5.
    #[serde(default)]
    pub turning: Option<f64>,
    /// The steepest ramp, rise over run; 0.08.
    #[serde(default)]
    pub slope: Option<f64>,
}

fn from_access(ctx: &mut Context<'_>, p: AccessParams) -> Result<Issued> {
    use archbuilder_model::travel::{Barrier, Rules, barriers};
    ctx.checkpoint()?;
    let usual = Rules::default();
    let given = |value: Option<f64>, usual: f64, most: f64| match value {
        None => Ok(usual),
        Some(v) if v > 0.0 && v <= most => Ok(v),
        Some(_) => Err(Error::new(arc_command::error::codes::PARAMS_INVALID)),
    };
    let rules = Rules {
        door: given(p.door, usual.door, 3.0)?,
        way: given(p.way, usual.way, 3.0)?,
        turning: given(p.turning, usual.turning, 3.0)?,
        slope: given(p.slope, usual.slope, 1.0)?,
        ..usual
    };
    let language = spatial::language(ctx.snapshot()).unwrap_or("en-US");
    let known: BTreeSet<(String, Vec<ObjectId>)> = spatial::objects(ctx.snapshot(), ISSUE)
        .iter()
        .filter_map(|o| {
            let name = types::text(&o.values, field::NAME)?;
            Some((name.to_owned(), elements_of(&o.values)))
        })
        .collect();
    let mut made = Vec::new();
    for found in barriers(ctx.snapshot(), &rules) {
        let title = format!(
            "{} ({})",
            archbuilder_model::defaults::barrier(language, found.barrier),
            found.name
        );
        let title = clip(&title, MAX_TITLE);
        if known.contains(&(title.clone(), vec![found.object])) {
            continue;
        }
        let say = |v: f64| match found.barrier {
            Barrier::Slope => format!("{:.1} %", v * 100.0),
            _ => format!("{v:.2} m"),
        };
        let sign = if found.barrier == Barrier::Slope {
            '>'
        } else {
            '<'
        };
        let note = match found.value {
            Some(value) => format!("{} {sign} {}", say(value), say(found.asked)),
            None => say(found.asked),
        };
        let record = Record {
            title,
            note,
            status: "open".to_owned(),
            elements: vec![found.object],
            point: Some(found.at),
            guid: None,
        };
        made.push(IdParam(create_record(ctx, &record)?));
    }
    Ok(Issued { issues: made })
}

fn from_ids(ctx: &mut Context<'_>, p: BcfFile) -> Result<Issued> {
    ctx.checkpoint()?;
    let failed = crate::ids::failures(ctx, p.path)?;
    let known: BTreeSet<String> = spatial::objects(ctx.snapshot(), ISSUE)
        .iter()
        .filter(|o| types::text(&o.values, field::STATUS) == Some("open"))
        .filter_map(|o| types::text(&o.values, field::NAME).map(str::to_owned))
        .collect();
    let mut made = Vec::new();
    for (name, note, elements) in failed {
        let title = clip(&format!("IDS: {name}"), MAX_TITLE);
        if known.contains(&title) {
            continue;
        }
        let record = Record {
            title,
            note: clip(&note, MAX_NOTE),
            status: "open".to_owned(),
            elements,
            point: None,
            guid: None,
        };
        made.push(IdParam(create_record(ctx, &record)?));
    }
    Ok(Issued { issues: made })
}

fn from_compare(ctx: &mut Context<'_>, p: BcfFile) -> Result<Issued> {
    ctx.checkpoint()?;
    let found = crate::compare::compare(ctx, &p.path)?;
    let file = std::path::Path::new(&p.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut made = Vec::new();
    for (what, list, here) in [
        ("+", &found.added, true),
        ("~", &found.changed, true),
        ("-", &found.removed, false),
    ] {
        if list.is_empty() {
            continue;
        }
        // The note names each object; a removed one has nothing left to point at.
        let note = list
            .iter()
            .map(|d| format!("{} {} {}", d.kind, d.name, d.fields.join(", ")))
            .collect::<Vec<_>>()
            .join("\n");
        let elements = list
            .iter()
            .filter(|d| here && types::is_element(&d.kind))
            .take(MAX_ELEMENTS)
            .map(|d| d.element.0)
            .collect();
        let record = Record {
            title: clip(&format!("{what}{} {file}", list.len()), MAX_TITLE),
            note: clip(&note, MAX_NOTE),
            status: "open".to_owned(),
            elements,
            point: None,
            guid: None,
        };
        made.push(IdParam(create_record(ctx, &record)?));
    }
    Ok(Issued { issues: made })
}

pub(crate) fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            other => other.to_string(),
        })
        .collect()
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

fn xyz(tag: &str, p: [f64; 3]) -> String {
    format!(
        "<{tag}><X>{}</X><Y>{}</Y><Z>{}</Z></{tag}>",
        p[0], p[1], p[2]
    )
}

/// The camera looks at the issue's place from this offset.
const EYE: [f64; 3] = [5.0, -5.0, 5.0];

fn viewpoint(guid: &str, r: &Record) -> String {
    let parts: String = r
        .elements
        .iter()
        .map(|id| format!("<Component IfcGuid=\"{}\"/>", global_id(id.as_u128())))
        .collect();
    let selection = if parts.is_empty() {
        String::new()
    } else {
        format!("<Selection>{parts}</Selection>")
    };
    let camera = r.point.map_or_else(String::new, |p| {
        let eye = [p[0] + EYE[0], p[1] + EYE[1], p[2] + EYE[2]];
        let k = 1.0 / 3.0_f64.sqrt();
        let up = 1.0 / 6.0_f64.sqrt();
        format!(
            "<PerspectiveCamera>{}{}{}<FieldOfView>60</FieldOfView></PerspectiveCamera>",
            xyz("CameraViewPoint", eye),
            xyz("CameraDirection", [-k, k, -k]),
            xyz("CameraUpVector", [-up, up, 2.0 * up]),
        )
    });
    format!(
        "{HEAD}<VisualizationInfo Guid=\"{guid}\"><Components>{selection}<Visibility DefaultVisibility=\"true\"/></Components>{camera}</VisualizationInfo>\n"
    )
}

fn markup(guid: &str, r: &Record, date: &str) -> String {
    let status = if r.status == "closed" {
        "Closed"
    } else {
        "Open"
    };
    let note = if r.note.is_empty() {
        String::new()
    } else {
        format!("<Description>{}</Description>", escape(&r.note))
    };
    format!(
        "{HEAD}<Markup><Topic Guid=\"{guid}\" TopicStatus=\"{status}\"><Title>{}</Title><CreationDate>{date}</CreationDate><CreationAuthor>ArchBuilder</CreationAuthor>{note}</Topic><Viewpoints Guid=\"{guid}\"><Viewpoint>viewpoint.bcfv</Viewpoint></Viewpoints></Markup>\n",
        escape(&r.title)
    )
}

fn export_bcf(ctx: &mut Context<'_>, p: BcfFile) -> Result<Issued> {
    ctx.checkpoint()?;
    let date = crate::time::iso8601(ctx.now_unix_millis());
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        "bcf.version".to_owned(),
        format!("{HEAD}<Version VersionId=\"2.1\"/>\n").into_bytes(),
    )];
    let mut issues = Vec::new();
    for object in spatial::objects(ctx.snapshot(), ISSUE) {
        let r = record_of(&object.values);
        // The guid names a folder of the archive, so only a plain one is kept.
        let guid = r
            .guid
            .clone()
            .filter(|g| plain_guid(g))
            .unwrap_or_else(|| object.id.to_string());
        files.push((
            format!("{guid}/markup.bcf"),
            markup(&guid, &r, &date).into_bytes(),
        ));
        files.push((
            format!("{guid}/viewpoint.bcfv"),
            viewpoint(&guid, &r).into_bytes(),
        ));
        issues.push(IdParam(object.id));
    }
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let bytes = write_archive(&entries, Method::Deflate)?;
    export_file::write(ctx, Path::new(&p.path), &bytes)?;
    Ok(Issued { issues })
}

fn plain_guid(g: &str) -> bool {
    !g.is_empty() && g.len() <= 64 && g.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// One element of an XML file: the names from the root to it, its attributes and its own text.
pub(crate) struct Node {
    pub(crate) path: Vec<String>,
    attributes: Vec<(String, String)>,
    text: String,
}

pub(crate) fn nodes(data: &[u8], options: &ReadOptions) -> Result<Vec<Node>> {
    let mut reader = XmlReader::new(data, options)?;
    let mut open: Vec<usize> = Vec::new();
    let mut out: Vec<Node> = Vec::new();
    while let Some(event) = reader.next_event()? {
        match event {
            Event::Start(e) => {
                let mut path = open
                    .last()
                    .and_then(|i| out.get(*i))
                    .map_or_else(Vec::new, |n| n.path.clone());
                path.push(e.name);
                open.push(out.len());
                out.push(Node {
                    path,
                    attributes: e
                        .attributes
                        .into_iter()
                        .map(|a| (a.name, a.value))
                        .collect(),
                    text: String::new(),
                });
            }
            Event::End(_) => {
                open.pop();
            }
            Event::Text(t) => {
                if let Some(n) = open.last().and_then(|i| out.get_mut(*i)) {
                    n.text.push_str(&t);
                }
            }
        }
    }
    Ok(out)
}

fn ends(node: &Node, tail: &[&str]) -> bool {
    node.path.len() >= tail.len()
        && node.path[node.path.len() - tail.len()..]
            .iter()
            .zip(tail)
            .all(|(a, b)| a == b)
}

pub(crate) fn attribute<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    node.attributes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// The topics of a BCF archive.
fn read_topics(
    bytes: &[u8],
    known: &BTreeMap<String, ObjectId>,
    options: &ReadOptions,
) -> Result<Vec<Record>> {
    let mut archive = ZipArchive::open(bytes, options)?;
    let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let Some(folder) = name.strip_suffix("markup.bcf") else {
            continue;
        };
        let mut r = Record {
            status: "open".to_owned(),
            ..Record::default()
        };
        for n in nodes(&archive.read_entry(i)?, options)? {
            if ends(&n, &["Markup", "Topic"]) {
                r.guid = attribute(&n, "Guid")
                    .filter(|g| plain_guid(g))
                    .map(str::to_owned);
                if attribute(&n, "TopicStatus").is_some_and(|s| s.eq_ignore_ascii_case("closed")) {
                    r.status = "closed".to_owned();
                }
            } else if ends(&n, &["Topic", "Title"]) {
                r.title = clip(&n.text, MAX_TITLE);
            } else if ends(&n, &["Topic", "Description"]) {
                r.note = clip(&n.text, MAX_NOTE);
            }
        }
        for (k, other) in names.iter().enumerate() {
            if !(other.starts_with(folder) && other.ends_with(".bcfv")) {
                continue;
            }
            let found = nodes(&archive.read_entry(k)?, options)?;
            for n in &found {
                if ends(n, &["Selection", "Component"])
                    && let Some(id) = attribute(n, "IfcGuid").and_then(|g| known.get(g))
                    && !r.elements.contains(id)
                {
                    r.elements.push(*id);
                }
            }
            let camera = |part: &str| {
                let read = |axis: &str| {
                    found
                        .iter()
                        .find(|n| ends(n, &[part, axis]))
                        .and_then(|n| n.text.trim().parse::<f64>().ok())
                        .filter(|v| v.is_finite())
                };
                Some([read("X")?, read("Y")?, read("Z")?])
            };
            if let (None, Some(eye), Some(dir)) = (
                r.point,
                camera("CameraViewPoint"),
                camera("CameraDirection"),
            ) {
                let reach = EYE.iter().map(|v| v * v).sum::<f64>().sqrt();
                r.point = Some([0, 1, 2].map(|a| eye[a] + dir[a] * reach));
            }
        }
        if !r.title.is_empty() {
            out.push(r);
        }
    }
    Ok(out)
}

fn import_bcf(ctx: &mut Context<'_>, p: BcfFile) -> Result<Issued> {
    ctx.checkpoint()?;
    let handle = ctx.open_read(Path::new(&p.path))?;
    let limit = ctx.limits().input_bytes;
    let mut bytes = Vec::new();
    handle
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let options = ReadOptions {
        limits: *ctx.limits(),
        cancel: arc_base::Cancel::new(),
    };
    let snapshot = ctx.snapshot().clone();
    let known: BTreeMap<String, ObjectId> = types::ELEMENTS
        .iter()
        .flat_map(|k| spatial::objects(&snapshot, k))
        .map(|o| (global_id(o.id.as_u128()), o.id))
        .collect();
    let topics = read_topics(&bytes, &known, &options)
        .map_err(|e| Error::new(codes::BCF_UNREADABLE).with_source(e))?;
    // A topic already recorded is updated, so importing a file twice adds nothing.
    let recorded: BTreeMap<String, ObjectId> = spatial::objects(&snapshot, ISSUE)
        .iter()
        .map(|o| {
            let guid =
                types::text(&o.values, field::GUID).map_or_else(|| o.id.to_string(), str::to_owned);
            (guid, o.id)
        })
        .collect();
    let mut issues = Vec::new();
    for r in topics {
        let id = match r.guid.as_ref().and_then(|g| recorded.get(g)) {
            Some(&id) => {
                modify_text(ctx, id, "name", r.title.clone())?;
                modify_text(ctx, id, "note", r.note.clone())?;
                modify_text(ctx, id, "status", r.status.clone())?;
                id
            }
            None => create_record(ctx, &r)?,
        };
        issues.push(IdParam(id));
    }
    Ok(Issued { issues })
}

/// Registers the issue and BCF commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
#[allow(clippy::too_many_lines, reason = "one registration per command")]
pub fn register(registry: &mut Registry) -> Result<()> {
    let edit = [Permission::Read, Permission::Edit];
    registry.register(
        CommandSpec::new(
            ISSUE_CREATE,
            Msg {
                message_id: "ab-cmd-issue-create-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-create-description",
            }
            .message_id,
            create,
        )
        .with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(
            ISSUE_SET,
            Msg {
                message_id: "ab-cmd-issue-set-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-set-description",
            }
            .message_id,
            set,
        )
        .with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(
            ISSUE_DELETE,
            Msg {
                message_id: "ab-cmd-issue-delete-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-delete-description",
            }
            .message_id,
            delete,
        )
        .with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(
            ISSUE_FROM_CLASHES,
            Msg {
                message_id: "ab-cmd-issue-from-clashes-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-from-clashes-description",
            }
            .message_id,
            from_clashes,
        )
        .with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(
            ISSUE_FROM_ACCESS,
            Msg {
                message_id: "ab-cmd-issue-from-access-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-from-access-description",
            }
            .message_id,
            from_access,
        )
        .with_permissions(edit),
    )?;
    registry.register(
        CommandSpec::new(
            ISSUE_FROM_IDS,
            Msg {
                message_id: "ab-cmd-issue-from-ids-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-from-ids-description",
            }
            .message_id,
            from_ids,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(
        CommandSpec::new(
            ISSUE_FROM_COMPARE,
            Msg {
                message_id: "ab-cmd-issue-from-compare-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-issue-from-compare-description",
            }
            .message_id,
            from_compare,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(
        CommandSpec::new(
            EXPORT_BCF,
            Msg {
                message_id: "ab-cmd-export-bcf-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-export-bcf-description",
            }
            .message_id,
            export_bcf,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            IMPORT_BCF,
            Msg {
                message_id: "ab-cmd-import-bcf-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-import-bcf-description",
            }
            .message_id,
            import_bcf,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )
}
