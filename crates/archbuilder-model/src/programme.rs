//! The construction programme: tasks with a duration in working days that follow each other, and
//! the elements each of them builds. It is kept with the project as text. The days, the tasks
//! without slack and what stands on a day are worked out from it and never stored.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::circuit::Diagram;
use crate::spatial;
use crate::types::{self, project};

/// The longest text the project keeps for the programme, in bytes.
pub const MAX_BYTES: u64 = 1_048_576;
/// The most tasks.
pub const MAX_TASKS: usize = 2000;
/// The most working days of a task.
pub const MAX_DAYS: u32 = 3650;
/// The longest name, in characters.
const LONGEST: usize = 200;
/// The first and the last day a programme may start on: 1900 and 2200.
const REACH: (i64, i64) = (-25_567, 84_006);

/// The kinds of elements that are built, in the order of the choice in the window.
pub const BUILT: [&str; 27] = [
    types::FOUNDATION,
    types::COLUMN,
    types::BEAM,
    types::BEAM_SYSTEM,
    types::TRUSS,
    types::CONNECTION,
    types::REBAR,
    types::FLOOR,
    types::FLOOR_EDGE,
    types::STAIR,
    types::RAMP,
    types::ELEVATOR,
    types::WALL,
    types::WALL_OPENING,
    types::ROOF,
    types::ROOF_EXTRUSION,
    types::DORMER,
    types::DOOR,
    types::WINDOW,
    types::FAMILY_INSERT,
    types::RUN,
    types::CEILING,
    types::RAILING,
    types::COMPONENT,
    types::VERTICAL_OPENING,
    types::SHAFT,
    types::MASS,
];

/// The most holidays, and the most days of one.
const MAX_HOLIDAYS: usize = 500;
const LONGEST_HOLIDAY: i64 = 366;
/// The names of the task that sets the site up, in English and Turkish.
const SET_UP: [&str; 2] = ["Site set-up", "Şantiye kurulumu"];
/// The names of the task that clears it.
const CLEAR: [&str; 2] = ["Site clearance", "Şantiye sökümü"];

/// A task.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Task {
    /// Its number, which others name it by.
    pub id: u32,
    /// What is done.
    pub name: String,
    /// The working days it takes; none for a milestone.
    pub days: u32,
    /// The tasks that are done before it starts.
    pub after: Vec<u32>,
    /// The day it does not start before, as year-month-day; empty for as soon as it can.
    pub not_before: String,
    /// The kinds of elements it builds.
    pub kinds: Vec<String>,
    /// The storey of those elements; without one, those of every storey.
    pub storey: Option<ObjectId>,
    /// Elements it builds whatever their kind and storey.
    pub elements: Vec<ObjectId>,
    /// Whether it takes `elements` away instead, which stand until it is done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removes: bool,
}

/// A construction programme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Programme {
    /// The first day, as year-month-day.
    pub start: String,
    /// The days of the week on which work is done, from Monday on.
    pub week: [bool; 7],
    /// The first and the last day of each holiday, counted from 1970.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holidays: Vec<(i64, i64)>,
    /// The tasks, in the order they are shown.
    pub tasks: Vec<Task>,
}

impl Default for Programme {
    fn default() -> Self {
        Self {
            start: String::new(),
            week: [true, true, true, true, true, true, false],
            holidays: Vec::new(),
            tasks: Vec::new(),
        }
    }
}

/// When a task is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Its first day, counted from 1970.
    pub start: i64,
    /// The day after its last one.
    pub end: i64,
    /// Whether the end of the work moves when it is late.
    pub critical: bool,
}

/// The day `text` (year-month-day), counted from 1970.
#[must_use]
pub fn day_of(text: &str) -> Option<i64> {
    let mut parts = text.trim().split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    // Years from March on, so that the leap day is the last one.
    let shifted = year - i64::from(month <= 2);
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let count = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    // A day that a month does not have comes back as another one.
    (date_of(count) == (year, month, day)).then_some(count)
}

