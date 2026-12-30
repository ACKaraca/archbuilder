//! Ready starts of an in-place session: a few numbers give the forms of a wall, a tower, a shell
//! or a piece of furniture. What they give are ordinary forms ([`super::forming`]) that are pulled
//! and drawn again like any other; the numbers are not kept.
//!
//! A start stands on the plane it is put on: its x axis is the length, its y axis the depth, and
//! it grows out of the plane. Its first corner or its middle is the origin.

use arc_base::{Error, Result};

use super::def::{Definition, FormFrame, FormKind};
use super::eval::Outline;
use super::forming::{self, Drawing, Shape};
use crate::error::codes;

type P = [f64; 2];

/// What a number of a start measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// Meters.
    Length,
    /// Radians.
    Angle,
    /// Pieces.
    Count,
    /// A part of one.
    Part,
}

/// A number a start takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Number {
    /// Its word.
    pub id: &'static str,
    /// What it measures.
    pub measure: Measure,
    /// What it is when nothing is said.
    pub usual: f64,
    /// The least and the greatest.
    pub range: (f64, f64),
}

/// A ready start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Start {
    /// Its word.
    pub id: &'static str,
    /// The numbers it takes, in order.
    pub numbers: &'static [Number],
}

const fn length(id: &'static str, usual: f64, low: f64, high: f64) -> Number {
    Number {
        id,
        measure: Measure::Length,
        usual,
        range: (low, high),
    }
}

const fn count(id: &'static str, usual: f64, high: f64) -> Number {
    Number {
        id,
        measure: Measure::Count,
        usual,
        range: (1.0, high),
    }
}

const fn angle(id: &'static str, usual: f64, most: f64) -> Number {
    Number {
        id,
        measure: Measure::Angle,
        usual,
        range: (-most, most),
    }
}

const fn part(id: &'static str, usual: f64, low: f64, high: f64) -> Number {
    Number {
        id,
        measure: Measure::Part,
        usual,
        range: (low, high),
    }
}

const DEGREE: f64 = std::f64::consts::PI / 180.0;
const LENGTH: Number = length("length", 4.0, 0.2, 200.0);
const HEIGHT: Number = length("height", 3.0, 0.1, 100.0);
const THICKNESS: Number = length("thickness", 0.25, 0.02, 5.0);

/// Every ready start.
pub const STARTS: [Start; 11] = [
    Start {
        id: "leaning_wall",
        numbers: &[
            LENGTH,
            HEIGHT,
            THICKNESS,
            angle("lean", 12.0 * DEGREE, 60.0 * DEGREE),
        ],
    },
    Start {
        id: "tapered_wall",
        numbers: &[
            LENGTH,
            HEIGHT,
            length("bottom", 0.6, 0.02, 10.0),
            length("top", 0.2, 0.02, 10.0),
        ],
    },
    Start {
        id: "wave_wall",
        numbers: &[
            length("length", 6.0, 0.5, 200.0),
            HEIGHT,
            THICKNESS,
            length("wave", 0.5, 0.01, 20.0),
            count("waves", 2.0, 40.0),
        ],
    },
    Start {
        id: "opening_wall",
        numbers: &[
            length("length", 6.0, 0.5, 200.0),
            HEIGHT,
            THICKNESS,
            count("openings", 5.0, 60.0),
            part("open", 0.5, 0.05, 0.95),
            length("sill", 0.9, 0.0, 50.0),
            length("clear", 1.2, 0.05, 50.0),
            part("depth", 1.0, 0.05, 1.0),
        ],
    },
    Start {
        id: "twisted_tower",
        numbers: &[
            length("width", 1.0, 0.05, 200.0),
            length("depth", 1.0, 0.05, 200.0),
            length("height", 6.0, 0.1, 1000.0),
            angle("twist", 90.0 * DEGREE, 1080.0 * DEGREE),
            part("top", 0.7, 0.05, 3.0),
        ],
    },
    Start {
        id: "shell",
        numbers: &[
            length("span", 6.0, 0.5, 100.0),
            length("length", 4.0, 0.2, 200.0),
            length("rise", 1.5, 0.05, 50.0),
            length("thickness", 0.12, 0.02, 2.0),
            length("above", 2.4, 0.0, 50.0),
        ],
    },
    Start {
        id: "bench",
        numbers: &[
            length("length", 1.8, 0.3, 50.0),
            length("depth", 0.4, 0.1, 5.0),
            length("height", 0.45, 0.1, 2.0),
            length("thickness", 0.06, 0.01, 0.5),
        ],
    },
    Start {
        id: "table",
        numbers: &[
            length("length", 1.8, 0.3, 20.0),
            length("depth", 0.9, 0.3, 10.0),
            length("height", 0.75, 0.2, 2.0),
            length("thickness", 0.04, 0.01, 0.3),
            length("leg", 0.07, 0.02, 0.5),
        ],
    },
    Start {
        id: "shelf",
        numbers: &[
            length("length", 1.2, 0.2, 20.0),
            length("depth", 0.3, 0.05, 3.0),
            length("height", 2.0, 0.2, 10.0),
            length("thickness", 0.02, 0.005, 0.2),
            count("shelves", 5.0, 40.0),
        ],
    },
    Start {
        id: "reception",
        numbers: &[
            length("length", 3.0, 0.5, 30.0),
            length("depth", 0.7, 0.2, 3.0),
            length("height", 1.1, 0.5, 2.0),
            length("bow", 0.5, 0.0, 10.0),
            length("thickness", 0.05, 0.01, 0.3),
        ],
    },
    Start {
        id: "planter",
        numbers: &[
            length("width", 1.0, 0.1, 20.0),
            length("height", 0.6, 0.1, 5.0),
            length("thickness", 0.06, 0.01, 1.0),
            part("foot", 0.7, 0.2, 1.5),
        ],
    },
];

