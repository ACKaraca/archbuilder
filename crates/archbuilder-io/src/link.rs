//! `archbuilder.link.add` and `reload`: reads a project file or an IFC file and keeps its
//! geometry in a link record ([`archbuilder_model::link`]); of a scan file ([`crate::cloud`]) the
//! record keeps the place and the bounds only. The read of the file needs the `file_read`
//! permission class.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use arc_base::math::Point3;
use arc_base::{Error, ObjectId, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Invocation, Invoker, Permission, Registry, Session, Surface,
};
use arc_doc::LoadOptions;
use arc_doc::graph::Evaluators;
use arc_doc::package::{Mode, Package};
use arc_doc::{Document, DocumentConfig, FieldPath, Object, Snapshot, Value};
use arc_mesh::TriMesh;
use archbuilder_model::coordinates::Coordinates;
use archbuilder_model::link::{
    SCAN, angle, frame, is_scan, mesh_value, placement, rotation, scan_mark, scan_shift,
};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, LINK, link as field};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cloud::{self, Extent};
use crate::error::codes;

/// The identifier of the command that places a link.
pub const LINK_ADD: &str = "archbuilder.link.add";
/// The identifier of the command that reads a link's file again.
pub const LINK_RELOAD: &str = "archbuilder.link.reload";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// Parameters of `archbuilder.link.add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddLink {
    /// The project file (`.archb`), IFC file or scan (LAS, LAZ, E57, PLY, PTS, XYZ) to link.
    pub path: String,
    /// The name; the file name when absent.
    #[serde(default)]
    pub name: Option<String>,
    /// Where the file's origin goes, `[x, y, z]` in meters. A scan in map coordinates goes where
    /// the project's survey point says, else beside the scans already linked, else with its middle on
    /// the origin, when absent.
    #[serde(default)]
    pub position: Option<[f64; 3]>,
    /// The turn about the vertical, in degrees counterclockwise.
    #[serde(default)]
    pub rotation: Option<f64>,
}

/// Parameters of `archbuilder.link.reload`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReloadLink {
    /// The link; the selected one, or the only one, when absent.
    #[serde(default)]
    pub link: Option<IdParam>,
    /// A new place of the file; the recorded one when absent.
    #[serde(default)]
    pub path: Option<String>,
}

/// What the link commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Linked {
    /// The link.
    pub link: IdParam,
    /// The triangles it holds; of a scan, those of its frame.
    pub triangles: usize,
    /// The points of the scan file; `None` for another file.
    pub points: Option<u64>,
    /// Whether the geometry differs from what the record held before.
    pub changed: bool,
    /// What became of the issues about the elements that follow the link, when it was read again.
    pub differences: Option<crate::issue::Tracked>,
}

/// The snapshot of an IFC file imported into a document of its own.
fn imported(bytes: Vec<u8>, file: String) -> Result<Snapshot> {
    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    const IMPORT: &str = "archbuilder.link.import_scratch";
    let mut registry = archbuilder_commands::registry()?;
    let bytes = Arc::new(bytes);
    registry.register(
        CommandSpec::new(
            IMPORT,
            "ab-cmd-link-add-label",
            "ab-cmd-link-add-description",
            move |ctx: &mut Context<'_>, _: Empty| {
                crate::import::import_bytes(ctx, &bytes, &file, false)
            },
        )
        .with_permissions([Permission::Read, Permission::Edit]),
    )?;
    let config = DocumentConfig {
        workers: 0,
        ..DocumentConfig::default()
    };
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types()?)),
        Arc::new(Evaluators::new()),
        config,
    )?;
    archbuilder_commands::install(&document);
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    for command in ["archbuilder.project.new", IMPORT] {
        Invoker::new(&registry).invoke(
            &document,
            &session,
            Invocation::new(command, serde_json::json!({})),
        )?;
    }
    Ok(document.snapshot())
}

/// What a link keeps of a file.
struct Content {
    kind: &'static str,
    hash: String,
    mesh: TriMesh,
    /// What a scan spans.
    scan: Option<Extent>,
}

/// Whether the file name `path` is that of a scan.
fn scan_extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    cloud::EXTENSIONS
        .contains(&extension.as_str())
        .then_some(extension)
}

/// The place and bounds of the scan at `path`, from its header when that states them.
fn read_scan(ctx: &Context<'_>, path: &Path, extension: &str) -> Result<Content> {
    let extent = match cloud::header(ctx.open_read(path)?, extension)? {
        Some(extent) => extent,
        None => {
            // Only the bounds are wanted here, so next to no points are kept.
            let mut check = || ctx.checkpoint();
            cloud::read(ctx.open_read(path)?, extension, None, 2, &mut check)?.extent
        }
    };
    let mesh = frame(extent.low, extent.high).ok_or_else(|| Error::new(codes::SCAN_UNREADABLE))?;
    if let Ok(mut read) = READ.lock() {
        read.insert(path.to_string_lossy().into_owned());
    }
    Ok(Content {
        kind: SCAN,
        hash: scan_mark(extent.count, extent.shift),
        mesh,
        scan: Some(extent),
    })
}

