//! Heights written in a plan: marks of levels, and the sizes of doors and windows.

use super::{Label, Opening, Wall, far};

/// The number `text` starts with, a comma or a point before its decimals, and what follows it.
fn number(text: &str) -> Option<(f64, &str)> {
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    let digits = digits.trim_end_matches(['.', ',']);
    let value: f64 = digits.replace(',', ".").parse().ok()?;
    value.is_finite().then_some((value, rest))
}

/// The height a mark such as `±0.00` or `KOT +3,20` states, in meters.
#[must_use]
pub fn level(text: &str) -> Option<f64> {
    let text = text.trim();
    let at = text.find(['+', '-', '\u{2212}', '±'])?;
    let before = text[..at].trim().trim_end_matches([':', '=']);
    if before.chars().filter(|c| c.is_alphabetic()).count() > 12
        || before.chars().any(|c| c.is_ascii_digit())
    {
        return None;
    }
    let sign = text[at..].chars().next()?;
    let rest = &text[at + sign.len_utf8()..];
    // Some write the plus and the minus after each other.
    let rest = rest.trim_start_matches(['-', '/']).trim_start();
    let (value, after) = number(rest)?;
    let written = &rest[..rest.len() - after.len()];
    let decimals = written.split(['.', ',']).nth(1).map_or(0, str::len);
    let after = after.trim().to_lowercase();
    let sound = (2..=3).contains(&decimals)
        && value.abs() < 1000.0
        && (after.is_empty() || after == "m" || after == "kotu" || after == "kot");
    sound.then_some(if sign == '+' || sign == '±' {
        value
    } else {
        -value
    })
}

/// The level that most of `labels` state.
pub(super) fn usual_level(labels: &[Label]) -> Option<f64> {
    let mut counts: Vec<(f64, usize)> = Vec::new();
    for value in labels.iter().filter_map(|l| level(&l.text)) {
        match counts.iter_mut().find(|(v, _)| (*v - value).abs() < 0.005) {
            Some((_, n)) => *n += 1,
            None => counts.push((value, 1)),
        }
    }
    // Of as many marks the higher one: a wet room lies lower than the floor.
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0)))
        .map(|(v, _)| v)
}

/// The width and height a size such as `90/210` or `150x140` states, in meters.
fn size(text: &str) -> Option<(f64, f64)> {
    let (w, rest) = number(text.trim())?;
    let rest = rest.trim_start().strip_prefix(['/', 'x', 'X', '×'])?;
    let (h, rest) = number(rest.trim_start())?;
    let rest = rest.trim();
    // Both in meters, centimeters or millimeters; `1/50` is a scale.
    let unit = |v: f64| -> f64 {
        match v {
            v if v < 10.0 => 1.0,
            v if v < 300.0 || (v < 1000.0 && w.min(h) < 300.0) => 100.0,
            _ => 1000.0,
        }
    };
    let scale = unit(w);
    if (unit(h) - scale).abs() > 0.5 {
        return None;
    }
    let (w, h) = (w / scale, h / scale);
    (rest.is_empty() && (0.3..=8.0).contains(&w) && (0.3..=5.0).contains(&h)).then_some((w, h))
}

/// The height of a sill such as `P:90` or `SILL 0.90`, in meters.
fn sill(text: &str) -> Option<f64> {
    let upper = text.trim().to_uppercase();
    let rest = ["PARAPET", "DENİZLİK", "DENIZLIK", "SILL", "PH", "P"]
        .iter()
        .find_map(|w| upper.strip_prefix(w))?;
    let rest = rest.trim_start_matches([':', '=', '.', ' ']);
    let (v, after) = number(rest)?;
    let v = if v > 3.0 { v / 100.0 } else { v };
    let after = after.trim();
    ((after.is_empty() || after == "CM" || after == "M") && (0.05..=2.5).contains(&v)).then_some(v)
}

/// Where a text stands, with the size and the sill it gives.
type Written = ([f64; 2], Option<(f64, f64)>, Option<f64>);

/// Gives `openings` the heights written beside them.
pub(super) fn heights(openings: &mut [Opening], walls: &[Wall], labels: &[Label]) {
    let sizes: Vec<Written> = labels
        .iter()
        .flat_map(|l| l.text.lines().map(move |t| (l.at, t)))
        .map(|(at, t)| (at, size(t), sill(t)))
        .filter(|(_, size, sill)| size.is_some() || sill.is_some())
        .collect();
    for opening in openings {
        let Some(wall) = walls.get(opening.wall) else {
            continue;
        };
        let middle = wall.point(opening.at);
        let near = |at: [f64; 2]| {
            let d = far(at, middle);
            (d < opening.width * 0.5 + 1.2).then_some(d)
        };
        let best = |of: &dyn Fn(&Written) -> Option<f64>| {
            sizes
                .iter()
                .filter_map(|s| Some((near(s.0)?, of(s)?)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, v)| v)
        };
        // The written width says that the size is of this opening.
        opening.height = best(&|s| {
            s.1.filter(|(w, _)| (w - opening.width).abs() < 0.13)
                .map(|(_, h)| h)
        });
        if opening.kind == super::Kind::Window {
            opening.sill = best(&|s| s.2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_are_read_from_their_marks() {
        assert_eq!(level("±0.00"), Some(0.0));
        assert_eq!(level("+3,20"), Some(3.2));
        assert_eq!(level("KOT: -0.15"), Some(-0.15));
        assert_eq!(level("+0.00 kotu"), Some(0.0));
        for other in ["3.20", "+3", "A-101", "12-13.50", "2+1.50 oda", "-12"] {
            assert_eq!(level(other), None, "{other}");
        }
        assert_eq!(size("90/210"), Some((0.9, 2.1)));
        assert_eq!(size("1500 x 1400"), Some((1.5, 1.4)));
        assert_eq!(size("1/50"), None);
        assert_eq!(size("400/140"), Some((4.0, 1.4)));
        assert_eq!(size("600x1200"), Some((0.6, 1.2)));
        assert_eq!(sill("P: 90"), Some(0.9));
        assert_eq!(sill("PLAN 1"), None);
    }
}
