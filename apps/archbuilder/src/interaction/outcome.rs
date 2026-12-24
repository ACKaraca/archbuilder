//! What a command did (editing behavior 9.9): the changed elements flash once, the notice says
//! what was done, taken back or done again, and an arrow at the edge of the view points to changes
//! outside it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use arc_app::application::TabId;
use arc_app::shell::ViewRequest;
use arc_base::{ObjectId, TransactionId};
use arc_doc::{Document, Snapshot, StepSummary, TxnKind};
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::pick;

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
fn offset(frame: &Frame, target: [f64; 3], p: [f64; 3]) -> [f64; 2] {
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

impl Outcomes {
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
            let changed: Vec<Bounds<3>> = arc_doc::undo::differences(&before.snapshot, &snapshot)
                .into_iter()
                .filter_map(|id| {
                    // What is gone is looked at as it was.
                    let now = pick::outline(&snapshot, &[], id);
                    let (at, rings) = if now.is_empty() {
                        (&before.snapshot, pick::outline(&before.snapshot, &[], id))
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
        } else {
            self.marked.clear();
            self.changed.clear();
            self.since = None;
        }
        self.seen = Some(Seen {
            tab,
            undo: undo.map(|s| s.last),
            redo: redo.map(|s| s.last),
            snapshot,
        });
        step
    }

    /// The flash and the arrow of this frame, and how soon they change.
    pub(super) fn overlays(
        &mut self,
        frame: &Frame,
        target: [f64; 3],
        size: [f64; 2],
    ) -> (Vec<ProductOverlay>, Option<Duration>) {
        self.arrow = None;
        let mut out = Vec::new();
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
            let ppu = frame.ppu.max(1.0e-9);
            let point = |along: f64, across: f64| {
                let x = (at[0] + d[0] * along - d[1] * across) / ppu;
                let y = (at[1] + d[1] * along + d[0] * across) / ppu;
                let p = [0, 1, 2].map(|k| target[k] + frame.right[k] * x + frame.up[k] * y);
                arc_base::math::Point3::new(p[0], p[1], p[2])
            };
            let head = ProductOverlay::Path {
                points: [(10.0, 0.0), (-6.0, 8.0), (-6.0, -8.0), (10.0, 0.0)]
                    .map(|(a, b)| point(a, b))
                    .to_vec(),
                dashed: false,
            };
            out.push(head.colored(OverlayColor::Accent));
            out.push(ProductOverlay::Label {
                at: point(-22.0, 0.0),
                text: self.changed.len().to_string(),
            });
        }
        (out, Some(next))
    }

    /// A press at `pixel` of a view of `size`: on the arrow, the rectangle around the changes.
    pub(super) fn take(&mut self, pixel: [f64; 2], size: [f64; 2]) -> Option<ViewRequest> {
        let at = self.arrow?;
        let press = [pixel[0] - size[0] / 2.0, size[1] / 2.0 - pixel[1]];
        if (press[0] - at[0]).hypot(press[1] - at[1]) > REACH {
            return None;
        }
        let [a, b] = bounds(self.changed.iter().flatten().copied())?;
        self.since = None;
        self.arrow = None;
        Some(ViewRequest::Window {
            a: [a[0] - 1.0, a[1] - 1.0],
            b: [b[0] + 1.0, b[1] + 1.0],
        })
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
