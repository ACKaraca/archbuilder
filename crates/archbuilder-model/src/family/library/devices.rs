//! The accessories of pipes, ducts and conduits and the small devices of the starter library.
//!
//! An accessory stands in a run: its width is its length along the run, its depth and height are
//! the outer size of the run, and every coordinate across it is measured from that size, so one
//! family fits every run (`archbuilder.component.place` gives the sizes).

use super::{
    Axis, C, Category, FD, FH, FW, Joint, LIGHT, Part, Rating, Spec, about, bx, d, disc, h, l, s,
    spec, w,
};

/// The accessories that stand in a run: key, category, length, entity and predefined type.
const IN_LINE: [(&str, Category, f64, &str, &str); 18] = {
    use Category::{DuctAccessory as Duct, ElectricalEquipment as Cable, PipeAccessory as Pipe};
    [
        ("valve", Pipe, 0.12, "IfcValve", "ISOLATING"),
        ("ball_valve", Pipe, 0.1, "IfcValve", "STOPCOCK"),
        ("check_valve", Pipe, 0.1, "IfcValve", "CHECK"),
        ("balancing_valve", Pipe, 0.14, "IfcValve", "REGULATING"),
        ("control_valve", Pipe, 0.14, "IfcValve", "DIVERTING"),
        (
            "pressure_reducer",
            Pipe,
            0.14,
            "IfcValve",
            "PRESSUREREDUCING",
        ),
        ("strainer", Pipe, 0.12, "IfcFilter", "STRAINER"),
        ("water_meter", Pipe, 0.19, "IfcFlowMeter", "WATERMETER"),
        ("energy_meter", Pipe, 0.19, "IfcFlowMeter", "ENERGYMETER"),
        ("volume_damper", Duct, 0.15, "IfcDamper", "BALANCINGDAMPER"),
        ("fire_damper", Duct, 0.3, "IfcDamper", "FIREDAMPER"),
        ("smoke_damper", Duct, 0.3, "IfcDamper", "SMOKEDAMPER"),
        ("silencer", Duct, 1.0, "IfcDuctSilencer", "RECTANGULAR"),
        (
            "flexible_connector",
            Duct,
            0.2,
            "IfcDuctFitting",
            "CONNECTOR",
        ),
        ("duct_fan", Duct, 0.4, "IfcFan", "TUBEAXIAL"),
        ("duct_heater", Duct, 0.4, "IfcCoil", "WATERHEATINGCOIL"),
        ("air_filter", Duct, 0.3, "IfcFilter", "AIRPARTICLEFILTER"),
        ("pull_box", Cable, 0.15, "IfcCableCarrierFitting", "PULLBOX"),
    ]
};

