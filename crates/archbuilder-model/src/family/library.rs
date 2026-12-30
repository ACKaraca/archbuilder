//! The starter library: families built in code from plain dimensions, in the family's frame.
//! The origin is the front-left floor corner, x runs along the width and y along the depth, so
//! the side that goes against a wall is at y = Depth. Doors and windows follow the door
//! template instead: x runs from 0 to Width, y is centered on the wall and z 0 is the sill.
//!
//! shortcut: the shapes are boxes and upright or level cylinders; richer forms (sweeps,
//! revolves) can replace them later without changing a family identifier.

mod devices;
pub mod solar;

use std::collections::{BTreeMap, BTreeSet};

use arc_base::id::Identifier;
use arc_base::{ObjectId, Result, Unit};

use super::def::{
    Axis, Category, ConnectorDef, Definition, FormDef, FormKind, Header, Hosting, ParamDef,
    PlaneDef, PlaneRole, ProfileDef, Role, Scope, TypeDef, Version, Vertex, Visibility, origin_key,
};
use super::package::{self, Published};
use crate::expr::{DataType, Evaluated, Formula, Stored};

/// The version of the library's families.
pub const VERSION: Version = Version {
    major: 1,
    minor: 0,
    patch: 0,
};

/// The categories the library is loaded by.
pub const GROUPS: [&str; 10] = [
    "furniture",
    "sanitary",
    "kitchen",
    "door",
    "window",
    "planting",
    "parking",
    "vehicle",
    "building_site",
    "services",
];

/// The families: key, group, English name, Turkish name.
pub const FAMILIES: [(&str, &str, &str, &str); 148] = [
    ("tower_crane", "building_site", "Tower crane", "Kule vinç"),
    (
        "site_office",
        "building_site",
        "Site office",
        "Şantiye ofisi",
    ),
    (
        "site_store",
        "building_site",
        "Site store",
        "Şantiye deposu",
    ),
    ("bed_single", "furniture", "Single bed", "Tek kişilik yatak"),
    (
        "bed_double",
        "furniture",
        "Double bed",
        "Çift kişilik yatak",
    ),
    ("nightstand", "furniture", "Nightstand", "Komodin"),
    ("wardrobe", "furniture", "Wardrobe", "Gardırop"),
    ("dresser", "furniture", "Dresser", "Şifonyer"),
    ("desk", "furniture", "Desk", "Çalışma masası"),
    ("office_chair", "furniture", "Office chair", "Ofis koltuğu"),
    ("chair", "furniture", "Chair", "Sandalye"),
    (
        "theater_seat",
        "furniture",
        "Auditorium seat",
        "Salon koltuğu",
    ),
    ("stand_seat", "furniture", "Stand seat", "Tribün koltuğu"),
    ("dining_table", "furniture", "Dining table", "Yemek masası"),
    ("round_table", "furniture", "Round table", "Yuvarlak masa"),
    ("sofa_two", "furniture", "Two-seat sofa", "İkili kanepe"),
    ("sofa_three", "furniture", "Three-seat sofa", "Üçlü kanepe"),
    ("armchair", "furniture", "Armchair", "Tekli koltuk"),
    ("coffee_table", "furniture", "Coffee table", "Orta sehpa"),
    ("tv_unit", "furniture", "TV unit", "Televizyon ünitesi"),
    ("bookshelf", "furniture", "Bookshelf", "Kitaplık"),
    (
        "reception_desk",
        "furniture",
        "Reception desk",
        "Danışma bankosu",
    ),
    ("sauna_bench", "furniture", "Sauna bench", "Sauna oturağı"),
    ("server_rack", "furniture", "Server rack", "Sunucu kabini"),
    ("wc", "sanitary", "Toilet", "Klozet"),
    ("washbasin", "sanitary", "Washbasin", "Lavabo"),
    ("vanity", "sanitary", "Vanity unit", "Lavabo dolabı"),
    ("shower", "sanitary", "Shower", "Duş kabini"),
    ("bathtub", "sanitary", "Bathtub", "Küvet"),
    ("urinal", "sanitary", "Urinal", "Pisuar"),
    ("base_cabinet", "kitchen", "Base cabinet", "Alt dolap"),
    ("wall_cabinet", "kitchen", "Wall cabinet", "Üst dolap"),
    ("sink_unit", "kitchen", "Sink unit", "Evye dolabı"),
    ("cooker", "kitchen", "Cooker", "Ocaklı fırın"),
    ("refrigerator", "kitchen", "Refrigerator", "Buzdolabı"),
    ("dishwasher", "kitchen", "Dishwasher", "Bulaşık makinesi"),
    (
        "washing_machine",
        "kitchen",
        "Washing machine",
        "Çamaşır makinesi",
    ),
    (
        "kitchen_island",
        "kitchen",
        "Kitchen island",
        "Mutfak adası",
    ),
    ("kitchen_base", "kitchen", "Base unit", "Alt modül"),
    (
        "kitchen_base_double",
        "kitchen",
        "Base unit, two doors",
        "Alt modül, çift kapak",
    ),
    (
        "kitchen_drawers",
        "kitchen",
        "Drawer unit",
        "Çekmeceli modül",
    ),
    ("kitchen_filler", "kitchen", "Filler panel", "Dolgu paneli"),
    ("kitchen_corner", "kitchen", "Corner unit", "Köşe modülü"),
    (
        "kitchen_sink",
        "kitchen",
        "Sink unit, fitted",
        "Evye modülü",
    ),
    (
        "kitchen_dishwasher",
        "kitchen",
        "Fitted dishwasher",
        "Ankastre bulaşık makinesi",
    ),
    (
        "kitchen_hob_oven",
        "kitchen",
        "Hob with oven",
        "Ocak ve fırın modülü",
    ),
    (
        "kitchen_hob",
        "kitchen",
        "Hob with drawers",
        "Ocak ve çekmece modülü",
    ),
    (
        "kitchen_tall_oven",
        "kitchen",
        "Tall oven unit",
        "Boy fırın dolabı",
    ),
    ("kitchen_wall", "kitchen", "Wall unit", "Üst modül"),
    (
        "kitchen_wall_double",
        "kitchen",
        "Wall unit, two doors",
        "Üst modül, çift kapak",
    ),
    (
        "kitchen_wall_corner",
        "kitchen",
        "Corner wall unit",
        "Üst köşe modülü",
    ),
    ("kitchen_hood", "kitchen", "Cooker hood", "Davlumbaz"),
    ("door_single", "door", "Single door", "Tek kanatlı kapı"),
    ("door_double", "door", "Double door", "Çift kanatlı kapı"),
    ("door_sliding", "door", "Sliding door", "Sürme kapı"),
    ("window_fixed", "window", "Fixed window", "Sabit pencere"),
    (
        "window_casement",
        "window",
        "Casement window",
        "Kanatlı pencere",
    ),
    ("window_tall", "window", "French window", "Balkon penceresi"),
    (
        "tree_broadleaf",
        "planting",
        "Broadleaf tree",
        "Yapraklı ağaç",
    ),
    (
        "tree_conifer",
        "planting",
        "Conifer tree",
        "İğne yapraklı ağaç",
    ),
    ("shrub", "planting", "Shrub", "Çalı"),
    ("planter", "planting", "Planter", "Saksılık"),
    ("parking_bay", "parking", "Parking bay", "Otopark yeri"),
    (
        "parking_bay_accessible",
        "parking",
        "Accessible parking bay",
        "Engelli otopark yeri",
    ),
    ("bench", "parking", "Bench", "Bank"),
    ("bollard", "parking", "Bollard", "Sınır babası"),
    ("gate_leaf", "parking", "Gate leaf", "Bahçe kapısı kanadı"),
    ("car", "vehicle", "Car", "Otomobil"),
    ("van", "vehicle", "Van", "Minibüs"),
    ("bicycle", "vehicle", "Bicycle", "Bisiklet"),
    (
        "supply_diffuser",
        "services",
        "Supply diffuser",
        "Üfleme menfezi",
    ),
    ("return_grille", "services", "Return grille", "Emiş menfezi"),
    (
        "air_handling_unit",
        "services",
        "Air handling unit",
        "Klima santrali",
    ),
    ("fan_coil", "services", "Fan coil unit", "Fan coil cihazı"),
    ("radiator", "services", "Radiator", "Radyatör"),
    ("boiler", "services", "Boiler", "Kazan"),
    ("pump", "services", "Pump", "Pompa"),
    ("floor_drain", "services", "Floor drain", "Yer süzgeci"),
    ("valve", "services", "Valve", "Vana"),
    (
        "sprinkler",
        "services",
        "Sprinkler head",
        "Yağmurlama başlığı",
    ),
    ("socket", "services", "Socket outlet", "Priz"),
    ("light_switch", "services", "Light switch", "Anahtar"),
    ("luminaire", "services", "Luminaire", "Armatür"),
    ("panel_board", "services", "Panelboard", "Elektrik panosu"),
    ("junction_box", "services", "Junction box", "Buat"),
    ("ball_valve", "services", "Ball valve", "Küresel vana"),
    ("check_valve", "services", "Check valve", "Çekvalf"),
    (
        "circulator",
        "services",
        "Circulation pump",
        "Sirkülasyon pompası",
    ),
    (
        "balancing_valve",
        "services",
        "Balancing valve",
        "Balans vanası",
    ),
    (
        "control_valve",
        "services",
        "Motorized valve",
        "Motorlu vana",
    ),
    (
        "pressure_reducer",
        "services",
        "Pressure reducing valve",
        "Basınç düşürücü vana",
    ),
    ("strainer", "services", "Strainer", "Pislik tutucu"),
    ("water_meter", "services", "Water meter", "Su sayacı"),
    ("energy_meter", "services", "Heat meter", "Isı sayacı"),
    (
        "volume_damper",
        "services",
        "Volume damper",
        "Hava ayar damperi",
    ),
    ("fire_damper", "services", "Fire damper", "Yangın damperi"),
    ("smoke_damper", "services", "Smoke damper", "Duman damperi"),
    ("silencer", "services", "Duct silencer", "Kanal susturucusu"),
    (
        "flexible_connector",
        "services",
        "Flexible connector",
        "Esnek kanal bağlantısı",
    ),
    ("duct_fan", "services", "Duct fan", "Kanal tipi fan"),
    ("duct_heater", "services", "Duct heater", "Kanal ısıtıcısı"),
    ("air_filter", "services", "Air filter", "Hava filtresi"),
    ("pull_box", "services", "Pull box", "Kablo çekme kutusu"),
    ("data_outlet", "services", "Data outlet", "Veri prizi"),
    ("tv_outlet", "services", "TV outlet", "TV prizi"),
    (
        "access_point",
        "services",
        "Wireless access point",
        "Kablosuz erişim noktası",
    ),
    ("camera", "services", "Security camera", "Güvenlik kamerası"),
    ("intercom", "services", "Intercom", "Görüntülü diyafon"),
    ("thermostat", "services", "Thermostat", "Oda termostatı"),
    (
        "motion_sensor",
        "services",
        "Motion sensor",
        "Hareket sensörü",
    ),
    ("wall_light", "services", "Wall light", "Aplik"),
    (
        "emergency_light",
        "services",
        "Emergency light",
        "Acil aydınlatma armatürü",
    ),
    ("exit_sign", "services", "Exit sign", "Acil çıkış levhası"),
    (
        "smoke_detector",
        "services",
        "Smoke detector",
        "Duman dedektörü",
    ),
    (
        "heat_detector",
        "services",
        "Heat detector",
        "Isı dedektörü",
    ),
    (
        "fire_alarm_button",
        "services",
        "Fire alarm call point",
        "Yangın ihbar butonu",
    ),
    ("siren", "services", "Fire alarm siren", "Yangın sireni"),
    (
        "fire_alarm_panel",
        "services",
        "Fire alarm panel",
        "Yangın alarm santrali",
    ),
    (
        "ev_charger",
        "services",
        "Vehicle charger",
        "Araç şarj ünitesi",
    ),
    (
        "fire_hose_cabinet",
        "services",
        "Fire hose cabinet",
        "Yangın dolabı",
    ),
    (
        "fire_extinguisher",
        "services",
        "Fire extinguisher",
        "Yangın söndürücü",
    ),
    (
        "split_indoor",
        "services",
        "Split indoor unit",
        "Klima iç ünitesi",
    ),
    (
        "split_outdoor",
        "services",
        "Split outdoor unit",
        "Klima dış ünitesi",
    ),
    (
        "extract_fan",
        "services",
        "Extract fan",
        "Havalandırma aspiratörü",
    ),
    (
        "water_heater",
        "services",
        "Electric water heater",
        "Termosifon",
    ),
    (
        "manifold",
        "services",
        "Heating manifold",
        "Isıtma kolektörü",
    ),
    ("gas_meter", "services", "Gas meter", "Doğalgaz sayacı"),
    (
        "quake_valve",
        "services",
        "Earthquake valve",
        "Deprem vanası",
    ),
    ("combi_boiler", "services", "Combi boiler", "Kombi"),
    ("gas_water_heater", "services", "Gas water heater", "Şofben"),
    ("gas_hob", "services", "Gas hob", "Gazlı ocak"),
    (
        "gas_detector",
        "services",
        "Gas detector",
        "Gaz alarm cihazı",
    ),
    (
        "co_detector",
        "services",
        "Carbon monoxide detector",
        "Karbonmonoksit dedektörü",
    ),
    ("wall_flue", "services", "Flue terminal", "Atık gaz çıkışı"),
    (
        "vent_grille",
        "services",
        "Ventilation opening",
        "Havalandırma menfezi",
    ),
    ("water_tank", "services", "Water tank", "Su deposu"),
    (
        "garage_extract",
        "services",
        "Car park extract fan",
        "Otopark egzoz fanı",
    ),
    (
        "garage_supply",
        "services",
        "Car park supply fan",
        "Otopark taze hava fanı",
    ),
    ("jet_fan", "services", "Jet fan", "Jet fan"),
    ("manhole", "services", "Manhole", "Rögar"),
    ("booster_set", "services", "Booster set", "Hidrofor"),
    ("hot_water_store", "services", "Hot water store", "Boyler"),
    (
        "expansion_vessel",
        "services",
        "Expansion vessel",
        "Genleşme tankı",
    ),
    (
        "panel_radiator",
        "services",
        "Panel radiator",
        "Panel radyatör",
    ),
    (
        "supply_valve",
        "services",
        "Supply air valve",
        "Üfleme anemostadı",
    ),
    (
        "extract_valve",
        "services",
        "Extract air valve",
        "Emiş anemostadı",
    ),
    (solar::KEY, "services", "Solar panel", "Güneş paneli"),
    ("data_cabinet", "services", "Data cabinet", "Veri dolabı"),
];

