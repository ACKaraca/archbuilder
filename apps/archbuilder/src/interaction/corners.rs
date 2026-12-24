//! Walls that look joined and are not (editing behavior 8.5): in a plan view each open corner of
//! the storey is marked, with its gap and a button that closes it.

use arc_app::application::TabId;
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::{HAlign, LabelSize, OverlayColor, ProductOverlay, VAlign};
use archbuilder_model::join::{self, JOIN_TOLERANCE, OPEN_CORNER};
use archbuilder_model::spatial;
use archbuilder_model::wall::Wall;

use super::outcome::{offset, point};
use crate::direct::Frame;

/// The most corners that are marked.
const MAX_MARKED: usize = 50;
/// The button: how far below the corner its middle is and half its height, in logical pixels.
const BELOW: f64 = 34.0;
const HALF_HEIGHT: f64 = 11.0;
/// Below this many logical pixels a meter the buttons would bury the plan: a corner then has its
/// mark only, and the button under the pointer or for a selected wall.
const BUTTONS_FROM: f64 = 40.0;
/// The half size of the mark.
const MARK: f64 = 8.0;

type P = [f64; 2];

#[derive(Clone, Copy)]
struct Corner {
    walls: [ObjectId; 2],
    at: [f64; 3],
    gap: f64,
    /// A point on the part of each wall that stays.
    keep: [P; 2],
    /// The wall whose end already joins another and so must not move.
    fixed: Option<ObjectId>,
    /// Whether moving the other walls closes the corner: without it there is no button.
    closes: bool,
}

/// A button as last drawn: its middle, half width and corner.
struct Button {
    middle: P,
    half: f64,
    corner: Corner,
}

/// The open corners of the storey shown, found again when a wall changes.
#[derive(Default)]
pub(super) struct Corners {
    of: Option<(TabId, ObjectId, Snapshot)>,
    pairs: Vec<[ObjectId; 2]>,
    found: Vec<Corner>,
    drawn: Vec<Button>,
    /// Zoomed out, the corner whose button the pointer has brought up.
    hovered: Option<[ObjectId; 2]>,
}

/// What a frame draws the corners with.
pub(super) struct Look<'a> {
    pub(super) frame: &'a Frame,
    pub(super) target: [f64; 3],
    /// The walls the view does not show, sorted.
    pub(super) unseen: &'a [ObjectId],
    pub(super) selection: &'a [ObjectId],
    /// The pointer, in logical pixels right of and above the middle of the view.
    pub(super) pointer: Option<P>,
}

fn distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn on(p: P, wall: &Wall) -> bool {
    join::segment_distance(p, wall.start, wall.end) <= JOIN_TOLERANCE
}

/// The corner of the walls `i` and `j`: at their nearest ends that are apart, when their lines
/// cross near enough to both to close the gap there; nearly parallel walls would be drawn out far.
fn corner(ids: &[ObjectId], walls: &[Wall], [i, j]: [usize; 2], level: f64) -> Option<Corner> {
    let (a, b) = (walls.get(i)?, walls.get(j)?);
    if a.is_arc() || b.is_arc() {
        return None;
    }
    let (pa, pb) = [a.start, a.end]
        .into_iter()
        .flat_map(|p| [b.start, b.end].map(|q| (p, q)))
        .filter(|&(p, q)| distance(p, q) > JOIN_TOLERANCE && !on(p, b) && !on(q, a))
        .min_by(|x, y| distance(x.0, x.1).total_cmp(&distance(y.0, y.1)))?;
    let along = |w: &Wall| [w.end[0] - w.start[0], w.end[1] - w.start[1]];
    let (d, e) = (along(a), along(b));
    let cross = d[0] * e[1] - d[1] * e[0];
    let t = ((b.start[0] - a.start[0]) * e[1] - (b.start[1] - a.start[1]) * e[0]) / cross;
    let meet = [a.start[0] + d[0] * t, a.start[1] + d[1] * t];
    let near = |p: P| distance(p, meet) <= 2.0 * OPEN_CORNER;
    if !near(pa) || !near(pb) {
        return None;
    }
    let joined = |p: P| {
        walls
            .iter()
            .enumerate()
            .any(|(k, w)| k != i && k != j && on(p, w))
    };
    let (fixed, closes) = match (joined(pa), joined(pb)) {
        (false, false) => (None, true),
        (true, false) => (ids.get(i).copied(), on(meet, a)),
        (false, true) => (ids.get(j).copied(), on(meet, b)),
        (true, true) => (None, false),
    };
    let middle = |w: &Wall| [0, 1].map(|k| f64::midpoint(w.start[k], w.end[k]));
    Some(Corner {
        walls: [*ids.get(i)?, *ids.get(j)?],
        at: [
            f64::midpoint(pa[0], pb[0]),
            f64::midpoint(pa[1], pb[1]),
            level,
        ],
        gap: distance(pa, pb),
        keep: [middle(a), middle(b)],
        fixed,
        closes,
    })
}

fn walls_of(snapshot: &Snapshot, storey: ObjectId) -> (Vec<ObjectId>, Vec<Wall>) {
    spatial::walls(snapshot, storey)
        .iter()
        .filter_map(|o| Some((o.id, Wall::from_values(&o.values)?)))
        .unzip()
}

impl Corners {
    /// Nothing is marked: nothing takes a press.
    pub(super) fn clear(&mut self) {
        self.drawn.clear();
        self.hovered = None;
    }