/// The year, the month and the day of `day`, counted from 1970.
#[must_use]
pub fn date_of(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    (
        year + era * 400 + i64::from(month <= 2),
        month,
        of_year - (153 * shifted + 2) / 5 + 1,
    )
}

/// `day`, counted from 1970, as year-month-day.
#[must_use]
pub fn text_of(day: i64) -> String {
    let (year, month, day) = date_of(day);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The holidays written in `text`, each a day or `first..last`, with commas between; `None` when
/// one of them is not a day.
#[must_use]
pub fn holidays_of(text: &str) -> Option<Vec<(i64, i64)>> {
    text.split([',', ';', '\n'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let (a, b) = t.split_once("..").unwrap_or((t, t));
            let (a, b) = (day_of(a)?, day_of(b)?);
            (a <= b).then_some((a, b))
        })
        .collect()
}

/// `holidays` as [`holidays_of`] reads them.
#[must_use]
pub fn holidays_text(holidays: &[(i64, i64)]) -> String {
    let one = |(a, b): &(i64, i64)| {
        if a == b {
            text_of(*a)
        } else {
            format!("{}..{}", text_of(*a), text_of(*b))
        }
    };
    holidays.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// The public holidays of Turkey with a fixed date in the years of `first` to `last`.
#[must_use]
pub fn fixed_holidays(first: i64, last: i64) -> Vec<(i64, i64)> {
    const DAYS: [&str; 7] = [
        "01-01", "04-23", "05-01", "05-19", "07-15", "08-30", "10-29",
    ];
    (date_of(first).0..=date_of(last).0)
        .take(20)
        .flat_map(|y| {
            DAYS.iter()
                .filter_map(move |d| day_of(&format!("{y:04}-{d}")))
        })
        .map(|d| (d, d))
        .collect()
}

/// The height of a task of the chart, and the room for its name, in millimeters.
const ROW: f64 = 5.0;
const NAMES: f64 = 75.0;
/// The width of the chart when none is given, in millimeters.
pub const CHART_WIDTH: f64 = 380.0;

/// The bar chart of the programme for a sheet, `width` millimeters wide: the months above, a bar
/// for each task with its days, hatched where the end of the work hangs on it.
#[must_use]
pub fn chart(snapshot: &Snapshot, width: f64) -> Diagram {
    let programme = of(snapshot);
    let spans = programme.spans();
    let mut out = Diagram::default();
    let (Some(first), Some(last)) = (
        spans.iter().map(|s| s.start).min(),
        spans.iter().map(|s| s.end).max(),
    ) else {
        return out;
    };
    let last = last.max(first + 1);
    let width = if width > 0.0 { width } else { CHART_WIDTH }.max(NAMES + 60.0);
    #[allow(clippy::cast_precision_loss, reason = "days of a calendar")]
    let x = |day: i64| NAMES + (width - NAMES) * (day - first) as f64 / (last - first) as f64;
    let mut y = -2.0 * ROW;
    #[allow(clippy::cast_precision_loss, reason = "the tasks of a programme")]
    let foot = y - ROW * spans.len() as f64;
    // A line for each month, and its name where there is room for it.
    let mut free = f64::NEG_INFINITY;
    for day in first..last {
        let (year, month, d) = date_of(day);
        if day != first && d != 1 {
            continue;
        }
        out.lines.push([[x(day), -ROW], [x(day), foot]]);
        if x(day) >= free && x(day) + 14.0 <= width {
            out.texts
                .push(([x(day) + 1.0, -1.5 * ROW], format!("{year:04}-{month:02}")));
            free = x(day) + 16.0;
        }
    }
    let line = |out: &mut Diagram, y: f64| out.lines.push([[0.0, y], [width, y]]);
    line(&mut out, -ROW);
    line(&mut out, y);
    for (task, span) in programme.tasks.iter().zip(&spans) {
        let middle = y - ROW / 2.0;
        let mut name: String = task.name.chars().take(32).collect();
        if name.len() < task.name.len() {
            name.push('…');
        }
        out.texts
            .push(([1.0, middle], format!("{} {name}", task.id)));
        let (a, b) = (x(span.start), x(span.end));
        let (low, high) = (middle - 1.3, middle + 1.3);
        if span.start == span.end {
            // A milestone.
            let ring = [[a, high], [a + 1.3, middle], [a, low], [a - 1.3, middle]];
            for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                out.lines.push([*p, *q]);
            }
        } else {
            let ring = [[a, low], [b, low], [b, high], [a, high]];
            for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                out.lines.push([*p, *q]);
            }
            let mut at = a;
            while span.critical && at < b {
                let end = (at + high - low).min(b);
                out.lines.push([[at, low], [end, low + end - at]]);
                at += 2.0;
            }
        }
        let days = format!(
            "{} – {}",
            text_of(span.start),
            text_of((span.end - 1).max(span.start))
        );
        // After the bar, or before it when it ends near the edge.
        let wide = 38.0;
        if b + wide <= width {
            out.texts.push(([b + 2.0, middle], days));
        } else if a - wide >= NAMES {
            out.texts.push(([a - wide, middle], days));
        }
        y -= ROW;
        line(&mut out, y);
    }
    out.lines.push([[0.0, -ROW], [0.0, foot]]);
    out.lines.push([[width, -ROW], [width, foot]]);
    out.width = width;
    out.height = -foot;
    out
}

