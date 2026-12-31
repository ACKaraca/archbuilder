//! The family definition (ADR 0009, section 3): the authored data of one family, with its
//! validation and limits. Only authored data is here: the parsed trees, the evaluated planes,
//! solids and symbols are derived by [`super::eval`] and never stored.
//!
//! Forms are extrusions (straight, tapered, twisted or going over into a second profile), bodies
//! turned about the vertical axis and profiles carried along a path, each solid or void, between
//! reference planes or by a depth, in the frame of the family or in one of their own; profiles are
//! closed loops whose vertices are anchored to reference planes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use arc_base::{Error, ObjectId, Result};

use crate::error::codes;
use crate::expr::{self, DataType, Evaluated, Formula, Node, Stored};

/// Limits of one definition and of its text.
pub mod limits {
    /// Parameters (also the limit of variables per document).
    pub const PARAMETERS: usize = 1000;
    /// Types.
    pub const TYPES: usize = 5000;
    /// Reference planes.
    pub const PLANES: usize = 256;
    /// Profiles.
    pub const PROFILES: usize = 256;
    /// Vertices of one loop.
    pub const VERTICES: usize = 512;
    /// Forms.
    pub const FORMS: usize = 512;
    /// Holes of one form.
    pub const HOLES: usize = 64;
    /// Symbolic elements.
    pub const SYMBOLS: usize = 512;
    /// Test cases.
    pub const TESTS: usize = 256;
    /// Tables.
    pub const TABLES: usize = 64;
    /// Arrays and nested uses.
    pub const ARRAYS: usize = 256;
    /// Nested uses.
    pub const NESTED: usize = 256;
    /// Nesting depth of nested uses.
    pub const NESTING_DEPTH: usize = 8;
    /// Placed children (nested uses and array copies) in one instance.
    pub const PLACED_CHILDREN: usize = 10_000;
    /// Values one test case or type sets.
    pub const VALUES: usize = 1000;
    /// The bytes of a canonical text.
    pub const TEXT_BYTES: usize = 4 * 1024 * 1024;
    /// The lines of a canonical text.
    pub const LINES: usize = 100_000;
    /// The bytes of one line.
    pub const LINE_BYTES: usize = 4096;
    /// The bytes of one string value.
    pub const STRING_BYTES: usize = 2048;
}

coded! {
    /// The category of a family.
    Category {
        /// Furniture.
        #[default]
        Furniture = 0, "furniture";
        /// Casework.
        Casework = 1, "casework";
        /// Plumbing fixtures.
        PlumbingFixture = 2, "plumbing_fixture";
        /// Lighting fixtures.
        LightingFixture = 3, "lighting_fixture";
        /// Electrical equipment.
        ElectricalEquipment = 4, "electrical_equipment";
        /// Mechanical equipment.
        MechanicalEquipment = 5, "mechanical_equipment";
        /// Doors.
        Door = 6, "door";
        /// Windows.
        Window = 7, "window";
        /// Architectural columns.
        Column = 8, "column";
        /// Generic models.
        GenericModel = 9, "generic_model";
        /// Specialty equipment.
        SpecialtyEquipment = 10, "specialty_equipment";
        /// A profile family: closed or open 2D profiles used by edges, bands and mullions; it
        /// has no body of its own and is never placed.
        Profile = 11, "profile";
        /// Supply and return air terminals.
        AirTerminal = 12, "air_terminal";
        /// Dampers and other duct accessories.
        DuctAccessory = 13, "duct_accessory";
        /// Valves and other pipe accessories.
        PipeAccessory = 14, "pipe_accessory";
        /// Sprinkler heads.
        Sprinkler = 15, "sprinkler";
        /// Sockets and other electrical fixtures.
        ElectricalFixture = 16, "electrical_fixture";
        /// Switches of lights.
        LightingDevice = 17, "lighting_device";
        /// Data and communication outlets.
        DataDevice = 18, "data_device";
        /// Fire alarm detectors and sounders.
        FireAlarmDevice = 19, "fire_alarm_device";
        /// Walls of a free shape.
        Wall = 20, "wall";
        /// Floors of a free shape.
        Floor = 21, "floor";
        /// Roofs, shells and canopies.
        Roof = 22, "roof";
        /// Ceilings.
        Ceiling = 23, "ceiling";
        /// Stairs.
        Stair = 24, "stair";
        /// Ramps.
        Ramp = 25, "ramp";
        /// Railings and parapets.
        Railing = 26, "railing";
        /// Study volumes.
        Mass = 27, "mass";
        /// Plants.
        Planting = 28, "planting";
        /// Things of the site.
        Site = 29, "site";
        /// Paving, curbs and garden walls.
        Paving = 30, "paving";
        /// Things of a parking area.
        Parking = 31, "parking";
        /// Signs and lettering.
        Signage = 32, "signage";
        /// Load-bearing columns.
        StructuralColumn = 33, "structural_column";
        /// Beams, girders and braces.
        Beam = 34, "beam";
        /// Foundations.
        Foundation = 35, "foundation";
        /// Joints of steel, timber and precast members.
        StructuralConnection = 36, "structural_connection";
        /// Scaffolds, props and other temporary works.
        TemporaryWork = 37, "temporary_work";
        /// Machines of professional kitchens.
        KitchenEquipment = 38, "kitchen_equipment";
        /// Medical equipment.
        MedicalEquipment = 39, "medical_equipment";
        /// Fire extinguishers, hydrants and hose cabinets.
        FireEquipment = 40, "fire_equipment";
        /// Tanks, pumps and heaters of the water supply.
        PlumbingEquipment = 41, "plumbing_equipment";
        /// Bends, branches and transitions of ducts.
        DuctFitting = 42, "duct_fitting";
        /// Bends and branches of pipes.
        PipeFitting = 43, "pipe_fitting";
        /// Bends and branches of cable trays and conduits.
        CableFitting = 44, "cable_fitting";
        /// Thermostats, sensors and controllers.
        ControlDevice = 45, "control_device";
        /// Intercoms, telephones and call points.
        CommunicationDevice = 46, "communication_device";
        /// Cameras, readers and intrusion detectors.
        SecurityDevice = 47, "security_device";
        /// Screens, projectors and loudspeakers.
        AudioVisualDevice = 48, "audio_visual_device";
    }
}

