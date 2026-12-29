//! Detail items without the model ([`archbuilder_model::detail_set`]):
//! `archbuilder.detail.insert` places the items of a kept detail, `archbuilder.view.detach` draws
//! a view again as a drafting view of its own, and `archbuilder.view.check_source` tells whether
//! the view such a drawing came from has changed since.

use std::sync::Arc;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use archbuilder_model::annotation::{Annotation, COORDINATE_RANGE};
use archbuilder_model::detail_set::{self, Item, MAX_ITEMS, SOURCE_SETTING};
use archbuilder_model::types::{ANNOTATION, VIEW_SCALE_RANGE};
use archbuilder_model::{defaults, names, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::annotation::{any_view_of, view_of};
use crate::detail::PathPrompt;
use crate::error::codes;
use crate::structure::{create, ensure_valid, language};

/// The identifier of the command that places the items of a detail.
pub const DETAIL_INSERT: &str = "archbuilder.detail.insert";
/// The identifier of the command that draws a view again without the model.
pub const VIEW_DETACH: &str = "archbuilder.view.detach";
/// The identifier of the command that compares a detached drawing with its view.
pub const VIEW_CHECK_SOURCE: &str = "archbuilder.view.check_source";

/// The most items one detail places.
pub const MAX_INSERTED: usize = 2_000;

/// Parameters of `archbuilder.detail.insert`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InsertDetail {
    /// The view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// Where the origin of the detail lands: one point.
    #[schemars(length(min = 1, max = 1))]
    pub points: Vec<[f64; 2]>,
    /// The items as the detail library keeps them: `kind`, `points`, `text`, `style`, `offset`,
    /// `rotation`, `wrap`, `position` and `leader`, lengths in meters.
    #[schemars(length(min = 1, max = 2000))]
    pub items: Vec<serde_json::Value>,
}

/// What `archbuilder.detail.insert` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DetailInserted {
    /// The new annotations.
    pub annotations: Vec<IdParam>,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn insert(ctx: &mut Context<'_>, p: InsertDetail) -> Result<DetailInserted> {
    let at = match p.points.as_slice() {
        [at] if at.iter().all(|v| v.abs() <= COORDINATE_RANGE.1) => *at,
        _ => return Err(invalid()),
    };
    if p.items.is_empty() || p.items.len() > MAX_INSERTED {
        return Err(invalid());
    }
    let annotations = p
        .items
        .into_iter()
        .map(|i| {
            serde_json::from_value::<Item>(i)
                .ok()
                .and_then(|i| i.annotation(at))
                .ok_or_else(invalid)
        })
        .collect::<Result<Vec<Annotation>>>()?;
    let view = any_view_of(ctx, p.view)?;
    let mut made = Vec::with_capacity(annotations.len());
    for a in annotations {
        made.push(create(ctx, ANNOTATION, Some(view), a.values())?);
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(made.clone());
    Ok(DetailInserted {
        annotations: made.into_iter().map(IdParam).collect(),
    })
}

/// Parameters of `archbuilder.view.detach`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DetachView {
    /// The plan, section, elevation or 3D view; else the open one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// The name of the drawing; else one after the view.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
}

/// What `archbuilder.view.detach` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ViewDetached {
    /// The new drafting view.
    pub view: IdParam,
    /// How many items it has.
    pub items: usize,
    /// How many pictures, colored areas and symbols are not in it.
    pub left_out: usize,
}

fn detach(ctx: &mut Context<'_>, p: DetachView) -> Result<ViewDetached> {
    ctx.checkpoint()?;
    let from = match p.view {
        Some(IdParam(id)) => id,
        None => any_view_of(ctx, None)?,
    };
    let snapshot = ctx.snapshot().clone();
    let tongue = language(ctx);
    let separator = if tongue.starts_with("tr") { ',' } else { '.' };
    let drawn = detail_set::of_view(&snapshot, from, separator)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    if drawn.items.is_empty() || drawn.items.len() > MAX_ITEMS {
        return Err(Error::new(codes::DETACH_SIZE)
            .with_arg("items", drawn.items.len().to_string())
            .with_arg("most", MAX_ITEMS.to_string()));
    }
    let base = spatial::get(&snapshot, from)
        .and_then(|v| types::text(&v.values, 0).map(str::to_owned))
        .unwrap_or_default();
    let taken: Vec<String> = spatial::objects(&snapshot, types::PLAN_VIEW)
        .iter()
        .filter_map(|v| types::text(&v.values, 0).map(str::to_owned))
        .collect();
    let name = p.name.unwrap_or_else(|| {
        (1..)
            .map(|n| defaults::detached(&tongue, &base, n))
            .find(|n| !taken.iter().any(|t| names::same(t, n)))
            .unwrap_or_default()
    });
    let scale = drawn.scale.clamp(VIEW_SCALE_RANGE.0, VIEW_SCALE_RANGE.1);
    let view = crate::crop::drafting_view(ctx, Some(name), scale)?;
    crate::view::set_setting(ctx, view, SOURCE_SETTING, Some(&drawn.source(from)))?;
    let mut made = 0;
    for a in drawn.items.iter().filter_map(|i| i.annotation([0.0; 2])) {
        create(ctx, ANNOTATION, Some(view), a.values())?;
        made += 1;
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![view]);
    Ok(ViewDetached {
        view: IdParam(view),
        items: made,
        left_out: drawn.left_out + drawn.items.len() - made,
    })
}

/// Parameters of `archbuilder.view.check_source`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckSource {
    /// The detached drawing; else the open view.
    #[serde(default)]
    pub view: Option<IdParam>,
}

/// What `archbuilder.view.check_source` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SourceChecked {
    /// The view the drawing was made from; absent when the project no longer has it.
    pub source: Option<IdParam>,
    /// Whether that view draws something else now.
    pub changed: bool,
}

fn check_source(ctx: &mut Context<'_>, p: CheckSource) -> Result<SourceChecked> {
    ctx.checkpoint()?;
    let view = view_of(ctx, p.view)?;
    let separator = if language(ctx).starts_with("tr") {
        ','
    } else {
        '.'
    };
    let source = detail_set::source(ctx.snapshot(), view, separator)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    Ok(SourceChecked {
        source: source.view.map(IdParam),
        changed: source.changed,
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            DETAIL_INSERT,
            Msg {
                message_id: "ab-cmd-detail-insert-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-detail-insert-description",
            }
            .message_id,
            insert,
        )
        .with_prompt(Arc::new(PathPrompt { least: 1, most: 1 })),
    )?;
    registry.register(CommandSpec::new(
        VIEW_DETACH,
        Msg {
            message_id: "ab-cmd-view-detach-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-view-detach-description",
        }
        .message_id,
        detach,
    ))?;
    registry.register(
        CommandSpec::new(
            VIEW_CHECK_SOURCE,
            Msg {
                message_id: "ab-cmd-view-check-source-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-view-check-source-description",
            }
            .message_id,
            check_source,
        )
        .with_permissions([Permission::Read]),
    )
}
