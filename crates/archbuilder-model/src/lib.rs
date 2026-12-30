//! The ArchBuilder document model, headless: the object types of the spatial structure
//! ([`types`]) with their validation rules ([`validate`]), readers over a snapshot
//! ([`spatial`]), the project length unit ([`units`]), the wall with its derived solid
//! ([`wall`]) and the doors and windows a wall hosts ([`insert`]).
//!
//! The structure follows the domain model document: a project contains a site, the site
//! contains buildings, a building contains storeys, and the levels of a building are datums that
//! storeys refer to. Records store authored data only, lengths in meters.
//!
//! No function in this crate panics.

/// An enumeration stored as a code in a record: its variants, names, codes and reader.
macro_rules! coded {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $code:literal, $text:literal;)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
        }

        impl $name {
            /// Every variant, in code order.
            pub const ALL: [Self; coded!(@count $($variant)+)] = [$(Self::$variant),+];

            /// The name of the variant in the record.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $( Self::$variant => $text, )+ }
            }

            /// The code stored in the record.
            #[must_use]
            pub const fn code(self) -> u32 {
                match self { $( Self::$variant => $code, )+ }
            }

            /// The variant of a stored code; the default for a code that names none.
            #[must_use]
            pub fn from_code(code: u32) -> Self {
                Self::ALL.into_iter().find(|v| v.code() == code).unwrap_or_default()
            }

            /// The variant of a stored value.
            #[allow(dead_code, reason = "not every coded enum is read from a field")]
            pub fn of_field(values: &[Option<::arc_doc::Value>], at: usize) -> Self {
                match values.get(at) {
                    Some(Some(::arc_doc::Value::Enum(code))) => Self::from_code(*code),
                    _ => Self::default(),
                }
            }
        }
    };
    (@count) => { 0 };
    (@count $head:ident $($tail:ident)*) => { 1 + coded!(@count $($tail)*) };
}

pub mod acoustics;
pub mod analytical;
pub mod annotation;
pub mod arcade;
pub mod area;
pub mod bend;
pub mod bilingual;
pub mod bodies;
pub mod building_code;
pub mod cable;
pub mod cad_layers;
pub mod casework;
pub mod ceiling;
pub mod circuit;
pub mod classification;
pub mod cleanup;
pub mod climate;
pub mod clt;
pub mod code_needs;
pub mod color_scheme;
pub mod column_details;
pub mod compare;
pub mod connect;
pub mod connection;
pub mod contact;
pub mod coordinates;
pub mod coordination;
pub mod corner;
pub mod crop;
pub mod curtain;
pub mod datum;
pub mod design_option;
pub mod detail_library;
pub mod detail_part;
pub mod detail_set;
pub mod detail_shape;
pub mod dormer;
pub mod drain_section;
pub mod drainage;
pub mod drawing;
pub mod egress;
pub mod electric;
pub mod element_type;
pub mod elevator;
pub mod elevator_traffic;
pub mod envelope;
pub mod error;
pub mod escape_lighting;
pub mod explode;
pub mod expr;
pub mod fabrication;
pub mod face_pick;
pub mod face_region;
pub mod family;
pub mod figures;
pub mod filter_rule;
pub mod finish;
pub mod fire_water;
pub mod fitting;
pub mod floor;
pub mod floor_edge;
pub mod floor_heating;
pub mod foreign;
pub mod formwork;
pub mod foundation;
pub mod frame;
pub mod frame_diagram;
pub mod framing;
pub mod garage_air;
pub mod gas;
pub mod geo;
pub mod grading;
pub mod graph;
pub mod graphics;
pub mod ground_map;
pub mod group;
pub mod hand;
pub mod hanger;
pub mod hardware;
pub mod headroom;
pub mod health;
pub mod hold;
pub mod hourly;
pub mod in_place;
pub mod insert;
pub mod insulation;
pub mod isometric;
pub mod join;
pub mod key_table;
pub mod keynote;
pub mod kitchen;
pub mod land_shares;
pub mod landscape;
pub mod lateral;
pub mod layered;
pub mod leaves;
pub mod lightning;
pub mod linework;
pub mod link;
pub mod loads;
pub mod low_voltage;
mod made;
pub mod maintenance;
pub mod masonry;
pub mod mass;
pub mod massing;
pub mod material;
pub mod materials;
pub mod mep_calc;
pub mod model_view;
pub mod names;
pub mod network;
mod occluded;
pub mod opening;
pub mod outlet;
pub mod panels;
pub mod parameter;
pub mod payment;
pub mod penetrations;
pub mod performance;
pub mod phase;
pub mod photo_match;
pub mod photometry;
pub mod pick;
pub mod plan;
pub mod plan_range;
pub mod plant_room;
pub mod precast;
pub mod pressure;
pub mod price_analysis;
pub mod price_list;
pub mod profile;
pub mod programme;
pub mod protection;
pub mod publish_setup;
pub mod quantity;
pub mod radiators;
pub mod railing;
pub mod ramp;
pub mod rebar;
pub mod rebar_check;
pub mod rebar_proof;
pub mod recognize;
pub mod register;
pub mod requirement;
pub mod revision;
pub mod riser;
pub mod road;
pub mod road_profile;
pub mod roof;
pub mod roof_edge;
pub mod roof_extrusion;
pub mod room;
pub mod room_labels;
pub mod room_layout;
pub mod room_survey;
pub mod run;
pub mod sash;
pub mod scan_build;
pub mod schedule;
mod schedule_docs;
pub mod seating;
pub mod section_datums;
pub mod selection;
pub mod separation;
pub mod shading;
pub mod shape;
pub mod sheet;
pub mod sheet_layout;
pub mod site_drain;
pub mod site_region;
pub mod site_works;
pub mod sizing;
pub mod sketch;
pub mod skin;
pub mod solar;
pub mod spatial;
pub mod stair;
pub mod stair_check;
pub mod stair_frame;
mod stair_winding;
pub mod steel;
pub mod structural;
pub mod sun;
pub mod sunshine;
pub mod surround;
pub mod switching;
pub mod tag_layout;
pub mod targets;
pub mod terrain;
pub mod texture;
pub mod thermal_bridge;
mod tidy;
pub mod tiling;
pub mod timber;
pub mod time;
pub mod title_block;
pub mod topo;
pub mod transform;
pub mod travel;
pub mod types;
pub mod underlay;
pub mod units;
pub mod validate;
pub mod variable;
pub mod vehicle;
pub mod ventilation;
pub mod view;
pub mod view_look;
pub mod view_settings;
pub mod walk;
pub mod wall;
pub mod wall_shape;
pub mod weather;
pub mod work_item;