/// The start named `id`.
#[must_use]
pub fn find(id: &str) -> Option<&'static Start> {
    STARTS.iter().find(|s| s.id == id)
}

/// A form of a start.
struct Piece {
    drawing: Drawing,
    shape: Shape,
    void: bool,
    material: &'static str,
}

fn outline(points: Vec<P>) -> Outline {
    Outline {
        bulges: vec![0.0; points.len()],
        points,
        open: false,
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Outline {
    outline(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
}

fn drawn(loops: Vec<Outline>, start: f64, end: f64) -> Piece {
    Piece {
        drawing: Drawing {
            frame: FormFrame::default(),
            loops,
        },
        shape: Shape::Extrusion {
            start,
            end,
            taper: 1.0,
            twist: 0.0,
        },
        void: false,
        material: "body",
    }
}

/// The plane across the length: the first coordinate goes along the depth and the second up.
const ACROSS: FormFrame = FormFrame {
    at: [0.0; 3],
    x: [0.0, 1.0, 0.0],
    y: [0.0, 0.0, 1.0],
    z: [1.0, 0.0, 0.0],
};
/// The plane of the length and the height, whose way out goes along the depth.
const FACING: FormFrame = FormFrame {
    at: [0.0; 3],
    x: [-1.0, 0.0, 0.0],
    y: [0.0, 0.0, 1.0],
    z: [0.0, 1.0, 0.0],
};

fn standing(frame: FormFrame, loops: Vec<Outline>, start: f64, end: f64) -> Piece {
    let mut piece = drawn(loops, start, end);
    piece.drawing.frame = frame;
    piece
}

/// The forms of the start `id` for `v`, its numbers in order.
#[allow(clippy::too_many_lines, reason = "one arm per start")]
fn pieces(id: &str, v: &[f64]) -> Option<Vec<Piece>> {
    Some(match (id, v) {
        ("leaning_wall", [l, h, t, lean]) => {
            let over = h * lean.tan();
            let section = outline(vec![[0.0, 0.0], [*t, 0.0], [t + over, *h], [over, *h]]);
            vec![standing(ACROSS, vec![section], 0.0, *l)]
        }
        ("tapered_wall", [l, h, bottom, top]) => {
            let m = bottom / 2.0;
            let section = outline(vec![
                [0.0, 0.0],
                [*bottom, 0.0],
                [m + top / 2.0, *h],
                [m - top / 2.0, *h],
            ]);
            vec![standing(ACROSS, vec![section], 0.0, *l)]
        }
        ("wave_wall", [l, h, t, wave, waves]) => {
            // Half waves of one arc each, bent one way and the other: they meet without a corner.
            let half = l / (waves * 2.0);
            let bulge = wave / 2.0 / (half / 2.0);
            let mut path = Outline {
                open: true,
                ..Outline::default()
            };
            let mut k = 0.0;
            while k <= waves * 2.0 {
                path.points.push([k * half, 0.0]);
                path.bulges
                    .push(if k % 2.0 == 0.0 { bulge } else { -bulge });
                k += 1.0;
            }
            vec![Piece {
                drawing: Drawing {
                    frame: FormFrame::default(),
                    loops: vec![path],
                },
                shape: Shape::Sweep {
                    section: vec![rect(-t / 2.0, 0.0, *t, *h)],
                    end: None,
                    rise: 0.0,
                },
                void: false,
                material: "body",
            }]
        }
        ("opening_wall", [l, h, t, openings, open, sill, clear, depth]) => {
            let mut out = vec![drawn(vec![rect(0.0, 0.0, *l, *t)], 0.0, *h)];
            let step = l / openings;
            let wide = step * open;
            // A niche ends within the wall, an opening goes past both of its sides.
            let deep = if *depth >= 1.0 { t + 0.1 } else { t * depth };
            let mut k = 0.0;
            while k < *openings {
                let x = step * (k + 0.5) - wide / 2.0;
                out.push(Piece {
                    void: true,
                    ..drawn(vec![rect(x, -0.1, wide, deep + 0.1)], *sill, sill + clear)
                });
                k += 1.0;
            }
            out
        }
        ("twisted_tower", [w, d, h, twist, top]) => {
            let mut one = drawn(vec![rect(-w / 2.0, -d / 2.0, *w, *d)], 0.0, *h);
            one.shape = Shape::Extrusion {
                start: 0.0,
                end: *h,
                taper: *top,
                twist: *twist,
            };
            vec![one]
        }
        ("shell", [span, l, rise, t, above]) => {
            // Two arcs of one middle: the thickness is the same all along.
            let half = span / 2.0;
            let radius = (half * half + rise * rise) / (2.0 * rise);
            let turn = (half / radius).clamp(-1.0, 1.0).asin();
            let turn = if *rise > half {
                std::f64::consts::PI - turn
            } else {
                turn
            };
            let bulge = (turn / 2.0).tan();
            let middle = above + rise - radius;
            let at = |r: f64, side: f64| [side * r * turn.sin(), middle + r * turn.cos()];
            let section = Outline {
                points: vec![
                    at(radius, -1.0),
                    at(radius + t, -1.0),
                    at(radius + t, 1.0),
                    at(radius, 1.0),
                ],
                bulges: vec![0.0, -bulge, 0.0, bulge],
                open: false,
            };
            vec![standing(FACING, vec![section], 0.0, *l)]
        }
        ("bench", [l, d, h, t]) => {
            let foot = (l * 0.08).max(*t);
            vec![
                drawn(vec![rect(0.0, 0.0, *l, *d)], h - t, *h),
                drawn(vec![rect(foot, d * 0.1, *t, d * 0.8)], 0.0, h - t),
                drawn(vec![rect(l - foot - t, d * 0.1, *t, d * 0.8)], 0.0, h - t),
            ]
        }
        ("table", [l, d, h, t, leg]) => {
            let inset = leg * 0.5;
            let mut out = vec![drawn(vec![rect(0.0, 0.0, *l, *d)], h - t, *h)];
            for x in [inset, l - inset - leg] {
                for y in [inset, d - inset - leg] {
                    out.push(drawn(vec![rect(x, y, *leg, *leg)], 0.0, h - t));
                }
            }
            out
        }
        ("shelf", [l, d, h, t, shelves]) => {
            let mut out = vec![
                drawn(vec![rect(0.0, 0.0, *t, *d)], 0.0, *h),
                drawn(vec![rect(l - t, 0.0, *t, *d)], 0.0, *h),
            ];
            let gap = if *shelves > 1.0 {
                (h - t) / (shelves - 1.0)
            } else {
                0.0
            };
            let mut k = 0.0;
            while k < *shelves {
                let z = gap * k;
                out.push(drawn(vec![rect(*t, 0.0, l - 2.0 * t, *d)], z, z + t));
                k += 1.0;
            }
            out
        }
        ("reception", [l, d, h, bow, t]) => {
            let path = Outline {
                points: vec![[0.0, 0.0], [*l, 0.0]],
                bulges: vec![2.0 * bow / l, 0.0],
                open: true,
            };
            let along = |section: Outline, material| Piece {
                drawing: Drawing {
                    frame: FormFrame::default(),
                    loops: vec![path.clone()],
                },
                shape: Shape::Sweep {
                    section: vec![section],
                    end: None,
                    rise: 0.0,
                },
                void: false,
                material,
            };
            // The front, the board to work at and the ledge over the front.
            let work = (h - 0.36).max(h * 0.5);
            vec![
                along(rect(0.0, 0.0, *t, h - t), "body"),
                along(rect(t - d, work, d - t, *t), "top"),
                along(
                    rect(
                        -0.25_f64.min(d / 2.0),
                        h - t,
                        0.25_f64.min(d / 2.0) + t + 0.05,
                        *t,
                    ),
                    "top",
                ),
            ]
        }
        ("planter", [w, h, t, foot]) => {
            let (top, low) = (w / 2.0, w / 2.0 * foot);
            // Half of the section, up and out: turned about its left side.
            let lean = (top - low) / h;
            let section = outline(vec![
                [0.0, 0.0],
                [low, 0.0],
                [top, *h],
                [top - t, *h],
                [low - t + lean * t, *t],
                [0.0, *t],
            ]);
            vec![Piece {
                drawing: Drawing {
                    frame: FormFrame {
                        at: [0.0; 3],
                        x: [1.0, 0.0, 0.0],
                        y: [0.0, 0.0, 1.0],
                        z: [0.0, -1.0, 0.0],
                    },
                    loops: vec![section],
                },
                shape: Shape::Revolve {
                    axis: [[0.0, 0.0], [0.0, 1.0]],
                    from: 0.0,
                    angle: std::f64::consts::TAU,
                },
                void: false,
                material: "body",
            }]
        }
        _ => return None,
    })
}

/// The numbers a start takes when nothing is said.
#[must_use]
pub fn usual(start: &Start) -> Vec<f64> {
    start.numbers.iter().map(|n| n.usual).collect()
}

/// Adds the forms of the start `id` for `values` on `plane`; their keys.
///
/// # Errors
/// `ab.family.form_failed` for numbers that make no body or are out of their range; `def` is then
/// as it was.
pub fn put(
    def: &mut Definition,
    id: &str,
    values: &[f64],
    plane: &FormFrame,
) -> Result<Vec<String>> {
    let refused = |reason: &str| {
        Error::new(codes::FAMILY_FORM)
            .with_arg("form", id)
            .with_arg("reason", reason)
    };
    let start = find(id).ok_or_else(|| refused("start"))?;
    let within = start.numbers.len() == values.len()
        && start
            .numbers
            .iter()
            .zip(values)
            .all(|(n, v)| (n.range.0..=n.range.1).contains(v));
    if !within {
        return Err(refused("value"));
    }
    let values: Vec<f64> = start
        .numbers
        .iter()
        .zip(values)
        .map(|(n, v)| {
            if n.measure == Measure::Count {
                v.round()
            } else {
                *v
            }
        })
        .collect();
    let mut new = def.clone();
    let mut keys = Vec::new();
    for piece in pieces(id, &values).ok_or_else(|| refused("start"))? {
        let kind = if piece.void {
            FormKind::Void
        } else {
            FormKind::Solid
        };
        let drawing = Drawing {
            frame: piece.drawing.frame.within(plane),
            loops: piece.drawing.loops,
        };
        keys.extend(forming::add(
            &mut new,
            &drawing,
            &piece.shape,
            kind,
            piece.material,
        )?);
    }
    // The voids of a start cut nothing but it.
    let others: Vec<String> = def
        .forms
        .iter()
        .filter(|f| f.kind == FormKind::Solid)
        .map(|f| f.key.clone())
        .collect();
    for f in &mut new.forms {
        if f.kind == FormKind::Void && keys.contains(&f.key) {
            f.spares.clone_from(&others);
        }
    }
    *def = new;
    Ok(keys)
}