/// The programme of the project; an empty one when it has none.
#[must_use]
pub fn of(snapshot: &Snapshot) -> Programme {
    spatial::project(snapshot)
        .and_then(|p| {
            let text = types::text(&p.values, project::PROGRAMME)?.to_owned();
            serde_json::from_str(&text).ok()
        })
        .unwrap_or_default()
}

impl Programme {
    /// Whether the project can keep it: every task has a name and a number of its own, and none
    /// waits for itself.
    #[must_use]
    pub fn sound(&self) -> bool {
        let ids: BTreeSet<u32> = self.tasks.iter().map(|t| t.id).collect();
        let day = |t: &str| day_of(t).is_some_and(|d| (REACH.0..=REACH.1).contains(&d));
        day(&self.start)
            && self.week.contains(&true)
            && self.holidays.len() <= MAX_HOLIDAYS
            && self
                .holidays
                .iter()
                .all(|(a, b)| REACH.0 <= *a && a <= b && *b <= REACH.1 && b - a < LONGEST_HOLIDAY)
            && self.tasks.len() <= MAX_TASKS
            && ids.len() == self.tasks.len()
            && self.tasks.iter().all(|t| {
                !t.name.trim().is_empty()
                    && t.name.chars().count() <= LONGEST
                    && !t.name.contains(char::is_control)
                    && t.days <= MAX_DAYS
                    && (t.not_before.is_empty() || day(&t.not_before))
                    && t.after.iter().all(|a| ids.contains(a))
                    && t.kinds.iter().all(|k| BUILT.contains(&k.as_str()))
            })
            && self.order().is_some()
    }

    /// The places of the tasks, each after those it waits for; `None` when some wait in a circle.
    fn order(&self) -> Option<Vec<usize>> {
        let place: BTreeMap<u32, usize> = self
            .tasks
            .iter()
            .enumerate()
            .map(|(k, t)| (t.id, k))
            .collect();
        let mut waits: Vec<usize> = vec![0; self.tasks.len()];
        let mut next: Vec<Vec<usize>> = vec![Vec::new(); self.tasks.len()];
        for (k, task) in self.tasks.iter().enumerate() {
            for before in task.after.iter().filter_map(|a| place.get(a)) {
                waits[k] += 1;
                next[*before].push(k);
            }
        }
        let mut out: Vec<usize> = (0..waits.len()).filter(|k| waits[*k] == 0).collect();
        let mut at = 0;
        while let Some(k) = out.get(at).copied() {
            at += 1;
            for n in &next[k] {
                waits[*n] -= 1;
                if waits[*n] == 0 {
                    out.push(*n);
                }
            }
        }
        (out.len() == self.tasks.len()).then_some(out)
    }

