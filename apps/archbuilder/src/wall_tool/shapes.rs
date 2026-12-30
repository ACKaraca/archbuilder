//! The shapes of the wall tool: their buttons in the options strip, the preview, the measures
//! shown while drawing and the value box. The walls of a shape are one `archbuilder.wall.draw`.

use arc_app::locale::Localizer;
use arc_app::shell::KeyInput;
use arc_base::ObjectId;
use arc_base::error::ErrorCode;
use arc_base::math::Point3;
use arc_base::{Dimension, Error, Quantity, Result};
use arc_command::prompt::{Accept, PromptInput};
use arc_doc::Snapshot;
use arc_ui::egui::Key;
use arc_ui::{
    DynamicEvent, DynamicField, OptionControl, OverlayColor, ParameterControl, ProductOverlay,
    PromptControls, QuantityField,
};
use archbuilder_commands::edit;
use archbuilder_commands::error::codes;
use archbuilder_commands::wall::WALL_CREATE;
use archbuilder_commands::wall_draw::{self, Build, DEFAULT_SIDES, DrawShape, WALL_DRAW};
use archbuilder_model::floor::flatten_edge;
use archbuilder_model::shape::{self, Segment};
use archbuilder_model::spatial;
use archbuilder_model::units::{UnitKind, UnitSettings};
use archbuilder_model::wall::LocationLine;
use serde_json::{Map, Value};

use super::{Env, Runner, Tool, exterior_cue};

/// The same error once more: an `Error` is not `Clone`.
fn again(e: &Error) -> Error {
    let code = ErrorCode {
        code: e.code(),
        category: e.category(),
        message_id: e.message_id(),
    };
    e.arguments()
        .iter()
        .fold(Error::new(code), |out, (name, value)| {
            out.with_arg(name, value.clone())
        })
}

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const fn msg(of: Msg) -> &'static str {
    of.message_id
}

/// The message above the value box.
pub const VALUE_PROMPT: &str = msg(Msg {
    message_id: "ab-wall-value-prompt",
});

/// The chord tolerance of a previewed arc, in meters.
const CHORD: f64 = 0.02;

/// The buttons of the strip, one for each family of shapes: its name and what it does.
const FAMILIES: [(&str, &str); 6] = [
    (
        msg(Msg {
            message_id: "ab-wall-shape-line",
        }),
        msg(Msg {
            message_id: "ab-tip-wall-shape-line",
        }),
    ),
    (
        msg(Msg {
            message_id: "ab-wall-shape-rectangle",
        }),
        msg(Msg {
            message_id: "ab-tip-wall-shape-rectangle",
        }),
    ),
    (
        msg(Msg {
            message_id: "ab-wall-shape-polygon",
        }),
        msg(Msg {
            message_id: "ab-tip-wall-shape-polygon",
        }),
    ),
    (
        msg(Msg {
            message_id: "ab-wall-shape-circle",
        }),
        msg(Msg {
            message_id: "ab-tip-wall-shape-circle",
        }),
    ),
    (
        msg(Msg {
            message_id: "ab-wall-shape-arc",
        }),
        msg(Msg {
            message_id: "ab-tip-wall-shape-arc",
        }),
    ),
    (
        msg(Msg {
            message_id: "ab-wall-shape-pick",
        }),
        msg(Msg {
            message_id: "ab-tip-wall-shape-pick",
        }),
    ),
];

/// The options of the prompts in the places they keep in the strip, with what each does.
const OPTIONS: [(&str, &str); 11] = [
    (
        "thickness",
        msg(Msg {
            message_id: "ab-tip-wall-thickness",
        }),
    ),
    (
        "height",
        msg(Msg {
            message_id: "ab-tip-wall-height",
        }),
    ),
    (
        "location",
        msg(Msg {
            message_id: "ab-tip-wall-location",
        }),
    ),
    (
        "top",
        msg(Msg {
            message_id: "ab-tip-wall-top",
        }),
    ),
    (
        "join",
        msg(Msg {
            message_id: "ab-tip-wall-join",
        }),
    ),
    (
        "offset",
        msg(Msg {
            message_id: "ab-tip-wall-offset",
        }),
    ),
    (
        "radius",
        msg(Msg {
            message_id: "ab-tip-wall-radius",
        }),
    ),
    (
        "sides",
        msg(Msg {
            message_id: "ab-tip-wall-sides",
        }),
    ),
    (
        "flip",
        msg(Msg {
            message_id: "ab-tip-wall-flip",
        }),
    ),
    (
        "done",
        msg(Msg {
            message_id: "ab-tip-wall-done",
        }),
    ),
    (
        "close",
        msg(Msg {
            message_id: "ab-tip-wall-close",
        }),
    ),
];

/// A way to draw walls: the word that chooses it, the command shape (`None` draws one wall at a
/// time), whether such walls chain, its family and what the strip says while it is in use.
#[derive(Clone, Copy)]
struct Variant {
    word: &'static str,
    drawn: Option<DrawShape>,
    chained: bool,
    family: usize,
    now: &'static str,
}

