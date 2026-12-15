//! The room labels of a plan drawing: what each room of the view's storey is called on the plan
//! (name and number on one line, the area in the project's unit or the state on the next), where
//! the label is centered (the room's point) and how tall its text is. The window and the published
//! sheet both read this, so a plan on screen and on paper agree.
//!
//! Heights are the annotation text height on paper times the view's scale, in meters of the view
//! like [`crate::annotation`] texts. Nothing is stored: labels derive from the rooms.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::annotation::paper;
use crate::room::{self, Entry, State};
use crate::units::UnitSettings;
use crate::{spatial, view};

/// The label of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomLabel {
    /// The room record.
    pub room: ObjectId,
    /// The room's name.
    pub name: String,
    /// The room's number.
    pub number: Option<String>,
    /// The area in square meters; `None` unless the room is enclosed and its area is known.
    pub area: Option<f64>,
    /// What the walls make of the room.
    pub state: State,
    /// The center of the text, in the view's coordinates in meters: the room's point.
    pub at: [f64; 2],
    /// The text height in meters of the view.
    pub height: f64,
}

impl RoomLabel {
    /// The label of `entry` with `area` (its net area), for a view of scale denominator `scale`.
    #[must_use]
    pub fn of(entry: &Entry, area: Option<f64>, scale: f64) -> Self {
        Self {
            room: entry.id,
            name: entry.room.name.clone(),
            number: entry.room.number.clone(),
            area,
            state: entry.state(),
            at: entry.room.point,
            height: paper::TEXT * scale / 1000.0,
        }
    }

    /// The text: `name  number` on the first line; on the second the area in `unit` with
    /// `separator` as decimal separator for an enclosed room, else `state_text` of the state.
    #[must_use]
    pub fn text(
        &self,
        unit: &UnitSettings,
        separator: char,
        state_text: &dyn Fn(State) -> String,
    ) -> String {
        let first = match &self.number {
            Some(n) => format!("{}  {n}", self.name),
            None => self.name.clone(),
        };
        let second = match self.state {
            State::Enclosed => self.area.map(|a| unit.area_text(a, separator)),
            other => Some(state_text(other)),
        };
        match second {
            Some(s) => format!("{first}\n{s}"),
            None => first,
        }
    }
}

/// The storey of the plan view `view` and its scale denominator.
fn plan_of(snapshot: &Snapshot, view: ObjectId) -> Option<(ObjectId, f64)> {
    let object = spatial::get(snapshot, view)?;
    let scale = view::settings_of(snapshot, &object)?.scale;
    let (storey, _, _) = view::levels_of(snapshot, &object)?;
    (scale.is_finite() && scale > 0.0).then_some((storey, scale))
}

/// The labels of the rooms of the storey of the plan view `view`, in identifier order; none for
/// anything that is not a plan view. Derives the rooms when they are not yet.
#[must_use]
pub fn labels(snapshot: &Snapshot, view: ObjectId) -> Vec<RoomLabel> {
    let Some((storey, scale)) = plan_of(snapshot, view) else {
        return Vec::new();
    };
    room::of_storey(snapshot, storey)
        .iter()
        .map(|e| RoomLabel::of(e, room::net_area(snapshot, e), scale))
        .collect()
}

/// [`labels`] when the rooms and their areas are derived already; `None` while they are not (an
/// interface thread never derives them itself).
#[must_use]
pub fn labels_ready(snapshot: &Snapshot, view: ObjectId) -> Option<Vec<RoomLabel>> {
    let (storey, scale) = plan_of(snapshot, view)?;
    room::of_storey_ready(snapshot, storey)?
        .iter()
        .map(|e| Some(RoomLabel::of(e, room::net_area_ready(snapshot, e)?, scale)))
        .collect()
}