    /// Looks for the open corners of `storey` again after a change, only around the walls that
    /// changed. Says whether there is any.
    pub(super) fn find(&mut self, tab: TabId, snapshot: &Snapshot, storey: ObjectId) -> bool {
        let before = self.of.take().filter(|of| of.0 == tab && of.1 == storey);
        if before
            .as_ref()
            .is_some_and(|of| of.2.revision() == snapshot.revision())
        {
            self.of = before;
            return !self.found.is_empty();
        }
        let changed = before.map(|of| {
            let ids = arc_doc::undo::differences(&of.2, snapshot);
            // Where a changed wall was and where it is.
            let places: Vec<Wall> = ids
                .iter()
                .flat_map(|&id| [spatial::get(&of.2, id), spatial::get(snapshot, id)])
                .flatten()
                .filter_map(|o| Wall::from_values(&o.values))
                .collect();
            (ids, places)
        });
        self.of = Some((tab, storey, snapshot.clone()));
        if changed
            .as_ref()
            .is_some_and(|(ids, places)| places.is_empty() && !ids.contains(&storey))
        {
            return !self.found.is_empty();
        }
        let (ids, walls) = walls_of(snapshot, storey);
        let index: std::collections::HashMap<ObjectId, usize> =
            ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        // When most walls changed, looking around each costs more than looking at all.
        let changed = changed.filter(|(moved, _)| moved.len() <= walls.len() / 2);
        let pairs: Vec<(usize, usize)> = match &changed {
            None => join::open_corners(&walls),
            Some((moved, places)) => {
                // A wall that changed, and one with an end it could join or did join.
                let dirty: Vec<bool> = walls
                    .iter()
                    .zip(&ids)
                    .map(|(w, id)| {
                        moved.contains(id)
                            || [w.start, w.end].into_iter().any(|p| {
                                places.iter().any(|c| {
                                    join::segment_distance(p, c.start, c.end) <= OPEN_CORNER
                                })
                            })
                    })
                    .collect();
                let of: Vec<usize> = (0..walls.len()).filter(|&i| dirty[i]).collect();
                let kept = self.pairs.iter().filter_map(|[a, b]| {
                    let (i, j) = (*index.get(a)?, *index.get(b)?);
                    (!dirty[i] && !dirty[j]).then_some((i.min(j), i.max(j)))
                });
                let mut pairs: Vec<(usize, usize)> =
                    kept.chain(join::open_corners_with(&walls, &of)).collect();
                pairs.sort_unstable();
                pairs
            }
        };
        self.pairs = pairs
            .iter()
            .filter_map(|&(i, j)| Some([*ids.get(i)?, *ids.get(j)?]))
            .collect();
        let level =
            spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
        self.found = pairs
            .into_iter()
            .filter_map(|(i, j)| corner(&ids, &walls, [i, j], level))
            .collect();
        !self.found.is_empty()
    }

    /// The marks and buttons of the corners found. `words` names a gap.
    pub(super) fn overlays(
        &mut self,
        look: &Look<'_>,
        words: impl Fn(f64) -> String,
    ) -> Vec<ProductOverlay> {
        let &Look { frame, target, .. } = look;
        self.drawn.clear();
        let mut out = Vec::new();
        let before = self.hovered.take();
        let shown = self.found.iter().filter(|c| {
            c.walls
                .iter()
                .all(|id| look.unseen.binary_search(id).is_err())
        });
        for corner in shown.take(MAX_MARKED) {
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
                &[
                    [0.0, MARK],
                    [MARK, 0.0],
                    [0.0, -MARK],
                    [-MARK, 0.0],
                    [0.0, MARK],
                ],
            );
            // Zoomed out the button comes up with the pointer on the mark itself, so that a click
            // on what lies beside it never trims, and stays for the way from there to the button.
            let under = look.pointer.is_some_and(|p| {
                (p[0] - spot[0]).abs() + (p[1] - spot[1]).abs() <= MARK
                    || before == Some(corner.walls)
                        && (p[0] - spot[0]).abs() <= half
                        && (middle[1] - HALF_HEIGHT..=spot[1]).contains(&p[1])
            });
            if under {
                self.hovered = Some(corner.walls);
            }
            let asked = frame.ppu >= BUTTONS_FROM
                || under
                || corner.walls.iter().any(|id| look.selection.contains(id));
            if !corner.closes || !asked {
                continue;
            }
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
                corner: *corner,
            });
        }
        out
    }

    /// The parameters of the command that closes the corner whose button is at `pixel` of a view
    /// of `size`.
    pub(super) fn take(&mut self, pixel: P, size: P) -> Option<serde_json::Value> {
        let press = [pixel[0] - size[0] / 2.0, size[1] / 2.0 - pixel[1]];
        let storey = self.of.as_ref()?.1;
        let hit = self.drawn.iter().find(|b| {
            (press[0] - b.middle[0]).abs() <= b.half
                && (press[1] - b.middle[1]).abs() <= HALF_HEIGHT
        })?;
        let Corner {
            walls, keep, fixed, ..
        } = hit.corner;
        let [first_wall, other_wall] = walls.map(|id| id.to_string());
        let params = serde_json::json!({
            "first": keep[0], "other": keep[1], "storey": storey.to_string(),
            "first_wall": first_wall, "other_wall": other_wall,
            "fixed": fixed.map(|id| id.to_string()),
        });
        self.drawn.clear();
        Some(params)
    }
}
