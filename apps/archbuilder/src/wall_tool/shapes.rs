//! The shapes of the wall tool: their buttons in the options strip, the preview and the value box.
//! The walls of a shape are one `archbuilder.wall.draw`.

use arc_app::shell::KeyInput;
use arc_base::math::Point3;
use arc_base::{Dimension, Error, Result};
use arc_command::prompt::{Accept, PromptInput};
use arc_doc::Snapshot;
use arc_ui::{
    DynamicEvent, DynamicField, OptionControl, ParameterControl, ProductOverlay, PromptControls,
    QuantityField,
};
use archbuilder_commands::edit;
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

/// The buttons of the strip, one for each family of shapes.
const FAMILIES: [&str; 6] = [
    msg(Msg {
        message_id: "ab-wall-shape-line",
    }),
    msg(Msg {
        message_id: "ab-wall-shape-rectangle",
    }),
    msg(Msg {
        message_id: "ab-wall-shape-polygon",
    }),
    msg(Msg {
        message_id: "ab-wall-shape-circle",
    }),
    msg(Msg {
        message_id: "ab-wall-shape-arc",
    }),
    msg(Msg {
        message_id: "ab-wall-shape-pick",
    }),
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

const fn variant(
    word: &'static str,
    drawn: Option<DrawShape>,
    chained: bool,
    family: usize,
    now: &'static str,
) -> Variant {
    Variant {
        word,
        drawn,
        chained,
        family,
        now,
    }
}

const VARIANTS: [Variant; 13] = [
    variant(
        "line",
        None,
        true,
        0,
        msg(Msg {
            message_id: "ab-wall-shape-line-now",
        }),
    ),
    variant(
        "single",
        None,
        false,
        0,
        msg(Msg {
            message_id: "ab-wall-shape-single-now",
        }),
    ),
    variant(
        "run",
        Some(DrawShape::Path),
        true,
        0,
        msg(Msg {
            message_id: "ab-wall-shape-run-now",
        }),
    ),
    variant(
        "rectangle",
        Some(DrawShape::Rectangle),
        true,
        1,
        msg(Msg {
            message_id: "ab-wall-shape-rectangle-now",
        }),
    ),
    variant(
        "polygon",
        Some(DrawShape::Polygon),
        true,
        2,
        msg(Msg {
            message_id: "ab-wall-shape-polygon-now",
        }),
    ),
    variant(
        "outer_polygon",
        Some(DrawShape::PolygonOutside),
        true,
        2,
        msg(Msg {
            message_id: "ab-wall-shape-polygon-outside-now",
        }),
    ),
    variant(
        "circle",
        Some(DrawShape::Circle),
        true,
        3,
        msg(Msg {
            message_id: "ab-wall-shape-circle-now",
        }),
    ),
    variant(
        "center_arc",
        Some(DrawShape::ArcCenter),
        true,
        4,
        msg(Msg {
            message_id: "ab-wall-shape-arc-center-now",
        }),
    ),
    variant(
        "end_arc",
        Some(DrawShape::ArcEnds),
        true,
        4,
        msg(Msg {
            message_id: "ab-wall-shape-arc-ends-now",
        }),
    ),
    variant(
        "tangent_arc",
        Some(DrawShape::ArcTangent),
        true,
        4,
        msg(Msg {
            message_id: "ab-wall-shape-arc-tangent-now",
        }),
    ),
    variant(
        "fillet",
        Some(DrawShape::Fillet),
        true,
        4,
        msg(Msg {
            message_id: "ab-wall-shape-fillet-now",
        }),
    ),
    variant(
        "pick_line",
        Some(DrawShape::PickLine),
        true,
        5,
        msg(Msg {
            message_id: "ab-wall-shape-pick-line-now",
        }),
    ),
    variant(
        "pick_face",
        Some(DrawShape::PickFace),
        true,
        5,
        msg(Msg {
            message_id: "ab-wall-shape-pick-face-now",
        }),
    ),
];

/// The shape a word of the strip or the command line names, and whether its walls chain.
pub(super) fn shape_named(text: &str) -> Option<(Option<DrawShape>, bool)> {
    VARIANTS
        .iter()
        .find(|v| v.word.eq_ignore_ascii_case(text))
        .map(|v| (v.drawn, v.chained))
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

/// Where the faces of a wall lie across its baseline.
fn extent(thickness: f64, core: [f64; 2], location: LocationLine) -> (f64, f64) {
    Wall {
        start: [0.0, 0.0],
        end: [1.0, 0.0],
        thickness,
        core,
        height: 1.0,
        base_offset: 0.0,
        location,
        start_join: JoinStyle::Auto,
        end_join: JoinStyle::Auto,
        bulge: 0.0,
        lean: [0.0; 2],
    }
    .extent()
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
        (shape, chained): (Option<DrawShape>, bool),
    ) -> Result<()> {
        let Some(chain) = &mut self.chain else {
            return Ok(());
        };
        chain.shape.drawn = shape;
        chain.shape.chained = chained;
        self.hovered.clear();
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
        // A fillet copies the walls it joins; the options of the next walls stay.
        if chain.shape.drawn == Some(DrawShape::Fillet) {
            return;
        }
        // A wall against a face has that face as its position line; the next walls keep theirs.
        let location = chain.location.clone();
        Self::carry(chain, made);
        if chain.shape.drawn == Some(DrawShape::PickFace) {
            chain.location = location;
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

    /// Adds the shapes to the options strip while the tool runs.
    pub fn controls(&self, controls: &mut PromptControls) {
        let Some(chain) = &self.chain else {
            return;
        };
        let shape = &chain.shape;
        let current = VARIANTS
            .iter()
            .find(|v| v.drawn == shape.drawn && (v.drawn.is_some() || v.chained == shape.chained));
        for (family, label) in FAMILIES.into_iter().enumerate() {
            let mut of_family = VARIANTS.iter().filter(|v| v.family == family);
            // The button of the family in use goes through its ways of drawing.
            let (word, label) = match current.filter(|c| c.family == family) {
                None => match of_family.next() {
                    Some(first) => (first.word, label),
                    None => continue,
                },
                Some(c) => {
                    let next = of_family
                        .clone()
                        .skip_while(|v| v.word != c.word)
                        .nth(1)
                        .or_else(|| of_family.next())
                        .filter(|n| n.word != c.word);
                    match next {
                        Some(next) => (next.word, c.now),
                        None => {
                            controls.parameters.push(ParameterControl {
                                name: c.word.to_owned(),
                                label: c.now.to_owned(),
                                value: String::new(),
                                editable: false,
                                choices: Vec::new(),
                            });
                            continue;
                        }
                    }
                }
            };
            controls.options.push(OptionControl {
                id: word.to_owned(),
                label: label.to_owned(),
                shortcut: None,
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
        let Some((shape, storey, radius)) = self
            .chain
            .as_ref()
            .and_then(|c| Some((c.shape.drawn?, c.storey, c.shape.radius)))
        else {
            return false;
        };
        if let Some(faces) = shape.picks() {
            if let Some((line, beside)) = wall_draw::picked(snapshot, storey, at, reach, faces) {
                self.hovered.push(line);
                self.beside = Some(beside);
            }
        } else if shape == DrawShape::Fillet {
            self.beside = edit::axis_near(snapshot, storey, at, reach);
            // With the first wall picked, the corner the second would give.
            if let (Some(&[first]), Some(other)) = (self.points().get(..), self.beside) {
                let radius = self
                    .line
                    .active()
                    .and_then(|s| s.prompt())
                    .and_then(|p| p.message.args.get("radius_m")?.parse().ok())
                    .unwrap_or(radius);
                let radius = wall_draw::fillet_radius(radius);
                if let Ok(c) = edit::rounded_corner(snapshot, storey, [first, other], radius, reach)
                {
                    let (low, high) = c.walls[0].1.extent();
                    self.hovered.extend(
                        [low, high]
                            .into_iter()
                            .filter_map(|side| shape::offset(&[c.arc], side, false))
                            .flatten(),
                    );
                }
            }
        }
        self.beside.is_some()
    }

    /// The points of the shape being drawn: those it starts from, then those clicked.
    fn points(&self) -> Vec<[f64; 2]> {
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

    /// The preview of the shape being drawn toward `cursor`, or toward the typed values; `None`
    /// for the chain of lines.
    #[must_use]
    pub fn shape_preview(&self, cursor: Option<[f64; 2]>) -> Option<Vec<ProductOverlay>> {
        let chain = self.chain.as_ref()?;
        let shape = chain.shape.drawn?;
        let mut points = self.points();
        let to = self.typed_point().ok().flatten().or(cursor);
        let at = |p: [f64; 2]| Point3::new(p[0], p[1], chain.elevation);
        let args = self
            .line
            .active()
            .and_then(|s| s.prompt())
            .map(|p| &p.message.args);
        let arg = |name: &str| args.and_then(|a| a.get(name));
        let number = |name: &str, or: f64| arg(name).and_then(|v| v.parse().ok()).unwrap_or(or);
        let offset = number("offset_m", chain.shape.offset);
        let dashed = |s: &shape::Segment| {
            let mut points: Vec<Point3> = flatten_edge(s.start, s.end, s.bulge, CHORD)
                .into_iter()
                .map(at)
                .collect();
            points.push(at(s.end));
            ProductOverlay::Path {
                points,
                dashed: true,
            }
        };
        if shape == DrawShape::Fillet {
            return Some(self.hovered.iter().map(&dashed).collect());
        }
        let segments = if shape.picks().is_some() {
            self.hovered
                .first()
                .and_then(|s| wall_draw::picked_path(*s, offset))
        } else {
            let (Some(to), true) = (to, !points.is_empty() && self.asks_point()) else {
                return Some(Vec::new());
            };
            points.push(to);
            // A path is drawn as far as it goes; the other shapes once their points are there.
            if points.len() < shape.points() {
                return Some(vec![ProductOverlay::Line {
                    from: at(points[0]),
                    to: at(to),
                }]);
            }
            let sides = arg("sides")
                .and_then(|v| v.parse::<f64>().ok())
                .map_or(chain.shape.sides, |v| {
                    format!("{v:.0}").parse().unwrap_or(DEFAULT_SIDES)
                });
            wall_draw::path(
                shape,
                &points,
                sides,
                offset,
                number("radius_m", chain.shape.radius),
            )
        };
        let Some(mut segments) = segments else {
            return Some(match (to, points.first()) {
                (Some(to), Some(&from)) => vec![ProductOverlay::Line {
                    from: at(from),
                    to: at(to),
                }],
                _ => Vec::new(),
            });
        };
        if arg("flip").is_some_and(|f| f == "true") {
            for s in &mut segments {
                std::mem::swap(&mut s.start, &mut s.end);
                s.bulge = -s.bulge;
            }
            segments.reverse();
        }
        let closed = shape.closed(&points);
        let location = if shape == DrawShape::PickFace {
            LocationLine::Exterior
        } else {
            arg("location")
                .and_then(|name| LocationLine::ALL.into_iter().find(|l| l.name() == name))
                .unwrap_or(LocationLine::Center)
        };
        let (low, high) = extent(number("thickness_m", chain.thickness), chain.core, location);
        Some(
            [low, high]
                .into_iter()
                .filter_map(|side| shape::offset(&segments, side, closed))
                .flatten()
                .map(|s| dashed(&s))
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
        // How many lengths, typed after how many points.
        let (count, after) = match self.chain.as_ref().and_then(|c| c.shape.drawn) {
            Some(DrawShape::Rectangle) => (2, 1),
            Some(DrawShape::Polygon | DrawShape::PolygonOutside | DrawShape::Circle) => (1, 1),
            Some(DrawShape::ArcEnds) => (1, 2),
            _ => return false,
        };
        if self.typed.is_some() || self.points().len() != after || !self.asks_point() {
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
        let points = self.points();
        let (Some(typed), Some(&from)) = (&self.typed, points.first()) else {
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
        if let Some(&[from, to]) = points.get(..) {
            // The radius of an arc through both ends, bulging to the side of the pointer.
            let Some(radius) = value(0)? else {
                return Ok(Some(toward));
            };
            let arc = shape::Shape::ArcRadius {
                from,
                to,
                radius,
                side: toward,
            };
            let segment = arc
                .segments()
                .and_then(|s| s.first().copied())
                .ok_or_else(|| Error::new(archbuilder_commands::error::codes::WALL_SHAPE))?;
            let half = segment.bulge / 2.0;
            return Ok(Some([
                (from[0] + to[0]) / 2.0 + (to[1] - from[1]) * half,
                (from[1] + to[1]) / 2.0 - (to[0] - from[0]) * half,
            ]));
        }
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
