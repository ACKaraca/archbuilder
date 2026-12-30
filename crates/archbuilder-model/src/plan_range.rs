//! The range and the underlay of a plan view, kept in its named settings ([`view_settings`]).
//!
//! `range.top`, `range.bottom` and `range.depth` are `<anchor>|<offset>`, the anchor being
//! `associated`, `above`, `below`, `unlimited` or the identifier of a level; a plane that is not
//! set takes the number of the view record. The cut plane is always the record's offset from the
//! associated level. `underlay.base` is `none` or a level identifier, `underlay.top` is `next`
//! or `unlimited`, `underlay.look` is `down` or `up`.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::view::{MIN_BAND, PlanView};
use crate::{spatial, types, view_settings};

/// The setting of the top plane.
pub const TOP: &str = "range.top";
/// The setting of the bottom plane.
pub const BOTTOM: &str = "range.bottom";
/// The setting of the view depth.
pub const DEPTH: &str = "range.depth";
/// The setting of the underlay's base level.
pub const UNDERLAY_BASE: &str = "underlay.base";
/// The setting of the underlay's top.
pub const UNDERLAY_TOP: &str = "underlay.top";
/// The setting of the underlay's direction.
pub const UNDERLAY_LOOK: &str = "underlay.look";
/// How far an unlimited plane lies from the associated level, in meters.
pub const UNLIMITED: f64 = 10_000.0;
/// How far below the bottom floors, stairs and ramps still take the projection weight.
pub const FLOOR_REACH: f64 = 1.22;
/// A wall of free height whose top is less than this above the bottom is seen, not cut.
pub const LOW_WALL: f64 = 2.0;

/// Where a plane of the range is measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// The level of the view's storey.
    Associated,
    /// The level above it.
    Above,
    /// The level below it.
    Below,
    /// No limit.
    Unlimited,
    /// A named level.
    Level(ObjectId),
}

/// A plane of the range: an anchor and an offset in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bound {
    /// What the offset is measured from.
    pub anchor: Anchor,
    /// The offset in meters; ignored for [`Anchor::Unlimited`].
    pub offset: f64,
}

impl Bound {
    /// Reads `<anchor>|<offset>`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (anchor, offset) = text.split_once('|')?;
        let anchor = match anchor {
            "associated" => Anchor::Associated,
            "above" => Anchor::Above,
            "below" => Anchor::Below,
            "unlimited" => Anchor::Unlimited,
            id => Anchor::Level(id.parse().ok()?),
        };
        let offset: f64 = offset.parse().ok()?;
        (offset.abs() <= types::VIEW_DEPTH_RANGE.1).then_some(Self { anchor, offset })
    }

    /// The stored text.
    #[must_use]
    pub fn text(&self) -> String {
        let anchor = match self.anchor {
            Anchor::Associated => "associated".to_owned(),
            Anchor::Above => "above".to_owned(),
            Anchor::Below => "below".to_owned(),
            Anchor::Unlimited => "unlimited".to_owned(),
            Anchor::Level(id) => id.to_string(),
        };
        format!("{anchor}|{}", self.offset)
    }
}

/// The value of the named setting `key` of the view record `view`.
#[must_use]
pub fn setting<'a>(view: &'a Object, key: &str) -> Option<&'a str> {
    view_settings::get(&view.values, types::plan_view::SETTINGS, key)
}

/// Whether the range of the view was set plane by plane, so the drawing rules apply.
#[must_use]
pub fn is_set(view: &Object) -> bool {
    [TOP, BOTTOM, DEPTH]
        .iter()
        .any(|k| setting(view, k).is_some())
}

/// The planes of `view` as stored, or as its numbers say: top, bottom, depth.
#[must_use]
pub fn bounds(view: &Object, settings: &PlanView) -> [Bound; 3] {
    let associated = |offset| Bound {
        anchor: Anchor::Associated,
        offset,
    };
    let top = settings.top.map_or(
        Bound {
            anchor: Anchor::Above,
            offset: 0.0,
        },
        associated,
    );
    [
        (TOP, top),
        (BOTTOM, associated(settings.bottom)),
        (DEPTH, associated(settings.depth)),
    ]
    .map(|(key, usual)| setting(view, key).and_then(Bound::parse).unwrap_or(usual))
}

