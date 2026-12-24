//! What a command did (editing behavior 9.9): the changed elements flash once, the notice says
//! what was done, taken back or done again, and an arrow at the edge of the view points to changes
//! outside it. A body put into another one is offered a join (section 7, item 3).

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use arc_app::application::TabId;
use arc_app::shell::ViewRequest;
use arc_base::{ObjectId, TransactionId};
use arc_doc::{Document, Snapshot, StepSummary, TxnKind};
use arc_ui::{HAlign, LabelSize, OverlayColor, ProductOverlay, VAlign};
use archbuilder_commands::bodies::{BODY_JOIN_COMMAND, BODY_LEAVE};
use archbuilder_model::types::WALL;
use archbuilder_model::wall::Wall;
use archbuilder_model::{bodies, pick, spatial};

use crate::direct::Frame;

/// How long the changed elements stay marked, and how long the arrow stays.
const FLASH: Duration = Duration::from_millis(700);
const ARROW: Duration = Duration::from_secs(8);
/// The most changed elements that are marked.
const MAX_SHOWN: usize = 200;
/// The most changed elements that are counted, pointed to and framed.
const MAX_COUNTED: usize = 20_000;
/// The most steps whose own words are kept.
const MAX_NOTES: usize = 32;
/// How far inside the edge the arrow stands, and how near a press takes it, in logical pixels.
const INSET: f64 = 28.0;
const REACH: f64 = 16.0;
/// The two buttons of the join offer, from the spot: right of it and below it, and half a button's
/// width and height, all in logical pixels.
const BUTTONS: [f64; 2] = [-38.0, 38.0];
const BELOW: f64 = 34.0;
const HALF: [f64; 2] = [34.0, 11.0];

/// The outline rings of one element.
type Rings = Vec<Vec<[f64; 3]>>;
/// The lowest and the highest corner of what one element takes, in the model or on the screen.
type Bounds<const N: usize> = [[f64; N]; 2];

struct Seen {
    tab: TabId,
    snapshot: Snapshot,
    undo: Option<TransactionId>,
    redo: Option<TransactionId>,
}

/// Two bodies that were just put into each other, and where.
struct Offer {
    pair: [ObjectId; 2],
    at: [f64; 3],
    /// Whether one of the two can give space, so that joining them can work.
    join: bool,
}

/// What a press on something drawn here asks for.
pub(super) enum Taken {
    View(ViewRequest),
    Command(&'static str, serde_json::Value),
}

/// The last step of the document shown, and what the canvas said of its own steps.
#[derive(Default)]
pub(super) struct Outcomes {
    seen: Option<Seen>,
    notes: VecDeque<(TransactionId, String)>,
    marked: Vec<Rings>,
    changed: Vec<Bounds<3>>,
    since: Option<Instant>,
    /// The arrow as last drawn, in logical pixels right of and above the middle of the view.
    arrow: Option<[f64; 2]>,
    offer: Option<Offer>,
    /// The offer's spot as last drawn, as the arrow is.
    spot: Option<[f64; 2]>,
}

/// Where the arrow stands for elements that take `boxes` (logical pixels right of and above the
/// middle of a view of `size`): on the edge towards those of which nothing is in sight, or
/// nowhere.
fn edge_arrow(boxes: &[Bounds<2>], size: [f64; 2]) -> Option<[f64; 2]> {
    let half = [size[0] / 2.0, size[1] / 2.0];
    if half.iter().any(|h| *h <= INSET) {
        return None;
    }
    let outside = boxes
        .iter()
        .filter(|[low, high]| (0..2).any(|k| low[k] > half[k] || high[k] < -half[k]));
    let sum = outside.fold(None, |sum: Option<[f64; 2]>, [low, high]| {
        let s = sum.unwrap_or([0.0, 0.0]);
        Some([0, 1].map(|k| s[k] + f64::midpoint(low[k], high[k])))
    })?;
    let fit = |k: usize| (half[k] - INSET) / sum[k].abs().max(1.0e-9);
    let t = fit(0).min(fit(1));
    Some([sum[0] * t, sum[1] * t])
}

/// The rings that mark an element. A wall's is its plain footprint: the cleaned outline needs the
/// layers of its whole storey, which the extraction workers derive, not the window's thread.
fn rings(snapshot: &Snapshot, id: ObjectId) -> Rings {
    let wall = spatial::get(snapshot, id)
        .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(WALL))
        .and_then(|o| {
            let storey = spatial::get(snapshot, o.header.owner?)?;
            let w = Wall::of(snapshot, &o)?;
            let z = spatial::storey_elevation(snapshot, &storey) + w.base_offset + w.height;
            let ring = w.plain_outline();
            let closed = ring.iter().chain(ring.first());
            Some(vec![closed.map(|p| [p[0], p[1], z]).collect()])
        });
    wall.unwrap_or_else(|| pick::outline(snapshot, &[], id))
}

