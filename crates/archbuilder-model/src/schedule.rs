//! Schedules: a saved, view-like record (`archbuilder.schedule`) that chooses a category of
//! elements (doors, windows, rooms, walls), the columns to show, a filter, a sort, an optional
//! grouping and whether it lists each element or aggregates equal rows; and [`table`], the pure
//! function that derives the schedule's rows, cells and totals from a snapshot.
//!
//! The record stores authored choices only. The table is derived, never stored, and holds no
//! document state: sheets place the same table later. Every measured value comes from
//! [`crate::quantity`], so a room's area here equals the IFC quantity set value (AB-SCHED-012).
//!
//! A column is a built-in field of the category ([`columns`]) or a calculated field: a key, a
//! formula of the bounded expression language and a result type (number, text or truth value).
//! Formulas, the filter, and the sort and group keys read the built-in fields and the calculated
//! fields before them by key; numbers are plain numbers in base units (meters, square meters,
//! cubic meters), a text is a text.

use crate::material::{Library, Material};
use crate::units::{UnitKind, UnitSettings};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::id::Identifier;
use arc_base::{Color, Dimension, Error, ObjectId, Quantity, Result};
use arc_doc::{Bound, EnumVariant, FieldDecl, Object, Snapshot, Value, ValueType};
use arc_solve::Value as SolveValue;

use crate::element_type::{self as et, TypeKind};
use crate::error::codes;
use crate::expr::{self, DataType, Evaluated, Formula};
use crate::fabrication::PartKind;
use crate::quantity::{self, Quantities};
use crate::schedule_docs as docs;
use crate::spatial;
use crate::types::{self, AREA, CIRCUIT, DOOR, ROOM, SCHEDULE, STOREY, WALL, WINDOW};

/// The most columns of one schedule.
pub const MAX_FIELDS: usize = 64;
/// The most sort keys of one schedule.
pub const MAX_SORT: usize = 8;
/// The most elements one table lists; the rest are left out.
pub const MAX_ROWS: usize = 100_000;
/// The most color rules of one schedule.
pub const MAX_RULES: usize = 32;
/// The longest filter or calculated formula, in bytes.
pub const MAX_FORMULA: u64 = 2048;

/// Field positions of `archbuilder.schedule`.
pub mod field {
    /// The name.
    pub const NAME: usize = 0;
    /// The category ([`super::Category`] code).
    pub const CATEGORY: usize = 1;
    /// The columns (records of key, formula and result type).
    pub const FIELDS: usize = 2;
    /// The filter formula; absent lists every element.
    pub const FILTER: usize = 3;
    /// The sort keys, each a field key with an optional leading `-` for descending.
    pub const SORT: usize = 4;
    /// The key of the grouping field.
    pub const GROUP: usize = 5;
    /// Whether every element has its own row (the default) or equal rows are aggregated.
    pub const ITEMIZED: usize = 6;
    /// The color rules (records, see [`super::Rule`]).
    pub const RULES: usize = 7;
    /// The selection set whose members are listed; absent lists the members of every set.
    pub const SET: usize = 8;
    /// The key of the field whose values become columns.
    pub const ACROSS: usize = 9;
    /// The key of the column summed in those columns; they count elements without one.
    pub const ACROSS_SUM: usize = 10;
}

coded! {
    /// The elements a schedule lists.
    Category {
        /// Doors.
        #[default]
        Doors = 0, "doors";
        /// Windows.
        Windows = 1, "windows";
        /// Rooms.
        Rooms = 2, "rooms";
        /// Walls.
        Walls = 3, "walls";
        /// Areas of area schemes.
        Areas = 4, "areas";
        /// Electrical circuits of the panels.
        Circuits = 5, "circuits";
        /// Structural columns, the column schedule.
        StructuralColumns = 6, "structural_columns";
        /// Beams and braces, the framing schedule.
        Framing = 7, "framing";
        /// Reinforcement sets, the bending totals.
        Rebar = 8, "rebar";
        /// Floors.
        Floors = 9, "floors";
        /// Roofs drawn by their footprint.
        Roofs = 10, "roofs";
        /// Ceilings.
        Ceilings = 11, "ceilings";
        /// Stairs.
        Stairs = 12, "stairs";
        /// Ramps.
        Ramps = 13, "ramps";
        /// Railings.
        Railings = 14, "railings";
        /// Placed family components.
        Components = 15, "components";
        /// Foundations.
        Foundations = 16, "foundations";
        /// Ducts, pipes and trays.
        Runs = 17, "runs";
        /// The material takeoff: one row per material of the layered elements.
        Materials = 18, "materials";
        /// Concept masses with their floors.
        Masses = 19, "masses";
        /// The sheets of the project.
        Sheets = 20, "sheets";
        /// The plans, sections, elevations and 3D views.
        Views = 21, "views";
        /// The revisions.
        Revisions = 22, "revisions";
        /// The members of selection sets, the parts list of a set.
        Members = 23, "members";
        /// The bending schedule: one row per shape, diameter and length of reinforcing bar.
        BarList = 24, "bar_list";
        /// Steel connections with their plates, bolts and welds.
        Connections = 25, "connections";
        /// The work items of the bill of quantities ([`crate::work_item`]).
        Bill = 26, "bill";
        /// The parts of ducts, pipes and trays with their marks ([`crate::fabrication`]).
        RunParts = 27, "run_parts";
        /// The bars pipes, trays and conduits are cut from, with the pieces of each.
        CutList = 28, "cut_list";
        /// The finishes the rooms name, with how much of each there is ([`crate::finish`]).
        Finishes = 29, "finishes";
        /// The hangers of ducts, pipes and trays with their rods and loads ([`crate::hanger`]).
        Hangers = 30, "hangers";
        /// What the unit prices are made of ([`crate::price_analysis`]).
        PriceAnalysis = 31, "price_analysis";
        /// The labor, the materials and the machines the whole bill needs.
        Resources = 32, "resources";
        /// The interim payments work by work ([`crate::payment`]).
        Payments = 33, "payments";
        /// The formwork of concrete and the scaffolds ([`crate::formwork`]).
        Formwork = 34, "formwork";
        /// The tiles of rooms and the panels of ceilings ([`crate::tiling`]).
        Tiles = 35, "tiles";
        /// The members of frames, beam systems and trusses by length ([`crate::timber::cuts`]).
        MemberCuts = 36, "member_cuts";
        /// The panels of masses by equal sides ([`crate::panels`]).
        Panels = 37, "panels";
    }
}

impl Category {
    /// The type key of the elements listed.
    #[must_use]
    pub const fn element_key(self) -> &'static str {
        match self {
            Self::Doors => DOOR,
            Self::Windows => WINDOW,
            Self::Rooms => ROOM,
            Self::Walls => WALL,
            Self::Areas => AREA,
            Self::Masses | Self::Panels => types::MASS,
            Self::Circuits => CIRCUIT,
            Self::StructuralColumns => crate::types::COLUMN,
            Self::Framing => crate::types::BEAM,
            Self::Rebar => crate::types::REBAR,
            Self::Floors => crate::types::FLOOR,
            Self::Roofs => crate::types::ROOF,
            Self::Ceilings => crate::types::CEILING,
            Self::Stairs => crate::types::STAIR,
            Self::Ramps => crate::types::RAMP,
            Self::Railings => crate::types::RAILING,
            Self::Components => crate::types::COMPONENT,
            Self::Foundations => crate::types::FOUNDATION,
            Self::Runs => crate::types::RUN,
            Self::Materials => crate::types::MATERIAL,
            Self::Sheets => types::SHEET,
            Self::Views => types::PLAN_VIEW,
            Self::Revisions => types::REVISION,
            Self::Members => types::SELECTION_SET,
            Self::BarList => crate::types::REBAR,
            Self::Connections => crate::types::CONNECTION,
            Self::Bill | Self::PriceAnalysis | Self::Resources | Self::Payments => types::WORK_ITEM,
            Self::RunParts | Self::CutList | Self::Hangers => crate::types::RUN,
            Self::Finishes | Self::Tiles => ROOM,
            Self::MemberCuts => types::BEAM_SYSTEM,
            Self::Formwork => crate::types::FLOOR,
        }
    }

    /// Whether a row gathers what several elements share instead of listing one element.
    const fn gathers(self) -> bool {
        matches!(
            self,
            Self::Materials
                | Self::BarList
                | Self::RunParts
                | Self::CutList
                | Self::Finishes
                | Self::Hangers
                | Self::PriceAnalysis
                | Self::Resources
                | Self::Payments
                | Self::Formwork
                | Self::Tiles
                | Self::MemberCuts
                | Self::Panels
        )
    }

    /// Whether the category lists objects of the type `key`.
    #[must_use]
    pub fn lists(self, key: &str) -> bool {
        key == self.element_key() || (self == Self::Views && key == types::MODEL_VIEW)
    }

    /// The category whose name is `name`.
    #[must_use]
    pub fn of_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    /// The built-in fields of the category.
    #[must_use]
    pub const fn columns(self) -> &'static [Column] {
        match self {
            Self::Doors | Self::Windows => &INSERT_COLUMNS,
            Self::Rooms => &ROOM_COLUMNS,
            Self::Walls => &WALL_COLUMNS,
            Self::Areas => &AREA_COLUMNS,
            Self::Masses => &MASS_COLUMNS,
            Self::Circuits => &CIRCUIT_COLUMNS,
            Self::StructuralColumns | Self::Framing => &MEMBER_COLUMNS,
            Self::Rebar => &REBAR_COLUMNS,
            Self::Floors | Self::Roofs | Self::Ceilings => &SLAB_COLUMNS,
            Self::Stairs | Self::Ramps | Self::Railings => &PATH_COLUMNS,
            Self::Components => &COMPONENT_COLUMNS,
            Self::Foundations => &MEMBER_COLUMNS,
            Self::Runs => &RUN_COLUMNS,
            Self::Materials => &MATERIAL_COLUMNS,
            Self::Sheets => &SHEET_COLUMNS,
            Self::Views => &VIEW_COLUMNS,
            Self::Revisions => &REVISION_COLUMNS,
            Self::Members => &SET_COLUMNS,
            Self::BarList => &BAR_LIST_COLUMNS,
            Self::Connections => &CONNECTION_COLUMNS,
            Self::Bill => &BILL_COLUMNS,
            Self::RunParts => &RUN_PART_COLUMNS,
            Self::CutList => &CUT_LIST_COLUMNS,
            Self::Finishes => &FINISH_COLUMNS,
            Self::Hangers => &HANGER_COLUMNS,
            Self::PriceAnalysis => &ANALYSIS_COLUMNS,
            Self::Resources => &RESOURCE_COLUMNS,
            Self::Payments => &PAYMENT_COLUMNS,
            Self::Formwork => &FORMWORK_COLUMNS,
            Self::Tiles => &TILE_COLUMNS,
            Self::MemberCuts => &MEMBER_CUT_COLUMNS,
            Self::Panels => &PANEL_COLUMNS,
        }
    }

    /// The fields a new schedule of the category shows.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "one step after the other")]
    pub const fn default_fields(self) -> &'static [&'static str] {
        match self {
            Self::Doors | Self::Windows => &["mark", "type", "width", "height"],
            Self::Rooms => &["number", "name", "area", "perimeter"],
            Self::Walls => &["mark", "type", "length", "height"],
            Self::Areas => &["name", "scheme", "usage", "area"],
            Self::Masses => &["name", "height", "area", "storey"],
            Self::StructuralColumns | Self::Framing => {
                &["mark", "section", "storey", "length", "volume", "mass"]
            }
            Self::Rebar => &["mark", "host", "diameter", "bars", "length", "mass"],
            Self::Floors | Self::Roofs | Self::Ceilings => &["mark", "type", "area", "volume"],
            Self::Stairs | Self::Ramps => &["mark", "length", "width", "height"],
            Self::Railings => &["mark", "length", "storey"],
            Self::Components => &["mark", "type", "storey", "count"],
            Self::Foundations => &["mark", "storey", "length", "volume"],
            Self::Runs => &["mark", "length", "width", "height"],
            Self::Materials => &["material", "area", "volume", "mass", "cost", "carbon"],
            Self::Sheets => &["number", "name", "scale", "revision", "date"],
            Self::Views => &["name", "kind", "scale", "sheet"],
            Self::Revisions => &["number", "date", "description", "sheet"],
            Self::Members => &["mark", "kind", "type", "length", "volume", "mass"],
            Self::Connections => &[
                "mark",
                "kind",
                "host",
                "thickness",
                "bolt",
                "bolts",
                "weld",
                "mass",
            ],
            Self::BarList => &[
                "position",
                "shape",
                "shape_code",
                "diameter",
                "bars",
                "size_a",
                "size_b",
                "size_c",
                "length",
                "total_length",
                "mass",
            ],
            Self::Bill => &[
                "code",
                "description",
                "unit",
                "quantity",
                "unit_price",
                "amount",
                "source",
                "measure",
                "filter",
            ],
            Self::RunParts => &[
                "mark",
                "kind",
                "section",
                "length",
                "angle",
                "radius",
                "count",
                "total_length",
                "area",
            ],
            Self::CutList => &["position", "section", "stock", "pieces", "rest"],
            Self::MemberCuts => &[
                "mark",
                "kind",
                "section",
                "length",
                "count",
                "total_length",
                "volume",
            ],
            Self::Panels => &[
                "mark",
                "name",
                "size",
                "area",
                "warp",
                "count",
                "total_area",
            ],
            Self::Tiles => &[
                "room",
                "surface",
                "name",
                "tile_size",
                "area",
                "whole_tiles",
                "cut_tiles",
                "tiles",
                "narrowest",
                "joints",
            ],
            Self::Formwork => &[
                "kind",
                "mark",
                "storey",
                "soffit",
                "sides",
                "formwork",
                "falsework",
                "scaffold",
            ],
            Self::Finishes => &["kind", "name", "area", "length", "rooms"],
            Self::PriceAnalysis => &[
                "work",
                "kind",
                "code",
                "description",
                "unit",
                "quantity",
                "unit_price",
                "amount",
            ],
            Self::Resources => &[
                "kind",
                "code",
                "description",
                "unit",
                "quantity",
                "unit_price",
                "amount",
            ],
            Self::Payments => &[
                "payment",
                "code",
                "description",
                "unit",
                "unit_price",
                "quantity",
                "done_before",
                "done_now",
                "done",
                "done_share",
                "amount_now",
                "amount",
            ],
            Self::Hangers => &[
                "mark",
                "kind",
                "thread",
                "rod",
                "channel",
                "hanger_load",
                "count",
            ],
            Self::Circuits => &[
                "panel", "slot", "name", "load", "current", "breaker", "wire",
            ],
        }
    }
}

