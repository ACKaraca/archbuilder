//! Several plans in one drawing: where each lies, which storey its title names, and how one is
//! laid over another.

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::{Found, Label, Meaning, P, Trace, far};

/// A plan among others in a drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The title written with it.
    pub title: String,
    /// Which storey it names: 0 for the ground floor, 1 for the first above it, -1 for the first
    /// below it.
    pub floor: i32,
    /// The last storey it names: "2-5. KAT PLANI" stands for four. As `floor` for a plan of one.
    pub last: i32,
    /// Where it lies: the least and the greatest x and y.
    pub area: [f64; 4],
    /// The height its marks state for the floor.
    pub level: Option<f64>,
}

/// The side of a cell of the raster that parts of a drawing are told apart on, in meters.
const CELL: f64 = 1.0;
/// How many empty cells lie between two parts.
const GAP: i64 = 2;
/// The most cells one line marks.
const LONGEST: f64 = 2000.0;

const ORDINALS: [(&[&str], i32); 9] = [
    (&["BİRİNCİ", "BIRINCI", "FIRST", "1ST"], 1),
    (&["İKİNCİ", "IKINCI", "SECOND", "2ND"], 2),
    (&["ÜÇÜNCÜ", "UCUNCU", "THIRD", "3RD"], 3),
    (&["DÖRDÜNCÜ", "DORDUNCU", "FOURTH", "4TH"], 4),
    (&["BEŞİNCİ", "BESINCI", "FIFTH", "5TH"], 5),
    (&["ALTINCI", "SIXTH", "6TH"], 6),
    (&["YEDİNCİ", "YEDINCI", "SEVENTH", "7TH"], 7),
    (&["SEKİZİNCİ", "SEKIZINCI", "EIGHTH", "8TH"], 8),
    (&["DOKUZUNCU", "NINTH", "9TH"], 9),
];

/// The storey that the title `text` of a plan names; the attic is 1000.
#[must_use]
pub fn floor_of(text: &str) -> Option<i32> {
    floors_of(text).map(|f| f[0])
}

/// The numbers that stand together before (`-1`) or after (`1`) the word at `at`: the least and
/// the greatest of "2-5", "2, 3 ve 4" or "2nd to 5th".
fn range(words: &[(&str, &str)], at: usize, way: isize) -> Option<[i32; 2]> {
    let number = |w: &str| {
        let bare = ["ST", "ND", "RD", "TH"]
            .iter()
            .find_map(|end| w.strip_suffix(end))
            .unwrap_or(w);
        bare.parse::<i32>().ok().filter(|n| (0..=200).contains(n))
    };
    let mut all: Vec<i32> = Vec::new();
    // Whether something between the last number and the next one ties them.
    let mut tied = true;
    let mut k = at;
    while let Some(next) = k.checked_add_signed(way).filter(|n| *n < words.len()) {
        let gap = words[k.max(next)].0;
        let word = words[next].1;
        tied |= gap.contains(['-', '\u{2013}', '\u{2014}', ',', '/', '&', '+']);
        if let Some(n) = number(word) {
            let onward = all.last().is_none_or(|l| (n > *l) == (way > 0) && n != *l);
            if !tied || !onward {
                break;
            }
            all.push(n);
            tied = false;
        } else if ["TO", "AND", "THROUGH", "VE", "İLE", "ILE"].contains(&word) {
            tied = true;
        } else if !(all.is_empty()
            && ["NORMAL", "TİPİK", "TIPIK", "TYPICAL", "BODRUM", "BASEMENT"].contains(&word))
        {
            break;
        }
        k = next;
    }
    let (low, high) = (*all.iter().min()?, *all.iter().max()?);
    // "0 1/50" is a storey and a scale.
    let whole = all.len() == 2 || usize::try_from(high - low).is_ok_and(|d| d + 1 == all.len());
    (all.len() > 1 && whole).then_some([low, high])
}