const VARIANTS: [Variant; 13] = [
    Variant {
        word: "line",
        drawn: None,
        chained: true,
        family: 0,
        now: msg(Msg {
            message_id: "ab-wall-shape-line-now",
        }),
    },
    Variant {
        word: "single",
        drawn: None,
        chained: false,
        family: 0,
        now: msg(Msg {
            message_id: "ab-wall-shape-single-now",
        }),
    },
    Variant {
        word: "run",
        drawn: Some(DrawShape::Path),
        chained: true,
        family: 0,
        now: msg(Msg {
            message_id: "ab-wall-shape-run-now",
        }),
    },
    Variant {
        word: "rectangle",
        drawn: Some(DrawShape::Rectangle),
        chained: true,
        family: 1,
        now: msg(Msg {
            message_id: "ab-wall-shape-rectangle-now",
        }),
    },
    Variant {
        word: "polygon",
        drawn: Some(DrawShape::Polygon),
        chained: true,
        family: 2,
        now: msg(Msg {
            message_id: "ab-wall-shape-polygon-now",
        }),
    },
    Variant {
        word: "outer_polygon",
        drawn: Some(DrawShape::PolygonOutside),
        chained: true,
        family: 2,
        now: msg(Msg {
            message_id: "ab-wall-shape-polygon-outside-now",
        }),
    },
    Variant {
        word: "circle",
        drawn: Some(DrawShape::Circle),
        chained: true,
        family: 3,
        now: msg(Msg {
            message_id: "ab-wall-shape-circle-now",
        }),
    },
    Variant {
        word: "center_arc",
        drawn: Some(DrawShape::ArcCenter),
        chained: true,
        family: 4,
        now: msg(Msg {
            message_id: "ab-wall-shape-arc-center-now",
        }),
    },
    Variant {
        word: "end_arc",
        drawn: Some(DrawShape::ArcEnds),
        chained: true,
        family: 4,
        now: msg(Msg {
            message_id: "ab-wall-shape-arc-ends-now",
        }),
    },
    Variant {
        word: "tangent_arc",
        drawn: Some(DrawShape::ArcTangent),
        chained: true,
        family: 4,
        now: msg(Msg {
            message_id: "ab-wall-shape-arc-tangent-now",
        }),
    },
    Variant {
        word: "fillet",
        drawn: Some(DrawShape::Fillet),
        chained: true,
        family: 4,
        now: msg(Msg {
            message_id: "ab-wall-shape-fillet-now",
        }),
    },
    Variant {
        word: "pick_line",
        drawn: Some(DrawShape::PickLine),
        chained: true,
        family: 5,
        now: msg(Msg {
            message_id: "ab-wall-shape-pick-line-now",
        }),
    },
    Variant {
        word: "pick_face",
        drawn: Some(DrawShape::PickFace),
        chained: true,
        family: 5,
        now: msg(Msg {
            message_id: "ab-wall-shape-pick-face-now",
        }),
    },
];

/// The shape a word of the strip or the command line names, and whether its walls chain.
pub(super) fn shape_named(text: &str) -> Option<(Option<DrawShape>, bool)> {
    VARIANTS
        .iter()
        .find(|v| v.word.eq_ignore_ascii_case(text))
        .map(|v| (v.drawn, v.chained))
}

/// Every way to draw walls: the word that chooses it, what it says while in use and the tip of
/// its family.
pub(crate) fn shapes() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    VARIANTS
        .iter()
        .map(|v| (v.word, v.now, FAMILIES[v.family].1))
}

/// The word of a shape whose name is typed as the strip shows it, in any letter case.
#[must_use]
pub fn shape_word(text: &str, localizer: &Localizer) -> Option<&'static str> {
    // The dotted and dotless i of Turkish both count as i.
    let fold = |t: &str| t.trim().replace(['İ', 'ı'], "i").to_lowercase();
    let typed = fold(text);
    let shown = |id: &str| localizer.format(id, &[]).text;
    VARIANTS
        .iter()
        .find(|v| fold(&shown(v.now)) == typed)
        .or_else(|| {
            let family = FAMILIES
                .iter()
                .position(|(name, _)| fold(&shown(name)) == typed)?;
            VARIANTS.iter().find(|v| v.family == family)
        })
        .map(|v| v.word)
}

/// The shape in use and the options only shapes have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeOptions {
    /// The shape; one wall at a time without one.
    pub drawn: Option<DrawShape>,
    /// Whether walls drawn one at a time start where the last one ended.
    pub chained: bool,
    /// How far the walls are moved out of the drawn shape, in meters.
    pub offset: f64,
    /// The corner radius in meters.
    pub radius: f64,
    /// The sides of a polygon.
    pub sides: u32,
    /// Whether the walls join at their corners.
    pub join: bool,
}

impl Default for ShapeOptions {
    fn default() -> Self {
        Self {
            drawn: None,
            chained: true,
            offset: 0.0,
            radius: 0.0,
            sides: DEFAULT_SIDES,
            join: true,
        }
    }
}

impl ShapeOptions {
    /// Adds the options to the preset of the command that draws, and names the command.
    pub(super) fn preset(
        &self,
        preset: &mut Map<String, Value>,
        leaves: Option<[[f64; 2]; 2]>,
    ) -> &'static str {
        if !self.join {
            preset.insert("join".into(), Value::from(false));
        }
        let Some(shape) = self.drawn else {
            return WALL_CREATE;
        };
        preset.insert("shape".into(), Value::from(shape.name()));
        preset.insert("offset".into(), Value::from(self.offset));
        preset.insert("radius".into(), Value::from(self.radius));
        preset.insert("sides".into(), Value::from(self.sides));
        // Only the chain of lines has a start, an arc and a point to close at.
        for key in ["start", "arc", "close_to"] {
            preset.remove(key);
        }
        // A tangent arc leaves the last wall the way that wall ends.
        if let (DrawShape::ArcTangent, Some(leaves)) = (shape, leaves) {
            preset.insert(
                "points".into(),
                Value::from(leaves.map(|p| p.to_vec()).to_vec()),
            );
        }
        WALL_DRAW
    }
}

/// A value of the shape being drawn: shown while drawing and typed in the value box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Measure {
    Width,
    Depth,
    Radius,
    Angle,
    Length,
}

impl Measure {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Width => msg(Msg {
                message_id: "ab-wall-value-width",
            }),
            Self::Depth => msg(Msg {
                message_id: "ab-wall-value-depth",
            }),
            Self::Radius => msg(Msg {
                message_id: "ab-wall-value-radius",
            }),
            Self::Angle => msg(Msg {
                message_id: "ab-wall-value-angle",
            }),
            Self::Length => msg(Msg {
                message_id: "ab-wall-value-length",
            }),
        }
    }
}

/// What was typed in the value box, field by field.
#[derive(Debug, Default)]
pub(crate) struct Typed {
    texts: [String; 3],
    focus: usize,
    /// Why the command refused the value: the message and its arguments.
    refused: Option<(&'static str, Vec<(&'static str, arc_base::error::Value)>)>,
    /// Opened since the last frame: the box has no keyboard focus yet.
    pub(crate) fresh: bool,
}

