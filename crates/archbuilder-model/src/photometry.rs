//! How a lamp spreads its light, read from the file of its maker and kept with its type.
//!
//! Two public formats are read: the one of the Illuminating Engineering Society (LM-63, `.ies`)
//! and EULUMDAT (`.ldt`). Either becomes the same even grid of directions: the angle from
//! straight down by [`DOWN`] steps, and the angle about the vertical axis by [`AROUND`] steps from
//! the plane C0, counterclockwise from above.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The angles from straight down to straight up, 2.5 degrees apart.
pub const DOWN: usize = 73;
/// The angles about the vertical axis, 15 degrees apart.
pub const AROUND: usize = 24;
/// The longest text a type keeps.
pub const MAX_BYTES: u64 = 8192;
/// The largest file that is read.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// The most angles a file may have one way.
const MOST_ANGLES: usize = 1000;
/// The most light and the most strength of a lamp that is believed, in lumen and candela.
const MOST: f64 = 1.0e8;
/// The digits of the strengths in the text.
const DIGITS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+/";
/// The largest strength in the text; all others are shares of it.
const WHOLE: f64 = 4095.0;

/// How a lamp spreads its light.
#[derive(Debug, Clone, PartialEq)]
pub struct Spread {
    /// What the file calls the lamp.
    pub name: String,
    /// The light that leaves it, in lumen.
    pub flux: f64,
    /// The size of what glows along C0, along C90 and upward, in meters; 0 for what is not told.
    pub size: [f64; 3],
    /// The strength in candela, plane by plane from C0, each from straight down.
    pub strengths: Vec<f64>,
}

/// The angle `value` between the sorted `angles`: the entry before it and the way to the next.
fn between(angles: &[f64], value: f64) -> Option<(usize, f64)> {
    let last = angles.len().checked_sub(1)?;
    let after = angles.partition_point(|a| *a <= value);
    let before = after.checked_sub(1)?;
    if before == last {
        return ((value - angles.get(last)?).abs() < 1.0e-6).then_some((last, 0.0));
    }
    let (a, b) = (angles.get(before)?, angles.get(after)?);
    Some((before, if b > a { (value - a) / (b - a) } else { 0.0 }))
}

/// The measured planes of a file: their angles about the axis, the angles from straight down,
/// and the strengths plane by plane.
struct Measured {
    around: Vec<f64>,
    down: Vec<f64>,
    strengths: Vec<f64>,
}

impl Measured {
    /// Whether the angles rise and every plane has a strength for each.
    fn sound(&self) -> bool {
        let rises = |a: &[f64]| a.windows(2).all(|w| matches!(w, [a, b] if a < b));
        !self.around.is_empty()
            && !self.down.is_empty()
            && rises(&self.around)
            && rises(&self.down)
            && self.strengths.len() == self.around.len() * self.down.len()
            && self.strengths.iter().all(|v| (0.0..=MOST).contains(v))
    }

    /// The strength in the plane `k` at `down` degrees; none beyond the measured angles.
    fn in_plane(&self, k: usize, down: f64) -> f64 {
        let Some((i, share)) = between(&self.down, down) else {
            return 0.0;
        };
        let at = |i: usize| {
            self.strengths
                .get(k * self.down.len() + i)
                .copied()
                .unwrap_or(0.0)
        };
        if share > 0.0 {
            at(i) + (at(i + 1) - at(i)) * share
        } else {
            at(i)
        }
    }

    /// The strengths on the even grid. A file with one plane is round; one with a quarter or half
    /// of the planes is mirrored to the rest.
    fn grid(&self) -> Vec<f64> {
        let first = self.around.first().copied().unwrap_or(0.0);
        let last = self.around.last().copied().unwrap_or(0.0);
        let folded = |c: f64| -> f64 {
            let span = last - first;
            if self.around.len() == 1 {
                first
            } else if (span - 90.0).abs() < 1.0 {
                let half = c % 180.0;
                if half > 90.0 { 180.0 - half } else { half }
            } else if (span - 180.0).abs() < 1.0 {
                // Half the planes, from C0 or from C90.
                let turned = (c - first).rem_euclid(360.0);
                first
                    + if turned > 180.0 {
                        360.0 - turned
                    } else {
                        turned
                    }
            } else {
                c
            }
        };
        let mut out = Vec::with_capacity(AROUND * DOWN);
        for a in 0..AROUND {
            #[expect(clippy::cast_precision_loss, reason = "a small count")]
            let c = folded(a as f64 * 360.0 / AROUND as f64);
            let (k, share, next) = match between(&self.around, c) {
                Some((k, share)) => (k, share, k + 1),
                // Between the last plane and the first.
                None => {
                    let k = self.around.len() - 1;
                    let gap = 360.0 - last + first;
                    let share = if gap > 0.0 {
                        ((c - last).rem_euclid(360.0) / gap).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (k, share, 0)
                }
            };
            for d in 0..DOWN {
                #[expect(clippy::cast_precision_loss, reason = "a small count")]
                let down = d as f64 * 180.0 / (DOWN - 1) as f64;
                let here = self.in_plane(k, down);
                out.push(if share > 0.0 {
                    here + (self.in_plane(next, down) - here) * share
                } else {
                    here
                });
            }
        }
        out
    }
}

/// The light of all of `strengths` on the even grid, in lumen.
fn flux_of(strengths: &[f64]) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "small counts")]
    let (step, turn) = (PI / (DOWN - 1) as f64, TAU / AROUND as f64);
    strengths
        .chunks(DOWN)
        .flat_map(|plane| {
            plane.iter().enumerate().map(move |(d, v)| {
                #[expect(clippy::cast_precision_loss, reason = "a small count")]
                let at = d as f64 * step;
                let (low, high) = ((at - step / 2.0).max(0.0), (at + step / 2.0).min(PI));
                v * (low.cos() - high.cos()) * turn
            })
        })
        .sum()
}

fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control() && *c != '|')
        .take(100)
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Spread {
    fn new(name: &str, flux: Option<f64>, size: [f64; 3], measured: &Measured) -> Option<Self> {
        if !measured.sound() {
            return None;
        }
        let strengths = measured.grid();
        let flux = flux
            .filter(|f| *f > 0.0)
            .unwrap_or_else(|| flux_of(&strengths));
        let sound = flux > 0.0 && flux <= MOST && size.iter().all(|s| (0.0..=20.0).contains(s));
        sound.then(|| Self {
            name: clean(name),
            flux,
            size,
            strengths,
        })
    }

    /// Reads the text of an IES or EULUMDAT file; `None` when it is neither, or holds what cannot
    /// be used: angles of another kind than about the vertical axis, or numbers out of range.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim_start_matches('\u{feff}');
        if text.lines().any(|l| l.trim_start().starts_with("TILT=")) {
            Self::read_ies(text)
        } else {
            Self::read_ldt(text)
        }
    }

    fn read_ies(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut names: Vec<String> = Vec::new();
        let tilt = loop {
            let line = lines.next()?.trim();
            if let Some(tilt) = line.strip_prefix("TILT=") {
                break tilt.trim().to_uppercase();
            }
            for key in ["[MANUFAC]", "[LUMCAT]", "[LUMINAIRE]"] {
                if let Some(rest) = line.strip_prefix(key) {
                    names.push(rest.trim().to_owned());
                }
            }
        };
        let mut numbers = lines
            .flat_map(|l| l.split(|c: char| c.is_whitespace() || c == ','))
            .filter(|w| !w.is_empty())
            .map(|w| w.parse::<f64>().ok().filter(|v| v.is_finite()));
        let mut next = || numbers.next().flatten();
        if tilt == "INCLUDE" {
            next()?;
            let count = count(next()?)?;
            for _ in 0..2 * count {
                next()?;
            }
        } else if tilt != "NONE" {
            return None;
        }
        let (lamps, lumens, factor) = (next()?, next()?, next()?);
        let (down, around) = (count(next()?)?, count(next()?)?);
        let (kind, unit) = (next()?, next()?);
        // Only angles about the vertical axis are of use here.
        if (kind - 1.0).abs() > 0.1 {
            return None;
        }
        let meter = if (unit - 1.0).abs() < 0.1 {
            0.3048
        } else {
            1.0
        };
        // A size below zero stands for something round.
        let (width, length, height) = (next()?.abs(), next()?.abs(), next()?.abs());
        let (ballast, _, _) = (next()?, next()?, next()?);
        let mut row = |n: usize| (0..n).map(|_| next()).collect::<Option<Vec<f64>>>();
        let (down_angles, around_angles) = (row(down)?, row(around)?);
        let strengths: Vec<f64> = row(down * around)?
            .into_iter()
            .map(|v| (v * factor * ballast).max(0.0))
            .collect();
        let measured = Measured {
            around: around_angles,
            down: down_angles,
            strengths,
        };
        // The strengths say what leaves the lamp; the lumens are those of the bare bulbs.
        let _ = (lamps, lumens);
        let name = names.join(" ");
        Self::new(
            &name,
            None,
            [length, width, height].map(|v| v * meter),
            &measured,
        )
    }

    fn read_ldt(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let word = |k: usize| lines.get(k).copied();
        let number = |k: usize| -> Option<f64> {
            let cell = word(k)?.replace(',', ".");
            cell.split_whitespace()
                .next()?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        let mirrored = count_or_none(number(2)?)?;
        let (planes, down) = (count(number(3)?)?, count(number(5)?)?);
        let millimeters = |k: usize| number(k).map(|v| v.abs() / 1000.0);
        let (length, width) = (millimeters(15)?, millimeters(16)?);
        let height = millimeters(17).unwrap_or(0.0);
        let (output, factor) = (number(22)? / 100.0, number(23)?);
        let sets = count(number(25)?)?;
        let mut bulbs = 0.0;
        for set in 0..sets.min(20) {
            bulbs += number(26 + 6 * set + 2)?;
        }
        let mut at = 26 + 6 * sets + 10;
        let mut row = |n: usize| -> Option<Vec<f64>> {
            let found = (at..at + n).map(number).collect::<Option<Vec<f64>>>();
            at += n;
            found
        };
        let (around, down_angles) = (row(planes)?, row(down)?);
        // The file leaves out the planes that are mirror images of others.
        let kept: Vec<f64> = match mirrored {
            0 => around,
            1 => vec![0.0],
            2 => around.into_iter().filter(|c| *c < 180.1).collect(),
            3 => around
                .into_iter()
                .filter(|c| (89.9..270.1).contains(c))
                .collect(),
            4 => around.into_iter().filter(|c| *c < 90.1).collect(),
            _ => return None,
        };
        let factor = if factor > 0.0 { factor } else { 1.0 };
        let strengths = row(kept.len() * down)?
            .into_iter()
            .map(|v| (v * factor * bulbs / 1000.0).max(0.0))
            .collect();
        let measured = Measured {
            around: kept,
            down: down_angles,
            strengths,
        };
        let name = [word(0), word(8)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        // The planes C0 and C180 are across a long lamp.
        let across = if width > 0.0 { width } else { length };
        Self::new(
            &name,
            Some(bulbs * output),
            [across, length, height],
            &measured,
        )
    }

    /// The strength in candela at the angle `down` from straight down and `around` from the plane
    /// C0, in radians.
    #[must_use]
    pub fn strength(&self, down: f64, around: f64) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "small counts")]
        let (d, a) = (
            (down / PI).clamp(0.0, 1.0) * (DOWN - 1) as f64,
            (around / TAU).rem_euclid(1.0) * AROUND as f64,
        );
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "within the grid"
        )]
        let (i, k) = ((d as usize).min(DOWN - 2), (a as usize).min(AROUND - 1));
        #[expect(clippy::cast_precision_loss, reason = "small counts")]
        let (s, t) = (d - i as f64, a - k as f64);
        let at = |k: usize, i: usize| {
            self.strengths
                .get(k % AROUND * DOWN + i)
                .copied()
                .unwrap_or(0.0)
        };
        let plane = |k: usize| at(k, i) + (at(k, i + 1) - at(k, i)) * s;
        plane(k) + (plane(k + 1) - plane(k)) * t
    }

    /// The area that glows as seen from the angle `down` from straight down and `around` from C0,
    /// in square meters.
    #[must_use]
    pub fn seen_area(size: [f64; 3], down: f64, around: f64) -> f64 {
        let [x, y, z] = size;
        let level = down.sin();
        x * y * down.cos().abs() + z * level * (y * around.cos().abs() + x * around.sin().abs())
    }

    /// The text a type keeps.
    #[must_use]
    pub fn to_text(&self) -> String {
        let most = self.strengths.iter().copied().fold(0.0, f64::max);
        let [x, y, z] = self.size;
        let mut out = format!("{}|{}|{x}|{y}|{z}|{most}|", clean(&self.name), self.flux);
        for v in &self.strengths {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to two digits"
            )]
            let n = if most > 0.0 {
                (v / most * WHOLE).round().clamp(0.0, WHOLE) as usize
            } else {
                0
            };
            for digit in [n / 64, n % 64] {
                out.push(char::from(DIGITS.get(digit).copied().unwrap_or(b'0')));
            }
        }
        out
    }

    /// The spread of [`Self::to_text`].
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(7, '|');
        let name = parts.next()?.to_owned();
        let mut number = |most: f64| {
            let value = parts.next()?.parse::<f64>().ok()?;
            (0.0..=most).contains(&value).then_some(value)
        };
        let flux = number(MOST)?;
        let size = [number(20.0)?, number(20.0)?, number(20.0)?];
        let most = number(MOST)?;
        let digit = |b: u8| DIGITS.iter().position(|d| *d == b);
        #[expect(clippy::cast_precision_loss, reason = "two digits")]
        let strengths: Vec<f64> = parts
            .next()?
            .as_bytes()
            .chunks(2)
            .map(|c| match c {
                [a, b] => Some((digit(*a)? * 64 + digit(*b)?) as f64 / WHOLE * most),
                _ => None,
            })
            .collect::<Option<_>>()?;
        (strengths.len() == AROUND * DOWN && flux > 0.0).then_some(Self {
            name,
            flux,
            size,
            strengths,
        })
    }

    /// Whether the lamp gives its light downward: what it gives above the level is little.
    #[must_use]
    pub fn points_down(&self) -> bool {
        self.strength(FRAC_PI_2 + 0.5, 0.0) < self.strength(0.0, 0.0) * 0.1
    }
}

