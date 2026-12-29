//! The engineering arithmetic of the services, as pure functions in SI units.

/// The resistivity of copper at working temperature, in ohm square millimeters per meter.
pub const COPPER: f64 = 0.0175;

/// The current in amperes of a load of `va` volt-amperes at `volts`: line current of a
/// three-phase load when `poles` is 3 (`volts` is then line to line).
#[must_use]
pub fn current(va: f64, volts: f64, poles: u32) -> f64 {
    if volts <= 0.0 {
        return 0.0;
    }
    let factor = if poles >= 3 { 3.0_f64.sqrt() } else { 1.0 };
    va / (volts * factor)
}

/// The voltage lost over `length` meters of copper of `area` square millimeters carrying
/// `amperes`, at a power factor of 1: there and back for one phase, one root three times one way
/// for three.
#[must_use]
pub fn voltage_drop(amperes: f64, length: f64, area: f64, poles: u32) -> f64 {
    if area <= 0.0 {
        return 0.0;
    }
    let factor = if poles >= 3 { 3.0_f64.sqrt() } else { 2.0 };
    factor * length * amperes * COPPER / area
}

/// Gravity in meters per second squared.
const G: f64 = 9.81;
/// The roughness of drain pipes that standard capacity tables assume.
pub const DRAIN_ROUGHNESS: f64 = 0.001;

/// What flows in a duct or pipe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fluid {
    /// Kilograms per cubic meter.
    pub density: f64,
    /// Kinematic viscosity in square meters per second.
    pub viscosity: f64,
}

/// Air at 20 degrees.
pub const AIR: Fluid = Fluid {
    density: 1.2,
    viscosity: 1.5e-5,
};
/// Water at about 12 degrees, as drain tables take it.
pub const WATER: Fluid = Fluid {
    density: 1000.0,
    viscosity: 1.31e-6,
};

/// Natural gas at 15 °C.
pub const GAS: Fluid = Fluid {
    density: 0.75,
    viscosity: 1.47e-5,
};

/// The Darcy friction factor: `64/Re` in laminar flow, else Colebrook.
#[must_use]
pub fn friction_factor(reynolds: f64, relative_roughness: f64) -> f64 {
    if reynolds <= 0.0 {
        return 0.0;
    }
    if reynolds < 2300.0 {
        return 64.0 / reynolds;
    }
    let mut x = 7.0; // 1 / sqrt(f)
    for _ in 0..40 {
        x = -2.0 * (relative_roughness / 3.71 + 2.51 * x / reynolds).log10();
    }
    1.0 / (x * x)
}

/// The mean velocity of `flow` cubic meters per second in a round section.
#[must_use]
pub fn velocity(flow: f64, diameter: f64) -> f64 {
    if diameter <= 0.0 {
        return 0.0;
    }
    4.0 * flow / (std::f64::consts::PI * diameter * diameter)
}

/// The pressure lost per meter, in pascals, by Darcy-Weisbach.
#[must_use]
pub fn pressure_gradient(flow: f64, diameter: f64, roughness: f64, fluid: Fluid) -> f64 {
    let v = velocity(flow, diameter);
    let f = friction_factor(v * diameter / fluid.viscosity, roughness / diameter);
    f / diameter * fluid.density * v * v / 2.0
}

/// The round diameter that loses `gradient` pascals per meter.
#[must_use]
pub fn diameter_for_gradient(flow: f64, gradient: f64, roughness: f64, fluid: Fluid) -> f64 {
    let (mut low, mut high) = (0.001, 20.0);
    for _ in 0..60 {
        let mid = (low + high) / 2.0;
        if pressure_gradient(flow, mid, roughness, fluid) > gradient {
            low = mid;
        } else {
            high = mid;
        }
    }
    high
}

/// The round diameter in which `flow` runs at `speed` meters per second.
#[must_use]
pub fn diameter_for_velocity(flow: f64, speed: f64) -> f64 {
    if speed <= 0.0 {
        return 0.0;
    }
    (4.0 * flow.max(0.0) / (std::f64::consts::PI * speed)).sqrt()
}