    /// Whether work is done on `day`.
    #[must_use]
    pub fn works_on(&self, day: i64) -> bool {
        // The first of January 1970 was a Thursday.
        usize::try_from((day + 3).rem_euclid(7)).is_ok_and(|k| self.week[k])
            && !self.holidays.iter().any(|(a, b)| (*a..=*b).contains(&day))
    }

    /// The day after `days` working days from `from` on, or before them with `back`.
    fn along(&self, from: i64, days: u32, back: bool) -> i64 {
        let mut day = from;
        let mut left = days;
        // A sound week has a working day, so seven steps bring one.
        for _ in 0..u64::from(days) * 7 + 7 * (1 + self.free()) {
            if left == 0 {
                break;
            }
            let worked = if back { day - 1 } else { day };
            left -= u32::from(self.works_on(worked));
            day += if back { -1 } else { 1 };
        }
        day
    }

    /// The days of all holidays: no more weeks than that go by without a working day.
    fn free(&self) -> u64 {
        let days = self.holidays.iter().map(|(a, b)| b.abs_diff(*a) + 1);
        days.sum()
    }

    /// The working day `day` or the next one.
    fn working(&self, mut day: i64) -> i64 {
        for _ in 0..7 * (1 + self.free()) {
            if self.works_on(day) {
                break;
            }
            day += 1;
        }
        day
    }

    /// When each task is done; empty for a programme that is not sound.
    #[must_use]
    pub fn spans(&self) -> Vec<Span> {
        let (Some(first), Some(order)) = (day_of(&self.start), self.order()) else {
            return Vec::new();
        };
        let place: BTreeMap<u32, usize> = self
            .tasks
            .iter()
            .enumerate()
            .map(|(k, t)| (t.id, k))
            .collect();
        let mut out = vec![
            Span {
                start: first,
                end: first,
                critical: false,
            };
            self.tasks.len()
        ];
        for k in &order {
            let task = &self.tasks[*k];
            let ends = task
                .after
                .iter()
                .filter_map(|a| place.get(a))
                .map(|b| out[*b].end);
            let start = ends
                .chain(day_of(&task.not_before))
                .chain([first])
                .max()
                .unwrap_or(first);
            // A milestone is reached when the last task before it is done.
            let start = if task.days == 0 {
                start
            } else {
                self.working(start)
            };
            out[*k].start = start;
            out[*k].end = self.along(start, task.days, false);
        }
        let last = out.iter().map(|s| s.end).max().unwrap_or(first);
        let mut latest = vec![last; self.tasks.len()];
        for k in order.iter().rev() {
            let task = &self.tasks[*k];
            let start = self.along(latest[*k], task.days, true);
            out[*k].critical = start <= out[*k].start;
            for before in task.after.iter().filter_map(|a| place.get(a)) {
                latest[*before] = latest[*before].min(start);
            }
        }
        out
    }

    /// What tasks have taken away by `day`.
    #[must_use]
    pub fn gone(&self, spans: &[Span], day: i64) -> BTreeSet<ObjectId> {
        (self.tasks.iter().zip(spans))
            .filter(|(t, s)| t.removes && s.end <= day)
            .flat_map(|(t, _)| t.elements.iter().copied())
            .collect()
    }

