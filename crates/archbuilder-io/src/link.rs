//! `archbuilder.link.add` and `reload`: reads a project file or an IFC file and keeps its
//! geometry in a link record ([`archbuilder_model::link`]). The read of the file needs the
//! `file_read` permission class.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Invocation, Invoker, Permission, Registry, Session, Surface,
};
use arc_doc::LoadOptions;
use arc_doc::graph::Evaluators;
use arc_doc::package::{Mode, Package};
use arc_doc::{Document, DocumentConfig, FieldPath, Snapshot, Value};
use arc_mesh::TriMesh;
use archbuilder_model::link::{angle, mesh_value};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, LINK, link as field};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    /// The project file (`.archb`) or IFC file to link.
    pub path: String,
    /// The name; the file name when absent.
    #[serde(default)]
    pub name: Option<String>,
    /// Where the file's origin goes, `[x, y, z]` in meters.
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
    /// The link.
    pub link: IdParam,
    /// A new place of the file; the recorded one when absent.
    #[serde(default)]
    pub path: Option<String>,
}

/// What the link commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Linked {
    /// The link.
    pub link: IdParam,
    /// The triangles it holds.
    pub triangles: usize,
    /// Whether the geometry differs from what the record held before.
    pub changed: bool,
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

/// The kind, content hash and mesh of the file at `path`.
fn read(ctx: &Context<'_>, path: &str) -> Result<(&'static str, String, TriMesh)> {
    let path = Path::new(path);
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
    Ok((
        if is_ifc { "ifc" } else { "archb" },
        format!("{hash:016x}"),
        mesh,
    ))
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
    let [x, y, z] = p.position.unwrap_or_default();
    let turn = p.rotation.unwrap_or(0.0).to_radians();
    if ![x, y, z, turn].iter().all(|v| v.is_finite()) {
        return Err(Error::new(codes::LINK_UNREADABLE));
    }
    let (kind, hash, mesh) = read(ctx, &p.path)?;
    let name = name_for(ctx, LINK, p.name, &p.path);
    let mut values = vec![None; field::PINNED + 1];
    values[field::NAME] = Some(Value::String(name));
    values[field::PATH] = Some(Value::String(p.path));
    values[field::KIND] = Some(Value::String(kind.to_owned()));
    values[field::HASH] = Some(Value::String(hash));
    values[field::X] = Some(types::length(x));
    values[field::Y] = Some(types::length(y));
    values[field::Z] = Some(types::length(z));
    values[field::ROTATION] = Some(angle(turn));
    values[field::MESH] = mesh_value(&mesh);
    let site = spatial::site(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let id: ObjectId = archbuilder_commands::structure::create_record(ctx, LINK, site.id, values)?;
    ctx.set_selection_after(vec![id]);
    Ok(Linked {
        link: IdParam(id),
        triangles: mesh.triangle_count(),
        changed: true,
    })
}

fn reload(ctx: &mut Context<'_>, p: ReloadLink) -> Result<Linked> {
    ctx.checkpoint()?;
    let id = p.link.0;
    let object = spatial::get(ctx.snapshot(), id)
        .filter(|_| spatial::type_of(ctx.snapshot(), id).as_deref() == Some(LINK))
        .ok_or_else(|| Error::new(codes::LINK_UNREADABLE))?;
    let recorded = types::text(&object.values, field::PATH)
        .unwrap_or_default()
        .to_owned();
    let path = p.path.unwrap_or_else(|| recorded.clone());
    let (kind, hash, mesh) = read(ctx, &path)?;
    let changed = types::text(&object.values, field::HASH) != Some(hash.as_str());
    let txn = ctx.txn()?;
    if path != recorded {
        txn.modify(id, FieldPath::new("path"), Some(Value::String(path)))?;
        txn.modify(
            id,
            FieldPath::new("kind"),
            Some(Value::String(kind.to_owned())),
        )?;
    }
    if changed {
        txn.modify(id, FieldPath::new("hash"), Some(Value::String(hash)))?;
        txn.modify(id, FieldPath::new("mesh"), mesh_value(&mesh))?;
    }
    Ok(Linked {
        link: IdParam(id),
        triangles: mesh.triangle_count(),
        changed,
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