impl Typed {
    /// Says why the command refused the value; the box stays open.
    pub(crate) fn refuse(&mut self, error: &Error) {
        let arguments = error.arguments().iter().map(|(k, v)| (*k, v.clone()));
        self.refused = Some((error.message_id(), arguments.collect()));
    }
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn length(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}

/// `point` turned by `angle` radians about `center`, counterclockwise.
fn turned(point: [f64; 2], center: [f64; 2], angle: f64) -> [f64; 2] {
    let (v, (sin, cos)) = (sub(point, center), angle.sin_cos());
    [
        center[0] + v[0] * cos - v[1] * sin,
        center[1] + v[0] * sin + v[1] * cos,
    ]
}

/// The sweep of the arc of length `arc` over a chord of `chord`; `None` when the chord is as long.
fn sweep_of(chord: f64, arc: f64) -> Option<f64> {
    if arc <= chord || chord <= 0.0 {
        return None;
    }
    // The arc length over the chord grows with the sweep.
    let (mut low, mut high) = (0.0_f64, std::f64::consts::TAU);
    for _ in 0..64 {
        let middle = f64::midpoint(low, high);
        if middle / (2.0 * (middle / 2.0).sin()) < arc / chord {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(f64::midpoint(low, high))
}

/// The value box of a shape being drawn: a tool says which values its next point has, and the
/// box reads what is typed for them.
pub(crate) trait ValueBox {
    /// The project's units and decimal mark.
    fn units(&self) -> Option<(UnitSettings, char)>;
    fn typed(&self) -> Option<&Typed>;
    fn typed_mut(&mut self) -> &mut Option<Typed>;
    /// The values the next point of the shape has, in the order of the value box.
    fn measures(&self) -> &'static [Measure];
    /// Each value of [`Self::measures`] with the next point at `to`; `None` where there is no
    /// shape yet.
    fn measured(&self, to: [f64; 2]) -> Vec<Option<f64>>;
    /// The next point the typed values give, toward the pointer; an empty field takes the
    /// pointer's value.
    ///
    /// # Errors
    /// A typed value that cannot be read, or that gives no shape.
    fn typed_point(&self) -> Result<Option<[f64; 2]>>;
    /// Whether typing into the field `edited` drops what was typed in the field `other`.
    fn replaces(&self, _edited: usize, _other: usize) -> bool {
        false
    }

    /// The number typed for `wanted`, if any.
    ///
    /// # Errors
    /// A value that cannot be read or is out of range.
    fn value(&self, wanted: Measure) -> Result<Option<f64>> {
        let (Some(typed), Some(k)) = (
            self.typed(),
            self.measures().iter().position(|m| *m == wanted),
        ) else {
            return Ok(None);
        };
        let text = typed.texts[k].trim();
        match self.field(wanted) {
            Some(field) if !text.is_empty() => field.read(text, None).map(|q| Some(q.value())),
            _ => Ok(None),
        }
    }

    /// The second point of a rectangle from the corner `from`, or with `rectangle` false of a
    /// shape about the center `from`, with the typed values and else `toward`.
    ///
    /// # Errors
    /// A value that cannot be read or is out of range.
    fn sized(&self, from: [f64; 2], toward: [f64; 2], rectangle: bool) -> Result<[f64; 2]> {
        let (dx, dy) = (toward[0] - from[0], toward[1] - from[1]);
        if rectangle {
            let along = |typed: Option<f64>, by: f64| match typed {
                Some(v) if by < 0.0 => -v,
                Some(v) => v,
                None => by,
            };
            return Ok([
                from[0] + along(self.value(Measure::Width)?, dx),
                from[1] + along(self.value(Measure::Depth)?, dy),
            ]);
        }
        let Some(radius) = self.value(Measure::Radius)? else {
            return Ok(toward);
        };
        let span = dx.hypot(dy);
        let unit = if span > 0.0 {
            [dx / span, dy / span]
        } else {
            [1.0, 0.0]
        };
        Ok([from[0] + unit[0] * radius, from[1] + unit[1] * radius])
    }

    fn field(&self, measure: Measure) -> Option<QuantityField> {
        let (units, separator) = self.units()?;
        let (dimension, kind) = match measure {
            Measure::Angle => (Dimension::ANGLE, UnitKind::Angle),
            _ => (Dimension::LENGTH, UnitKind::Length),
        };
        Some(QuantityField {
            decimal_separator: separator,
            range: Some((0.0, f64::MAX)),
            ..QuantityField::new(dimension, units.format(kind))
        })
    }

    fn shown(&self, measure: Measure, value: f64) -> Option<(String, &'static str)> {
        let field = self.field(measure)?;
        let dimension = match measure {
            Measure::Angle => Dimension::ANGLE,
            _ => Dimension::LENGTH,
        };
        Some((
            field.number(Quantity::new(value, dimension)),
            field.unit_symbol(),
        ))
    }

    /// Takes a key for the value box: a number or Tab opens it on a shape that takes values; true
    /// when the key went into the box.
    fn type_value(&mut self, input: &KeyInput) -> bool {
        if self.measures().is_empty() {
            return false;
        }
        if let Some(typed) = self.typed_mut() {
            // Until the box is drawn, the rest of the text is its too.
            let (true, Some(text)) = (typed.fresh, &input.text) else {
                return false;
            };
            typed.texts[typed.focus].push_str(text);
            return true;
        }
        let text = match (&input.text, input.key) {
            (Some(t), _) if t.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ',') => {
                t.clone()
            }
            (None, Some(Key::Tab)) => String::new(),
            _ => return false,
        };
        *self.typed_mut() = Some(Typed {
            texts: [text, String::new(), String::new()],
            fresh: true,
            ..Typed::default()
        });
        true
    }

    /// The fields of the value box: there from the first point of a shape, following the pointer
    /// until a value is typed.
    fn value_box(&self, cursor: Option<[f64; 2]>) -> Option<Vec<DynamicField>> {
        let measures = self.measures();
        if measures.is_empty() {
            return None;
        }
        let to = self.typed_point().ok().flatten().or(cursor)?;
        let typed = self.typed();
        measures
            .iter()
            .zip(self.measured(to))
            .enumerate()
            .map(|(k, (measure, value))| {
                let (number, unit) = self.shown(*measure, value.unwrap_or(0.0))?;
                let own = typed.map_or("", |t| t.texts[k].as_str());
                Some(DynamicField {
                    label: measure.label().to_owned(),
                    text: if own.is_empty() {
                        number
                    } else {
                        own.to_owned()
                    },
                    unit: unit.to_owned(),
                    locked: !own.is_empty(),
                    focused: typed.is_some_and(|t| t.focus == k),
                    select_all: own.is_empty(),
                    escape_cancels: typed.is_some_and(|t| t.texts.iter().any(|s| !s.is_empty())),
                    ..DynamicField::default()
                })
            })
            .collect()
    }

    /// The line under each typed field: what it reads as, or why it does not give walls.
    fn explain(&self, fields: &mut [DynamicField], localizer: &Localizer) {
        let Some(typed) = self.typed() else {
            return;
        };
        for (k, (slot, measure)) in fields.iter_mut().zip(self.measures()).enumerate() {
            let text = typed.texts[k].trim();
            let (false, Some(field)) = (text.is_empty(), self.field(*measure)) else {
                continue;
            };
            let refused = typed.refused.as_ref().filter(|_| k == typed.focus);
            if k == 0 && self.typed_as_point().is_some() {
                continue;
            }
            if let Err(error) = field.read(text, None) {
                slot.note = field.error_message(&error, "", localizer);
                slot.warning = true;
            } else if let Some((message, arguments)) = refused {
                slot.note = localizer.format(message, arguments).text;
                slot.warning = true;
            } else if let Some(error) = (k == typed.focus)
                .then(|| self.typed_point().err())
                .flatten()
            {
                slot.note = localizer.format_error(&error).text;
                slot.warning = true;
            } else if let Some(echo) = field.echo(text, None, localizer) {
                slot.note = echo.text;
                slot.warning = echo.warning;
            }
        }
    }

    /// Applies what the user did in the value box; true when its values are to be placed
    /// ([`Self::place_value`]).
    fn value_event(&mut self, event: &DynamicEvent) -> bool {
        let measures = self.measures();
        match event {
            DynamicEvent::Edited { index, text } if *index < measures.len() => {
                let replaced: Vec<usize> = (0..measures.len())
                    .filter(|k| k != index && self.replaces(*index, *k))
                    .collect();
                let typed = self.typed_mut().get_or_insert_with(Typed::default);
                typed.focus = *index;
                typed.texts[*index].clone_from(text);
                typed.refused = None;
                typed.fresh = false;
                for k in replaced {
                    typed.texts[k].clear();
                }
            }
            DynamicEvent::Tab { index } if !measures.is_empty() => {
                let typed = self.typed_mut().get_or_insert_with(Typed::default);
                typed.focus = (index + 1) % measures.len();
            }
            DynamicEvent::Cancel { .. } => *self.typed_mut() = None,
            DynamicEvent::Enter { .. } => return self.typed().is_some(),
            _ => {}
        }
        false
    }

    /// The first field read as a point, `x;y` or `x, y`, while the other fields are empty: a
    /// comma alone is a decimal mark in every language.
    fn typed_as_point(&self) -> Option<[f64; 2]> {
        let typed = self.typed()?;
        if typed.texts[1..].iter().any(|t| !t.trim().is_empty()) {
            return None;
        }
        let text = typed.texts[0].trim();
        let (x, y) = text.split_once(';').or_else(|| text.split_once(", "))?;
        let field = QuantityField {
            range: None,
            ..self.field(Measure::Width)?
        };
        let read = |t: &str| field.read(t.trim(), None).ok().map(|q| q.value());
        Some([read(x)?, read(y)?])
    }
}

impl ValueBox for Tool {
    fn units(&self) -> Option<(UnitSettings, char)> {
        self.units
    }

    fn typed(&self) -> Option<&Typed> {
        self.typed.as_ref()
    }

    fn typed_mut(&mut self) -> &mut Option<Typed> {
        &mut self.typed
    }

    fn replaces(&self, edited: usize, other: usize) -> bool {
        // Radius, angle and arc length define the same arc between two ends; angle and arc
        // length the same arc elsewhere.
        let ends = self.chain.as_ref().and_then(|c| c.shape.drawn) == Some(DrawShape::ArcEnds);
        let measures = self.measures();
        let same = |k: usize| matches!(measures[k], Measure::Angle | Measure::Length);
        ends || same(other) && same(edited)
    }

    fn measures(&self) -> &'static [Measure] {
        use Measure::{Angle, Depth, Length, Radius, Width};
        let Some(shape) = self.chain.as_ref().and_then(|c| c.shape.drawn) else {
            return &[];
        };
        if !self.asks_point() {
            return &[];
        }
        match (shape, self.points().len()) {
            (DrawShape::Fillet, _) => &[Radius],
            (DrawShape::Rectangle, 1) => &[Width, Depth],
            (
                DrawShape::Polygon
                | DrawShape::PolygonOutside
                | DrawShape::Circle
                | DrawShape::ArcCenter,
                1,
            ) => &[Radius],
            (DrawShape::ArcCenter, 2) => &[Angle, Length],
            (DrawShape::ArcEnds | DrawShape::ArcTangent, 2) => &[Radius, Angle, Length],
            _ => &[],
        }
    }

    fn measured(&self, to: [f64; 2]) -> Vec<Option<f64>> {
        if self.is_fillet() {
            return vec![Some(self.corner_radius())];
        }
        let points = self.points();
        let Some(&from) = points.first() else {
            return Vec::new();
        };
        // The arc through the points: its radius, sweep and length.
        let arc = || {
            let shape = self.chain.as_ref()?.shape.drawn?;
            let bare = Build {
                sides: 0,
                offset: 0.0,
                radius: 0.0,
                flip: false,
                like: wall_draw::template(0.0, [0.0; 2], LocationLine::Center),
            };
            let mut all = points.clone();
            all.push(to);
            let s = *wall_draw::path(shape, &all, &bare).ok()?.first()?;
            let sweep = 4.0 * s.bulge.abs().atan();
            let radius = length(sub(s.end, s.start)) / (2.0 * (sweep / 2.0).sin());
            Some((radius, sweep, radius * sweep))
        };
        self.measures()
            .iter()
            .map(|m| match m {
                Measure::Width => Some((to[0] - from[0]).abs()),
                Measure::Depth => Some((to[1] - from[1]).abs()),
                Measure::Radius if points.len() == 1 => Some(length(sub(to, from))),
                Measure::Radius => arc().map(|a| a.0),
                Measure::Angle => arc().map(|a| a.1),
                Measure::Length => arc().map(|a| a.2),
            })
            .collect()
    }

    /// The field that reads and writes `measure` in the project's unit.
    fn typed_point(&self) -> Result<Option<[f64; 2]>> {
        let points = self.points();
        // The value of a rounded corner is its radius, not a point.
        let (Some(_), Some(&from), false) = (self.typed(), points.first(), self.is_fillet()) else {
            return Ok(None);
        };
        if let Some(point) = self.typed_as_point() {
            return Ok(Some(point));
        }
        let toward = self.pointer.unwrap_or([from[0] + 1.0, from[1] + 1.0]);
        let value = |wanted: Measure| self.value(wanted);
        let drawn = self.chain.as_ref().and_then(|c| c.shape.drawn);
        Ok(Some(match (drawn, points.as_slice()) {
            (Some(DrawShape::Rectangle), _) => self.sized(from, toward, true)?,
            (_, &[_]) => self.sized(from, toward, false)?,
            (Some(drawn), &[a, b]) => return typed_arc(drawn, [a, b], toward, &value),
            _ => toward,
        }))
    }
}

impl Tool {
    /// Draws `shape` from here on, keeping the wall options in effect.
    pub(super) fn choose(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        (shape, chained): (Option<DrawShape>, bool),
    ) -> Result<()> {
        self.keep_options();
        let Some(chain) = &mut self.chain else {
            return Ok(());
        };
        chain.shape.drawn = shape;
        chain.shape.chained = chained;
        self.hovered.clear();
        chain.start = None;
        chain.end = None;
        chain.run = 0;
        self.line.cancel();
        self.line.set_last_point(None)?;
        self.next(env, run)
    }