/// What a column measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// A text.
    Text,
    /// A length in meters.
    Length,
    /// An area in square meters.
    Area,
    /// A volume in cubic meters.
    Volume,
    /// A whole number.
    Count,
    /// A plain number (a calculated field).
    Number,
    /// A truth value (a calculated field).
    Bool,
}

/// How a cell of a column is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Not edited: measured, derived or calculated.
    Read,
    /// The field of the element or of its type (`archbuilder.property.set` names), whichever
    /// decides the value.
    Field(&'static str),
}

/// One built-in field of a category.
#[derive(Clone, Copy)]
pub struct Column {
    /// The key a schedule, a formula, a filter and a sort name the field by.
    pub key: &'static str,
    /// What the field measures.
    pub measure: Measure,
    /// How its cells are edited.
    pub edit: Edit,
    /// Whether the table totals it.
    pub sum: bool,
    get: fn(&Source<'_>) -> Cell,
}

impl std::fmt::Debug for Column {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Column").field("key", &self.key).finish()
    }
}

/// The key of the column that counts the elements of a row.
pub const COUNT: &str = "count";

/// A cell of a circuit column: from the circuit, its totals and the name of its panel.
type CircuitCell = fn(
    &crate::circuit::Circuit,
    &crate::circuit::Totals,
    &dyn Fn(&crate::circuit::Circuit) -> String,
) -> Cell;

/// What a column reads: one element with its quantities.
pub struct Source<'a> {
    snapshot: &'a Snapshot,
    object: &'a Object,
    quantities: Option<Quantities>,
    finish: Option<crate::finish::Finish>,
    heating: Option<crate::floor_heating::Laid>,
}

impl Source<'_> {
    fn q(&self, pick: fn(&Quantities) -> Option<f64>) -> Cell {
        self.quantities
            .as_ref()
            .and_then(pick)
            .map_or(Cell::Empty, Cell::Number)
    }

    fn finish(&self, pick: fn(&crate::finish::Finish) -> f64) -> Cell {
        self.finish
            .as_ref()
            .map_or(Cell::Empty, |f| Cell::Number(pick(f)))
    }

    /// Of the pipes in the floor of a room.
    fn heating(&self, pick: fn(&crate::floor_heating::Laid) -> f64) -> Cell {
        self.heating
            .as_ref()
            .map_or(Cell::Empty, |h| Cell::Number(pick(h)))
    }

    fn text(&self, at: usize) -> Cell {
        types::text(&self.object.values, at)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map_or(Cell::Empty, |t| Cell::Text(t.to_owned()))
    }

    /// The name of the record the element's section or host field refers to.
    fn named(&self, field: &str) -> Cell {
        let at = match field {
            "host" => types::rebar::HOST,
            _ if self.is(crate::types::COLUMN) => types::column::SECTION,
            _ => types::beam::SECTION,
        };
        match self.object.values.get(at) {
            Some(Some(arc_doc::Value::Reference(id))) => crate::spatial::get(self.snapshot, *id)
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                .map_or(Cell::Empty, Cell::Text),
            _ => Cell::Empty,
        }
    }

    fn connection(&self) -> Option<crate::connection::Connection> {
        crate::connection::Connection::from_values(&self.object.values)
    }

    fn is(&self, key: &str) -> bool {
        crate::spatial::type_of(self.snapshot, self.object.id).as_deref() == Some(key)
    }

    /// The mass in kilograms: the net volume at the material's density.
    fn mass(&self) -> Cell {
        let density = if self.is(crate::types::REBAR) {
            Some(crate::rebar::DENSITY)
        } else {
            crate::structural::body(self.snapshot, self.object).map(|b| b.section.class.density())
        };
        match (density, self.quantities.as_ref().and_then(|q| q.net_volume)) {
            (Some(d), Some(v)) => Cell::Number((d * v * 10.0).round() / 10.0),
            _ => Cell::Empty,
        }
    }

    fn type_name(&self) -> Cell {
        // The type of a component is often only a size: its family says what it is.
        if let Some(Some(arc_doc::Value::Reference(id))) = self
            .object
            .values
            .get(types::component::FAMILY_TYPE)
            .filter(|_| self.is(types::COMPONENT))
        {
            return crate::maintenance::full_type(self.snapshot, *id)
                .map_or(Cell::Empty, Cell::Text);
        }
        et::type_of_object(self.snapshot, self.object)
            .map(|(_, t)| et::name(&t).to_owned())
            .filter(|n| !n.is_empty())
            .map_or(Cell::Empty, Cell::Text)
    }

    /// Whether a component is a plant, a vehicle, for parking or for the building site, in the
    /// language of the project.
    fn outdoor(&self) -> Cell {
        let Some(Some(arc_doc::Value::Reference(id))) =
            (self.object.values).get(types::component::FAMILY_TYPE)
        else {
            return Cell::Empty;
        };
        crate::family::loaded::family_of(self.snapshot, *id)
            .and_then(crate::family::library::outdoor_group)
            .map_or(Cell::Empty, |g| {
                Cell::Text(crate::family::library::outdoor_word(self.snapshot, g).to_owned())
            })
    }

    /// A text of the upkeep of a component.
    fn upkeep(&self, of: impl FnOnce(crate::maintenance::Upkeep) -> Option<String>) -> Cell {
        of(crate::maintenance::Upkeep::of(self.object)).map_or(Cell::Empty, Cell::Text)
    }

    /// The name of the storey the element stands on.
    fn storey(&self) -> Cell {
        self.above(STOREY)
    }

    /// The name of the building the element is in.
    fn building(&self) -> Cell {
        self.above(types::BUILDING)
    }

    /// The name of the nearest owner of the element of the type `kind`.
    fn above(&self, kind: &str) -> Cell {
        let mut at = self.object.header.owner;
        for _ in 0..4 {
            let Some(object) = at.and_then(|id| spatial::get(self.snapshot, id)) else {
                break;
            };
            if spatial::type_of(self.snapshot, object.id).as_deref() == Some(kind) {
                return Cell::Text(
                    types::text(&object.values, 0)
                        .unwrap_or_default()
                        .to_owned(),
                );
            }
            at = object.header.owner;
        }
        Cell::Empty
    }

    fn host(&self) -> Cell {
        self.object
            .header
            .owner
            .and_then(|id| spatial::get(self.snapshot, id))
            .map_or(Cell::Empty, |w| {
                Cell::Text(types::text(&w.values, 0).unwrap_or_default().to_owned())
            })
    }

    fn area_entry(&self, pick: fn(&crate::area::Entry) -> Option<f64>) -> Cell {
        crate::area::entry(self.snapshot, self.object)
            .and_then(|e| pick(&e))
            .map_or(Cell::Empty, Cell::Number)
    }

    fn circuit(&self, pick: CircuitCell) -> Cell {
        let panel = |c: &crate::circuit::Circuit| {
            c.panel
                .and_then(|p| spatial::get(self.snapshot, p))
                .and_then(|o| crate::family::loaded::Component::of(&o))
                .map(|p| p.name)
                .unwrap_or_default()
        };
        crate::circuit::Circuit::of(self.object).map_or(Cell::Empty, |c| {
            let totals = crate::circuit::listed(self.snapshot, c.id).unwrap_or_default();
            pick(&c, &totals, &panel)
        })
    }

    /// The floor area of the mass on every storey inside it.
    fn mass_area(&self) -> Cell {
        Cell::Number(crate::mass::gross_area(self.snapshot, self.object))
    }

    fn mass_volume(&self) -> Cell {
        crate::mass::volume(self.snapshot, self.object).map_or(Cell::Empty, Cell::Number)
    }

    fn scheme(&self) -> Cell {
        crate::area::Area::from_values(&self.object.values)
            .and_then(|a| spatial::get(self.snapshot, a.scheme))
            .and_then(|o| types::text(&o.values, 0).map(|n| Cell::Text(n.to_owned())))
            .unwrap_or(Cell::Empty)
    }

    /// What `read` says of the field `key` of a sheet, a view or a revision.
    fn document(&self, read: fn(&Snapshot, &Object, &str) -> Option<String>, key: &str) -> Cell {
        read(self.snapshot, self.object, key)
            .filter(|t| !t.is_empty())
            .map_or(Cell::Empty, Cell::Text)
    }

    fn sill(&self) -> Cell {
        crate::insert::Insert::of(self.snapshot, self.object)
            .map_or(Cell::Empty, |i| Cell::Number(i.sill))
    }
}

const fn col(
    key: &'static str,
    measure: Measure,
    edit: Edit,
    sum: bool,
    get: fn(&Source<'_>) -> Cell,
) -> Column {
    Column {
        key,
        measure,
        edit,
        sum,
        get,
    }
}

const COUNT_COLUMN: Column = col(COUNT, Measure::Count, Edit::Read, true, |_| {
    Cell::Number(1.0)
});

const BUILDING_COLUMN: Column = col("building", Measure::Text, Edit::Read, false, |s| {
    s.building()
});

/// The key of the column that says whether an element is existing, new or demolished.
pub const STATUS: &str = "phase_status";

const STATUS_COLUMN: Column = col(STATUS, Measure::Text, Edit::Read, false, |s| {
    crate::phase::Phasing::of_values(s.snapshot, "", &[])
        .and_then(|p| p.status(s.snapshot, s.object.id))
        .map_or(Cell::Empty, |status| {
            let language = spatial::language(s.snapshot).unwrap_or("en");
            Cell::Text(status.label(language).to_owned())
        })
});

const INSERT_COLUMNS: [Column; 13] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("type", Measure::Text, Edit::Field("type"), false, |s| {
        s.type_name()
    }),
    col("width", Measure::Length, Edit::Field("width"), false, |s| {
        s.q(|q| q.width)
    }),
    col(
        "height",
        Measure::Length,
        Edit::Field("height"),
        false,
        |s| s.q(|q| q.height),
    ),
    col("sill", Measure::Length, Edit::Field("sill"), false, |s| {
        s.sill()
    }),
    col("area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.net_area)
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    BUILDING_COLUMN,
    col("wall", Measure::Text, Edit::Read, false, |s| s.host()),
    COUNT_COLUMN,
    col("operation", Measure::Text, Edit::Read, false, |s| {
        crate::insert::Insert::of(s.snapshot, s.object)
            .map_or(Cell::Empty, |i| Cell::Text(i.operation.name().to_owned()))
    }),
    col("hardware", Measure::Text, Edit::Read, false, |s| {
        s.text(types::insert::HARDWARE)
    }),
    STATUS_COLUMN,
];

const MEMBER_COLUMNS: [Column; 9] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("section", Measure::Text, Edit::Read, false, |s| {
        s.named("section")
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    col("length", Measure::Length, Edit::Read, true, |s| {
        s.q(|q| q.length)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("shared", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.shared_volume)
    }),
    col("mass", Measure::Number, Edit::Read, true, |s| s.mass()),
    COUNT_COLUMN,
    STATUS_COLUMN,
];

const REBAR_COLUMNS: [Column; 7] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("host", Measure::Text, Edit::Read, false, |s| {
        s.named("host")
    }),
    col("diameter", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.width)
    }),
    col("bars", Measure::Number, Edit::Read, true, |s| {
        let n = u32::try_from(crate::rebar::bars(s.snapshot, s.object).len());
        Cell::Number(f64::from(n.unwrap_or(0)))
    }),
    col("length", Measure::Length, Edit::Read, true, |s| {
        s.q(|q| q.length)
    }),
    col("mass", Measure::Number, Edit::Read, true, |s| s.mass()),
    COUNT_COLUMN,
];

