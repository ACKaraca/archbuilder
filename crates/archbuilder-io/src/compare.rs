//! Model comparison: the open model against another saved one, element by element. Objects are
//! matched by identifier, so the other file is an earlier or later state of the same model.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::LoadOptions;
use arc_doc::Snapshot;
use arc_doc::package::{Mode, Package};
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::issue::Msg;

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
#[derive(Debug, Serialize, JsonSchema)]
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
#[derive(Debug, Serialize, JsonSchema)]
pub struct Compared {
    /// In the open model only.
    pub added: Vec<Difference>,
    /// In the other file only.
    pub removed: Vec<Difference>,
    /// In both, with other values or another owner.
    pub changed: Vec<Difference>,
}

type Objects = BTreeMap<arc_base::ObjectId, (String, Arc<arc_doc::Object>)>;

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

pub(crate) fn compare(ctx: &Context<'_>, path: &str) -> Result<Compared> {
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
    let entry = |id: arc_base::ObjectId, kind: &str, o: &arc_doc::Object, fields| Difference {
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
    Ok(out)
}

fn command(ctx: &mut Context<'_>, p: Compare) -> Result<Compared> {
    let out = compare(ctx, &p.path)?;
    // What is here and differs is selected, so it shows in the views.
    let seen = out
        .added
        .iter()
        .chain(&out.changed)
        .filter(|d| types::is_element(&d.kind))
        .map(|d| d.element.0)
        .collect();
    ctx.set_selection_after(seen);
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