/// The length along its run of the library family `key`, in meters; `None` for a family that does
/// not stand in one.
#[must_use]
pub fn length_in_line(key: &str) -> Option<f64> {
    devices::length_in_line(key)
}

/// Whether the family is a library family that stands outside a building: planting, parking
/// or a vehicle.
#[must_use]
pub fn is_outdoor(family: ObjectId) -> bool {
    outdoor_group(family).is_some()
}

/// `planting`, `parking`, `vehicle` or `building_site`, for a library family that stands outside a building.
#[must_use]
pub fn outdoor_group(family: ObjectId) -> Option<&'static str> {
    (FAMILIES.iter())
        .find(|f| {
            matches!(f.1, "planting" | "parking" | "vehicle" | "building_site")
                && family_id(f.0) == family
        })
        .map(|f| f.1)
}

/// The word of `group` ([`outdoor_group`]) in the language of the project.
#[must_use]
pub fn outdoor_word(snapshot: &arc_doc::Snapshot, group: &str) -> &'static str {
    let turkish = crate::spatial::language(snapshot) == Some("tr");
    match (group, turkish) {
        ("planting", false) => "Plant",
        ("planting", true) => "Bitki",
        ("parking", false) => "Parking",
        ("parking", true) => "Otopark",
        ("building_site", false) => "Site set-up",
        ("building_site", true) => "Şantiye",
        (_, false) => "Vehicle",
        (_, true) => "Araç",
    }
}

/// The stable identifier of the family `key`, the same in every document and language.
#[must_use]
pub fn family_id(key: &str) -> ObjectId {
    stable_id(key, "family")
}

fn stable_id(key: &str, part: &str) -> ObjectId {
    let hash = blake3::hash(format!("archbuilder.library/{key}/{part}").as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hash.as_bytes()[..16]);
    ObjectId::from_u128(u128::from_be_bytes(bytes))
}

/// The parameters a size can depend on, by their position in a [`C`].
const PARAMS: [(&str, &str); 3] = [
    ("Width", "Genişlik"),
    ("Depth", "Derinlik"),
    ("Height", "Yükseklik"),
];

/// A coordinate: `k` times the parameter `p` plus `off` meters.
#[derive(Debug, Clone, Copy, PartialEq)]
struct C {
    p: usize,
    k: f64,
    off: f64,
}

/// A literal coordinate.
const fn l(off: f64) -> C {
    C { p: 0, k: 0.0, off }
}
/// A share of the width plus an offset.
const fn w(k: f64, off: f64) -> C {
    C { p: 0, k, off }
}
/// A share of the depth plus an offset.
const fn d(k: f64, off: f64) -> C {
    C { p: 1, k, off }
}
/// A share of the height plus an offset.
const fn h(k: f64, off: f64) -> C {
    C { p: 2, k, off }
}

impl C {
    fn shifted(self, by: f64) -> Self {
        Self {
            off: self.off + by,
            ..self
        }
    }

    fn mid(a: Self, b: Self) -> Self {
        Self {
            p: if a.k == 0.0 { b.p } else { a.p },
            k: f64::midpoint(a.k, b.k),
            off: f64::midpoint(a.off, b.off),
        }
    }
}

/// One solid or void: a box, or a cylinder along `axis` inside the box.
#[derive(Debug, Clone, Copy)]
struct Part {
    round: bool,
    axis: Axis,
    x: (C, C),
    y: (C, C),
    z: (C, C),
    /// A void that cuts the host wall.
    cut: bool,
    /// What the part is, in English and Turkish: the material slot of its form.
    slot: Slot,
}

/// The name of a material slot in English and Turkish.
type Slot = (&'static str, &'static str);

const BODY: Slot = ("body", "gövde");
const LEGS: Slot = ("legs", "ayaklar");
const TOP: Slot = ("top", "tabla");
const DOORS: Slot = ("doors", "kapaklar");
const CUSHIONS: Slot = ("cushions", "minderler");
const FRAME: Slot = ("frame", "kasa");
const GLASS: Slot = ("glass", "cam");
const METAL: Slot = ("metal", "metal");
const WHEELS: Slot = ("wheels", "tekerlekler");

impl Part {
    /// The part with the material slot `slot`.
    fn of(self, slot: Slot) -> Self {
        Self { slot, ..self }
    }
}

/// A box from `x`, `y` and `z` spans.
const fn bx(x: (C, C), y: (C, C), z: (C, C)) -> Part {
    Part {
        round: false,
        axis: Axis::Z,
        x,
        y,
        z,
        cut: false,
        slot: BODY,
    }
}

/// An upright cylinder in a square footprint.
const fn disc(x: (C, C), y: (C, C), z: (C, C)) -> Part {
    Part {
        round: true,
        axis: Axis::Z,
        x,
        y,
        z,
        cut: false,
        slot: BODY,
    }
}

/// A square span of the side `2r` about `at`.
fn about(at: C, r: f64) -> (C, C) {
    (at.shifted(-r), at.shifted(r))
}

/// Four legs of the side `side`, `inset` from the corners, up to `top`.
fn legs(side: f64, inset: f64, top: C) -> Vec<Part> {
    let xs = [
        (l(inset), l(inset + side)),
        (w(1.0, -inset - side), w(1.0, -inset)),
    ];
    let ys = [
        (l(inset), l(inset + side)),
        (d(1.0, -inset - side), d(1.0, -inset)),
    ];
    xs.iter()
        .flat_map(|x| ys.iter().map(move |y| bx(*x, *y, (l(0.0), top)).of(LEGS)))
        .collect()
}

/// The four walls of an open tray: `t` thick, over the footprint.
fn walls(x: (C, C), y: (C, C), t: f64, z: (C, C)) -> [Part; 4] {
    [
        bx(x, (y.0, y.0.shifted(t)), z),
        bx(x, (y.1.shifted(-t), y.1), z),
        bx((x.0, x.0.shifted(t)), (y.0.shifted(t), y.1.shifted(-t)), z),
        bx((x.1.shifted(-t), x.1), (y.0.shifted(t), y.1.shifted(-t)), z),
    ]
}

/// The full width, depth and height.
const FW: (C, C) = (l(0.0), w(1.0, 0.0));
const FD: (C, C) = (l(0.0), d(1.0, 0.0));
const FH: (C, C) = (l(0.0), h(1.0, 0.0));

/// A cabinet: a carcass behind `doors` front panels, from `z0` to `z1`.
fn cabinet(z0: C, z1: C, doors: u32) -> Vec<Part> {
    let mut out = vec![bx(FW, (l(0.02), d(1.0, 0.0)), (z0, z1))];
    let step = 1.0 / f64::from(doors);
    for i in 0..doors {
        let a = f64::from(i) * step;
        out.push(
            bx(
                (w(a, 0.003), w(a + step, -0.003)),
                (l(0.0), l(0.02)),
                (z0.shifted(0.005), z1.shifted(-0.005)),
            )
            .of(DOORS),
        );
    }
    out
}

/// The doors of a fitted base unit.
fn front(doors: u32) -> Vec<Part> {
    cabinet(l(0.1), h(1.0, -0.04), doors).split_off(1)
}

/// The three drawers of a fitted base unit.
fn drawers() -> Vec<Part> {
    [(0.105, 0.40), (0.405, 0.70), (0.705, 0.855)]
        .map(|(a, b)| bx((l(0.003), w(1.0, -0.003)), (l(0.0), l(0.02)), (l(a), l(b))).of(DOORS))
        .to_vec()
}

/// The front of an oven from `z0` to `z1`.
fn oven(z0: C, z1: C) -> Vec<Part> {
    vec![
        bx((l(0.003), w(1.0, -0.003)), (l(0.0), l(0.02)), (z0, z1)).of(METAL),
        bx(
            (l(0.06), w(1.0, -0.06)),
            (l(-0.03), l(-0.015)),
            (z1.shifted(-0.13), z1.shifted(-0.115)),
        )
        .of(METAL),
        bx(
            (l(0.06), w(1.0, -0.06)),
            (l(-0.003), l(0.0)),
            (z0.shifted(0.06), z1.shifted(-0.16)),
        )
        .of(GLASS),
    ]
}

/// A hob let into the worktop, with four rings.
fn hob() -> Vec<Part> {
    let top = h(1.0, 0.0);
    let mut out = vec![
        bx(
            (l(0.03), w(1.0, -0.03)),
            (l(0.05), d(1.0, -0.06)),
            (top, top.shifted(0.006)),
        )
        .of(GLASS),
    ];
    for x in [w(0.29, 0.0), w(0.71, 0.0)] {
        for y in [d(0.29, 0.0), d(0.68, 0.0)] {
            out.push(
                disc(
                    about(x, 0.08),
                    about(y, 0.08),
                    (top.shifted(0.006), top.shifted(0.012)),
                )
                .of(METAL),
            );
        }
    }
    out
}

/// A fitted unit of the depth and height of the worktop with these `fronts`, `width` wide or of
/// one of the `others`: a carcass on a plinth under its part of the worktop.
fn fitted(others: &'static [[f64; 3]], width: f64, fronts: Vec<Part>) -> Spec {
    let mut parts = vec![
        bx(FW, (l(0.02), d(1.0, 0.0)), (l(0.1), h(1.0, -0.04))),
        bx(FW, (l(0.06), d(1.0, 0.0)), (l(0.0), l(0.1))),
        bx(FW, FD, (h(1.0, -0.04), h(1.0, 0.0))).of(TOP),
    ];
    parts.extend(fronts);
    Spec {
        category: Category::Casework,
        sizes: [s(width, 0.05, 1.2), s(0.6, 0.55, 0.7), s(0.9, 0.82, 0.95)],
        types: others,
        parts,
    }
}