    /// Shapes were placed: the next one keeps their options.
    pub(super) fn drawn(&mut self, made: &Value) {
        let Some(chain) = &mut self.chain else {
            return;
        };
        chain.walls += 1;
        let first = made.get("walls").and_then(|w| w.get(0));
        let first = first.and_then(Value::as_str).and_then(|id| id.parse().ok());
        self.last_pick = self.aimed.take().zip(first);
        // A wall against a face has that face as its position line and is not flipped; the next
        // walls keep theirs.
        let (location, flip) = (chain.location.clone(), chain.flip);
        chain.run = 0;
        chain.trail.push(None);
        // A fillet copies the walls it joins; the options of the next walls stay, and its radius.
        if chain.shape.drawn == Some(DrawShape::Fillet) {
            chain.shape.radius = made.get("radius").and_then(Value::as_f64).unwrap_or(0.0);
            return;
        }
        Self::carry(chain, made);
        if chain.shape.drawn == Some(DrawShape::PickFace) {
            chain.location = location;
            chain.flip = flip;
        }
        let number = |key: &str| made.get(key).and_then(Value::as_f64);
        chain.shape.offset = number("offset").unwrap_or(0.0);
        chain.shape.radius = number("radius").unwrap_or(0.0);
        chain.shape.sides = made
            .get("sides")
            .and_then(Value::as_u64)
            .and_then(|s| u32::try_from(s).ok())
            .unwrap_or(DEFAULT_SIDES);
    }