use arc_base::Result;
use arc_doc::TypeRegistry;

/// The names of the objects a new project starts with, in the interface language of the person
/// who creates it. They are document content, written once by the new-project command and edited
/// by the user afterwards, not interface text, so they are stored as created.
pub mod defaults {
    /// The project (English).
    pub const PROJECT: &str = "Untitled Project";
    /// The site (English).
    pub const SITE: &str = "Site";
    /// The building (English).
    pub const BUILDING: &str = "Building";
    /// The storeys a new project starts with, from the ground up (English).
    pub const STOREYS: [&str; 3] = ["Ground Floor", "Floor 1", "Floor 2"];
    /// The distance between the storeys of a new project and the default distance of a storey
    /// added above the highest one, in meters.
    pub const STOREY_HEIGHT: f64 = 3.0;

    /// The names of a new project in one language.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Names {
        /// The project.
        pub project: &'static str,
        /// The site.
        pub site: &'static str,
        /// The building.
        pub building: &'static str,
        /// The storeys, from the ground up.
        pub storeys: [&'static str; 3],
    }

    const ENGLISH: Names = Names {
        project: PROJECT,
        site: SITE,
        building: BUILDING,
        storeys: STOREYS,
    };

    const TURKISH: Names = Names {
        project: "Adsız Proje",
        site: "Arsa",
        building: "Bina",
        storeys: ["Zemin Kat", "1. Kat", "2. Kat"],
    };

    pub(crate) fn turkish(language: &str) -> bool {
        language
            .get(..2)
            .is_some_and(|l| l.eq_ignore_ascii_case("tr"))
    }

    /// The names of a new project for the language tag `language` (`tr`, `tr-TR`, `en`, ...);
    /// English for any other language and for none.
    #[must_use]
    pub fn names(language: &str) -> Names {
        if turkish(language) { TURKISH } else { ENGLISH }
    }

    /// The names of the two phases a project starts its phasing with: existing work and new
    /// construction.
    #[must_use]
    pub fn phases(language: &str) -> [&'static str; 2] {
        if turkish(language) {
            ["Mevcut", "Yeni Yapım"]
        } else {
            ["Existing", "New Construction"]
        }
    }

