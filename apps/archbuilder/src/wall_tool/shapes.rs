//! The shapes of the wall tool: their buttons in the options strip, the preview and the value box.
//! The walls of a shape are one `archbuilder.wall.draw`.

use arc_app::shell::KeyInput;
use arc_base::math::Point3;
use arc_base::{Dimension, Error, Result};
use arc_command::prompt::{Accept, PromptInput};
use arc_ui::{
    DynamicEvent, DynamicField, OptionControl, ParameterControl, ProductOverlay, PromptControls,
    QuantityField,
};
use archbuilder_commands::wall::WALL_CREATE;
use archbuilder_commands::wall_draw::{self, DEFAULT_SIDES, DrawShape, WALL_DRAW};
use archbuilder_model::floor::flatten_edge;
use archbuilder_model::shape;
use archbuilder_model::units::{UnitKind, UnitSettings};
use archbuilder_model::wall::{JoinStyle, LocationLine, Wall};
use serde_json::{Map, Value};

use super::{Env, Runner, Tool};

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

/// The buttons of the shapes: identifier, label, the label when it is the one in use.
const BUTTONS: [(&str, Option<DrawShape>, &str, &str); 6] = [
    (
        "line",
        None,
        msg(Msg {
            message_id: "ab-wall-shape-line",
        }),
        msg(Msg {
            message_id: "ab-wall-shape-line-now",
        }),
    ),
    (
        "rectangle",
        Some(DrawShape::Rectangle),
        msg(Msg {
            message_id: "ab-wall-shape-rectangle",
        }),
        msg(Msg {
            message_id: "ab-wall-shape-rectangle-now",
        }),
    ),
    (
        "polygon",
        Some(DrawShape::Polygon),
        msg(Msg {
            message_id: "ab-wall-shape-polygon",
        }),
        msg(Msg {
            message_id: "ab-wall-shape-polygon-now",
        }),
    ),
    (
        "outer_polygon",
        Some(DrawShape::PolygonOutside),
        msg(Msg {
            message_id: "ab-wall-shape-polygon-outside",
        }),
        msg(Msg {
            message_id: "ab-wall-shape-polygon-outside-now",
        }),
    ),
    (
        "circle",
        Some(DrawShape::Circle),
        msg(Msg {
            message_id: "ab-wall-shape-circle",
        }),
        msg(Msg {
            message_id: "ab-wall-shape-circle-now",
        }),
    ),
    (
        "center_arc",
        Some(DrawShape::ArcCenter),
        msg(Msg {
            message_id: "ab-wall-shape-arc-center",
        }),
        msg(Msg {
            message_id: "ab-wall-shape-arc-center-now",
        }),
    ),
];

/// The shape a button of the strip names; `Some(None)` is the chain of lines.
pub(super) fn shape_named(text: &str) -> Option<Option<DrawShape>> {
    BUTTONS
        .iter()
        .find(|b| b.0.eq_ignore_ascii_case(text))
        .map(|b| b.1)
}

/// The shape in use and the options only shapes have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeOptions {
    /// The shape; lines in a chain without one.
    pub drawn: Option<DrawShape>,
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
            offset: 0.0,
            radius: 0.0,
            sides: DEFAULT_SIDES,
            join: true,
        }
    }
}

impl ShapeOptions {
    /// Adds the options to the preset of the command that draws, and names the command.
    pub(super) fn preset(&self, preset: &mut Map<String, Value>) -> &'static str {
        let Some(shape) = self.drawn else {
            return WALL_CREATE;
        };
        preset.insert("shape".into(), Value::from(shape.name()));
        preset.insert("offset".into(), Value::from(self.offset));
        preset.insert("radius".into(), Value::from(self.radius));
        preset.insert("sides".into(), Value::from(self.sides));
        preset.insert("join".into(), Value::from(self.join));
        // Only the chain of lines has a start, an arc and a point to close at.
        for key in ["start", "arc", "close_to"] {
            preset.remove(key);
        }
        WALL_DRAW
    }
}

/// The value box: up to two lengths typed after the first point of a shape.
#[derive(Debug)]
pub(super) struct Typed {
    texts: [String; 2],
    count: usize,
    focus: usize,
    field: QuantityField,
    error: Option<Error>,
}

