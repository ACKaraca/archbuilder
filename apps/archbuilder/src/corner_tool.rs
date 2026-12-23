//! The corner tool, without any windowing: pick a wall corner, step through its arrangements with
//! previous and next while the shown one is ghosted, apply or cancel.
//!
//! The list and the ghost come from `archbuilder_model::corner::arrangements`, so the ghost is the
//! footprints the walls take when the arrangement is applied. Applying is one invocation of
//! `archbuilder.wall.corner`, so one undo step; cancelling and stepping change nothing.

use arc_base::ObjectId;
use arc_command::Invocation;
use arc_doc::Snapshot;
use archbuilder_commands::corner::WALL_CORNER;
use archbuilder_model::corner::{self, Arrangement, Corner, Kind};
use serde_json::json;

/// The footprints of the facets of one wall: one for a straight wall.
pub type Facets = Vec<[[f64; 2]; 4]>;

/// A corner that was picked, with its arrangements.
#[derive(Debug)]
struct Picked {
    corner: Corner,
    list: Vec<Arrangement>,
    /// The arrangement the corner has; none when its ends have styles the list does not give.
    present: Option<usize>,
    /// The arrangement that is shown.
    shown: usize,
}

/// The state of the corner tool of one tab.
#[derive(Debug, Default)]
pub struct CornerTool {
    picked: Option<Picked>,
}

/// What the tool shows of the arrangement in turn: for the label at the corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// Its position in the list, from 0.
    pub index: usize,
    /// How many arrangements the corner has.
    pub count: usize,
    /// What it does.
    pub kind: Kind,
    /// The wall that stops or is left out.
    pub wall: Option<ObjectId>,
    /// Whether it is the arrangement the corner has now.
    pub present: bool,
}

impl CornerTool {
    /// An idle tool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// True while a corner is picked.
    #[must_use]
    pub fn running(&self) -> bool {
        self.picked.is_some()
    }

    /// A click at `at` on `storey`: picks the corner within `reach` meters, replacing a picked
    /// one. The arrangement the corner has is shown first, else the first of the list. False
    /// when no two wall ends meet there and no end lies on a wall; the tool then keeps what it
    /// had.
    pub fn pick(
        &mut self,
        snapshot: &Snapshot,
        storey: ObjectId,
        at: [f64; 2],
        reach: f64,
    ) -> bool {
        let Some(corner) = corner::corner_at(snapshot, storey, at, reach) else {
            return false;
        };
        let list = corner::arrangements(snapshot, &corner);
        let present = corner::current(snapshot, &corner, &list);
        self.picked = Some(Picked {
            corner,
            list,
            present,
            shown: present.unwrap_or(0),
        });
        true
    }

    fn step(&mut self, by: usize) {
        if let Some(p) = &mut self.picked {
            p.shown = (p.shown + by) % p.list.len().max(1);
        }
    }

    /// Shows the next arrangement; after the last comes the first.
    pub fn next(&mut self) {
        self.step(1);
    }

    /// Shows the previous arrangement; before the first comes the last.
    pub fn previous(&mut self) {
        let count = self.picked.as_ref().map_or(1, |p| p.list.len().max(1));
        self.step(count - 1);
    }

    /// The point of the picked corner.
    #[must_use]
    pub fn at(&self) -> Option<[f64; 2]> {
        self.picked.as_ref().map(|p| p.corner.at)
    }

    /// The arrangement in turn.
    #[must_use]
    pub fn shown(&self) -> Option<Shown> {
        let p = self.picked.as_ref()?;
        let a = p.list.get(p.shown)?;
        Some(Shown {
            index: p.shown,
            count: p.list.len(),
            kind: a.kind,
            wall: a.wall,
            present: p.present == Some(p.shown),
        })
    }

    /// The ghost: the footprints of the walls of the corner under the arrangement in turn, one
    /// list of facets per wall, exactly as applying it leaves them.
    #[must_use]
    pub fn ghost(&self) -> Option<(&[corner::End], &[Facets])> {
        let p = self.picked.as_ref()?;
        let a = p.list.get(p.shown)?;
        Some((&p.corner.ends, &a.footprints))
    }

    /// Applies the arrangement in turn and ends the tool: the invocation to run, or `None` when
    /// the corner has that arrangement already (nothing changes and there is no undo step).
    pub fn apply(&mut self) -> Option<Invocation> {
        let p = self.picked.take()?;
        (p.present != Some(p.shown)).then(|| {
            Invocation::new(
                WALL_CORNER,
                json!({
                    "at": p.corner.at,
                    "storey": p.corner.storey.to_string(),
                    "arrangement": p.shown,
                }),
            )
        })
    }

    /// Ends the tool; nothing changes.
    pub fn cancel(&mut self) {
        self.picked = None;
    }
}