coded! {
    /// How an array lays out its copies.
    ArrayKind {
        /// Along an axis at a spacing.
        #[default]
        Linear = 0, "linear";
        /// About the vertical axis through a point, over an angle.
        Radial = 1, "radial";
    }
}

coded! {
    /// What hosts a family.
    Hosting {
        /// Freestanding.
        #[default]
        None = 0, "none";
        /// A wall.
        Wall = 1, "wall";
        /// A floor.
        Floor = 2, "floor";
        /// A ceiling.
        Ceiling = 3, "ceiling";
        /// A roof.
        Roof = 4, "roof";
        /// A face.
        Face = 5, "face";
        /// A work plane.
        WorkPlane = 6, "work_plane";
    }
}

coded! {
    /// Where a parameter's value is set.
    Scope {
        /// On the type.
        #[default]
        Type = 0, "type";
        /// On each instance.
        Instance = 1, "instance";
    }
}

coded! {
    /// Whether a parameter drives geometry or reports a value measured from it.
    Role {
        /// Drives geometry; evaluated before it.
        #[default]
        Driving = 0, "driving";
        /// Reports a measure of the evaluated geometry (`solid_volume`, `size_x`, `size_y`,
        /// `size_z`); read-only.
        Reporting = 1, "reporting";
    }
}

coded! {
    /// An axis of the family's frame; a reference plane is perpendicular to its axis.
    Axis {
        /// Left to right.
        #[default]
        X = 0, "x";
        /// Front to back.
        Y = 1, "y";
        /// Bottom to top.
        Z = 2, "z";
    }
}

coded! {
    /// The orientation role of a reference plane.
    PlaneRole {
        /// No role.
        #[default]
        None = 0, "none";
        /// Left.
        Left = 1, "left";
        /// Right.
        Right = 2, "right";
        /// Front.
        Front = 3, "front";
        /// Back.
        Back = 4, "back";
        /// Top.
        Top = 5, "top";
        /// Bottom.
        Bottom = 6, "bottom";
        /// Center.
        Center = 7, "center";
    }
}

coded! {
    /// The kind of a form.
    FormKind {
        /// Adds material.
        #[default]
        Solid = 0, "solid";
        /// Subtracts from the family's solids.
        Void = 1, "void";
    }
}

coded! {
    /// The view orientation of visibility and symbols.
    ViewKind {
        /// Plan.
        #[default]
        Plan = 0, "plan";
        /// Front.
        Front = 1, "front";
        /// Back.
        Back = 2, "back";
        /// Left.
        Left = 3, "left";
        /// Right.
        Right = 4, "right";
        /// Three-dimensional views.
        ThreeD = 5, "3d";
    }
}

coded! {
    /// A detail level.
    Detail {
        /// Low.
        #[default]
        Low = 0, "low";
        /// Medium.
        Medium = 1, "medium";
        /// High.
        High = 2, "high";
    }
}

coded! {
    /// The kind of a symbolic element.
    SymbolKind {
        /// A line (open polyline with arcs).
        #[default]
        Line = 0, "line";
        /// A filled region.
        Region = 1, "region";
        /// A masking region.
        Mask = 2, "mask";
    }
}

macro_rules! parse_name {
    ($($t:ident),*) => { $(impl $t {
        /// The variant named `name`.
        #[must_use]
        pub fn parse(name: &str) -> Option<Self> {
            Self::ALL.into_iter().find(|v| v.name() == name)
        }
    })* };
}
parse_name!(
    Category, Discipline, Hosting, Scope, Role, Axis, PlaneRole, FormKind, ViewKind, Detail,
    SymbolKind, ArrayKind
);

coded! {
    /// The field of work a category belongs to.
    Discipline {
        /// Architecture.
        #[default]
        Architecture = 0, "architecture";
        /// Structure.
        Structure = 1, "structure";
        /// Heating, cooling and ventilation.
        Mechanical = 2, "mechanical";
        /// Electricity, light and data.
        Electrical = 3, "electrical";
        /// Water, waste water, gas and sprinklers.
        Piping = 4, "piping";
    }
}

impl Category {
    /// The field of work the category is found under.
    #[must_use]
    pub const fn discipline(self) -> Discipline {
        match self {
            Self::StructuralColumn
            | Self::Beam
            | Self::Foundation
            | Self::StructuralConnection
            | Self::TemporaryWork => Discipline::Structure,
            Self::MechanicalEquipment
            | Self::AirTerminal
            | Self::DuctAccessory
            | Self::DuctFitting
            | Self::ControlDevice => Discipline::Mechanical,
            Self::LightingFixture
            | Self::ElectricalEquipment
            | Self::ElectricalFixture
            | Self::LightingDevice
            | Self::DataDevice
            | Self::FireAlarmDevice
            | Self::CableFitting
            | Self::CommunicationDevice
            | Self::SecurityDevice
            | Self::AudioVisualDevice => Discipline::Electrical,
            Self::PlumbingFixture
            | Self::PlumbingEquipment
            | Self::PipeAccessory
            | Self::PipeFitting
            | Self::FireEquipment
            | Self::Sprinkler => Discipline::Piping,
            _ => Discipline::Architecture,
        }
    }

    /// Whether an element can be modeled in place with it: a profile has no body, and a door or a
    /// window stands in a wall.
    #[must_use]
    pub const fn in_place(self) -> bool {
        !matches!(self, Self::Profile | Self::Door | Self::Window)
    }
}

impl Axis {
    /// The in-plane axes of a plane perpendicular to this one: the profile frame `(u, v)` with
    /// `u x v` along this axis.
    #[must_use]
    pub const fn plane_axes(self) -> (Self, Self) {
        match self {
            Self::X => (Self::Y, Self::Z),
            Self::Y => (Self::Z, Self::X),
            Self::Z => (Self::X, Self::Y),
        }
    }
}

