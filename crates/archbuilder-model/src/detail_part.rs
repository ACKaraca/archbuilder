//! The detail components a project makes itself: lines, regions and masks kept under a name. A
//! placed one stores `own:` and the name, so a change of the component changes every place of it.
//! Also [`Look`], what a component of either sort draws.

use std::collections::BTreeSet;

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::annotation::{Annotation, Kind};
use crate::detail_set::Item;
use crate::detail_shape::{self, Inside, Piece};
use crate::spatial;
use crate::types::{self, PROJECT, project};

/// The longest text the project keeps for its detail components, in bytes.
pub const MAX_BYTES: u64 = 1_048_576;
/// The most components, the most lines of one and the most characters of a name.
pub const MAX_PARTS: usize = 500;
/// The most lines of one component.
pub const MAX_LINES: usize = 2_000;
const MAX_NAME: usize = 100;
/// Before the name in the shape of a placed component.
const PREFIX: &str = "own:";

/// A line of a component, in meters about its middle.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    /// The points; closed when the line encloses something.
    pub points: Vec<[f64; 2]>,
    /// `cover` hides what is behind it and `solid` is filled; nothing for a line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub inside: String,
}

/// A component of the project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// The name.
    pub name: String,
    /// Its lines.
    pub lines: Vec<Line>,
}

/// What a component draws: its usual size and its lines at the size 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The height it is drawn at when none is given, in meters.
    pub size: f64,
    /// The spacing of a repeat, as a multiple of the size.
    pub spacing: f64,
    /// Whether a repeat stacks it.
    pub stacked: bool,
    lines: Vec<Piece>,
}

impl Look {
    /// The lines at the size `size`.
    #[must_use]
    pub fn at(&self, size: f64) -> Vec<Piece> {
        let mut out = self.lines.clone();
        for p in out.iter_mut().flat_map(|p| p.points.iter_mut()) {
            *p = p.map(|v| v * size);
        }
        out
    }
}

/// The shape a placed component of the name `name` stores.
#[must_use]
pub fn key_of(name: &str) -> String {
    format!("{PREFIX}{name}")
}

/// The name in the shape `key` of a component of the project.
#[must_use]
pub fn name_of(key: &str) -> Option<&str> {
    key.strip_prefix(PREFIX)
}

impl Part {
    /// The component `name` of the lines, regions, masks and components among `items`, about their
    /// middle; `None` when there is none among them or they are a single point.
    #[must_use]
    pub fn of(snapshot: &Snapshot, name: &str, items: &[Item]) -> Option<Self> {
        let mut lines: Vec<Line> = items
            .iter()
            .flat_map(|i| {
                if i.kind == Kind::Component.name() {
                    loose(snapshot, i)
                } else {
                    vec![i.clone()]
                }
            })
            .filter_map(|i| line_of(&i))
            .collect();
        let (low, high) = bounds(lines.iter().map(|l| l.points.as_slice()))?;
        let middle = [0, 1].map(|k| f64::midpoint(low[k], high[k]));
        for p in lines.iter_mut().flat_map(|l| l.points.iter_mut()) {
            *p = [p[0] - middle[0], p[1] - middle[1]];
        }
        let part = Self {
            name: name.trim().to_owned(),
            lines,
        };
        part.is_sound().then_some(part)
    }

    /// The lines as detail items about zero, to be changed and kept again.
    #[must_use]
    pub fn items(&self) -> Vec<Item> {
        self.lines.iter().map(item_of).collect()
    }

    /// The size a placed one has when none is given: its height, or its width when it is flat.
    #[must_use]
    pub fn size(&self) -> f64 {
        let Some((low, high)) = bounds(self.lines.iter().map(|l| l.points.as_slice())) else {
            return 0.0;
        };
        let (width, height) = (high[0] - low[0], high[1] - low[1]);
        if height >= detail_shape::SIZE_RANGE.0 {
            height
        } else {
            width
        }
    }

    fn is_sound(&self) -> bool {
        let (least, most) = detail_shape::SIZE_RANGE;
        !self.name.is_empty()
            && self.name.trim() == self.name
            && self.name.chars().count() <= MAX_NAME
            && !self.name.chars().any(char::is_control)
            && (1..=MAX_LINES).contains(&self.lines.len())
            && self.lines.iter().all(|l| {
                l.points.len() > 1
                    && inside(&l.inside).is_some()
                    && l.points.iter().flatten().all(|v| v.abs() <= most)
            })
            && (least..=most).contains(&self.size())
    }

    /// What it draws.
    #[must_use]
    pub fn look(&self) -> Look {
        let size = self.size();
        let width = bounds(self.lines.iter().map(|l| l.points.as_slice()))
            .map_or(size, |(low, high)| high[0] - low[0]);
        Look {
            size,
            // Side by side, with a gap of a fifth.
            spacing: (width / size * 1.2).max(0.1),
            stacked: false,
            lines: self
                .lines
                .iter()
                .map(|l| Piece {
                    points: l.points.iter().map(|p| p.map(|v| v / size)).collect(),
                    inside: inside(&l.inside).unwrap_or(Inside::Open),
                })
                .collect(),
        }
    }
}