    /// Adds the shapes to the options strip while the tool runs. Each button keeps its place:
    /// the shapes first, then the options of the prompt in one order.
    pub fn controls(&self, controls: &mut PromptControls) {
        let Some(chain) = &self.chain else {
            return;
        };
        let shape = &chain.shape;
        let place = |id: &str| OPTIONS.iter().position(|(o, _)| *o == id);
        // Arcs are a family of shapes; the keyword of the prompt is for the command line.
        controls.options.retain(|o| o.id != "arc");
        controls
            .options
            .sort_by_key(|o| place(&o.id).unwrap_or(OPTIONS.len()));
        for option in &mut controls.options {
            option.tooltip = place(&option.id).map(|at| OPTIONS[at].1.to_owned());
        }
        let current = VARIANTS
            .iter()
            .find(|v| v.drawn == shape.drawn && (v.drawn.is_some() || v.chained == shape.chained));
        let families = FAMILIES
            .into_iter()
            .enumerate()
            .filter_map(|(family, (label, tip))| {
                let mut of_family = VARIANTS.iter().filter(|v| v.family == family);
                // The button of the family in use goes through its ways of drawing.
                let used = current.filter(|c| c.family == family);
                let word = match used {
                    Some(c) => of_family
                        .clone()
                        .skip_while(|v| v.word != c.word)
                        .nth(1)
                        .or_else(|| of_family.next()),
                    None => of_family.next(),
                }?
                .word;
                Some(OptionControl {
                    id: word.to_owned(),
                    label: label.to_owned(),
                    shortcut: None,
                    tooltip: Some(tip.to_owned()),
                    selected: used.is_some(),
                })
            });
        controls.options.splice(0..0, families.collect::<Vec<_>>());
        if let Some(c) = current {
            controls.parameters.push(ParameterControl {
                name: c.word.to_owned(),
                label: c.now.to_owned(),
                value: String::new(),
                editable: false,
                choices: Vec::new(),
            });
        }
    }

    /// Whether the shape picks what it follows: the pointer is not snapped then.
    #[must_use]
    pub fn picking(&self) -> bool {
        self.chain
            .as_ref()
            .and_then(|c| c.shape.drawn)
            .is_some_and(|s| s.picks().is_some() || s == DrawShape::Fillet)
    }