/// A unit in a corner, `t` deep along the back and along the right side, with a plinth and a
/// worktop when it stands on the floor.
fn around(t: f64, (z0, z1): (C, C), floor: bool) -> Vec<Part> {
    let (back, side) = (
        (FW, (d(1.0, -t), d(1.0, 0.0))),
        ((w(1.0, -t), w(1.0, 0.0)), (l(0.0), d(1.0, -t))),
    );
    let (low, high) = if floor {
        (z0.shifted(0.1), z1.shifted(-0.04))
    } else {
        (z0, z1)
    };
    let mut out = vec![
        bx(back.0, (d(1.0, -t + 0.02), d(1.0, 0.0)), (low, high)),
        bx((w(1.0, -t + 0.02), w(1.0, 0.0)), side.1, (low, high)),
        bx(
            (l(0.003), w(1.0, -t - 0.003)),
            (d(1.0, -t), d(1.0, -t + 0.02)),
            (low.shifted(0.005), high.shifted(-0.005)),
        )
        .of(DOORS),
        bx(
            (w(1.0, -t), w(1.0, -t + 0.02)),
            (l(0.003), d(1.0, -t - 0.003)),
            (low.shifted(0.005), high.shifted(-0.005)),
        )
        .of(DOORS),
    ];
    if floor {
        out.extend([
            bx(back.0, (d(1.0, -t + 0.06), d(1.0, 0.0)), (z0, low)),
            bx((w(1.0, -t + 0.06), w(1.0, 0.0)), side.1, (z0, low)),
            bx(back.0, back.1, (high, z1)).of(TOP),
            bx(side.0, side.1, (high, z1)).of(TOP),
        ]);
    }
    out
}

fn sofa(cushions: u32) -> Vec<Part> {
    let mut out = legs(0.05, 0.03, l(0.1));
    out.push(bx(FW, FD, (l(0.1), l(0.3))));
    out.push(bx(FW, (d(1.0, -0.2), d(1.0, 0.0)), (l(0.3), h(1.0, 0.0))));
    for x in [(l(0.0), l(0.18)), (w(1.0, -0.18), w(1.0, 0.0))] {
        out.push(bx(x, (l(0.0), d(1.0, -0.2)), (l(0.3), l(0.62))));
    }
    // The seat between the arms, in equal cushions.
    let step = 1.0 / f64::from(cushions);
    for i in 0..cushions {
        let a = f64::from(i) * step;
        out.push(
            bx(
                (
                    w(a, 0.18 - 0.36 * a + 0.005),
                    w(a + step, 0.18 - 0.36 * (a + step) - 0.005),
                ),
                (l(0.0), d(1.0, -0.2)),
                (l(0.3), l(0.45)),
            )
            .of(CUSHIONS),
        );
    }
    out
}

fn bed(pillows: u32) -> Vec<Part> {
    let mut out = legs(0.06, 0.02, l(0.15));
    out.push(bx(FW, (l(0.0), d(1.0, -0.06)), (l(0.15), h(1.0, -0.2))));
    out.push(
        bx(
            (l(0.02), w(1.0, -0.02)),
            (l(0.02), d(1.0, -0.06)),
            (h(1.0, -0.2), h(1.0, 0.0)),
        )
        .of(CUSHIONS),
    );
    out.push(bx(
        FW,
        (d(1.0, -0.06), d(1.0, 0.0)),
        (l(0.15), h(1.0, 0.45)),
    ));
    let step = 1.0 / f64::from(pillows);
    for i in 0..pillows {
        let a = f64::from(i) * step;
        out.push(
            bx(
                (w(a, 0.1), w(a + step, -0.1)),
                (d(1.0, -0.5), d(1.0, -0.12)),
                (h(1.0, 0.0), h(1.0, 0.1)),
            )
            .of(CUSHIONS),
        );
    }
    out
}

fn chair(seat: f64) -> Vec<Part> {
    let mut out = legs(0.04, 0.0, l(seat));
    out.push(bx(FW, FD, (l(seat), l(0.47))));
    for x in [(l(0.0), l(0.04)), (w(1.0, -0.04), w(1.0, 0.0))] {
        out.push(bx(x, (d(1.0, -0.04), d(1.0, 0.0)), (l(0.47), h(1.0, 0.0))));
    }
    out.push(bx(
        (l(0.04), w(1.0, -0.04)),
        (d(1.0, -0.035), d(1.0, -0.01)),
        (h(1.0, -0.25), h(1.0, -0.03)),
    ));
    out
}

fn table(top: f64, inset: f64) -> Vec<Part> {
    let mut out = legs(0.06, inset, h(1.0, -top));
    out.push(bx(FW, FD, (h(1.0, -top), h(1.0, 0.0))).of(TOP));
    out
}

/// A tap at the back of a basin whose rim is at `rim`.
fn tap(rim: C) -> [Part; 2] {
    [
        disc(
            about(w(0.5, 0.0), 0.02),
            (d(1.0, -0.08), d(1.0, -0.04)),
            (rim, rim.shifted(0.18)),
        )
        .of(METAL),
        bx(
            about(w(0.5, 0.0), 0.012),
            (d(1.0, -0.2), d(1.0, -0.06)),
            (rim.shifted(0.16), rim.shifted(0.18)),
        )
        .of(METAL),
    ]
}

/// The wheels of a vehicle: radius `r`, `t` wide, the axles `end` from both ends.
fn wheels(r: f64, t: f64, end: f64) -> Vec<Part> {
    let mut out = Vec::new();
    for x in [(l(0.0), l(t)), (w(1.0, -t), w(1.0, 0.0))] {
        for y in [
            (l(end - r), l(end + r)),
            (d(1.0, -end - r), d(1.0, -end + r)),
        ] {
            out.push(Part {
                round: true,
                axis: Axis::X,
                x,
                y,
                z: (l(0.0), l(2.0 * r)),
                cut: false,
                slot: WHEELS,
            });
        }
    }
    out
}

/// A tower crane: a quarter of the width behind the mast, three quarters before it. The jib stands
/// along the width; the height is that of its top.
fn crane() -> Vec<Part> {
    let (mast, middle) = (w(0.25, 0.0), d(0.5, 0.0));
    let mut out = vec![
        bx(about(mast, 2.0), FD, (l(0.0), l(1.0))),
        // The cab beside the mast, and the counterweights.
        bx(
            (w(0.25, 0.8), w(0.25, 2.2)),
            about(middle, 0.7),
            (h(1.0, -3.6), h(1.0, -1.4)),
        )
        .of(GLASS),
        bx(
            (w(0.0, 0.3), w(0.0, 2.8)),
            about(middle, 0.5),
            (h(1.0, -3.2), h(1.0, -1.2)),
        ),
    ];
    for [x, y] in [[-0.8, -0.8], [-0.8, 0.6], [0.6, -0.8], [0.6, 0.6]] {
        out.push(
            bx(
                (w(0.25, x), w(0.25, x + 0.2)),
                (d(0.5, y), d(0.5, y + 0.2)),
                (l(1.0), h(1.0, 0.0)),
            )
            .of(METAL),
        );
    }
    for k in 1..12 {
        let z = f64::from(k) / 12.0;
        out.extend(
            walls(
                about(mast, 0.8),
                about(middle, 0.8),
                0.1,
                (h(z, 0.0), h(z, 0.15)),
            )
            .map(|p| p.of(METAL)),
        );
    }
    // The jib: two chords below, one above, and struts between them.
    for y in [-0.6, 0.45] {
        let chord = (d(0.5, y), d(0.5, y + 0.15));
        out.push(bx(FW, chord, (h(1.0, -1.2), h(1.0, -1.05))).of(METAL));
    }
    out.push(bx(FW, about(middle, 0.08), (h(1.0, -0.15), h(1.0, 0.0))).of(METAL));
    for k in 0..=24 {
        let x = f64::from(k) / 24.0;
        let x = (w(x * 0.99, 0.0), w(x * 0.99, 0.12));
        out.push(bx(x, about(middle, 0.6), (h(1.0, -1.2), h(1.0, -1.05))).of(METAL));
        out.push(bx(x, about(middle, 0.06), (h(1.0, -1.05), h(1.0, -0.15))).of(METAL));
    }
    out
}

/// The opening a door or window cuts in its wall, and its frame.
fn opening(sill_frame: bool) -> Vec<Part> {
    let mut cut = bx(FW, (l(-0.5), l(0.5)), (l(0.0), h(1.0, 0.0)));
    cut.cut = true;
    let y = (l(-0.05), l(0.05));
    let mut out = vec![
        cut,
        bx((l(0.0), l(0.05)), y, (l(0.0), h(1.0, 0.0))),
        bx((w(1.0, -0.05), w(1.0, 0.0)), y, (l(0.0), h(1.0, 0.0))),
        bx((l(0.05), w(1.0, -0.05)), y, (h(1.0, -0.05), h(1.0, 0.0))),
    ];
    for part in &mut out {
        part.slot = FRAME;
    }
    if sill_frame {
        out.push(bx((l(0.05), w(1.0, -0.05)), y, (l(0.0), l(0.05))).of(FRAME));
    }
    out
}

/// A pane of glass between `x`, from `z0` to `z1`.
fn pane(x: (C, C), z: (C, C)) -> Part {
    bx(x, (l(-0.01), l(0.01)), z).of(GLASS)
}

/// One size of a family: the default, the least and the greatest.
type Size = (f64, f64, f64);

/// The sizes, types and parts of one family.
struct Spec {
    category: Category,
    /// Width, depth, height; absent when no part depends on it.
    sizes: [Option<Size>; 3],
    /// Further types as (width, depth, height); the default sizes always make the first one.
    types: &'static [[f64; 3]],
    parts: Vec<Part>,
}

fn spec(category: Category, sizes: [Option<Size>; 3], parts: Vec<Part>) -> Spec {
    Spec {
        category,
        sizes,
        types: &[],
        parts,
    }
}

const fn s(default: f64, min: f64, max: f64) -> Option<Size> {
    Some((default, min, max))
}

/// The building services families: boxes sized like the real thing, joined by their connectors.
fn services_of(key: &str) -> Option<Spec> {
    use Category::{
        AirTerminal, ElectricalEquipment, ElectricalFixture, LightingDevice, LightingFixture,
        MechanicalEquipment, PlumbingFixture, Sprinkler,
    };
    let (category, [width, depth, height]) = match key {
        "supply_diffuser" | "return_grille" => (AirTerminal, [0.6, 0.6, 0.25]),
        "air_handling_unit" => (MechanicalEquipment, [2.4, 1.2, 1.4]),
        "fan_coil" => (MechanicalEquipment, [1.0, 0.6, 0.25]),
        "radiator" => (MechanicalEquipment, [1.0, 0.1, 0.6]),
        "boiler" => (MechanicalEquipment, [0.6, 0.45, 0.85]),
        "pump" => (MechanicalEquipment, [0.35, 0.25, 0.25]),
        "floor_drain" => (PlumbingFixture, [0.15, 0.15, 0.08]),
        "sprinkler" => (Sprinkler, [0.06, 0.06, 0.08]),
        "socket" => (ElectricalFixture, [0.08, 0.04, 0.08]),
        "light_switch" => (LightingDevice, [0.08, 0.04, 0.08]),
        "luminaire" => (LightingFixture, [0.6, 0.6, 0.08]),
        "panel_board" => (ElectricalEquipment, [0.5, 0.15, 0.7]),
        "junction_box" => (ElectricalEquipment, [0.1, 0.06, 0.1]),
        _ => return None,
    };
    let size = |v: f64| s(v, v / 2.0, v * 2.0);
    Some(spec(
        category,
        [size(width), size(depth), size(height)],
        vec![bx(FW, FD, (l(0.0), h(1.0, 0.0)))],
    ))
}