    /// Adds the task that sets the site up with `elements` before all others and the one that
    /// clears it after them, each of `days` working days, or gives those it has the new ones.
    pub fn set_site(&mut self, elements: &[ObjectId], days: [u32; 2], turkish: bool) {
        let place = |tasks: &[Task], names: [&str; 2]| {
            (tasks.iter()).position(|t| names.contains(&t.name.as_str()))
        };
        for (names, days, clears) in [(SET_UP, days[0], false), (CLEAR, days[1], true)] {
            if let Some(k) = place(&self.tasks, names) {
                self.tasks[k].elements = elements.to_vec();
                self.tasks[k].days = days;
                continue;
            }
            let id = self.tasks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            let mut task = Task {
                id,
                name: names[usize::from(turkish)].to_owned(),
                days,
                elements: elements.to_vec(),
                removes: clears,
                ..Task::default()
            };
            if clears {
                let waited: BTreeSet<u32> =
                    self.tasks.iter().flat_map(|t| t.after.clone()).collect();
                let last = self.tasks.iter().map(|t| t.id);
                task.after = last.filter(|id| !waited.contains(id)).collect();
                self.tasks.push(task);
            } else {
                for other in self.tasks.iter_mut().filter(|t| t.after.is_empty()) {
                    other.after.push(id);
                }
                self.tasks.insert(0, task);
            }
        }
    }

    /// The place of the task that builds each element that has one: the first that names it, else
    /// the first with its kind and storey, else the first with its kind for every storey.
    #[must_use]
    pub fn builds(&self, snapshot: &Snapshot) -> BTreeMap<ObjectId, usize> {
        let mut named: BTreeMap<ObjectId, usize> = BTreeMap::new();
        for (k, task) in self.tasks.iter().enumerate().filter(|(_, t)| !t.removes) {
            for id in &task.elements {
                named.entry(*id).or_insert(k);
            }
        }
        let mut out = BTreeMap::new();
        for key in BUILT {
            let rules: Vec<(usize, Option<ObjectId>)> = self
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.removes && t.kinds.iter().any(|k| k == key))
                .map(|(k, t)| (k, t.storey))
                .collect();
            if rules.is_empty() && named.is_empty() {
                continue;
            }
            for object in spatial::objects(snapshot, key) {
                let on = storey_of(snapshot, object.id);
                let task = named.get(&object.id).copied().or_else(|| {
                    let here = rules.iter().find(|(_, s)| s.is_some() && *s == on);
                    here.or_else(|| rules.iter().find(|(_, s)| s.is_none()))
                        .map(|(k, _)| *k)
                });
                if let Some(task) = task {
                    out.insert(object.id, task);
                }
            }
        }
        out
    }
}

/// The storey that `id`, or what it is in, stands on.
#[must_use]
pub fn storey_of(snapshot: &Snapshot, mut id: ObjectId) -> Option<ObjectId> {
    for _ in 0..4 {
        id = spatial::get(snapshot, id)?.header.owner?;
        if spatial::type_of(snapshot, id).as_deref() == Some(types::STOREY) {
            return Some(id);
        }
    }
    None
}

/// A part of the work on a storey: its name in English and Turkish, the kinds it builds, how many
/// of them are built in a day and the least days it takes.
struct Part {
    names: [&'static str; 2],
    kinds: &'static [&'static str],
    rate: u32,
    least: u32,
}

const GROUND: Part = Part {
    names: ["Foundations", "Temel"],
    kinds: &[types::FOUNDATION],
    rate: 4,
    least: 5,
};
const FRAME: Part = Part {
    names: ["Structure", "Taşıyıcı sistem"],
    kinds: &[
        types::COLUMN,
        types::BEAM,
        types::BEAM_SYSTEM,
        types::TRUSS,
        types::CONNECTION,
        types::REBAR,
        types::FLOOR,
        types::FLOOR_EDGE,
        types::STAIR,
        types::RAMP,
    ],
    rate: 10,
    least: 6,
};
const WALLS: Part = Part {
    names: ["Walls", "Duvarlar"],
    kinds: &[types::WALL, types::WALL_OPENING],
    rate: 5,
    least: 3,
};
const SERVICES: Part = Part {
    names: ["Services", "Tesisat"],
    kinds: &[types::RUN, types::ELEVATOR],
    rate: 15,
    least: 3,
};
const OPENINGS: Part = Part {
    names: ["Doors and windows", "Kapı ve pencereler"],
    kinds: &[types::DOOR, types::WINDOW, types::FAMILY_INSERT],
    rate: 8,
    least: 2,
};
const FINISHES: Part = Part {
    names: ["Ceilings and furnishings", "Tavan ve donatılar"],
    kinds: &[types::CEILING, types::RAILING, types::COMPONENT],
    rate: 12,
    least: 3,
};
const ROOF: Part = Part {
    names: ["Roof", "Çatı"],
    kinds: &[types::ROOF, types::ROOF_EXTRUSION, types::DORMER],
    rate: 1,
    least: 7,
};

