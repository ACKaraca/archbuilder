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
}
