//! `archbuilder.view.set_lines`: draws single lines of a plan view, section or elevation another
//! way ([`archbuilder_model::linework`]).

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Value};
use archbuilder_model::graphics::LineType;
use archbuilder_model::linework::{self, Line, Look};
use archbuilder_model::{crop, drawing, spatial};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::error::codes;
use crate::graphics::Written;
use crate::structure::ensure_valid;

/// The identifier of the command.
pub const SET_LINES: &str = "archbuilder.view.set_lines";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// A stretch of a line of the drawing.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StretchParam {
    /// The element whose line it is.
    pub element: IdParam,
    /// Where it starts in the drawing, in meters: the plan, or along the line of a section or
    /// elevation and up.
    pub from: [f64; 2],
    /// Where it ends.
    pub to: [f64; 2],
    /// The middle of a curve, which is taken whole.
    #[serde(default)]
    pub middle: Option<[f64; 2]>,
}

/// How a line is broken.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineTypeParam {
    /// Dashes.
    Dashed,
    /// Short strokes close together.
    Dotted,
    /// A long dash and a short one in turn.
    DashDot,
}

/// Parameters of `archbuilder.view.set_lines`; without a look the lines are drawn as usual again.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLines {
    /// The plan view, section or elevation, or a storey for its default view.
    pub view: IdParam,
    /// The stretches; none, without a look, stands for all of the view.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub lines: Vec<StretchParam>,
    /// Whether they are not drawn at all.
    #[serde(default)]
    pub hidden: bool,
    /// The color, `#rrggbb`.
    #[serde(default)]
    #[schemars(length(min = 7, max = 7))]
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    #[serde(default)]
    #[schemars(range(min = 0.01, max = 5.0))]
    pub weight: Option<f64>,
    /// How they are broken.
    #[serde(default)]
    pub line_type: Option<LineTypeParam>,
}

fn set_lines(ctx: &mut Context<'_>, p: SetLines) -> Result<Written> {
    let bad = |what: &str| Error::new(codes::VALUE_INVALID).with_arg("field", what.to_owned());
    let mismatch = || Error::new(codes::KIND_MISMATCH);
    let mut id = crate::view::real_view(ctx, p.view.0)?;
    if !drawing::is_drawable(ctx.snapshot(), id) {
        return Err(mismatch());
    }
    let mut object = spatial::get(ctx.snapshot(), id).ok_or_else(mismatch)?;
    // A dependent view shows the lines of the view it was made from.
    if crop::is_dependent(&object.values)
        && let Some(parent) = crop::parent(ctx.snapshot(), &object)
    {
        id = parent.id;
        object = parent;
    }
    let look = Look {
        hidden: p.hidden,
        color: p.color,
        weight: p.weight,
        line: p.line_type.map(|t| {
            let line = match t {
                LineTypeParam::Dashed => LineType::Dashed,
                LineTypeParam::Dotted => LineType::Dotted,
                LineTypeParam::DashDot => LineType::DashDot,
            };
            line.name().to_owned()
        }),
    };
    let usual = look == Look::default();
    if !usual && (p.lines.is_empty() || !look.sound()) {
        return Err(bad("lines"));
    }
    let new: Vec<Line> = p
        .lines
        .into_iter()
        .map(|l| Line {
            element: l.element.0,
            from: l.from,
            to: l.to,
            middle: l.middle,
            look: look.clone(),
        })
        .collect();
    let mut lines = linework::of_view(ctx.snapshot(), &object);
    lines.retain(|l| spatial::get(ctx.snapshot(), l.element).is_some());
    if usual {
        lines.retain(|old| !new.is_empty() && !new.iter().any(|n| old.meets(n)));
    } else {
        if !new
            .iter()
            .all(|l| l.sound() && spatial::get(ctx.snapshot(), l.element).is_some())
        {
            return Err(bad("lines"));
        }
        lines = linework::over(lines, new);
    }
    let text = linework::text(&lines);
    if text.is_none() && !lines.is_empty() {
        return Err(bad("lines"));
    }
    let at = spatial::type_of(ctx.snapshot(), id)
        .and_then(|key| linework::slot(&key))
        .ok_or_else(mismatch)?;
    let value = text.map(Value::String);
    if object.values.get(at).cloned().flatten() != value {
        ctx.txn()?
            .modify(id, FieldPath::new(linework::FIELD), value)?;
    }
    ensure_valid(ctx)?;
    Ok(Written { view: IdParam(id) })
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-view-lines-label",
    };
    let description = Msg {
        message_id: "ab-cmd-view-lines-description",
    };
    registry.register(CommandSpec::new(
        SET_LINES,
        label.message_id,
        description.message_id,
        set_lines,
    ))
}