impl ViewKind {
    /// The model axes a symbol of this view is drawn on, `(u, v)`; `None` for 3D.
    #[must_use]
    pub const fn axes(self) -> Option<(Axis, Axis)> {
        match self {
            Self::Plan => Some((Axis::X, Axis::Y)),
            Self::Front | Self::Back => Some((Axis::X, Axis::Z)),
            Self::Left | Self::Right => Some((Axis::Y, Axis::Z)),
            Self::ThreeD => None,
        }
    }
}

/// The flag of a family that belongs to one element modeled in place (AB-FAM-003).
pub const IN_PLACE: &str = "in_place";

/// The behavior flags a header may carry (AB-FAM-021).
pub const FLAGS: [&str; 5] = [
    "always_vertical",
    IN_PLACE,
    "room_calculation_point",
    "shared",
    "work_plane_based",
];

/// A version `major.minor.patch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Version {
    /// Major: parameters removed, retyped, or hosting changed.
    pub major: u32,
    /// Minor: parameters added.
    pub minor: u32,
    /// Patch: geometry or metadata only.
    pub patch: u32,
}

impl Version {
    /// A version from `major.minor.patch`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let n = |s: &str| {
            (!s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse().ok())
                .flatten()
        };
        Some(Self {
            major: n(a)?,
            minor: n(b)?,
            patch: n(c)?,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The header of a definition.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// The stable identifier.
    pub id: ObjectId,
    /// The version.
    pub version: Version,
    /// The name.
    pub name: String,
    /// The category.
    pub category: Category,
    /// The hosting kind.
    pub hosting: Hosting,
    /// Behavior flags, from [`FLAGS`].
    pub flags: BTreeSet<String>,
    /// The IFC entity (empty: the default of the category).
    pub ifc_entity: String,
    /// The IFC predefined type.
    pub ifc_type: String,
    /// The version of the function set the definition needs.
    pub functions: (u32, u32),
    /// Where it came from.
    pub source: String,
    /// The SPDX license.
    pub license: String,
}

/// A parameter of the definition.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamDef {
    /// The stable identifier; mapping on update is by it.
    pub id: ObjectId,
    /// The formula identifier, unique among the parameters.
    pub key: String,
    /// The display name.
    pub name: String,
    /// The data type.
    pub data: DataType,
    /// Type or instance.
    pub scope: Scope,
    /// Driving or reporting.
    pub role: Role,
    /// The group shown in.
    pub group: String,
    /// The order within the group.
    pub order: i64,
    /// The default value (a reporting parameter holds its formula here).
    pub default: Option<Stored>,
    /// The least number allowed, in SI units.
    pub minimum: Option<f64>,
    /// The greatest number allowed.
    pub maximum: Option<f64>,
    /// The texts an enumeration allows.
    pub allowed: Vec<String>,
}

/// A type: a named set of values.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeDef {
    /// The stable identifier.
    pub id: ObjectId,
    /// The name, unique among the types.
    pub name: String,
    /// The values, by parameter key.
    pub values: BTreeMap<String, Stored>,
}

/// Where a run joins an instance: what it carries, which way, where and how large.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorDef {
    /// The key, unique among the connectors.
    pub key: String,
    /// `duct`, `pipe` or `cable`.
    pub domain: String,
    /// `in`, `out` or `both`.
    pub flow: String,
    /// The direction out of the instance: `x+`, `x-`, `y+`, `y-`, `z+` or `z-`.
    pub direction: String,
    /// The position, lengths in the family's axes: literals or formulas.
    pub at: [Stored; 3],
    /// The diameter or width.
    pub size: Stored,
    /// The system class it belongs to (empty: any of its domain).
    pub class: String,
}

/// A named reference plane perpendicular to `axis` at an offset from the origin plane.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaneDef {
    /// The key (an identifier); `origin_x`, `origin_y` and `origin_z` are the origin planes.
    pub key: String,
    /// The display name.
    pub name: String,
    /// The axis the plane is perpendicular to.
    pub axis: Axis,
    /// The offset, a length: literal or formula.
    pub offset: Stored,
    /// The orientation role.
    pub role: PlaneRole,
    /// Whether the plane is a strong reference.
    pub strong: bool,
}

/// A vertex anchored to reference planes: coordinate `u` is the offset of plane `u` (the origin
/// without one) plus `du`, likewise `v`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vertex {
    /// The plane of the first coordinate.
    pub u: Option<String>,
    /// The offset from it.
    pub du: Option<Stored>,
    /// The plane of the second coordinate.
    pub v: Option<String>,
    /// The offset from it.
    pub dv: Option<Stored>,
    /// The bulge of the edge starting here (a number formula or literal; 0 is straight).
    pub bulge: Option<Stored>,
    /// The radius the corner is rounded with, a length; sharp when absent. Both edges at the
    /// corner are straight.
    pub radius: Option<Stored>,
}

/// A loop of vertices in a plane perpendicular to `axis`; closed unless `open`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileDef {
    /// The key.
    pub key: String,
    /// The axis the profile's plane is perpendicular to.
    pub axis: Axis,
    /// An open polyline (for edges, bands and railings) that no form extrudes.
    pub open: bool,
    /// The vertices, at least three.
    pub vertices: Vec<Vertex>,
}

/// Where and when a form or symbol shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Visibility {
    /// The detail levels; empty means all.
    pub details: Vec<Detail>,
    /// The view orientations; empty means all.
    pub views: Vec<ViewKind>,
    /// A boolean formula; absent means always.
    pub when: Option<Formula>,
}

/// Where a form lies in the family: the directions of its own x, y and z axis, each of length one
/// and square to the others (z the other way round for a mirrored form), and its origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormFrame {
    /// The origin.
    pub at: [f64; 3],
    /// The x axis.
    pub x: [f64; 3],
    /// The y axis.
    pub y: [f64; 3],
    /// The z axis.
    pub z: [f64; 3],
}

impl Default for FormFrame {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
            z: [0.0, 0.0, 1.0],
        }
    }
}

