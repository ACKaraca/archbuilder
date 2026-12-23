//! Walls that look joined and are not (editing behavior 8.5): in a plan view each open corner of
//! the storey is marked, with its gap and a button that closes it.

use arc_app::application::TabId;
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::{HAlign, LabelSize, OverlayColor, ProductOverlay, VAlign};
use archbuilder_model::join::{self, OPEN_CORNER};
use archbuilder_model::spatial;
use archbuilder_model::wall::Wall;

use super::outcome::{offset, point};
use crate::direct::Frame;

/// The most corners that are marked.
const MAX_MARKED: usize = 50;
/// The button: how far below the corner its middle is and half its height, in logical pixels.
const BELOW: f64 = 34.0;
const HALF_HEIGHT: f64 = 11.0;

type P = [f64; 2];

struct Corner {
    walls: [ObjectId; 2],
    at: [f64; 3],
    gap: f64,
    /// A point on the part of each wall that stays.
    keep: [P; 2],
}

/// A button as last drawn: its middle and half width, and what it closes.
struct Button {
    middle: P,
    half: f64,
    keep: [P; 2],
}

/// The open corners of the storey shown, found again when the document changes.
#[derive(Default)]
pub(super) struct Corners {
    of: Option<(TabId, u64, ObjectId)>,
    found: Vec<Corner>,
    drawn: Vec<Button>,
}

fn distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The nearest ends of two walls, when their lines cross near enough to both to close the gap
/// there; nearly parallel walls would be drawn out far.
fn ends(a: &Wall, b: &Wall) -> Option<(P, P)> {
    let (pa, pb) = [a.start, a.end]
        .into_iter()
        .flat_map(|p| [b.start, b.end].map(|q| (p, q)))
        .min_by(|x, y| distance(x.0, x.1).total_cmp(&distance(y.0, y.1)))?;
    let along = |w: &Wall| [w.end[0] - w.start[0], w.end[1] - w.start[1]];
    let (d, e) = (along(a), along(b));
    let cross = d[0] * e[1] - d[1] * e[0];
    let t = ((b.start[0] - a.start[0]) * e[1] - (b.start[1] - a.start[1]) * e[0]) / cross;
    let meet = [a.start[0] + d[0] * t, a.start[1] + d[1] * t];
    let near = |p: P| distance(p, meet) <= 2.0 * OPEN_CORNER;
    (near(pa) && near(pb)).then_some((pa, pb))
}

fn find(snapshot: &Snapshot, storey: ObjectId) -> Vec<Corner> {
    let (ids, walls): (Vec<ObjectId>, Vec<Wall>) = spatial::walls(snapshot, storey)
        .iter()
        .filter_map(|o| Some((o.id, Wall::from_values(&o.values)?)))
        .filter(|(_, w)| !w.is_arc())
        .unzip();
    let level =
        spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let middle = |w: &Wall| [0, 1].map(|k| f64::midpoint(w.start[k], w.end[k]));
    join::open_corners(&walls)
        .into_iter()
        .filter_map(|(i, j)| {
            let (a, b) = (walls.get(i)?, walls.get(j)?);
            let (pa, pb) = ends(a, b)?;
            Some(Corner {
                walls: [*ids.get(i)?, *ids.get(j)?],
                at: [
                    f64::midpoint(pa[0], pb[0]),
                    f64::midpoint(pa[1], pb[1]),
                    level,
                ],
                gap: distance(pa, pb),
                keep: [middle(a), middle(b)],
            })
        })
        .take(MAX_MARKED)
        .collect()
}

impl Corners {
    /// Nothing is marked: nothing takes a press.
    pub(super) fn clear(&mut self) {
        self.drawn.clear();
    }

    /// The markers and buttons of `storey`, for walls `shown` lets through. `words` names a gap.
    pub(super) fn overlays(
        &mut self,
        (tab, snapshot, storey): (TabId, &Snapshot, ObjectId),
        shown: impl Fn(ObjectId) -> bool,
        frame: &Frame,
        target: [f64; 3],
        words: impl Fn(f64) -> String,
    ) -> Vec<ProductOverlay> {
        let of = (tab, snapshot.revision(), storey);
        if self.of != Some(of) {
            self.found = find(snapshot, storey);
            self.of = Some(of);
        }
        self.drawn.clear();
        let mut out = Vec::new();
        for corner in &self.found {
            if !corner.walls.into_iter().all(&shown) {
                continue;
            }
            let text = words(corner.gap);
            let spot = offset(frame, target, corner.at);
            let middle = [spot[0], spot[1] - BELOW];
            // shortcut: the width is estimated from the letters; measure it when the overlays
            // can report their size.
            #[allow(clippy::cast_precision_loss, reason = "a short label")]
            let half = text.chars().count() as f64 * 3.6 + 8.0;
            let mut path = |from: P, corners: &[P]| {
                let points = corners
                    .iter()
                    .map(|c| point(frame, target, [from[0] + c[0], from[1] + c[1]]))
                    .collect();
                let path = ProductOverlay::Path {
                    points,
                    dashed: false,
                };
                out.push(path.colored(OverlayColor::Warning));
            };
            path(
                spot,
                &[[0.0, 8.0], [8.0, 0.0], [0.0, -8.0], [-8.0, 0.0], [0.0, 8.0]],
            );
            let h = HALF_HEIGHT;
            path(
                middle,
                &[[-half, -h], [half, -h], [half, h], [-half, h], [-half, -h]],
            );
            out.push(ProductOverlay::AnchoredLabel {
                at: point(frame, target, middle),
                text,
                horizontal: HAlign::Center,
                vertical: VAlign::Middle,
                rotation: 0.0,
                size: LabelSize::Points(13.0),
                plate: true,
            });
            self.drawn.push(Button {
                middle,
                half,
                keep: corner.keep,
            });
        }
        out
    }

    /// The parameters of the command that closes the corner whose button is at `pixel` of a view
    /// of `size`.
    pub(super) fn take(&mut self, pixel: P, size: P) -> Option<serde_json::Value> {
        let press = [pixel[0] - size[0] / 2.0, size[1] / 2.0 - pixel[1]];
        let storey = self.of?.2;
        let hit = self.drawn.iter().find(|b| {
            (press[0] - b.middle[0]).abs() <= b.half
                && (press[1] - b.middle[1]).abs() <= HALF_HEIGHT
        })?;
        let [first, other] = hit.keep;
        let params = serde_json::json!({
            "first": first, "other": other, "storey": storey.to_string(),
        });
        self.drawn.clear();
        Some(params)
    }
}