/// Where the origin of the scan `extent` goes: position in meters and turn in radians.
fn scan_place(ctx: &Context<'_>, extent: &Extent) -> ([f64; 3], f64) {
    let zero = ([0.0; 3], 0.0);
    let far = types::COORDINATE_RANGE.1;
    let near = |p: &[f64; 3]| p.iter().all(|v| v.abs() < far);
    let shift = extent.shift;
    // A scan near zero is in the project's own coordinates.
    if shift == [0.0; 2] {
        return zero;
    }
    let project = Coordinates::of(ctx.snapshot());
    if let Some(at) = project.internal_of([shift[0], shift[1], 0.0]).filter(near) {
        return (at, project.true_north);
    }
    let beside = spatial::objects(ctx.snapshot(), LINK)
        .iter()
        .filter(|o| is_scan(&o.values))
        .find_map(|o| {
            let from = scan_shift(&o.values).filter(|s| *s != [0.0; 2])?;
            let p = placement(&o.values).transform_point(&Point3::new(
                shift[0] - from[0],
                shift[1] - from[1],
                0.0,
            ));
            Some([p.x, p.y, p.z])
                .filter(near)
                .map(|at| (at, rotation(&o.values)))
        });
    // The first one in a project without map coordinates: its middle on the origin.
    let middle = |i: usize| -(extent.low[i] + extent.high[i]) / 2.0;
    beside.unwrap_or(([middle(0), middle(1), -extent.low[2]], 0.0))
}

/// The model in the file at `path` and whether it is an IFC file; `None` for a scan.
pub(crate) fn content(ctx: &Context<'_>, path: &str) -> Result<Option<(Snapshot, bool)>> {
    let path = Path::new(path);
    if scan_extension(path).is_some() {
        return Ok(None);
    }
    let handle = ctx.open_read(path)?;
    let limit = ctx.limits().input_bytes;
    let mut bytes = Vec::new();
    handle
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(Error::new(codes::LINK_UNREADABLE));
    }
    let is_ifc = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ifc"));
    let limits = *ctx.limits();
    let snapshot = if is_ifc {
        imported(bytes, "link.ifc".to_owned())?
    } else {
        let unreadable = |e| Error::new(codes::LINK_UNREADABLE).with_source(e);
        Package::open(path, Mode::ReadOnly, &limits)
            .and_then(|p| {
                p.load(
                    Arc::clone(ctx.snapshot().registry()),
                    &LoadOptions {
                        limits,
                        ..LoadOptions::default()
                    },
                )
            })
            .map_err(unreadable)?
            .snapshot
    };
    // The project record tells a model from another one: a copy carries the same one.
    let project = |s: &Snapshot| spatial::project(s).map(|p| p.id);
    if !is_ifc && project(&snapshot) == project(ctx.snapshot()) {
        return Err(Error::new(codes::LINK_SELF));
    }
    Ok(Some((snapshot, is_ifc)))
}

/// What a link keeps of the file at `path`, and the model in it.
fn read(ctx: &Context<'_>, path: &str) -> Result<(Content, Option<(Snapshot, bool)>)> {
    let Some((snapshot, is_ifc)) = content(ctx, path)? else {
        let path = Path::new(path);
        let extension = scan_extension(path).unwrap_or_default();
        return Ok((read_scan(ctx, path, &extension)?, None));
    };
    let limits = *ctx.limits();
    let mesh = crate::mesh::model_mesh(&snapshot, &limits)?;
    if mesh.triangle_count() == 0 {
        return Err(Error::new(codes::LINK_EMPTY));
    }
    // FNV-1a over the mesh as stored: the same file content gives the same hash.
    let Some(Value::Geometry(stored)) = mesh_value(&mesh) else {
        return Err(Error::new(codes::LINK_UNREADABLE));
    };
    let hash = stored.0.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    });
    let content = Content {
        kind: if is_ifc { "ifc" } else { "archb" },
        hash: format!("{hash:016x}"),
        mesh,
        scan: None,
    };
    Ok((content, Some((snapshot, is_ifc))))
}

/// The record of `key` that is `given`, else the selected one, else the only one.
#[must_use]
pub fn named(
    snapshot: &Snapshot,
    key: &str,
    selection: &[ObjectId],
    given: Option<ObjectId>,
) -> Option<Arc<Object>> {
    let is = |id: &ObjectId| spatial::type_of(snapshot, *id).as_deref() == Some(key);
    match given.or_else(|| selection.iter().copied().find(is)) {
        Some(id) => spatial::get(snapshot, id).filter(|_| is(&id)),
        None => {
            let mut all = spatial::objects(snapshot, key);
            all.pop().filter(|_| all.is_empty())
        }
    }
}