impl FormFrame {
    /// Whether the axes are square to each other and of length one, and every number is finite.
    #[must_use]
    pub fn valid(&self) -> bool {
        const OFF: f64 = 1.0e-6;
        let dot = |a: [f64; 3], b: [f64; 3]| -> f64 { (0..3).map(|k| a[k] * b[k]).sum() };
        let axes = [self.x, self.y, self.z];
        let range = crate::types::COORDINATE_RANGE.1;
        self.at.iter().all(|v| v.is_finite() && v.abs() <= range)
            && (0..3).all(|i| {
                (0..3).all(|j| {
                    let want = if i == j { 1.0 } else { 0.0 };
                    (dot(axes[i], axes[j]) - want).abs() <= OFF
                })
            })
    }

    /// The point `p` of the form in the family.
    #[must_use]
    pub fn point(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| self.at[k] + self.x[k] * p[0] + self.y[k] * p[1] + self.z[k] * p[2])
    }

    /// The point `p` of the family in the form.
    #[must_use]
    pub fn inverse(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [0, 1, 2].map(|k| p[k] - self.at[k]);
        [self.x, self.y, self.z].map(|a| (0..3).map(|k| a[k] * d[k]).sum())
    }

    /// The motion that takes this frame back to where it came from.
    #[must_use]
    pub fn undone(&self) -> Self {
        let axis = |k: usize| [self.x[k], self.y[k], self.z[k]];
        Self {
            at: self.inverse([0.0; 3]),
            x: axis(0),
            y: axis(1),
            z: axis(2),
        }
    }

    /// The way `v` of the form in the family.
    #[must_use]
    pub fn way(&self, v: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| self.x[k] * v[0] + self.y[k] * v[1] + self.z[k] * v[2])
    }

    /// This frame seen from outside `outer`, in which it lies.
    #[must_use]
    pub fn within(&self, outer: &Self) -> Self {
        Self {
            at: outer.point(self.at),
            x: outer.way(self.x),
            y: outer.way(self.y),
            z: outer.way(self.z),
        }
    }
}

/// A form: an extrusion of a profile, straight, tapered, twisted or going over into another
/// profile, a profile turned about the vertical axis, or one carried along a path.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormDef {
    /// The key.
    pub key: String,
    /// Solid or void.
    pub kind: FormKind,
    /// The profile.
    pub profile: String,
    /// The reference plane the profile lies on.
    pub from: String,
    /// The reference plane the extrusion ends on.
    pub to: Option<String>,
    /// Or the signed depth along the axis.
    pub depth: Option<Stored>,
    /// The material slot.
    pub material: String,
    /// The subcategory.
    pub subcategory: String,
    /// Visibility.
    pub visibility: Visibility,
    /// A void that cuts the host element (a hosted family) instead of the family's own solids.
    pub cut_host: bool,
    /// The size of the far end of an extrusion against its profile, about the middle of the
    /// profile: a number, 1 is straight.
    pub taper: Option<Stored>,
    /// The profile, in a vertical plane through the origin, is turned once about the vertical
    /// axis through the origin; the form then has no extent of its own.
    pub turned: bool,
    /// The profile that the form's own is carried along: an open one gives a body with two ends,
    /// a closed one a ring. `from` is then the plane the path lies on, and the form has no extent
    /// of its own.
    pub path: Option<String>,
    /// Closed profiles inside the form's own that stay open all along the form.
    pub holes: Vec<String>,
    /// The profile at the far end of an extrusion, or at the end of an open path, into which the
    /// form's own goes over.
    pub end_profile: Option<String>,
    /// How far an extrusion begins from the plane `from`, a length.
    pub start: Option<Stored>,
    /// The angle the far end of an extrusion is turned by against its profile, about the middle of
    /// the profile.
    pub twist: Option<Stored>,
    /// The angle a turned form begins at.
    pub angle_from: Option<Stored>,
    /// The angle a turned form goes over; once around when absent.
    pub angle: Option<Stored>,
    /// How far the path climbs from its start to its end, a length.
    pub rise: Option<Stored>,
    /// Where the form lies in the family; in the family's own frame when absent.
    pub frame: Option<FormFrame>,
    /// The solids with the same word here become one body.
    pub joined: Option<String>,
    /// The solids a void leaves whole.
    pub spares: Vec<String>,
}

impl FormDef {
    /// Whether the form is a prism between two planes of the family and nothing else.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        !self.turned
            && self.path.is_none()
            && self.taper.is_none()
            && self.twist.is_none()
            && self.end_profile.is_none()
            && self.holes.is_empty()
            && self.start.is_none()
            && self.frame.is_none()
    }
}

/// A position along one axis: a reference plane (the origin without one) plus an offset.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Anchor {
    /// The reference plane.
    pub plane: Option<String>,
    /// The offset from it, a length.
    pub offset: Option<Stored>,
}

/// A copy pattern of a form or a nested use (AB-FAM-017). Copy 0 is the original; copy `i` of a
/// linear array is moved by `i` times the spacing along the axis, copy `i` of a radial array is
/// turned by `i` times `angle / count` about the vertical axis through the center.
#[derive(Debug, Clone, PartialEq)]
pub struct ArrayDef {
    /// The key.
    pub key: String,
    /// The key of the form or nested use that is repeated.
    pub target: String,
    /// Linear or radial.
    pub kind: ArrayKind,
    /// The number of copies including the original: an integer, literal or formula.
    pub count: Stored,
    /// Linear: the distance between copies, a length.
    pub spacing: Option<Stored>,
    /// Linear: the direction.
    pub axis: Axis,
    /// Radial: the angle the copies share (a full turn without one).
    pub angle: Option<Stored>,
    /// Radial: the center, `x` and `y` lengths.
    pub center: [Option<Stored>; 2],
}

/// A use of another family inside this one (AB-FAM-015, AB-FAM-016): a pinned child definition,
/// its type (fixed, or chosen by a family-type parameter), a placement on reference planes, the
/// associations of child parameters with formulas of this family, and whether the child is shared.
#[derive(Debug, Clone, PartialEq)]
pub struct NestedUse {
    /// The key.
    pub key: String,
    /// The identifier of the child family.
    pub family: ObjectId,
    /// The pinned version of the child.
    pub version: Version,
    /// The child's type by name; without one and without `type_param` the child's defaults.
    pub type_name: Option<String>,
    /// The key of a family-type parameter of this family whose text names the child's type.
    pub type_param: Option<String>,
    /// A shared child is its own element (selectable, scheduled); otherwise it is part of the
    /// parent's body.
    pub shared: bool,
    /// The position along x, y and z.
    pub at: [Anchor; 3],
    /// The turn about the vertical axis, an angle.
    pub rotation: Option<Stored>,
    /// Child parameters set from formulas of this family, by child parameter key.
    pub params: BTreeMap<String, Stored>,
}