fn inside(name: &str) -> Option<Inside> {
    Some(match name {
        "" => Inside::Open,
        "cover" => Inside::Cover,
        "solid" => Inside::Solid,
        _ => return None,
    })
}

fn bounds<'a>(lines: impl Iterator<Item = &'a [[f64; 2]]>) -> Option<([f64; 2], [f64; 2])> {
    lines.flatten().fold(None, |found, p| {
        let (low, high) = found.unwrap_or((*p, *p));
        Some((
            [low[0].min(p[0]), low[1].min(p[1])],
            [high[0].max(p[0]), high[1].max(p[1])],
        ))
    })
}

/// The line of a component that `item` becomes; `None` for a text or a dimension.
fn line_of(item: &Item) -> Option<Line> {
    let inside = if item.kind == Kind::Line.name() {
        ""
    } else if item.kind == Kind::Mask.name() {
        "cover"
    } else if item.kind == Kind::Region.name() {
        if item.text.as_deref() == Some("solid") {
            "solid"
        } else {
            "cover"
        }
    } else {
        return None;
    };
    let mut points = item.points.clone();
    if !inside.is_empty() && points.first() != points.last() {
        points.extend(item.points.first().copied());
    }
    Some(Line {
        points,
        inside: inside.to_owned(),
    })
}

fn item_of(line: &Line) -> Item {
    let mut points = line.points.clone();
    let kind = match line.inside.as_str() {
        "" => Kind::Line,
        _ => Kind::Region,
    };
    if kind == Kind::Region && points.len() > 3 && points.first() == points.last() {
        points.pop();
    }
    Item {
        kind: kind.name().to_owned(),
        points,
        text: match line.inside.as_str() {
            "" => None,
            "solid" => Some("solid".to_owned()),
            _ => Some("none".to_owned()),
        },
        offset: if kind == Kind::Line { 0.25 } else { 0.0 },
        ..Item::default()
    }
}

/// The lines and regions the component `item` draws, as items of their own.
#[must_use]
pub fn loose(snapshot: &Snapshot, item: &Item) -> Vec<Item> {
    let Some(look) = item.text.as_deref().and_then(|key| look(snapshot, key)) else {
        return Vec::new();
    };
    let places = places(&look, &item.points, item.offset, item.wrap);
    let pieces = look.at(item.offset.abs());
    places
        .into_iter()
        .flat_map(|(at, angle)| {
            let (sin, cos) = (angle + item.rotation).sin_cos();
            pieces.iter().map(move |p| {
                item_of(&Line {
                    points: p
                        .points
                        .iter()
                        .map(|q| {
                            [
                                at[0] + q[0] * cos - q[1] * sin,
                                at[1] + q[0] * sin + q[1] * cos,
                            ]
                        })
                        .collect(),
                    inside: match p.inside {
                        Inside::Open => "",
                        Inside::Cover => "cover",
                        Inside::Solid => "solid",
                    }
                    .to_owned(),
                })
            })
        })
        .take(crate::detail_set::MAX_ITEMS)
        .collect()
}

/// Where a component stands and which way: at its one point, or along its points.
#[must_use]
pub fn places(
    look: &Look,
    points: &[[f64; 2]],
    size: f64,
    spacing: Option<f64>,
) -> Vec<([f64; 2], f64)> {
    match points {
        [] => Vec::new(),
        [at] => vec![(*at, 0.0)],
        path => detail_shape::along(
            path,
            spacing.unwrap_or(look.spacing * size.abs()),
            look.stacked,
        ),
    }
}

/// Whether `parts` can be kept: sound ones, each name only once.
#[must_use]
pub fn sound(parts: &[Part]) -> bool {
    let mut seen = BTreeSet::new();
    parts.len() <= MAX_PARTS && parts.iter().all(|p| p.is_sound() && seen.insert(&p.name))
}

/// The components of the project, by name.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Part> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::DETAIL_PARTS)?).ok())
        .filter(|p: &Vec<Part>| sound(p))
        .unwrap_or_default()
}

/// What the shape `key` draws: one of [`detail_shape::SHAPES`] or a component of the project;
/// `None` when there is none.
#[must_use]
pub fn look(snapshot: &Snapshot, key: &str) -> Option<Look> {
    if let Some(name) = name_of(key) {
        return Some(all(snapshot).into_iter().find(|p| p.name == name)?.look());
    }
    let shape = detail_shape::of_key(key)?;
    Some(Look {
        size: shape.size,
        spacing: shape.spacing,
        stacked: shape.stacked,
        lines: detail_shape::pieces(shape.key, 1.0),
    })
}

/// How many placed components have the shape `key`.
#[must_use]
pub fn used(snapshot: &Snapshot, key: &str) -> usize {
    spatial::objects(snapshot, types::ANNOTATION)
        .iter()
        .filter_map(|o| Annotation::from_values(&o.values))
        .filter(|a| a.kind == Kind::Component && a.text.as_deref() == Some(key))
        .count()
}
