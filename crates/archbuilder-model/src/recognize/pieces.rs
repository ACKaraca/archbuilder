//! Furniture and fixtures: from the names of the blocks a drawing inserts, and from the size of
//! what is drawn on a layer of furniture.

use super::{P, Wall, far};

/// What a family is called in drawings, and the width and depth it is usually drawn with. The
/// first name found counts, so narrower names stand before wider ones.
const FAMILIES: [(&str, [f64; 2], &[&str]); 23] = [
    (
        "nightstand",
        [0.45, 0.4],
        &["KOMODIN", "NIGHTSTAND", "BEDSIDE"],
    ),
    ("tv_unit", [1.6, 0.4], &["TV", "TELEVIZYON"]),
    ("washing_machine", [0.6, 0.6], &["CAMASIR", "WASHER"]),
    ("dishwasher", [0.6, 0.6], &["BULASIK", "DISHWASH"]),
    ("urinal", [0.35, 0.35], &["PISUAR", "URINAL"]),
    ("wc", [0.38, 0.68], &["WC", "KLOZET", "TUVALET", "TOILET"]),
    ("washbasin", [0.6, 0.46], &["LAVABO", "BASIN", "LAVATORY"]),
    ("shower", [0.9, 0.9], &["DUS", "SHOWER"]),
    ("bathtub", [1.7, 0.75], &["KUVET", "BATH", "TUB"]),
    ("sink_unit", [0.8, 0.6], &["EVYE", "SINK"]),
    (
        "cooker",
        [0.6, 0.6],
        &["OCAK", "FIRIN", "COOK", "STOVE", "OVEN"],
    ),
    (
        "refrigerator",
        [0.6, 0.65],
        &["BUZDOLAB", "FRIDGE", "REFRIG"],
    ),
    ("bookshelf", [0.8, 0.3], &["KITAPLIK", "BOOK"]),
    (
        "wardrobe",
        [1.2, 0.6],
        &[
            "GARDIROP", "GARDROP", "DOLAP", "DOLAB", "WARDROBE", "CLOSET",
        ],
    ),
    ("coffee_table", [1.1, 0.6], &["SEHPA", "COFFEE"]),
    ("office_chair", [0.6, 0.6], &["OFIS KOLT", "OFFICE CH"]),
    ("armchair", [0.85, 0.85], &["BERJER", "ARMCHAIR", "TEKLI"]),
    (
        "sofa_three",
        [2.2, 0.9],
        &["KANEPE", "KOLTUK", "SOFA", "COUCH"],
    ),
    ("chair", [0.45, 0.5], &["SANDALYE", "CHAIR"]),
    (
        "desk",
        [1.4, 0.7],
        &["CALISMA MASA", "CALISMA_MASA", "DESK"],
    ),
    ("dining_table", [1.6, 0.9], &["MASA", "TABLE"]),
    ("dresser", [1.0, 0.5], &["SIFONYER", "DRESSER"]),
    ("bed_double", [1.6, 2.0], &["YATAK", "BED"]),
];

/// Other sizes of what one word names: the widest that is not the first family's any more.
const NARROWER: [(&str, f64, &str, [f64; 2]); 3] = [
    ("bed_double", 1.3, "bed_single", [0.9, 2.0]),
    ("sofa_three", 1.2, "armchair", [0.85, 0.85]),
    ("sofa_three", 1.9, "sofa_two", [1.6, 0.9]),
];

/// The least and the most of a length, in meters.
type Range = (f64, f64);

/// What can be told by its size alone: the family, its widths and its depths.
const SIZES: [(&str, Range, Range); 5] = [
    ("bed_double", (1.35, 1.9), (1.9, 2.3)),
    ("bed_single", (0.8, 1.2), (1.85, 2.2)),
    ("bathtub", (1.45, 1.9), (0.65, 0.85)),
    ("sofa_three", (1.9, 2.7), (0.86, 1.1)),
    ("wc", (0.34, 0.42), (0.55, 0.78)),
];

/// `text` in capitals without the marks of Turkish letters.
fn plain(text: &str) -> String {
    text.to_uppercase()
        .chars()
        .map(|c| match c {
            'İ' | 'I' | 'ı' => 'I',
            'Ş' => 'S',
            'Ç' => 'C',
            'Ğ' => 'G',
            'Ü' => 'U',
            'Ö' => 'O',
            c => c,
        })
        // The dot of a small i that became a capital.
        .filter(|c| *c != '\u{307}')
        .collect()
}

/// The family of the library that the name of a block tells.
#[must_use]
pub fn family_of(block: &str) -> Option<&'static str> {
    let name = plain(block);
    FAMILIES
        .iter()
        .find(|(_, _, words)| {
            words.iter().any(|w| {
                // A short word stands alone; a longer one can be part of another.
                if w.len() > 3 {
                    name.contains(w)
                } else {
                    name.split(|c: char| !c.is_alphabetic()).any(|t| t == *w)
                }
            })
        })
        .map(|(family, ..)| *family)
}

/// A piece of furniture as it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Drawn {
    /// The family its name tells.
    pub family: Option<&'static str>,
    /// The turn of its sides.
    pub angle: f64,
    /// Its points.
    pub points: Vec<P>,
}

/// A piece of furniture or a fixture.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The family of the library.
    pub family: &'static str,
    /// Its front left corner.
    pub at: P,
    /// Its turn in radians, 0 with its back up the plan.
    pub rotation: f64,
    /// Whether a name tells it, and not its size.
    pub sure: bool,
}

