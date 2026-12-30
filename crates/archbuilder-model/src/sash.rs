//! The division of a door or window type into panes: columns side by side, each cut into rows,
//! and every pane fixed or opening in its own way. The columns run from left to right as seen
//! from the side the insert faces with its hinge on the left, the rows from the bottom up.
//!
//! The text form joins columns with `|`: the width of the column, `=` and its rows joined with `/`,
//! each its height and its way of opening, as in `1=1:turn_left|0.8m=0.4m:tilt/1:fixed`. A size
//! with an `m` is that many meters clear, one without is a share of what the others leave.

use crate::insert::{Facing, Hand, Insert, Kind, Operation};

/// The most columns of a division.
pub const MAX_COLUMNS: usize = 6;
/// The most rows of a column.
pub const MAX_ROWS: usize = 4;
/// The longest text of a division, in bytes.
pub const MAX_BYTES: u64 = 512;
/// The least clear width and height of a pane, in meters.
pub const LEAST: f64 = 0.08;
/// The width of the bars of an opening sash, in meters.
const SASH: f64 = 0.06;
/// The width of the beads that hold a fixed pane, in meters.
const BEAD: f64 = 0.015;

/// What a pane does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sash {
    /// Glass that does not open.
    #[default]
    Fixed,
    /// Turns on hinges at its left.
    TurnLeft,
    /// Turns on hinges at its right.
    TurnRight,
    /// Tips in at the top.
    Tilt,
    /// Turns on hinges at its left, and tips.
    TiltTurnLeft,
    /// Turns on hinges at its right, and tips.
    TiltTurnRight,
    /// Opens outward at the bottom.
    Awning,
    /// Slides to the left.
    SlideLeft,
    /// Slides to the right.
    SlideRight,
    /// A closed panel that does not open.
    Panel,
    /// A door leaf on hinges at its left.
    DoorLeft,
    /// A door leaf on hinges at its right.
    DoorRight,
}

impl Sash {
    /// Every way, with its key.
    pub const ALL: [(Self, &'static str); 12] = [
        (Self::Fixed, "fixed"),
        (Self::TurnLeft, "turn_left"),
        (Self::TurnRight, "turn_right"),
        (Self::Tilt, "tilt"),
        (Self::TiltTurnLeft, "tilt_turn_left"),
        (Self::TiltTurnRight, "tilt_turn_right"),
        (Self::Awning, "awning"),
        (Self::SlideLeft, "slide_left"),
        (Self::SlideRight, "slide_right"),
        (Self::Panel, "panel"),
        (Self::DoorLeft, "door_left"),
        (Self::DoorRight, "door_right"),
    ];

    /// The key in the text form.
    #[must_use]
    pub fn key(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("fixed", |(_, k)| k)
    }

    /// The way of a key.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, k)| *k == key).map(|(s, _)| *s)
    }

    /// The same seen from the other side.
    #[must_use]
    pub const fn mirrored(self) -> Self {
        match self {
            Self::TurnLeft => Self::TurnRight,
            Self::TurnRight => Self::TurnLeft,
            Self::TiltTurnLeft => Self::TiltTurnRight,
            Self::TiltTurnRight => Self::TiltTurnLeft,
            Self::SlideLeft => Self::SlideRight,
            Self::SlideRight => Self::SlideLeft,
            Self::DoorLeft => Self::DoorRight,
            Self::DoorRight => Self::DoorLeft,
            other => other,
        }
    }

    /// Whether it opens.
    #[must_use]
    pub const fn opens(self) -> bool {
        !matches!(self, Self::Fixed | Self::Panel)
    }
}

/// How large a column or a row is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    /// A share of what the fixed ones leave.
    Share(f64),
    /// So many meters clear.
    Meters(f64),
}

impl Default for Size {
    fn default() -> Self {
        Self::Share(1.0)
    }
}

impl Size {
    fn parse(text: &str) -> Option<Self> {
        let (number, meters) = match text.strip_suffix('m') {
            Some(number) => (number, true),
            None => (text, false),
        };
        let value: f64 = number.trim().parse().ok()?;
        let good = value.is_finite() && value >= if meters { LEAST } else { 0.01 };
        (good && value <= 100.0).then_some(if meters {
            Self::Meters(value)
        } else {
            Self::Share(value)
        })
    }

    fn to_text(self) -> String {
        match self {
            Self::Share(v) => v.to_string(),
            Self::Meters(v) => format!("{v}m"),
        }
    }
}

/// A row of a column.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Row {
    /// Its height.
    pub size: Size,
    /// What the pane does.
    pub sash: Sash,
}

/// A column of rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    /// Its width.
    pub size: Size,
    count: usize,
    rows: [Row; MAX_ROWS],
}

impl Default for Column {
    fn default() -> Self {
        Self {
            size: Size::default(),
            count: 1,
            rows: [Row::default(); MAX_ROWS],
        }
    }
}