/// A count of a file: a whole number from 1 on that is not too large.
fn count(value: f64) -> Option<usize> {
    count_or_none(value).filter(|n| *n > 0)
}

/// As [`count`], and zero.
fn count_or_none(value: f64) -> Option<usize> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "in range"
    )]
    (0.0..=1.0e3)
        .contains(&value)
        .then_some(value.round() as usize)
        .filter(|n| *n <= MOST_ANGLES)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A surface that glows by the cosine: 1000 lm, 318 cd straight down, none upward.
    fn cosine(down: f64) -> f64 {
        1000.0 / PI * down.to_radians().cos().max(0.0)
    }

    fn close(a: f64, b: f64, share: f64) -> bool {
        (a - b).abs() <= b.abs() * share + 1.0e-9
    }

    #[test]
    fn an_ies_file_gives_its_strengths_and_the_light_that_leaves_the_lamp() {
        let downs: Vec<f64> = (0..=18).map(|k| f64::from(k) * 5.0).collect();
        let words = |v: &[f64]| {
            v.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let row: Vec<f64> = downs.iter().map(|d| cosine(*d) / 2.0).collect();
        let text = format!(
            "IESNA:LM-63-2002\n[MANUFAC] Test\n[LUMCAT] P 60\nTILT=NONE\n1 1200 2 19 1 1 2 \
             0.6 1.2 0\n1 1 40\n{}\n0\n{}\n",
            words(&downs),
            words(&row)
        );
        let found = Spread::read(&text);
        assert!(found.is_some());
        let Some(found) = found else { return };
        assert_eq!(found.name, "Test P 60");
        assert!(close(found.flux, 1000.0, 0.01), "{}", found.flux);
        assert_eq!(found.size, [1.2, 0.6, 0.0]);
        for d in [0.0, 30.0, 61.0, 85.0] {
            let v = found.strength(f64::to_radians(d), 1.0);
            assert!((v - cosine(d)).abs() < 1.0, "{d}: {v}");
        }
        assert!(found.strength(2.0, 0.0).abs() < 1.0e-9 && found.points_down());
        let kept = Spread::parse(&found.to_text());
        assert!(kept.is_some_and(|k| k.name == found.name
            && close(k.strength(0.5, 0.2), found.strength(0.5, 0.2), 0.002)));
        assert!(found.to_text().len() as u64 <= MAX_BYTES);
        assert!(Spread::read(&text.replace("19 1 1 2", "19 1 3 2")).is_none());
        assert!(Spread::read(&text.replace("TILT=NONE\n1 ", "TILT=NONE\nx ")).is_none());
        assert!(Spread::read("no lamp").is_none());
    }

    #[test]
    fn a_eulumdat_file_with_a_quarter_of_the_planes_is_mirrored() {
        let mut lines: Vec<String> = ["Maker", "2", "4", "8", "45", "19", "5", "", "Line 120"]
            .map(str::to_owned)
            .to_vec();
        lines.extend(["", "", ""].map(str::to_owned));
        // Body and glowing surface, then shares, the factor, the tilt and one set of bulbs.
        lines.extend(
            [
                "1200", "100", "60", "1180", "80", "0", "0", "0", "0", "100", "80", "1", "0", "1",
            ]
            .map(str::to_owned),
        );
        lines.extend(["1", "LED", "2000", "4000", "80", "20"].map(str::to_owned));
        lines.extend(std::iter::repeat_n("0.5".to_owned(), 10));
        lines.extend((0..8).map(|k| (k * 45).to_string()));
        lines.extend((0..19).map(|k| (k * 5).to_string()));
        // C0, C45 and C90: twice as strong across the lamp as along it.
        for strong in [2.0, 1.5, 1.0] {
            lines.extend((0..19).map(|k| (cosine(f64::from(k) * 5.0) * strong / 2.0).to_string()));
        }
        let found = Spread::read(&lines.join("\r\n"));
        assert!(found.is_some());
        let Some(found) = found else { return };
        assert!(close(found.flux, 1600.0, 1.0e-9));
        assert_eq!(found.name, "Maker Line 120");
        assert_eq!(found.size, [0.08, 1.18, 0.0]);
        let at = |c: f64| found.strength(0.5, c.to_radians());
        for c in [180.0, 360.0] {
            assert!(close(at(c), at(0.0), 1.0e-6));
        }
        assert!(close(at(270.0), at(90.0), 1.0e-6) && close(at(0.0), 2.0 * at(90.0), 1.0e-6));
        assert!(close(at(135.0), at(45.0), 1.0e-6) && close(at(45.0), 1.5 * at(90.0), 1.0e-6));
    }
}