/// The elevation of the plane `bound` for a view of `storey`; `low` says which way an unlimited
/// plane goes. A level that is gone, above or below, counts as three meters that way.
#[must_use]
pub fn elevation(snapshot: &Snapshot, storey: ObjectId, bound: Bound, low: bool) -> f64 {
    let Some(object) = spatial::get(snapshot, storey) else {
        return bound.offset;
    };
    let level = spatial::storey_elevation(snapshot, &object);
    let of = |o: &Object| types::meters(&o.values, types::level::ELEVATION);
    let base = match bound.anchor {
        Anchor::Associated => level,
        Anchor::Above => spatial::level_above(snapshot, &object)
            .and_then(|l| of(&l))
            .unwrap_or(level + crate::view::DEFAULT_TOP),
        Anchor::Below => object
            .header
            .owner
            .and_then(|b| {
                spatial::storeys(snapshot, b)
                    .into_iter()
                    .rfind(|s| s.elevation() < level - MIN_BAND)
            })
            .map_or(level - crate::view::DEFAULT_TOP, |s| s.elevation()),
        Anchor::Level(id) => spatial::get(snapshot, id)
            .and_then(|l| of(&l))
            .unwrap_or_else(|| {
                let way = if low { -1.0 } else { 1.0 };
                level + way * crate::view::DEFAULT_TOP
            }),
        Anchor::Unlimited => {
            return level + if low { -UNLIMITED } else { UNLIMITED };
        }
    };
    base + bound.offset
}

/// The planes of a set range as elevations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    /// The top.
    pub top: f64,
    /// The cut plane.
    pub cut: f64,
    /// The bottom of the primary range.
    pub bottom: f64,
    /// The view depth.
    pub depth: f64,
}

impl Range {
    /// The range of a view of `storey` with the cut `cut` meters above its level.
    #[must_use]
    pub fn of(snapshot: &Snapshot, storey: ObjectId, cut: f64, planes: [Bound; 3]) -> Self {
        let [top, bottom, depth] = planes;
        let cut = Bound {
            anchor: Anchor::Associated,
            offset: cut,
        };
        Self {
            top: elevation(snapshot, storey, top, false),
            cut: elevation(snapshot, storey, cut, false),
            bottom: elevation(snapshot, storey, bottom, true),
            depth: elevation(snapshot, storey, depth, true),
        }
    }

    /// The name of the first plane out of order, when one is.
    #[must_use]
    pub fn wrong(&self) -> Option<&'static str> {
        if self.top < self.cut + MIN_BAND {
            Some("top")
        } else if self.bottom > self.cut - MIN_BAND {
            Some("bottom")
        } else if self.depth > self.bottom {
            Some("depth")
        } else {
            None
        }
    }
}

/// The storeys the underlay of `view` (a plan view of `storey`) draws, lowest first, and whether
/// it looks up. Without a base level, the storey below.
#[must_use]
pub fn underlay(snapshot: &Snapshot, view: &Object, storey: ObjectId) -> (Vec<ObjectId>, bool) {
    let up = setting(view, UNDERLAY_LOOK) == Some("up");
    let Some(here) = spatial::get(snapshot, storey) else {
        return (Vec::new(), up);
    };
    let Some(building) = here.header.owner else {
        return (Vec::new(), up);
    };
    let all = spatial::storeys(snapshot, building);
    let base: Option<ObjectId> = setting(view, UNDERLAY_BASE).and_then(|b| b.parse().ok());
    let from = base.and_then(|id| {
        all.iter()
            .position(|s| s.level.as_ref().is_some_and(|l| l.id == id))
    });
    let ids = match from {
        Some(at) => {
            let many = setting(view, UNDERLAY_TOP) == Some("unlimited");
            all.iter()
                .skip(at)
                .take(if many { usize::MAX } else { 1 })
                .map(|s| s.storey.id)
                .filter(|id| *id != storey)
                .collect()
        }
        None => {
            let level = spatial::storey_elevation(snapshot, &here);
            all.iter()
                .rfind(|s| s.elevation() < level - types::HEIGHT_RANGE.0)
                .map(|s| s.storey.id)
                .into_iter()
                .collect()
        }
    };
    (ids, up)
}