    /// Looks for what a click at `at` would pick within `reach` meters; true when there is
    /// something.
    pub fn hover(&mut self, snapshot: &Snapshot, at: [f64; 2], reach: f64) -> bool {
        self.reach = reach;
        self.hovered.clear();
        self.beside = None;
        self.reason = None;
        let Some((shape, storey)) = self
            .chain
            .as_ref()
            .and_then(|c| Some((c.shape.drawn?, c.storey)))
        else {
            return false;
        };
        if let Some(faces) = shape.picks() {
            let found = wall_draw::picked(snapshot, storey, at, reach, faces, &self.except);
            // The same click again, while its wall is there, would stack a second one on it.
            let again = self.last_pick.is_some_and(|(point, wall)| {
                length(sub(point, at)) <= reach / 2.0 && spatial::get(snapshot, wall).is_some()
            });
            self.taken = again
                || found
                    .zip(self.build())
                    .is_some_and(|((segment, _), (build, _))| {
                        wall_draw::picked_path(segment, &build).is_ok_and(|segments| {
                            wall_draw::occupied(snapshot, storey, &segments, &build.like)
                        })
                    });
            if let Some((line, beside)) = found {
                self.hovered.push(line);
                self.beside = Some(beside);
            }
        } else if shape == DrawShape::Fillet {
            self.hover_corner(snapshot, storey, at, reach);
        }
        self.beside.is_some()
    }

    /// The wall under the pointer for a rounded corner and, with the first wall picked, the
    /// corner the second would give, or why there is none.
    fn hover_corner(&mut self, snapshot: &Snapshot, storey: ObjectId, at: [f64; 2], reach: f64) {
        let beside = match edit::axis_near(snapshot, storey, at, reach, &self.except) {
            Ok(beside) => beside,
            Err(error) => {
                self.reason = Some(error);
                return;
            }
        };
        self.beside = Some(beside);
        let Some(&[first]) = self.points().get(..) else {
            return;
        };
        // shortcut: a radius typed into the value box shows from the next move of the pointer.
        let radius = self.corner_radius();
        match edit::rounded_corner(
            snapshot,
            storey,
            [first, beside],
            radius,
            reach,
            &self.except,
        ) {
            Ok(c) => {
                if let Some(first) = c.changes.first() {
                    let (low, high) = first.new.extent();
                    self.hovered.extend(
                        [low, high]
                            .into_iter()
                            .filter_map(|side| shape::offset(&[c.arc], side, false))
                            .flatten(),
                    );
                }
            }
            // Right after the first click the pointer is still on it.
            Err(_) if length(sub(beside, first)) <= reach => {}
            Err(error) => {
                self.reason = Some(error);
                self.hovered.push(Segment {
                    start: first,
                    end: beside,
                    bulge: 0.0,
                });
            }
        }
    }

    pub(super) fn is_fillet(&self) -> bool {
        self.chain.as_ref().and_then(|c| c.shape.drawn) == Some(DrawShape::Fillet)
    }

    /// The radius the next rounded corner takes: the one typed, else the one in force.
    fn corner_radius(&self) -> f64 {
        let typed = self.typed.as_ref().and_then(|t| {
            let field = self.field(Measure::Radius)?;
            field.read(t.texts[0].trim(), None).ok().map(|q| q.value())
        });
        let asked = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .and_then(|p| p.message.args.get("radius_m")?.parse().ok());
        let kept = self.chain.as_ref().map_or(0.0, |c| c.shape.radius);
        wall_draw::fillet_radius(typed.or(asked).unwrap_or(kept))
    }

    /// Takes the radius typed for a rounded corner; false when it was refused.
    pub(super) fn take_radius(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<bool> {
        let Some(field) = self.field(Measure::Radius) else {
            return Ok(false);
        };
        let Some(typed) = &mut self.typed else {
            return Ok(true);
        };
        let text = typed.texts[0].trim();
        if !text.is_empty() {
            match field.read(text, None) {
                Ok(radius) => {
                    let points = self.points();
                    self.keep_options();
                    if let Some(chain) = &mut self.chain {
                        chain.shape.radius = radius.value();
                    }
                    self.restart(env, run, points)?;
                }
                Err(error) => {
                    typed.refuse(&error);
                    return Ok(false);
                }
            }
        }
        self.typed = None;
        Ok(true)
    }

    /// Takes what the view does not show; the command is asked again when that changed.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn pass_over(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        except: Vec<ObjectId>,
    ) -> Result<()> {
        if self.except == except || !self.asks_point() {
            return Ok(());
        }
        // The points clicked stay.
        let lead = self.chain.as_ref().map_or(0, |c| c.lead.len());
        let clicked = self.points().get(lead..).unwrap_or_default().to_vec();
        self.keep_options();
        self.except = except;
        self.restart(env, run, clicked)
    }

    /// What a pick passes over now.
    #[must_use]
    pub fn passed_over(&self) -> &[ObjectId] {
        &self.except
    }

    /// Whether the pick is against faces.
    #[must_use]
    pub fn picks_faces(&self) -> bool {
        self.chain.as_ref().and_then(|c| c.shape.drawn?.picks()) == Some(true)
    }

    /// The points of the shape being drawn: those it starts from, then those clicked.
    #[must_use]
    pub fn points(&self) -> Vec<[f64; 2]> {
        let lead = self.chain.iter().flat_map(|c| c.lead.iter().copied());
        let answers = self.line.active().into_iter().flat_map(|s| {
            s.answers().iter().filter_map(|a| match &a.input {
                PromptInput::Point(p) => Some([p.x, p.y]),
                _ => None,
            })
        });
        lead.chain(answers).collect()
    }

    /// Whether a path is being drawn that has at least one wall.
    pub(super) fn path_can_end(&self) -> bool {
        let path = self.chain.as_ref().and_then(|c| c.shape.drawn) == Some(DrawShape::Path);
        path && self.asks_point() && self.points().len() >= 2
    }

    fn asks_point(&self) -> bool {
        self.line
            .active()
            .and_then(|s| s.prompt())
            .is_some_and(|p| p.accepts.iter().any(|a| matches!(a, Accept::Point { .. })))
    }

