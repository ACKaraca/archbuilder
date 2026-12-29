//! Panels of cross-laminated timber: the lamellas glued in turned layers and whether a panel of
//! them carries, as a strip of a floor or as a wall under a load from above. It helps to choose a
//! panel; it does not replace the design of an engineer or the approval of the maker.
//!
//! The lamellas are of C24, indoors, under a load of medium duration, with the material factor 1.25.
//! The turned layers carry no bending; what they give way in shear is worked out over the depth.

use serde::{Deserialize, Serialize};

/// The most lamellas of a panel.
pub const MOST: usize = 9;
/// The range of the thickness of a lamella, in millimeters.
pub const LAMELLA: (u8, u8) = (10, 60);
/// The longer and the shorter side of the largest panel that is commonly made and carried, in
/// meters.
pub const BILLET: [f64; 2] = [16.0, 3.5];
/// The density of a panel whose material says nothing, in kilograms per cubic meter.
pub const DENSITY: f64 = 480.0;
/// The lamellas of common panels, in millimeters.
pub const USUAL: [&[u8]; 7] = [
    &[30, 20, 30],
    &[30, 40, 30],
    &[40, 40, 40],
    &[40, 20, 20, 20, 40],
    &[40, 20, 40, 20, 40],
    &[40, 40, 40, 40, 40],
    &[40, 40, 40, 40, 40, 40, 40],
];

const GRAVITY: f64 = 9.81;
/// The strength as designed: the values of the lamellas by 0.8 / 1.25, in Pa.
const DESIGN: f64 = 0.8 / 1.25;
const BENDING: f64 = 24.0e6 * DESIGN;
const PRESSED: f64 = 21.0e6;
/// The shear along the lamellas and across the turned ones.
const SHEAR: f64 = 2.7e6 * DESIGN;
const ROLLING: f64 = 0.8e6 * DESIGN;
/// The elastic modulus, the one for buckling, and the shear moduli along and across, in Pa.
const E: f64 = 11.0e9;
const E_LOW: f64 = 7.4e9;
const G: f64 = 690.0e6;
const G_ROLLING: f64 = 50.0e6;
/// How much more a panel bends over the years, and the part of the live load that stays.
const CREEP: f64 = 0.8;
const STAYS: f64 = 0.3;
/// The slowest swing of a floor that is not felt as shaking, in hertz.
const SWING: f64 = 8.0;

/// The lamellas of a panel from face to face in millimeters, zero after the last; the first and
/// every second one run along the strip of a floor and up a wall.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Layup([u8; MOST]);

impl Layup {
    /// No panel of timber.
    pub const NONE: Self = Self([0; MOST]);

    /// The panel of `lamellas`; `None` unless they are an odd number from three on, each in
    /// [`LAMELLA`].
    #[must_use]
    pub fn new(lamellas: &[u8]) -> Option<Self> {
        let fits = |l: &u8| (LAMELLA.0..=LAMELLA.1).contains(l);
        let odd = lamellas.len() % 2 == 1 && (3..=MOST).contains(&lamellas.len());
        let mut out = [0; MOST];
        out.get_mut(..lamellas.len())?.copy_from_slice(lamellas);
        (odd && lamellas.iter().all(fits)).then_some(Self(out))
    }

    /// The panel that `text` names, such as `30-20-30`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let each = text.split(['-', ' ', '/', ',']).filter(|t| !t.is_empty());
        let read: Result<Vec<u8>, _> = each.map(str::parse).collect();
        Self::new(&read.ok()?)
    }

    /// Whether it is no such panel.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.0 == [0; MOST]
    }

    /// Whether it is none, or one that [`new`](Self::new) takes.
    #[must_use]
    pub fn valid(&self) -> bool {
        self.is_none() || Self::new(self.lamellas()) == Some(*self)
    }

    /// The lamellas, in millimeters.
    #[must_use]
    pub fn lamellas(&self) -> &[u8] {
        let end = self.0.iter().position(|l| *l == 0).unwrap_or(MOST);
        self.0.get(..end).unwrap_or_default()
    }

    /// The thickness, in meters.
    #[must_use]
    pub fn thickness(&self) -> f64 {
        self.lamellas().iter().map(|l| f64::from(*l)).sum::<f64>() / 1000.0
    }

    /// What a strip a meter wide is worth.
    #[must_use]
    pub fn section(&self) -> Section {
        let half = self.thickness() / 2.0;
        let mut at = -half;
        // Every lamella: whether it runs along, its lower and its upper face.
        let mut layers = Vec::new();
        for (k, l) in self.lamellas().iter().enumerate() {
            let next = at + f64::from(*l) / 1000.0;
            layers.push((k % 2 == 0, at, next));
            at = next;
        }
        let along = || layers.iter().filter(|l| l.0);
        let area = along().map(|(_, a, b)| b - a).sum::<f64>();
        let inertia = along()
            .map(|(_, a, b)| (b.powi(3) - a.powi(3)) / 3.0)
            .sum::<f64>();
        // The static moment of what lies below `z`.
        let below = |z: f64| {
            along()
                .map(|(_, a, b)| (a * a - b.min(z).max(*a).powi(2)) / 2.0)
                .sum::<f64>()
        };
        let mut give = 0.0;
        let mut most = [0.0_f64; 2];
        for (long, a, b) in &layers {
            const PARTS: u32 = 16;
            let step = (b - a) / f64::from(PARTS);
            for k in 0..PARTS {
                let s = below(a + step * (f64::from(k) + 0.5));
                give += s * s * step / if *long { G } else { G_ROLLING };
            }
            let peak = [*a, *b, 0.0_f64.clamp(*a, *b)];
            let peak = peak.into_iter().map(below).fold(0.0, f64::max);
            let slot = &mut most[usize::from(!long)];
            *slot = slot.max(peak);
        }
        Section {
            half,
            area,
            inertia,
            shear: if give > 0.0 {
                inertia * inertia / give
            } else {
                0.0
            },
            most,
        }
    }
}