/// The devices that stand by themselves: key, category, width, depth, height, entity and type.
type Device = (&'static str, Category, [f64; 3], &'static str, &'static str);
const DEVICES: [Device; 24] = {
    use Category::{
        DataDevice as Data, ElectricalEquipment as Equipment, FireAlarmDevice as Fire,
        LightingFixture as Light, MechanicalEquipment as Mechanical, Sprinkler as Water,
    };
    [
        (
            "data_outlet",
            Data,
            [0.08, 0.04, 0.08],
            "IfcOutlet",
            "DATAOUTLET",
        ),
        (
            "tv_outlet",
            Data,
            [0.08, 0.04, 0.08],
            "IfcOutlet",
            "AUDIOVISUALOUTLET",
        ),
        (
            "access_point",
            Data,
            [0.2, 0.2, 0.04],
            "IfcCommunicationsAppliance",
            "NETWORKAPPLIANCE",
        ),
        (
            "camera",
            Data,
            [0.1, 0.2, 0.1],
            "IfcAudioVisualAppliance",
            "CAMERA",
        ),
        (
            "intercom",
            Data,
            [0.12, 0.03, 0.2],
            "IfcCommunicationsAppliance",
            "INTERCOM",
        ),
        (
            "thermostat",
            Data,
            [0.09, 0.03, 0.09],
            "IfcUnitaryControlElement",
            "THERMOSTAT",
        ),
        (
            "motion_sensor",
            Data,
            [0.1, 0.1, 0.05],
            "IfcSensor",
            "MOVEMENTSENSOR",
        ),
        (
            "wall_light",
            Light,
            [0.2, 0.1, 0.25],
            "IfcLightFixture",
            "WALLLIGHT",
        ),
        (
            "emergency_light",
            Light,
            [0.35, 0.07, 0.12],
            "IfcLightFixture",
            "SECURITYLIGHTING",
        ),
        (
            "exit_sign",
            Light,
            [0.35, 0.05, 0.18],
            "IfcLightFixture",
            "EXITSIGN",
        ),
        (
            "smoke_detector",
            Fire,
            [0.1, 0.1, 0.05],
            "IfcSensor",
            "SMOKESENSOR",
        ),
        (
            "heat_detector",
            Fire,
            [0.1, 0.1, 0.05],
            "IfcSensor",
            "HEATSENSOR",
        ),
        (
            "fire_alarm_button",
            Fire,
            [0.1, 0.05, 0.1],
            "IfcAlarm",
            "MANUALPULLBOX",
        ),
        ("siren", Fire, [0.12, 0.08, 0.12], "IfcAlarm", "SIREN"),
        (
            "fire_alarm_panel",
            Equipment,
            [0.4, 0.12, 0.5],
            "IfcUnitaryControlElement",
            "ALARMPANEL",
        ),
        (
            "ev_charger",
            Equipment,
            [0.3, 0.15, 0.5],
            "IfcElectricAppliance",
            "EVCHARGER",
        ),
        (
            "fire_hose_cabinet",
            Water,
            [0.7, 0.25, 0.8],
            "IfcFireSuppressionTerminal",
            "HOSEREEL",
        ),
        (
            "fire_extinguisher",
            Water,
            [0.18, 0.18, 0.5],
            "IfcFireSuppressionTerminal",
            "FIREEXTINGUISHER",
        ),
        (
            "split_indoor",
            Mechanical,
            [0.85, 0.22, 0.3],
            "IfcUnitaryEquipment",
            "AIRCONDITIONINGUNIT",
        ),
        (
            "split_outdoor",
            Mechanical,
            [0.85, 0.35, 0.65],
            "IfcUnitaryEquipment",
            "SPLITSYSTEM",
        ),
        (
            "extract_fan",
            Mechanical,
            [0.2, 0.1, 0.2],
            "IfcFan",
            "PROPELLORAXIAL",
        ),
        (
            "water_heater",
            Mechanical,
            [0.45, 0.45, 0.8],
            "IfcElectricAppliance",
            "FREESTANDINGWATERHEATER",
        ),
        (
            "manifold",
            Mechanical,
            [0.5, 0.1, 0.4],
            "IfcUnitaryEquipment",
            "MANIFOLD",
        ),
        (
            "data_cabinet",
            Data,
            [0.6, 0.45, 0.6],
            "IfcCommunicationsAppliance",
            "NETWORKHUB",
        ),
    ]
};

/// Whether the family `key` stands in a run and takes its size.
pub(super) fn is_in_line(key: &str) -> bool {
    IN_LINE.iter().any(|f| f.0 == key)
}

/// The entity and predefined type of the family `key`; empty for a family of another table.
pub(super) fn ifc(key: &str) -> (&'static str, &'static str) {
    let in_line = IN_LINE.iter().find(|f| f.0 == key).map(|f| (f.3, f.4));
    let device = || DEVICES.iter().find(|f| f.0 == key).map(|f| (f.3, f.4));
    in_line.or_else(device).unwrap_or_default()
}

/// The sizes and parts of the family `key`.
pub(super) fn of(key: &str) -> Option<Spec> {
    if let Some((_, category, length, ..)) = IN_LINE.iter().find(|f| f.0 == key) {
        let (across, up, parts) = match category {
            Category::DuctAccessory => (0.4, 0.25, duct(key)),
            Category::PipeAccessory => (0.025, 0.025, pipe(key)),
            _ => (0.025, 0.025, pull_box()),
        };
        return Some(sized(*category, [*length, across, up], parts));
    }
    let (_, category, size, ..) = DEVICES.iter().find(|f| f.0 == key)?;
    let size = size.map(|v| s(v, v / 2.0, v * 2.0));
    Some(spec(*category, size, device(key)))
}

/// A spec whose sizes follow a run of any size.
fn sized(category: Category, size: [f64; 3], parts: Vec<Part>) -> Spec {
    let [length, across, up] = size;
    let fit = |v: f64| s(v, 0.005, 5.0);
    spec(
        category,
        [s(length, 0.05, 5.0), fit(across), fit(up)],
        parts,
    )
}

/// A cylinder along the run, `more` meters thicker than it on every side.
fn round(x: (C, C), more: f64) -> Part {
    Part {
        round: true,
        axis: Axis::X,
        x,
        y: (l(-more), d(1.0, more)),
        z: (l(-more), h(1.0, more)),
        cut: false,
        slot: super::BODY,
    }
}

/// An upright cylinder of the radius `r` on the pipe, from `z0` to `z1` above it.
fn stem(r: f64, z0: f64, z1: f64) -> Part {
    disc(
        about(w(0.5, 0.0), r),
        about(d(0.5, 0.0), r),
        (h(1.0, z0), h(1.0, z1)),
    )
}

/// The accessories of pipes: the pipe, a body between two flanges and what tells it apart.
fn pipe(key: &str) -> Vec<Part> {
    let mut out = vec![
        round(FW, 0.001),
        round((l(0.0), l(0.012)), 0.012),
        round((w(1.0, -0.012), w(1.0, 0.0)), 0.012),
        round((w(0.25, 0.0), w(0.75, 0.0)), 0.008),
    ];
    match key {
        "valve" => out.extend([stem(0.008, 0.0, 0.08), stem(0.035, 0.08, 0.09)]),
        "ball_valve" => out.extend([
            stem(0.008, 0.0, 0.03),
            bx(
                (w(0.5, -0.01), w(0.5, 0.1)),
                about(d(0.5, 0.0), 0.008),
                (h(1.0, 0.03), h(1.0, 0.038)),
            ),
        ]),
        "check_valve" => out.push(stem(0.02, 0.0, 0.025)),
        "balancing_valve" => out.extend([stem(0.01, 0.0, 0.04), stem(0.025, 0.04, 0.08)]),
        "control_valve" => out.extend([
            stem(0.01, 0.0, 0.04),
            bx(
                about(w(0.5, 0.0), 0.045),
                about(d(0.5, 0.0), 0.035),
                (h(1.0, 0.04), h(1.0, 0.14)),
            ),
        ]),
        "pressure_reducer" => out.extend([stem(0.03, 0.0, 0.03), stem(0.02, 0.03, 0.09)]),
        // The basket hangs below the pipe.
        "strainer" => out.push(disc(
            about(w(0.65, 0.0), 0.018),
            about(d(0.5, 0.0), 0.018),
            (l(-0.05), h(0.3, 0.0)),
        )),
        "water_meter" => out.push(stem(0.045, 0.0, 0.05)),
        "energy_meter" => out.push(bx(
            about(w(0.5, 0.0), 0.06),
            about(d(0.5, 0.0), 0.04),
            (h(1.0, 0.0), h(1.0, 0.07)),
        )),
        _ => {}
    }
    out
}

/// The accessories of ducts: a case around the duct and what tells it apart.
fn duct(key: &str) -> Vec<Part> {
    let case = |x: (C, C), more: f64| bx(x, (l(-more), d(1.0, more)), (l(-more), h(1.0, more)));
    // A box beside the duct: a drive or a terminal box.
    let beside = |half: f64, out: f64| {
        bx(
            about(w(0.5, 0.0), half),
            (d(1.0, 0.0), d(1.0, out)),
            about(h(0.5, 0.0), half),
        )
    };
    match key {
        "volume_damper" => vec![case(FW, 0.015), beside(0.03, 0.06)],
        "fire_damper" | "smoke_damper" => vec![
            case(FW, 0.01),
            case((w(0.4, 0.0), w(0.6, 0.0)), 0.03),
            beside(0.06, 0.12),
        ],
        "silencer" => vec![case(FW, 0.05)],
        "flexible_connector" => vec![
            case(FW, 0.005),
            case((w(0.1, 0.0), w(0.2, 0.0)), 0.02),
            case((w(0.45, 0.0), w(0.55, 0.0)), 0.02),
            case((w(0.8, 0.0), w(0.9, 0.0)), 0.02),
        ],
        "duct_fan" => vec![
            case(FW, 0.01),
            case((w(0.2, 0.0), w(0.8, 0.0)), 0.05),
            beside(0.05, 0.1),
        ],
        "duct_heater" => vec![case(FW, 0.02), beside(0.1, 0.1)],
        _ => vec![case(FW, 0.03)],
    }
}

fn pull_box() -> Vec<Part> {
    vec![bx(FW, (l(-0.04), d(1.0, 0.04)), (l(-0.04), h(1.0, 0.04)))]
}

/// The devices: a box or a disc, with a detail where a plain box would not tell what it is.
fn device(key: &str) -> Vec<Part> {
    let disc_of = |r: f64, z: (C, C)| {
        disc(
            (w(0.5 - r, 0.0), w(0.5 + r, 0.0)),
            (d(0.5 - r, 0.0), d(0.5 + r, 0.0)),
            z,
        )
    };
    match key {
        // Two stacked discs, the smaller one looking down into the room.
        "smoke_detector" | "heat_detector" | "motion_sensor" => vec![
            disc_of(0.5, (h(0.4, 0.0), h(1.0, 0.0))),
            disc_of(0.3, (l(0.0), h(0.4, 0.0))),
        ],
        "access_point" => vec![disc_of(0.5, FH)],
        "water_heater" => vec![disc_of(0.5, FH)],
        "fire_extinguisher" => vec![
            disc_of(0.5, (l(0.0), h(0.8, 0.0))),
            disc_of(0.15, (h(0.8, 0.0), h(1.0, 0.0))),
        ],
        "camera" => vec![
            bx(FW, (d(0.7, 0.0), d(1.0, 0.0)), FH),
            Part {
                round: true,
                axis: Axis::Y,
                x: (w(0.2, 0.0), w(0.8, 0.0)),
                y: (l(0.0), d(0.7, 0.0)),
                z: (h(0.2, 0.0), h(0.8, 0.0)),
                cut: false,
                slot: super::BODY,
            },
        ],
        "manifold" => vec![
            bx(FW, FD, (h(0.75, 0.0), h(0.9, 0.0))),
            bx(FW, FD, (h(0.1, 0.0), h(0.25, 0.0))),
        ],
        _ => vec![bx(FW, FD, FH)],
    }
}

/// Where runs join the family `key`.
pub(super) fn joints(key: &str) -> Vec<Joint> {
    let (mx, my, mz) = (w(0.5, 0.0), d(0.5, 0.0), h(0.5, 0.0));
    if let Some((_, category, ..)) = IN_LINE.iter().find(|f| f.0 == key) {
        let (domain, size) = match category {
            Category::DuctAccessory => ("duct", 0.4),
            Category::PipeAccessory => ("pipe", 0.025),
            _ => ("cable", 0.025),
        };
        return vec![
            (domain, "in", "x-", [l(0.0), my, mz], size, ""),
            (domain, "out", "x+", [w(1.0, 0.0), my, mz], size, ""),
        ];
    }
    let top = [mx, my, h(1.0, 0.0)];
    let back = [mx, d(1.0, 0.0), mz];
    let side = |x: f64, z: f64| [w(x, 0.0), d(1.0, 0.0), h(z, 0.0)];
    match key {
        "wall_light" | "emergency_light" | "exit_sign" => {
            vec![("cable", "in", "z+", top, 0.02, "lighting")]
        }
        "ev_charger" => vec![("cable", "in", "z+", top, 0.032, "power")],
        "fire_alarm_panel" => vec![("cable", "both", "z+", top, 0.032, "")],
        "fire_hose_cabinet" => vec![("pipe", "in", "y+", back, 0.025, "fire")],
        "split_indoor" | "split_outdoor" => vec![
            ("pipe", "in", "y+", side(0.8, 0.3), 0.012, "chilled_supply"),
            ("pipe", "out", "y+", side(0.9, 0.3), 0.012, "chilled_return"),
        ],
        "extract_fan" => vec![("duct", "out", "y+", back, 0.1, "exhaust")],
        "water_heater" => vec![
            (
                "pipe",
                "in",
                "z-",
                [w(0.35, 0.0), my, l(0.0)],
                0.015,
                "cold_water",
            ),
            (
                "pipe",
                "out",
                "z-",
                [w(0.65, 0.0), my, l(0.0)],
                0.015,
                "hot_water",
            ),
        ],
        "manifold" => vec![
            (
                "pipe",
                "in",
                "x-",
                [l(0.0), my, h(0.82, 0.0)],
                0.025,
                "heating_supply",
            ),
            (
                "pipe",
                "out",
                "x-",
                [l(0.0), my, h(0.18, 0.0)],
                0.025,
                "heating_return",
            ),
        ],
        "fire_extinguisher" => Vec::new(),
        key if DEVICES.iter().any(|f| f.0 == key) => {
            vec![("cable", "in", "z+", top, 0.02, "")]
        }
        _ => Vec::new(),
    }
}

/// The values a person edits per instance (see [`super::ratings`]).
pub(super) fn ratings(key: &str) -> &'static [Rating] {
    macro_rules! load {
        ($va:literal, $v:literal, $p:literal) => {
            &[
                (
                    "apparent_load",
                    "Apparent load (VA)",
                    "Görünür güç (VA)",
                    $va,
                ),
                ("voltage", "Voltage (V)", "Gerilim (V)", $v),
                ("poles", "Poles", "Kutup sayısı", $p),
            ]
        };
    }
    match key {
        "wall_light" => &[
            (
                "apparent_load",
                "Apparent load (VA)",
                "Görünür güç (VA)",
                15.0,
            ),
            ("voltage", "Voltage (V)", "Gerilim (V)", 230.0),
            ("poles", "Poles", "Kutup sayısı", 1.0),
            (LIGHT[0], "Light (lm)", "Işık akısı (lm)", 1000.0),
            (LIGHT[1], "Color of light (K)", "Işık rengi (K)", 3000.0),
            (
                LIGHT[2],
                "Beam (°), 0: all sides",
                "Işık açısı (°), 0: her yön",
                0.0,
            ),
        ],
        "emergency_light" | "exit_sign" => load!(5.0, 230.0, 1.0),
        "extract_fan" => &[
            ("flow", "Flow (l/s)", "Debi (l/s)", 25.0),
            (
                "apparent_load",
                "Apparent load (VA)",
                "Görünür güç (VA)",
                20.0,
            ),
            ("voltage", "Voltage (V)", "Gerilim (V)", 230.0),
            ("poles", "Poles", "Kutup sayısı", 1.0),
        ],
        "ev_charger" => load!(7400.0, 230.0, 1.0),
        "water_heater" => load!(2000.0, 230.0, 1.0),
        "split_outdoor" => load!(1500.0, 230.0, 1.0),
        "fire_hose_cabinet" => &[
            ("water_flow", "Water flow (l/s)", "Su debisi (l/s)", 1.6),
            (
                "pressure_drop",
                "Pressure needed (Pa)",
                "Gereken basınç (Pa)",
                400_000.0,
            ),
        ],
        _ => &[],
    }
}