    /// The name of the phase numbered `n` in `language`: `Phase 3`, `Faz 3`.
    #[must_use]
    pub fn phase(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Faz {n}")
        } else {
            format!("Phase {n}")
        }
    }

    /// The name of the site element of type `key` numbered `n` in `language`: `Terrain 1`,
    /// `Pad 2`, `Parsel Sınırı 1`.
    #[must_use]
    pub fn site(language: &str, key: &str, n: usize) -> String {
        let tr = turkish(language);
        let word = match key {
            crate::types::TERRAIN if tr => "Arazi",
            crate::types::TERRAIN => "Terrain",
            crate::types::PAD if tr => "Platform",
            crate::types::PAD => "Pad",
            crate::types::SITE_REGION if tr => "Zemin Bölgesi",
            crate::types::SITE_REGION => "Site Region",
            _ if tr => "Parsel Sınırı",
            _ => "Property Line",
        };
        format!("{word} {n}")
    }

    /// The name of the parking row numbered `n` in `language`: `Parking 1`, `Otopark 1`.
    #[must_use]
    pub fn parking(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Otopark {n}")
        } else {
            format!("Parking {n}")
        }
    }

    /// The name of the road numbered `n` in `language`: `Road 1`, `Yol 1`.
    #[must_use]
    pub fn road(language: &str, n: usize) -> String {
        format!("{} {n}", if turkish(language) { "Yol" } else { "Road" })
    }

    /// The name of the excavation numbered `n` in `language`: `Excavation 1`, `Kazı 1`.
    #[must_use]
    pub fn excavation(language: &str, n: usize) -> String {
        let word = if turkish(language) {
            "Kazı"
        } else {
            "Excavation"
        };
        format!("{word} {n}")
    }

    /// The name of the 3D view numbered `n` in `language`: `3D View 2`, `3B Görünüm 2`.
    #[must_use]
    pub fn view_3d(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("3B Görünüm {n}")
        } else {
            format!("3D View {n}")
        }
    }

    /// The name of a callout or dependent view of the view `of`, numbered `n`.
    #[must_use]
    pub fn part_view(language: &str, of: &str, dependent: bool, n: usize) -> String {
        match (turkish(language), dependent) {
            (true, false) => format!("{of} Detayı {n}"),
            (true, true) => format!("{of} Bağlı {n}"),
            (false, false) => format!("{of} Callout {n}"),
            (false, true) => format!("{of} Dependent {n}"),
        }
    }

    /// The name of the drafting view numbered `n`.
    #[must_use]
    pub fn drafting(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Detay Çizimi {n}")
        } else {
            format!("Drafting {n}")
        }
    }

    /// The heading of the keynotes on a sheet.
    #[must_use]
    pub fn keynotes(language: &str) -> &'static str {
        if turkish(language) {
            "Anahtar notlar"
        } else {
            "Keynotes"
        }
    }

    /// The name of the `n`th drawing of the view `name` without the model.
    #[must_use]
    pub fn detached(language: &str, name: &str, n: usize) -> String {
        let word = if turkish(language) {
            "bağımsız"
        } else {
            "detached"
        };
        if n == 1 {
            format!("{name} ({word})")
        } else {
            format!("{name} ({word} {n})")
        }
    }

    /// The name of the interior elevation of `room` looking to `side` (0 north, then clockwise).
    #[must_use]
    pub fn interior_elevation(language: &str, room: &str, side: usize) -> String {
        let sides = if turkish(language) {
            ["Kuzey", "Doğu", "Güney", "Batı"]
        } else {
            ["North", "East", "South", "West"]
        };
        format!("{room} {}", sides[side % 4])
    }

    /// The name of the walkthrough numbered `n` in `language`: `Walkthrough 2`, `Yürüyüş 2`.
    #[must_use]
    pub fn walkthrough(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Yürüyüş {n}")
        } else {
            format!("Walkthrough {n}")
        }
    }

    /// The text of a new matchline in `language`.
    #[must_use]
    pub fn matchline(language: &str) -> &'static str {
        if turkish(language) {
            "Eşleşme çizgisi"
        } else {
            "Matchline"
        }
    }

    /// The name of the selection set numbered `n` that is drawn for the shop: `Assembly 2`,
    /// `Montaj 2`.
    #[must_use]
    pub fn assembly(language: &str, n: usize) -> String {
        let word = if turkish(language) {
            "Montaj"
        } else {
            "Assembly"
        };
        format!("{word} {n}")
    }

    /// The name of the set numbered `n` of runs that are made in the shop.
    #[must_use]
    pub fn fabrication(language: &str, n: usize) -> String {
        let word = if turkish(language) {
            "İmalat"
        } else {
            "Fabrication"
        };
        format!("{word} {n}")
    }

    /// The name of the sheet with the isometric of the system called `system`.
    #[must_use]
    pub fn isometric(language: &str, system: &str) -> String {
        if turkish(language) {
            format!("İzometri: {system}")
        } else {
            format!("Isometric: {system}")
        }
    }

    /// The name of the sheet with the construction programme.
    #[must_use]
    pub fn programme(language: &str) -> &'static str {
        if turkish(language) {
            "İş Programı"
        } else {
            "Construction Programme"
        }
    }

    /// The name of the sheet of the door hardware.
    #[must_use]
    pub fn hardware(language: &str) -> &'static str {
        if turkish(language) {
            "Kapı Donanımı"
        } else {
            "Door Hardware"
        }
    }

    /// The name of the sheet of the riser diagram.
    #[must_use]
    pub fn risers(language: &str) -> &'static str {
        if turkish(language) {
            "Kolon Şeması"
        } else {
            "Riser Diagram"
        }
    }

    /// The name of the plan of a shadow study at a day and time; from `n` = 2 on with the number.
    #[must_use]
    pub fn shadow_view(
        language: &str,
        (_, month, day): (i32, u32, u32),
        (hour, minute): (u32, u32),
        n: usize,
    ) -> String {
        let name = if turkish(language) {
            format!("Gölge {day:02}.{month:02} {hour:02}.{minute:02}")
        } else {
            format!("Shadows {month:02}-{day:02} {hour:02}:{minute:02}")
        };
        if n < 2 { name } else { format!("{name} ({n})") }
    }

    /// The name and the number of the `n`th sheet of a shadow study.
    #[must_use]
    pub fn shadow_sheet(language: &str, n: usize) -> (&'static str, String) {
        if turkish(language) {
            ("Gölge Etüdü", format!("GE-{n:02}"))
        } else {
            ("Shadow Study", format!("SH-{n:02}"))
        }
    }

    /// The number of the `n`th sheet of such drawings: `AS-01`, `MA-01`.
    #[must_use]
    pub fn assembly_sheet(language: &str, n: usize) -> String {
        let prefix = if turkish(language) { "MA" } else { "AS" };
        format!("{prefix}-{n:02}")
    }

    /// The name of the view or list `kind` (`plan`, `elevation`, `section`, `3d`, `parts`,
    /// `cuts`, `blanks`) of the set `name`: `Assembly 1 Section`; from `n` = 2 on with the number.
    #[must_use]
    pub fn assembly_view(language: &str, name: &str, kind: &str, n: usize) -> String {
        let word = match (kind, turkish(language)) {
            ("plan", _) => "Plan",
            ("elevation", true) => "Görünüş",
            ("elevation", false) => "Elevation",
            ("section", true) => "Kesit",
            ("section", false) => "Section",
            ("room", true) => "Mahal",
            ("room", false) => "Room",
            ("finishes", true) => "Bitişler",
            ("finishes", false) => "Finishes",
            ("equipment", true) => "Donanım",
            ("equipment", false) => "Equipment",
            ("parts", true) => "Parça Listesi",
            ("parts", false) => "Parts List",
            ("cuts", true) => "Kesim Listesi",
            ("cuts", false) => "Cut List",
            ("blanks", true) => "Kanal Açınımları",
            ("blanks", false) => "Flat Patterns",
            _ => "3D",
        };
        if n < 2 {
            format!("{name} {word}")
        } else {
            format!("{name} {word} {n}")
        }
    }

    /// The name of the section numbered `n` in `language`: `Section 2`, `Kesit 2`.
    #[must_use]
    pub fn section(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Kesit {n}")
        } else {
            format!("Section {n}")
        }
    }

    /// The name of the elevation of a building's `side` in `language`: `North Elevation`,
    /// `Kuzey Cephesi`.
    #[must_use]
    pub fn elevation(language: &str, side: crate::model_view::Side) -> String {
        use crate::model_view::Side;
        let tr = turkish(language);
        match (side, tr) {
            (Side::North, false) => "North Elevation",
            (Side::East, false) => "East Elevation",
            (Side::South, false) => "South Elevation",
            (Side::West, false) => "West Elevation",
            (Side::North, true) => "Kuzey Cephesi",
            (Side::East, true) => "Doğu Cephesi",
            (Side::South, true) => "Güney Cephesi",
            (Side::West, true) => "Batı Cephesi",
        }
        .to_owned()
    }

    /// The name of the group definition or instance numbered `n` in `language`: `Group 2`,
    /// `Grup 2`.
    #[must_use]
    pub fn group(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Grup {n}")
        } else {
            format!("Group {n}")
        }
    }

    /// The name of the wall numbered `n` on a storey in `language`: `Wall 3`, `Duvar 3`.
    #[must_use]
    pub fn wall(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Duvar {n}")
        } else {
            format!("Wall {n}")
        }
    }

    /// The name of the door or window numbered `n` in `language`: `Door 3`, `Kapı 3`.
    #[must_use]
    pub fn insert(language: &str, window: bool, n: usize) -> String {
        match (turkish(language), window) {
            (true, false) => format!("Kapı {n}"),
            (true, true) => format!("Pencere {n}"),
            (false, false) => format!("Door {n}"),
            (false, true) => format!("Window {n}"),
        }
    }

    /// The name of the floor slab numbered `n` on a storey in `language`: `Slab 3`, `Döşeme 3`.
    #[must_use]
    pub fn slab(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Döşeme {n}")
        } else {
            format!("Slab {n}")
        }
    }

    /// The name of the stair numbered `n` on a storey in `language`: `Stair 3`, `Merdiven 3`.
    #[must_use]
    pub fn stair(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Merdiven {n}")
        } else {
            format!("Stair {n}")
        }
    }

    /// The name of the railing numbered `n` on a storey in `language`: `Railing 3`, `Korkuluk 3`.
    #[must_use]
    pub fn railing(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Korkuluk {n}")
        } else {
            format!("Railing {n}")
        }
    }

    /// The name of the ramp numbered `n` on a storey in `language`: `Ramp 3`, `Rampa 3`.
    #[must_use]
    pub fn ramp(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Rampa {n}")
        } else {
            format!("Ramp {n}")
        }
    }

    /// The name of the default railing type in `language`.
    #[must_use]
    pub fn railing_type(language: &str) -> &'static str {
        if turkish(language) {
            "Korkuluk 900"
        } else {
            "Railing 900"
        }
    }

    /// The name of the type of ramps for vehicles in `language`.
    #[must_use]
    pub fn vehicle_ramp_type(language: &str) -> &'static str {
        if turkish(language) {
            "Araç rampası"
        } else {
            "Vehicle ramp"
        }
    }

    /// The name of the default ramp type in `language`.
    #[must_use]
    pub fn ramp_type(language: &str) -> &'static str {
        if turkish(language) {
            "Rampa 1:12"
        } else {
            "Ramp 1:12"
        }
    }

    /// The name of the roof numbered `n` on a storey in `language`: `Roof 3`, `Çatı 3`.
    #[must_use]
    pub fn roof(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Çatı {n}")
        } else {
            format!("Roof {n}")
        }
    }

    /// The name of the ceiling numbered `n` on a storey in `language`: `Ceiling 3`, `Tavan 3`.
    #[must_use]
    pub fn ceiling(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Tavan {n}")
        } else {
            format!("Ceiling {n}")
        }
    }

    /// The name of the reference plane numbered `n` in `language`: `Reference plane 3`,
    /// `Referans düzlemi 3`.
    #[must_use]
    pub fn reference_plane(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Referans düzlemi {n}")
        } else {
            format!("Reference plane {n}")
        }
    }

    /// The name of the work plane numbered `n` in `language`: `Work plane 3`, `Çalışma düzlemi 3`.
    #[must_use]
    pub fn work_plane(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Çalışma düzlemi {n}")
        } else {
            format!("Work plane {n}")
        }
    }

    /// The name of the wall opening numbered `n` in `language`: `Opening 3`, `Boşluk 3`.
    #[must_use]
    pub fn wall_opening(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Boşluk {n}")
        } else {
            format!("Opening {n}")
        }
    }

    /// The name of the shaft numbered `n` in `language`: `Shaft 3`, `Şaft 3`.
    #[must_use]
    pub fn shaft(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Şaft {n}")
        } else {
            format!("Shaft {n}")
        }
    }

    /// The name of the vertical opening numbered `n` in `language`: `Cut 3`, `Kesik 3`.
    #[must_use]
    pub fn vertical_opening(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Kesik {n}")
        } else {
            format!("Cut {n}")
        }
    }

    /// The name of the dormer opening numbered `n` in `language`: `Dormer 3`, `Çatı çıkması 3`.
    #[must_use]
    pub fn dormer_opening(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Çatı çıkması {n}")
        } else {
            format!("Dormer {n}")
        }
    }

    /// The name of the roof by extrusion numbered `n` in `language`: `Extruded roof 3`,
    /// `Ekstrüzyon çatı 3`.
    #[must_use]
    pub fn roof_extrusion(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Ekstrüzyon çatı {n}")
        } else {
            format!("Extruded roof {n}")
        }
    }

    /// The name of the separation line numbered `n` in `language`.
    #[must_use]
    pub fn separation(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Mahal ayırıcı {n}")
        } else {
            format!("Room separator {n}")
        }
    }

    /// The name of the area scheme made when there is none.
    #[must_use]
    pub fn area_scheme(language: &str) -> &'static str {
        if turkish(language) {
            "Brüt alan"
        } else {
            "Gross area"
        }
    }

    /// The name of the mass numbered `n`.
    #[must_use]
    pub fn mass(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Kütle {n}")
        } else {
            format!("Mass {n}")
        }
    }

    /// The name of the area numbered `n` in `language`: `Area 2`, `Alan 2`.
    #[must_use]
    pub fn area(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Alan {n}")
        } else {
            format!("Area {n}")
        }
    }

    /// The name of the elevator numbered `n` in `language`: `Elevator 2`, `Asansör 2`.
    #[must_use]
    pub fn elevator(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Asansör {n}")
        } else {
            format!("Elevator {n}")
        }
    }

    /// The name of the escalator or, without steps, the moving walk numbered `n` in `language`.
    #[must_use]
    pub fn conveyor(language: &str, steps: bool, n: usize) -> String {
        let word = match (turkish(language), steps) {
            (true, true) => "Yürüyen merdiven",
            (true, false) => "Yürüyen bant",
            (false, true) => "Escalator",
            (false, false) => "Moving walk",
        };
        format!("{word} {n}")
    }

    /// What a linked model has other than this one: a distance moved, another size, another name.
    #[must_use]
    pub fn link_change(
        language: &str,
        moved: f64,
        size: Option<[f64; 2]>,
        name: Option<&str>,
    ) -> String {
        let tr = turkish(language);
        let mut out = Vec::new();
        if moved.is_infinite() {
            out.push(
                if tr {
                    "Çizgisi değişti"
                } else {
                    "Its line has changed"
                }
                .to_owned(),
            );
        } else if moved > 0.0 {
            out.push(if tr {
                format!("{moved:.3} m kaydı")
            } else {
                format!("Moved by {moved:.3} m")
            });
        }
        if let Some([w, d]) = size {
            out.push(if tr {
                format!("Boyutu artık {w:.3} × {d:.3} m")
            } else {
                format!("Now {w:.3} × {d:.3} m")
            });
        }
        if let Some(name) = name {
            out.push(if tr {
                format!("Adı artık {name}")
            } else {
                format!("Now named {name}")
            });
        }
        out.join("; ")
    }

    /// What is said of an element that is gone from the linked model.
    #[must_use]
    pub fn link_gone(language: &str) -> &'static str {
        if turkish(language) {
            "Bağlı modelde artık yok"
        } else {
            "No longer in the linked model"
        }
    }

    /// What is said of an element that only the linked model has.
    #[must_use]
    pub fn link_new(language: &str) -> &'static str {
        if turkish(language) {
            "Bağlı modelde yeni"
        } else {
            "New in the linked model"
        }
    }

    /// The title of the issue the accessibility check makes of a finding.
    #[must_use]
    pub fn barrier(language: &str, barrier: crate::travel::Barrier) -> &'static str {
        use crate::travel::Barrier;
        match (turkish(language), barrier) {
            (true, Barrier::Door) => "Erişim: dar kapı",
            (true, Barrier::Way) => "Erişim: yeterli genişlikte yol yok",
            (true, Barrier::Turning) => "Erişim: dönüş dairesi sığmıyor",
            (true, Barrier::Slope) => "Erişim: dik rampa",
            (true, Barrier::Car) => "Erişim: küçük asansör kabini",
            (false, Barrier::Door) => "Access: narrow door",
            (false, Barrier::Way) => "Access: no way wide enough",
            (false, Barrier::Turning) => "Access: no room to turn",
            (false, Barrier::Slope) => "Access: steep ramp",
            (false, Barrier::Car) => "Access: small elevator car",
        }
    }

    /// The title of the issue the check of the building code makes of a finding.
    #[must_use]
    pub fn code_topic(language: &str, topic: crate::building_code::Topic) -> &'static str {
        use crate::building_code::Topic;
        let (en, tr) = match topic {
            Topic::Missing => ("Code: room missing", "Yönetmelik: eksik mahal"),
            Topic::Area => ("Code: small room", "Yönetmelik: küçük mahal"),
            Topic::Side => ("Code: narrow room", "Yönetmelik: dar mahal"),
            Topic::Height => ("Code: low room", "Yönetmelik: alçak mahal"),
            Topic::Hall => ("Code: narrow hall", "Yönetmelik: dar hol veya koridor"),
            Topic::Light => ("Code: no window", "Yönetmelik: penceresiz oda"),
            Topic::Window => ("Code: small windows", "Yönetmelik: küçük pencere"),
            Topic::StairWidth => ("Code: narrow stair", "Yönetmelik: dar merdiven"),
            Topic::Riser => ("Code: high steps", "Yönetmelik: yüksek basamak"),
            Topic::Tread => ("Code: short steps", "Yönetmelik: dar basamak"),
            Topic::Stride => ("Code: stride (2a+b)", "Yönetmelik: basamak formülü (2a+b)"),
            Topic::Headroom => ("Code: low headroom", "Yönetmelik: merdivende baş mesafesi"),
            Topic::Door => ("Code: narrow door", "Yönetmelik: dar kapı"),
            Topic::DoorHeight => ("Code: low door", "Yönetmelik: alçak kapı"),
            Topic::Entrance => ("Code: narrow entrance", "Yönetmelik: dar giriş kapısı"),
            Topic::Railing => ("Code: low railing", "Yönetmelik: alçak korkuluk"),
            Topic::Gap => (
                "Code: gaps in a railing",
                "Yönetmelik: korkulukta geniş aralık",
            ),
            Topic::Elevator => ("Code: elevator missing", "Yönetmelik: asansör gerekli"),
        };
        if turkish(language) { tr } else { en }
    }

    /// The kind of a room a dwelling misses, by its word in [`crate::building_code::Finding`].
    #[must_use]
    pub fn code_room(language: &str, kind: &str) -> Option<&'static str> {
        let (en, tr) = match kind {
            "living" => ("living room", "oturma odası"),
            "bedroom" => ("bedroom", "yatak odası"),
            "kitchen" => ("kitchen", "mutfak"),
            "bath" => ("bathroom", "banyo"),
            "wc" => ("toilet", "tuvalet"),
            _ => return None,
        };
        Some(if turkish(language) { tr } else { en })
    }

    /// The name of the column numbered `n` in `language`: `Column 2`, `Kolon 2`.
    #[must_use]
    pub fn column(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Kolon {n}")
        } else {
            format!("Column {n}")
        }
    }

    /// The name of the foundation numbered `n` in `language`: `Footing 2`, `Temel 2`.
    #[must_use]
    pub fn foundation(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Temel {n}")
        } else {
            format!("Footing {n}")
        }
    }

    /// The name of the beam system numbered `n` in `language`.
    #[must_use]
    pub fn beam_system(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Kiriş sistemi {n}")
        } else {
            format!("Beam system {n}")
        }
    }

    /// The name of the frame of the roof or wall `host` in `language`.
    #[must_use]
    pub fn frame(language: &str, host: &str) -> String {
        if turkish(language) {
            format!("{host} karkası")
        } else {
            format!("Frame of {host}")
        }
    }

    /// The name of the truss numbered `n` in `language`.
    #[must_use]
    pub fn truss(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Makas {n}")
        } else {
            format!("Truss {n}")
        }
    }

    /// The name of the reinforcement set numbered `n` in `language`.
    #[must_use]
    pub fn rebar(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Donatı {n}")
        } else {
            format!("Rebar {n}")
        }
    }

    /// The name of the connection numbered `n` in `language`.
    #[must_use]
    pub fn connection(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Birleşim {n}")
        } else {
            format!("Connection {n}")
        }
    }

    /// The name of the beam numbered `n` in `language`: `Beam 2`, `Kiriş 2`.
    #[must_use]
    pub fn beam(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Kiriş {n}")
        } else {
            format!("Beam {n}")
        }
    }

    /// The name of the run of `domain` numbered `n` in `language`: `Duct 2`, `Boru 2`.
    #[must_use]
    pub fn run(language: &str, domain: crate::run::Domain, n: usize) -> String {
        use crate::run::Domain as D;
        let word = match (domain, turkish(language)) {
            (D::Duct, false) => "Duct",
            (D::Duct, true) => "Hava kanalı",
            (D::Pipe, false) => "Pipe",
            (D::Pipe, true) => "Boru",
            (D::Tray, false) => "Cable tray",
            (D::Tray, true) => "Kablo tavası",
            (D::Conduit, false) => "Conduit",
            (D::Conduit, true) => "Kablo borusu",
        };
        format!("{word} {n}")
    }

    /// The default name of the `n`th opening cut for a run.
    #[must_use]
    pub fn sleeve(language: &str, n: usize) -> String {
        if language.to_ascii_lowercase().starts_with("tr") {
            format!("Geçiş {n}")
        } else {
            format!("Sleeve {n}")
        }
    }

    /// The default name of the `n`th circuit.
    #[must_use]
    pub fn circuit(language: &str, n: usize) -> String {
        if language.to_ascii_lowercase().starts_with("tr") {
            format!("Devre {n}")
        } else {
            format!("Circuit {n}")
        }
    }

    /// The name of the system of `class` numbered `n` in `language`: `Supply air 1`.
    #[must_use]
    pub fn system(language: &str, class: crate::run::Class, n: usize) -> String {
        format!("{} {n}", system_class(language, class))
    }

    /// What a system of `class` is called in `language`: `Supply air`.
    #[must_use]
    pub fn system_class(language: &str, class: crate::run::Class) -> &'static str {
        use crate::run::Class as C;
        let (en, tr) = match class {
            C::Supply => ("Supply air", "Besleme havası"),
            C::Return => ("Return air", "Dönüş havası"),
            C::Exhaust => ("Exhaust air", "Egzoz havası"),
            C::Outside => ("Outside air", "Taze hava"),
            C::ColdWater => ("Cold water", "Soğuk su"),
            C::HotWater => ("Hot water", "Sıcak su"),
            C::Circulation => ("Circulation", "Sirkülasyon"),
            C::HeatingSupply => ("Heating flow", "Isıtma gidiş"),
            C::HeatingReturn => ("Heating return", "Isıtma dönüş"),
            C::ChilledSupply => ("Chilled flow", "Soğutma gidiş"),
            C::ChilledReturn => ("Chilled return", "Soğutma dönüş"),
            C::Soil => ("Soil and waste", "Pis su"),
            C::Rain => ("Rainwater", "Yağmur suyu"),
            C::Vent => ("Drain vent", "Havalık"),
            C::Gas => ("Gas", "Gaz"),
            C::Fire => ("Fire protection", "Yangın tesisatı"),
            C::Power => ("Power", "Kuvvet"),
            C::Lighting => ("Lighting", "Aydınlatma"),
            C::Data => ("Data", "Veri"),
            C::FireAlarm => ("Fire alarm", "Yangın algılama"),
        };
        if turkish(language) { tr } else { en }
    }

    /// The name of the dormer numbered `n` in `language`: `Dormer 2`, `Çatı penceresi 2`.
    #[must_use]
    pub fn dormer(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Çatı penceresi {n}")
        } else {
            format!("Dormer {n}")
        }
    }

    /// The name of the skylight numbered `n` in `language`: `Skylight 2`, `Çatı ışıklığı 2`.
    #[must_use]
    pub fn skylight(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Çatı ışıklığı {n}")
        } else {
            format!("Skylight {n}")
        }
    }

    /// The name of the roof edge element of `role` numbered `n` in `language`: `Fascia 1`,
    /// `Saçak silmesi 1`, `Gutter 1`, `Oluk 1`.
    #[must_use]
    pub fn roof_edge(language: &str, gutter: bool, n: usize) -> String {
        match (turkish(language), gutter) {
            (true, true) => format!("Oluk {n}"),
            (true, false) => format!("Saçak silmesi {n}"),
            (false, true) => format!("Gutter {n}"),
            (false, false) => format!("Fascia {n}"),
        }
    }

    /// The name of the floor edge numbered `n` in `language`: `Slab edge 3`, `Döşeme kenarı 3`.
    #[must_use]
    pub fn floor_edge(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("Döşeme kenarı {n}")
        } else {
            format!("Slab edge {n}")
        }
    }

    /// The name of a room in `language`: `Room`, `Oda`. Rooms are told apart by number.
    #[must_use]
    pub fn room(language: &str) -> &'static str {
        if turkish(language) { "Mahal" } else { "Room" }
    }

    /// The name of the storey numbered `n` above the ground floor in `language`: `Floor 3`,
    /// `3. Kat`.
    #[must_use]
    pub fn floor(language: &str, n: usize) -> String {
        if turkish(language) {
            format!("{n}. Kat")
        } else {
            format!("Floor {n}")
        }
    }

    /// The name of the `n`th storey under the ground in `language`: `Basement`, `Basement 2`,
    /// `Bodrum Kat`, `2. Bodrum Kat`.
    #[must_use]
    pub fn basement(language: &str, n: usize) -> String {
        match (turkish(language), n) {
            (true, 1) => "Bodrum Kat".to_owned(),
            (true, _) => format!("{n}. Bodrum Kat"),
            (false, 1) => "Basement".to_owned(),
            (false, _) => format!("Basement {n}"),
        }
    }
}

/// Registers the object types of the model in `registry`.
///
/// # Errors
/// The registry's errors; none occur for these declarations.
pub fn register_types(registry: &mut TypeRegistry) -> Result<()> {
    types::register(registry)?;
    family::package::register(registry)
}

/// The document type set of the model.
///
/// # Errors
/// The registry's errors; none occur for these declarations.
pub fn types() -> Result<TypeRegistry> {
    let mut registry = TypeRegistry::new();
    register_types(&mut registry)?;
    Ok(registry)
}