fn bounds<const N: usize>(points: impl Iterator<Item = [f64; N]>) -> Option<Bounds<N>> {
    points.fold(None, |found: Option<Bounds<N>>, p| {
        let [mut low, mut high] = found.unwrap_or([p, p]);
        for k in 0..N {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
        Some([low, high])
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `p` in logical pixels right of and above the middle of a view that looks at `target`.
pub(super) fn offset(frame: &Frame, target: [f64; 3], p: [f64; 3]) -> [f64; 2] {
    let from = |o: [f64; 3]| [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    let (v, scale) = match frame.eye {
        Some(eye) => {
            let v = from(eye);
            // Behind the eye counts as far outside, in the direction it lies.
            let depth = dot(v, frame.forward).max(1.0e-3);
            (v, frame.ppu * frame.target_depth / depth)
        }
        None => (from(target), frame.ppu),
    };
    [dot(v, frame.right) * scale, dot(v, frame.up) * scale]
}

/// The model point drawn at `at` logical pixels right of and above the middle of a view that
/// looks at `target`.
pub(super) fn point(frame: &Frame, target: [f64; 3], at: [f64; 2]) -> arc_base::math::Point3 {
    let [x, y] = at.map(|v| v / frame.ppu.max(1.0e-9));
    let p = [0, 1, 2].map(|k| target[k] + frame.right[k] * x + frame.up[k] * y);
    arc_base::math::Point3::new(p[0], p[1], p[2])
}

/// The pair that the change from `before` to `now` put into each other, and where they meet.
/// Only a body whose own shape changed asks: a new name does not.
fn offer_of(before: &Snapshot, now: &Snapshot, ids: &[ObjectId]) -> Option<Offer> {
    let shape = |snapshot: &Snapshot, id| {
        spatial::get(snapshot, id).and_then(|o| bodies::prisms_of(snapshot, &o, false))
    };
    let changed: BTreeSet<ObjectId> = ids.iter().copied().collect();
    // The shapes are compared only for the pairs that overlap: a wall's costs too much to
    // compute for every element of a large change.
    let reshaped = |id| changed.contains(&id) && shape(before, id) != shape(now, id);
    // shortcut: one pair at a time; the others wait for their next move.
    let found = bodies::overlaps_with(now, ids)
        .into_iter()
        .find(|o| reshaped(o.first) || reshaped(o.second))?;
    let pair = [found.first, found.second];
    let [a, b] = pair.map(|id| bounds(rings(now, id).into_iter().flatten()));
    let (a, b) = (a?, b?);
    // The spot is the middle of the box both bodies reach into.
    let at = [0, 1, 2].map(|k| f64::midpoint(a[0][k].max(b[0][k]), a[1][k].min(b[1][k])));
    let gives = |id| spatial::get(now, id).is_some_and(|o| bodies::gives_way(now, &o));
    Some(Offer {
        pair,
        at,
        join: pair.into_iter().any(gives),
    })
}

impl Outcomes {
    /// The pair that is being asked about.
    pub(super) fn pair(&self) -> Option<[ObjectId; 2]> {
        self.offer.as_ref().map(|o| o.pair)
    }

    /// Whether the offer is on the canvas.
    pub(super) fn showing(&self) -> bool {
        self.spot.is_some()
    }

    /// Ends the offer, if it is on the canvas: one that is not drawn waits.
    pub(super) fn dismiss(&mut self) {
        if self.spot.take().is_some() {
            self.offer = None;
        }
    }

    /// The buttons of the offer: what each runs, how far right of the spot it stands and its
    /// words' place in `[Join, Leave]`. Join only where one of the two can give space.
    fn buttons(offer: &Offer) -> impl Iterator<Item = (f64, &'static str, usize)> {
        BUTTONS
            .into_iter()
            .zip([BODY_JOIN_COMMAND, BODY_LEAVE])
            .enumerate()
            .filter(|(k, _)| offer.join || *k > 0)
            .map(|(k, (x, command))| (x, command, k))
    }

    /// Keeps what the canvas said of the step that ends with `txn`.
    pub(super) fn note(&mut self, txn: TransactionId, text: String) {
        self.notes.push_back((txn, text));
        if self.notes.len() > MAX_NOTES {
            self.notes.pop_front();
        }
    }

    /// What the canvas said of the step that ends with `txn`.
    pub(super) fn words(&self, txn: TransactionId) -> Option<&str> {
        let found = self.notes.iter().rev().find(|(t, _)| *t == txn);
        found.map(|(_, text)| text.as_str())
    }

    /// Looks at the document again; `shown` tells whether the view shows an element. Returns
    /// the step that was just taken back (`false`) or brought again (`true`).
    pub(super) fn follow(
        &mut self,
        tab: TabId,
        document: &Document,
        shown: &dyn Fn(&Snapshot, ObjectId) -> bool,
    ) -> Option<(bool, StepSummary)> {
        let snapshot = document.snapshot();
        let same = |s: &&Seen| s.tab == tab;
        if let Some(seen) = self.seen.as_ref().filter(same)
            && seen.snapshot.revision() == snapshot.revision()
        {
            return None;
        }
        let undo = document.undo_step_list(1).into_iter().next();
        let redo = document.redo_step_list(1).into_iter().next();
        let mut step = None;
        if let Some(before) = self.seen.take().filter(|s| s.tab == tab) {
            let mut marked = Vec::new();
            let ids = arc_doc::undo::differences(&before.snapshot, &snapshot);
            let changed: Vec<Bounds<3>> = ids
                .iter()
                .filter_map(|&id| {
                    // What is gone is looked at as it was.
                    let now = rings(&snapshot, id);
                    let (at, rings) = if now.is_empty() {
                        (&before.snapshot, rings(&before.snapshot, id))
                    } else {
                        (&snapshot, now)
                    };
                    let found = bounds(rings.iter().flatten().copied())?;
                    shown(at, id).then_some((found, rings))
                })
                .take(MAX_COUNTED)
                .map(|(found, rings)| {
                    if marked.len() < MAX_SHOWN {
                        marked.push(rings);
                    }
                    found
                })
                .collect();
            if !changed.is_empty() {
                (self.marked, self.changed) = (marked, changed);
                self.since = Some(Instant::now());
            }
            // The newest record tells what happened, also when more than one step was taken
            // since the last look.
            let kind = document.with_journal(|j| j.last().map(|e| e.record().kind));
            let (undone, redone) = (
                redo.as_ref().map(|s| s.last) != before.redo,
                undo.as_ref().map(|s| s.last) != before.undo,
            );
            step = match kind {
                Some(TxnKind::UndoOf(_)) if undone => redo.clone().map(|s| (false, s)),
                Some(TxnKind::RedoOf(old)) if redone => undo.clone().map(|s| {
                    // A redo commits anew; the words kept for what it brings again hold for it.
                    if let Some(words) = self.words(old).map(str::to_owned) {
                        self.note(s.last, words);
                    }
                    (true, s)
                }),
                _ => None,
            };
            // What undo or redo brings back was asked about when it was put there.
            self.offer = None;
            if step.is_none() {
                self.offer = offer_of(&before.snapshot, &snapshot, &ids);
            }
        } else {
            self.marked.clear();
            self.changed.clear();
            self.since = None;
            self.offer = None;
        }
        self.seen = Some(Seen {
            tab,
            undo: undo.map(|s| s.last),
            redo: redo.map(|s| s.last),
            snapshot,
        });
        step
    }

    /// The flash, the arrow and the offer of this frame, and how soon they change. `words` are
    /// the offer's two buttons.
    pub(super) fn overlays(
        &mut self,
        frame: &Frame,
        target: [f64; 3],
        size: [f64; 2],
        words: Option<[String; 2]>,
    ) -> (Vec<ProductOverlay>, Option<Duration>) {
        self.arrow = None;
        self.spot = None;
        let mut out = Vec::new();
        if let Some((offer, words)) = self.offer.as_ref().zip(words) {
            let spot = offset(frame, target, offer.at);
            self.spot = Some(spot);
            for (x, _, k) in Self::buttons(offer) {
                let Some(text) = words.get(k).cloned() else {
                    continue;
                };
                let at = [spot[0] + x, spot[1] - BELOW];
                let corner = |a: f64, b: f64| {
                    point(frame, target, [at[0] + a * HALF[0], at[1] + b * HALF[1]])
                };
                let frame_of_button = ProductOverlay::Path {
                    points: [
                        (-1.0, -1.0),
                        (1.0, -1.0),
                        (1.0, 1.0),
                        (-1.0, 1.0),
                        (-1.0, -1.0),
                    ]
                    .map(|(a, b)| corner(a, b))
                    .to_vec(),
                    dashed: false,
                };
                out.push(frame_of_button.colored(OverlayColor::Accent));
                out.push(ProductOverlay::AnchoredLabel {
                    at: point(frame, target, at),
                    text,
                    horizontal: HAlign::Center,
                    vertical: VAlign::Middle,
                    rotation: 0.0,
                    size: LabelSize::Points(13.0),
                    plate: true,
                });
            }
        }
        let Some(age) = self.since.map(|t| t.elapsed()).filter(|a| *a < ARROW) else {
            self.marked.clear();
            self.changed.clear();
            return (out, None);
        };
        let mut next = ARROW.saturating_sub(age);
        if age < FLASH {
            next = FLASH.saturating_sub(age);
            for ring in self.marked.iter().flatten() {
                let path = ProductOverlay::Path {
                    points: ring
                        .iter()
                        .map(|p| arc_base::math::Point3::new(p[0], p[1], p[2]))
                        .collect(),
                    dashed: false,
                };
                out.push(path.colored(OverlayColor::Accent));
            }
        }
        // A section or elevation is not framed by a rectangle of the plan.
        if frame.eye.is_some() || frame.top {
            let boxes: Vec<Bounds<2>> = self
                .changed
                .iter()
                .filter_map(|[low, high]| {
                    bounds((0..8_u8).map(|corner| {
                        let pick = |k: usize| {
                            if corner & (1 << k) == 0 {
                                low[k]
                            } else {
                                high[k]
                            }
                        };
                        offset(frame, target, [pick(0), pick(1), pick(2)])
                    }))
                })
                .collect();
            self.arrow = edge_arrow(&boxes, size);
        }
        if let Some(at) = self.arrow {
            let n = at[0].hypot(at[1]).max(1.0e-9);
            let d = [at[0] / n, at[1] / n];
            let from = |along: f64, across: f64| {
                let x = at[0] + d[0] * along - d[1] * across;
                let y = at[1] + d[1] * along + d[0] * across;
                point(frame, target, [x, y])
            };
            let head = ProductOverlay::Path {
                points: [(10.0, 0.0), (-6.0, 8.0), (-6.0, -8.0), (10.0, 0.0)]
                    .map(|(a, b)| from(a, b))
                    .to_vec(),
                dashed: false,
            };
            out.push(head.colored(OverlayColor::Accent));
            out.push(ProductOverlay::Label {
                at: from(-22.0, 0.0),
                text: self.changed.len().to_string(),
            });
        }
        (out, Some(next))
    }

    /// A press at `pixel` of a view of `size`: on a button of the offer, its command; on the
    /// arrow, the rectangle around the changes. A press anywhere else ends the offer.
    pub(super) fn take(&mut self, pixel: [f64; 2], size: [f64; 2]) -> Option<Taken> {
        let press = [pixel[0] - size[0] / 2.0, size[1] / 2.0 - pixel[1]];
        if let Some((offer, spot)) = self.offer.as_ref().zip(self.spot) {
            let hit = Self::buttons(offer).find(|(x, ..)| {
                (press[0] - spot[0] - x).abs() <= HALF[0]
                    && (press[1] - spot[1] + BELOW).abs() <= HALF[1]
            });
            if let Some((_, name, _)) = hit {
                let [first, second] = offer.pair.map(|id| id.to_string());
                let params = serde_json::json!({"first": first, "second": second});
                self.offer = None;
                return Some(Taken::Command(name, params));
            }
        }
        self.dismiss();
        let at = self.arrow?;
        if (press[0] - at[0]).hypot(press[1] - at[1]) > REACH {
            return None;
        }
        let [a, b] = bounds(self.changed.iter().flatten().copied())?;
        self.since = None;
        self.arrow = None;
        Some(Taken::View(ViewRequest::Window {
            a: [a[0] - 1.0, a[1] - 1.0],
            b: [b[0] + 1.0, b[1] + 1.0],
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::edge_arrow;

    #[test]
    fn the_arrow_stands_on_the_edge_towards_what_is_outside() {
        let size = [800.0, 600.0];
        let at = |p: [f64; 2]| [p, p];
        assert_eq!(
            edge_arrow(&[at([0.0, 0.0]), at([399.0, -299.0])], size),
            None
        );
        // Something of it is in sight, however far its middle is.
        assert_eq!(edge_arrow(&[[[300.0, 0.0], [3000.0, 0.0]]], size), None);
        let found = edge_arrow(&[at([0.0, 0.0]), at([-2000.0, 0.0])], size);
        assert_eq!(found, Some([-372.0, 0.0]));
        assert_eq!(edge_arrow(&[at([0.0, 1000.0])], size), Some([0.0, 272.0]));
        assert_eq!(edge_arrow(&[at([0.0, 1000.0])], [0.0, 0.0]), None);
    }
}