impl Tool {
    /// Draws `shape` from here on, keeping the wall options.
    pub(super) fn choose(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        shape: Option<DrawShape>,
    ) -> Result<()> {
        let Some(chain) = &mut self.chain else {
            return Ok(());
        };
        chain.shape.drawn = shape;
        chain.start = None;
        chain.end = None;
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
        Self::carry(chain, made);
        let number = |key: &str| made.get(key).and_then(Value::as_f64);
        chain.shape.offset = number("offset").unwrap_or(0.0);
        chain.shape.radius = number("radius").unwrap_or(0.0);
        chain.shape.sides = made
            .get("sides")
            .and_then(Value::as_u64)
            .and_then(|s| u32::try_from(s).ok())
            .unwrap_or(DEFAULT_SIDES);
        chain.shape.join = made.get("join").and_then(Value::as_bool).unwrap_or(true);
    }

    /// Adds the shapes to the options strip while the tool runs.
    pub fn controls(&self, controls: &mut PromptControls) {
        let Some(chain) = &self.chain else {
            return;
        };
        for (id, shape, label, now) in BUTTONS {
            if shape == chain.shape.drawn {
                controls.parameters.push(ParameterControl {
                    name: id.to_owned(),
                    label: now.to_owned(),
                    value: String::new(),
                    editable: false,
                    choices: Vec::new(),
                });
            } else {
                controls.options.push(OptionControl {
                    id: id.to_owned(),
                    label: label.to_owned(),
                    shortcut: None,
                });
            }
        }
    }