/// A first programme for the model as it stands: storey by storey from the foundations to the
/// furnishings, with durations by the number of elements for a person to correct.
#[must_use]
pub fn draft(snapshot: &Snapshot, start: &str, turkish: bool) -> Programme {
    let mut out = Programme {
        start: start.to_owned(),
        ..Programme::default()
    };
    // How many elements of each kind stand on each storey.
    let mut counts: BTreeMap<(ObjectId, &str), u32> = BTreeMap::new();
    for key in BUILT {
        for object in spatial::objects(snapshot, key) {
            if let Some(storey) = storey_of(snapshot, object.id) {
                *counts.entry((storey, key)).or_default() += 1;
            }
        }
    }
    let several = spatial::buildings(snapshot).len() > 1;
    for building in spatial::buildings(snapshot) {
        let prefix = types::text(&building.values, types::building::NAME)
            .filter(|_| several)
            .map(|n| format!("{n} · "))
            .unwrap_or_default();
        let storeys: Vec<(ObjectId, String)> = spatial::storeys(snapshot, building.id)
            .iter()
            .map(|s| {
                let name = types::text(&s.storey.values, types::storey::NAME).unwrap_or_default();
                (s.storey.id, format!("{prefix}{name}"))
            })
            .collect();
        let mut add = |storey: &(ObjectId, String), part: &Part, after: &[Option<u32>]| {
            let count: u32 = part
                .kinds
                .iter()
                .filter_map(|k| counts.get(&(storey.0, *k)))
                .sum();
            if count == 0 || out.tasks.len() >= MAX_TASKS {
                return None;
            }
            let id = u32::try_from(out.tasks.len()).ok()? + 1;
            let mut after: Vec<u32> = after.iter().flatten().copied().collect();
            after.dedup();
            out.tasks.push(Task {
                id,
                name: format!("{}: {}", storey.1, part.names[usize::from(turkish)]),
                days: count.div_ceil(part.rate).clamp(part.least, MAX_DAYS),
                after,
                kinds: part.kinds.iter().map(|k| (*k).to_owned()).collect(),
                storey: Some(storey.0),
                ..Task::default()
            });
            Some(id)
        };
        let grounds: Vec<Option<u32>> = storeys.iter().map(|s| add(s, &GROUND, &[])).collect();
        // The structure goes up first, then the walls between it.
        let mut below: Vec<Option<u32>> = grounds;
        let mut frames = Vec::new();
        for (k, storey) in storeys.iter().enumerate() {
            let columns = counts.contains_key(&(storey.0, types::COLUMN));
            let frame = add(storey, &FRAME, &below);
            if frame.is_some() {
                below = vec![frame];
            }
            // Without columns the walls carry the storey above.
            let bearing = (!columns).then(|| add(storey, &WALLS, &below));
            if let Some(walls @ Some(_)) = bearing {
                below = vec![walls];
            }
            frames.push((k, bearing));
        }
        let top = below;
        let roof: Vec<Option<u32>> = storeys.iter().map(|s| add(s, &ROOF, &top)).collect();
        for (k, bearing) in frames {
            let storey = &storeys[k];
            let walls = bearing
                .unwrap_or_else(|| add(storey, &WALLS, &top))
                .map(Some);
            let shell: Vec<Option<u32>> = walls.map_or_else(|| top.clone(), |w| vec![w]);
            let services = add(storey, &SERVICES, &shell);
            let mut dry = shell.clone();
            dry.extend(&roof);
            let openings = add(storey, &OPENINGS, &dry);
            let mut done = vec![services, openings];
            if done.iter().all(Option::is_none) {
                done = dry;
            }
            add(storey, &FINISHES, &done);
        }
    }
    out
}