/// The round diameter with the friction of an `a` by `b` rectangle (Huebscher).
#[must_use]
pub fn equivalent_diameter(a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 {
        return 0.0;
    }
    1.30 * (a * b).powf(0.625) / (a + b).powf(0.25)
}

/// The width of a rectangle of `height` whose equivalent diameter is `diameter`.
#[must_use]
pub fn rectangle_width(diameter: f64, height: f64) -> f64 {
    let (mut low, mut high) = (0.001, 50.0);
    for _ in 0..60 {
        let mid = (low + high) / 2.0;
        if equivalent_diameter(mid, height) < diameter {
            low = mid;
        } else {
            high = mid;
        }
    }
    high
}

/// Loading units of flush tank fixtures against the design flow in US gallons per minute
/// (Hunter's curve).
const HUNTER: [(f64, f64); 17] = [
    (0.0, 0.0),
    (1.0, 3.0),
    (2.0, 5.0),
    (5.0, 9.4),
    (10.0, 14.6),
    (20.0, 19.6),
    (30.0, 23.3),
    (40.0, 26.3),
    (50.0, 29.1),
    (60.0, 32.0),
    (80.0, 38.0),
    (100.0, 43.5),
    (140.0, 52.5),
    (200.0, 65.0),
    (300.0, 85.0),
    (500.0, 124.0),
    (1000.0, 208.0),
];

/// The design flow of a water supply carrying `units` loading units, in litres per second.
#[must_use]
pub fn supply_flow(units: f64) -> f64 {
    let units = units.max(0.0);
    let pair = HUNTER
        .windows(2)
        .find(|w| units <= w[1].0)
        .or_else(|| HUNTER.windows(2).last());
    let gpm = pair.map_or(0.0, |w| {
        w[0].1 + (units - w[0].0) * (w[1].1 - w[0].1) / (w[1].0 - w[0].0)
    });
    gpm * 0.063_090_2
}

/// The waste water flow of `units` drainage units in a dwelling, `0.5 sqrt(units)` litres per
/// second, never less than the largest fixture alone.
#[must_use]
pub fn drainage_flow(units: f64, largest: f64) -> f64 {
    (0.5 * units.max(0.0).sqrt()).max(largest)
}

/// The flow in cubic meters per second that a sloped drain carries when filled to `filling`
/// of its diameter.
#[must_use]
pub fn drain_capacity(diameter: f64, slope: f64, filling: f64, roughness: f64) -> f64 {
    if diameter <= 0.0 || slope <= 0.0 {
        return 0.0;
    }
    let angle = 2.0 * (1.0 - 2.0 * filling.clamp(0.05, 1.0)).acos();
    let area = diameter * diameter / 8.0 * (angle - angle.sin());
    let hydraulic = 4.0 * area / (diameter * angle / 2.0);
    let root = (2.0 * G * hydraulic * slope).sqrt();
    let speed = -2.0
        * root
        * (roughness / (3.71 * hydraulic) + 2.51 * WATER.viscosity / (hydraulic * root)).log10();
    speed * area
}

/// The current a copper conductor with PVC insulation clipped to a wall carries: cross section
/// in square millimeters, two loaded conductors, three loaded conductors.
const AMPACITY: [(f64, f64, f64); 12] = [
    (1.5, 19.5, 17.5),
    (2.5, 27.0, 24.0),
    (4.0, 36.0, 32.0),
    (6.0, 46.0, 41.0),
    (10.0, 63.0, 57.0),
    (16.0, 85.0, 76.0),
    (25.0, 112.0, 96.0),
    (35.0, 138.0, 119.0),
    (50.0, 168.0, 144.0),
    (70.0, 213.0, 184.0),
    (95.0, 258.0, 223.0),
    (120.0, 299.0, 259.0),
];
/// The standard breaker ratings in amperes.
const BREAKERS: [f64; 14] = [
    6.0, 10.0, 16.0, 20.0, 25.0, 32.0, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0,
];