    /// What the walls are drawn with now: the values the prompt carries, else those of the chain.
    fn build(&self) -> Option<(Build, Option<LocationLine>)> {
        let chain = self.chain.as_ref()?;
        let args = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .map(|p| &p.message.args);
        let arg = |name: &str| args.and_then(|a| a.get(name));
        let number = |name: &str, or: f64| arg(name).and_then(|v| v.parse().ok()).unwrap_or(or);
        let thickness = number("thickness_m", chain.thickness);
        // A typed thickness gives a type of one layer.
        let core = if thickness.to_bits() == chain.thickness.to_bits() {
            chain.core
        } else {
            [0.0; 2]
        };
        // A wall against a face has that face as its position line.
        let location = if chain.shape.drawn == Some(DrawShape::PickFace) {
            Some(LocationLine::Exterior)
        } else {
            arg("location")
                .and_then(|name| LocationLine::ALL.into_iter().find(|l| l.name() == name))
        };
        let build = Build {
            sides: arg("sides")
                .and_then(|v| v.parse().ok())
                .unwrap_or(chain.shape.sides),
            offset: number("offset_m", chain.shape.offset),
            radius: number("radius_m", chain.shape.radius),
            flip: chain.shape.drawn != Some(DrawShape::PickFace)
                && arg("flip").is_some_and(|f| f == "true"),
            like: wall_draw::template(thickness, core, location.unwrap_or(LocationLine::Center)),
        };
        Some((build, location))
    }

    /// The preview of the shape being drawn toward `cursor`, or toward the typed values, and why
    /// it cannot be built when it cannot; `None` for the chain of lines.
    #[must_use]
    pub fn shape_preview(
        &self,
        cursor: Option<[f64; 2]>,
    ) -> Option<(Vec<ProductOverlay>, Option<Error>)> {
        // A typed value that gives nothing: the shape through the pointer, in the warning color.
        let (to, refused) = match self.typed_point() {
            Ok(point) => (point.or(cursor), None),
            Err(error) => (cursor, Some(error)),
        };
        let (mut overlays, error) = self.shape_toward(to)?;
        if refused.is_some() {
            overlays = overlays
                .into_iter()
                .map(|o| o.colored(OverlayColor::Warning))
                .collect();
        }
        Some((overlays, refused.or(error)))
    }

    /// The preview of the shape with its next point at `to`, and why the walls cannot take it.
    fn shape_toward(&self, to: Option<[f64; 2]>) -> Option<(Vec<ProductOverlay>, Option<Error>)> {
        let chain = self.chain.as_ref()?;
        let shape = chain.shape.drawn?;
        let nothing = Some((Vec::new(), None));
        let mut points = self.points();
        let at = |p: [f64; 2]| Point3::new(p[0], p[1], chain.elevation);
        let (build, _) = self.build()?;
        let flatten = |segments: &[Segment]| {
            let mut points: Vec<Point3> = Vec::new();
            for s in segments {
                points.extend(
                    flatten_edge(s.start, s.end, s.bulge, CHORD)
                        .into_iter()
                        .map(at),
                );
                points.push(at(s.end));
            }
            ProductOverlay::Path {
                points,
                dashed: true,
            }
        };
        if shape == DrawShape::Fillet {
            // Empty space is not a reason before the click.
            let reason = self
                .reason
                .as_ref()
                .filter(|e| e.code() != codes::NO_WALL_AT.code);
            let corner = self.hovered.iter().map(|s| {
                let overlay = flatten(std::slice::from_ref(s));
                if reason.is_some() {
                    overlay.colored(OverlayColor::Warning)
                } else {
                    overlay
                }
            });
            return Some((corner.collect(), reason.map(again)));
        }
        let mut segments = if shape.picks().is_some() {
            let Some(&found) = self.hovered.first() else {
                return nothing;
            };
            match wall_draw::picked_path(found, &build) {
                Ok(segments) if !self.taken => segments,
                Ok(_) => {
                    let outline = flatten(&[found]).colored(OverlayColor::Warning);
                    return Some((vec![outline], Some(Error::new(codes::WALL_THERE))));
                }
                Err(error) => {
                    let outline = flatten(&[found]).colored(OverlayColor::Warning);
                    return Some((vec![outline], Some(error)));
                }
            }
        } else {
            let (Some(to), Some(&last), true) = (to, points.last(), self.asks_point()) else {
                return nothing;
            };
            // Right after a click the pointer is still on the last point: the shape so far stays.
            if !wall_draw::near(last, to) {
                points.push(to);
            }
            let &[first, .., end] = points.as_slice() else {
                return nothing;
            };
            let straight = ProductOverlay::Line {
                from: at(first),
                to: at(end),
            };
            // A path is drawn as far as it goes; the other shapes once their points are there.
            if points.len() < shape.points() {
                return Some((vec![straight], None));
            }
            match wall_draw::path(shape, &points, &build) {
                Ok(segments) => segments,
                Err(error) => {
                    // The shape as drawn, without what the walls cannot take.
                    let bare = Build {
                        offset: 0.0,
                        radius: 0.0,
                        like: wall_draw::template(0.0, [0.0; 2], LocationLine::Center),
                        ..build
                    };
                    let outline = wall_draw::path(shape, &points, &bare)
                        .map_or(straight, |s| flatten(&s))
                        .colored(OverlayColor::Warning);
                    return Some((vec![outline], Some(error)));
                }
            }
        };
        let closed = shape.closed(&points);
        if build.flip && !closed {
            for s in &mut segments {
                std::mem::swap(&mut s.start, &mut s.end);
                s.bulge = -s.bulge;
            }
            segments.reverse();
        }
        Some((
            faces(&segments, &build, closed, chain.elevation, &flatten),
            None,
        ))
    }

    /// The measures of the shape toward `cursor` in one line, as the drawing shows them.
    #[must_use]
    pub fn measure_label(&self, cursor: [f64; 2]) -> Option<String> {
        let measures = self.measures();
        if measures.is_empty() {
            return None;
        }
        // A refused value shows its reason here instead.
        let to = self.typed_point().ok()?.unwrap_or(cursor);
        let written = |m: Measure, value: f64| {
            let (number, unit) = self.shown(m, value)?;
            let space = if m == Measure::Angle { "" } else { " " };
            let mark = if m == Measure::Radius { "R " } else { "" };
            Some(format!("{mark}{number}{space}{unit}"))
        };
        let mut parts: Vec<String> = measures
            .iter()
            .zip(self.measured(to))
            .filter_map(|(m, value)| written(*m, value?))
            .collect();
        if measures == [Measure::Width, Measure::Depth] {
            return Some(parts.join(" × "));
        }
        // The radius of an arc about a center is set by its start.
        if measures.first() == Some(&Measure::Angle)
            && let &[center, start] = self.points().as_slice()
            && let Some(radius) = written(Measure::Radius, length(sub(start, center)))
        {
            parts.insert(0, radius);
        }
        Some(parts.join("  "))
    }