/// The piece that `drawn` shows beside `walls`.
pub(super) fn piece(drawn: &Drawn, walls: &[Wall]) -> Option<Piece> {
    let (s, c) = drawn.angle.sin_cos();
    let mut span = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    for p in &drawn.points {
        for (range, v) in span
            .iter_mut()
            .zip([p[0] * c + p[1] * s, p[1] * c - p[0] * s])
        {
            *range = (range.0.min(v), range.1.max(v));
        }
    }
    let [w, d] = span.map(|r| r.1 - r.0);
    if !(0.2..6.0).contains(&w) || !(0.2..6.0).contains(&d) {
        return None;
    }
    let middle = span.map(|r| r.0.midpoint(r.1));
    let (family, size, sure) = if let Some(told) = drawn.family {
        let (mut family, mut size, _) = *FAMILIES.iter().find(|f| f.0 == told)?;
        // The width of a bed is its shorter side, that of a sofa its longer one.
        let width = if size[0] < size[1] {
            w.min(d)
        } else {
            w.max(d)
        };
        if let Some(n) = NARROWER.iter().find(|n| n.0 == told && width < n.1) {
            (family, size) = (n.2, n.3);
        }
        (family, size, true)
    } else {
        let fits = |w: f64, d: f64| {
            SIZES
                .iter()
                .find(|(_, ws, ds)| (ws.0..=ws.1).contains(&w) && (ds.0..=ds.1).contains(&d))
        };
        let family = fits(w, d).or_else(|| fits(d, w))?.0;
        let size = NARROWER
            .iter()
            .find(|n| n.2 == family)
            .map(|n| n.3)
            .or_else(|| FAMILIES.iter().find(|f| f.0 == family).map(|f| f.1))?;
        (family, size, false)
    };
    // Something much larger is a group of things, or another thing of that name.
    let ratio = (w * d) / (size[0] * size[1]);
    if !(0.3..=5.0).contains(&ratio) {
        return None;
    }
    // Along the sides of the box, or across them.
    let across = (w - size[0]).abs() + (d - size[1]).abs()
        > (d - size[0]).abs() + (w - size[1]).abs() + 0.02;
    let quarter = std::f64::consts::FRAC_PI_2;
    let world = |x: f64, y: f64| [x * c - y * s, x * s + y * c];
    let center = world(middle[0], middle[1]);
    let near_square = (w - d).abs() < 0.12 && (size[0] - size[1]).abs() < 0.12;
    let turns: &[f64] = match (near_square, across) {
        (true, _) => &[0.0, 1.0, 2.0, 3.0],
        (false, false) => &[0.0, 2.0],
        (false, true) => &[1.0, 3.0],
    };
    // The back stands where the nearest wall is.
    let depth_of = |t: f64| if t % 2.0 == 0.0 { d } else { w };
    let back = |t: f64| {
        let (sin, cos) = (drawn.angle + t * quarter).sin_cos();
        let half = depth_of(t) / 2.0;
        [center[0] - sin * half, center[1] + cos * half]
    };
    let gap = |p: P| {
        walls
            .iter()
            .filter(|w| w.reaches(p, 1.5))
            .map(|w| to_line(w, p) - w.thickness / 2.0)
            .fold(1.5, f64::min)
    };
    let turn = turns
        .iter()
        .copied()
        .min_by(|a, b| gap(back(*a)).total_cmp(&gap(back(*b))))?;
    let rotation = drawn.angle + turn * quarter;
    let (sin, cos) = rotation.sin_cos();
    let b = back(turn);
    // From the middle of the back to the front left corner.
    let (x, y) = (-size[0] / 2.0, -size[1]);
    Some(Piece {
        family,
        at: [b[0] + x * cos - y * sin, b[1] + x * sin + y * cos],
        rotation: rotation.rem_euclid(std::f64::consts::TAU),
        sure,
    })
}

fn to_line(wall: &Wall, p: P) -> f64 {
    if let Some((center, r)) = wall.circle() {
        return (far(p, center) - r).abs();
    }
    let length = far(wall.start, wall.end).max(1.0e-9);
    let d = super::sub(wall.end, wall.start);
    let v = super::sub(p, wall.start);
    let along = ((v[0] * d[0] + v[1] * d[1]) / length).clamp(0.0, length);
    far(p, wall.point(along))
}

/// The lines `loose` of a layer of furniture as things: what touches is one, with the turn
/// `angle`.
pub(super) fn things(loose: &[&[P]], angle: f64) -> Vec<Drawn> {
    const MOST: usize = 4000;
    if loose.len() > MOST {
        return Vec::new();
    }
    let boxed = |points: &[P]| {
        points.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        )
    };
    let mut groups: Vec<([f64; 4], Vec<P>)> = Vec::new();
    for line in loose {
        let mut own = (boxed(line), line.to_vec());
        // A group that grew can touch others.
        loop {
            let near = |b: &[f64; 4]| {
                let o = own.0;
                b[0] < o[2] + 0.01 && o[0] < b[2] + 0.01 && b[1] < o[3] + 0.01 && o[1] < b[3] + 0.01
            };
            let Some(k) = groups.iter().position(|g| near(&g.0)) else {
                break;
            };
            let other = groups.swap_remove(k);
            own.1.extend(other.1);
            own.0 = [
                own.0[0].min(other.0[0]),
                own.0[1].min(other.0[1]),
                own.0[2].max(other.0[2]),
                own.0[3].max(other.0[3]),
            ];
        }
        groups.push(own);
    }
    groups
        .into_iter()
        .map(|(_, points)| Drawn {
            family: None,
            angle,
            points,
        })
        .collect()
}
