//! Commands for revisions of the drawing set and the clouds that mark them.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::annotation::{
    self as model, Anchor, Annotation, Hold, Kind, Style, TagShape,
};
use archbuilder_model::revision::{self, Revision};
use archbuilder_model::types::{ANNOTATION, REVISION};
use archbuilder_model::{names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::annotation::{make, view_of};
use crate::detail::PathPrompt;
use crate::error::codes;
use crate::structure::{create, ensure_valid};

/// The identifier of the create-revision command.
pub const REVISION_CREATE: &str = "archbuilder.revision.create";
/// The identifier of the change-revision command.
pub const REVISION_SET: &str = "archbuilder.revision.set";
/// The identifier of the issue command.
pub const REVISION_ISSUE: &str = "archbuilder.revision.issue";
/// The identifier of the delete-revision command.
pub const REVISION_DELETE: &str = "archbuilder.revision.delete";
/// The identifier of the revision-cloud command.
pub const REVISION_CLOUD: &str = "archbuilder.revision.cloud";

/// Parameters of `archbuilder.revision.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRevision {
    /// The number; else the next free whole number.
    #[serde(default)]
    #[schemars(length(min = 1, max = 16))]
    pub number: Option<String>,
    /// The date, `YYYY-MM-DD`.
    #[serde(default)]
    #[schemars(length(max = 10))]
    pub date: Option<String>,
    /// What changed.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub description: Option<String>,
}

/// Parameters of `archbuilder.revision.set`; what is not given stays. An issued revision takes
/// only `issued: false`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetRevision {
    /// The revision.
    pub revision: IdParam,
    /// The number.
    #[serde(default)]
    #[schemars(length(min = 1, max = 16))]
    pub number: Option<String>,
    /// The date.
    #[serde(default)]
    #[schemars(length(max = 10))]
    pub date: Option<String>,
    /// What changed.
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub description: Option<String>,
    /// Whether it is issued.
    #[serde(default)]
    pub issued: Option<bool>,
}

/// Parameters of `archbuilder.revision.issue` and `archbuilder.revision.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OneRevision {
    /// The revision; `issue` takes the latest not yet issued when absent.
    #[serde(default)]
    pub revision: Option<IdParam>,
}

/// Parameters of `archbuilder.revision.cloud`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeCloud {
    /// The view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The corners around what changed.
    #[schemars(length(min = 3, max = 64))]
    pub points: Vec<[f64; 2]>,
    /// The revision; else the latest not yet issued.
    #[serde(default)]
    pub revision: Option<IdParam>,
}

/// What the commands that make or name one revision return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RevisionMade {
    /// The revision, or the cloud.
    pub id: IdParam,
}

fn open_revision(ctx: &Context<'_>, id: Option<IdParam>) -> Result<Revision> {
    let found = match id {
        Some(IdParam(id)) => revision::get(ctx.snapshot(), id),
        None => revision::all(ctx.snapshot())
            .into_iter()
            .rev()
            .find(|r| !r.issued),
    };
    let found = found.ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    if found.issued {
        return Err(Error::new(codes::REVISION_ISSUED));
    }
    Ok(found)
}