const CONNECTION_COLUMNS: [Column; 9] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("kind", Measure::Text, Edit::Read, false, |s| {
        s.connection().map_or(Cell::Empty, |c| {
            Cell::Text(crate::schedule_docs::connection(s.snapshot, c.kind))
        })
    }),
    col("host", Measure::Text, Edit::Read, false, |s| {
        s.named("host")
    }),
    col(
        "thickness",
        Measure::Length,
        Edit::Field("thickness"),
        false,
        |s| {
            let c = s.connection();
            c.map_or(Cell::Empty, |c| Cell::Number(c.thickness))
        },
    ),
    col(
        "bolt",
        Measure::Length,
        Edit::Field("bolt_diameter"),
        false,
        |s| {
            let c = s.connection();
            c.map_or(Cell::Empty, |c| Cell::Number(c.bolt))
        },
    ),
    col("bolts", Measure::Number, Edit::Read, true, |s| {
        crate::connection::parts(s.snapshot, s.object)
            .map_or(Cell::Empty, |p| Cell::Number(count_f64(p.bolts.len())))
    }),
    col("weld", Measure::Length, Edit::Field("weld"), false, |s| {
        let weld = s.connection().and_then(|c| c.weld);
        weld.map_or(Cell::Empty, Cell::Number)
    }),
    col("mass", Measure::Number, Edit::Read, true, |s| s.mass()),
    COUNT_COLUMN,
];

const BAR_LIST_COLUMNS: [Column; 14] = [
    read("position", Measure::Count, false),
    read("shape", Measure::Text, false),
    read("shape_code", Measure::Text, false),
    read("diameter", Measure::Length, false),
    read("grade", Measure::Text, false),
    read("bars", Measure::Number, true),
    read("size_a", Measure::Length, false),
    read("size_b", Measure::Length, false),
    read("size_c", Measure::Length, false),
    read("length", Measure::Length, false),
    read("total_length", Measure::Length, true),
    read("mass", Measure::Number, true),
    read("host", Measure::Text, false),
    read(COUNT, Measure::Count, true),
];

/// The columns of the parts of runs. Their cells are made by [`part_values`].
const RUN_PART_COLUMNS: [Column; 10] = [
    read("mark", Measure::Text, false),
    read("kind", Measure::Text, false),
    read("section", Measure::Text, false),
    read("length", Measure::Length, false),
    read("angle", Measure::Number, false),
    read("radius", Measure::Length, false),
    read(COUNT, Measure::Count, true),
    read("total_length", Measure::Length, true),
    read("area", Measure::Area, true),
    read("host", Measure::Text, false),
];

/// The columns of the cut list. Their cells are made by [`cut_list`].
const CUT_LIST_COLUMNS: [Column; 6] = [
    read("position", Measure::Count, false),
    read("section", Measure::Text, false),
    read("stock", Measure::Length, true),
    read("pieces", Measure::Text, false),
    read(COUNT, Measure::Count, true),
    read("rest", Measure::Length, true),
];

/// The columns of the finishes. Their cells are made by [`finish_values`].
const FINISH_COLUMNS: [Column; 6] = [
    read("kind", Measure::Text, false),
    read("name", Measure::Text, false),
    read("area", Measure::Area, true),
    read("length", Measure::Length, true),
    read("rooms", Measure::Text, false),
    read(COUNT, Measure::Count, true),
];

/// The columns of the tiles. Their cells are made by [`tile_values`].
const TILE_COLUMNS: [Column; 12] = [
    read("room", Measure::Text, false),
    read("storey", Measure::Text, false),
    read("surface", Measure::Text, false),
    read("name", Measure::Text, false),
    read("tile_size", Measure::Text, false),
    read("area", Measure::Area, true),
    read("whole_tiles", Measure::Number, true),
    read("cut_tiles", Measure::Number, true),
    read("tiles", Measure::Number, true),
    read("narrowest", Measure::Length, false),
    read("joints", Measure::Length, true),
    read(COUNT, Measure::Count, true),
];

/// The columns of the members of frames. Their cells are made by [`member_values`].
const MEMBER_CUT_COLUMNS: [Column; 9] = [
    read("mark", Measure::Text, false),
    read("host", Measure::Text, false),
    read("kind", Measure::Text, false),
    read("section", Measure::Text, false),
    read("length", Measure::Length, false),
    read(COUNT, Measure::Count, true),
    read("total_length", Measure::Length, true),
    read("volume", Measure::Volume, true),
    read("mass", Measure::Number, true),
];

/// The columns of the panels of masses. Their cells are made by [`panel_values`].
const PANEL_COLUMNS: [Column; 8] = [
    read("mark", Measure::Text, false),
    read("name", Measure::Text, false),
    read("size", Measure::Text, false),
    read("area", Measure::Area, false),
    read("warp", Measure::Length, false),
    read(COUNT, Measure::Count, true),
    read("total_area", Measure::Area, true),
    read("volume", Measure::Volume, true),
];

/// The columns of the formwork. Their cells are made by [`formwork_values`].
const FORMWORK_COLUMNS: [Column; 9] = [
    read("kind", Measure::Text, false),
    read("mark", Measure::Text, false),
    read("storey", Measure::Text, false),
    read("soffit", Measure::Area, true),
    read("sides", Measure::Area, true),
    read("formwork", Measure::Area, true),
    read("falsework", Measure::Volume, true),
    read("scaffold", Measure::Area, true),
    read(COUNT, Measure::Count, true),
];

/// The columns of the analyses of unit prices.
const ANALYSIS_COLUMNS: [Column; 8] = [
    read("work", Measure::Text, false),
    read("kind", Measure::Text, false),
    read("code", Measure::Text, false),
    read("description", Measure::Text, false),
    read("unit", Measure::Text, false),
    read("quantity", Measure::Number, false),
    read("unit_price", Measure::Number, false),
    read("amount", Measure::Number, true),
];

/// The columns of what the bill needs.
const RESOURCE_COLUMNS: [Column; 7] = [
    read("kind", Measure::Text, false),
    read("code", Measure::Text, false),
    read("description", Measure::Text, false),
    read("unit", Measure::Text, false),
    read("quantity", Measure::Number, false),
    read("unit_price", Measure::Number, false),
    read("amount", Measure::Number, true),
];

/// The columns of the interim payments.
const PAYMENT_COLUMNS: [Column; 13] = [
    read("payment", Measure::Number, false),
    read("date", Measure::Text, false),
    read("code", Measure::Text, false),
    read("description", Measure::Text, false),
    read("unit", Measure::Text, false),
    read("unit_price", Measure::Number, false),
    read("quantity", Measure::Number, false),
    read("done_before", Measure::Number, false),
    read("done_now", Measure::Number, false),
    read("done", Measure::Number, false),
    read("done_share", Measure::Number, false),
    read("amount_now", Measure::Number, true),
    read("amount", Measure::Number, true),
];

/// The columns of the hangers. Their cells are made by [`hanger_values`].
const HANGER_COLUMNS: [Column; 8] = [
    read("mark", Measure::Text, false),
    read("kind", Measure::Text, false),
    read("thread", Measure::Text, false),
    read("rod", Measure::Length, false),
    read("channel", Measure::Length, false),
    read("hanger_load", Measure::Number, false),
    read(COUNT, Measure::Count, true),
    read("host", Measure::Text, false),
];

/// The names of `runs`, one after the other.
fn run_names(snapshot: &Snapshot, runs: &[ObjectId]) -> String {
    let names: Vec<String> = runs
        .iter()
        .filter_map(|id| {
            let run = spatial::get(snapshot, *id)?;
            types::text(&run.values, 0).map(str::to_owned)
        })
        .collect();
    names.join(", ")
}

/// The cells of equal hangers: the longest rod and channel, and the largest load in kN.
fn hanger_values(snapshot: &Snapshot, p: &crate::hanger::Position) -> BTreeMap<&'static str, Cell> {
    let h = &p.hanger;
    let longest = |lengths: Vec<f64>| {
        lengths
            .into_iter()
            .reduce(f64::max)
            .map_or(Cell::Empty, |v| Cell::Number(cents(v)))
    };
    let thread = match h.thread() {
        _ if h.rods.is_empty() => Cell::Empty,
        Some(size) => Cell::Text(format!("M{size}")),
        None => Cell::Text("> M20".to_owned()),
    };
    BTreeMap::from([
        ("mark", Cell::Text(p.mark.clone())),
        ("kind", Cell::Text(docs::hanger_kind(snapshot, h.kind))),
        ("thread", thread),
        ("rod", longest(h.rods.iter().map(|r| r.length).collect())),
        (
            "channel",
            longest(
                h.bars
                    .iter()
                    .map(|b| crate::run::distance(b[0], b[1]))
                    .collect(),
            ),
        ),
        ("hanger_load", Cell::Number(cents(p.load / 1000.0))),
        (COUNT, Cell::Number(count_f64(p.count))),
        ("host", Cell::Text(run_names(snapshot, &p.runs))),
    ])
}

/// The cells of a finish of the project.
fn member_values(
    snapshot: &Snapshot,
    language: &str,
    cut: &crate::timber::Cut,
) -> BTreeMap<&'static str, Cell> {
    let name = |id: Option<ObjectId>| {
        id.and_then(|id| spatial::get(snapshot, id))
            .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
            .map_or(Cell::Empty, Cell::Text)
    };
    let total = cut.length * count_f64(cut.count);
    BTreeMap::from([
        ("mark", name(Some(cut.source))),
        ("host", name(cut.host)),
        (
            "kind",
            Cell::Text(crate::timber::role_name(cut.role, language).to_owned()),
        ),
        ("section", Cell::Text(cut.section.name.clone())),
        ("length", Cell::Number(cut.length)),
        (COUNT, Cell::Number(count_f64(cut.count))),
        ("total_length", millimeters(total)),
        (
            "volume",
            Cell::Number(cut.section.properties().area * total),
        ),
        ("mass", Cell::Number(cut.section.mass_per_meter() * total)),
    ])
}

/// The cells of a kind of panels.
fn panel_values(snapshot: &Snapshot, row: &crate::panels::Row) -> BTreeMap<&'static str, Cell> {
    let total = row.area * count_f64(row.count);
    let name = spatial::get(snapshot, row.mass)
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default();
    let sides: Vec<String> = row.sides.iter().map(i64::to_string).collect();
    BTreeMap::from([
        ("mark", Cell::Text(format!("{name} {}", row.number))),
        ("name", Cell::Text(row.material.clone())),
        ("size", Cell::Text(sides.join(" / "))),
        ("area", Cell::Number(row.area)),
        ("warp", millimeters(row.warp)),
        (COUNT, Cell::Number(count_f64(row.count))),
        ("total_area", Cell::Number(total)),
        ("volume", Cell::Number(total * row.depth)),
    ])
}

/// The cells of a line of the tiles.
fn tile_values(snapshot: &Snapshot, row: &crate::tiling::Row) -> BTreeMap<&'static str, Cell> {
    use crate::tiling::{Surface, surface_name};
    let text = |t: Option<String>| t.filter(|t| !t.is_empty()).map_or(Cell::Empty, Cell::Text);
    let name = |id: Option<ObjectId>| {
        let object = id.and_then(|id| spatial::get(snapshot, id))?;
        types::text(&object.values, 0).map(str::to_owned)
    };
    let room =
        spatial::get(snapshot, row.id).and_then(|o| crate::room::Room::from_values(&o.values));
    let finish = match (&room, row.surface) {
        (Some(r), Surface::Floor) => r.finishes[0].clone(),
        (Some(r), Surface::Walls) => r.finishes[1].clone(),
        _ => None,
    };
    let laid = row.laid.as_ref();
    let number = |v: Option<f64>| v.map_or(Cell::Empty, Cell::Number);
    let count = |of: fn(&crate::tiling::Laid) -> usize| number(laid.map(|l| count_f64(of(l))));
    let [a, b] = row.tiling.size.map(|s| cents(s * 100.0).to_string());
    BTreeMap::from([
        (
            "room",
            text(if room.is_some() {
                Some(crate::targets::room_name(snapshot, row.id))
            } else {
                name(Some(row.id))
            }),
        ),
        ("storey", text(name(row.storey))),
        ("surface", Cell::Text(surface_name(snapshot, row.surface))),
        ("name", text(finish)),
        ("tile_size", Cell::Text(format!("{a} × {b}"))),
        ("area", number(laid.map(|l| l.area))),
        ("whole_tiles", count(|l| l.whole)),
        ("cut_tiles", count(|l| l.cut)),
        ("tiles", count(|l| l.needed)),
        ("narrowest", number(laid.and_then(|l| l.least))),
        ("joints", number(laid.map(|l| l.joints))),
        (COUNT, Cell::Number(1.0)),
    ])
}

fn formwork_values(
    snapshot: &Snapshot,
    line: &crate::formwork::Line,
) -> BTreeMap<&'static str, Cell> {
    let some = |v: f64| {
        if v > 0.0 {
            Cell::Number(v)
        } else {
            Cell::Empty
        }
    };
    let name = |id: Option<ObjectId>| {
        id.and_then(|id| spatial::get(snapshot, id))
            .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
            .filter(|t| !t.is_empty())
            .map_or(Cell::Empty, Cell::Text)
    };
    let mark = (line.kind != crate::formwork::Kind::Facade).then_some(line.id);
    BTreeMap::from([
        (
            "kind",
            Cell::Text(crate::formwork::kind_name(snapshot, line.kind)),
        ),
        ("mark", name(mark)),
        ("storey", name(line.storey)),
        ("soffit", some(line.soffit)),
        ("sides", some(line.sides)),
        ("formwork", some(line.soffit + line.sides)),
        ("falsework", some(line.falsework)),
        ("scaffold", some(line.scaffold)),
        (COUNT, Cell::Number(1.0)),
    ])
}