    /// The points clicked of the shape being drawn.
    fn points(&self) -> Vec<[f64; 2]> {
        self.line
            .active()
            .map(|s| {
                s.answers()
                    .iter()
                    .filter_map(|a| match &a.input {
                        PromptInput::Point(p) => Some([p.x, p.y]),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn asks_point(&self) -> bool {
        self.line
            .active()
            .and_then(|s| s.prompt())
            .is_some_and(|p| p.accepts.iter().any(|a| matches!(a, Accept::Point { .. })))
    }

    /// The preview of the shape being drawn toward `cursor`, or toward the typed values; `None`
    /// for the chain of lines.
    #[must_use]
    pub fn shape_preview(&self, cursor: Option<[f64; 2]>) -> Option<Vec<ProductOverlay>> {
        let chain = self.chain.as_ref()?;
        let shape = chain.shape.drawn?;
        let mut points = self.points();
        let to = self.typed_point().ok().flatten().or(cursor);
        let (Some(to), true) = (to, !points.is_empty() && self.asks_point()) else {
            return Some(Vec::new());
        };
        points.push(to);
        let at = |p: [f64; 2]| Point3::new(p[0], p[1], chain.elevation);
        if points.len() < shape.points() {
            return Some(vec![ProductOverlay::Line {
                from: at(points[0]),
                to: at(to),
            }]);
        }
        let args = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .map(|p| &p.message.args);
        let arg = |name: &str| args.and_then(|a| a.get(name));
        let number = |name: &str, or: f64| arg(name).and_then(|v| v.parse().ok()).unwrap_or(or);
        let sides = arg("sides")
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(chain.shape.sides, |v| {
                format!("{v:.0}").parse().unwrap_or(DEFAULT_SIDES)
            });
        let Some(mut segments) = wall_draw::path(
            shape,
            &points,
            sides,
            number("offset_m", chain.shape.offset),
            number("radius_m", chain.shape.radius),
        ) else {
            return Some(vec![ProductOverlay::Line {
                from: at(points[0]),
                to: at(to),
            }]);
        };
        if arg("flip").is_some_and(|f| f == "true") {
            for s in &mut segments {
                std::mem::swap(&mut s.start, &mut s.end);
                s.bulge = -s.bulge;
            }
            segments.reverse();
        }
        let closed = !matches!(shape, DrawShape::ArcCenter);
        let location = arg("location")
            .and_then(|name| LocationLine::ALL.into_iter().find(|l| l.name() == name))
            .unwrap_or(LocationLine::Center);
        let (low, high) = Wall {
            start: [0.0, 0.0],
            end: [1.0, 0.0],
            thickness: number("thickness_m", chain.thickness),
            core: chain.core,
            height: 1.0,
            base_offset: 0.0,
            location,
            start_join: JoinStyle::Auto,
            end_join: JoinStyle::Auto,
            bulge: 0.0,
            lean: [0.0; 2],
        }
        .extent();
        Some(
            [low, high]
                .into_iter()
                .filter_map(|side| shape::offset(&segments, side, closed))
                .map(|face| {
                    let mut points: Vec<Point3> = Vec::new();
                    for s in face {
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
                })
                .collect(),
        )
    }

    /// Opens the value box when a number is typed after the first point of a shape that takes
    /// lengths; true when the text went into the box.
    pub fn type_value(&mut self, input: &KeyInput, units: UnitSettings, separator: char) -> bool {
        let Some(text) = input
            .text
            .as_deref()
            .filter(|t| t.starts_with(|c: char| c.is_ascii_digit()))
        else {
            return false;
        };
        let count = match self.chain.as_ref().and_then(|c| c.shape.drawn) {
            Some(DrawShape::Rectangle) => 2,
            Some(DrawShape::Polygon | DrawShape::PolygonOutside | DrawShape::Circle) => 1,
            _ => return false,
        };
        if self.typed.is_some() || self.points().len() != 1 || !self.asks_point() {
            return false;
        }
        self.typed = Some(Typed {
            texts: [text.to_owned(), String::new()],
            count,
            focus: 0,
            field: QuantityField {
                decimal_separator: separator,
                range: Some((0.0, f64::MAX)),
                ..QuantityField::new(Dimension::LENGTH, units.format(UnitKind::Length))
            },
            error: None,
        });
        true
    }

    /// The fields of the value box, while it is open.
    #[must_use]
    pub fn value_box(&self) -> Option<Vec<DynamicField>> {
        let typed = self.typed.as_ref()?;
        let labels: [&str; 2] = if typed.count == 2 {
            [
                msg(Msg {
                    message_id: "ab-wall-value-width",
                }),
                msg(Msg {
                    message_id: "ab-wall-value-depth",
                }),
            ]
        } else {
            [
                msg(Msg {
                    message_id: "ab-wall-value-radius",
                }),
                "",
            ]
        };
        Some(
            (0..typed.count)
                .map(|k| DynamicField {
                    label: labels[k].to_owned(),
                    text: typed.texts[k].clone(),
                    unit: typed.field.unit_symbol().to_owned(),
                    locked: !typed.texts[k].is_empty(),
                    focused: k == typed.focus,
                    escape_cancels: true,
                    warning: typed.error.is_some() && k == typed.focus,
                    ..DynamicField::default()
                })
                .collect(),
        )
    }

    /// Applies what the user did in the value box; true when its values are to be placed
    /// ([`Self::place_value`]).
    pub fn value_event(&mut self, event: &DynamicEvent) -> bool {
        let Some(typed) = &mut self.typed else {
            return false;
        };
        match event {
            DynamicEvent::Edited { index, text } => {
                if let Some(slot) = typed.texts.get_mut(*index) {
                    slot.clone_from(text);
                    typed.error = None;
                }
            }
            DynamicEvent::Tab { index } => typed.focus = (index + 1) % typed.count,
            DynamicEvent::Cancel { .. } => self.typed = None,
            DynamicEvent::Enter { .. } => return true,
        }
        false
    }

    /// The second point the typed lengths give, toward the pointer; an empty field takes the
    /// pointer's value.
    fn typed_point(&self) -> Result<Option<[f64; 2]>> {
        let (Some(typed), Some(&[from])) = (&self.typed, self.points().get(..)) else {
            return Ok(None);
        };
        let toward = self.pointer.unwrap_or([from[0] + 1.0, from[1] + 1.0]);
        let (dx, dy) = (toward[0] - from[0], toward[1] - from[1]);
        let value = |k: usize| -> Result<Option<f64>> {
            let text = typed.texts[k].trim();
            if text.is_empty() {
                return Ok(None);
            }
            typed.field.read(text, None).map(|q| Some(q.value()))
        };
        Ok(Some(if typed.count == 2 {
            let along = |typed: Option<f64>, by: f64| match typed {
                Some(v) if by < 0.0 => -v,
                Some(v) => v,
                None => by,
            };
            [
                from[0] + along(value(0)?, dx),
                from[1] + along(value(1)?, dy),
            ]
        } else {
            let Some(radius) = value(0)? else {
                return Ok(Some(toward));
            };
            let length = dx.hypot(dy);
            let unit = if length > 0.0 {
                [dx / length, dy / length]
            } else {
                [1.0, 0.0]
            };
            [from[0] + unit[0] * radius, from[1] + unit[1] * radius]
        }))
    }

    /// Places the shape with the typed values; the box stays open when they do not read.
    ///
    /// # Errors
    /// The errors of the command line.
    pub fn place_value(&mut self, env: &Env<'_>, run: Runner<'_>) -> Result<()> {
        match self.typed_point() {
            Ok(Some(point)) => self.click(env, run, point),
            Ok(None) => Ok(()),
            Err(error) => {
                if let Some(typed) = &mut self.typed {
                    typed.error = Some(error);
                }
                Ok(())
            }
        }
    }
}