fn free(ctx: &Context<'_>, number: &str, but: Option<ObjectId>) -> Result<()> {
    let taken = revision::all(ctx.snapshot())
        .iter()
        .any(|r| Some(r.id) != but && names::same(&r.number, number));
    if number.is_empty() || taken {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    Ok(())
}

fn create_revision(ctx: &mut Context<'_>, p: CreateRevision) -> Result<RevisionMade> {
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let number = p.number.map(|n| n.trim().to_owned()).unwrap_or_else(|| {
        let used = revision::all(ctx.snapshot());
        (1..=used.len() + 1)
            .map(|n| n.to_string())
            .find(|n| !used.iter().any(|r| r.number == *n))
            .unwrap_or_default()
    });
    free(ctx, &number, None)?;
    let values = vec![
        Some(Value::String(number)),
        Some(Value::String(p.date.unwrap_or_default())),
        Some(Value::String(p.description.unwrap_or_default())),
        None,
    ];
    let id = create(ctx, REVISION, Some(project.id), values)?;
    ensure_valid(ctx)?;
    Ok(RevisionMade { id: IdParam(id) })
}

fn set_revision(ctx: &mut Context<'_>, p: SetRevision) -> Result<()> {
    let found = revision::get(ctx.snapshot(), p.revision.0)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    if found.issued && (p.number.is_some() || p.date.is_some() || p.description.is_some()) {
        return Err(Error::new(codes::REVISION_ISSUED));
    }
    if let Some(number) = &p.number {
        free(ctx, number.trim(), Some(found.id))?;
    }
    let changes = [
        (
            "number",
            p.number.map(|n| Value::String(n.trim().to_owned())),
        ),
        ("date", p.date.map(Value::String)),
        ("description", p.description.map(Value::String)),
        ("issued", p.issued.map(Value::Bool)),
    ];
    for (field, value) in changes {
        if value.is_some() {
            ctx.txn()?.modify(found.id, FieldPath::new(field), value)?;
        }
    }
    ensure_valid(ctx)
}

fn issue(ctx: &mut Context<'_>, p: OneRevision) -> Result<RevisionMade> {
    let found = open_revision(ctx, p.revision)?;
    ctx.txn()?
        .modify(found.id, FieldPath::new("issued"), Some(Value::Bool(true)))?;
    ensure_valid(ctx)?;
    Ok(RevisionMade {
        id: IdParam(found.id),
    })
}

fn delete(ctx: &mut Context<'_>, p: OneRevision) -> Result<()> {
    let id = p
        .revision
        .map(|r| r.0)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let found = open_revision(ctx, Some(IdParam(id)))?;
    let marked = spatial::objects(ctx.snapshot(), ANNOTATION)
        .iter()
        .filter_map(|o| Annotation::from_values(&o.values))
        .any(|a| {
            a.kind == Kind::RevisionCloud
                && a.text.as_deref() == Some(found.id.to_string().as_str())
        });
    if marked {
        return Err(Error::new(codes::REVISION_HAS_CLOUDS));
    }
    ctx.txn()?.delete(found.id)?;
    ensure_valid(ctx)
}

fn cloud(ctx: &mut Context<'_>, p: MakeCloud) -> Result<RevisionMade> {
    if !(3..=model::MAX_ANCHORS).contains(&p.points.len())
        || !p
            .points
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= model::COORDINATE_RANGE.1)
    {
        return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
    }
    let revision = open_revision(ctx, p.revision)?;
    let view = view_of(ctx, p.view)?;
    let a = Annotation {
        kind: Kind::RevisionCloud,
        anchors: p.points.into_iter().map(Anchor::free).collect(),
        style: Style::Aligned,
        rotation: 0.0,
        offset: 0.0,
        text: Some(revision.id.to_string()),
        wrap: None,
        position: None,
        leader: false,
        shape: TagShape::Box,
        hold: Hold::Free,
        held: Vec::new(),
    };
    Ok(RevisionMade {
        id: IdParam(make(ctx, view, &a)?),
    })
}

struct Message {
    message_id: &'static str,
}

fn spec<P, R, F>(id: &str, label: Message, description: Message, run: F) -> CommandSpec
where
    P: serde::de::DeserializeOwned + JsonSchema,
    R: Serialize + JsonSchema,
    F: Fn(&mut Context<'_>, P) -> Result<R> + Send + Sync + 'static,
{
    CommandSpec::new(id, label.message_id, description.message_id, run)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        REVISION_CREATE,
        Message {
            message_id: "ab-cmd-revision-create-label",
        },
        Message {
            message_id: "ab-cmd-revision-create-description",
        },
        create_revision,
    ))?;
    registry.register(spec(
        REVISION_SET,
        Message {
            message_id: "ab-cmd-revision-set-label",
        },
        Message {
            message_id: "ab-cmd-revision-set-description",
        },
        set_revision,
    ))?;
    registry.register(spec(
        REVISION_ISSUE,
        Message {
            message_id: "ab-cmd-revision-issue-label",
        },
        Message {
            message_id: "ab-cmd-revision-issue-description",
        },
        issue,
    ))?;
    registry.register(spec(
        REVISION_DELETE,
        Message {
            message_id: "ab-cmd-revision-delete-label",
        },
        Message {
            message_id: "ab-cmd-revision-delete-description",
        },
        delete,
    ))?;
    registry.register(
        spec(
            REVISION_CLOUD,
            Message {
                message_id: "ab-cmd-revision-cloud-label",
            },
            Message {
                message_id: "ab-cmd-revision-cloud-description",
            },
            cloud,
        )
        .with_prompt(Arc::new(PathPrompt {
            least: 3,
            most: model::MAX_ANCHORS,
        })),
    )
}