fn finish_values(snapshot: &Snapshot, t: &crate::finish::Total) -> BTreeMap<&'static str, Cell> {
    let rooms: Vec<String> = t
        .rooms
        .iter()
        .filter_map(|id| {
            let room = spatial::get(snapshot, *id)?;
            types::text(&room.values, types::room::NUMBER)
                .or_else(|| types::text(&room.values, types::room::NAME))
                .map(str::to_owned)
        })
        .collect();
    let some = |v: f64| {
        if v > 0.0 {
            Cell::Number(cents(v))
        } else {
            Cell::Empty
        }
    };
    BTreeMap::from([
        ("kind", Cell::Text(docs::surface(snapshot, t.surface))),
        (
            "name",
            if t.name.is_empty() {
                Cell::Empty
            } else {
                Cell::Text(t.name.clone())
            },
        ),
        ("area", some(t.area)),
        ("length", some(t.length)),
        ("rooms", Cell::Text(rooms.join(", "))),
        (COUNT, Cell::Number(count_f64(t.rooms.len()))),
    ])
}

/// A column whose cells are made with its row.
const fn read(key: &'static str, measure: Measure, sum: bool) -> Column {
    col(key, measure, Edit::Read, sum, |_| Cell::Empty)
}

fn millimeters(v: f64) -> Cell {
    Cell::Number((v * 1000.0).round() / 1000.0)
}

/// The cells of a part of the runs.
fn part_values(snapshot: &Snapshot, p: &crate::fabrication::Part) -> BTreeMap<&'static str, Cell> {
    let (angle, radius) = match p.kind {
        PartKind::Straight
        | PartKind::Transition { .. }
        | PartKind::Tee { .. }
        | PartKind::Coupling => (Cell::Empty, Cell::Empty),
        PartKind::Elbow { angle, radius, .. } => (
            Cell::Number((angle.to_degrees() * 10.0).round() / 10.0),
            millimeters(radius),
        ),
    };
    let count = count_f64(p.count);
    BTreeMap::from([
        ("mark", Cell::Text(p.mark.clone())),
        ("kind", Cell::Text(docs::part_kind(snapshot, p))),
        ("section", Cell::Text(p.size_text())),
        ("length", millimeters(p.length)),
        ("angle", angle),
        ("radius", radius),
        (COUNT, Cell::Number(count)),
        ("total_length", millimeters(p.length * count)),
        (
            "area",
            p.sheet()
                .map_or(Cell::Empty, |a| Cell::Number(cents(a * count))),
        ),
        ("host", Cell::Text(run_names(snapshot, &p.runs))),
    ])
}

/// The rows of the cut list with the runs their pieces are for.
fn cut_list(
    snapshot: &Snapshot,
    set: Option<ObjectId>,
) -> Vec<(BTreeMap<&'static str, Cell>, Vec<ObjectId>)> {
    let parts = crate::fabrication::parts(snapshot, set);
    crate::fabrication::bars(&parts)
        .into_iter()
        .take(MAX_ROWS)
        .zip(1..)
        .filter_map(|(bar, number)| {
            let mut pieces: Vec<(usize, usize)> = Vec::new();
            for piece in &bar.pieces {
                match pieces.last_mut() {
                    Some((last, n)) if last == piece => *n += 1,
                    _ => pieces.push((*piece, 1)),
                }
            }
            let text: Vec<String> = pieces
                .iter()
                .filter_map(|(k, n)| {
                    let p = parts.get(*k)?;
                    let times = if *n > 1 {
                        format!("{n} x ")
                    } else {
                        String::new()
                    };
                    Some(format!("{times}{} ({:.0} mm)", p.mark, p.length * 1000.0))
                })
                .collect();
            let mut runs: Vec<ObjectId> = pieces
                .iter()
                .filter_map(|(k, _)| parts.get(*k))
                .flat_map(|p| p.runs.iter().copied())
                .collect();
            runs.sort_unstable();
            runs.dedup();
            let cells = BTreeMap::from([
                ("position", Cell::Number(count_f64(number))),
                ("section", Cell::Text(parts.get(bar.like)?.size_text())),
                ("stock", Cell::Number(bar.stock)),
                ("pieces", Cell::Text(text.join(" + "))),
                (COUNT, Cell::Number(count_f64(bar.pieces.len()))),
                ("rest", millimeters(bar.rest)),
            ]);
            Some((cells, runs))
        })
        .collect()
}

/// The cells of a line of the bending schedule.
fn bar_values(snapshot: &Snapshot, p: &crate::rebar::Position) -> BTreeMap<&'static str, Cell> {
    let size = |k: usize| {
        p.bend
            .sizes
            .get(k)
            .copied()
            .flatten()
            .map_or(Cell::Empty, |v| Cell::Number(cents(v)))
    };
    let total = p.length * count_f64(p.bars);
    let steel = std::f64::consts::PI * p.diameter * p.diameter / 4.0 * crate::rebar::DENSITY;
    let hosts: Vec<String> = p
        .hosts
        .iter()
        .filter_map(|id| {
            let host = spatial::get(snapshot, *id)?;
            types::text(&host.values, 0).map(str::to_owned)
        })
        .collect();
    BTreeMap::from([
        ("position", Cell::Number(count_f64(p.number))),
        ("shape", Cell::Shape(p.bend.sketch())),
        ("shape_code", Cell::Text(p.bend.code.to_owned())),
        ("diameter", Cell::Number(p.diameter)),
        ("grade", Cell::Text(p.grade.name().to_uppercase())),
        ("bars", Cell::Number(count_f64(p.bars))),
        ("size_a", size(0)),
        ("size_b", size(1)),
        ("size_c", size(2)),
        ("length", Cell::Number(p.length)),
        ("total_length", Cell::Number(cents(total))),
        ("mass", Cell::Number(cents(total * steel))),
        ("host", Cell::Text(hosts.join(", "))),
        (COUNT, Cell::Number(count_f64(p.sets.len()))),
    ])
}

const WALL_COLUMNS: [Column; 12] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("type", Measure::Text, Edit::Field("type"), false, |s| {
        s.type_name()
    }),
    col("length", Measure::Length, Edit::Read, true, |s| {
        s.q(|q| q.length)
    }),
    col(
        "height",
        Measure::Length,
        Edit::Field("height"),
        false,
        |s| s.q(|q| q.height),
    ),
    col("thickness", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.width)
    }),
    col("side_area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.side_area)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("shared", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.shared_volume)
    }),
    col("gross_volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.gross_volume)
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
    STATUS_COLUMN,
];

const ROOM_COLUMNS: [Column; 24] = [
    BUILDING_COLUMN,
    col("number", Measure::Text, Edit::Field("number"), false, |s| {
        s.text(types::room::NUMBER)
    }),
    col("name", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(types::room::NAME)
    }),
    col(
        "department",
        Measure::Text,
        Edit::Field("department"),
        false,
        |s| s.text(types::room::DEPARTMENT),
    ),
    col(
        "fire_zone",
        Measure::Text,
        Edit::Field("fire_zone"),
        false,
        |s| s.text(types::room::FIRE_ZONE),
    ),
    col(
        "floor_finish",
        Measure::Text,
        Edit::Field("floor_finish"),
        false,
        |s| s.text(types::room::FLOOR_FINISH),
    ),
    col(
        "wall_finish",
        Measure::Text,
        Edit::Field("wall_finish"),
        false,
        |s| s.text(types::room::WALL_FINISH),
    ),
    col(
        "ceiling_finish",
        Measure::Text,
        Edit::Field("ceiling_finish"),
        false,
        |s| s.text(types::room::CEILING_FINISH),
    ),
    col(
        "base_finish",
        Measure::Text,
        Edit::Field("base_finish"),
        false,
        |s| s.text(types::room::BASE_FINISH),
    ),
    col("area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.net_area)
    }),
    col("gross_area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.gross_area)
    }),
    col("perimeter", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.perimeter)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("wall_area", Measure::Area, Edit::Read, true, |s| {
        s.finish(|f| f.walls)
    }),
    col("opening_area", Measure::Area, Edit::Read, true, |s| {
        s.finish(|f| f.openings)
    }),
    col("base_length", Measure::Length, Edit::Read, true, |s| {
        s.finish(|f| f.base)
    }),
    col("width", Measure::Length, Edit::Read, false, |s| {
        s.finish(|f| f.width)
    }),
    col("depth", Measure::Length, Edit::Read, false, |s| {
        s.finish(|f| f.depth)
    }),
    col("clear_width", Measure::Length, Edit::Read, false, |s| {
        s.finish(|f| f.clear)
    }),
    col("heating_pipe", Measure::Length, Edit::Read, true, |s| {
        s.heating(|h| h.length)
    }),
    col("heating_circuits", Measure::Count, Edit::Read, true, |s| {
        s.heating(|h| count_f64(h.circuits.len()))
    }),
    col("heating_output", Measure::Number, Edit::Read, true, |s| {
        s.heating(|h| h.output.round())
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
];

const AREA_COLUMNS: [Column; 7] = [
    col("name", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(types::area::NAME)
    }),
    col("scheme", Measure::Text, Edit::Read, false, |s| s.scheme()),
    col("usage", Measure::Text, Edit::Field("usage"), false, |s| {
        s.text(types::area::USAGE)
    }),
    col("area", Measure::Area, Edit::Read, true, |s| {
        s.area_entry(crate::area::Entry::square_meters)
    }),
    col("perimeter", Measure::Length, Edit::Read, false, |s| {
        s.area_entry(crate::area::Entry::perimeter)
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
];

const CIRCUIT_COLUMNS: [Column; 15] = [
    col("panel", Measure::Text, Edit::Read, false, |s| {
        s.circuit(|c, _, panel| Cell::Text(panel(c)))
    }),
    col("slot", Measure::Count, Edit::Read, false, |s| {
        s.circuit(|c, _, _| Cell::Number(f64::from(c.slot)))
    }),
    col("phase", Measure::Text, Edit::Read, false, |s| {
        s.circuit(|_, t, _| Cell::Text(t.phase.to_owned()))
    }),
    col("name", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(types::circuit::NAME)
    }),
    col("load", Measure::Number, Edit::Read, true, |s| {
        s.circuit(|_, t, _| Cell::Number(t.va))
    }),
    col("demand", Measure::Number, Edit::Read, true, |s| {
        s.circuit(|_, t, _| Cell::Number(t.demand.round()))
    }),
    col("voltage", Measure::Number, Edit::Read, false, |s| {
        s.circuit(|_, t, _| Cell::Number(t.volts))
    }),
    col("current", Measure::Number, Edit::Read, false, |s| {
        s.circuit(|_, t, _| Cell::Number((t.amperes * 100.0).round() / 100.0))
    }),
    col("breaker", Measure::Number, Edit::Read, false, |s| {
        s.circuit(|c, _, _| Cell::Number(c.breaker))
    }),
    col("curve", Measure::Text, Edit::Read, false, |s| {
        s.circuit(|c, _, _| Cell::Text(c.curve.name().to_owned()))
    }),
    col("residual", Measure::Number, Edit::Read, false, |s| {
        s.circuit(|c, _, _| {
            if c.residual > 0.0 {
                Cell::Number(c.residual)
            } else {
                Cell::Empty
            }
        })
    }),
    col("wire", Measure::Number, Edit::Read, false, |s| {
        s.circuit(|c, _, _| Cell::Number(c.wire))
    }),
    col("length", Measure::Length, Edit::Read, false, |s| {
        s.circuit(|_, t, _| Cell::Number(t.length))
    }),
    col("drop", Measure::Number, Edit::Read, false, |s| {
        s.circuit(|_, t, _| Cell::Number((t.drop_percent * 100.0).round() / 100.0))
    }),
    COUNT_COLUMN,
];

const MASS_COLUMNS: [Column; 6] = [
    col("name", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(types::mass::NAME)
    }),
    col("height", Measure::Length, Edit::Read, false, |s| {
        types::meters(&s.object.values, types::mass::HEIGHT).map_or(Cell::Empty, Cell::Number)
    }),
    col("area", Measure::Area, Edit::Read, true, |s| s.mass_area()),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.mass_volume()
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
];

const SLAB_COLUMNS: [Column; 10] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("type", Measure::Text, Edit::Field("type"), false, |s| {
        s.type_name()
    }),
    col("thickness", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.width)
    }),
    col("area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.net_area.or(q.gross_area))
    }),
    col("perimeter", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.perimeter)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("shared", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.shared_volume)
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
    STATUS_COLUMN,
];

const PATH_COLUMNS: [Column; 9] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("length", Measure::Length, Edit::Read, true, |s| {
        s.q(|q| q.length)
    }),
    col("width", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.width)
    }),
    col("height", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.height)
    }),
    col("area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.net_area)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
    STATUS_COLUMN,
];