/// A connector of a library family: domain, flow, direction, position, size and system class.
type Joint = (
    &'static str,
    &'static str,
    &'static str,
    [C; 3],
    f64,
    &'static str,
);

/// Where runs join the library family `key`.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn joints(key: &str) -> Vec<Joint> {
    let (mx, my, mz) = (w(0.5, 0.0), d(0.5, 0.0), h(0.5, 0.0));
    let top = [mx, my, h(1.0, 0.0)];
    let under = [mx, my, l(0.0)];
    let left = [l(0.0), my, mz];
    let right = [w(1.0, 0.0), my, mz];
    let back = [mx, d(1.0, 0.0), mz];
    let upper_left = [l(0.0), my, h(0.75, 0.0)];
    let lower_left = [l(0.0), my, h(0.25, 0.0)];
    match key {
        "supply_diffuser" => vec![("duct", "in", "z+", top, 0.2, "supply")],
        "return_grille" => vec![("duct", "out", "z+", top, 0.2, "return")],
        "air_handling_unit" => vec![
            ("duct", "out", "x+", right, 0.4, "supply"),
            ("duct", "in", "x-", left, 0.4, "return"),
        ],
        "fan_coil" => vec![
            ("duct", "out", "x+", right, 0.2, "supply"),
            ("pipe", "in", "x-", upper_left, 0.022, "chilled_supply"),
            ("pipe", "out", "x-", lower_left, 0.022, "chilled_return"),
        ],
        "radiator" => vec![
            ("pipe", "in", "x-", upper_left, 0.015, "heating_supply"),
            ("pipe", "out", "x-", lower_left, 0.015, "heating_return"),
        ],
        "kitchen_hood" => vec![(
            "duct",
            "in",
            "z+",
            [mx, d(1.0, -0.15), h(1.0, 1.45)],
            0.15,
            "exhaust",
        )],
        "boiler" => vec![
            (
                "pipe",
                "out",
                "z+",
                [w(0.25, 0.0), my, h(1.0, 0.0)],
                0.032,
                "heating_supply",
            ),
            (
                "pipe",
                "in",
                "z+",
                [w(0.75, 0.0), my, h(1.0, 0.0)],
                0.032,
                "heating_return",
            ),
            (
                "pipe",
                "in",
                "z+",
                [w(0.4, 0.0), my, h(1.0, 0.0)],
                0.022,
                "cold_water",
            ),
            (
                "pipe",
                "out",
                "z+",
                [w(0.6, 0.0), my, h(1.0, 0.0)],
                0.022,
                "hot_water",
            ),
            ("pipe", "in", "y+", [mx, d(1.0, 0.0), mz], 0.02, "gas"),
            (
                "duct",
                "out",
                "z+",
                [mx, d(0.25, 0.0), h(1.0, 0.0)],
                0.1,
                "exhaust",
            ),
        ],
        "pump" => vec![
            ("pipe", "in", "x-", left, 0.022, ""),
            ("pipe", "out", "x+", right, 0.022, ""),
        ],
        "floor_drain" => vec![("pipe", "out", "z-", under, 0.07, "soil")],
        "sprinkler" => vec![("pipe", "in", "z+", top, 0.015, "fire")],
        "wc" => vec![
            ("pipe", "out", "z-", under, 0.1, "soil"),
            ("pipe", "in", "y+", back, 0.015, "cold_water"),
        ],
        "washbasin" | "sink_unit" | "shower" | "bathtub" | "urinal" => vec![
            ("pipe", "out", "z-", under, 0.05, "soil"),
            (
                "pipe",
                "in",
                "y+",
                [w(0.35, 0.0), d(1.0, 0.0), h(0.5, 0.0)],
                0.015,
                "cold_water",
            ),
            (
                "pipe",
                "in",
                "y+",
                [w(0.65, 0.0), d(1.0, 0.0), h(0.5, 0.0)],
                0.015,
                "hot_water",
            ),
        ],
        "socket" => vec![("cable", "in", "z+", top, 0.02, "power")],
        "light_switch" | "luminaire" => vec![("cable", "in", "z+", top, 0.02, "lighting")],
        "panel_board" => vec![("cable", "out", "z+", top, 0.05, "")],
        "junction_box" => vec![("cable", "both", "z+", top, 0.02, "")],
        _ => devices::joints(key),
    }
}