/// What is not there yet on `day`, of what a task builds.
#[must_use]
pub fn waiting(builds: &BTreeMap<ObjectId, usize>, spans: &[Span], day: i64) -> BTreeSet<ObjectId> {
    builds
        .iter()
        .filter(|(_, k)| spans.get(**k).is_some_and(|s| s.start > day))
        .map(|(id, _)| *id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u32, days: u32, after: &[u32]) -> Task {
        Task {
            id,
            name: format!("T{id}"),
            days,
            after: after.to_vec(),
            ..Task::default()
        }
    }

    #[test]
    fn a_site_is_set_up_first_and_cleared_last_and_what_it_had_goes_with_it() {
        use arc_base::id::Identifier as _;
        let crane = ObjectId::from_u128(7);
        let mut p = Programme {
            start: "2027-03-01".into(),
            tasks: vec![task(1, 5, &[]), task(2, 3, &[1])],
            ..Programme::default()
        };
        p.set_site(&[crane], [2, 1], false);
        p.set_site(&[crane], [2, 1], true);
        assert!(p.sound());
        assert_eq!(p.tasks.len(), 4);
        assert_eq!(
            (p.tasks[1].after.as_slice(), p.tasks[3].after.as_slice()),
            (&[3][..], &[2][..])
        );
        let spans = p.spans();
        let last = spans[3].end;
        assert!(p.gone(&spans, last - 1).is_empty());
        assert!(p.gone(&spans, last).contains(&crane));
    }

    #[test]
    fn days_are_those_of_the_calendar() {
        assert_eq!(day_of("1970-01-01"), Some(0));
        assert_eq!(day_of("2000-03-01"), Some(11_017));
        assert_eq!(
            day_of("2028-02-29").map(text_of).as_deref(),
            Some("2028-02-29")
        );
        for wrong in [
            "2027-02-29",
            "2027-13-01",
            "2027-1",
            "x",
            "2027-04-31",
            "2027-01-00",
        ] {
            assert_eq!(day_of(wrong), None, "{wrong}");
        }
        for day in -200_000..200_000 {
            let (y, m, d) = date_of(day);
            assert_eq!(day_of(&format!("{y}-{m}-{d}")), Some(day));
        }
    }

    #[test]
    fn tasks_follow_each_other_over_the_weekend() {
        // The first of March 2027 is a Monday; Sundays are free.
        let mut p = Programme {
            start: "2027-03-01".to_owned(),
            tasks: vec![
                task(1, 5, &[]),
                task(2, 3, &[1]),
                task(3, 1, &[1]),
                task(4, 0, &[2, 3]),
            ],
            ..Programme::default()
        };
        assert!(p.sound());
        let spans = p.spans();
        let told: Vec<(String, String, bool)> = spans
            .iter()
            .map(|s| (text_of(s.start), text_of(s.end), s.critical))
            .collect();
        let day = |a: &str, b: &str, c| (format!("2027-03-{a}"), format!("2027-03-{b}"), c);
        // Saturday, a free Sunday, Monday and Tuesday.
        assert_eq!(
            told,
            [
                day("01", "06", true),
                day("06", "10", true),
                day("06", "07", false),
                day("10", "10", true),
            ]
        );
        p.tasks[1].not_before = "2027-03-14".to_owned();
        assert_eq!(text_of(p.spans()[1].start), "2027-03-15");
        assert!(!p.spans()[0].critical);
        p.tasks[0].after = vec![4];
        assert!(!p.sound() && p.spans().is_empty());
    }
}