const COMPONENT_COLUMNS: [Column; 11] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("type", Measure::Text, Edit::Read, false, |s| s.type_name()),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
    col("outdoor", Measure::Text, Edit::Read, false, |s| s.outdoor()),
    col("serial", Measure::Text, Edit::Read, false, |s| {
        s.upkeep(|u| Some(u.serial).filter(|t| !t.is_empty()))
    }),
    col("installed", Measure::Text, Edit::Read, false, |s| {
        s.upkeep(|u| u.installed)
    }),
    col("warranty", Measure::Text, Edit::Read, false, |s| {
        s.upkeep(|u| u.warranty)
    }),
    col("last_service", Measure::Text, Edit::Read, false, |s| {
        s.upkeep(|u| u.last)
    }),
    col("next_service", Measure::Text, Edit::Read, false, |s| {
        s.upkeep(|u| u.next_text())
    }),
    STATUS_COLUMN,
];

const RUN_COLUMNS: [Column; 9] = [
    col("mark", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(0)
    }),
    col("length", Measure::Length, Edit::Read, true, |s| {
        s.q(|q| q.length)
    }),
    col("width", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.width)
    }),
    col("height", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.height)
    }),
    col("side_area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.side_area)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
    STATUS_COLUMN,
];

const SHEET_COLUMNS: [Column; 8] = [
    col("number", Measure::Text, Edit::Field("number"), false, |s| {
        s.text(types::sheet::NUMBER)
    }),
    col("name", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(types::sheet::NAME)
    }),
    col("date", Measure::Text, Edit::Field("date"), false, |s| {
        s.text(types::sheet::DATE)
    }),
    col("paper", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_sheet, "paper")
    }),
    col("scale", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_sheet, "scale")
    }),
    col("revision", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_sheet, "revision")
    }),
    col("title_block", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_sheet, "title_block")
    }),
    COUNT_COLUMN,
];

const VIEW_COLUMNS: [Column; 6] = [
    col("name", Measure::Text, Edit::Field("name"), false, |s| {
        s.text(types::plan_view::NAME)
    }),
    col("kind", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_view, "kind")
    }),
    col("scale", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_view, "scale")
    }),
    col("sheet", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_view, "sheet")
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    COUNT_COLUMN,
];

const REVISION_COLUMNS: [Column; 6] = [
    col("number", Measure::Text, Edit::Read, false, |s| {
        s.text(types::revision::NUMBER)
    }),
    col("date", Measure::Text, Edit::Read, false, |s| {
        s.text(types::revision::DATE)
    }),
    col("description", Measure::Text, Edit::Read, false, |s| {
        s.text(types::revision::DESCRIPTION)
    }),
    col("issued", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_revision, "issued")
    }),
    col("sheet", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_revision, "sheet")
    }),
    COUNT_COLUMN,
];

const SET_COLUMNS: [Column; 11] = [
    col("mark", Measure::Text, Edit::Read, false, |s| s.text(0)),
    col("set", Measure::Text, Edit::Read, false, |s| {
        Cell::Text(docs::sets_with(s.snapshot, s.object.id))
    }),
    col("kind", Measure::Text, Edit::Read, false, |s| {
        s.document(docs::of_element, "kind")
    }),
    col("type", Measure::Text, Edit::Read, false, |s| {
        if s.is(types::COLUMN) || s.is(types::BEAM) {
            s.named("section")
        } else {
            s.type_name()
        }
    }),
    col("storey", Measure::Text, Edit::Read, false, |s| s.storey()),
    col("length", Measure::Length, Edit::Read, true, |s| {
        s.q(|q| q.length)
    }),
    col("height", Measure::Length, Edit::Read, false, |s| {
        s.q(|q| q.height)
    }),
    col("area", Measure::Area, Edit::Read, true, |s| {
        s.q(|q| q.net_area)
    }),
    col("volume", Measure::Volume, Edit::Read, true, |s| {
        s.q(|q| q.net_volume)
    }),
    col("mass", Measure::Number, Edit::Read, true, |s| s.mass()),
    COUNT_COLUMN,
];

/// The columns of the bill of quantities; their values come from [`crate::work_item::lines`].
const BILL_COLUMNS: [Column; 11] = {
    const fn text(key: &'static str, field: &'static str) -> Column {
        col(key, Measure::Text, Edit::Field(field), false, |_| {
            Cell::Empty
        })
    }
    const fn number(key: &'static str, field: &'static str) -> Column {
        col(key, Measure::Number, Edit::Field(field), false, |_| {
            Cell::Empty
        })
    }
    [
        text("code", "name"),
        text("description", "description"),
        text("unit", "unit"),
        number("quantity", "quantity"),
        number("unit_price", "price"),
        col("amount", Measure::Number, Edit::Read, true, |_| Cell::Empty),
        text("chapter", "chapter"),
        text("source", "source"),
        text("measure", "measure"),
        text("filter", "filter"),
        number("factor", "factor"),
    ]
};

/// The columns of the material takeoff; their values come from [`takeoff`], not one element.
const MATERIAL_COLUMNS: [Column; 10] = [
    col("material", Measure::Text, Edit::Read, false, |_| {
        Cell::Empty
    }),
    col("class", Measure::Text, Edit::Read, false, |_| Cell::Empty),
    col("area", Measure::Area, Edit::Read, true, |_| Cell::Empty),
    col("volume", Measure::Volume, Edit::Read, true, |_| Cell::Empty),
    col("mass", Measure::Number, Edit::Read, true, |_| Cell::Empty),
    col("cost", Measure::Number, Edit::Read, true, |_| Cell::Empty),
    col("carbon", Measure::Number, Edit::Read, true, |_| Cell::Empty),
    col(COUNT, Measure::Count, Edit::Read, true, |_| Cell::Empty),
    // With the material as the first field, these two make a keynote legend.
    col("keynote", Measure::Text, Edit::Read, false, |_| Cell::Empty),
    col("description", Measure::Text, Edit::Read, false, |_| {
        Cell::Empty
    }),
];

/// What one material takes of the layered elements.
#[derive(Debug, Clone, PartialEq)]
pub struct Takeoff {
    /// The material's name; `Generic` for an element without layers.
    pub material: String,
    /// Its class, mass, cost and carbon come from the material record of this name.
    pub record: Material,
    /// The elements that use it.
    pub elements: Vec<ObjectId>,
    /// The face area of its layers in square meters.
    pub area: f64,
    /// The volume of its layers in cubic meters.
    pub volume: f64,
    /// The face area and the volume each element adds.
    pub shares: BTreeMap<ObjectId, [f64; 2]>,
}

/// The row of `material` in a takeoff, made at its first use.
fn row_of<'a>(
    out: &'a mut BTreeMap<String, Takeoff>,
    library: &Library,
    material: &str,
) -> &'a mut Takeoff {
    out.entry(crate::names::fold(material))
        .or_insert_with(|| Takeoff {
            record: library
                .get(material)
                .cloned()
                .unwrap_or_else(|| Material::guess(material)),
            material: material.to_owned(),
            elements: Vec::new(),
            area: 0.0,
            volume: 0.0,
            shares: BTreeMap::new(),
        })
}

impl Takeoff {
    /// Adds `area` and `volume` of the element `id`.
    fn add(&mut self, id: ObjectId, area: f64, volume: f64) {
        self.area += area;
        self.volume += volume;
        let share = self.shares.entry(id).or_default();
        share[0] += area;
        share[1] += volume;
    }
}

/// The regions of the sides of the wall `object` that have a material of their own: their area
/// goes to that material, and comes off the finish of that side (its outermost layer) as far as
/// the wall gave that row area: a row has the face of the wall once (`face`), so a wall of one
/// layer painted on both sides leaves nothing of its row and never less.
fn paint(
    snapshot: &Snapshot,
    object: &Object,
    layers: &[(String, f64)],
    face: f64,
    library: &Library,
    out: &mut BTreeMap<String, Takeoff>,
) {
    use crate::face_region::{Face, by_material};
    let solid = |l: &&(String, f64)| l.1 > 1.0e-9;
    let exterior = layers.iter().find(solid).map(|l| l.0.as_str());
    let interior = layers.iter().rev().find(solid).map(|l| l.0.as_str());
    // What this wall gave each row, and has not lost to a region yet.
    let mut given: BTreeMap<String, f64> = BTreeMap::new();
    for (side, finish) in [(Face::Exterior, exterior), (Face::Interior, interior)] {
        let finish = match finish {
            Some("") => "Generic",
            Some(name) => name,
            None => continue,
        };
        let key = crate::names::fold(finish);
        for (material, area) in by_material(snapshot, object, side) {
            let left = given.entry(key.clone()).or_insert(face);
            let off = area.min(*left).max(0.0);
            *left -= off;
            if let Some(row) = out.get_mut(&key) {
                row.add(object.id, -off, 0.0);
            }
            let row = row_of(out, library, &material);
            if row.elements.last() != Some(&object.id) {
                row.elements.push(object.id);
            }
            row.add(object.id, area, 0.0);
        }
    }
}

/// The material takeoff of the walls, floors, ceilings and roofs, by material name. The volume
/// of an element is shared among its layers by their thickness, so the shares add up to it.
#[must_use]
pub fn takeoff(snapshot: &Snapshot) -> Vec<Takeoff> {
    let library = Library::of(snapshot);
    let mut out: BTreeMap<String, Takeoff> = BTreeMap::new();
    let keys = [
        WALL,
        crate::types::FLOOR,
        crate::types::CEILING,
        crate::types::ROOF,
    ];
    for key in keys {
        for object in spatial::objects(snapshot, key) {
            let Some(q) = quantity::of(snapshot, &object) else {
                continue;
            };
            let layers: Vec<(String, f64)> = et::type_of_object(snapshot, &object)
                .and_then(|(_, t)| et::Layers::from_values(&t.values))
                .map(|l| {
                    l.layers
                        .into_iter()
                        .map(|l| (l.material.trim().to_owned(), l.thickness))
                        .collect()
                })
                .unwrap_or_else(|| vec![(String::new(), q.width.unwrap_or(0.0))]);
            let total: f64 = layers.iter().map(|l| l.1).sum();
            if total <= 1.0e-9 {
                continue;
            }
            // A roof has no net volume: its sloped surface times the thickness.
            let area = q.net_area.or(q.gross_area);
            let Some(volume) = q.net_volume.or_else(|| area.map(|a| a * total)) else {
                continue;
            };
            // A wall's face area with its openings out.
            let face = if key == WALL {
                volume / total
            } else {
                area.unwrap_or(volume / total)
            };
            for (name, thickness) in &layers {
                if *thickness <= 1.0e-9 {
                    continue;
                }
                let name = if name.is_empty() { "Generic" } else { name };
                let row = row_of(&mut out, &library, name);
                if row.elements.last() != Some(&object.id) {
                    row.elements.push(object.id);
                    row.add(object.id, face, 0.0);
                }
                row.add(object.id, 0.0, volume * thickness / total);
            }
            if key == WALL {
                paint(snapshot, &object, &layers, face, &library, &mut out);
            }
        }
    }
    out.into_values().collect()
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Takeoff {
    fn values(&self) -> BTreeMap<&'static str, Cell> {
        let mass = self.volume * self.record.density;
        BTreeMap::from([
            ("material", Cell::Text(self.material.clone())),
            ("class", Cell::Text(self.record.class.name().to_owned())),
            ("area", Cell::Number(self.area)),
            ("volume", Cell::Number(self.volume)),
            ("mass", Cell::Number(cents(mass))),
            (
                "cost",
                Cell::Number(cents(self.volume * self.record.unit_cost)),
            ),
            (
                "carbon",
                Cell::Number(cents(mass * self.record.carbon_factor)),
            ),
            (COUNT, Cell::Number(count_f64(self.elements.len()))),
            ("keynote", Cell::Text(self.record.keynote.clone())),
            ("description", Cell::Text(self.record.description.clone())),
        ])
    }
}

/// The built-in field `key` of `category`.
#[must_use]
pub fn column(category: Category, key: &str) -> Option<&'static Column> {
    category.columns().iter().find(|c| c.key == key)
}

/// The value of one cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// No value: the element does not have the measure, or the field is not set.
    Empty,
    /// A text.
    Text(String),
    /// A number in base units.
    Number(f64),
    /// A truth value.
    Bool(bool),
    /// A calculated field that failed: the error code.
    Error(String),
    /// A sketch: a line in a box three wide and one high, from its lower left.
    Shape(Vec<[f64; 2]>),
}

impl Cell {
    /// The cell as a formula reads it; an empty cell is zero, empty or false by its column.
    fn to_solve(&self, measure: Measure) -> SolveValue {
        match (self, measure) {
            (Self::Number(v), _) => number(*v),
            (Self::Text(t), _) => SolveValue::text(t.as_str()),
            (Self::Bool(b), _) => SolveValue::Bool(*b),
            (_, Measure::Text) => SolveValue::text(""),
            (_, Measure::Bool) => SolveValue::Bool(false),
            _ => number(0.0),
        }
    }

    /// The cell as text, for grouping and for keys of equal rows.
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            Self::Empty | Self::Shape(_) => String::new(),
            Self::Text(t) | Self::Error(t) => t.clone(),
            Self::Number(v) => plain(*v),
            Self::Bool(b) => b.to_string(),
        }
    }
}