/// A value of a family: its key, its name in English and Turkish, and the usual value.
type Rating = (&'static str, &'static str, &'static str, f64);

/// The parameters of a lamp: its light in lumen, the color of it in kelvin and the full angle of
/// its beam downward in degrees (0: to all sides).
pub const LIGHT: [&str; 3] = ["luminous_flux", "color_temperature", "beam_angle"];

/// The values of a services family a person edits per instance: air or water flow in litres per
/// second, or the electrical load in volt-amperes with its voltage and poles.
fn ratings(key: &str) -> &'static [Rating] {
    macro_rules! flow {
        ($v:literal) => {
            &[("flow", "Flow (l/s)", "Debi (l/s)", $v)]
        };
    }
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
    macro_rules! sanitary {
        ($loading:literal, $drainage:literal) => {
            &[
                ("loading_units", "Loading units", "Yükleme birimi", $loading),
                (
                    "drainage_units",
                    "Drainage units",
                    "Boşaltma birimi",
                    $drainage,
                ),
            ]
        };
    }
    match key {
        "supply_diffuser" | "return_grille" => flow!(50.0),
        "air_handling_unit" => flow!(1000.0),
        "fan_coil" => &[
            ("flow", "Flow (l/s)", "Debi (l/s)", 150.0),
            ("water_flow", "Water flow (l/s)", "Su debisi (l/s)", 0.15),
        ],
        "radiator" => &[("water_flow", "Water flow (l/s)", "Su debisi (l/s)", 0.03)],
        "sprinkler" => &[
            ("water_flow", "Water flow (l/s)", "Su debisi (l/s)", 1.0),
            (
                "pressure_drop",
                "Pressure needed (Pa)",
                "Gereken basınç (Pa)",
                70_000.0,
            ),
        ],
        "boiler" => &[("gas_flow", "Gas flow (m³/h)", "Gaz debisi (m³/h)", 2.7)],
        "kitchen_hood" => &[("flow", "Flow (l/s)", "Debi (l/s)", 110.0)],
        "wc" => sanitary!(2.2, 2.0),
        "washbasin" => sanitary!(0.7, 0.5),
        "sink_unit" => sanitary!(1.4, 0.8),
        "shower" => sanitary!(1.4, 0.6),
        "bathtub" => sanitary!(1.4, 0.8),
        "urinal" => sanitary!(3.0, 0.5),
        "floor_drain" => &[("drainage_units", "Drainage units", "Boşaltma birimi", 0.8)],
        "socket" => load!(200.0, 230.0, 1.0),
        "luminaire" => &[
            (
                "apparent_load",
                "Apparent load (VA)",
                "Görünür güç (VA)",
                40.0,
            ),
            ("voltage", "Voltage (V)", "Gerilim (V)", 230.0),
            ("poles", "Poles", "Kutup sayısı", 1.0),
            (LIGHT[0], "Light (lm)", "Işık akısı (lm)", 3600.0),
            (LIGHT[1], "Color of light (K)", "Işık rengi (K)", 4000.0),
            (
                LIGHT[2],
                "Beam (°), 0: all sides",
                "Işık açısı (°), 0: her yön",
                120.0,
            ),
        ],
        "light_switch" => load!(0.0, 230.0, 1.0),
        "pump" => load!(150.0, 230.0, 1.0),
        _ => devices::ratings(key),
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "a table of families, one arm per family"
)]
fn of(key: &str) -> Option<Spec> {
    use Category::{
        Casework, Door, Furniture, GenericModel, PlumbingFixture, SpecialtyEquipment, Window,
    };
    let both = |w: Option<Size>, d: Option<Size>, h: Option<Size>| [w, d, h];
    let out = match key {
        "bed_single" => spec(
            Furniture,
            both(s(0.9, 0.8, 1.2), s(2.0, 1.9, 2.2), s(0.5, 0.4, 0.65)),
            bed(1),
        ),
        "bed_double" => Spec {
            types: &[[1.8, 2.0, 0.5]],
            ..spec(
                Furniture,
                both(s(1.6, 1.4, 2.0), s(2.0, 1.9, 2.2), s(0.5, 0.4, 0.65)),
                bed(2),
            )
        },
        "nightstand" => {
            let mut p = legs(0.03, 0.02, l(0.1));
            p.extend(cabinet(l(0.1), h(1.0, 0.0), 1));
            spec(
                Furniture,
                both(s(0.45, 0.35, 0.6), s(0.4, 0.3, 0.5), s(0.5, 0.4, 0.65)),
                p,
            )
        }
        "wardrobe" => Spec {
            types: &[[1.8, 0.6, 2.1]],
            ..spec(
                Furniture,
                both(s(1.2, 0.8, 2.4), s(0.6, 0.45, 0.7), s(2.1, 1.8, 2.6)),
                cabinet(l(0.0), h(1.0, 0.0), 2),
            )
        },
        "dresser" => {
            let mut p = vec![bx(FW, (l(0.02), d(1.0, 0.0)), (l(0.0), h(1.0, 0.0)))];
            for i in 0..3 {
                let a = f64::from(i) / 3.0;
                p.push(bx(
                    (l(0.01), w(1.0, -0.01)),
                    (l(0.0), l(0.02)),
                    (h(a, 0.01), h(a + 1.0 / 3.0, -0.01)),
                ));
            }
            spec(
                Furniture,
                both(s(1.0, 0.7, 1.6), s(0.45, 0.35, 0.6), s(0.8, 0.65, 1.2)),
                p,
            )
        }
        "desk" => Spec {
            types: &[[1.6, 0.8, 0.75]],
            ..spec(
                Furniture,
                both(s(1.4, 1.0, 2.0), s(0.7, 0.6, 0.9), s(0.75, 0.65, 0.85)),
                vec![
                    bx(FW, FD, (h(1.0, -0.03), h(1.0, 0.0))),
                    bx((l(0.0), l(0.03)), FD, (l(0.0), h(1.0, -0.03))),
                    bx((w(1.0, -0.43), w(1.0, -0.4)), FD, (l(0.0), h(1.0, -0.03))),
                    bx(
                        (w(1.0, -0.4), w(1.0, 0.0)),
                        (l(0.02), d(1.0, 0.0)),
                        (l(0.0), h(1.0, -0.03)),
                    ),
                    bx(
                        (l(0.03), w(1.0, -0.43)),
                        (d(1.0, -0.04), d(1.0, -0.02)),
                        (h(1.0, -0.4), h(1.0, -0.03)),
                    ),
                ],
            )
        },
        "office_chair" => spec(
            Furniture,
            both(s(0.6, 0.55, 0.7), s(0.6, 0.55, 0.7), s(1.05, 0.9, 1.25)),
            vec![
                disc(
                    about(w(0.5, 0.0), 0.25),
                    about(d(0.5, 0.0), 0.25),
                    (l(0.0), l(0.06)),
                ),
                disc(
                    about(w(0.5, 0.0), 0.04),
                    about(d(0.5, 0.0), 0.04),
                    (l(0.06), l(0.43)),
                ),
                bx(
                    (l(0.06), w(1.0, -0.06)),
                    (l(0.06), d(1.0, -0.06)),
                    (l(0.43), l(0.51)),
                ),
                bx(
                    about(w(0.5, 0.0), 0.03),
                    (d(1.0, -0.07), d(1.0, -0.04)),
                    (l(0.47), l(0.6)),
                ),
                bx(
                    (l(0.08), w(1.0, -0.08)),
                    (d(1.0, -0.08), d(1.0, -0.02)),
                    (l(0.6), h(1.0, 0.0)),
                ),
            ],
        ),
        "chair" => spec(
            Furniture,
            both(s(0.45, 0.4, 0.55), s(0.5, 0.42, 0.6), s(0.9, 0.78, 1.1)),
            chair(0.43),
        ),
        "theater_seat" => spec(
            Furniture,
            both(s(0.55, 0.48, 0.7), s(0.7, 0.55, 0.9), s(1.0, 0.8, 1.2)),
            vec![
                bx(
                    (l(0.0), l(0.06)),
                    (l(0.12), d(1.0, -0.05)),
                    (l(0.0), l(0.62)),
                ),
                bx(
                    (w(1.0, -0.06), w(1.0, 0.0)),
                    (l(0.12), d(1.0, -0.05)),
                    (l(0.0), l(0.62)),
                ),
                bx(
                    (l(0.06), w(1.0, -0.06)),
                    (l(0.0), d(1.0, -0.1)),
                    (l(0.32), l(0.45)),
                ),
                bx(
                    (l(0.06), w(1.0, -0.06)),
                    (d(1.0, -0.12), d(1.0, 0.0)),
                    (l(0.38), FH.1),
                ),
            ],
        ),
        "stand_seat" => spec(
            Furniture,
            both(s(0.46, 0.42, 0.6), s(0.45, 0.35, 0.6), s(0.8, 0.42, 0.95)),
            vec![
                bx(
                    (w(0.5, -0.05), w(0.5, 0.05)),
                    (l(0.1), d(1.0, -0.08)),
                    (l(0.0), l(0.38)),
                ),
                bx((l(0.01), w(1.0, -0.01)), FD, (l(0.38), l(0.42))),
                bx(
                    (l(0.01), w(1.0, -0.01)),
                    (d(1.0, -0.05), d(1.0, 0.0)),
                    (l(0.41), FH.1),
                ),
            ],
        ),
        "dining_table" => Spec {
            types: &[[2.0, 1.0, 0.75]],
            ..spec(
                Furniture,
                both(s(1.6, 0.8, 3.0), s(0.9, 0.7, 1.2), s(0.75, 0.7, 0.8)),
                table(0.04, 0.05),
            )
        },
        "round_table" => spec(
            Furniture,
            both(s(1.1, 0.6, 1.8), None, s(0.75, 0.7, 0.8)),
            vec![
                disc(FW, FW, (h(1.0, -0.04), h(1.0, 0.0))),
                disc(
                    about(w(0.5, 0.0), 0.05),
                    about(w(0.5, 0.0), 0.05),
                    (l(0.03), h(1.0, -0.04)),
                ),
                disc(
                    about(w(0.5, 0.0), 0.25),
                    about(w(0.5, 0.0), 0.25),
                    (l(0.0), l(0.03)),
                ),
            ],
        ),
        "sofa_two" => spec(
            Furniture,
            both(s(1.6, 1.4, 1.9), s(0.9, 0.8, 1.0), s(0.85, 0.75, 1.0)),
            sofa(2),
        ),
        "sofa_three" => spec(
            Furniture,
            both(s(2.2, 1.9, 2.7), s(0.9, 0.8, 1.0), s(0.85, 0.75, 1.0)),
            sofa(3),
        ),
        "armchair" => spec(
            Furniture,
            both(s(0.85, 0.7, 1.05), s(0.85, 0.75, 1.0), s(0.85, 0.75, 1.0)),
            sofa(1),
        ),
        "coffee_table" => {
            let mut p = table(0.035, 0.03);
            p.push(bx(
                (l(0.05), w(1.0, -0.05)),
                (l(0.05), d(1.0, -0.05)),
                (l(0.1), l(0.12)),
            ));
            spec(
                Furniture,
                both(s(1.1, 0.6, 1.5), s(0.6, 0.4, 0.9), s(0.4, 0.3, 0.5)),
                p,
            )
        }
        "tv_unit" => {
            let mut p = legs(0.04, 0.03, l(0.1));
            p.extend(cabinet(l(0.1), h(1.0, 0.0), 3));
            spec(
                Furniture,
                both(s(1.6, 1.0, 2.6), s(0.4, 0.3, 0.55), s(0.5, 0.35, 0.7)),
                p,
            )
        }
        "bookshelf" => {
            let mut p = vec![
                bx((l(0.0), l(0.02)), FD, (l(0.0), h(1.0, 0.0))),
                bx((w(1.0, -0.02), w(1.0, 0.0)), FD, (l(0.0), h(1.0, 0.0))),
                bx(
                    (l(0.02), w(1.0, -0.02)),
                    (d(1.0, -0.01), d(1.0, 0.0)),
                    (l(0.0), h(1.0, 0.0)),
                ),
            ];
            for i in 0..=5 {
                let a = f64::from(i) / 5.0;
                p.push(bx(
                    (l(0.02), w(1.0, -0.02)),
                    (l(0.0), d(1.0, -0.01)),
                    (h(a, -0.02 * a), h(a, 0.02 - 0.02 * a)),
                ));
            }
            spec(
                Furniture,
                both(s(0.8, 0.5, 1.5), s(0.3, 0.22, 0.45), s(2.0, 1.0, 2.6)),
                p,
            )
        }
        // The front, toward the visitors, is higher than the table behind it.
        "reception_desk" => Spec {
            types: &[[2.4, 0.8, 1.1]],
            ..spec(
                Furniture,
                both(s(1.8, 1.2, 3.6), s(0.8, 0.7, 1.0), s(1.1, 1.0, 1.2)),
                vec![
                    bx(FW, (l(0.0), l(0.3)), (h(1.0, -0.04), h(1.0, 0.0))),
                    bx(FW, (l(0.05), l(0.09)), (l(0.0), h(1.0, -0.04))),
                    bx(FW, (l(0.09), d(1.0, 0.0)), (h(1.0, -0.4), h(1.0, -0.36))),
                    bx(
                        (l(0.0), l(0.04)),
                        (l(0.09), d(1.0, -0.05)),
                        (l(0.0), h(1.0, -0.4)),
                    ),
                    bx(
                        (w(1.0, -0.04), w(1.0, 0.0)),
                        (l(0.09), d(1.0, -0.05)),
                        (l(0.0), h(1.0, -0.4)),
                    ),
                ],
            )
        },
        "sauna_bench" => spec(
            Furniture,
            both(s(1.8, 1.0, 3.0), s(1.0, 0.8, 1.2), s(0.9, 0.8, 1.0)),
            vec![
                bx(FW, (l(0.0), d(0.5, 0.0)), (h(0.5, -0.05), h(0.5, 0.0))),
                bx(FW, (d(0.5, 0.0), d(1.0, 0.0)), (h(1.0, -0.05), h(1.0, 0.0))),
                bx(
                    FW,
                    (d(0.5, 0.0), d(0.5, 0.04)),
                    (h(0.5, 0.0), h(1.0, -0.05)),
                ),
                bx(FW, (l(0.05), l(0.09)), (l(0.0), h(0.5, -0.05))),
            ],
        ),
        "server_rack" => spec(
            SpecialtyEquipment,
            both(s(0.6, 0.6, 0.8), s(1.0, 0.8, 1.2), s(2.0, 1.0, 2.3)),
            vec![
                bx(FW, (l(0.03), d(1.0, 0.0)), (l(0.0), h(1.0, 0.0))),
                bx(
                    (l(0.03), w(1.0, -0.03)),
                    (l(0.0), l(0.03)),
                    (l(0.08), h(1.0, -0.05)),
                ),
            ],
        ),
        "wc" => spec(
            PlumbingFixture,
            both(s(0.38, 0.34, 0.45), s(0.68, 0.6, 0.75), s(0.4, 0.38, 0.48)),
            vec![
                disc(FW, FW, (h(1.0, -0.12), h(1.0, 0.0))),
                bx(
                    FW,
                    (w(0.5, 0.0), d(1.0, -0.18)),
                    (h(1.0, -0.12), h(1.0, 0.0)),
                ),
                bx(
                    (w(0.25, 0.0), w(0.75, 0.0)),
                    (l(0.12), d(1.0, -0.08)),
                    (l(0.0), h(1.0, -0.12)),
                ),
                bx(
                    FW,
                    (d(1.0, -0.18), d(1.0, 0.0)),
                    (h(1.0, -0.05), h(1.0, 0.4)),
                ),
            ],
        ),
        "washbasin" => {
            let z = (h(1.0, -0.12), h(1.0, 0.0));
            let mut p = walls(FW, FD, 0.04, z).to_vec();
            p.push(bx(FW, FD, (h(1.0, -0.16), h(1.0, -0.12))));
            p.push(disc(
                about(w(0.5, 0.0), 0.08),
                about(d(0.6, 0.0), 0.08),
                (l(0.0), h(1.0, -0.16)),
            ));
            p.extend(tap(h(1.0, 0.0)));
            spec(
                PlumbingFixture,
                both(s(0.6, 0.45, 0.8), s(0.46, 0.4, 0.55), s(0.85, 0.75, 0.95)),
                p,
            )
        }
        "vanity" => {
            let mut p = cabinet(l(0.1), h(1.0, -0.14), 2);
            p.push(bx(FW, FD, (h(1.0, -0.14), h(1.0, -0.12))));
            p.extend(walls(FW, FD, 0.06, (h(1.0, -0.12), h(1.0, 0.0))));
            p.extend(tap(h(1.0, 0.0)));
            p.push(bx(
                (l(0.05), w(1.0, -0.05)),
                (l(0.08), d(1.0, 0.0)),
                (l(0.0), l(0.1)),
            ));
            Spec {
                types: &[[1.2, 0.5, 0.85]],
                ..spec(
                    PlumbingFixture,
                    both(s(0.9, 0.6, 1.6), s(0.5, 0.42, 0.6), s(0.85, 0.75, 0.95)),
                    p,
                )
            }
        }
        "shower" => {
            let mut p = vec![bx(FW, FD, (l(0.0), l(0.04)))];
            p.extend(walls(FW, FD, 0.03, (l(0.04), l(0.08))));
            p.push(bx(
                (l(0.0), w(0.5, 0.0)),
                (l(0.01), l(0.02)),
                (l(0.08), h(1.0, 0.0)),
            ));
            p.push(bx(
                (l(0.01), l(0.02)),
                (l(0.03), d(1.0, -0.03)),
                (l(0.08), h(1.0, 0.0)),
            ));
            p.push(disc(
                about(w(0.5, 0.0), 0.015),
                (d(1.0, -0.06), d(1.0, -0.03)),
                (l(0.9), h(1.0, 0.0)),
            ));
            p.push(disc(
                about(w(0.5, 0.0), 0.1),
                (d(1.0, -0.23), d(1.0, -0.03)),
                (h(1.0, 0.0), h(1.0, 0.03)),
            ));
            spec(
                PlumbingFixture,
                both(s(0.9, 0.8, 1.4), s(0.9, 0.8, 1.4), s(2.0, 1.8, 2.3)),
                p,
            )
        }
        "bathtub" => {
            let mut p = vec![bx(FW, FD, (l(0.0), l(0.12)))];
            p.extend(walls(FW, FD, 0.07, (l(0.12), h(1.0, 0.0))));
            p.extend(tap(h(1.0, 0.0)));
            spec(
                PlumbingFixture,
                both(s(1.7, 1.4, 2.0), s(0.75, 0.7, 0.9), s(0.55, 0.45, 0.65)),
                p,
            )
        }
        "urinal" => {
            let mut p = vec![bx(
                FW,
                (d(1.0, -0.04), d(1.0, 0.0)),
                (l(0.45), h(1.0, 0.45)),
            )];
            p.push(bx(FW, (l(0.0), d(1.0, -0.04)), (l(0.45), l(0.5))));
            p.extend(walls(FW, (l(0.0), d(1.0, -0.04)), 0.03, (l(0.5), l(0.7))));
            spec(
                PlumbingFixture,
                both(s(0.35, 0.3, 0.45), s(0.35, 0.3, 0.45), s(0.65, 0.5, 0.75)),
                p,
            )
        }
        "base_cabinet" => {
            let mut p = cabinet(l(0.1), h(1.0, -0.04), 1);
            p.push(bx(FW, (l(0.06), d(1.0, 0.0)), (l(0.0), l(0.1))));
            p.push(bx(FW, FD, (h(1.0, -0.04), h(1.0, 0.0))));
            Spec {
                types: &[[0.4, 0.6, 0.9], [0.8, 0.6, 0.9]],
                ..spec(
                    Casework,
                    both(s(0.6, 0.3, 1.2), s(0.6, 0.55, 0.7), s(0.9, 0.82, 0.95)),
                    p,
                )
            }
        }
        "wall_cabinet" => Spec {
            types: &[[0.8, 0.35, 0.7]],
            ..spec(
                Casework,
                both(s(0.6, 0.3, 1.2), s(0.35, 0.28, 0.42), s(0.7, 0.4, 1.0)),
                cabinet(l(1.45), h(1.0, 1.45), 1),
            )
        },
        "sink_unit" => {
            let mut p = cabinet(l(0.1), h(1.0, -0.2), 2);
            p.push(bx(FW, (l(0.06), d(1.0, 0.0)), (l(0.0), l(0.1))));
            let top = (h(1.0, -0.04), h(1.0, 0.0));
            // The worktop around the basin, then the basin under it.
            p.extend([
                bx(FW, (l(0.0), l(0.08)), top),
                bx(FW, (d(1.0, -0.12), d(1.0, 0.0)), top),
                bx((l(0.0), l(0.08)), (l(0.08), d(1.0, -0.12)), top),
                bx((w(1.0, -0.08), w(1.0, 0.0)), (l(0.08), d(1.0, -0.12)), top),
            ]);
            p.push(bx(
                (l(0.08), w(1.0, -0.08)),
                (l(0.08), d(1.0, -0.12)),
                (h(1.0, -0.2), h(1.0, -0.18)),
            ));
            p.extend(walls(
                (l(0.08), w(1.0, -0.08)),
                (l(0.08), d(1.0, -0.12)),
                0.01,
                (h(1.0, -0.18), h(1.0, -0.04)),
            ));
            p.extend(tap(h(1.0, 0.0)));
            spec(
                Casework,
                both(s(0.8, 0.6, 1.2), s(0.6, 0.55, 0.7), s(0.9, 0.82, 0.95)),
                p,
            )
        }
        "cooker" => {
            let mut p = vec![
                bx(FW, (l(0.03), d(1.0, 0.0)), (l(0.0), h(1.0, -0.02))),
                bx(
                    (l(0.04), w(1.0, -0.04)),
                    (l(0.01), l(0.03)),
                    (l(0.15), h(1.0, -0.2)),
                ),
                bx(
                    (l(0.08), w(1.0, -0.08)),
                    (l(-0.02), l(0.0)),
                    (h(1.0, -0.17), h(1.0, -0.14)),
                ),
                bx(FW, FD, (h(1.0, -0.02), h(1.0, 0.0))),
            ];
            for x in [w(0.28, 0.0), w(0.72, 0.0)] {
                for y in [d(0.3, 0.0), d(0.72, 0.0)] {
                    p.push(disc(
                        about(x, 0.08),
                        about(y, 0.08),
                        (h(1.0, 0.0), h(1.0, 0.012)),
                    ));
                }
            }
            spec(
                SpecialtyEquipment,
                both(s(0.6, 0.5, 0.9), s(0.6, 0.55, 0.7), s(0.9, 0.82, 0.95)),
                p,
            )
        }
        "refrigerator" => Spec {
            types: &[[0.9, 0.7, 1.8]],
            ..spec(
                SpecialtyEquipment,
                both(s(0.6, 0.55, 0.95), s(0.65, 0.55, 0.8), s(1.85, 1.4, 2.1)),
                vec![
                    bx(FW, (l(0.05), d(1.0, 0.0)), (l(0.0), h(1.0, 0.0))),
                    bx(
                        (l(0.005), w(1.0, -0.005)),
                        (l(0.0), l(0.05)),
                        (l(0.02), h(0.35, -0.005)),
                    ),
                    bx(
                        (l(0.005), w(1.0, -0.005)),
                        (l(0.0), l(0.05)),
                        (h(0.35, 0.005), h(1.0, -0.01)),
                    ),
                    bx(
                        (l(0.03), l(0.05)),
                        (l(-0.03), l(0.0)),
                        (h(0.35, 0.05), h(0.35, 0.45)),
                    ),
                    bx(
                        (l(0.03), l(0.05)),
                        (l(-0.03), l(0.0)),
                        (h(0.35, -0.35), h(0.35, -0.05)),
                    ),
                ],
            )
        },
        "dishwasher" => spec(
            SpecialtyEquipment,
            both(s(0.6, 0.45, 0.6), s(0.6, 0.55, 0.65), s(0.85, 0.8, 0.9)),
            vec![
                bx(FW, (l(0.02), d(1.0, 0.0)), (l(0.0), h(1.0, 0.0))),
                bx(
                    (l(0.004), w(1.0, -0.004)),
                    (l(0.0), l(0.02)),
                    (l(0.1), h(1.0, -0.12)),
                ),
                bx(
                    (l(0.004), w(1.0, -0.004)),
                    (l(0.0), l(0.02)),
                    (h(1.0, -0.11), h(1.0, -0.005)),
                ),
                bx(
                    (l(0.1), w(1.0, -0.1)),
                    (l(-0.02), l(0.0)),
                    (h(1.0, -0.17), h(1.0, -0.15)),
                ),
            ],
        ),
        "washing_machine" => spec(
            SpecialtyEquipment,
            both(s(0.6, 0.55, 0.65), s(0.6, 0.45, 0.65), s(0.85, 0.82, 0.9)),
            vec![
                bx(FW, (l(0.02), d(1.0, 0.0)), (l(0.0), h(1.0, 0.0))),
                Part {
                    axis: Axis::Y,
                    ..disc(
                        about(w(0.5, 0.0), 0.2),
                        (l(0.0), l(0.02)),
                        (l(0.18), l(0.58)),
                    )
                },
                bx(
                    (l(0.02), w(1.0, -0.02)),
                    (l(0.0), l(0.02)),
                    (h(1.0, -0.14), h(1.0, -0.02)),
                ),
            ],
        ),
        "kitchen_base" => fitted(
            &[
                [0.15, 0.6, 0.9],
                [0.2, 0.6, 0.9],
                [0.3, 0.6, 0.9],
                [0.4, 0.6, 0.9],
                [0.45, 0.6, 0.9],
                [0.5, 0.6, 0.9],
            ],
            0.6,
            front(1),
        ),
        "kitchen_base_double" => fitted(
            &[[0.7, 0.6, 0.9], [0.9, 0.6, 0.9], [1.0, 0.6, 0.9]],
            0.8,
            front(2),
        ),
        "kitchen_drawers" => fitted(
            &[
                [0.4, 0.6, 0.9],
                [0.45, 0.6, 0.9],
                [0.5, 0.6, 0.9],
                [0.7, 0.6, 0.9],
                [0.8, 0.6, 0.9],
                [0.9, 0.6, 0.9],
                [1.0, 0.6, 0.9],
            ],
            0.6,
            drawers(),
        ),
        "kitchen_filler" => fitted(&[[0.1, 0.6, 0.9]], 0.05, front(1)),
        "kitchen_dishwasher" => fitted(&[[0.45, 0.6, 0.9]], 0.6, front(1)),
        "kitchen_hob" => {
            let mut p = drawers();
            p.extend(hob());
            fitted(&[[0.8, 0.6, 0.9], [0.9, 0.6, 0.9]], 0.6, p)
        }
        "kitchen_hob_oven" => {
            let mut p = oven(l(0.14), l(0.74));
            p.extend(hob());
            fitted(&[[0.9, 0.6, 0.9]], 0.6, p)
        }
        "kitchen_sink" => {
            // The basin is let into the worktop.
            let (x, y) = ((l(0.12), w(1.0, -0.12)), (l(0.1), d(1.0, -0.12)));
            let mut p = front(2);
            p.push(bx(x, y, (h(1.0, 0.0), h(1.0, 0.004))).of(METAL));
            p.extend(walls(x, y, 0.02, (h(1.0, 0.0), h(1.0, 0.012))).map(|w| w.of(METAL)));
            p.extend(tap(h(1.0, 0.0)));
            let mut spec = fitted(&[[0.6, 0.6, 0.9], [1.0, 0.6, 0.9]], 0.8, p);
            // A narrower basin would turn inside out.
            spec.sizes[0] = s(0.8, 0.4, 1.2);
            spec
        }
        "kitchen_corner" => spec(
            Casework,
            both(s(0.9, 0.8, 1.1), s(0.9, 0.8, 1.1), s(0.9, 0.82, 0.95)),
            around(0.6, (l(0.0), h(1.0, 0.0)), true),
        ),
        "kitchen_wall_corner" => spec(
            Casework,
            both(s(0.65, 0.6, 0.8), s(0.65, 0.6, 0.8), s(0.7, 0.4, 1.0)),
            around(0.35, (l(1.45), h(1.0, 1.45)), false),
        ),
        "kitchen_wall" | "kitchen_wall_double" => {
            let double = key == "kitchen_wall_double";
            Spec {
                types: if double {
                    &[[0.7, 0.35, 0.7], [0.9, 0.35, 0.7], [1.0, 0.35, 0.7]]
                } else {
                    &[
                        [0.15, 0.35, 0.7],
                        [0.2, 0.35, 0.7],
                        [0.3, 0.35, 0.7],
                        [0.4, 0.35, 0.7],
                        [0.45, 0.35, 0.7],
                        [0.5, 0.35, 0.7],
                    ]
                },
                ..spec(
                    Casework,
                    both(
                        s(if double { 0.8 } else { 0.6 }, 0.1, 1.2),
                        s(0.35, 0.28, 0.42),
                        s(0.7, 0.4, 1.0),
                    ),
                    cabinet(l(1.45), h(1.0, 1.45), if double { 2 } else { 1 }),
                )
            }
        }
        "kitchen_tall_oven" => {
            let mut p = vec![
                bx(FW, (l(0.02), d(1.0, 0.0)), (l(0.1), h(1.0, 0.0))),
                bx(FW, (l(0.06), d(1.0, 0.0)), (l(0.0), l(0.1))),
            ];
            let x = (l(0.003), w(1.0, -0.003));
            for z in [(l(0.105), l(0.745)), (l(1.355), h(1.0, -0.005))] {
                p.push(bx(x, (l(0.0), l(0.02)), z).of(DOORS));
            }
            p.extend(oven(l(0.75), l(1.35)));
            spec(
                Casework,
                both(s(0.6, 0.55, 0.65), s(0.6, 0.55, 0.65), s(2.15, 1.9, 2.4)),
                p,
            )
        }
        "kitchen_hood" => Spec {
            types: &[[0.9, 0.5, 0.7]],
            ..spec(
                SpecialtyEquipment,
                both(s(0.6, 0.5, 1.2), s(0.5, 0.4, 0.6), s(0.7, 0.4, 1.2)),
                vec![
                    bx(FW, FD, (l(1.55), l(1.62))).of(METAL),
                    bx(
                        about(w(0.5, 0.0), 0.15),
                        (d(1.0, -0.3), d(1.0, 0.0)),
                        (l(1.62), h(1.0, 1.45)),
                    )
                    .of(METAL),
                ],
            )
        },
        "kitchen_island" => spec(
            Casework,
            both(s(1.8, 1.2, 3.0), s(0.9, 0.7, 1.2), s(0.9, 0.82, 0.95)),
            vec![
                bx(
                    (l(0.08), w(1.0, -0.08)),
                    (l(0.08), d(1.0, -0.08)),
                    (l(0.0), l(0.1)),
                ),
                bx(
                    (l(0.02), w(1.0, -0.02)),
                    (l(0.02), d(1.0, -0.25)),
                    (l(0.1), h(1.0, -0.04)),
                ),
                bx(FW, FD, (h(1.0, -0.04), h(1.0, 0.0))),
            ],
        ),
        "door_single" => {
            let mut p = opening(false);
            p.push(bx(
                (l(0.05), w(1.0, -0.05)),
                (l(-0.02), l(0.02)),
                (l(0.0), h(1.0, -0.05)),
            ));
            p.push(bx(
                (w(1.0, -0.14), w(1.0, -0.11)),
                (l(-0.07), l(0.07)),
                (l(1.0), l(1.03)),
            ));
            Spec {
                types: &[[0.8, 0.0, 2.1], [1.0, 0.0, 2.1]],
                ..spec(Door, both(s(0.9, 0.6, 1.2), None, s(2.1, 1.9, 2.6)), p)
            }
        }
        "door_double" => {
            let mut p = opening(false);
            for x in [(l(0.05), w(0.5, -0.002)), (w(0.5, 0.002), w(1.0, -0.05))] {
                p.push(bx(x, (l(-0.02), l(0.02)), (l(0.0), h(1.0, -0.05))));
            }
            for x in [about(w(0.5, -0.07), 0.015), about(w(0.5, 0.07), 0.015)] {
                p.push(bx(x, (l(-0.07), l(0.07)), (l(1.0), l(1.03))));
            }
            Spec {
                types: &[[1.4, 0.0, 2.1]],
                ..spec(Door, both(s(1.6, 1.2, 2.4), None, s(2.1, 1.9, 2.8)), p)
            }
        }
        "door_sliding" => {
            let mut p = opening(true);
            let z = (l(0.05), h(1.0, -0.05));
            p.push(bx((l(0.05), w(0.5, 0.04)), (l(-0.035), l(-0.005)), z));
            p.push(bx((w(0.5, -0.04), w(1.0, -0.05)), (l(0.005), l(0.035)), z));
            Spec {
                types: &[[2.4, 0.0, 2.2]],
                ..spec(Door, both(s(1.8, 1.2, 3.6), None, s(2.2, 1.9, 2.8)), p)
            }
        }
        "window_fixed" => {
            let mut p = opening(true);
            p.push(pane((l(0.05), w(1.0, -0.05)), (l(0.05), h(1.0, -0.05))));
            Spec {
                types: &[[0.6, 0.0, 0.6], [1.8, 0.0, 1.4]],
                ..spec(Window, both(s(1.2, 0.3, 3.6), None, s(1.2, 0.3, 2.6)), p)
            }
        }
        "window_casement" => {
            let mut p = opening(true);
            let z = (l(0.05), h(1.0, -0.05));
            p.push(bx(about(w(0.5, 0.0), 0.025), (l(-0.04), l(0.04)), z));
            p.push(pane((l(0.05), w(0.5, -0.025)), z));
            p.push(pane((w(0.5, 0.025), w(1.0, -0.05)), z));
            Spec {
                types: &[[1.2, 0.0, 1.2], [1.8, 0.0, 1.4]],
                ..spec(Window, both(s(1.5, 0.6, 2.8), None, s(1.3, 0.5, 2.2)), p)
            }
        }
        "window_tall" => {
            let mut p = opening(true);
            p.push(bx(
                (l(0.05), w(1.0, -0.05)),
                (l(-0.04), l(0.04)),
                (l(0.9), l(0.95)),
            ));
            p.push(pane((l(0.05), w(1.0, -0.05)), (l(0.05), l(0.9))));
            p.push(pane((l(0.05), w(1.0, -0.05)), (l(0.95), h(1.0, -0.05))));
            Spec {
                types: &[[1.8, 0.0, 2.2]],
                ..spec(Window, both(s(0.9, 0.6, 2.4), None, s(2.2, 1.8, 2.8)), p)
            }
        }
        "tree_broadleaf" => {
            let c = w(0.5, 0.0);
            let crown = |k: f64, z0: C, z1: C| {
                let x = (w(0.5 - k / 2.0, 0.0), w(0.5 + k / 2.0, 0.0));
                disc(x, x, (z0, z1))
            };
            Spec {
                types: &[[2.0, 0.0, 3.5], [5.0, 0.0, 8.0]],
                ..spec(
                    GenericModel,
                    both(s(3.0, 1.5, 7.0), None, s(5.0, 3.0, 12.0)),
                    vec![
                        disc(about(c, 0.12), about(c, 0.12), (l(0.0), h(0.4, 0.0))),
                        crown(0.7, h(0.4, 0.0), h(0.55, 0.0)),
                        crown(1.0, h(0.55, 0.0), h(0.8, 0.0)),
                        crown(0.6, h(0.8, 0.0), h(1.0, 0.0)),
                    ],
                )
            }
        }
        "tree_conifer" => {
            let c = w(0.5, 0.0);
            let mut p = vec![disc(about(c, 0.1), about(c, 0.1), (l(0.0), h(0.15, 0.0)))];
            for i in 0..5 {
                let (a, k) = (f64::from(i), 1.0 - 0.19 * f64::from(i));
                let x = (w(0.5 - k / 2.0, 0.0), w(0.5 + k / 2.0, 0.0));
                p.push(disc(
                    x,
                    x,
                    (h(0.15 + 0.17 * a, 0.0), h(0.15 + 0.17 * (a + 1.0), 0.0)),
                ));
            }
            spec(
                GenericModel,
                both(s(2.0, 1.0, 4.0), None, s(5.0, 2.0, 12.0)),
                p,
            )
        }
        "shrub" => {
            let crown = |k: f64, z0: f64, z1: f64| {
                let x = (w(0.5 - k / 2.0, 0.0), w(0.5 + k / 2.0, 0.0));
                disc(x, x, (h(z0, 0.0), h(z1, 0.0)))
            };
            spec(
                GenericModel,
                both(s(0.9, 0.4, 2.0), None, s(0.8, 0.3, 2.0)),
                vec![
                    crown(0.75, 0.0, 0.25),
                    crown(1.0, 0.25, 0.7),
                    crown(0.6, 0.7, 1.0),
                ],
            )
        }
        "planter" => {
            let mut p = walls(FW, FD, 0.04, (l(0.0), h(1.0, 0.0))).to_vec();
            p.push(bx(
                (l(0.04), w(1.0, -0.04)),
                (l(0.04), d(1.0, -0.04)),
                (l(0.0), h(1.0, -0.05)),
            ));
            p.push(bx(
                (l(0.08), w(1.0, -0.08)),
                (l(0.08), d(1.0, -0.08)),
                (h(1.0, -0.05), h(1.0, 0.25)),
            ));
            spec(
                GenericModel,
                both(s(1.0, 0.4, 2.5), s(0.4, 0.3, 0.8), s(0.45, 0.3, 0.8)),
                p,
            )
        }
        "parking_bay" | "parking_bay_accessible" => {
            let z = (l(0.0), l(0.005));
            let mut p = vec![
                bx((l(0.0), l(0.1)), FD, z),
                bx((w(1.0, -0.1), w(1.0, 0.0)), FD, z),
                bx((l(0.1), w(1.0, -0.1)), (d(1.0, -0.1), d(1.0, 0.0)), z),
            ];
            let accessible = key == "parking_bay_accessible";
            if accessible {
                p.push(bx((w(1.0, -1.2), w(1.0, -1.1)), (l(0.0), d(1.0, -0.1)), z));
            }
            let width = if accessible {
                s(3.6, 3.3, 4.2)
            } else {
                s(2.5, 2.3, 3.0)
            };
            spec(SpecialtyEquipment, both(width, s(5.0, 4.5, 6.0), None), p)
        }
        "bench" => {
            let mut p = vec![
                bx(
                    (l(0.08), l(0.16)),
                    (l(0.05), d(1.0, -0.05)),
                    (l(0.0), l(0.42)),
                ),
                bx(
                    (w(1.0, -0.16), w(1.0, -0.08)),
                    (l(0.05), d(1.0, -0.05)),
                    (l(0.0), l(0.42)),
                ),
            ];
            for i in 0..3 {
                let a = f64::from(i) * 0.28;
                p.push(bx(FW, (d(a, 0.0), d(a + 0.24, 0.0)), (l(0.42), l(0.46))));
            }
            for x in [(l(0.08), l(0.16)), (w(1.0, -0.16), w(1.0, -0.08))] {
                p.push(bx(
                    x,
                    (d(1.0, -0.09), d(1.0, -0.05)),
                    (l(0.46), h(1.0, -0.05)),
                ));
            }
            p.push(bx(
                FW,
                (d(1.0, -0.05), d(1.0, -0.01)),
                (h(1.0, -0.3), h(1.0, 0.0)),
            ));
            spec(
                Furniture,
                both(s(1.6, 1.0, 2.4), s(0.6, 0.5, 0.7), s(0.85, 0.75, 1.0)),
                p,
            )
        }
        "tower_crane" => spec(
            SpecialtyEquipment,
            both(s(60.0, 20.0, 110.0), s(5.0, 3.0, 9.0), s(35.0, 10.0, 120.0)),
            crane(),
        ),
        "site_office" | "site_store" => {
            let mut p = vec![bx(FW, FD, FH)];
            let front = (l(-0.03), l(0.0));
            if key == "site_office" {
                p.push(bx((l(0.5), l(1.4)), front, (l(0.15), l(2.15))).of(DOORS));
                let glass = (w(0.5, 0.0), w(1.0, -0.6));
                p.push(bx(glass, front, (l(1.0), l(2.1))).of(GLASS));
            } else {
                for x in [(l(0.1), w(0.5, -0.02)), (w(0.5, 0.02), w(1.0, -0.1))] {
                    p.push(bx(x, front, (l(0.15), h(1.0, -0.15))).of(DOORS));
                }
            }
            spec(
                SpecialtyEquipment,
                both(s(6.06, 2.0, 12.2), s(2.44, 2.0, 3.0), s(2.59, 2.3, 3.0)),
                p,
            )
        }
        // The post at its near end, and the leaf as a frame with bars beside it.
        "gate_leaf" => {
            let mut p = vec![
                bx((l(0.0), l(0.1)), FD, FH),
                bx(
                    (l(0.12), w(1.0, 0.0)),
                    (l(0.03), l(0.07)),
                    (l(0.05), l(0.1)),
                ),
                bx(
                    (l(0.12), w(1.0, 0.0)),
                    (l(0.03), l(0.07)),
                    (h(1.0, -0.1), h(1.0, -0.05)),
                ),
            ];
            let upright = |x: (C, C)| bx(x, (l(0.03), l(0.07)), (l(0.1), h(1.0, -0.1)));
            p.push(upright((l(0.12), l(0.17))));
            p.push(upright((w(1.0, -0.05), w(1.0, 0.0))));
            p.extend([0.22, 0.34, 0.46, 0.58, 0.7, 0.82].map(|k| {
                bx(
                    (w(k, 0.03), w(k, 0.05)),
                    (l(0.04), l(0.06)),
                    (l(0.1), h(1.0, -0.1)),
                )
            }));
            spec(
                SpecialtyEquipment,
                both(s(1.0, 0.7, 12.0), s(0.1, 0.1, 0.1), s(1.5, 0.5, 4.0)),
                p,
            )
        }
        "bollard" => spec(
            SpecialtyEquipment,
            both(s(0.15, 0.08, 0.4), None, s(0.9, 0.5, 1.2)),
            vec![
                disc(FW, FW, (l(0.0), h(1.0, -0.05))),
                disc(
                    (w(0.15, 0.0), w(0.85, 0.0)),
                    (w(0.15, 0.0), w(0.85, 0.0)),
                    (h(1.0, -0.05), h(1.0, 0.0)),
                ),
            ],
        ),
        "car" => {
            let mut p = wheels(0.32, 0.22, 0.85);
            p.push(bx(
                (l(0.05), w(1.0, -0.05)),
                (l(1.2), d(1.0, -1.2)),
                (l(0.25), l(0.65)),
            ));
            p.push(bx((l(0.02), w(1.0, -0.02)), FD, (l(0.65), h(0.6, 0.0))));
            p.push(bx(
                (l(0.12), w(1.0, -0.12)),
                (d(0.22, 0.0), d(0.72, 0.0)),
                (h(0.6, 0.0), h(1.0, 0.0)),
            ));
            spec(
                GenericModel,
                both(s(1.8, 1.6, 2.0), s(4.5, 3.6, 5.2), s(1.5, 1.35, 1.9)),
                p,
            )
        }
        "van" => {
            let mut p = wheels(0.34, 0.24, 1.0);
            p.push(bx(
                (l(0.05), w(1.0, -0.05)),
                (l(1.4), d(1.0, -1.4)),
                (l(0.3), l(0.7)),
            ));
            p.push(bx(
                (l(0.02), w(1.0, -0.02)),
                (l(0.0), d(0.8, 0.0)),
                (l(0.7), h(1.0, 0.0)),
            ));
            p.push(bx(
                (l(0.02), w(1.0, -0.02)),
                (d(0.8, 0.0), d(1.0, 0.0)),
                (l(0.7), h(0.6, 0.0)),
            ));
            spec(
                GenericModel,
                both(s(2.0, 1.8, 2.2), s(5.2, 4.5, 6.5), s(2.2, 1.9, 2.8)),
                p,
            )
        }
        "bicycle" => {
            let c = w(0.5, 0.0);
            let wheel = |y: (C, C)| Part {
                axis: Axis::X,
                ..disc(about(c, 0.02), y, (l(0.0), l(0.66)))
            };
            spec(
                GenericModel,
                both(s(0.6, 0.45, 0.75), s(1.75, 1.5, 1.95), s(1.05, 0.9, 1.2)),
                vec![
                    wheel((l(0.0), l(0.66))),
                    wheel((d(1.0, -0.66), d(1.0, 0.0))),
                    bx(about(c, 0.02), (l(0.33), d(1.0, -0.33)), (l(0.66), l(0.7))),
                    bx(
                        about(c, 0.02),
                        (d(0.38, 0.0), d(0.38, 0.04)),
                        (l(0.7), h(0.85, 0.0)),
                    ),
                    bx(
                        about(c, 0.06),
                        (d(0.3, 0.0), d(0.45, 0.0)),
                        (h(0.85, 0.0), h(0.9, 0.0)),
                    ),
                    bx(
                        about(c, 0.02),
                        (d(1.0, -0.37), d(1.0, -0.33)),
                        (l(0.7), h(1.0, -0.03)),
                    ),
                    bx(
                        FW,
                        (d(1.0, -0.37), d(1.0, -0.33)),
                        (h(1.0, -0.03), h(1.0, 0.0)),
                    ),
                ],
            )
        }
        _ => return None,
    };
    Some(out)
}

