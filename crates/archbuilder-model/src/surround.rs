//! The surround of a door or a window: jambs, a head and a sill that stand out from the wall around
//! its opening, with a cornice or a pediment over them and a keystone. The door or window keeps it
//! as text, so it moves and grows with it.

use arc_base::Result;
use arc_geom::Polyhedron;
use serde::{Deserialize, Serialize};

use crate::dormer::thick;
use crate::insert::{Arch, Axes, Insert, Kind};

/// The longest text of a surround, in bytes.
pub const MAX_BYTES: u64 = 256;
/// The widths of its jambs and its head, in meters.
pub const WIDTH_RANGE: (f64, f64) = (0.03, 0.6);
/// How far it can stand out, in meters.
pub const DEPTH_RANGE: (f64, f64) = (0.005, 0.3);
/// How far the sill and the cornice stand out farther, at the front and at the ends.
const LEDGE: f64 = 0.03;
const SILL_HEIGHT: f64 = 0.08;
const CORNICE: f64 = 0.06;
/// The rise of a pediment for its length.
const PITCH: f64 = 0.18;
/// Faces of two pieces are never in one plane, or they would flicker.
const APART: f64 = 0.004;

type P = [f64; 2];

/// What stands over the head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Top {
    /// Nothing.
    #[default]
    Plain,
    /// A ledge.
    Cornice,
    /// A ledge with a low gable on it.
    Pediment,
}

/// The faces of the wall it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Faces {
    /// The exterior face.
    #[default]
    Outside,
    /// The interior face.
    Inside,
    /// Both faces.
    Both,
}

/// A surround, lengths in meters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surround {
    /// The width of its jambs and its head.
    pub width: f64,
    /// How far it stands out from the wall.
    pub depth: f64,
    /// What stands over the head.
    #[serde(default)]
    pub top: Top,
    /// Whether a window has a sill.
    #[serde(default)]
    pub sill: bool,
    /// Whether the head has a keystone.
    #[serde(default)]
    pub keystone: bool,
    /// The faces it is on.
    #[serde(default)]
    pub faces: Faces,
}

impl Default for Surround {
    fn default() -> Self {
        Self {
            width: 0.12,
            depth: 0.03,
            top: Top::Plain,
            sill: true,
            keystone: false,
            faces: Faces::Outside,
        }
    }
}

impl Surround {
    /// Whether its sizes can be built.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, r: (f64, f64)| (r.0..=r.1).contains(&v);
        within(self.width, WIDTH_RANGE) && within(self.depth, DEPTH_RANGE)
    }

    /// The surround of a text.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text).ok().filter(Self::valid)
    }

    /// The text of it.
    #[must_use]
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Its pieces around an opening: the outline along and up the wall and how far each stands out.
    fn outlines(&self, item: &Insert) -> Vec<(Vec<P>, f64)> {
        let (x0, x1) = item.extent();
        let (z0, z1) = (item.sill, item.top());
        let (w, d) = (self.width, self.depth);
        let square = |x: P, z: P| vec![[x[0], z[0]], [x[1], z[0]], [x[1], z[1]], [x[0], z[1]]];
        let mut out = if let Some(arch) = Arch::of(item) {
            let band = arch.band(-w, 0.0, z0).into_iter();
            band.map(|outline| (outline, d)).collect()
        } else {
            vec![
                (square([x0 - w, x0], [z0, z1]), d),
                (square([x1, x1 + w], [z0, z1]), d),
                (square([x0 - w, x1 + w], [z1, z1 + w]), d),
            ]
        };
        if self.sill && item.kind == Kind::Window {
            let x = [x0 - w - LEDGE, x1 + w + LEDGE];
            out.push((square(x, [z0 - SILL_HEIGHT, z0]), d + LEDGE));
        }
        let middle = item.distance;
        if self.keystone {
            let (low, high) = (0.35 * w, 0.55 * w);
            let (a, b) = (z1 - APART, z1 + w - APART);
            let stone = vec![
                [middle - low, a],
                [middle + low, a],
                [middle + high, b],
                [middle - high, b],
            ];
            out.push((stone, d + LEDGE / 2.0));
        }
        if self.top != Top::Plain {
            let over = w + 2.0 * LEDGE;
            let x = [x0 - over, x1 + over];
            let z = [z1 + w, z1 + w + CORNICE];
            out.push((square(x, z), d + 2.0 * LEDGE));
            if self.top == Top::Pediment {
                let peak = z[1] + (x[1] - x[0]) * PITCH;
                out.push((vec![[x[0], z[1]], [x[1], z[1]], [middle, peak]], d + LEDGE));
            }
        }
        out
    }

    /// Its bodies in the wall with these axes.
    ///
    /// # Errors
    /// Those of the solid kernel.
    pub(crate) fn solids(&self, axes: &Axes, item: &Insert) -> Result<Vec<Polyhedron>> {
        let mut out = Vec::new();
        for (face, way) in self.sides(axes) {
            for (outline, depth) in self.outlines(item) {
                let at = |p: &P, y: f64| {
                    let q = axes.at(p[0], y);
                    [q.x, q.y, axes.base + p[1]]
                };
                let near: Vec<[f64; 3]> = outline.iter().map(|p| at(p, face)).collect();
                let (a, b) = (at(&outline[0], face), at(&outline[0], face + way * depth));
                out.push(thick(&near, [b[0] - a[0], b[1] - a[1], 0.0])?);
            }
        }
        Ok(out)
    }

    /// The outlines of its jambs in plan, along and across the wall.
    pub(crate) fn plan(&self, axes: &Axes, item: &Insert) -> Vec<[P; 4]> {
        let (x0, x1) = item.extent();
        let jambs = [[x0 - self.width, x0], [x1, x1 + self.width]];
        self.sides(axes)
            .into_iter()
            .flat_map(|(face, way)| {
                let y = face + way * self.depth;
                jambs.map(|[a, b]| [[a, face], [a, y], [b, y], [b, face]])
            })
            .collect()
    }

    /// The faces it is on with the way out of the wall.
    fn sides(&self, axes: &Axes) -> Vec<(f64, f64)> {
        let (out, inner) = ((axes.high, 1.0), (axes.low, -1.0));
        match self.faces {
            Faces::Outside => vec![out],
            Faces::Inside => vec![inner],
            Faces::Both => vec![out, inner],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_reads_back_and_bad_sizes_do_not() {
        let s = Surround {
            top: Top::Pediment,
            keystone: true,
            faces: Faces::Both,
            ..Surround::default()
        };
        let text = s.to_text();
        assert!(u64::try_from(text.len()).unwrap() < MAX_BYTES);
        assert_eq!(Surround::parse(&text), Some(s));
        assert_eq!(Surround::parse(r#"{"width":5.0,"depth":0.02}"#), None);
        assert_eq!(Surround::parse("?"), None);
    }
}