fn number(v: f64) -> SolveValue {
    SolveValue::Number(Quantity::new(v, Dimension::NONE))
}

/// A number with at most six decimals and no trailing zeros.
#[must_use]
pub fn plain(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 {
        "0".to_owned()
    } else {
        r.to_string()
    }
}

/// A calculated field of a schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct Calculated {
    /// The key and heading; a formula identifier that no built-in field of the category has.
    pub key: String,
    /// The formula, in canonical text.
    pub formula: String,
    /// The result: [`DataType::Number`], [`DataType::Text`] or [`DataType::Boolean`].
    pub data: DataType,
}

/// One column of a schedule as stored: a built-in field (`calculated` is `None`) or a
/// calculated one.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The key.
    pub key: String,
    /// The calculation, for a calculated field.
    pub calculated: Option<Calculated>,
}

impl Field {
    /// A built-in field.
    #[must_use]
    pub fn built_in(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            calculated: None,
        }
    }

    /// A calculated field.
    #[must_use]
    pub fn calculated(key: &str, formula: &str, data: DataType) -> Self {
        Self {
            key: key.to_owned(),
            calculated: Some(Calculated {
                key: key.to_owned(),
                formula: formula.to_owned(),
                data,
            }),
        }
    }

    fn value(&self) -> Value {
        let c = self.calculated.as_ref();
        Value::Record(vec![
            Some(Value::String(self.key.clone())),
            c.map(|c| Value::String(c.formula.clone())),
            c.map(|c| Value::Enum(c.data.code())),
        ])
    }
}

/// How a cell stands out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    /// The color of the text.
    pub text: Option<Color>,
    /// The color behind it.
    pub background: Option<Color>,
    /// Bold text.
    pub bold: bool,
}

/// A color rule: the rows for which `when` is true look like `look`, in one column or whole
/// (AB-SCHED-004). A later rule wins over an earlier one.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The formula over the fields' keys.
    pub when: String,
    /// The key of the column; the whole row without one.
    pub column: Option<String>,
    /// The look.
    pub look: Look,
}

impl Rule {
    fn of(value: &Value) -> Option<Self> {
        let Value::Record(r) = value else { return None };
        let color = |at: usize| match r.get(at) {
            Some(Some(Value::Color(c))) => Some(c.rgba),
            _ => None,
        };
        Some(Self {
            when: types::text(r, 0)?.to_owned(),
            column: types::text(r, 1).map(str::to_owned),
            look: Look {
                text: color(2),
                background: color(3),
                bold: matches!(r.get(4), Some(Some(Value::Bool(true)))),
            },
        })
    }

    fn value(&self) -> Value {
        let color = |rgba| Value::Color(Box::new(arc_doc::ColorValue { rgba, source: None }));
        Value::Record(vec![
            Some(Value::String(self.when.clone())),
            self.column.clone().map(Value::String),
            self.look.text.map(color),
            self.look.background.map(color),
            Some(Value::Bool(self.look.bold)),
        ])
    }
}

/// The fields a schedule got after its first layout.
#[must_use]
pub fn rule_fields() -> Vec<FieldDecl> {
    let text = |name: &str, max: u64| {
        FieldDecl::new(name, ValueType::String).with_bound(Bound::Length { max })
    };
    let rule = ValueType::Record(vec![
        text("when", MAX_FORMULA),
        text("column", expr::MAX_IDENTIFIER as u64).optional(),
        FieldDecl::new("text", ValueType::Color).optional(),
        FieldDecl::new("background", ValueType::Color).optional(),
        FieldDecl::new("bold", ValueType::Bool).with_default(Value::Bool(false)),
    ]);
    vec![
        FieldDecl::new("rules", ValueType::List(Box::new(rule)))
            .with_bound(Bound::Length {
                max: MAX_RULES as u64,
            })
            .optional()
            .in_aspect("data"),
    ]
}

/// The field a schedule got after its rules.
#[must_use]
pub fn set_fields() -> Vec<FieldDecl> {
    vec![
        FieldDecl::new("set", types::clearing_reference(types::SELECTION_SET))
            .optional()
            .in_aspect("data"),
    ]
}

/// The fields of a schedule that spreads a field over columns.
#[must_use]
pub fn across_fields() -> Vec<FieldDecl> {
    ["across", "across_sum"]
        .map(|name| {
            FieldDecl::new(name, ValueType::String)
                .optional()
                .with_bound(Bound::Length {
                    max: expr::MAX_IDENTIFIER as u64,
                })
                .in_aspect("data")
        })
        .to_vec()
}

/// The schedule stored in a record.
#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    /// The record's identifier.
    pub id: ObjectId,
    /// The name.
    pub name: String,
    /// The elements listed.
    pub category: Category,
    /// The columns, in order.
    pub fields: Vec<Field>,
    /// The filter formula; an element is listed when it is true.
    pub filter: Option<String>,
    /// The sort keys, a leading `-` for descending.
    pub sort: Vec<String>,
    /// The key of the grouping field.
    pub group: Option<String>,
    /// Whether every element has a row; else equal rows are aggregated with a count.
    pub itemized: bool,
    /// The color rules, in order.
    pub rules: Vec<Rule>,
    /// The selection set a schedule of members lists; every set without one.
    pub set: Option<ObjectId>,
    /// The key of the field whose values become columns, one for each: the storeys over the types
    /// of the walls, for example.
    pub across: Option<String>,
    /// The key of the column summed under each value; the elements are counted without one.
    pub across_sum: Option<String>,
}

impl Schedule {
    /// Whether the schedule names the phase status: then it lists demolished elements too.
    fn asks_status(&self) -> bool {
        self.fields.iter().any(|f| f.key == STATUS)
            || self.filter.as_deref().is_some_and(|f| f.contains(STATUS))
            || self.sort.iter().any(|k| k.ends_with(STATUS))
    }

    /// A schedule of `category` with its default fields, itemized.
    #[must_use]
    pub fn new(name: &str, category: Category) -> Self {
        Self {
            id: ObjectId::from_u128(0),
            name: name.trim().to_owned(),
            category,
            fields: category
                .default_fields()
                .iter()
                .map(|k| Field::built_in(k))
                .collect(),
            filter: None,
            sort: Vec::new(),
            group: None,
            itemized: true,
            rules: Vec::new(),
            set: None,
            across: None,
            across_sum: None,
        }
    }