/// The formula text of a coordinate that depends on a parameter.
fn formula_text(c: C) -> String {
    let name = PARAMS[c.p].0;
    let mut out = if (c.k - 1.0).abs() < 1e-12 {
        name.to_owned()
    } else {
        format!("{name} * {}", number(c.k))
    };
    if c.off.abs() >= 1e-9 {
        out.push_str(if c.off < 0.0 { " - " } else { " + " });
        out.push_str(&number(c.off.abs()));
    }
    out
}

/// A number without binary noise, to a micrometer.
fn number(v: f64) -> String {
    let text = format!("{v:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn stored(c: C) -> Result<Stored> {
    Ok(if c.k == 0.0 {
        Stored::Literal(Evaluated::Number(c.off))
    } else {
        Stored::Formula(Formula::new(&formula_text(c), Unit::by_symbol("m").ok())?)
    })
}

/// The planes of a definition, one for each distinct coordinate along each axis.
#[derive(Default)]
struct Planes {
    list: Vec<PlaneDef>,
    keys: BTreeMap<(u32, String), String>,
}

impl Planes {
    fn key(&mut self, axis: Axis, c: C) -> Result<String> {
        if c.k == 0.0 && c.off.abs() < 1e-9 {
            return Ok(origin_key(axis).to_owned());
        }
        let text = if c.k == 0.0 {
            number(c.off)
        } else {
            formula_text(c)
        };
        let at = (axis.code(), text);
        if let Some(key) = self.keys.get(&at) {
            return Ok(key.clone());
        }
        let key = format!("p{:03}", self.list.len());
        self.list.push(PlaneDef {
            key: key.clone(),
            name: key.clone(),
            axis,
            offset: stored(c)?,
            role: PlaneRole::None,
            strong: true,
        });
        self.keys.insert(at, key.clone());
        Ok(key)
    }
}

fn length_name(at: usize, turkish: bool) -> &'static str {
    if turkish { PARAMS[at].1 } else { PARAMS[at].0 }
}

