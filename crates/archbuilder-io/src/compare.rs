//! Model comparison: the open model against another saved one, element by element. Objects are
//! matched by identifier, so the other file is an earlier or later state of the same model.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::LoadOptions;
use arc_doc::Snapshot;
use arc_doc::package::{Mode, Package};
use arc_mesh::TriMesh;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::issue::Msg;
use crate::mesh::element_meshes_of;

/// Compares the open model with another saved one.
pub const COMPARE: &str = "archbuilder.model.compare";

/// Parameters of `archbuilder.model.compare`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Compare {
    /// The `.archb` file to compare with, taken as the earlier state.
    pub path: String,
}

/// One object that differs.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Difference {
    /// The object.
    pub element: IdParam,
    /// Its kind.
    pub kind: String,
    /// Its name, when it has one.
    pub name: String,
    /// The fields that differ, for a changed object.
    pub fields: Vec<String>,
}

/// What differs, by object.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Compared {
    /// In the open model only.
    pub added: Vec<Difference>,
    /// In the other file only.
    pub removed: Vec<Difference>,
    /// In both, with other values or another owner.
    pub changed: Vec<Difference>,
}

/// A body as the other model had it.
#[derive(Debug, Clone)]
pub struct Before {
    /// The element.
    pub element: ObjectId,
    /// Whether the open model has it still, somewhere else or in another shape.
    pub stands: bool,
    /// Its closed meshes, in meters.
    pub meshes: Vec<TriMesh>,
}

/// The last comparison of the session, for the colors the window gives it.
#[derive(Debug)]
pub struct Shown {
    /// The project it is of.
    pub project: ObjectId,
    /// The file the open model was compared with.
    pub path: String,
    /// What differs.
    pub found: Compared,
    /// The bodies the other model had: what was removed, and what changed its shape or place.
    pub before: Vec<Before>,
}

static LAST: Mutex<Option<Arc<Shown>>> = Mutex::new(None);

/// The last comparison of the session.
#[must_use]
pub fn last() -> Option<Arc<Shown>> {
    LAST.lock().ok()?.clone()
}

/// Forgets the last comparison.
pub fn forget() {
    if let Ok(mut last) = LAST.lock() {
        *last = None;
    }
}

type Objects = BTreeMap<ObjectId, (String, Arc<arc_doc::Object>)>;

fn objects(snapshot: &Snapshot) -> Objects {
    snapshot
        .registry()
        .iter()
        .map(|decl| decl.key.as_str())
        .filter(|key| key.starts_with("archbuilder.") && *key != types::ISSUE)
        .flat_map(|key| {
            spatial::objects_raw(snapshot, key)
                .into_iter()
                .map(move |o| (o.id, (key.to_owned(), o)))
        })
        .collect()
}

/// What differs from the model at `path`, and that model.
pub(crate) fn compare(ctx: &Context<'_>, path: &str) -> Result<(Compared, Snapshot)> {
    let limits = *ctx.limits();
    let path = Path::new(path);
    // The read permission and the file roots are checked before the package is opened.
    drop(ctx.open_read(path)?);
    let other = Package::open(path, Mode::ReadOnly, &limits)
        .and_then(|p| {
            p.load(
                Arc::clone(ctx.snapshot().registry()),
                &LoadOptions {
                    limits,
                    ..LoadOptions::default()
                },
            )
        })
        .map_err(|e| Error::new(codes::COMPARE_UNREADABLE).with_source(e))?
        .snapshot;
    let (before, after) = (objects(&other), objects(ctx.snapshot()));
    let registry = ctx.snapshot().registry();
    let entry = |id: ObjectId, kind: &str, o: &arc_doc::Object, fields| Difference {
        element: IdParam(id),
        kind: kind.to_owned(),
        name: types::text(&o.values, 0).unwrap_or_default().to_owned(),
        fields,
    };
    let mut out = Compared {
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };
    for (&id, (kind, new)) in &after {
        ctx.checkpoint()?;
        let Some((_, old)) = before.get(&id) else {
            out.added.push(entry(id, kind, new, Vec::new()));
            continue;
        };
        let Some(decl) = registry.get(kind) else {
            continue;
        };
        let mut fields: Vec<String> = decl
            .schema
            .fields
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                old.values.get(*i).and_then(Option::as_ref)
                    != new.values.get(*i).and_then(Option::as_ref)
            })
            .map(|(_, f)| f.name.to_string())
            .collect();
        if old.header.owner != new.header.owner {
            fields.push("owner".to_owned());
        }
        if !fields.is_empty() {
            out.changed.push(entry(id, kind, new, fields));
        }
    }
    for (&id, (kind, old)) in &before {
        if !after.contains_key(&id) {
            out.removed.push(entry(id, kind, old, Vec::new()));
        }
    }
    Ok((out, other))
}

/// The bodies `other` has of what was removed or has another body now.
fn before(ctx: &Context<'_>, found: &Compared, other: &Snapshot) -> Result<Vec<Before>> {
    let limits = *ctx.limits();
    let ids =
        |list: &[Difference]| -> BTreeSet<ObjectId> { list.iter().map(|d| d.element.0).collect() };
    let (gone, changed) = (ids(&found.removed), ids(&found.changed));
    let now: BTreeMap<ObjectId, Vec<TriMesh>> =
        element_meshes_of(ctx.snapshot(), &limits, |id| changed.contains(&id))?
            .into_iter()
            .map(|(o, _, meshes)| (o.id, meshes))
            .collect();
    Ok(element_meshes_of(other, &limits, |id| {
        gone.contains(&id) || changed.contains(&id)
    })?
    .into_iter()
    .filter(|(o, _, meshes)| now.get(&o.id) != Some(meshes))
    .map(|(o, _, meshes)| Before {
        element: o.id,
        stands: changed.contains(&o.id),
        meshes,
    })
    .collect())
}

fn command(ctx: &mut Context<'_>, p: Compare) -> Result<Compared> {
    let (out, other) = compare(ctx, &p.path)?;
    let before = before(ctx, &out, &other)?;
    // What is here and differs is selected, so it shows in the views.
    let seen = out
        .added
        .iter()
        .chain(&out.changed)
        .filter(|d| types::is_element(&d.kind))
        .map(|d| d.element.0)
        .collect();
    ctx.set_selection_after(seen);
    if let (Some(project), Ok(mut last)) = (spatial::project(ctx.snapshot()), LAST.lock()) {
        *last = Some(Arc::new(Shown {
            project: project.id,
            path: p.path,
            found: out.clone(),
            before,
        }));
    }
    Ok(out)
}

pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            COMPARE,
            Msg {
                message_id: "ab-cmd-compare-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-compare-description",
            }
            .message_id,
            command,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileRead]),
    )
}