    /// The schedule stored in `object`.
    #[must_use]
    pub fn of(object: &Object) -> Self {
        let v = &object.values;
        let fields = match v.get(field::FIELDS) {
            Some(Some(Value::List(items))) => items
                .iter()
                .take(MAX_FIELDS)
                .filter_map(|item| {
                    let Value::Record(r) = item else { return None };
                    let key = types::text(r, 0)?.to_owned();
                    let formula = types::text(r, 1);
                    let data = match r.get(2) {
                        Some(Some(Value::Enum(c))) => DataType::from_code(*c),
                        _ => DataType::Number,
                    };
                    Some(Field {
                        calculated: formula.map(|f| Calculated {
                            key: key.clone(),
                            formula: f.to_owned(),
                            data,
                        }),
                        key,
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let sort = match v.get(field::SORT) {
            Some(Some(Value::List(items))) => items
                .iter()
                .take(MAX_SORT)
                .filter_map(|i| match i {
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Self {
            id: object.id,
            name: types::text(v, field::NAME).unwrap_or_default().to_owned(),
            category: Category::of_field(v, field::CATEGORY),
            fields,
            filter: types::text(v, field::FILTER)
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            sort,
            group: types::text(v, field::GROUP)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            itemized: !matches!(v.get(field::ITEMIZED), Some(Some(Value::Bool(false)))),
            rules: match v.get(field::RULES) {
                Some(Some(Value::List(items))) => {
                    items.iter().take(MAX_RULES).filter_map(Rule::of).collect()
                }
                _ => Vec::new(),
            },
            set: match v.get(field::SET) {
                Some(Some(Value::Reference(id))) => Some(*id),
                _ => None,
            },
            across: key_at(v, field::ACROSS),
            across_sum: key_at(v, field::ACROSS_SUM),
        }
    }

    /// The values of the schedule's record.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let text = |t: &Option<String>| t.as_ref().map(|t| Value::String(t.clone()));
        vec![
            Some(Value::String(self.name.clone())),
            Some(Value::Enum(self.category.code())),
            (!self.fields.is_empty())
                .then(|| Value::List(self.fields.iter().map(Field::value).collect())),
            text(&self.filter),
            (!self.sort.is_empty())
                .then(|| Value::List(self.sort.iter().cloned().map(Value::String).collect())),
            text(&self.group),
            Some(Value::Bool(self.itemized)),
            (!self.rules.is_empty())
                .then(|| Value::List(self.rules.iter().map(Rule::value).collect())),
            self.set.map(Value::Reference),
            text(&self.across),
            text(&self.across_sum),
        ]
    }

    /// The problems of the definition: an unknown or repeated field, a formula that does not
    /// parse, a sort or group key that names no field.
    #[must_use]
    pub fn problems(&self) -> Vec<Error> {
        let mut out = Vec::new();
        let mut keys: BTreeSet<&str> = BTreeSet::new();
        if self.fields.len() > MAX_FIELDS
            || self.sort.len() > MAX_SORT
            || self.rules.len() > MAX_RULES
        {
            out.push(Error::new(codes::SCHEDULE_TOO_LARGE));
        }
        let bad_key = |key: &str| Error::new(codes::SCHEDULE_FIELD_UNKNOWN).with_arg("field", key);
        for f in &self.fields {
            if !keys.insert(f.key.as_str()) {
                out.push(
                    Error::new(codes::SCHEDULE_FIELD_DUPLICATE).with_arg("field", f.key.as_str()),
                );
            }
            match &f.calculated {
                None if column(self.category, &f.key).is_none() => out.push(bad_key(&f.key)),
                Some(c) => {
                    if expr::check_identifier(&c.key).is_err()
                        || column(self.category, &c.key).is_some()
                    {
                        out.push(bad_key(&c.key));
                    }
                    if !matches!(
                        c.data,
                        DataType::Number | DataType::Text | DataType::Boolean
                    ) {
                        out.push(
                            Error::new(codes::SCHEDULE_FORMULA_INVALID)
                                .with_arg("field", c.key.as_str()),
                        );
                    }
                    if let Err(e) = Formula::new(&c.formula, None) {
                        out.push(e.with_arg("field", c.key.as_str()));
                    }
                }
                None => {}
            }
        }
        if let Some(Err(e)) = self.filter.as_deref().map(|f| Formula::new(f, None)) {
            out.push(e.with_arg("field", "filter"));
        }
        for rule in &self.rules {
            if let Err(e) = Formula::new(&rule.when, None) {
                out.push(e.with_arg("field", "rules"));
            }
            // A rule may outlive its column; only a key that never was one is refused.
            if let Some(key) = &rule.column
                && expr::check_identifier(key).is_err()
            {
                out.push(bad_key(key));
            }
        }
        // Sort and group read any built-in field and any calculated field shown.
        let known = |key: &str| {
            column(self.category, key).is_some()
                || self
                    .fields
                    .iter()
                    .any(|f| f.calculated.is_some() && f.key == key)
        };
        for key in self
            .sort
            .iter()
            .map(|k| k.strip_prefix('-').unwrap_or(k))
            .chain(self.group.as_deref())
            .chain(self.across.as_deref())
            .chain(self.across_sum.as_deref())
        {
            if !known(key) {
                out.push(bad_key(key));
            }
        }
        out
    }
}

/// The problems of the schedule record `object`, for the model's commit validator.
#[must_use]
pub fn problems(object: &Object) -> Vec<Error> {
    Schedule::of(object).problems()
}

/// Every schedule of the document, by name.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Schedule> {
    let mut found: Vec<Arc<Object>> = spatial::objects(snapshot, SCHEDULE);
    found.sort_by(|a, b| {
        crate::names::fold(types::text(&a.values, 0).unwrap_or_default())
            .cmp(&crate::names::fold(
                types::text(&b.values, 0).unwrap_or_default(),
            ))
            .then(a.id.cmp(&b.id))
    });
    found.iter().map(|o| Schedule::of(o)).collect()
}

fn key_at(values: &[Option<Value>], at: usize) -> Option<String> {
    types::text(values, at)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// The declaration of the record's fields.
#[must_use]
pub fn fields() -> Vec<FieldDecl> {
    let text = |name: &str, max: u64| {
        FieldDecl::new(name, ValueType::String).with_bound(Bound::Length { max })
    };
    let calculated = ValueType::Record(vec![
        text("key", expr::MAX_IDENTIFIER as u64),
        text("formula", MAX_FORMULA).optional(),
        FieldDecl::new(
            "data",
            ValueType::Enum(
                [DataType::Number, DataType::Text, DataType::Boolean]
                    .iter()
                    .map(|d| EnumVariant::new(d.name(), d.code()))
                    .collect(),
            ),
        )
        .optional(),
    ]);
    vec![
        types::name_field("identity"),
        FieldDecl::new(
            "category",
            ValueType::Enum(
                Category::ALL
                    .iter()
                    .map(|c| EnumVariant::new(c.name(), c.code()))
                    .collect(),
            ),
        )
        .in_aspect("data"),
        FieldDecl::new("fields", ValueType::List(Box::new(calculated)))
            .with_bound(Bound::Length {
                max: MAX_FIELDS as u64,
            })
            .optional()
            .in_aspect("data"),
        text("filter", MAX_FORMULA).optional().in_aspect("data"),
        FieldDecl::new("sort", ValueType::List(Box::new(ValueType::String)))
            .with_bound(Bound::Length {
                max: MAX_SORT as u64,
            })
            .optional()
            .in_aspect("data"),
        text("group", expr::MAX_IDENTIFIER as u64 + 1)
            .optional()
            .in_aspect("data"),
        FieldDecl::new("itemized", ValueType::Bool)
            .with_default(Value::Bool(true))
            .in_aspect("data"),
    ]
}

/// One column of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    /// The key.
    pub key: String,
    /// The value of the field spread over columns that it stands for; its name then.
    pub title: Option<String>,
    /// What it measures.
    pub measure: Measure,
    /// How its cells are edited; [`Edit::Read`] for every calculated field.
    pub edit: Edit,
    /// Whether it is a calculated field.
    pub calculated: bool,
    /// Whether the totals sum it.
    pub sum: bool,
}

/// One row of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The elements of the row: one when itemized, the equal ones when aggregated.
    pub elements: Vec<ObjectId>,
    /// The group the row is in, when the schedule groups.
    pub group: Option<String>,
    /// One cell per column.
    pub cells: Vec<Cell>,
    /// How each cell stands out, one per column; empty without color rules.
    pub looks: Vec<Look>,
}

/// The count and sums of the rows of one group or of the whole table.
#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    /// The group; `None` for the whole table.
    pub group: Option<String>,
    /// How many elements.
    pub count: usize,
    /// The sum of each summable column; `None` for the others.
    pub sums: Vec<Option<f64>>,
}

/// A schedule's derived table.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// The schedule's name.
    pub name: String,
    /// The category.
    pub category: Category,
    /// The columns.
    pub columns: Vec<TableColumn>,
    /// The rows, sorted, with the rows of a group together.
    pub rows: Vec<Row>,
    /// The totals of each group, in the order of the groups; empty without grouping.
    pub groups: Vec<Totals>,
    /// The totals of the whole table.
    pub total: Totals,
}

/// The rows of `category` before a schedule filters them: the identifier of each, its cells by
/// key and the elements it stands for. The rows that gather elements have stand-in identifiers.
/// Demolished elements are left out unless `demolished`.
pub(crate) fn source_rows(
    snapshot: &Snapshot,
    category: Category,
    set: Option<ObjectId>,
    demolished: bool,
) -> Vec<(ObjectId, BTreeMap<&'static str, Cell>, Vec<ObjectId>)> {
    // The bill and what is made of it choose for every work item themselves.
    let bill = matches!(
        category,
        Category::Bill | Category::PriceAnalysis | Category::Resources | Category::Payments
    );
    let standing = (!demolished && !bill)
        .then(|| crate::phase::standing(snapshot))
        .flatten();
    let snapshot = standing.as_ref().unwrap_or(snapshot);
    let language = spatial::language(snapshot).unwrap_or("en");
    if category == Category::Bill {
        return crate::work_item::lines(snapshot)
            .into_iter()
            .map(|l| (l.id, crate::work_item::cells(&l, language), vec![l.id]))
            .collect();
    }
    if category.gathers() {
        let lines: Vec<(BTreeMap<&'static str, Cell>, Vec<ObjectId>)> = match category {
            Category::Materials => takeoff(snapshot)
                .into_iter()
                .map(|t| (t.values(), t.elements))
                .collect(),
            Category::RunParts => crate::fabrication::parts(snapshot, set)
                .into_iter()
                .take(MAX_ROWS)
                .map(|p| (part_values(snapshot, &p), p.runs))
                .collect(),
            Category::CutList => cut_list(snapshot, set),
            Category::Hangers => crate::hanger::positions(snapshot)
                .into_iter()
                .take(MAX_ROWS)
                .map(|p| (hanger_values(snapshot, &p), p.runs))
                .collect(),
            Category::PriceAnalysis => crate::price_analysis::rows(snapshot, language),
            Category::Resources => crate::price_analysis::need_rows(snapshot, language),
            Category::Payments => crate::payment::cells(snapshot),
            Category::MemberCuts => crate::timber::cuts(snapshot)
                .into_iter()
                .take(MAX_ROWS)
                .map(|c| (member_values(snapshot, language, &c), vec![c.source]))
                .collect(),
            Category::Panels => crate::panels::rows(snapshot)
                .into_iter()
                .take(MAX_ROWS)
                .map(|r| (panel_values(snapshot, &r), vec![r.mass]))
                .collect(),
            Category::Tiles => crate::tiling::rows(snapshot)
                .into_iter()
                .take(MAX_ROWS)
                .map(|r| (tile_values(snapshot, &r), vec![r.id]))
                .collect(),
            Category::Formwork => crate::formwork::lines(snapshot)
                .into_iter()
                .take(MAX_ROWS)
                .map(|l| (formwork_values(snapshot, &l), vec![l.id]))
                .collect(),
            Category::Finishes => crate::finish::totals(snapshot)
                .into_iter()
                .map(|t| (finish_values(snapshot, &t), t.rooms))
                .collect(),
            _ => crate::rebar::positions(snapshot)
                .into_iter()
                .take(MAX_ROWS)
                .map(|p| (bar_values(snapshot, &p), p.sets))
                .collect(),
        };
        return lines
            .into_iter()
            .zip(1_u128..)
            .map(|((values, elements), n)| {
                let id = <ObjectId as arc_base::id::Identifier>::from_u128(n);
                (id, values, elements)
            })
            .collect();
    }
    let mut objects = if category == Category::Members {
        crate::selection::listed(snapshot, set)
    } else {
        spatial::objects(snapshot, category.element_key())
    };
    if category == Category::Views {
        objects.extend(spatial::objects(snapshot, types::MODEL_VIEW));
    }
    let finishes = if category == Category::Rooms {
        crate::finish::all(snapshot)
    } else {
        BTreeMap::new()
    };
    objects
        .into_iter()
        .take(MAX_ROWS)
        .map(|object| {
            let source = Source {
                snapshot,
                object: &object,
                quantities: quantity::of(snapshot, &object),
                finish: finishes.get(&object.id).copied(),
                heating: heating(snapshot, &object),
            };
            let values = category
                .columns()
                .iter()
                .map(|c| (c.key, (c.get)(&source)))
                .collect();
            (object.id, values, vec![object.id])
        })
        .collect()
}

/// The pipes in the floor of `object` when it is a heated room.
fn heating(snapshot: &Snapshot, object: &Object) -> Option<crate::floor_heating::Laid> {
    crate::floor_heating::Heating::of(object)?;
    let storey = object.header.owner?;
    let rooms = crate::room::of_storey(snapshot, storey);
    let entry = rooms.iter().find(|e| e.id == object.id)?;
    crate::floor_heating::of_room(snapshot, entry)
}

/// The cell of the column `key` of the room schedule for every room of `storey`.
pub(crate) fn room_cells(
    snapshot: &Snapshot,
    storey: ObjectId,
    key: &str,
) -> Vec<(ObjectId, Cell)> {
    let Some(column) = column(Category::Rooms, key) else {
        return Vec::new();
    };
    let finishes = crate::finish::of_storey(snapshot, storey);
    spatial::children(snapshot, ROOM, storey)
        .into_iter()
        .map(|object| {
            let source = Source {
                snapshot,
                object: &object,
                quantities: quantity::of(snapshot, &object),
                finish: finishes.get(&object.id).copied(),
                heating: heating(snapshot, &object),
            };
            (object.id, (column.get)(&source))
        })
        .collect()
}

/// The most values spread over columns.
const MAX_ACROSS: usize = 200;

/// The rows of `items` with the values of the field `across` spread over columns: one row for
/// each distinct set of cells of the text columns, under every value the sum of `sum` (or the
/// number of elements), and the sum of the row last.
fn spread(
    schedule: &Schedule,
    across: &str,
    columns: Vec<TableColumn>,
    items: &[(ObjectId, BTreeMap<&str, Cell>)],
    group_of: &dyn Fn(&BTreeMap<&str, Cell>) -> Option<String>,
) -> (Vec<TableColumn>, Vec<Row>) {
    // What is measured is under the values; the texts name the rows.
    let mut columns: Vec<TableColumn> = columns
        .into_iter()
        .filter(|c| matches!(c.measure, Measure::Text | Measure::Bool) && c.key != across)
        .collect();
    let named = columns.len();
    let value = |values: &BTreeMap<&str, Cell>| values.get(across).map_or(Cell::Empty, Cell::clone);
    let mut heads: Vec<Cell> = Vec::new();
    for (_, values) in items {
        let v = value(values);
        if heads.len() < MAX_ACROSS && !heads.contains(&v) {
            heads.push(v);
        }
    }
    heads.sort_by(|a, b| compare(Some(a), Some(b)));
    let measure = schedule
        .across_sum
        .as_deref()
        .map_or(Measure::Count, |key| {
            column(schedule.category, key).map_or(Measure::Number, |c| c.measure)
        });
    let title = |c: &Cell| match c {
        Cell::Empty => "\u{2013}".to_owned(),
        c => c.display(),
    };
    for (n, head) in heads.iter().map(title).chain([String::new()]).enumerate() {
        columns.push(TableColumn {
            key: if n == heads.len() {
                "total".to_owned()
            } else {
                format!("across_{n}")
            },
            title: (n < heads.len()).then_some(head),
            measure,
            edit: Edit::Read,
            calculated: true,
            sum: true,
        });
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (id, values) in items {
        let group = group_of(values);
        let cells: Vec<Cell> = columns
            .iter()
            .take(named)
            .map(|c| values.get(c.key.as_str()).cloned().unwrap_or(Cell::Empty))
            .collect();
        let at = *seen
            .entry(format!("{group:?}{cells:?}"))
            .or_insert(rows.len());
        if at == rows.len() {
            let empty = std::iter::repeat_n(Cell::Empty, heads.len() + 1);
            rows.push(Row {
                elements: Vec::new(),
                group,
                cells: cells.into_iter().chain(empty).collect(),
                looks: Vec::new(),
            });
        }
        let amount = match schedule.across_sum.as_deref().map(|key| values.get(key)) {
            None => 1.0,
            Some(Some(Cell::Number(v))) => *v,
            Some(_) => 0.0,
        };
        let head = heads.iter().position(|h| *h == value(values));
        if let Some(row) = rows.get_mut(at) {
            row.elements.push(*id);
            let under = head.map(|h| named + h);
            for k in under.into_iter().chain([named + heads.len()]) {
                if let Some(cell) = row.cells.get_mut(k) {
                    let so_far = if let Cell::Number(v) = cell { *v } else { 0.0 };
                    *cell = Cell::Number(so_far + amount);
                }
            }
        }
    }
    (columns, rows)
}

/// The table of `schedule` in `snapshot`: the elements of its category, filtered, sorted,
/// grouped and, unless itemized, aggregated, with the totals. Pure and deterministic.
///
/// # Errors
/// The error of a filter or calculated formula that cannot be evaluated is `solve.expr.*`; a
/// field that names no column is `ab.model.schedule_field_unknown`.
#[allow(
    clippy::too_many_lines,
    reason = "one pass per stage of the table, in order"
)]
pub fn table(snapshot: &Snapshot, schedule: &Schedule) -> Result<Table> {
    let category = schedule.category;
    let problem = schedule.problems().into_iter().next();
    if let Some(problem) = problem {
        return Err(problem);
    }
    // The measures of every key a formula may read: the built-in fields, then the calculated ones.
    let mut measures: Vec<(&str, Measure)> = category
        .columns()
        .iter()
        .map(|c| (c.key, c.measure))
        .collect();
    let calculated: Vec<&Calculated> = schedule
        .fields
        .iter()
        .filter_map(|f| f.calculated.as_ref())
        .collect();
    for c in &calculated {
        measures.push((c.key.as_str(), measure_of(c.data)));
    }
    let filter = schedule
        .filter
        .as_deref()
        .map(|f| Formula::new(f, None))
        .transpose()?;
    let formulas: Vec<Formula> = calculated
        .iter()
        .map(|c| Formula::new(&c.formula, None))
        .collect::<Result<_>>()?;

    let rules: Vec<(&Rule, Formula)> = schedule
        .rules
        .iter()
        .map(|r| Ok((r, Formula::new(&r.when, None)?)))
        .collect::<Result<_>>()?;

    // Every element's values by key; the filter and the sort read keys that are not shown.
    let mut items: Vec<(ObjectId, BTreeMap<&str, Cell>)> = Vec::new();
    // A row of a takeoff or a bending schedule stands for several elements, under a stand-in
    // identifier.
    let mut used: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let rows_of: Vec<(ObjectId, BTreeMap<&str, Cell>)> =
        source_rows(snapshot, category, schedule.set, schedule.asks_status())
            .into_iter()
            .map(|(id, values, elements)| {
                if category.gathers() {
                    used.insert(id, elements);
                }
                (id, values)
            })
            .collect();
    for (id, mut values) in rows_of {
        for (c, formula) in calculated.iter().zip(&formulas) {
            let cell = evaluate(formula, c.data, &values, &measures);
            values.insert(c.key.as_str(), cell);
        }
        if let Some(filter) = &filter {
            match filter.evaluate(&lookup(&values, &measures), DataType::Boolean)? {
                Evaluated::Bool(true) => {}
                _ => continue,
            }
        }
        items.push((id, values));
    }

    // Without a sort the rows follow the first two columns, so a mark list reads in order and
    // the circuits of a panel by their slots.
    let mut order: Vec<(&str, bool)> = schedule
        .sort
        .iter()
        .map(|k| {
            k.strip_prefix('-')
                .map_or((k.as_str(), false), |k| (k, true))
        })
        .collect();
    if order.is_empty() {
        order.extend(
            schedule
                .fields
                .iter()
                .take(2)
                .map(|f| (f.key.as_str(), false)),
        );
    }
    let group_of = |values: &BTreeMap<&str, Cell>| {
        schedule
            .group
            .as_deref()
            .map(|g| values.get(g).map(Cell::display).unwrap_or_default())
    };
    items.sort_by(|(ia, a), (ib, b)| {
        let mut ord = group_of(a)
            .map(|g| crate::names::fold(&g))
            .cmp(&group_of(b).map(|g| crate::names::fold(&g)));
        for (key, descending) in &order {
            let by = compare(a.get(key), b.get(key));
            ord = ord.then(if *descending { by.reverse() } else { by });
        }
        ord.then(ia.cmp(ib))
    });

    let columns: Vec<TableColumn> = schedule
        .fields
        .iter()
        .filter_map(|f| match &f.calculated {
            Some(c) => Some(TableColumn {
                key: c.key.clone(),
                title: None,
                measure: measure_of(c.data),
                edit: Edit::Read,
                calculated: true,
                sum: c.data == DataType::Number,
            }),
            None => column(category, &f.key).map(|c| TableColumn {
                key: c.key.to_owned(),
                title: None,
                measure: c.measure,
                edit: c.edit,
                calculated: false,
                sum: c.sum,
            }),
        })
        .collect();

    let mut columns = columns;
    let mut rows: Vec<Row> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let across = schedule.across.as_deref();
    if let Some(across) = across {
        (columns, rows) = spread(schedule, across, columns, &items, &group_of);
        items.clear();
    }
    for (id, values) in &items {
        let cells: Vec<Cell> = columns
            .iter()
            .map(|c| values.get(c.key.as_str()).cloned().unwrap_or(Cell::Empty))
            .collect();
        let group = group_of(values);
        if !schedule.itemized {
            let key = format!("{group:?}{cells:?}");
            if let Some(&at) = seen.get(&key) {
                rows[at].elements.push(*id);
                continue;
            }
            seen.insert(key, rows.len());
        }
        // Equal rows look like the first of them.
        let looks = looks(&rules, &columns, &lookup(values, &measures))?;
        rows.push(Row {
            elements: vec![*id],
            group,
            cells,
            looks,
        });
    }
    // An aggregated row counts its elements.
    for row in &mut rows {
        for (c, cell) in columns.iter().zip(&mut row.cells) {
            if c.key == COUNT && !c.calculated && !category.gathers() {
                *cell = Cell::Number(count_f64(row.elements.len()));
            }
        }
    }

    let totals = |group: Option<&str>| {
        let mut total = Totals {
            group: group.map(str::to_owned),
            count: 0,
            sums: columns.iter().map(|c| c.sum.then_some(0.0)).collect(),
        };
        for row in rows
            .iter()
            .filter(|r| group.is_none() || r.group.as_deref() == group)
        {
            total.count += row.elements.len();
            for ((c, cell), sum) in columns.iter().zip(&row.cells).zip(&mut total.sums) {
                if let (Some(sum), Cell::Number(v)) = (sum, cell) {
                    // The cells of an aggregated row are those of each of its elements.
                    let times = if across.is_some() || c.key == COUNT && !c.calculated {
                        1.0
                    } else {
                        count_f64(row.elements.len())
                    };
                    *sum += v * times;
                }
            }
        }
        total
    };
    let mut groups: Vec<Totals> = Vec::new();
    for row in &rows {
        if let Some(g) = row.group.as_deref()
            && !groups.iter().any(|t| t.group.as_deref() == Some(g))
        {
            groups.push(totals(Some(g)));
        }
    }
    let total = totals(None);
    for row in &mut rows {
        if category.gathers() {
            let ids = std::mem::take(&mut row.elements);
            row.elements = ids
                .iter()
                .filter_map(|id| used.remove(id))
                .flatten()
                .collect();
        }
    }
    Ok(Table {
        name: schedule.name.clone(),
        category,
        total,
        groups,
        columns,
        rows,
    })
}

#[allow(clippy::cast_precision_loss, reason = "a row count is far below 2^52")]
const fn count_f64(n: usize) -> f64 {
    n as f64
}

const fn measure_of(data: DataType) -> Measure {
    match data {
        DataType::Text => Measure::Text,
        DataType::Boolean => Measure::Bool,
        _ => Measure::Number,
    }
}

pub(crate) fn lookup<'a>(
    values: &'a BTreeMap<&str, Cell>,
    measures: &'a [(&str, Measure)],
) -> impl Fn(&str) -> Result<Option<SolveValue>> + 'a {
    move |name| {
        Ok(measures
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(k, m)| values.get(k).unwrap_or(&Cell::Empty).to_solve(*m)))
    }
}

