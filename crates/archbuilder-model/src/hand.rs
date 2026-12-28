//! Lines as a hand draws them: an edge becomes strokes that waver a little and run past its ends.
//! The same edge always gives the same strokes.

/// The longest an edge is drawn by one stroke; a longer one is gone over twice, in meters.
const SHORT: f64 = 0.4;
/// The distance between two points of a stroke, in meters.
const STEP: f64 = 0.35;
/// The most pieces of a stroke.
const PIECES: usize = 24;

/// Numbers from -1 to 1 that depend on `ends` and `salt` only.
struct Noise(u64);

impl Noise {
    fn new(ends: [[f64; 3]; 2], salt: u64) -> Self {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ salt;
        for v in ends.into_iter().flatten() {
            state = (state ^ (v * 1.0e4).round().to_bits()).wrapping_mul(0x0000_0100_0000_01b3);
            state ^= state >> 29;
        }
        Self(state)
    }

    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        #[allow(clippy::cast_precision_loss, reason = "the upper 32 bits")]
        let unit = ((z ^ (z >> 31)) >> 32) as f64 / f64::from(u32::MAX);
        2.0 * unit - 1.0
    }
}

/// The strokes of the edge from `a` to `b`, `strength` percent as loose as they get.
#[must_use]
pub fn strokes(a: [f64; 3], b: [f64; 3], strength: u8) -> Vec<Vec<[f64; 3]>> {
    let along = [0, 1, 2].map(|k| b[k] - a[k]);
    let length = along.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length < SHORT || strength == 0 {
        // Short pieces belong to curves: their ends must keep meeting.
        return vec![vec![a, b]];
    }
    let part = f64::from(strength.min(100)) / 100.0;
    let unit = along.map(|v| v / length);
    // Two directions across the edge: the second of a level edge is up.
    let side = {
        let across = unit[0].hypot(unit[1]);
        if across > 1.0e-6 {
            [-unit[1] / across, unit[0] / across, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        }
    };
    let up = [
        unit[1] * side[2] - unit[2] * side[1],
        unit[2] * side[0] - unit[0] * side[2],
        unit[0] * side[1] - unit[1] * side[0],
    ];
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small count"
    )]
    let pieces = ((length / STEP).ceil().min(PIECES as f64) as usize).max(2);
    (0..2)
        .map(|salt| {
            let mut noise = Noise::new([a, b], salt);
            // A long line wavers more than a short one, but never by more than a few centimeters.
            let sway = part * (0.012 * length).min(0.05);
            let past = part * (0.04 * length).min(0.18);
            let (from, to) = (
                past * noise.next(),
                length + past * (0.5 + 0.5 * noise.next()),
            );
            let waves = [0, 1].map(|_| [noise.next(), noise.next(), 3.0 * noise.next()]);
            (0..=pieces)
                .map(|n| {
                    #[allow(clippy::cast_precision_loss, reason = "a small count")]
                    let t = n as f64 / pieces as f64;
                    let off = waves.map(|[shift, bow, phase]| {
                        sway * (0.4 * shift
                            + bow * (std::f64::consts::PI * t).sin()
                            + 0.3 * (std::f64::consts::TAU * 1.7 * t + phase).sin())
                    });
                    let s = from + (to - from) * t;
                    [0, 1, 2].map(|k| a[k] + unit[k] * s + side[k] * off[0] + up[k] * off[1])
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_stays_near_its_edge_and_is_always_the_same() {
        let (a, b) = ([1.0, 2.0, 0.0], [7.0, 2.0, 3.0]);
        let made = strokes(a, b, 100);
        assert_eq!(made, strokes(a, b, 100));
        assert_eq!(made.len(), 2);
        assert_ne!(made.first(), made.get(1));
        for p in made.iter().flatten() {
            // The edge lies in the plane y = 2.
            assert!((p[1] - 2.0).abs() < 0.1, "{p:?}");
            assert!((0.8..=7.2).contains(&p[0]), "{p:?}");
        }
        assert_eq!(strokes(a, [1.1, 2.0, 0.0], 100), [[a, [1.1, 2.0, 0.0]]]);
        assert_eq!(strokes(a, b, 0), [[a, b]]);
    }
}