    /// Places the shape with the typed values; the box stays open until the command takes them.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn place_value(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        if self.is_fillet() {
            return self.take_radius(env, run).map(|_| ());
        }
        match self.typed_point() {
            Ok(Some(point)) => self.answer(env, run, point),
            Ok(None) => Ok(()),
            Err(error) => {
                if let Some(typed) = &mut self.typed {
                    typed.refuse(&error);
                }
                Ok(())
            }
        }
    }
}

/// The two faces of the walls along `segments`, and for an open shape the mark of the side that
/// is out.
fn faces(
    segments: &[Segment],
    build: &Build,
    closed: bool,
    elevation: f64,
    flatten: &dyn Fn(&[Segment]) -> ProductOverlay,
) -> Vec<ProductOverlay> {
    let (low, high) = build.like.extent();
    let mut overlays: Vec<ProductOverlay> = [low, high]
        .into_iter()
        .filter_map(|side| shape::offset(segments, side, closed))
        .map(|face| flatten(&face))
        .collect();
    // The walls of a closed shape face out; an open one says which side is out.
    if !closed && let Some(s) = segments.get(segments.len() / 2) {
        // The middle of an arc lies off its chord, to the right for a positive bulge.
        let d = sub(s.end, s.start);
        let off = [d[1] * s.bulge / 2.0, -d[0] * s.bulge / 2.0];
        let shifted = |p: [f64; 2]| [p[0] + off[0], p[1] + off[1]];
        if let Some(cue) = exterior_cue(shifted(s.start), shifted(s.end), high) {
            overlays.push(ProductOverlay::Path {
                points: cue
                    .into_iter()
                    .map(|p| Point3::new(p[0], p[1], elevation))
                    .collect(),
                dashed: false,
            });
        }
    }
    overlays
}

/// The point of an arc that the typed radius, angle or arc length give, on the side of `toward`.
fn typed_arc(
    drawn: DrawShape,
    points: [[f64; 2]; 2],
    toward: [f64; 2],
    value: &dyn Fn(Measure) -> Result<Option<f64>>,
) -> Result<Option<[f64; 2]>> {
    let refused = |code| Err(Error::new(code));
    Ok(Some(match drawn {
        DrawShape::ArcCenter => {
            let [center, start] = points;
            let sweep = match (value(Measure::Angle)?, value(Measure::Length)?) {
                (Some(angle), _) => angle,
                (None, Some(arc)) => arc / length(sub(start, center)),
                (None, None) => return Ok(Some(toward)),
            };
            // The shorter arc is drawn.
            if !(sweep > 0.0 && sweep <= std::f64::consts::PI) {
                return refused(codes::ARC_SWEEP);
            }
            let turn = cross(sub(start, center), sub(toward, center));
            turned(start, center, if turn < 0.0 { -sweep } else { sweep })
        }
        DrawShape::ArcTangent => {
            let [tail, start] = points;
            let span = length(sub(start, tail));
            let d = [(start[0] - tail[0]) / span, (start[1] - tail[1]) / span];
            let v = sub(toward, start);
            let across = cross(d, v);
            let side = if across < 0.0 { -1.0 } else { 1.0 };
            let typed_radius = value(Measure::Radius)?;
            let radius = typed_radius
                .unwrap_or_else(|| length(v).powi(2) / (2.0 * across.abs()).max(f64::MIN_POSITIVE));
            let typed_sweep = match (value(Measure::Angle)?, value(Measure::Length)?) {
                (Some(angle), _) => Some(angle),
                (None, Some(arc)) => Some(arc / radius),
                (None, None) => None,
            };
            if typed_radius.is_none() && typed_sweep.is_none() {
                return Ok(Some(toward));
            }
            let sweep =
                typed_sweep.unwrap_or_else(|| 2.0 * across.abs().atan2(d[0] * v[0] + d[1] * v[1]));
            if !(sweep > 0.0 && sweep < std::f64::consts::TAU) {
                return refused(codes::ARC_SWEEP);
            }
            let center = [
                start[0] - d[1] * side * radius,
                start[1] + d[0] * side * radius,
            ];
            turned(start, center, side * sweep)
        }
        DrawShape::ArcEnds => {
            let [from, to] = points;
            if let Some(radius) = value(Measure::Radius)? {
                // Toward the side of the pointer.
                let arc = shape::Shape::ArcRadius {
                    from,
                    to,
                    radius,
                    side: toward,
                };
                let segment = arc
                    .segments()
                    .and_then(|s| s.first().copied())
                    .ok_or_else(|| Error::new(codes::ARC_RADIUS))?;
                let half = segment.bulge / 2.0;
                return Ok(Some([
                    (from[0] + to[0]) / 2.0 + (to[1] - from[1]) * half,
                    (from[1] + to[1]) / 2.0 - (to[0] - from[0]) * half,
                ]));
            }
            let chord = length(sub(to, from));
            let sweep = match (value(Measure::Angle)?, value(Measure::Length)?) {
                (Some(angle), _) => Some(angle),
                (None, Some(arc)) => sweep_of(chord, arc),
                (None, None) => return Ok(Some(toward)),
            };
            let Some(sweep) = sweep.filter(|s| *s > 0.0 && *s < std::f64::consts::TAU) else {
                return refused(codes::ARC_SWEEP);
            };
            // The middle of the arc, on the side of the pointer.
            let side = if cross(sub(to, from), sub(toward, from)) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let out = side * (sweep / 4.0).tan() / 2.0;
            [
                f64::midpoint(from[0], to[0]) - (to[1] - from[1]) * out,
                f64::midpoint(from[1], to[1]) + (to[0] - from[0]) * out,
            ]
        }
        _ => toward,
    }))
}