/// A symbolic element of one view orientation.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolDef {
    /// The key.
    pub key: String,
    /// The view orientation (not 3D).
    pub view: ViewKind,
    /// Line, region or mask.
    pub kind: SymbolKind,
    /// The subcategory.
    pub subcategory: String,
    /// Visibility.
    pub visibility: Visibility,
    /// The vertices (two or more for a line, three or more for a region).
    pub vertices: Vec<Vertex>,
}

/// A named value set evaluated before publishing, with what it must give.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TestCase {
    /// The name.
    pub name: String,
    /// The type whose values it starts from.
    pub type_name: Option<String>,
    /// Values set over the type's, by parameter key.
    pub set: BTreeMap<String, Stored>,
    /// The volume the solids must have, in cubic meters.
    pub volume: Option<f64>,
    /// The tolerance of the volume.
    pub tolerance: Option<f64>,
    /// The number of solids.
    pub solids: Option<u32>,
    /// The key of the form or parameter the evaluation must fail on.
    pub fails: Option<String>,
}

/// A family definition.
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    /// The header.
    pub header: Header,
    /// The parameters, by key.
    pub parameters: Vec<ParamDef>,
    /// The types.
    pub types: Vec<TypeDef>,
    /// The reference planes.
    pub planes: Vec<PlaneDef>,
    /// The profiles.
    pub profiles: Vec<ProfileDef>,
    /// The forms.
    pub forms: Vec<FormDef>,
    /// The symbolic elements.
    pub symbols: Vec<SymbolDef>,
    /// The embedded lookup tables.
    pub tables: Vec<super::table::TableDef>,
    /// The arrays.
    pub arrays: Vec<ArrayDef>,
    /// The nested uses.
    pub nested: Vec<NestedUse>,
    /// Where runs join an instance.
    pub connectors: Vec<ConnectorDef>,
    /// The test cases.
    pub tests: Vec<TestCase>,
}

fn invalid(part: &str, reason: &str) -> Error {
    Error::new(codes::FAMILY_INVALID)
        .with_arg("part", part)
        .with_arg("reason", reason)
}

fn limit(name: &str) -> Error {
    Error::new(codes::FAMILY_LIMIT).with_arg("limit", name)
}

/// The origin plane key of `axis`.
#[must_use]
pub const fn origin_key(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "origin_x",
        Axis::Y => "origin_y",
        Axis::Z => "origin_z",
    }
}

impl Definition {
    /// The parameter with the key `key`.
    #[must_use]
    pub fn parameter(&self, key: &str) -> Option<&ParamDef> {
        self.parameters.iter().find(|p| p.key == key)
    }

    /// The type named `name`.
    #[must_use]
    pub fn type_named(&self, name: &str) -> Option<&TypeDef> {
        self.types.iter().find(|t| t.name == name)
    }

    /// The axis of the plane `key` (origin planes included).
    #[must_use]
    pub fn plane_axis(&self, key: &str) -> Option<Axis> {
        Axis::ALL
            .into_iter()
            .find(|a| origin_key(*a) == key)
            .or_else(|| self.planes.iter().find(|p| p.key == key).map(|p| p.axis))
    }

    /// Checks the definition: counts within the limits, keys unique identifiers, every
    /// reference resolved, planes of the right axes, forms complete, values of their types,
    /// no cycle among parameters, no driving value reading a reporting parameter and no type
    /// value reading an instance parameter.
    ///
    /// # Errors
    /// `ab.family.limit_exceeded` naming the limit; `ab.family.invalid` naming the part and
    /// the reason; `ab.model.param_cycle`; `ab.family.functions_newer` for a function set newer
    /// than this build's.
    pub fn validate(&self) -> Result<()> {
        self.check_counts()?;
        if self.header.functions > expr::FUNCTION_SET_VERSION {
            return Err(Error::new(codes::FAMILY_FUNCTIONS).with_arg(
                "version",
                format!("{}.{}", self.header.functions.0, self.header.functions.1),
            ));
        }
        if self.header.name.trim().is_empty() {
            return Err(invalid("definition", "name"));
        }
        if self
            .header
            .flags
            .iter()
            .any(|f| !FLAGS.contains(&f.as_str()))
        {
            return Err(invalid("definition", "flag"));
        }
        self.check_parameters()?;
        self.check_types()?;
        self.check_geometry()?;
        self.check_tables()?;
        self.check_nested()?;
        self.check_arrays()?;
        self.check_tests()?;
        self.check_reads()?;
        self.check_functions()
    }

    fn check_counts(&self) -> Result<()> {
        let over = |n: usize, max: usize, name: &str| (n > max).then(|| limit(name));
        let sizes = [
            over(self.parameters.len(), limits::PARAMETERS, "parameters"),
            over(self.types.len(), limits::TYPES, "types"),
            over(self.planes.len(), limits::PLANES, "planes"),
            over(self.profiles.len(), limits::PROFILES, "profiles"),
            over(self.forms.len(), limits::FORMS, "forms"),
            over(self.symbols.len(), limits::SYMBOLS, "symbols"),
            over(self.tests.len(), limits::TESTS, "tests"),
            over(self.tables.len(), limits::TABLES, "tables"),
            over(self.arrays.len(), limits::ARRAYS, "arrays"),
            over(self.nested.len(), limits::NESTED, "nested"),
        ];
        if let Some(e) = sizes.into_iter().flatten().next() {
            return Err(e);
        }
        for v in self
            .profiles
            .iter()
            .map(|p| p.vertices.len())
            .chain(self.symbols.iter().map(|s| s.vertices.len()))
        {
            if v > limits::VERTICES {
                return Err(limit("vertices"));
            }
        }
        for n in self
            .types
            .iter()
            .map(|t| t.values.len())
            .chain(self.tests.iter().map(|t| t.set.len()))
        {
            if n > limits::VALUES {
                return Err(limit("values"));
            }
        }
        Ok(())
    }