impl Column {
    /// The rows from the bottom up.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows[..self.count]
    }

    /// The rows, to change them.
    pub fn rows_mut(&mut self) -> &mut [Row] {
        &mut self.rows[..self.count]
    }

    /// Makes it `count` rows, new ones fixed and on top.
    pub fn set_count(&mut self, count: usize) {
        let count = count.clamp(1, MAX_ROWS);
        for row in &mut self.rows[self.count.min(count)..count] {
            *row = Row::default();
        }
        self.count = count;
    }
}

/// A division.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sashes {
    count: usize,
    columns: [Column; MAX_COLUMNS],
}

impl Default for Sashes {
    fn default() -> Self {
        Self {
            count: 1,
            columns: [Column::default(); MAX_COLUMNS],
        }
    }
}

/// A pane of a door or window with its place in the opening, in meters from the lower left corner
/// as seen from the facing side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    /// From its left to its right.
    pub x: (f64, f64),
    /// From its bottom to its top.
    pub z: (f64, f64),
    /// What it does.
    pub sash: Sash,
}

/// `sizes` along the clear length `clear` with bars of `bar` between them; `None` when one of
/// them gets too small.
fn spread(sizes: impl Iterator<Item = Size> + Clone, clear: f64, bar: f64) -> Option<Vec<f64>> {
    let (mut fixed, mut shares, mut count) = (0.0, 0.0, 0_u32);
    for size in sizes.clone() {
        count += 1;
        match size {
            Size::Meters(v) => fixed += v,
            Size::Share(v) => shares += v,
        }
    }
    let rest = clear - fixed - bar * f64::from(count.saturating_sub(1));
    // All of them fixed: they are stretched to fill the frame.
    let stretch = if shares <= 0.0 && fixed > 0.0 {
        (fixed + rest) / fixed
    } else {
        1.0
    };
    let out: Vec<f64> = sizes
        .map(|size| match size {
            Size::Meters(v) => v * stretch,
            Size::Share(v) => rest * v / shares,
        })
        .collect();
    out.iter().all(|v| *v >= LEAST).then_some(out)
}

impl Sashes {
    /// The division of a text; `None` for one that is none.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut out = Self {
            count: 0,
            ..Self::default()
        };
        for column in text.split('|') {
            let place = out.columns.get_mut(out.count)?;
            place.count = 0;
            let (size, rows) = column.split_once('=').unwrap_or(("1", column));
            place.size = Size::parse(size.trim())?;
            for row in rows.split('/') {
                let (size, key) = row.split_once(':')?;
                *place.rows.get_mut(place.count)? = Row {
                    size: Size::parse(size.trim())?,
                    sash: Sash::of_key(key.trim())?,
                };
                place.count += 1;
            }
            out.count += 1;
        }
        Some(out)
    }

    /// The text form.
    #[must_use]
    pub fn to_text(&self) -> String {
        let columns: Vec<String> = self
            .columns()
            .iter()
            .map(|c| {
                let rows: Vec<String> = c
                    .rows()
                    .iter()
                    .map(|r| format!("{}:{}", r.size.to_text(), r.sash.key()))
                    .collect();
                format!("{}={}", c.size.to_text(), rows.join("/"))
            })
            .collect();
        columns.join("|")
    }

    /// The columns from the left.
    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns[..self.count]
    }

    /// The columns, to change them.
    pub fn columns_mut(&mut self) -> &mut [Column] {
        &mut self.columns[..self.count]
    }

    /// Makes it `count` columns, new ones fixed and on the right.
    pub fn set_count(&mut self, count: usize) {
        let count = count.clamp(1, MAX_COLUMNS);
        for column in &mut self.columns[self.count.min(count)..count] {
            *column = Column::default();
        }
        self.count = count;
    }

    /// The panes in an opening of `width` by `height` with a frame and bars of `frame`; `None`
    /// when one has no room.
    #[must_use]
    pub fn panes(&self, width: f64, height: f64, frame: f64) -> Option<Vec<Pane>> {
        let mut out = Vec::new();
        let sizes = self.columns().iter().map(|c| c.size);
        let mut x = frame;
        for (column, wide) in self
            .columns()
            .iter()
            .zip(spread(sizes, width - 2.0 * frame, frame)?)
        {
            let sizes = column.rows().iter().map(|r| r.size);
            let mut z = frame;
            for (row, high) in column
                .rows()
                .iter()
                .zip(spread(sizes, height - 2.0 * frame, frame)?)
            {
                out.push(Pane {
                    x: (x, x + wide),
                    z: (z, z + high),
                    sash: row.sash,
                });
                z += high + frame;
            }
            x += wide + frame;
        }
        Some(out)
    }
}