/// The planes, profiles and forms of the parts.
fn shapes(parts: &[Part], turkish: bool) -> Result<(Vec<PlaneDef>, Vec<ProfileDef>, Vec<FormDef>)> {
    let mut planes = Planes::default();
    let mut profiles = Vec::new();
    let mut forms = Vec::new();
    for (n, part) in parts.iter().enumerate() {
        let span = |axis: Axis| match axis {
            Axis::X => part.x,
            Axis::Y => part.y,
            Axis::Z => part.z,
        };
        let (u, v) = part.axis.plane_axes();
        let (us, vs) = (span(u), span(v));
        let bulge = part
            .round
            .then(|| Stored::Literal(Evaluated::Number(std::f64::consts::FRAC_PI_8.tan())));
        // Counter-clockwise: the corners of a box, or the four quarter points of a circle.
        let points = if part.round {
            let (mu, mv) = (C::mid(us.0, us.1), C::mid(vs.0, vs.1));
            [(mu, vs.0), (us.1, mv), (mu, vs.1), (us.0, mv)]
        } else {
            [(us.0, vs.0), (us.1, vs.0), (us.1, vs.1), (us.0, vs.1)]
        };
        let mut vertices = Vec::new();
        for (a, b) in points {
            vertices.push(Vertex {
                u: Some(planes.key(u, a)?),
                du: None,
                v: Some(planes.key(v, b)?),
                dv: None,
                bulge: bulge.clone(),
                radius: None,
            });
        }
        let profile = format!("o{n:03}");
        profiles.push(ProfileDef {
            key: profile.clone(),
            axis: part.axis,
            open: false,
            vertices,
        });
        let along = span(part.axis);
        forms.push(FormDef {
            key: format!("f{n:03}"),
            kind: if part.cut {
                FormKind::Void
            } else {
                FormKind::Solid
            },
            profile,
            from: planes.key(part.axis, along.0)?,
            to: Some(planes.key(part.axis, along.1)?),
            depth: None,
            material: if turkish { part.slot.1 } else { part.slot.0 }.to_owned(),
            subcategory: String::new(),
            visibility: Visibility::default(),
            cut_host: part.cut,
            taper: None,
            turned: false,
            path: None,
        });
    }
    Ok((planes.list, profiles, forms))
}