    fn unique<'a>(part: &str, keys: impl Iterator<Item = &'a str>, ident: bool) -> Result<()> {
        let mut seen = BTreeSet::new();
        for key in keys {
            if ident {
                expr::check_identifier(key).map_err(|_| invalid(part, "key"))?;
            } else if key.trim().is_empty() {
                return Err(invalid(part, "name"));
            }
            if !seen.insert(key) {
                return Err(invalid(part, "duplicate"));
            }
        }
        Ok(())
    }

    fn check_stored(&self, part: &str, value: &Stored, data: DataType) -> Result<()> {
        match value {
            Stored::Literal(v) if !v.fits(data) => Err(invalid(part, "value")),
            Stored::Formula(_) if !data.takes_formula() => Err(invalid(part, "value")),
            _ => Ok(()),
        }
    }

    fn check_parameters(&self) -> Result<()> {
        Self::unique(
            "parameter",
            self.parameters.iter().map(|p| p.key.as_str()),
            true,
        )?;
        let mut ids = BTreeSet::new();
        for p in &self.parameters {
            if !ids.insert(p.id) {
                return Err(invalid("parameter", "duplicate_id"));
            }
            if p.name.trim().is_empty() {
                return Err(invalid("parameter", "name"));
            }
            if let Some(d) = &p.default {
                self.check_stored("parameter", d, p.data)?;
            }
            if p.allowed
                .iter()
                .any(|a| a.contains('|') || a.len() > limits::STRING_BYTES)
            {
                return Err(invalid("parameter", "allowed"));
            }
            if p.role == Role::Reporting
                && (p.scope != Scope::Instance || p.data.dimension().is_none())
            {
                return Err(invalid("parameter", "reporting"));
            }
        }
        // Cycles, over every parameter's default.
        let nodes: Vec<Node<'_>> = self
            .parameters
            .iter()
            .map(|p| Node {
                key: p.id,
                identifier: &p.key,
                name: &p.name,
                data: p.data,
                value: p.default.as_ref(),
            })
            .collect();
        expr::order(&nodes).map(|_| ())
    }

    fn check_types(&self) -> Result<()> {
        Self::unique("type", self.types.iter().map(|t| t.name.as_str()), false)?;
        for t in &self.types {
            for (key, value) in &t.values {
                let p = self
                    .parameter(key)
                    .ok_or_else(|| invalid("type", "parameter"))?;
                if p.role == Role::Reporting {
                    return Err(invalid("type", "reporting"));
                }
                self.check_stored("type", value, p.data)?;
            }
        }
        Ok(())
    }

    fn plane_ok(&self, part: &str, key: Option<&String>, axis: Axis) -> Result<()> {
        match key {
            None => Ok(()),
            Some(k) if self.plane_axis(k) == Some(axis) => Ok(()),
            Some(_) => Err(invalid(part, "plane")),
        }
    }

    fn check_vertices(&self, part: &str, vs: &[Vertex], axes: (Axis, Axis)) -> Result<()> {
        for v in vs {
            self.plane_ok(part, v.u.as_ref(), axes.0)?;
            self.plane_ok(part, v.v.as_ref(), axes.1)?;
            for s in [&v.du, &v.dv].into_iter().flatten() {
                self.check_stored(part, s, DataType::Length)?;
            }
            if let Some(b) = &v.bulge {
                self.check_stored(part, b, DataType::Number)?;
            }
            if let Some(r) = &v.radius {
                self.check_stored(part, r, DataType::Length)?;
            }
        }
        Ok(())
    }

    fn check_geometry(&self) -> Result<()> {
        Self::unique("plane", self.planes.iter().map(|p| p.key.as_str()), true)?;
        if self
            .planes
            .iter()
            .any(|p| Axis::ALL.into_iter().any(|a| origin_key(a) == p.key))
        {
            return Err(invalid("plane", "reserved"));
        }
        for p in &self.planes {
            self.check_stored("plane", &p.offset, DataType::Length)?;
        }
        Self::unique(
            "profile",
            self.profiles.iter().map(|p| p.key.as_str()),
            true,
        )?;
        for p in &self.profiles {
            if p.vertices.len() < if p.open { 2 } else { 3 } {
                return Err(invalid("profile", "vertices"));
            }
            self.check_vertices("profile", &p.vertices, p.axis.plane_axes())?;
        }
        Self::unique("form", self.forms.iter().map(|f| f.key.as_str()), true)?;
        for f in &self.forms {
            let profile = self
                .profiles
                .iter()
                .find(|p| p.key == f.profile)
                .ok_or_else(|| invalid("form", "profile"))?;
            if profile.open {
                return Err(invalid("form", "open_profile"));
            }
            if let Some(path) = &f.path {
                let path = self
                    .profiles
                    .iter()
                    .find(|p| p.key == *path && p.key != f.profile)
                    .ok_or_else(|| invalid("form", "path"))?;
                self.plane_ok("form", Some(&f.from), path.axis)?;
                if f.turned || f.taper.is_some() || (f.end_profile.is_some() && !path.open) {
                    return Err(invalid("form", "path"));
                }
            } else {
                self.plane_ok("form", Some(&f.from), profile.axis)?;
            }
            self.check_shape(f, profile.axis)?;
            if let Some(t) = &f.taper {
                self.check_stored("form", t, DataType::Number)?;
            }
            if f.turned
                && (profile.axis == Axis::Z
                    || f.from != origin_key(profile.axis)
                    || f.taper.is_some())
            {
                return Err(invalid("form", "turned"));
            }
            match (&f.to, &f.depth) {
                (None, None) if f.turned || f.path.is_some() => {}
                _ if f.turned || f.path.is_some() => return Err(invalid("form", "extent")),
                (Some(to), None) => {
                    self.plane_ok("form", Some(to), profile.axis)?;
                    if *to == f.from {
                        return Err(invalid("form", "extent"));
                    }
                }
                (None, Some(d)) => self.check_stored("form", d, DataType::Length)?,
                _ => return Err(invalid("form", "extent")),
            }
            self.check_visibility("form", &f.visibility)?;
            if f.cut_host && (f.kind != FormKind::Void || self.header.hosting == Hosting::None) {
                return Err(invalid("form", "cut_host"));
            }
        }
        Self::unique("symbol", self.symbols.iter().map(|s| s.key.as_str()), true)?;
        for s in &self.symbols {
            let axes = s.view.axes().ok_or_else(|| invalid("symbol", "view"))?;
            let least = if s.kind == SymbolKind::Line { 2 } else { 3 };
            if s.vertices.len() < least {
                return Err(invalid("symbol", "vertices"));
            }
            self.check_vertices("symbol", &s.vertices, axes)?;
            self.check_visibility("symbol", &s.visibility)?;
        }
        Ok(())
    }

    /// The parts of a form beyond its profile and extent.
    fn check_shape(&self, f: &FormDef, axis: Axis) -> Result<()> {
        let closed = |key: &String, across: Axis| {
            self.profiles
                .iter()
                .any(|p| p.key == *key && !p.open && p.axis == across)
        };
        if f.holes.len() > limits::HOLES
            || f.holes.iter().any(|k| *k == f.profile || !closed(k, axis))
            || (!f.holes.is_empty() && f.end_profile.is_some())
        {
            return Err(invalid("form", "holes"));
        }
        if let Some(end) = &f.end_profile
            && (!closed(end, axis) || f.turned || f.taper.is_some())
        {
            return Err(invalid("form", "end_profile"));
        }
        let extruded = !f.turned && f.path.is_none();
        let only = |there: bool, for_it: bool, reason: &str| {
            if there && !for_it {
                Err(invalid("form", reason))
            } else {
                Ok(())
            }
        };
        only(f.start.is_some(), extruded && f.to.is_none(), "extent")?;
        only(f.twist.is_some(), extruded, "twist")?;
        only(
            f.angle.is_some() || f.angle_from.is_some(),
            f.turned,
            "turned",
        )?;
        only(f.rise.is_some(), f.path.is_some(), "path")?;
        for (value, data) in [
            (&f.start, DataType::Length),
            (&f.rise, DataType::Length),
            (&f.twist, DataType::Angle),
            (&f.angle_from, DataType::Angle),
            (&f.angle, DataType::Angle),
        ] {
            if let Some(v) = value {
                self.check_stored("form", v, data)?;
            }
        }
        if f.frame.is_some_and(|m| !m.valid()) {
            return Err(invalid("form", "frame"));
        }
        if let Some(word) = &f.joined {
            expr::check_identifier(word).map_err(|_| invalid("form", "joined"))?;
            if f.kind == FormKind::Void {
                return Err(invalid("form", "joined"));
            }
        }
        if !f.spares.is_empty()
            && (f.kind != FormKind::Void
                || f.spares.len() > limits::FORMS
                || f.spares
                    .iter()
                    .any(|k| !self.forms.iter().any(|g| g.key == *k)))
        {
            return Err(invalid("form", "spares"));
        }
        // The box of a host-cutting void is read along the axes of the family.
        only(f.cut_host, f.is_plain(), "cut_host")
    }

    fn check_tables(&self) -> Result<()> {
        Self::unique("table", self.tables.iter().map(|t| t.name.as_str()), true)?;
        self.tables
            .iter()
            .try_for_each(super::table::TableDef::validate)
    }

    fn check_nested(&self) -> Result<()> {
        Self::unique("nested", self.nested.iter().map(|n| n.key.as_str()), true)?;
        for n in &self.nested {
            if n.family == self.header.id {
                return Err(invalid("nested", "cycle"));
            }
            if n.type_name.is_some() && n.type_param.is_some() {
                return Err(invalid("nested", "type"));
            }
            if let Some(k) = &n.type_param
                && self.parameter(k).map(|p| p.data) != Some(DataType::FamilyType)
            {
                return Err(invalid("nested", "type_param"));
            }
            for (axis, a) in Axis::ALL.into_iter().zip(&n.at) {
                self.plane_ok("nested", a.plane.as_ref(), axis)?;
                if let Some(o) = &a.offset {
                    self.check_stored("nested", o, DataType::Length)?;
                }
            }
            if let Some(r) = &n.rotation {
                self.check_stored("nested", r, DataType::Angle)?;
            }
            for k in n.params.keys() {
                expr::check_identifier(k).map_err(|_| invalid("nested", "param"))?;
            }
        }
        Ok(())
    }

    fn check_arrays(&self) -> Result<()> {
        Self::unique("array", self.arrays.iter().map(|a| a.key.as_str()), true)?;
        let mut targets = BTreeSet::new();
        for a in &self.arrays {
            let form = self.forms.iter().find(|f| f.key == a.target);
            if form.is_none() && !self.nested.iter().any(|n| n.key == a.target) {
                return Err(invalid("array", "target"));
            }
            if !targets.insert(a.target.as_str()) {
                return Err(invalid("array", "duplicate_target"));
            }
            self.check_stored("array", &a.count, DataType::Integer)?;
            if let Stored::Literal(Evaluated::Number(n)) = &a.count
                && !(1.0..=(limits::PLACED_CHILDREN as f64)).contains(n)
            {
                return Err(limit("array_count"));
            }
            match a.kind {
                ArrayKind::Linear => {
                    let spacing = a
                        .spacing
                        .as_ref()
                        .ok_or_else(|| invalid("array", "spacing"))?;
                    self.check_stored("array", spacing, DataType::Length)?;
                }
                ArrayKind::Radial => {
                    if form.is_some_and(|f| f.kind == FormKind::Void) {
                        return Err(invalid("array", "void_radial"));
                    }
                    if let Some(an) = &a.angle {
                        self.check_stored("array", an, DataType::Angle)?;
                    }
                    for c in a.center.iter().flatten() {
                        self.check_stored("array", c, DataType::Length)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// A definition that calls `lookup` declares function set 1.1 or later.
    fn check_functions(&self) -> Result<()> {
        let uses = self
            .driving_formulas()
            .iter()
            .filter_map(|(_, s)| s.formula())
            .any(|f| f.calls().contains("lookup"));
        if uses && self.header.functions < expr::LOOKUP_SINCE {
            return Err(invalid("definition", "functions"));
        }
        Ok(())
    }

    fn check_visibility(&self, part: &str, v: &Visibility) -> Result<()> {
        let unique = |n: usize, total: usize| n == total;
        let d: BTreeSet<_> = v.details.iter().map(|d| d.code()).collect();
        let w: BTreeSet<_> = v.views.iter().map(|d| d.code()).collect();
        if !unique(d.len(), v.details.len()) || !unique(w.len(), v.views.len()) {
            return Err(invalid(part, "visibility"));
        }
        Ok(())
    }

    fn check_tests(&self) -> Result<()> {
        Self::unique("test", self.tests.iter().map(|t| t.name.as_str()), false)?;
        for t in &self.tests {
            if let Some(n) = &t.type_name
                && self.type_named(n).is_none()
            {
                return Err(invalid("test", "type"));
            }
            for (key, value) in &t.set {
                let p = self
                    .parameter(key)
                    .ok_or_else(|| invalid("test", "parameter"))?;
                self.check_stored("test", value, p.data)?;
            }
            for f in [t.volume, t.tolerance].into_iter().flatten() {
                if !f.is_finite() {
                    return Err(invalid("test", "expect"));
                }
            }
        }
        Ok(())
    }

    /// The formulas that drive geometry, with where they are (for messages).
    fn driving_formulas(&self) -> Vec<(&'static str, &Stored)> {
        let mut out: Vec<(&'static str, &Stored)> = Vec::new();
        let vertex = |part: &'static str, v: &'static Vertex| {
            let _ = (part, v);
        };
        let _ = vertex;
        for p in self.parameters.iter().filter(|p| p.role == Role::Driving) {
            out.extend(p.default.as_ref().map(|s| ("parameter", s)));
        }
        out.extend(self.planes.iter().map(|p| ("plane", &p.offset)));
        for v in self
            .profiles
            .iter()
            .flat_map(|p| p.vertices.iter())
            .chain(self.symbols.iter().flat_map(|s| s.vertices.iter()))
        {
            out.extend(
                [&v.du, &v.dv, &v.bulge]
                    .into_iter()
                    .flatten()
                    .map(|s| ("vertex", s)),
            );
        }
        out.extend(
            self.forms
                .iter()
                .flat_map(|f| {
                    [
                        &f.depth,
                        &f.taper,
                        &f.start,
                        &f.twist,
                        &f.angle_from,
                        &f.angle,
                        &f.rise,
                    ]
                    .into_iter()
                    .flatten()
                })
                .map(|d| ("form", d)),
        );
        out.extend(
            self.types
                .iter()
                .flat_map(|t| t.values.values().map(|s| ("type", s))),
        );
        for a in &self.arrays {
            out.extend(
                [Some(&a.count), a.spacing.as_ref(), a.angle.as_ref()]
                    .into_iter()
                    .flatten()
                    .chain(a.center.iter().flatten())
                    .map(|s| ("array", s)),
            );
        }
        for n in &self.nested {
            out.extend(
                n.at.iter()
                    .filter_map(|a| a.offset.as_ref())
                    .chain(n.rotation.as_ref())
                    .chain(n.params.values())
                    .map(|s| ("nested", s)),
            );
        }
        out
    }

    /// The names the formulas of the definition read.
    #[must_use]
    pub fn names_read(&self) -> BTreeSet<String> {
        let stored = self.driving_formulas();
        let mut out: BTreeSet<String> = stored.iter().flat_map(|(_, s)| s.names()).collect();
        let radii = self.profiles.iter().flat_map(|p| &p.vertices);
        out.extend(
            radii
                .filter_map(|v| v.radius.as_ref())
                .flat_map(Stored::names),
        );
        let forms = self.forms.iter().map(|f| &f.visibility);
        let shown = forms.chain(self.symbols.iter().map(|s| &s.visibility));
        out.extend(
            shown
                .filter_map(|v| v.when.as_ref())
                .flat_map(Formula::names),
        );
        // A material slot may name a parameter.
        out.extend(self.forms.iter().map(|f| f.material.clone()));
        for c in &self.connectors {
            out.extend(c.at.iter().chain([&c.size]).flat_map(Stored::names));
        }
        out.extend(self.nested.iter().filter_map(|n| n.type_param.clone()));
        out
    }

    fn check_reads(&self) -> Result<()> {
        let reporting: BTreeSet<&str> = self
            .parameters
            .iter()
            .filter(|p| p.role == Role::Reporting)
            .map(|p| p.key.as_str())
            .collect();
        let instance: BTreeSet<&str> = self
            .parameters
            .iter()
            .filter(|p| p.scope == Scope::Instance)
            .map(|p| p.key.as_str())
            .collect();
        for (part, s) in self.driving_formulas() {
            if s.names().iter().any(|n| reporting.contains(n.as_str())) {
                return Err(invalid(part, "reads_reporting"));
            }
        }
        for f in self
            .forms
            .iter()
            .filter_map(|f| f.visibility.when.as_ref())
            .chain(
                self.symbols
                    .iter()
                    .filter_map(|s| s.visibility.when.as_ref()),
            )
        {
            if f.names().iter().any(|n| reporting.contains(n.as_str())) {
                return Err(invalid("visibility", "reads_reporting"));
            }
        }
        // A type formula reads type parameters, never instance ones.
        for p in self.parameters.iter().filter(|p| p.scope == Scope::Type) {
            if p.default
                .iter()
                .any(|s| s.names().iter().any(|n| instance.contains(n.as_str())))
            {
                return Err(invalid("parameter", "type_reads_instance"));
            }
        }
        for t in &self.types {
            for (key, s) in &t.values {
                let scope = self.parameter(key).map(|p| p.scope);
                if scope == Some(Scope::Type)
                    && s.names().iter().any(|n| instance.contains(n.as_str()))
                {
                    return Err(invalid("type", "type_reads_instance"));
                }
            }
        }
        Ok(())
    }
}
