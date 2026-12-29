//! The solar panel of the starter library: a plate that leans back about its lower front edge, so
//! the same family lies on a slope and stands in rows on a flat roof.

use std::f64::consts::FRAC_PI_2;

use super::super::def::Definition;
use super::stable_id;
use arc_base::Result;

/// The family's key in the library.
pub const KEY: &str = "solar_panel";
/// The keys of its parameters: the width along the front edge, the length up the panel, the
/// thickness, the peak power in watts and the lean from level.
pub const PARAMETERS: [&str; 5] = ["Width", "Length", "Thickness", "peak_power", "Tilt"];
/// The types: width and length in meters and the peak power in watts. The sizes are those of
/// common modules, upright and lying.
const TYPES: [(f64, f64, f64); 4] = [
    (1.134, 1.722, 440.0),
    (1.722, 1.134, 440.0),
    (1.134, 2.278, 580.0),
    (2.278, 1.134, 580.0),
];

/// The definition, named in Turkish or in English.
///
/// # Errors
/// A text that does not read (the library's test reads every family).
pub(super) fn definition(turkish: bool) -> Result<Definition> {
    let say = |tr: &'static str, en: &'static str| if turkish { tr } else { en };
    let (sizes, power) = (
        say("Boyutlar", "Dimensions"),
        say("Elektrik", "Electricity"),
    );
    let mut text = format!(
        "archbfam-text 1 functions 1.0\n\
         definition id={} version=1.0.0 name=\"{}\" category=electrical_equipment hosting=none \
         flags=\"\" ifc_entity=\"IfcBuildingElementProxy\" ifc_type=\"\" \
         source=\"ArchBuilder starter\" license=\"Apache-2.0\"\n",
        super::family_id(KEY),
        say("Güneş paneli", "Solar panel"),
    );
    for (order, (name, data, scope, group, default, [min, max])) in [
        (
            say("Genişlik", "Width"),
            "length",
            "type",
            sizes,
            1.134,
            [0.2, 3.0],
        ),
        (
            say("Uzunluk", "Length"),
            "length",
            "type",
            sizes,
            1.722,
            [0.2, 3.0],
        ),
        (
            say("Kalınlık", "Thickness"),
            "length",
            "type",
            sizes,
            0.03,
            [0.002, 0.2],
        ),
        (
            say("Tepe gücü (W)", "Peak power (W)"),
            "number",
            "type",
            power,
            440.0,
            [1.0, 2000.0],
        ),
        (
            say("Eğim", "Tilt"),
            "angle",
            "instance",
            sizes,
            0.0,
            [0.0, FRAC_PI_2],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let key = PARAMETERS[order];
        text.push_str(&format!(
            "parameter key={key} id={} name=\"{name}\" data={data} scope={scope} role=driving \
             group=\"{group}\" order={order} min={min} max={max} default={default}\n",
            stable_id(KEY, key),
        ));
    }
    for (width, length, watts) in TYPES {
        let name = format!(
            "{:04.0}x{:04.0} {watts:.0} W",
            width * 1000.0,
            length * 1000.0
        );
        text.push_str(&format!(
            "type id={} name=\"{name}\"\nvalue param=Length v={length}\nvalue param=Width \
             v={width}\nvalue param=peak_power v={watts}\n",
            stable_id(KEY, &name),
        ));
    }
    text.push_str(
        "plane key=right name=\"right\" axis=x role=right strong=true offset_f=\"Width\" offset_u=m\n\
         profile key=plate axis=x\n\
         vertex du=0 dv=0\n\
         vertex du_f=\"Length * cos(Tilt)\" du_u=m dv_f=\"Length * sin(Tilt)\" dv_u=m\n\
         vertex du_f=\"Length * cos(Tilt) - Thickness * sin(Tilt)\" du_u=m \
         dv_f=\"Length * sin(Tilt) + Thickness * cos(Tilt)\" dv_u=m\n\
         vertex du_f=\"-Thickness * sin(Tilt)\" du_u=m dv_f=\"Thickness * cos(Tilt)\" dv_u=m\n",
    );
    text.push_str(&format!(
        "form key=plate kind=solid profile=plate from=origin_x to=right material=\"{}\" \
         subcategory=\"\"\n",
        say("panel", "panel")
    ));
    Definition::from_text(text.trim_end())
}