/// The scans the commands read in this session.
static READ: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Whether a link command read the scan at `path` in this session, so the user named it.
#[must_use]
pub fn was_read(path: &str) -> bool {
    READ.lock().is_ok_and(|read| read.contains(path))
}

/// The name `given`, else the name of the file `path`, numbered when another record of `key` already
/// has it. The name is the first field of both kinds of file records.
pub(crate) fn name_for(ctx: &Context<'_>, key: &str, given: Option<String>, path: &str) -> String {
    given
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            let stem = Path::new(path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let taken: Vec<String> = spatial::objects(ctx.snapshot(), key)
                .iter()
                .filter_map(|o| types::text(&o.values, field::NAME).map(str::to_lowercase))
                .collect();
            let mut name = stem.clone();
            let mut n = 2;
            while taken.contains(&name.to_lowercase()) {
                name = format!("{stem} {n}");
                n += 1;
            }
            name
        })
}

fn add(ctx: &mut Context<'_>, p: AddLink) -> Result<Linked> {
    ctx.checkpoint()?;
    let given = p.position.unwrap_or_default().into_iter().chain(p.rotation);
    if !given.into_iter().all(f64::is_finite) {
        return Err(Error::new(codes::LINK_UNREADABLE));
    }
    let (content, _) = read(ctx, &p.path)?;
    let (at, turn) = match &content.scan {
        Some(extent) => scan_place(ctx, extent),
        None => ([0.0; 3], 0.0),
    };
    let [x, y, z] = p.position.unwrap_or(at);
    let turn = p.rotation.map_or(turn, f64::to_radians);
    let name = name_for(ctx, LINK, p.name, &p.path);
    let mut values = vec![None; field::PINNED + 1];
    values[field::NAME] = Some(Value::String(name));
    values[field::PATH] = Some(Value::String(p.path));
    values[field::KIND] = Some(Value::String(content.kind.to_owned()));
    values[field::HASH] = Some(Value::String(content.hash));
    values[field::X] = Some(types::length(x));
    values[field::Y] = Some(types::length(y));
    values[field::Z] = Some(types::length(z));
    values[field::ROTATION] = Some(angle(turn));
    values[field::MESH] = mesh_value(&content.mesh);
    let site = spatial::site(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let id: ObjectId = archbuilder_commands::structure::create_record(ctx, LINK, site.id, values)?;
    ctx.set_selection_after(vec![id]);
    Ok(Linked {
        link: IdParam(id),
        triangles: content.mesh.triangle_count(),
        points: content.scan.map(|s| s.count),
        changed: true,
        differences: None,
    })
}

fn reload(ctx: &mut Context<'_>, p: ReloadLink) -> Result<Linked> {
    ctx.checkpoint()?;
    let given = p.link.map(|id| id.0);
    let object = named(ctx.snapshot(), LINK, ctx.selection(), given)
        .ok_or_else(|| Error::new(codes::LINK_NONE))?;
    let id = object.id;
    let recorded = types::text(&object.values, field::PATH)
        .unwrap_or_default()
        .to_owned();
    let path = p.path.unwrap_or_else(|| recorded.clone());
    let (content, model) = read(ctx, &path)?;
    let changed = types::text(&object.values, field::HASH) != Some(content.hash.as_str())
        || (content.scan.is_some()
            && object.values.get(field::MESH) != Some(&mesh_value(&content.mesh)));
    let txn = ctx.txn()?;
    if path != recorded {
        txn.modify(id, FieldPath::new("path"), Some(Value::String(path)))?;
        txn.modify(
            id,
            FieldPath::new("kind"),
            Some(Value::String(content.kind.to_owned())),
        )?;
    }
    if changed {
        txn.modify(
            id,
            FieldPath::new("hash"),
            Some(Value::String(content.hash)),
        )?;
        txn.modify(id, FieldPath::new("mesh"), mesh_value(&content.mesh))?;
    }
    // Lines and storeys have no body, so they may have moved in a file whose mesh is the same.
    let differences = match model {
        Some((snapshot, ifc)) if crate::follow::is_followed(&object.values) => {
            let source = crate::follow::Source::of(&snapshot, ifc, &object.values);
            Some(crate::follow::compare(ctx, id, &source)?)
        }
        _ => None,
    };
    Ok(Linked {
        link: IdParam(id),
        triangles: content.mesh.triangle_count(),
        points: content.scan.map(|s| s.count),
        changed,
        differences,
    })
}

/// Registers the link commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let permissions = [Permission::Read, Permission::Edit, Permission::FileRead];
    registry.register(
        CommandSpec::new(
            LINK_ADD,
            Msg {
                message_id: "ab-cmd-link-add-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-link-add-description",
            }
            .message_id,
            add,
        )
        .with_permissions(permissions),
    )?;
    registry.register(
        CommandSpec::new(
            LINK_RELOAD,
            Msg {
                message_id: "ab-cmd-link-reload-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-link-reload-description",
            }
            .message_id,
            reload,
        )
        .with_permissions(permissions),
    )
}