/// The smallest standard breaker for `amperes`.
#[must_use]
pub fn breaker_for(amperes: f64) -> Option<f64> {
    BREAKERS.into_iter().find(|b| *b >= amperes)
}

/// The current a conductor of `area` square millimeters carries; that of the next smaller one of
/// the table, and none under it.
#[must_use]
pub fn capacity(area: f64, poles: u32) -> f64 {
    AMPACITY
        .iter()
        .rev()
        .find(|(a, ..)| *a <= area + 1.0e-9)
        .map_or(
            0.0,
            |(_, two, three)| if poles >= 3 { *three } else { *two },
        )
}

/// The cross sections conductors are made in, in square millimeters.
pub fn wires() -> impl Iterator<Item = f64> {
    AMPACITY.into_iter().map(|(area, ..)| area)
}

/// The smallest conductor that carries `breaker` amperes and loses no more than `drop` percent.
#[must_use]
pub fn wire_for(
    breaker: f64,
    amperes: f64,
    length: f64,
    volts: f64,
    poles: u32,
    drop: f64,
) -> Option<f64> {
    AMPACITY
        .into_iter()
        .find(|(area, two, three)| {
            let carries = if poles >= 3 { *three } else { *two };
            carries >= breaker
                && (volts <= 0.0
                    || 100.0 * voltage_drop(amperes, length, *area, poles) / volts <= drop)
        })
        .map(|(area, ..)| area)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circuit_of_sockets_by_hand() {
        // 6 x 200 VA at 230 V: 5.217 A; 20 m of 2.5 mm2: 2 * 20 * 5.217 * 0.0175 / 2.5 = 1.461 V.
        let i = current(1200.0, 230.0, 1);
        assert!((i - 5.217_391).abs() < 1.0e-5);
        assert!((voltage_drop(i, 20.0, 2.5, 1) - 1.460_87).abs() < 1.0e-4);
        // 11 kVA three-phase at 400 V: 15.88 A.
        assert!((current(11_000.0, 400.0, 3) - 15.877).abs() < 1.0e-3);
    }

    #[test]
    fn textbook_values_within_two_percent() {
        let near = |a: f64, b: f64| assert!((a - b).abs() <= 0.02 * b, "{a} against {b}");
        // Moody chart: Re 1e5, e/D 0.001.
        near(friction_factor(1.0e5, 0.001), 0.0222);
        // Huebscher table: 600 by 300 is a 457 mm circle.
        near(equivalent_diameter(0.6, 0.3), 0.457);
        near(rectangle_width(0.457, 0.3), 0.6);
        // Drain table, filling 0.5, DN 100 (96 mm inside) at 1 cm/m: 2.5 l/s.
        near(
            drain_capacity(0.096, 0.01, 0.5, DRAIN_ROUGHNESS) * 1000.0,
            2.5,
        );
        // Hunter's curve: 10 units are 14.6 gpm, 0.92 l/s.
        near(supply_flow(10.0), 0.921);
        near(drainage_flow(16.0, 0.0), 2.0);
        // Equal friction and its inverse.
        let d = diameter_for_gradient(1.0, 1.0, 9.0e-5, AIR);
        near(pressure_gradient(1.0, d, 9.0e-5, AIR), 1.0);
        near(velocity(1.0, diameter_for_velocity(1.0, 5.0)), 5.0);
        assert_eq!(breaker_for(5.2), Some(6.0));
        // 16 A over 60 m of one phase needs 6 mm2 to stay under 3 percent; 2.5 carries it.
        assert_eq!(wire_for(16.0, 16.0, 60.0, 230.0, 1, 3.0), Some(6.0));
        assert_eq!(wire_for(16.0, 16.0, 5.0, 230.0, 1, 3.0), Some(1.5));
    }
}