/// The parameters of [`ratings`].
fn rating_parameters(key: &str, turkish: bool) -> Vec<ParamDef> {
    ratings(key)
        .iter()
        .enumerate()
        .map(|(at, (param, en, tr, value))| ParamDef {
            id: stable_id(key, param),
            key: (*param).to_owned(),
            name: if turkish { *tr } else { *en }.to_owned(),
            data: DataType::Number,
            scope: Scope::Instance,
            role: Role::Driving,
            group: if turkish { "Tesisat" } else { "Services" }.to_owned(),
            order: i64::try_from(at + 3).unwrap_or(0),
            default: Some(Stored::Literal(Evaluated::Number(*value))),
            minimum: Some(0.0),
            maximum: Some(1.0e6),
            allowed: Vec::new(),
        })
        .collect()
}

/// The [`joints`] as connectors of a definition.
fn connector_defs(key: &str) -> Result<Vec<ConnectorDef>> {
    joints(key)
        .into_iter()
        .enumerate()
        .map(|(at, (domain, flow, direction, [x, y, z], size, class))| {
            Ok(ConnectorDef {
                key: format!("c{at}"),
                domain: domain.to_owned(),
                flow: flow.to_owned(),
                direction: direction.to_owned(),
                at: [stored(x)?, stored(y)?, stored(z)?],
                // An accessory of a run has the size of the run.
                size: if devices::is_in_line(key) {
                    stored(d(1.0, 0.0))?
                } else {
                    Stored::Literal(Evaluated::Number(size))
                },
                class: class.to_owned(),
            })
        })
        .collect()
}

/// The definition of the family `key`, named in Turkish or in English; `None` for an unknown key.
///
/// # Errors
/// A formula of the table that does not parse (the library's test evaluates every family).
#[allow(clippy::too_many_lines, reason = "one step after the other")]
pub fn definition(key: &str, turkish: bool) -> Result<Option<Definition>> {
    if key == solar::KEY {
        return solar::definition(turkish).map(Some);
    }
    let (Some((_, group, en, tr)), Some(spec)) = (
        FAMILIES.into_iter().find(|f| f.0 == key),
        of(key)
            .or_else(|| services_of(key))
            .or_else(|| devices::of(key)),
    ) else {
        return Ok(None);
    };
    let hosted = matches!(group, "door" | "window");
    let proxy = matches!(group, "planting" | "vehicle" | "building_site")
        || matches!(
            key,
            "parking_bay" | "parking_bay_accessible" | "bollard" | "gate_leaf"
        );
    let header = Header {
        id: family_id(key),
        version: VERSION,
        name: if turkish { tr } else { en }.to_owned(),
        category: spec.category,
        hosting: if hosted { Hosting::Wall } else { Hosting::None },
        flags: BTreeSet::new(),
        ifc_entity: if proxy {
            "IfcBuildingElementProxy".to_owned()
        } else {
            devices::ifc(key).0.to_owned()
        },
        ifc_type: devices::ifc(key).1.to_owned(),
        functions: (1, 0),
        source: "ArchBuilder starter".to_owned(),
        license: "Apache-2.0".to_owned(),
    };
    let mut parameters = Vec::new();
    for (at, size) in spec.sizes.iter().enumerate() {
        let Some((default, minimum, maximum)) = *size else {
            continue;
        };
        parameters.push(ParamDef {
            id: stable_id(key, PARAMS[at].0),
            key: PARAMS[at].0.to_owned(),
            name: length_name(at, turkish).to_owned(),
            data: DataType::Length,
            scope: if devices::is_sized_by_piece(key) {
                Scope::Instance
            } else {
                Scope::Type
            },
            role: Role::Driving,
            group: if turkish { "Boyutlar" } else { "Dimensions" }.to_owned(),
            order: i64::try_from(at).unwrap_or(0),
            default: Some(Stored::Literal(Evaluated::Number(default))),
            minimum: Some(minimum),
            maximum: Some(maximum),
            allowed: Vec::new(),
        });
    }
    let first = [0, 1, 2].map(|i| spec.sizes[i].map_or(0.0, |s| s.0));
    let mut types = Vec::new();
    if devices::is_in_line(key) {
        // Its sizes come from the run it stands in.
        types.push(TypeDef {
            id: stable_id(key, "standard"),
            values: BTreeMap::new(),
            name: if turkish { "Standart" } else { "Standard" }.to_owned(),
        });
    }
    let sized = (!devices::is_in_line(key)).then_some(&first);
    for sizes in sized.into_iter().chain(spec.types) {
        let used: Vec<usize> = (0..3).filter(|i| spec.sizes[*i].is_some()).collect();
        let name = used
            .iter()
            .map(|i| format!("{:04.0}", sizes[*i] * 1000.0))
            .collect::<Vec<_>>()
            .join("x");
        types.push(TypeDef {
            id: stable_id(key, &name),
            values: used
                .iter()
                .map(|i| {
                    (
                        PARAMS[*i].0.to_owned(),
                        Stored::Literal(Evaluated::Number(sizes[*i])),
                    )
                })
                .collect(),
            name,
        });
    }
    parameters.extend(rating_parameters(key, turkish));
    let connectors = connector_defs(key)?;
    let (planes, profiles, forms) = shapes(&spec.parts, turkish)?;
    Ok(Some(Definition {
        header,
        parameters,
        types,
        planes,
        profiles,
        forms,
        symbols: Vec::new(),
        tables: Vec::new(),
        arrays: Vec::new(),
        nested: Vec::new(),
        connectors,
        tests: Vec::new(),
    }))
}

/// The published family `key`, ready to load; `None` for an unknown key.
///
/// # Errors
/// The errors of [`definition`] and of publishing it.
pub fn published(key: &str, turkish: bool) -> Result<Option<Published>> {
    definition(key, turkish)?
        .map(|d| package::publish(&d, None, VERSION))
        .transpose()
}