/// The panes of `item` as inserts of their own at their places in its wall, each with what it
/// does; empty for one without a division or without room for it.
#[must_use]
pub fn parts(item: &Insert) -> Vec<(Insert, Sash)> {
    let panes = item
        .sashes
        .and_then(|s| s.panes(item.width, item.height, item.frame_width));
    // The left of the division lies on the side of the hinge; the exterior side sees the end of
    // the baseline on its left, the interior side its start.
    let hinge = item.hinge_direction();
    let mirrored = item.hand == Hand::Right;
    panes
        .into_iter()
        .flatten()
        .map(|pane| {
            let middle = f64::midpoint(pane.x.0, pane.x.1);
            let sash = if mirrored {
                pane.sash.mirrored()
            } else {
                pane.sash
            };
            let (kind, operation) = match sash {
                Sash::DoorLeft | Sash::DoorRight => (Kind::Door, Operation::SingleSwing),
                Sash::TurnLeft | Sash::TurnRight | Sash::TiltTurnLeft | Sash::TiltTurnRight => {
                    (Kind::Window, Operation::Casement)
                }
                Sash::Tilt => (Kind::Window, Operation::Hopper),
                Sash::Awning => (Kind::Window, Operation::Awning),
                _ => (Kind::Window, Operation::Fixed),
            };
            let right = matches!(
                sash,
                Sash::TurnRight | Sash::TiltTurnRight | Sash::DoorRight | Sash::SlideRight
            );
            let part = Insert {
                kind,
                distance: item.distance + hinge * (item.width / 2.0 - middle),
                width: pane.x.1 - pane.x.0,
                height: pane.z.1 - pane.z.0,
                sill: item.sill + pane.z.0,
                frame_width: match sash {
                    Sash::DoorLeft | Sash::DoorRight => 0.0,
                    Sash::Fixed | Sash::Panel => BEAD,
                    _ => SASH.min((pane.x.1 - pane.x.0).min(pane.z.1 - pane.z.0) / 4.0),
                },
                operation,
                hand: if right { Hand::Right } else { Hand::Left },
                sashes: None,
                surround: None,
                rise: 0.0,
                ..*item
            };
            (part, sash)
        })
        .collect()
}

/// The bars between the panes of `item`: from where to where along the baseline and above the
/// wall's base.
#[must_use]
pub fn bars(item: &Insert) -> Vec<((f64, f64), (f64, f64))> {
    let (Some(sashes), bar) = (item.sashes, item.frame_width) else {
        return Vec::new();
    };
    let Some(panes) = sashes.panes(item.width, item.height, bar) else {
        return Vec::new();
    };
    let hinge = item.hinge_direction();
    // From the left of the division to a stretch of the baseline.
    let along = |a: f64, b: f64| {
        let at = |x: f64| item.distance + hinge * (item.width / 2.0 - x);
        (at(a).min(at(b)), at(a).max(at(b)))
    };
    let mut out = Vec::new();
    let mut first = 0;
    for (k, column) in sashes.columns().iter().enumerate() {
        let rows = &panes[first..first + column.rows().len()];
        first += rows.len();
        let Some(low) = rows.first() else { continue };
        if k > 0 {
            out.push((
                along(low.x.0 - bar, low.x.0),
                (item.sill + bar, item.top() - bar),
            ));
        }
        for row in rows.iter().skip(1) {
            let z = item.sill + row.z.0;
            out.push((along(row.x.0, row.x.1), (z - bar, z)));
        }
    }
    out
}

/// Of each column of `parts` the pane that a cut `height` above the base goes through, or the one
/// next to it.
pub(crate) fn cut(parts: &[(Insert, Sash)], height: f64) -> impl Iterator<Item = &(Insert, Sash)> {
    let away = move |p: &Insert| (p.sill - height).max(height - p.top()).max(0.0);
    parts
        .chunk_by(|a, b| (a.0.distance - b.0.distance).abs() < 1.0e-9)
        .filter_map(move |column| {
            column
                .iter()
                .min_by(|a, b| away(&a.0).total_cmp(&away(&b.0)))
        })
}

/// The direction along the baseline a sliding pane goes, seen from `facing`.
#[must_use]
pub fn slides(sash: Sash, facing: Facing) -> Option<f64> {
    let side = if facing == Facing::Exterior {
        1.0
    } else {
        -1.0
    };
    match sash {
        Sash::SlideLeft => Some(side),
        Sash::SlideRight => Some(-side),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn a_division_reads_back_and_fills_the_frame() {
        let text = "1=1:turn_left|0.8m=0.4m:tilt/1:fixed|1=1:turn_right";
        let sashes = Sashes::parse(text).unwrap();
        assert_eq!(sashes.to_text(), text);
        let panes = sashes.panes(2.4, 1.5, 0.05).unwrap();
        assert_eq!(panes.len(), 4);
        assert!((panes[1].x.1 - panes[1].x.0 - 0.8).abs() < 1e-9);
        assert!((panes[1].z.1 - panes[1].z.0 - 0.4).abs() < 1e-9);
        assert!((panes[3].x.1 - 2.35).abs() < 1e-9);
        assert!((panes[2].z.1 - 1.45).abs() < 1e-9);
        // No room for a pane of 0.8 m in a narrow window.
        assert!(sashes.panes(0.9, 1.5, 0.05).is_none());
        for wrong in [
            "",
            "1:fixed/",
            "0:fixed",
            "1:castle",
            "nan:fixed",
            "1:fixed|",
        ] {
            assert!(Sashes::parse(wrong).is_none(), "{wrong}");
        }
        assert!(Sashes::parse(&["1:fixed"; 7].join("|")).is_none());
    }
}