fn evaluate(
    formula: &Formula,
    data: DataType,
    values: &BTreeMap<&str, Cell>,
    measures: &[(&str, Measure)],
) -> Cell {
    match formula.evaluate(&lookup(values, measures), data) {
        Ok(Evaluated::Number(v)) => Cell::Number(v),
        Ok(Evaluated::Text(t)) => Cell::Text(t),
        Ok(Evaluated::Bool(b)) => Cell::Bool(b),
        Err(e) => Cell::Error(e.code().to_owned()),
    }
}

/// Orders two cells: numbers by value, texts by their folded form, an empty cell first.
fn compare(a: Option<&Cell>, b: Option<&Cell>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(Cell::Number(x)), Some(Cell::Number(y))) => x.total_cmp(y),
        (Some(Cell::Empty) | None, Some(Cell::Empty) | None) => std::cmp::Ordering::Equal,
        (Some(Cell::Empty) | None, _) => std::cmp::Ordering::Less,
        (_, Some(Cell::Empty) | None) => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) => natural(
            &crate::names::fold(&x.display()),
            &crate::names::fold(&y.display()),
        ),
    }
}

/// Orders two texts so that runs of digits compare by value: `door 2` before `door 10`.
#[must_use]
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(d) = it.next_if(char::is_ascii_digit) {
                        digits.push(d);
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (da, db) = (run(&mut a), run(&mut b));
                let ord = da.len().cmp(&db.len()).then_with(|| da.cmp(&db));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The look of each cell of a row with the values `values`.
fn looks(
    rules: &[(&Rule, Formula)],
    columns: &[TableColumn],
    values: &dyn arc_solve::Names,
) -> Result<Vec<Look>> {
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = vec![Look::default(); columns.len()];
    for (rule, when) in rules {
        if !matches!(
            when.evaluate(values, DataType::Boolean)?,
            Evaluated::Bool(true)
        ) {
            continue;
        }
        for (column, look) in columns.iter().zip(&mut out) {
            if rule.column.as_ref().is_none_or(|key| *key == column.key) {
                look.text = rule.look.text.or(look.text);
                look.background = rule.look.background.or(look.background);
                look.bold |= rule.look.bold;
            }
        }
    }
    Ok(out)
}

/// The unit a column of `measure` is written in; `None` for a column without one.
#[must_use]
pub fn unit_of(units: &UnitSettings, measure: Measure) -> Option<&'static arc_base::Unit> {
    let kind = match measure {
        Measure::Length => UnitKind::Length,
        Measure::Area => UnitKind::Area,
        Measure::Volume => UnitKind::Volume,
        _ => return None,
    };
    units
        .format(kind)
        .and_then(|f| arc_base::Unit::by_name(f.unit.name).ok())
}

/// `value`, in base units, as written in a column of `measure`: in the project's unit with the
/// decimals and rounding of the plans, without the unit; a plain number for a column without one.
#[must_use]
pub fn number_text(units: &UnitSettings, measure: Measure, value: f64, separator: char) -> String {
    let kind = match measure {
        Measure::Length => Some(UnitKind::Length),
        Measure::Area => Some(UnitKind::Area),
        Measure::Volume => Some(UnitKind::Volume),
        _ => None,
    };
    kind.and_then(|k| units.format(k))
        .and_then(|mut format| {
            format.show_symbol = false;
            let quantity = arc_base::Quantity::new(value, format.unit.dimension);
            format.format(quantity, separator).ok()
        })
        .unwrap_or_else(|| plain(value).replace('.', &separator.to_string()))
}

/// The lines a spreadsheet export writes: the column keys with their units, one line per row and
/// the totals. Each cell is its text and whether it is a number: in the project's units, rounded
/// as on the plans, with a decimal point.
#[must_use]
pub fn export_lines(
    table: &Table,
    units: &UnitSettings,
    language: &str,
) -> Vec<Vec<(String, bool)>> {
    // The column names a sheet shows, in the same language.
    let name = |key: &str| crate::sheet_layout::header(key, language);
    let number = |i: usize, v: f64| {
        let measure = table.columns.get(i).map_or(Measure::Number, |c| c.measure);
        (number_text(units, measure, v, '.'), true)
    };
    let mut lines = vec![
        table
            .columns
            .iter()
            .map(|c| {
                let name = c.title.clone().unwrap_or_else(|| name(&c.key));
                match unit_of(units, c.measure) {
                    Some(u) => (format!("{name} ({})", u.symbol), false),
                    None => (name, false),
                }
            })
            .collect::<Vec<_>>(),
    ];
    for row in &table.rows {
        lines.push(
            row.cells
                .iter()
                .enumerate()
                .map(|(i, c)| match c {
                    Cell::Number(v) => number(i, *v),
                    other => (other.display(), false),
                })
                .collect(),
        );
    }
    if table.total.sums.iter().any(Option::is_some) {
        let mut cells: Vec<(String, bool)> = table
            .total
            .sums
            .iter()
            .enumerate()
            .map(|(i, s)| s.map_or((String::new(), false), |v| number(i, v)))
            .collect();
        if let Some(first) = cells.first_mut()
            && first.0.is_empty()
        {
            let turkish = language.to_ascii_lowercase().starts_with("tr");
            first.0 = String::from(if turkish { "Toplam" } else { "Total" });
        }
        lines.push(cells);
    }
    lines
}

/// The table as CSV (RFC 4180, `\r\n` line ends) behind a byte order mark: the lines of
/// [`export_lines`]. A text that a spreadsheet would read as a formula is prefixed with `'`.
#[must_use]
pub fn csv(table: &Table, units: &UnitSettings, language: &str) -> String {
    let mut out = String::from('\u{feff}');
    for line in export_lines(table, units, language) {
        for (i, (text, number)) in line.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let guard = if !number && text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                "'"
            } else {
                ""
            };
            if text.contains([',', '"', '\r', '\n']) {
                out.push('"');
                out.push_str(guard);
                out.push_str(&text.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(guard);
                out.push_str(text);
            }
        }
        out.push_str("\r\n");
    }
    out
}

/// The type kind of the elements of `category`, for editing the type behind a cell.
#[must_use]
pub fn type_kind(category: Category) -> Option<TypeKind> {
    TypeKind::of_instance_key(category.element_key())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quotes_and_defuses_formulas() {
        let table = Table {
            name: "t".into(),
            category: Category::Doors,
            columns: vec![TableColumn {
                title: None,
                key: "mark".into(),
                measure: Measure::Text,
                edit: Edit::Read,
                calculated: false,
                sum: false,
            }],
            rows: vec![
                Row {
                    elements: vec![],
                    group: None,
                    cells: vec![Cell::Text("=1+1".into())],
                    looks: Vec::new(),
                },
                Row {
                    elements: vec![],
                    group: None,
                    cells: vec![Cell::Text("a,\"b\"".into())],
                    looks: Vec::new(),
                },
            ],
            groups: Vec::new(),
            total: Totals {
                group: None,
                count: 2,
                sums: vec![None],
            },
        };
        assert_eq!(
            csv(&table, &UnitSettings::default(), "en"),
            "\u{feff}Mark\r\n'=1+1\r\n\"a,\"\"b\"\"\"\r\n"
        );
    }

    #[test]
    fn digits_compare_by_value() {
        assert_eq!(natural("door 2", "door 10"), std::cmp::Ordering::Less);
        assert_eq!(natural("d02", "d2"), std::cmp::Ordering::Equal);
        assert_eq!(natural("a", "b"), std::cmp::Ordering::Less);
    }

    #[test]
    fn plain_trims_the_decimals() {
        assert_eq!(plain(1.890_000_000_000_1), "1.89");
        assert_eq!(plain(3.0), "3");
        assert_eq!(plain(-0.000_000_1), "0");
    }

    #[test]
    fn a_new_schedule_has_valid_default_fields() {
        for c in Category::ALL {
            assert!(Schedule::new("s", c).problems().is_empty());
        }
    }
}