/// The first and the last storey that the title `text` of a plan names, the same for most.
#[must_use]
pub fn floors_of(text: &str) -> Option<[i32; 2]> {
    let upper = text.trim().to_uppercase().replace("i\u{307}", "İ");
    if upper.chars().count() > 80 {
        return None;
    }
    // Each word with what stands between the one before and it.
    let mut parts: Vec<(&str, &str)> = Vec::new();
    let mut rest = upper.as_str();
    while let Some(from) = rest.find(char::is_alphanumeric) {
        let (gap, tail) = rest.split_at(from);
        let end = tail
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(tail.len());
        parts.push((gap, &tail[..end]));
        rest = &tail[end..];
    }
    let words: Vec<&str> = parts.iter().map(|(_, w)| *w).collect();
    let storey = |w: &str| {
        matches!(
            w,
            "KAT"
                | "KATI"
                | "KATLAR"
                | "KATLARI"
                | "FLOOR"
                | "FLOORS"
                | "STOREY"
                | "STOREYS"
                | "STORY"
                | "STORIES"
                | "LEVEL"
                | "LEVELS"
        )
    };
    let at = words.iter().position(|w| storey(w));
    let plan = words.iter().any(|w| w.starts_with("PLAN"));
    // "1. KAT HOLÜ" is a room; a title ends with the storey or goes on with the word plan.
    let last = at.is_some_and(|k| k + 2 >= words.len() || range(&parts, k, 1).is_some());
    if !plan && !last {
        return None;
    }
    let digits = |w: &&str| w.parse::<i32>().ok().filter(|n| (0..=200).contains(n));
    let number = at
        .and_then(|k| {
            let before = k.checked_sub(1).and_then(|b| words.get(b));
            // "1. NORMAL KAT PLANI"
            let earlier = k.checked_sub(2).and_then(|b| words.get(b));
            before
                .and_then(digits)
                .or_else(|| words.get(k + 1).and_then(digits))
                .or_else(|| earlier.and_then(digits))
        })
        .or_else(|| {
            let named = |w: &&str| {
                ORDINALS
                    .iter()
                    .find(|(all, _)| all.contains(w))
                    .map(|(_, n)| *n)
            };
            at.and(words.iter().find_map(named))
        });
    let several = at.and_then(|k| range(&parts, k, -1).or_else(|| range(&parts, k, 1)));
    let one = |n: i32| [n, n];
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    if has(&["BODRUM", "BASEMENT"]) {
        let several = several.filter(|s| s[0] > 0).map(|[a, b]| [-b, -a]);
        return several.or(Some(one(-number.unwrap_or(1).max(1))));
    }
    if has(&["ZEMİN", "ZEMIN", "GROUND", "GİRİŞ", "GIRIS"]) && (at.is_some() || plan) {
        return Some(one(0));
    }
    if has(&["ÇATI", "CATI", "ATTIC"]) && at.is_some() {
        return Some(one(1000));
    }
    several.or(number.map(one))
}

fn cell(p: P) -> (i64, i64) {
    #[allow(clippy::cast_possible_truncation, reason = "clamped first")]
    let whole = |v: f64| (v / CELL).floor().clamp(-1.0e9, 1.0e9) as i64;
    (whole(p[0]), whole(p[1]))
}

/// The parts of a drawing: what lies apart from everything else.
fn parts(traces: &[Trace], role: &dyn Fn(u16) -> Option<Meaning>) -> Vec<[f64; 4]> {
    let mut marked: HashSet<(i64, i64)> = HashSet::new();
    for trace in traces {
        let role = role(trace.layer);
        // The frame of a sheet goes around several plans.
        let frame = role != Some(Meaning::Wall)
            && super::rectangle(&trace.points).is_some_and(|c| c.size.iter().all(|v| *v > 8.0));
        if role == Some(Meaning::Ignored) || frame {
            continue;
        }
        for pair in trace.points.windows(2) {
            let length = far(pair[0], pair[1]);
            if length > LONGEST {
                continue;
            }
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "at most the longest line in half cells"
            )]
            let steps = (length / (CELL * 0.5)).ceil().max(1.0) as u32;
            for k in 0..=steps {
                let t = f64::from(k) / f64::from(steps);
                let at = |i: usize| pair[0][i] + (pair[1][i] - pair[0][i]) * t;
                marked.insert(cell([at(0), at(1)]));
            }
        }
    }
    let mut order: Vec<(i64, i64)> = marked.iter().copied().collect();
    order.sort_unstable();
    let mut out = Vec::new();
    for first in order {
        if !marked.remove(&first) {
            continue;
        }
        let mut open = VecDeque::from([first]);
        let (mut lo, mut hi) = (first, first);
        while let Some((x, y)) = open.pop_front() {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
            for dx in -GAP..=GAP {
                for dy in -GAP..=GAP {
                    let next = (x + dx, y + dy);
                    if marked.remove(&next) {
                        open.push_back(next);
                    }
                }
            }
        }
        #[allow(clippy::cast_precision_loss, reason = "clamped to a billion")]
        let edge = |v: i64| v as f64 * CELL;
        out.push([edge(lo.0), edge(lo.1), edge(hi.0 + 1), edge(hi.1 + 1)]);
    }
    out.retain(|a| a[2] - a[0] >= 4.0 && a[3] - a[1] >= 4.0);
    out
}

/// How far `p` lies outside of `area`.
fn outside(area: &[f64; 4], p: P) -> f64 {
    let dx = (area[0] - p[0]).max(p[0] - area[2]).max(0.0);
    let dy = (area[1] - p[1]).max(p[1] - area[3]).max(0.0);
    dx.hypot(dy)
}

/// Whether `p` lies in `area`.
pub(super) fn holds(area: &[f64; 4], p: P) -> bool {
    outside(area, p) <= 0.0
}