impl std::fmt::Display for Layup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (k, l) in self.lamellas().iter().enumerate() {
            let dash = if k == 0 { "" } else { "-" };
            write!(f, "{dash}{l}")?;
        }
        Ok(())
    }
}

/// What a strip a meter wide is worth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    /// Half the thickness, in meters.
    pub half: f64,
    /// The area of the lamellas along it, in square meters.
    pub area: f64,
    /// Their moment of inertia, in m4.
    pub inertia: f64,
    /// The stiffness in shear, in newtons.
    pub shear: f64,
    /// The largest static moment in a lamella along and in a turned one, in m3.
    pub most: [f64; 2],
}

/// What a use of a panel is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The bending.
    Bending,
    /// The shear, along or across the turned lamellas.
    Shear,
    /// How far it bends, at once and over the years.
    Sag,
    /// How slowly it swings under steps.
    Swing,
    /// The pressure from above with the buckling.
    Buckling,
}

/// The uses of a strip of a floor over `span` meters, with `dead` and `live` in newtons on a
/// square meter besides its own `mass` in kilograms for one.
#[must_use]
pub fn floor(layup: &Layup, span: f64, mass: f64, dead: f64, live: f64) -> [(What, f64); 4] {
    let s = layup.section();
    let dead = dead + mass * GRAVITY;
    let load = 1.35 * dead + 1.5 * live;
    let bending = load * span * span / 8.0 * s.half / s.inertia / BENDING;
    let push = load * span / 2.0 / s.inertia;
    let shear = (push * s.most[0] / SHEAR).max(push * s.most[1] / ROLLING);
    let sag = |q: f64| {
        5.0 * q * span.powi(4) / (384.0 * E * s.inertia) + q * span * span / (8.0 * s.shear)
    };
    let years = dead * (1.0 + CREEP) + live * (1.0 + STAYS * CREEP);
    let sagged = (sag(dead + live) * 300.0 / span).max(sag(years) * 250.0 / span);
    // The swing of a strip on two supports from how far its own weight bends it, the shear too.
    let swing = 0.18 * (GRAVITY / sag(dead)).sqrt();
    [
        (What::Bending, bending),
        (What::Shear, shear),
        (What::Sag, sagged),
        (What::Swing, SWING / swing),
    ]
}

/// The use of a wall `height` meters high under `load` newtons, as designed, on a meter of it.
#[must_use]
pub fn wall(layup: &Layup, height: f64, load: f64) -> (What, f64) {
    let s = layup.section();
    let slender = height / (s.inertia / s.area).sqrt();
    let related = slender / std::f64::consts::PI * (PRESSED / E_LOW).sqrt();
    let k = 0.5 * (1.0 + 0.1 * (related - 0.3) + related * related);
    let left = if related > 0.3 {
        1.0 / (k + (k * k - related * related).max(0.0).sqrt())
    } else {
        1.0
    };
    (
        What::Buckling,
        load / (s.area * left.min(1.0) * PRESSED * DESIGN),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_of_five_lamellas_is_worth_what_a_hand_calculation_says() {
        let layup = Layup::parse("40-20-40-20-40").unwrap_or_default();
        assert_eq!(layup.to_string(), "40-20-40-20-40");
        let s = layup.section();
        assert!((s.half - 0.08).abs() < 1e-12);
        assert!((s.area - 0.12).abs() < 1e-12);
        // 3 x 4^3/12 and 2 x 4 x 6^2, for a meter: 30 400 cm4.
        assert!((s.inertia - 3.04e-4).abs() < 1e-9, "{s:?}");
        // The turned lamellas take the static moment of the outer one: 4 x 6 cm2.
        assert!((s.most[1] - 0.0024).abs() < 1e-9, "{s:?}");
        assert!((s.most[0] - 0.0026).abs() < 1e-9, "{s:?}");
        // Far softer in shear than a solid panel (5/6 G A = 92 MN), as the makers give it.
        assert!((8.0e6..25.0e6).contains(&s.shear), "{s:?}");
        let uses = floor(&layup, 4.5, 77.0, 1_500.0, 2_000.0);
        let part = |w| uses.iter().find(|u| u.0 == w).map_or(0.0, |u| u.1);
        // 6.05 kN/m2: 15.3 kNm on 3800 cm3 of 15.36 MPa.
        assert!((part(What::Bending) - 0.262).abs() < 0.005, "{uses:?}");
        assert!((part(What::Shear) - 0.21).abs() < 0.01, "{uses:?}");
        assert!(part(What::Sag) > part(What::Bending), "{uses:?}");
        let low = wall(&layup, 3.0, 100_000.0).1;
        assert!(low > 0.0 && low < wall(&layup, 6.0, 100_000.0).1);
        assert!(Layup::parse("40-40").is_none() && Layup::parse("90-90-90").is_none());
    }
}
