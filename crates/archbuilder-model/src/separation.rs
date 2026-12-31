//! Room separation lines (`archbuilder.separation`): a straight line on a storey that divides
//! rooms and areas like a wall of no thickness, without any body. Nothing is stored but the ends.

use arc_base::ObjectId;
use arc_doc::{Snapshot, Value};

use crate::transform::Xform;
use crate::types::{self, SEPARATION, separation as field};
use crate::wall::{JoinStyle, LocationLine, Wall};
use crate::{floor, spatial};

/// The least length of a separation line, in meters.
pub const MIN_LENGTH: f64 = 0.05;

/// The authored data of one separation line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Separation {
    /// The start point.
    pub start: [f64; 2],
    /// The end point.
    pub end: [f64; 2],
}

impl Separation {
    /// The line in the stored values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let at = |i| types::meters(values, i);
        Some(Self {
            start: [at(field::START_X)?, at(field::START_Y)?],
            end: [at(field::END_X)?, at(field::END_Y)?],
        })
    }

    /// The stored values of the line named `name`.
    #[must_use]
    pub fn values(&self, name: &str) -> Vec<Option<Value>> {
        let mut out = vec![None; field::END_Y + 1];
        out[field::NAME] = Some(Value::String(name.to_owned()));
        for (i, v) in [
            (field::START_X, self.start[0]),
            (field::START_Y, self.start[1]),
            (field::END_X, self.end[0]),
            (field::END_Y, self.end[1]),
        ] {
            out[i] = Some(types::length(v));
        }
        out
    }

    /// The length in meters.
    #[must_use]
    pub fn length(&self) -> f64 {
        (self.end[0] - self.start[0]).hypot(self.end[1] - self.start[1])
    }

    /// The line moved by `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        Self {
            start: xf.point(self.start),
            end: xf.point(self.end),
        }
    }

    /// The wall of no thickness the line stands for in the search for regions.
    #[must_use]
    pub fn as_wall(&self) -> Wall {
        Wall {
            start: self.start,
            end: self.end,
            thickness: 0.0,
            core: [0.0; 2],
            height: 0.0,
            base_offset: 0.0,
            location: LocationLine::Center,
            start_join: JoinStyle::Auto,
            end_join: JoinStyle::Auto,
            bulge: 0.0,
            lean: [0.0; 2],
        }
    }
}

/// What bounds the rooms and areas of `storey`: its room-bounding walls, its separation lines and the
/// sides of its walls modeled in place.
#[must_use]
pub fn room_bounds(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, Wall)> {
    let mut out = floor::room_walls(snapshot, storey);
    out.extend(
        spatial::children(snapshot, SEPARATION, storey)
            .iter()
            .filter_map(|o| Separation::from_values(&o.values).map(|s| (o.id, s.as_wall())))
            .filter(|(_, w)| w.length() >= MIN_LENGTH),
    );
    out.extend(crate::in_place::room_bounds(snapshot, storey));
    out
}