/// The plans with a title that names a storey, the lowest first, each storey once.
pub(super) fn plans(
    traces: &[Trace],
    labels: &[Label],
    role: &dyn Fn(u16) -> Option<Meaning>,
) -> Vec<Plan> {
    let titles: Vec<(&Label, [i32; 2])> = labels
        .iter()
        .filter_map(|l| Some((l, l.text.lines().find_map(floors_of)?)))
        .collect();
    if titles.is_empty() {
        return Vec::new();
    }
    let parts = parts(traces, role);
    let mut found: BTreeMap<i32, Plan> = BTreeMap::new();
    let mut taken: HashSet<usize> = HashSet::new();
    // The title that lies nearest to a part names it.
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (t, (label, _)) in titles.iter().enumerate() {
        for (k, area) in parts.iter().enumerate() {
            let d = outside(area, label.at);
            if d < 12.0 {
                pairs.push((d, k, t));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, k, t) in pairs {
        let (label, [floor, last]) = titles[t];
        if taken.contains(&k) || found.contains_key(&floor) {
            continue;
        }
        taken.insert(k);
        let area = parts[k];
        let within: Vec<Label> = labels
            .iter()
            .filter(|l| outside(&area, l.at) < 1.0)
            .cloned()
            .collect();
        let title = label.text.lines().find(|l| floor_of(l).is_some());
        found.insert(
            floor,
            Plan {
                title: title.unwrap_or(&label.text).trim().to_owned(),
                floor,
                last,
                area,
                level: super::notes::usual_level(&within),
            },
        );
    }
    let mut out: Vec<Plan> = found.into_values().collect();
    // The attic is the storey over the highest that has a number.
    let highest = out.iter().map(|p| p.last).filter(|f| *f < 1000).max();
    if let Some(attic) = out.iter_mut().find(|p| p.floor == 1000) {
        attic.floor = highest.unwrap_or(0) + 1;
        attic.last = attic.floor;
    }
    out
}

/// How far `other` has to move to lie over `base`: where most of their walls stand on each other.
#[must_use]
pub fn over(base: &Found, other: &Found) -> P {
    let main = |f: &Found| {
        f.walls
            .iter()
            .filter(|w| w.bulge == 0.0)
            .max_by(|a, b| a.length().total_cmp(&b.length()))
            .map(|w| (w.end[1] - w.start[1]).atan2(w.end[0] - w.start[0]))
    };
    let Some(angle) = main(base) else {
        return [0.0; 2];
    };
    let mut out = [0.0; 2];
    for quarter in [0.0, std::f64::consts::FRAC_PI_2] {
        let view = super::Direction::of(angle + quarter);
        // The walls of this direction, by how far they lie to the side, with their lengths.
        let lines = |f: &Found| -> Vec<(f64, f64)> {
            f.walls
                .iter()
                .filter(|w| w.bulge == 0.0)
                .filter_map(|w| {
                    let ((_, a), (_, b)) = (view.see(w.start), view.see(w.end));
                    ((a - b).abs() < 0.05).then(|| (a.midpoint(b), w.length()))
                })
                .collect()
        };
        let (a, b) = (lines(base), lines(other));
        let mut votes: Vec<(f64, f64)> = a
            .iter()
            .flat_map(|(x, l)| b.iter().map(move |(y, m)| (x - y, l.min(*m))))
            .collect();
        votes.sort_by(|p, q| p.0.total_cmp(&q.0));
        // The two centimeters with the most length in them.
        let (mut best, mut sum, mut from) = ((0.0, 0.0), 0.0, 0);
        for k in 0..votes.len() {
            sum += votes[k].1;
            while votes[k].0 - votes[from].0 > 0.02 {
                sum -= votes[from].1;
                from += 1;
            }
            if sum > best.1 {
                best = (votes[from].0.midpoint(votes[k].0), sum);
            }
        }
        out[0] += view.across[0] * best.0;
        out[1] += view.across[1] * best.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_name_their_storey() {
        for (text, floor) in [
            ("ZEMİN KAT PLANI", 0),
            ("Zemin kat planı Ö:1/50", 0),
            ("GROUND FLOOR PLAN", 0),
            ("1. KAT PLANI", 1),
            ("2. NORMAL KAT PLANI", 2),
            ("First Floor Plan", 1),
            ("Level 3", 3),
            ("BODRUM KAT PLANI", -1),
            ("2. BODRUM KAT PLANI", -2),
            ("ÇATI KATI PLANI", 1000),
        ] {
            assert_eq!(floor_of(text), Some(floor), "{text}");
        }
        for (text, floors) in [
            ("2-5. KAT PLANI", [2, 5]),
            ("2.–5. NORMAL KATLAR PLANI", [2, 5]),
            ("1., 2. ve 3. KAT PLANI", [1, 3]),
            ("2nd to 5th Floor Plan", [2, 5]),
            ("Levels 2-4", [2, 4]),
            ("1-2. BODRUM KAT PLANI", [-2, -1]),
            ("PAFTA 1 2. KAT PLANI", [2, 2]),
            ("1/50 2. KAT PLANI", [2, 2]),
            ("3. KAT PLANI 1/50", [3, 3]),
        ] {
            assert_eq!(floors_of(text), Some(floors), "{text}");
        }
        for text in ["1. KAT HOLÜ GİRİŞİ", "SALON", "VAZİYET PLANI", "A-A KESİTİ"] {
            assert_eq!(floor_of(text), None, "{text}");
        }
    }
}
