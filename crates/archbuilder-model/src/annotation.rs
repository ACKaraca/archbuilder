//! The annotations of a plan view's detail layer: dimensions (aligned and linear, with chains),
//! text notes with an optional leader, and tags of doors and windows.
//!
//! An annotation is a record owned by the plan view it is drawn in (`archbuilder.annotation`); it
//! never changes the model. It stores authored data only: its anchors (an element and a role, or a
//! free point of the view), the offset of the dimension line, replacement text, the text of a note.
//! Everything drawn is derived: every anchor is resolved against the current geometry each time
//! ([`resolve`]) and the value of a dimension is measured from the resolved points, so a dimension
//! follows its walls when they move.
//!
//! An anchor refers to its element through a reference that clears when the element is deleted.
//! An anchor whose element is gone, or whose element no longer has the geometry the role names, is
//! unresolved and the annotation is orphaned ([`state`]): it keeps drawing at the last known
//! positions of its anchors with its value shown as unavailable, it is listed in the warnings
//! register, and nothing rebinds it by proximity; the command `archbuilder.annotation.reattach`
//! picks a new anchor explicitly. Undoing the change that orphaned it restores the reference.
//!
//! [`drawing`] is the headless output of a plan view's annotations: strokes, fills and texts in
//! the plan's model coordinates, sized from the view's scale, for the viewport and for sheets.

use std::sync::Arc;

use arc_base::math::{Point2, Vector2};
use arc_base::{Dimension, ObjectId, Quantity, Tolerance};
use arc_doc::{
    Bound, Cardinality, EnumVariant, FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value,
    ValueType,
};
use arc_draft::annotation::{Arrow, Drawn, Part, angle_of, direction, perp, unit};
use arc_draft::dimension::{self, Definition, Sizes, ToleranceText};
use arc_draft::leader::leader_geometry;
use arc_geom::{Curve2, Polyline2, PolylineVertex};

use crate::crop::Crop;
use crate::element_type::{self, TypeKind};
use crate::insert::{self, Facing, Insert};
use crate::types::{
    self, ANNOTATION, DOOR, ELEMENTS, GRID, PLAN_VIEW, WALL, WINDOW, annotation as f,
};
use crate::view::Detail;
use crate::wall::{JoinStyle, LocationLine, Wall};
use crate::{datum, floor, spatial};

/// The most rows of one legend.
const MAX_LEGEND_ROWS: usize = 200;
/// How many doors or windows a legend draws beside each other.
const PICTURES_IN_A_ROW: usize = 6;

/// The element types a legend's category name stands for.
#[must_use]
pub fn legend_category(name: &str) -> Option<TypeKind> {
    Some(match name {
        "walls" => TypeKind::Wall,
        "doors" => TypeKind::Door,
        "windows" => TypeKind::Window,
        _ => return None,
    })
}

/// The most anchors of one annotation (the points of a dimension chain).
pub const MAX_ANCHORS: usize = 64;
/// The most annotations of one plan view that are read.
pub const MAX_PER_VIEW: usize = 10_000;
/// The longest text of an annotation, in bytes.
pub const MAX_TEXT: u64 = 4_000;
/// The range of lengths an annotation stores, in meters.
pub const COORDINATE_RANGE: (f64, f64) = (-100_000.0, 100_000.0);
/// The range of the offset of a dimension line, in meters.
pub const OFFSET_RANGE: (f64, f64) = (-1_000.0, 1_000.0);
/// The range of the wrap width of a note, in meters.
pub const WRAP_RANGE: (f64, f64) = (0.01, 1_000.0);
/// The offset of a new dimension line from the measured points, in meters.
pub const DEFAULT_OFFSET: f64 = 1.0;

/// The size of what is drawn, in millimeters on paper (a view of scale 1:100 draws a text of
/// 2.5 mm as 0.25 m).
pub mod paper {
    /// The text height.
    pub const TEXT: f64 = 2.5;
    /// The arrowhead.
    pub const ARROW: f64 = 2.0;
    /// The gap around a dimension text.
    pub const GAP: f64 = 0.8;
    /// The gap between a measured point and its extension line.
    pub const EXTENSION_OFFSET: f64 = 1.5;
    /// How far an extension line passes the dimension line.
    pub const EXTENSION_BEYOND: f64 = 2.0;
}

/// The text a dimension shows for a value that cannot be measured (an orphaned annotation).
pub const UNAVAILABLE: &str = "?";

coded! {
    /// What an annotation is.
    Kind {
        /// A dimension between two or more anchors; more than two make a chain.
        #[default]
        Dimension = 0, "dimension";
        /// A text note, optionally with a leader to its first anchor.
        Text = 1, "text";
        /// A tag that reads the mark and type of the door or window it is anchored to.
        Tag = 2, "tag";
        /// Lines of a detail, through its points.
        Line = 3, "detail_line";
        /// A closed region of a detail with a fill pattern (its text).
        Region = 4, "filled_region";
        /// A closed region that covers the model behind it.
        Mask = 5, "masking_region";
        /// Batt insulation from the first point to the second; its width is the offset.
        Insulation = 6, "insulation";
        /// A break line from the first point to the second.
        BreakLine = 7, "break_line";
        /// A cloud around what a revision changed (its text names the revision).
        RevisionCloud = 8, "revision_cloud";
        /// A table of the types of a category in use (its text): a sample and the name of each, or
        /// for doors and windows the elevation, the size and the number of each.
        Legend = 9, "legend";
        /// The elevation of a point of a section or elevation, with its marker.
        SpotElevation = 10, "spot_elevation";
        /// A closed region of a plan that is cut at a height of its own: the offset above the
        /// level, looking as far down as the wrap says (as far as the view when there is none).
        PlanRegion = 11, "plan_region";
        /// The line along which a plan is divided between views, with its text.
        Matchline = 12, "matchline";
        /// A shape of [`crate::detail_shape`] (its text) as high as the offset: once at its only
        /// point, turned by the rotation, or repeated along its points at the spacing of the wrap.
        Component = 13, "detail_component";
        /// The shortest walking path from the first point to the second with the clear width of
        /// the offset ([`crate::travel`]), with its length; found again as the model changes.
        TravelPath = 14, "travel_path";
        /// The parts of the runs of a selection set (its text; every run without one), made again
        /// as the runs change ([`crate::fabrication`]): in a drafting view the flat patterns of
        /// the ducts, right and below of its point, on pages as wide as the wrap of which the
        /// offset counts, from zero; in a plan the joints and marks of the parts.
        Fabrication = 15, "fabrication";
    }
}

coded! {
    /// The outline a tag draws around its text.
    TagShape {
        /// A rectangle.
        #[default]
        Box = 0, "tag_box";
        /// A circle.
        Circle = 1, "tag_circle";
        /// A hexagon with its points at the sides.
        Hexagon = 2, "tag_hexagon";
        /// A diamond.
        Diamond = 3, "tag_diamond";
        /// A rectangle with half round ends.
        Capsule = 4, "tag_capsule";
        /// No outline.
        Plain = 5, "tag_plain";
    }
}

coded! {
    /// What a straight dimension keeps when the elements it measures move.
    Hold {
        /// Nothing: it shows what it measures.
        #[default]
        Free = 0, "hold_free";
        /// Its lengths, as they were when it was locked.
        Locked = 1, "hold_locked";
        /// The same distance between each two of its points, the first and the last where they are.
        Equal = 2, "hold_equal";
    }
}

coded! {
    /// How a dimension is measured.
    Style {
        /// Along the line from the first to the last anchor.
        #[default]
        Aligned = 0, "aligned";
        /// Along a given direction (the rotation).
        Linear = 1, "linear";
        /// The angle at the first anchor between the second and the third.
        Angular = 2, "angular";
        /// The radius from the first anchor (the center) to the second.
        Radial = 3, "radial";
        /// The diameter of the circle about the first anchor through the second.
        Diameter = 4, "diameter";
        /// The length of the counterclockwise arc about the first anchor from the second anchor
        /// to the direction of the third.
        ArcLength = 5, "arc_length";
        /// The distance of every anchor from the first one along the rotation, each on a line of
        /// its own.
        Baseline = 6, "baseline";
        /// The distance of every anchor from the first one along the rotation, written at the end
        /// of its extension line.
        Ordinate = 7, "ordinate";
    }
}

impl Style {
    /// The number of anchors a dimension of this style needs; `None` for a chain of any
    /// number from two up.
    #[must_use]
    pub const fn anchors(self) -> Option<usize> {
        match self {
            Self::Aligned | Self::Linear | Self::Baseline | Self::Ordinate => None,
            Self::Radial | Self::Diameter => Some(2),
            Self::Angular | Self::ArcLength => Some(3),
        }
    }

    /// Whether a dimension of this style is measured along its rotation.
    #[must_use]
    pub const fn directed(self) -> bool {
        matches!(self, Self::Linear | Self::Baseline | Self::Ordinate)
    }

    const fn round_kind(self) -> Option<dimension::Kind> {
        match self {
            Self::Aligned | Self::Linear | Self::Baseline | Self::Ordinate => None,
            Self::Angular => Some(dimension::Kind::AngularPoints),
            Self::Radial => Some(dimension::Kind::Radial),
            Self::Diameter => Some(dimension::Kind::Diameter),
            Self::ArcLength => Some(dimension::Kind::ArcLength),
        }
    }
}

/// The definition of an angle, radius, diameter or arc length over `points`, its line or arc
/// `offset` away: from the vertex for an angle, beyond the curve for the others.
fn round_definition(
    kind: dimension::Kind,
    points: &[Point2],
    offset: f64,
    rotation: f64,
) -> Option<Definition> {
    let (first, mut second) = (*points.first()?, *points.get(1)?);
    let mut points = points.to_vec();
    // A radius or diameter placed by hand points where it was placed, at the same radius.
    if matches!(kind, dimension::Kind::Radial | dimension::Kind::Diameter) && rotation != 0.0 {
        second = first + direction(rotation) * (second - first).norm();
        *points.get_mut(1)? = second;
    }
    let toward = match points.get(2) {
        Some(third) => unit((second - first).normalize() + (third - first).normalize())
            .or_else(|| unit(second - first).map(perp))?,
        None => unit(second - first)?,
    };
    let reach = match kind {
        dimension::Kind::AngularPoints => offset.abs(),
        _ => (second - first).norm() + offset.abs(),
    };
    Some(Definition {
        kind,
        points,
        line_position: first + toward * reach,
        text_position: None,
        rotation: 0.0,
    })
}

coded! {
    /// What an anchor is on its element.
    Role {
        /// No element: the point is a coordinate of the view.
        #[default]
        Free = 0, "free";
        /// The start of a wall's location line.
        Start = 1, "start";
        /// The end of a wall's location line.
        End = 2, "end";
        /// The left face of a wall at its start (left of the direction from start to end).
        FaceLeftStart = 3, "face_left_start";
        /// The right face of a wall at its start.
        FaceRightStart = 4, "face_right_start";
        /// The left face of a wall at its end.
        FaceLeftEnd = 5, "face_left_end";
        /// The right face of a wall at its end.
        FaceRightEnd = 6, "face_right_end";
        /// The insertion point of a door, window or opening: its center in its host wall.
        Insertion = 7, "insertion";
        /// Where the location line of the wall `object` crosses that of the wall `other`.
        Crossing = 8, "crossing";
        /// The start of a grid line.
        GridStart = 9, "grid_start";
        /// The end of a grid line.
        GridEnd = 10, "grid_end";
        /// In a section or elevation: a level, at the position along the view stored in the anchor.
        Level = 11, "level";
        /// In a section or elevation: the underside of an element (the sill of a window).
        Sill = 12, "sill";
        /// In a section or elevation: the top of an element (the head of a door or window).
        Head = 13, "head";
        /// In a section or elevation: the middle of an element as the view `other` shows it.
        Center = 14, "center";
        /// The center of the circle of an arc wall.
        ArcCenter = 15, "arc_center";
    }
}

impl Role {
    /// Whether the anchor is a point of a section or elevation: along the view and up.
    #[must_use]
    pub fn is_side(self) -> bool {
        matches!(self, Self::Level | Self::Sill | Self::Head | Self::Center)
    }
}

/// One anchor of an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Anchor {
    /// What it is on its element.
    pub role: Role,
    /// The element; a free point of a detail item with one goes along with it. `None` for any
    /// other free point, and for an anchor whose element was deleted.
    pub object: Option<ObjectId>,
    /// The second element of a [`Role::Crossing`].
    pub other: Option<ObjectId>,
    /// A free point, else the position the anchor had when it was made or last reattached.
    pub at: [f64; 2],
}

impl Anchor {
    /// A free point of the view.
    #[must_use]
    pub fn free(at: [f64; 2]) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }

    /// The anchor `role` of `object`, with `at` as the position it has now.
    #[must_use]
    pub fn on(role: Role, object: ObjectId, at: [f64; 2]) -> Self {
        Self {
            role,
            object: Some(object),
            other: None,
            at,
        }
    }

    /// The stored record.
    #[must_use]
    pub fn value(&self) -> Value {
        Value::Record(vec![
            Some(Value::Enum(self.role.code())),
            self.object.map(Value::Reference),
            self.other.map(Value::Reference),
            Some(types::length(self.at[0])),
            Some(types::length(self.at[1])),
        ])
    }

    /// The anchor of a stored record.
    #[must_use]
    pub fn of_value(value: &Value) -> Option<Self> {
        use f::anchor as a;
        let Value::Record(r) = value else {
            return None;
        };
        let reference = |at: usize| match r.get(at) {
            Some(Some(Value::Reference(id))) => Some(*id),
            _ => None,
        };
        Some(Self {
            role: match r.get(a::ROLE) {
                Some(Some(Value::Enum(c))) => Role::from_code(*c),
                _ => Role::Free,
            },
            object: reference(a::OBJECT),
            other: reference(a::OTHER),
            at: [types::meters(r, a::X)?, types::meters(r, a::Y)?],
        })
    }
}

/// The authored data of an annotation, lengths in meters.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// What it is.
    pub kind: Kind,
    /// The anchors: two or more for a dimension, at most one for a note, one for a tag.
    pub anchors: Vec<Anchor>,
    /// How a dimension is measured.
    pub style: Style,
    /// The direction of a linear dimension.
    pub rotation: f64,
    /// How far the dimension line lies to the left of the line from the first to the last point.
    pub offset: f64,
    /// A dimension's replacement text (`{}` stands for the measured value) or a note's text.
    pub text: Option<String>,
    /// The width a note wraps at.
    pub wrap: Option<f64>,
    /// A note's position (the top left of its text), or a tag's offset from its anchor.
    pub position: Option<[f64; 2]>,
    /// Whether a note draws a leader to its first anchor.
    pub leader: bool,
    /// The outline of a tag.
    pub shape: TagShape,
    /// What a dimension keeps.
    pub hold: Hold,
    /// The lengths a locked dimension keeps, one for each segment.
    pub held: Vec<f64>,
}

impl Annotation {
    /// A dimension through `anchors`.
    #[must_use]
    pub fn dimension(anchors: Vec<Anchor>, style: Style, offset: f64) -> Self {
        Self {
            kind: Kind::Dimension,
            anchors,
            style,
            rotation: 0.0,
            offset,
            text: None,
            wrap: None,
            position: None,
            leader: false,
            shape: TagShape::Box,
            hold: Hold::Free,
            held: Vec::new(),
        }
    }

    /// The annotation of a record's field values; `None` when it is not one.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let anchors = match values.get(f::ANCHORS) {
            Some(Some(Value::List(items))) => items
                .iter()
                .take(MAX_ANCHORS)
                .filter_map(Anchor::of_value)
                .collect(),
            _ => Vec::new(),
        };
        let position = match (types::meters(values, f::X), types::meters(values, f::Y)) {
            (Some(x), Some(y)) => Some([x, y]),
            _ => None,
        };
        Some(Self {
            kind: Kind::of_field(values, f::KIND),
            anchors,
            style: Style::of_field(values, f::STYLE),
            rotation: match values.get(f::ROTATION) {
                Some(Some(Value::Quantity(q))) => q.value(),
                _ => 0.0,
            },
            offset: types::meters(values, f::OFFSET).unwrap_or(0.0),
            text: types::text(values, f::TEXT).map(str::to_owned),
            wrap: types::meters(values, f::WRAP),
            position,
            leader: matches!(values.get(f::LEADER), Some(Some(Value::Bool(true)))),
            shape: TagShape::of_field(values, f::SHAPE),
            hold: Hold::of_field(values, f::HOLD),
            held: match values.get(f::HELD) {
                Some(Some(Value::List(items))) => items
                    .iter()
                    .take(MAX_ANCHORS)
                    .filter_map(|v| match v {
                        Value::Quantity(q) => Some(q.value()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
        })
    }

    /// The record's field values.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let length = |v: Option<f64>| v.map(types::length);
        vec![
            Some(Value::Enum(self.kind.code())),
            Some(Value::List(
                self.anchors.iter().map(Anchor::value).collect(),
            )),
            Some(Value::Enum(self.style.code())),
            Some(Value::Quantity(Quantity::new(
                self.rotation,
                Dimension::ANGLE,
            ))),
            Some(types::length(self.offset)),
            self.text.clone().map(Value::String),
            length(self.wrap),
            length(self.position.map(|p| p[0])),
            length(self.position.map(|p| p[1])),
            Some(Value::Bool(self.leader)),
            (self.shape != TagShape::Box).then(|| Value::Enum(self.shape.code())),
            (self.hold != Hold::Free).then(|| Value::Enum(self.hold.code())),
            (!self.held.is_empty())
                .then(|| Value::List(self.held.iter().map(|v| types::length(*v)).collect())),
        ]
    }
}

/// The fields added after the first files: the outline of a tag, a box when absent, and what a
/// dimension keeps.
pub(crate) fn late_fields() -> Vec<FieldDecl> {
    let shapes = TagShape::ALL.iter();
    vec![
        FieldDecl::new(
            "shape",
            ValueType::Enum(
                shapes
                    .map(|s| EnumVariant::new(s.name(), s.code()))
                    .collect(),
            ),
        )
        .optional()
        .in_aspect("graphics"),
        FieldDecl::new(
            "hold",
            ValueType::Enum(
                Hold::ALL
                    .iter()
                    .map(|s| EnumVariant::new(s.name(), s.code()))
                    .collect(),
            ),
        )
        .optional()
        .in_aspect("data"),
        FieldDecl::new(
            "held",
            ValueType::List(Box::new(ValueType::Quantity(Dimension::LENGTH))),
        )
        .optional()
        .in_aspect("data"),
    ]
}

/// The declaration of the record's fields.
pub(crate) fn fields() -> Vec<FieldDecl> {
    let mut element = types::reference_to(ELEMENTS[0]);
    element.targets = ELEMENTS
        .iter()
        .chain([&types::LEVEL])
        .filter_map(|k| TypeKey::new(*k).ok())
        .collect();
    element.rule.on_delete = OnDelete::Clear;
    element.rule.cardinality = Cardinality::Optional;
    let variants = |names: Vec<(&'static str, u32)>| {
        ValueType::Enum(
            names
                .into_iter()
                .map(|(n, c)| EnumVariant::new(n, c))
                .collect(),
        )
    };
    // The second element of a crossing, or the view of a `center` anchor.
    let mut other = element.clone();
    other.targets = ELEMENTS
        .iter()
        .chain([&types::MODEL_VIEW])
        .filter_map(|k| TypeKey::new(*k).ok())
        .collect();
    let anchor = ValueType::Record(vec![
        FieldDecl::new(
            "role",
            variants(Role::ALL.iter().map(|r| (r.name(), r.code())).collect()),
        )
        .with_default(Value::Enum(Role::Free.code())),
        FieldDecl::new("object", ValueType::Reference(element.clone())).optional(),
        FieldDecl::new("other", ValueType::Reference(other)).optional(),
        types::length_field("x", Some(types::real(COORDINATE_RANGE))),
        types::length_field("y", Some(types::real(COORDINATE_RANGE))),
    ]);
    let optional_length = |name: &str, range: (f64, f64)| {
        FieldDecl::new(name, ValueType::Quantity(Dimension::LENGTH))
            .optional()
            .with_bound(types::real(range))
            .in_aspect("geometry")
    };
    vec![
        FieldDecl::new(
            "kind",
            variants(Kind::ALL.iter().map(|k| (k.name(), k.code())).collect()),
        )
        .with_default(Value::Enum(Kind::Dimension.code()))
        .in_aspect("identity"),
        FieldDecl::new("anchors", ValueType::List(Box::new(anchor)))
            .with_bound(Bound::Length {
                max: MAX_ANCHORS as u64,
            })
            .optional()
            .in_aspect("geometry"),
        FieldDecl::new(
            "style",
            variants(Style::ALL.iter().map(|s| (s.name(), s.code())).collect()),
        )
        .with_default(Value::Enum(Style::Aligned.code()))
        .in_aspect("graphics"),
        FieldDecl::new("rotation", ValueType::Quantity(Dimension::ANGLE))
            .with_default(Value::Quantity(Quantity::new(0.0, Dimension::ANGLE)))
            .with_bound(types::real((-1000.0, 1000.0)))
            .in_aspect("geometry"),
        types::length_field("offset", Some(types::real(OFFSET_RANGE))),
        FieldDecl::new("text", ValueType::String)
            .optional()
            .with_bound(Bound::Length { max: MAX_TEXT })
            .in_aspect("identity"),
        optional_length("wrap", WRAP_RANGE),
        optional_length("x", COORDINATE_RANGE),
        optional_length("y", COORDINATE_RANGE),
        FieldDecl::new("leader", ValueType::Bool)
            .with_default(Value::Bool(false))
            .in_aspect("graphics"),
    ]
}

// ----- resolution ----------------------------------------------------------------------------

fn corner(p: [f64; 2], u: [f64; 2], side: f64) -> [f64; 2] {
    [p[0] - u[1] * side, p[1] + u[0] * side]
}

/// The point where the infinite lines through `a` and `b` cross; `None` when they are parallel.
fn line_cross(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> Option<[f64; 2]> {
    let r = [a[1][0] - a[0][0], a[1][1] - a[0][1]];
    let s = [b[1][0] - b[0][0], b[1][1] - b[0][1]];
    let denominator = r[0] * s[1] - r[1] * s[0];
    if denominator.abs() < 1.0e-12 {
        return None;
    }
    let d = [b[0][0] - a[0][0], b[0][1] - a[0][1]];
    let t = (d[0] * s[1] - d[1] * s[0]) / denominator;
    Some([a[0][0] + r[0] * t, a[0][1] + r[1] * t])
}

/// The corner of `wall` at one end on its left or right face, where the face meets the wall it is
/// joined to there: the next one around the joint on that side, whether that ends at the joint or
/// runs through it. The square corner of the wall alone where it meets none.
fn joined_corner(
    snapshot: &Snapshot,
    object: &Object,
    wall: &Wall,
    at_end: bool,
    left: bool,
) -> [f64; 2] {
    let d = if at_end { wall.length() } else { 0.0 };
    let (p, t) = (wall.point_at(d), wall.tangent_at(d));
    let (low, high) = wall.extent();
    let plain = corner(p, t, if left { high } else { low });
    let Some(storey) = object.header.owner.filter(|_| !wall.is_arc()) else {
        return plain;
    };
    // Away from the joint along this wall, and the sense of turning toward the asked side.
    let away = if at_end { [-t[0], -t[1]] } else { t };
    let sense = if left == at_end { -1.0 } else { 1.0 };
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-3;
    let mut next: Option<(f64, [[f64; 2]; 2])> = None;
    for (id, other) in floor::storey_walls(snapshot, storey) {
        if id == object.id {
            continue;
        }
        let u = other.tangent_at(0.0);
        let rel = [p[0] - other.start[0], p[1] - other.start[1]];
        let along = rel[0] * u[0] + rel[1] * u[1];
        let across = u[0] * rel[1] - u[1] * rel[0];
        let (o_low, o_high) = other.extent();
        let ways: &[f64] = if near(p, other.start) {
            &[1.0]
        } else if near(p, other.end) {
            &[-1.0]
        } else if (0.0..=other.length()).contains(&along)
            && (o_low - 1.0e-3..=o_high + 1.0e-3).contains(&across)
        {
            &[1.0, -1.0]
        } else {
            continue;
        };
        for way in ways {
            let v = [u[0] * way, u[1] * way];
            let turn = (sense * (away[0] * v[1] - away[1] * v[0]))
                .atan2(away[0] * v[0] + away[1] * v[1])
                .rem_euclid(std::f64::consts::TAU);
            if turn > 1.0e-6 && next.is_none_or(|(least, _)| turn < least) {
                let side = if sense * way > 0.0 { o_low } else { o_high };
                next = Some((
                    turn,
                    [corner(other.start, u, side), corner(other.end, u, side)],
                ));
            }
        }
    }
    let face = [plain, [plain[0] + t[0], plain[1] + t[1]]];
    // A sharp angle would put the corner far away; there the joint is cut off.
    next.and_then(|(_, line)| line_cross(face, line))
        .filter(|q| (q[0] - plain[0]).hypot(q[1] - plain[1]) <= 4.0 * wall.thickness)
        .unwrap_or(plain)
}

fn wall_of(snapshot: &Snapshot, id: ObjectId) -> Option<(Arc<Object>, Wall)> {
    let object = spatial::get(snapshot, id)?;
    if spatial::type_of(snapshot, id).as_deref() != Some(WALL) {
        return None;
    }
    let wall = Wall::from_values(&object.values)?;
    Some((object, wall))
}

/// The point `anchor` is at now, from the current geometry of its element; `None` when it does not
/// resolve: the element is gone, is not of the kind the role needs, or has no such geometry.
#[must_use]
pub fn resolve(snapshot: &Snapshot, anchor: &Anchor) -> Option<[f64; 2]> {
    if anchor.role == Role::Free {
        return Some(anchor.at);
    }
    let id = anchor.object?;
    let key = spatial::type_of(snapshot, id)?;
    match anchor.role {
        Role::Free => Some(anchor.at),
        Role::Level => (key == types::LEVEL).then(|| {
            let level = spatial::get(snapshot, id)?;
            let z = types::meters(&level.values, types::level::ELEVATION)?;
            Some([anchor.at[0], z])
        })?,
        Role::Sill | Role::Head => {
            let (low, high) = heights(snapshot, id)?;
            let z = if anchor.role == Role::Sill { low } else { high };
            Some([anchor.at[0], z])
        }
        Role::Center => {
            let (low, high) = side_extent(snapshot, anchor.other?, id)?;
            Some([
                f64::midpoint(low[0], high[0]),
                f64::midpoint(low[1], high[1]),
            ])
        }
        Role::Start
        | Role::End
        | Role::FaceLeftStart
        | Role::FaceRightStart
        | Role::FaceLeftEnd
        | Role::FaceRightEnd => {
            let (object, wall) = wall_of(snapshot, id)?;
            let at_end = matches!(
                anchor.role,
                Role::End | Role::FaceLeftEnd | Role::FaceRightEnd
            );
            let left = matches!(anchor.role, Role::FaceLeftStart | Role::FaceLeftEnd);
            Some(match anchor.role {
                Role::Start | Role::End => wall.point_at(if at_end { wall.length() } else { 0.0 }),
                _ => joined_corner(snapshot, &object, &wall, at_end, left),
            })
        }
        Role::Insertion => {
            if !matches!(
                key.as_str(),
                DOOR | WINDOW | types::WALL_OPENING | types::FAMILY_INSERT
            ) {
                return taggable(&key).then(|| middle_of(snapshot, id)).flatten();
            }
            let object = spatial::get(snapshot, id)?;
            let (_, wall) = wall_of(snapshot, object.header.owner?)?;
            let item = Insert::of(snapshot, &object)?;
            Some(wall.point_at(item.distance))
        }
        Role::ArcCenter => Some(wall_of(snapshot, id)?.1.arc()?.center),
        Role::Crossing => {
            let (_, wall) = wall_of(snapshot, id)?;
            let (_, host) = wall_of(snapshot, anchor.other?)?;
            line_cross([wall.start, wall.end], [host.start, host.end])
        }
        Role::GridStart | Role::GridEnd => {
            if key != GRID {
                return None;
            }
            let grid = datum::Grid::from_values(&spatial::get(snapshot, id)?.values)?;
            Some(if anchor.role == Role::GridStart {
                grid.start
            } else {
                grid.end
            })
        }
    }
}

/// Whether the annotation's anchors all resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Every anchor resolves.
    Resolved,
    /// An anchor does not resolve (its element was deleted or no longer has the geometry).
    Orphaned,
}

/// The state of `annotation` now.
#[must_use]
pub fn state(snapshot: &Snapshot, annotation: &Annotation) -> State {
    if annotation
        .anchors
        .iter()
        .all(|a| resolve(snapshot, a).is_some())
    {
        State::Resolved
    } else {
        State::Orphaned
    }
}

/// An annotation of the document with its identifier and the plan view that holds it.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The annotation record.
    pub id: ObjectId,
    /// The plan view.
    pub view: ObjectId,
    /// Its authored data.
    pub annotation: Annotation,
}

impl Entry {
    /// The state of the entry now.
    #[must_use]
    pub fn state(&self, snapshot: &Snapshot) -> State {
        state(snapshot, &self.annotation)
    }
}

/// The annotations of the plan view `view`, in identifier order.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Vec<Entry> {
    spatial::children(snapshot, ANNOTATION, view)
        .into_iter()
        .take(MAX_PER_VIEW)
        .filter_map(|o| {
            Some(Entry {
                id: o.id,
                view,
                annotation: Annotation::from_values(&o.values)?,
            })
        })
        .collect()
}

/// A plan region: a part of a plan view that is cut at a height of its own.
#[derive(Debug, Clone)]
pub struct PlanRegion {
    /// The annotation.
    pub id: ObjectId,
    /// What it covers, in plan coordinates.
    pub area: arc_geom::Region,
    /// The height of its cut above the level, in meters.
    pub cut: f64,
    /// How far below its cut it looks; `None` looks as far down as the view.
    pub below: Option<f64>,
}

/// The plan regions that hold in the plan view `view`: its own, and those of the views that share
/// their annotations with it, in identifier order.
#[must_use]
pub fn plan_regions(snapshot: &Snapshot, view: ObjectId) -> Vec<PlanRegion> {
    crate::crop::family(snapshot, view)
        .into_iter()
        .flat_map(|v| of_view(snapshot, v))
        .filter(|e| e.annotation.kind == Kind::PlanRegion)
        .filter_map(|e| {
            let corners: Vec<[f64; 2]> = e.annotation.anchors.iter().map(|n| n.at).collect();
            let area = crate::floor::Boundary::polygons(vec![corners])
                .region()
                .ok()?;
            Some(PlanRegion {
                id: e.id,
                area,
                cut: e.annotation.offset,
                below: e.annotation.wrap,
            })
        })
        .collect()
}

/// The orphaned annotations of the document, in identifier order.
#[must_use]
pub fn orphans(snapshot: &Snapshot) -> Vec<Entry> {
    spatial::objects(snapshot, ANNOTATION)
        .into_iter()
        .filter_map(|o| {
            Some(Entry {
                id: o.id,
                view: o.header.owner?,
                annotation: Annotation::from_values(&o.values)?,
            })
        })
        .filter(|e| e.state(snapshot) == State::Orphaned)
        .collect()
}

/// The places of `annotation` in the plan: its anchors (at their last known position when they do
/// not resolve) and the text position of a note.
#[must_use]
pub fn points(snapshot: &Snapshot, annotation: &Annotation) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = annotation
        .anchors
        .iter()
        .map(|a| resolve(snapshot, a).unwrap_or(a.at))
        .collect();
    if annotation.kind == Kind::Text {
        out.extend(annotation.position);
    }
    out
}

/// The identifiers of the annotations and the elements of `ids`, for a command that must not mix
/// them: `(annotations, others)`.
#[must_use]
pub fn split(snapshot: &Snapshot, ids: &[ObjectId]) -> (Vec<ObjectId>, Vec<ObjectId>) {
    ids.iter()
        .copied()
        .partition(|id| spatial::type_of(snapshot, *id).as_deref() == Some(ANNOTATION))
}

// ----- the chain of a wall -------------------------------------------------------------------

/// The anchors of a dimension chain along `wall`, in order from its start to its end: the start,
/// the doors, windows and openings it hosts (their insertion points, when `openings`), the walls
/// whose location lines cross it (when `walls`) and the end. `None` when `wall` is not a straight
/// wall.
#[must_use]
pub fn wall_chain(
    snapshot: &Snapshot,
    wall: ObjectId,
    openings: bool,
    walls: bool,
) -> Option<Vec<Anchor>> {
    let (object, host) = wall_of(snapshot, wall)?;
    if host.is_arc() {
        return None;
    }
    let length = host.length();
    let u = host.tangent_at(0.0);
    let along = |p: [f64; 2]| (p[0] - host.start[0]) * u[0] + (p[1] - host.start[1]) * u[1];
    let mut found: Vec<(f64, Anchor)> = vec![
        (0.0, Anchor::on(Role::Start, wall, host.start)),
        (length, Anchor::on(Role::End, wall, host.end)),
    ];
    if openings {
        for (item, insert) in crate::insert::hosted(snapshot, wall) {
            if insert.distance > 0.0 && insert.distance < length {
                found.push((
                    insert.distance,
                    Anchor::on(Role::Insertion, item.id, host.point_at(insert.distance)),
                ));
            }
        }
    }
    if walls && let Some(storey) = object.header.owner {
        for other in spatial::children(snapshot, WALL, storey) {
            if other.id == wall {
                continue;
            }
            let Some(w) = Wall::from_values(&other.values) else {
                continue;
            };
            if w.is_arc() {
                continue;
            }
            let Some(p) = line_cross([host.start, host.end], [w.start, w.end]) else {
                continue;
            };
            let d = along(p);
            // The crossing is on this wall, and the other wall reaches the line (its body may
            // stop at the face of this one).
            let reach = (host.thickness + w.thickness) / 2.0 + 0.01;
            if d > 1.0e-6 && d < length - 1.0e-6 && distance_to_segment(p, w.start, w.end) <= reach
            {
                let mut anchor = Anchor::on(Role::Crossing, other.id, p);
                anchor.other = Some(wall);
                found.push((d, anchor));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Two things at one place measure nothing between them: the first stays.
    let mut anchors: Vec<(f64, Anchor)> = Vec::with_capacity(found.len());
    for (d, a) in found {
        if anchors.last().is_none_or(|(last, _)| d - last > 1.0e-6) {
            anchors.push((d, a));
        }
    }
    Some(anchors.into_iter().map(|(_, a)| a).collect())
}

fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - d[0] * t).hypot(p[1] - a[1] - d[1] * t)
}

// ----- the drawing ---------------------------------------------------------------------------

/// How a drawn text is placed at its point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// The point is the center of the text block.
    Center,
    /// The point is the top left of the text block.
    TopLeft,
}

/// A line, arc or polyline of an annotation.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// The annotation it belongs to.
    pub annotation: ObjectId,
    /// Which part of the annotation it is.
    pub part: Part,
    /// The curve, in the plan's model coordinates (meters).
    pub curve: Curve2,
    /// Whether the annotation is orphaned (drawn with an orphan marker).
    pub orphaned: bool,
    /// The lineweight on paper, in millimeters; `None` for a line that is not printed.
    pub lineweight: Option<f64>,
}

/// A filled region of an annotation (a filled arrowhead).
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    /// The screen lightness of a region of a detail (1 covers as paper, less prints gray);
    /// `None` for an arrowhead.
    pub background: Option<f32>,
    /// The annotation it belongs to.
    pub annotation: ObjectId,
    /// The closed outline.
    pub outline: Polyline2,
    /// Whether the annotation is orphaned.
    pub orphaned: bool,
}

/// A text of an annotation.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The annotation it belongs to.
    pub annotation: ObjectId,
    /// The text; lines are separated by `\n`.
    pub text: String,
    /// The point the text is placed at, in the plan's model coordinates.
    pub at: [f64; 2],
    /// How the text is placed at the point.
    pub align: Align,
    /// The direction of the baseline, in radians.
    pub rotation: f64,
    /// The text height, in meters.
    pub height: f64,
    /// Whether it replaces the measured value of a dimension; drawn inside a frame.
    pub overridden: bool,
    /// Whether the annotation is orphaned.
    pub orphaned: bool,
}

/// What a plan view's annotations draw.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    /// The document revision it was resolved against.
    pub source_revision: u64,
    /// Lines, arcs and polylines.
    pub strokes: Vec<Stroke>,
    /// Filled arrowheads.
    pub fills: Vec<Fill>,
    /// Texts.
    pub texts: Vec<Text>,
}

/// The width of a text of `chars` characters at `height`; a monospace estimate, as the drawing is
/// made without fonts.
pub(crate) fn text_width(chars: usize, height: f64) -> f64 {
    chars as f64 * 0.6 * height
}

/// `text` wrapped at `width` (a word longer than the width stays whole).
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn wrap(text: &str, width: Option<f64>, height: f64) -> Vec<String> {
    let columns = width
        // Clamped to 0..=1e6 first, so the cast cannot lose a sign or overflow.
        .map(|w| ((w / (0.6 * height)).floor().clamp(1.0, 1e6) as usize).max(1))
        .unwrap_or(usize::MAX);
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let joined = if line.is_empty() {
                word.chars().count()
            } else {
                line.chars().count() + 1 + word.chars().count()
            };
            if !line.is_empty() && joined > columns {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// The text of a tag that shows only the mark of its door or window, without the type.
pub const TAG_MARK: &str = "{mark}";

/// The middle of the plan extent of the element `id`, where its tag stands.
fn middle_of(snapshot: &Snapshot, id: ObjectId) -> Option<[f64; 2]> {
    // A beam keeps its middle whatever is joined to it.
    let body = spatial::get(snapshot, id).and_then(|o| crate::structural::plain_body(snapshot, &o));
    let mut points: Vec<[f64; 3]> = body.map_or_else(
        || crate::pick::outline(snapshot, &[], id).concat(),
        |b| (b.outlines.iter().flatten().map(|p| [p[0], p[1], 0.0])).collect(),
    );
    if points.is_empty()
        && let Some(c) = spatial::get(snapshot, id)
            .filter(|_| spatial::type_of(snapshot, id).as_deref() == Some(crate::types::COMPONENT))
            .and_then(|o| crate::family::loaded::Component::of(&o))
    {
        let corners = crate::family::loaded::outline(snapshot, &c);
        points.extend(corners.iter().map(|p| [p[0], p[1], 0.0]));
    }
    let first = points.first()?;
    let (low, high) = points.iter().fold((*first, *first), |(l, h), p| {
        (
            [l[0].min(p[0]), l[1].min(p[1]), l[2]],
            [h[0].max(p[0]), h[1].max(p[1]), h[2]],
        )
    });
    Some([
        f64::midpoint(low[0], high[0]),
        f64::midpoint(low[1], high[1]),
    ])
}

/// Where the element `id` stands in the drawing of `view` and which way: what a detail item that
/// follows it goes with. A wall stands at its start, anything else at its middle.
#[must_use]
pub fn stand(snapshot: &Snapshot, view: ObjectId, id: ObjectId) -> Option<([f64; 2], f64)> {
    let side = crate::model_view::settings(snapshot, view).is_some_and(|s| s.line.is_some());
    if side {
        let (low, high) = side_extent(snapshot, view, id)?;
        let middle = [0, 1].map(|k| f64::midpoint(low[k], high[k]));
        return Some((middle, 0.0));
    }
    if let Some((_, wall)) = wall_of(snapshot, id) {
        let u = wall.tangent_at(0.0);
        return Some((wall.start, u[1].atan2(u[0])));
    }
    if spatial::type_of(snapshot, id).as_deref() == Some(crate::types::COMPONENT) {
        let c = crate::family::loaded::Component::of(&*spatial::get(snapshot, id)?)?;
        return Some((c.origin, c.rotation));
    }
    Some((middle_of(snapshot, id)?, 0.0))
}

/// The element types a tag can name. Rooms carry their own labels.
pub const TAGGABLE: &[&str] = &[
    DOOR,
    WINDOW,
    crate::types::WALL_OPENING,
    crate::types::FAMILY_INSERT,
    WALL,
    crate::types::FLOOR,
    crate::types::ROOF,
    crate::types::ROOF_EXTRUSION,
    crate::types::CEILING,
    crate::types::STAIR,
    crate::types::RAMP,
    crate::types::RAILING,
    crate::types::COMPONENT,
    crate::types::COLUMN,
    crate::types::BEAM,
    crate::types::FOUNDATION,
    crate::types::REBAR,
    crate::types::RUN,
];

/// Whether a tag can name an element of the type `key`.
#[must_use]
pub fn taggable(key: &str) -> bool {
    TAGGABLE.contains(&key)
}

/// The text a tag shows. Without a `template`: the mark of the element (its name) and the name
/// of its type. A template is that text with `{mark}`, `{type}`, `{width}`, `{height}`,
/// `{material}` and `{keynote}` (of the outer layer's material) filled in.
#[must_use]
pub fn tag_text(
    snapshot: &Snapshot,
    element: ObjectId,
    template: Option<&str>,
    separator: char,
) -> Option<String> {
    let object = spatial::get(snapshot, element)?;
    if !spatial::type_of(snapshot, element).is_some_and(|k| taggable(&k)) {
        return None;
    }
    let mark = types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned();
    let element_type = crate::element_type::type_of_object(snapshot, &object).map(|(_, t)| t);
    let kind = element_type
        .as_ref()
        .and_then(|t| types::text(&t.values, 0).map(str::to_owned))
        .or_else(|| crate::rebar::label_of(snapshot, &object, separator))
        .or_else(|| structural_size(snapshot, &object));
    let Some(template) = template else {
        return Some(match kind {
            // Reinforcement goes by its position numbers.
            Some(kind) if spatial::type_of(snapshot, element).as_deref() == Some(types::REBAR) => {
                kind
            }
            Some(kind) => format!("{mark}\n{kind}"),
            None => mark,
        });
    };
    // The quantities and the materials are worked out only for a template that names them.
    let q = (template.contains("{width}") || template.contains("{height}"))
        .then(|| crate::quantity::of(snapshot, &object))
        .flatten();
    let units = spatial::unit_settings(snapshot);
    let length = |v: Option<f64>| {
        v.map(|v| {
            crate::schedule::number_text(&units, crate::schedule::Measure::Length, v, separator)
        })
        .unwrap_or_default()
    };
    let material = element_type
        .and_then(|t| crate::element_type::Layers::from_values(&t.values))
        .and_then(|l| l.layers.into_iter().find(|l| l.thickness > 1.0e-9))
        .map(|l| l.material)
        .unwrap_or_default();
    let keynote = template
        .contains("{keynote}")
        .then(|| crate::material::Library::of(snapshot))
        .and_then(|l| l.get(&material).map(|m| m.keynote.clone()))
        .unwrap_or_default();
    Some(
        template
            .replace("{mark}", &mark)
            .replace("{type}", kind.as_deref().unwrap_or_default())
            .replace("{width}", &length(q.as_ref().and_then(|q| q.width)))
            .replace("{height}", &length(q.as_ref().and_then(|q| q.height)))
            .replace("{material}", &material)
            .replace("{keynote}", &keynote)
            .replace("\\n", "\n"),
    )
}

/// What a tag says of a structural element in place of a type name: the section of a column or
/// beam, the plan size and thickness of a footing in centimeters.
fn structural_size(snapshot: &Snapshot, object: &Object) -> Option<String> {
    if let Some(f) = crate::foundation::Foundation::from_values(&object.values)
        .filter(|_| spatial::type_of(snapshot, object.id).as_deref() == Some(types::FOUNDATION))
    {
        let cm = |v: f64| (v * 100.0).round();
        let [w, l, t] = [cm(f.width), cm(f.length), cm(f.thickness)];
        // A strip has the length of what it stands under.
        return Some(if f.path.is_empty() && f.wall.is_none() {
            format!("{w}×{l}×{t}")
        } else {
            format!("{w}×{t}")
        });
    }
    crate::structural::body(snapshot, object).map(|b| b.section.name)
}

/// The height of the top of the highest floor of the view's storey under `p`, else the
/// elevation of the storey; in meters from the project zero.
#[must_use]
pub fn elevation_at(snapshot: &Snapshot, view: ObjectId, p: [f64; 2]) -> Option<f64> {
    let storey = spatial::get(snapshot, view)?.header.owner?;
    floor_at(snapshot, storey, p).or_else(|| {
        spatial::buildings(snapshot)
            .iter()
            .flat_map(|b| spatial::storeys(snapshot, b.id))
            .find(|s| s.storey.id == storey)
            .map(|s| s.elevation())
    })
}

/// Whether a floor of any storey lies over or under `p`.
fn is_built(snapshot: &Snapshot, p: [f64; 2]) -> bool {
    spatial::objects(snapshot, crate::types::FLOOR)
        .iter()
        .filter_map(|f| crate::floor::Derived::of(snapshot, f))
        .any(|f| {
            f.boundary
                .loops
                .first()
                .is_some_and(|outline| crate::topo::contains(outline, p))
        })
}

/// The highest top of the floors of `storey` at `p`.
fn floor_at(snapshot: &Snapshot, storey: ObjectId, p: [f64; 2]) -> Option<f64> {
    let floors = spatial::objects(snapshot, crate::types::FLOOR)
        .into_iter()
        .filter(|f| f.header.owner == Some(storey));
    let mut top: Option<f64> = None;
    for floor in floors {
        let Some(Ok(solid)) = crate::cleanup::floor_solid(snapshot, &floor) else {
            continue;
        };
        for face in 0..solid.faces().len() {
            if !solid.face_normal(face).is_some_and(|n| n.z > 0.0) {
                continue;
            }
            let Ok(triangles) = solid.triangulate_face(face, &Tolerance::DEFAULT) else {
                continue;
            };
            for [i, j, k] in triangles {
                let v = |i: u32| solid.vertices().get(i as usize).copied();
                let (Some(a), Some(b), Some(c)) = (v(i), v(j), v(k)) else {
                    continue;
                };
                // Barycentric coordinates in plan.
                let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
                let s = ((b.y - c.y) * (p[0] - c.x) + (c.x - b.x) * (p[1] - c.y)) / d;
                let t = ((c.y - a.y) * (p[0] - c.x) + (a.x - c.x) * (p[1] - c.y)) / d;
                if d != 0.0 && s >= 0.0 && t >= 0.0 && s + t <= 1.0 {
                    let z = s * a.z + t * b.z + (1.0 - s - t) * c.z;
                    top = Some(top.map_or(z, |best| best.max(z)));
                }
            }
        }
    }
    top
}

struct Pen<'a> {
    snapshot: &'a Snapshot,
    out: Drawing,
    separator: char,
    height: f64,
    sizes: Sizes,
    arrow: f64,
    /// Dimensions without their unit ([`units_hidden`]).
    plain: bool,
    /// The decimals of a length when the view sets them.
    decimals: Option<u8>,
    /// What the shapes of the detail components drawn so far look like.
    looks: std::collections::HashMap<String, Option<crate::detail_part::Look>>,
    /// The ground with its pits and roads, read by the first spot beside the building.
    ground: std::cell::OnceCell<Vec<crate::terrain::Piece>>,
}

/// The segments of the parallel lines at `angle`, `spacing` apart, inside the loop `points`.
fn hatch(points: &[Point2], angle: f64, spacing: f64) -> Vec<[Point2; 2]> {
    let u = direction(angle);
    let n = perp(u);
    let across: Vec<f64> = points.iter().map(|p| n.dot(&p.coords)).collect();
    let low = across.iter().copied().fold(f64::INFINITY, f64::min);
    let high = across.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut out = Vec::new();
    let mut t = low + spacing / 2.0;
    while spacing > 0.0 && t < high && out.len() < MAX_HATCH_LINES {
        let mut cuts: Vec<f64> = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .filter_map(|(a, b)| {
                let (p, q) = (n.dot(&a.coords) - t, n.dot(&b.coords) - t);
                ((p < 0.0) != (q < 0.0)).then(|| u.dot(&(a + (b - a) * (p / (p - q))).coords))
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.chunks_exact(2) {
            out.push([pair[0], pair[1]].map(|s| Point2::from(u * s + n * t)));
        }
        t += spacing;
    }
    out
}

/// The view setting under which dimensions are written without their unit: `hidden`.
pub const DIMENSION_UNITS: &str = "dimension_units";

/// Whether the dimensions of `view` leave their unit to the title block.
#[must_use]
pub fn units_hidden(snapshot: &Snapshot, view: ObjectId) -> bool {
    crate::view_settings::of_view(snapshot, view, DIMENSION_UNITS).as_deref() == Some("hidden")
}

/// The view setting of the mark at the ends of dimension lines: a key of [`TERMINATORS`].
pub const DIMENSION_TERMINATOR: &str = "dimension_terminator";
/// The view setting of the height of dimension texts on paper, in millimeters.
pub const DIMENSION_TEXT: &str = "dimension_text_height";
/// The view setting of the decimals of the lengths of dimensions.
pub const DIMENSION_DECIMALS: &str = "dimension_decimals";
/// The marks a dimension line can end with; the first is that of a view that names none.
pub const TERMINATORS: [&str; 5] = ["tick", "arrow", "open", "dot", "none"];
/// The heights a dimension text can have, in millimeters on paper.
pub const TEXT_RANGE: (f64, f64) = (1.0, 20.0);
/// The most decimals of the length of a dimension.
pub const MAX_DECIMALS: u8 = 6;
/// The distance between the lines of a baseline dimension, in text heights.
const BASELINE_STEP: f64 = 2.6;

/// How the dimensions of a view are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimensionStyle {
    /// The position in [`TERMINATORS`].
    pub terminator: usize,
    /// The text height, in millimeters on paper.
    pub text_height: f64,
    /// The decimals of a length; `None` for those of the project's units.
    pub decimals: Option<u8>,
    /// Whether the unit is left to the title block.
    pub plain: bool,
}

impl DimensionStyle {
    /// The style of `view`; a setting that does not read as its kind counts as not set.
    #[must_use]
    pub fn of(snapshot: &Snapshot, view: ObjectId) -> Self {
        let setting = |key| crate::view_settings::of_view(snapshot, view, key);
        Self {
            terminator: setting(DIMENSION_TERMINATOR)
                .and_then(|v| TERMINATORS.iter().position(|t| *t == v))
                .unwrap_or(0),
            text_height: setting(DIMENSION_TEXT)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|h| (TEXT_RANGE.0..=TEXT_RANGE.1).contains(h))
                .unwrap_or(paper::TEXT),
            decimals: setting(DIMENSION_DECIMALS)
                .and_then(|v| v.parse().ok())
                .filter(|d| *d <= MAX_DECIMALS),
            plain: units_hidden(snapshot, view),
        }
    }

    const fn arrow(self) -> Arrow {
        match self.terminator {
            1 => Arrow::ClosedFilled,
            2 => Arrow::Open,
            3 => Arrow::Dot,
            4 => Arrow::None,
            _ => Arrow::Tick,
        }
    }
}

/// The most hatch lines of one region and direction.
const MAX_HATCH_LINES: usize = 2_000;

/// How far from its element a tag stands before a leader ties them, in meters.
const TAG_LEADER: f64 = 1.2;

fn point(p: [f64; 2]) -> Point2 {
    Point2::new(p[0], p[1])
}

impl Pen<'_> {
    fn add(&mut self, annotation: ObjectId, drawn: Drawn, orphaned: bool) {
        for (part, curve) in drawn.strokes {
            self.out.strokes.push(Stroke {
                annotation,
                part,
                curve,
                orphaned,
                lineweight: Some(LINEWEIGHT),
            });
        }
        for (_, outline) in drawn.fills {
            self.out.fills.push(Fill {
                background: None,
                annotation,
                outline,
                orphaned,
            });
        }
    }

    /// A detail line with a weight of its own (its offset, in millimeters) or dashed.
    fn line(&mut self, id: ObjectId, a: &Annotation) {
        use crate::detail_set::{DASHED, WEIGHT_RANGE};
        let points: Vec<[f64; 2]> = a.anchors.iter().map(|n| n.at).collect();
        let dash = self.height * 1.2;
        let lines = if a.text.as_deref() == Some(DASHED) {
            dashes(&points, dash, dash / 2.0)
        } else {
            vec![points]
        };
        let mut drawn = Drawn::default();
        for line in lines {
            let line: Vec<Point2> = line.into_iter().map(point).collect();
            let _ = drawn.polyline(Part::Frame, &line);
        }
        let from = self.out.strokes.len();
        self.add(id, drawn, false);
        if a.offset > 0.0 {
            for stroke in self.out.strokes.iter_mut().skip(from) {
                stroke.lineweight = Some(a.offset.clamp(WEIGHT_RANGE.0, WEIGHT_RANGE.1));
            }
        }
    }

    /// The lines and fill of a detail item through the points of its anchors.
    fn detail(&mut self, id: ObjectId, a: &Annotation) {
        let points: Vec<Point2> = a.anchors.iter().map(|n| point(n.at)).collect();
        let mut drawn = Drawn::default();
        let mut stroke = |line: &[Point2]| {
            // A point clicked twice leaves no segment; the rest still draws.
            let _ = drawn.polyline(Part::Frame, line);
        };
        match (a.kind, points.as_slice()) {
            (Kind::Line, _) => stroke(&points),
            (Kind::Region | Kind::Mask, [first, .., _]) if points.len() >= 3 => {
                let mut closed = points.clone();
                closed.push(*first);
                let pattern = a.text.as_deref().unwrap_or_default();
                if a.kind == Kind::Mask || pattern != crate::detail_set::FILL {
                    stroke(&closed);
                }
                let background = match (a.kind, pattern) {
                    (Kind::Mask, _) => Some(1.0),
                    (_, "solid" | crate::detail_set::FILL) => Some(0.5),
                    _ => None,
                };
                if let Some(background) = background {
                    let vertices = points
                        .iter()
                        .map(|p| PolylineVertex::new(*p, 0.0))
                        .collect();
                    if let Ok(outline) = Polyline2::new(vertices, true) {
                        self.out.fills.push(Fill {
                            background: Some(background),
                            annotation: id,
                            outline,
                            orphaned: false,
                        });
                    }
                }
                // Hatch lines 2 mm apart on paper.
                let spacing = self.height * 0.8;
                let angles: &[f64] = match pattern {
                    "diagonal" => &[std::f64::consts::FRAC_PI_4],
                    "cross" => &[std::f64::consts::FRAC_PI_4, -std::f64::consts::FRAC_PI_4],
                    _ => &[],
                };
                for angle in angles {
                    for line in hatch(&points, *angle, spacing) {
                        stroke(&line);
                    }
                }
            }
            (Kind::Insulation, [from, to]) => {
                let (length, width) = ((to - from).norm(), a.offset.abs());
                if length > 0.0 && width > 0.0 {
                    let u = (to - from) / length;
                    let n = perp(u) * (width / 2.0);
                    let mut steps = 1_u32;
                    while f64::from(steps) * width / 2.0 < length && steps < 1_000 {
                        steps += 1;
                    }
                    let line: Vec<Point2> = (0..=steps)
                        .map(|k| {
                            let at = from + u * (length * f64::from(k) / f64::from(steps));
                            if k % 2 == 0 { at - n } else { at + n }
                        })
                        .collect();
                    stroke(&line);
                }
            }
            (Kind::BreakLine, [from, to]) => {
                let length = (to - from).norm();
                if length > 0.0 {
                    let u = (to - from) / length;
                    let (mid, step, side) = (
                        from + u * (length / 2.0),
                        u * self.height,
                        perp(u) * self.height,
                    );
                    stroke(&[
                        *from,
                        mid - step,
                        mid - step / 3.0 + side,
                        mid + step / 3.0 - side,
                        mid + step,
                        *to,
                    ]);
                }
            }
            _ => {}
        }
        self.add(id, drawn, false);
    }

    /// A detail component: its shape at its point, or at each place along its points.
    fn component(&mut self, id: ObjectId, a: &Annotation) {
        use crate::detail_part::{Look, look, places};
        use crate::detail_shape::Inside;
        let Some(key) = a.text.clone() else {
            return;
        };
        let snapshot = self.snapshot;
        let found: &Option<Look> = self
            .looks
            .entry(key)
            .or_insert_with_key(|key| look(snapshot, key));
        let Some(shape) = found else {
            return;
        };
        let points: Vec<[f64; 2]> = a.anchors.iter().map(|n| n.at).collect();
        let places = places(shape, &points, a.offset, a.wrap);
        let lines = shape.at(a.offset.abs());
        let mut drawn = Drawn::default();
        for (at, angle) in places {
            let (sin, cos) = (angle + a.rotation).sin_cos();
            for piece in &lines {
                let line: Vec<Point2> = piece
                    .points
                    .iter()
                    .map(|[x, y]| Point2::new(at[0] + x * cos - y * sin, at[1] + x * sin + y * cos))
                    .collect();
                let _ = drawn.polyline(Part::Frame, &line);
                let background = match piece.inside {
                    Inside::Open => continue,
                    Inside::Cover => Some(1.0),
                    Inside::Solid => None,
                };
                let vertices = line
                    .iter()
                    .skip(1)
                    .map(|p| PolylineVertex::new(*p, 0.0))
                    .collect();
                if let Ok(outline) = Polyline2::new(vertices, true) {
                    self.out.fills.push(Fill {
                        background,
                        annotation: id,
                        outline,
                        orphaned: false,
                    });
                }
            }
        }
        self.add(id, drawn, false);
    }

    /// The flat patterns of a page, or the marks of the parts in a plan.
    fn fabrication(&mut self, id: ObjectId, a: &Annotation, view: &Object) {
        let set = a.text.as_deref().and_then(|t| t.parse().ok());
        if !crate::crop::is_drafting(self.snapshot, view.id) {
            self.part_marks(id, set, view.header.owner);
            return;
        }
        let Some(at) = a.anchors.first().map(|n| n.at) else {
            return;
        };
        let parts = crate::fabrication::parts(self.snapshot, set);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a page number"
        )]
        let page = a.offset.max(0.0).round() as usize;
        let h = self.height;
        let width = a.wrap.unwrap_or(4.0);
        let pages = crate::fabrication::pages(&parts, width, blank_room(h));
        let mut cuts = Drawn::default();
        let mut folds = Vec::new();
        for laid in pages.into_iter().nth(page).unwrap_or_default() {
            let Some(part) = parts.get(laid.part) else {
                continue;
            };
            let place = |p: &[f64; 2]| [at[0] + laid.at[0] + p[0], at[1] + laid.at[1] + p[1]];
            let line: Vec<Point2> = laid
                .blank
                .outline
                .iter()
                .chain(laid.blank.outline.first())
                .map(|p| point(place(p)))
                .collect();
            let _ = cuts.polyline(Part::Frame, &line);
            folds.extend(laid.blank.folds.iter().map(|f| f.map(|p| place(&p))));
            let (w, l) = laid.blank.size();
            let times = part.count * laid.blank.count;
            let above = place(&[0.0, l]);
            for (k, text) in [
                format!("{}  {times} x", part.mark),
                format!("{:.0} x {:.0}", w * 1000.0, l * 1000.0),
            ]
            .into_iter()
            .enumerate()
            {
                let up = if k == 0 { 3.3 } else { 1.8 };
                self.out.texts.push(Text {
                    annotation: id,
                    text,
                    at: [above[0], above[1] + up * h],
                    align: Align::TopLeft,
                    rotation: 0.0,
                    height: h,
                    overridden: false,
                    orphaned: false,
                });
            }
        }
        self.add(id, cuts, false);
        for fold in folds {
            self.dashes(id, &fold, &[1.2 * h, 0.6 * h]);
        }
    }

    /// A tick at each joint and the mark beside the middle of each part of the runs of `storey`.
    /// A mark that would cover another one is left out: the 3D view and the list still tell the part.
    fn part_marks(&mut self, id: ObjectId, set: Option<ObjectId>, storey: Option<ObjectId>) {
        let (parts, places) = crate::fabrication::parts_in_place(self.snapshot, set);
        let h = self.height;
        let mut ticks = Drawn::default();
        let mut marked: Vec<([f64; 2], f64)> = Vec::new();
        for place in places.iter().filter(|p| p.storey == storey) {
            let Some(part) = parts.get(place.part) else {
                continue;
            };
            let [a, b] = place.ends.map(|p| point([p[0], p[1]]));
            let along = b - a;
            let length = along.norm();
            let half = part.section.0 / 2.0;
            let side = if length > half.max(1.0e-6) {
                let across = perp(along / length);
                for end in [a, b] {
                    let _ = ticks.polyline(
                        Part::Frame,
                        &[
                            end - across * (half + 0.4 * h),
                            end + across * (half + 0.4 * h),
                        ],
                    );
                }
                // Above a part that lies, left of one that stands.
                if across.y > 1.0e-6 || (across.y.abs() <= 1.0e-6 && across.x < 0.0) {
                    across
                } else {
                    -across
                }
            } else {
                Vector2::new(
                    std::f64::consts::FRAC_1_SQRT_2,
                    std::f64::consts::FRAC_1_SQRT_2,
                )
            };
            let at = a + along * 0.5 + side * (half + h);
            #[allow(clippy::cast_precision_loss, reason = "a short mark")]
            let wide = part.mark.chars().count() as f64 * 0.7 * h;
            let covers = |(p, w): &([f64; 2], f64)| {
                (p[0] - at.x).abs() < (w + wide) / 2.0 && (p[1] - at.y).abs() < 1.2 * h
            };
            if marked.iter().any(covers) {
                continue;
            }
            marked.push(([at.x, at.y], wide));
            self.out.texts.push(Text {
                annotation: id,
                text: part.mark.clone(),
                at: [at.x, at.y],
                align: Align::Center,
                rotation: 0.0,
                height: h,
                overridden: false,
                orphaned: false,
            });
        }
        self.add(id, ticks, false);
    }

    /// The dashed outline of a plan region, seen in the window and not printed.
    fn region(&mut self, id: ObjectId, a: &Annotation) {
        let mut points: Vec<[f64; 2]> = a.anchors.iter().map(|n| n.at).collect();
        points.extend(points.first().copied());
        let from = self.out.strokes.len();
        self.dashes(id, &points, &[1.2 * self.height, 0.6 * self.height]);
        for stroke in self.out.strokes.iter_mut().skip(from) {
            stroke.lineweight = None;
        }
    }

    /// The walking path between the two points: dashed, with an arrow at its end and its length;
    /// a straight line with a question mark when there is no way.
    fn travel(&mut self, id: ObjectId, a: &Annotation, view: ObjectId) {
        let [from, to, ..] = a.anchors[..] else {
            return;
        };
        let found = spatial::get(self.snapshot, view)
            .and_then(|v| crate::view::levels_of(self.snapshot, &v))
            .and_then(|(s, ..)| crate::travel::path(self.snapshot, s, from.at, to.at, a.offset));
        let (points, text) = found.map_or_else(
            || (vec![from.at, to.at], UNAVAILABLE.to_owned()),
            |p| {
                let unit = spatial::unit_settings(self.snapshot);
                let text = crate::units::length_text(p.length, unit, self.separator);
                (p.points, text)
            },
        );
        let h = self.height;
        self.dashes(id, &points, &[1.2 * h, 0.6 * h]);
        let longest = points
            .windows(2)
            .max_by(|v, w| {
                let length = |w: &[[f64; 2]]| (point(w[1]) - point(w[0])).norm();
                length(v).total_cmp(&length(w))
            })
            .map(|w| (point(w[0]), point(w[1])));
        if let [.., before, last] = points[..]
            && let Some(u) = unit(point(last) - point(before))
        {
            let (tip, back, side) = (point(last), u * self.arrow, perp(u) * (self.arrow / 4.0));
            let vertices = [tip, tip - back + side, tip - back - side]
                .map(|p| PolylineVertex::new(p, 0.0))
                .to_vec();
            if let Ok(outline) = Polyline2::new(vertices, true) {
                self.out.fills.push(Fill {
                    background: None,
                    annotation: id,
                    outline,
                    orphaned: false,
                });
            }
        }
        let Some((p, u)) = longest.and_then(|(p, q)| Some((p + (q - p) * 0.5, unit(q - p)?)))
        else {
            return;
        };
        let u = if u.x < -1.0e-9 || (u.x.abs() <= 1.0e-9 && u.y < 0.0) {
            -u
        } else {
            u
        };
        let at = p + perp(u) * h;
        self.out.texts.push(Text {
            annotation: id,
            text,
            at: [at.x, at.y],
            align: Align::Center,
            rotation: angle_of(u),
            height: h,
            overridden: false,
            orphaned: false,
        });
    }

    /// A matchline inside `crop`: heavy dashes and dots, with its text at the middle of its
    /// longest stretch.
    fn matchline(&mut self, id: ObjectId, a: &Annotation, crop: Option<&Crop>) {
        let h = self.height;
        let from = self.out.strokes.len();
        let mut longest: Option<(f64, Point2, Vector2)> = None;
        for w in a.anchors.windows(2) {
            let (p, q) = (w[0].at, w[1].at);
            let Some((p, q)) = (match crop {
                Some(crop) => crate::section_datums::clipped(p, q, crop).map(|c| (c.0, c.1)),
                None => Some((p, q)),
            }) else {
                continue;
            };
            self.dashes(id, &[p, q], &[4.0 * h, 0.8 * h, 0.8 * h, 0.8 * h]);
            let d = point(q) - point(p);
            let length = d.norm();
            if length > longest.map_or(0.0, |l| l.0) {
                longest = Some((length, point(p) + d * 0.5, d / length));
            }
        }
        for stroke in self.out.strokes.iter_mut().skip(from) {
            stroke.lineweight = Some(MATCHLINE_WEIGHT);
        }
        let (Some((_, middle, u)), Some(text)) = (longest, a.text.clone()) else {
            return;
        };
        // Readable from the bottom or the right.
        let u = if u.x < -1.0e-9 || (u.x.abs() <= 1.0e-9 && u.y < 0.0) {
            -u
        } else {
            u
        };
        let at = middle + perp(u) * h;
        self.out.texts.push(Text {
            annotation: id,
            text,
            at: [at.x, at.y],
            align: Align::Center,
            rotation: angle_of(u),
            height: h,
            overridden: false,
            orphaned: false,
        });
    }

    /// Strokes along `points` with the dashes and gaps of `pattern` by turns, in meters; the
    /// pattern starts again at each point.
    fn dashes(&mut self, id: ObjectId, points: &[[f64; 2]], pattern: &[f64]) {
        let mut drawn = Drawn::default();
        let mut left = MAX_DASHES;
        for w in points.windows(2) {
            let (p, q) = (point(w[0]), point(w[1]));
            let length = (q - p).norm();
            let mut s = 0.0;
            for (k, piece) in pattern.iter().cycle().enumerate() {
                if s >= length || left == 0 || *piece <= 0.0 {
                    break;
                }
                let end = (s + piece).min(length);
                if k % 2 == 0 {
                    let at = |s: f64| p + (q - p) * (s / length);
                    let _ = drawn.polyline(Part::Frame, &[at(s), at(end)]);
                    left -= 1;
                }
                s = end;
            }
        }
        self.add(id, drawn, false);
    }

    /// The scalloped outline of a revision cloud, with the revision's number at its first
    /// point.
    fn cloud(&mut self, id: ObjectId, a: &Annotation) {
        let points: Vec<Point2> = a.anchors.iter().map(|n| point(n.at)).collect();
        let Some(&first) = points.first() else {
            return;
        };
        // Twice the area, positive for a loop run counterclockwise: bumps bulge outward.
        let area: f64 = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(p, q)| p.x * q.y - q.x * p.y)
            .sum();
        let outward = if area >= 0.0 { -1.0 } else { 1.0 };
        let chord = self.height * 2.4;
        let mut line = vec![first];
        for (p, q) in points.iter().zip(points.iter().cycle().skip(1)) {
            let length = (q - p).norm();
            if length <= 0.0 || chord <= 0.0 {
                continue;
            }
            let mut bumps = 1_u32;
            while f64::from(bumps) * chord < length && bumps < 200 {
                bumps += 1;
            }
            let u = (q - p) / length;
            let n = perp(u) * outward;
            let radius = length / f64::from(bumps) / 2.0;
            for k in 0..bumps {
                let centre = p + u * (radius * f64::from(2 * k + 1));
                for step in 1..=8_u32 {
                    let t = std::f64::consts::PI * f64::from(step) / 8.0;
                    line.push(centre - u * (radius * t.cos()) + n * (radius * 0.7 * t.sin()));
                }
            }
        }
        let mut drawn = Drawn::default();
        let _ = drawn.polyline(Part::Frame, &line);
        self.add(id, drawn, false);
        if let Some(revision) = crate::revision::of_cloud(self.snapshot, a.text.as_deref()) {
            self.out.texts.push(Text {
                annotation: id,
                text: revision.number,
                at: [first.x, first.y],
                align: Align::Center,
                rotation: 0.0,
                height: self.height,
                overridden: false,
                orphaned: false,
            });
        }
    }

    /// A row for each type of the category that the model uses, below and right of the anchor:
    /// a swatch with the layers of the type, its name and its thickness.
    fn legend(&mut self, id: ObjectId, a: &Annotation) {
        let Some(kind) = a.text.as_deref().and_then(legend_category) else {
            return;
        };
        let Some(at) = a.anchors.first().map(|n| point(n.at)) else {
            return;
        };
        let used: std::collections::BTreeMap<ObjectId, _> =
            spatial::objects(self.snapshot, kind.instance_key())
                .iter()
                .filter_map(|o| element_type::type_of(self.snapshot, kind, &o.values))
                .map(|t| (t.id, t))
                .collect();
        if kind != TypeKind::Wall {
            self.pictures(id, kind, at);
            return;
        }
        let mut rows: Vec<(String, _)> = used
            .into_values()
            .map(|t| {
                let name = crate::types::text(&t.values, 0).unwrap_or_default();
                (name.to_owned(), t)
            })
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows.truncate(MAX_LEGEND_ROWS);
        let h = self.height;
        let (row, swatch) = (h * 3.0, h * 6.0);
        let mut drawn = Drawn::default();
        let mut line = |points: &[[f64; 2]]| {
            let points: Vec<Point2> = points.iter().map(|p| point(*p)).collect();
            let _ = drawn.polyline(Part::Frame, &points);
        };
        let mut widest = 0_usize;
        for (k, (name, t)) in (0_u32..).zip(&rows) {
            let top = at.y - row * f64::from(k);
            let (low, high) = (top - row * 0.8, top - row * 0.2);
            let (left, right) = (at.x, at.x + swatch);
            line(&[
                [left, low],
                [right, low],
                [right, high],
                [left, high],
                [left, low],
            ]);
            let mut label = name.clone();
            if let Some(layers) = element_type::Layers::from_values(&t.values)
                && layers.total() > 0.0
            {
                let mut depth = 0.0;
                for layer in layers.layers.iter().take(layers.layers.len() - 1) {
                    depth += layer.thickness;
                    let y = high - (high - low) * depth / layers.total();
                    line(&[[left, y], [right, y]]);
                }
                label = format!("{name}  ({:.0} mm)", layers.total() * 1000.0);
            }
            widest = widest.max(label.chars().count());
            self.out.texts.push(Text {
                annotation: id,
                text: label,
                at: [right + h, (low + high) / 2.0 + h / 2.0],
                align: Align::TopLeft,
                rotation: 0.0,
                height: h,
                overridden: false,
                orphaned: false,
            });
        }
        // The frame also gives a sheet the extent of the texts.
        #[allow(clippy::cast_precision_loss, reason = "a short name's length")]
        let width = swatch + h * 2.0 + h * 0.6 * widest as f64;
        let height = row * f64::from(u32::try_from(rows.len().max(1)).unwrap_or(1));
        let (left, right) = (at.x - h, at.x + width);
        line(&[
            [left, at.y],
            [right, at.y],
            [right, at.y - height],
            [left, at.y - height],
            [left, at.y],
        ]);
        self.add(id, drawn, false);
    }

    /// The doors or windows of the model at the scale of the view, right and below `at`: for each
    /// type and size the elevation from the side it faces with the way each pane opens, the clear
    /// widths of its panes, its type, its size with the height of the sill, and how many there are.
    #[allow(clippy::too_many_lines, reason = "one table, tile by tile")]
    fn pictures(&mut self, id: ObjectId, kind: TypeKind, at: Point2) {
        let mm = |v: f64| format!("{:.0}", v * 1000.0);
        let mut found: std::collections::BTreeMap<(String, String, String), (Insert, usize)> =
            std::collections::BTreeMap::new();
        for object in spatial::objects(self.snapshot, kind.instance_key()) {
            let Some(item) = Insert::of(self.snapshot, &object) else {
                continue;
            };
            let name = element_type::type_of(self.snapshot, kind, &object.values)
                .map(|t| {
                    crate::types::text(&t.values, 0)
                        .unwrap_or_default()
                        .to_owned()
                })
                .unwrap_or_default();
            let size = format!("{} x {}", mm(item.width), mm(item.height));
            let sill = if item.sill.abs() < 0.0005 {
                String::new()
            } else {
                format!("  h={}", mm(item.sill))
            };
            found.entry((name, size, sill)).or_insert((item, 0)).1 += 1;
        }
        let h = self.height;
        let items: Vec<_> = found.into_iter().take(MAX_LEGEND_ROWS).collect();
        let mut drawn = Drawn::default();
        let mut text = |text: String, x: f64, y: f64| {
            self.out.texts.push(Text {
                annotation: id,
                text,
                at: [x, y],
                align: Align::Center,
                rotation: 0.0,
                height: h,
                overridden: false,
                orphaned: false,
            });
        };
        let mut top = at.y;
        let mut right = at.x;
        for line in items.chunks(PICTURES_IN_A_ROW) {
            let high = line.iter().map(|(_, (i, _))| i.height).fold(0.0, f64::max);
            let base = top - h * 2.0 - high;
            let mut x = at.x;
            for ((name, size, sill), (item, count)) in line {
                let words = format!("{size}{sill}");
                let longest = name.chars().count().max(words.chars().count());
                #[allow(clippy::cast_precision_loss, reason = "a short name's length")]
                let wide = item.width.max(h * 0.6 * longest as f64) + h * 3.0;
                let middle = x + wide / 2.0;
                // On a straight wall of its own, seen from the side it faces.
                let item = Insert {
                    distance: 0.0,
                    ..*item
                };
                let wall = Wall {
                    start: [0.0, 0.0],
                    end: [1.0, 0.0],
                    thickness: 0.2,
                    core: [0.0, 0.2],
                    height: 3.0,
                    base_offset: 0.0,
                    location: LocationLine::default(),
                    start_join: JoinStyle::default(),
                    end_join: JoinStyle::default(),
                    bulge: 0.0,
                    lean: [0.0, 0.0],
                };
                let way = if item.facing == Facing::Exterior {
                    -1.0
                } else {
                    1.0
                };
                for shape in
                    insert::elevation_symbol(&wall, 0.0, &item, Detail::Medium).unwrap_or_default()
                {
                    let points: Vec<Point2> = shape
                        .iter()
                        .map(|p| Point2::new(middle + way * p[0], base + p[2] - item.sill))
                        .collect();
                    let _ = drawn.polyline(Part::Frame, &points);
                }
                let columns = crate::sash::parts(&item);
                let mut below = base - h;
                if columns.len() > 1 {
                    for column in
                        columns.chunk_by(|a, b| (a.0.distance - b.0.distance).abs() < 1e-9)
                    {
                        let pane = &column[0].0;
                        text(mm(pane.width), middle + way * pane.distance, below);
                    }
                    below -= h * 1.6;
                }
                text(name.clone(), middle, below);
                text(words, middle, below - h * 1.6);
                text(format!("\u{d7} {count}"), middle, below - h * 3.2);
                x += wide;
            }
            right = right.max(x);
            top = base - h * 8.0;
        }
        // The frame also gives a sheet the extent of the texts.
        let (right, low) = (right.max(at.x + h * 10.0), top.min(at.y - h * 3.0));
        let corners = [
            at,
            Point2::new(right, at.y),
            Point2::new(right, low),
            Point2::new(at.x, low),
            at,
        ];
        let _ = drawn.polyline(Part::Frame, &corners);
        self.add(id, drawn, false);
    }

    /// A rectangle of `width` by `height` about `center`, turned by `rotation`.
    fn frame(
        &mut self,
        annotation: ObjectId,
        center: Point2,
        rotation: f64,
        (width, height): (f64, f64),
        orphaned: bool,
    ) {
        let (u, v) = (direction(rotation), perp(direction(rotation)));
        let (hw, hh) = (
            width / 2.0 + self.height * 0.3,
            height / 2.0 + self.height * 0.2,
        );
        let corners = [
            center - u * hw - v * hh,
            center + u * hw - v * hh,
            center + u * hw + v * hh,
            center - u * hw + v * hh,
            center - u * hw - v * hh,
        ];
        let mut drawn = Drawn::default();
        if drawn.polyline(Part::Frame, &corners).is_ok() {
            self.add(annotation, drawn, orphaned);
        }
    }

    /// The outline of a tag around a text block of `(width, height)`; how far it reaches from the
    /// middle up and down.
    fn tag_outline(
        &mut self,
        id: ObjectId,
        shape: TagShape,
        at: [f64; 2],
        (width, height): (f64, f64),
        orphaned: bool,
    ) -> f64 {
        let (hw, hh) = (
            width / 2.0 + self.height * 0.3,
            height / 2.0 + self.height * 0.2,
        );
        // An arc of radius `r` about `(x, 0)` in `n` pieces.
        let arc = |x: f64, r: f64, from: f64, to: f64, n: u32| {
            (0..=n).map(move |i| {
                let t = from + (to - from) * f64::from(i) / f64::from(n);
                [x + r * t.cos(), r * t.sin()]
            })
        };
        let (half, tau) = (std::f64::consts::FRAC_PI_2, std::f64::consts::TAU);
        let corners: Vec<[f64; 2]> = match shape {
            TagShape::Plain => return hh,
            TagShape::Box => {
                self.frame(id, point(at), 0.0, (width, height), orphaned);
                return height;
            }
            TagShape::Circle => arc(0.0, hw.hypot(hh), 0.0, tau, 32).collect(),
            TagShape::Hexagon => vec![
                [hw + hh * 0.6, 0.0],
                [hw, hh],
                [-hw, hh],
                [-hw - hh * 0.6, 0.0],
                [-hw, -hh],
                [hw, -hh],
                [hw + hh * 0.6, 0.0],
            ],
            // The corners of the text lie on the sides.
            TagShape::Diamond => vec![
                [2.0 * hw, 0.0],
                [0.0, 2.0 * hh],
                [-2.0 * hw, 0.0],
                [0.0, -2.0 * hh],
                [2.0 * hw, 0.0],
            ],
            TagShape::Capsule => arc(hw, hh, -half, half, 12)
                .chain(arc(-hw, hh, half, 3.0 * half, 12))
                .chain([[hw, -hh]])
                .collect(),
        };
        let reach = corners.iter().map(|p| p[1]).fold(hh, f64::max);
        let points: Vec<Point2> = corners
            .iter()
            .map(|p| point([at[0] + p[0], at[1] + p[1]]))
            .collect();
        let mut drawn = Drawn::default();
        if drawn.polyline(Part::Frame, &points).is_ok() {
            self.add(id, drawn, orphaned);
        }
        reach
    }

    /// A measured length as this view writes it.
    fn length(&self, units: crate::units::UnitSettings, meters: f64) -> String {
        if let Some(decimals) = self.decimals {
            units.length_with(meters, self.separator, decimals, !self.plain)
        } else if self.plain {
            units.dimension_text(meters, self.separator)
        } else {
            units.length_text(meters, self.separator)
        }
    }

    /// The measured `value` as it is written, `replacement` put in its place, and its width.
    fn value_text(&self, value: &str, replacement: Option<&str>) -> (String, f64) {
        let text: String = dimension::text_runs(value, replacement, &ToleranceText::None)
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        let width = text_width(text.chars().count(), self.sizes.text_height);
        (text, width)
    }

    fn dimension(&mut self, id: ObjectId, a: &Annotation, orphaned: bool) {
        let points: Vec<Point2> = a
            .anchors
            .iter()
            .map(|anchor| point(resolve(self.snapshot, anchor).unwrap_or(anchor.at)))
            .collect();
        let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
            return;
        };
        if let Some(kind) = a.style.round_kind() {
            self.round_dimension(id, a, kind, &points, orphaned);
            return;
        }
        let along = match a.style {
            style if style.directed() => Some(direction(a.rotation)),
            _ => unit(last - first),
        };
        let Some(u) = along else {
            return;
        };
        match a.style {
            Style::Ordinate => self.ordinates(id, a, (&points, u), orphaned),
            Style::Baseline => {
                let away = |p: &Point2| u.dot(&(p - first));
                let step = perp(u) * (BASELINE_STEP * self.sizes.text_height).copysign(a.offset);
                for (k, p) in points.iter().enumerate().skip(1) {
                    // The nearest anchor on each side of the first has the innermost line.
                    let nearer = points.iter().enumerate().skip(1).filter(|(n, q)| {
                        (away(q) < 0.0) == (away(p) < 0.0)
                            && (away(q).abs(), *n) < (away(p).abs(), k)
                    });
                    let line = first + perp(u) * a.offset + step * nearer.count() as f64;
                    self.chain(id, a, (&[first, *p], u, line), orphaned);
                }
            }
            _ => {
                let line = first + perp(u) * a.offset;
                self.chain(id, a, (&points, u, line), orphaned);
            }
        }
    }

    /// An extension line per point with its distance from the first along `u` at the end.
    fn ordinates(
        &mut self,
        id: ObjectId,
        a: &Annotation,
        (points, u): (&[Point2], Vector2),
        orphaned: bool,
    ) {
        let Some(first) = points.first().copied() else {
            return;
        };
        let height = self.sizes.text_height;
        let out = perp(u) * 1.0_f64.copysign(a.offset);
        let mut rotation = angle_of(out);
        // Text reads from the bottom or from the right.
        let quarter = std::f64::consts::FRAC_PI_2;
        if rotation > quarter + 1e-9 || rotation <= -quarter + 1e-9 {
            rotation += std::f64::consts::PI;
        }
        let units = spatial::unit_settings(self.snapshot);
        let mut order: Vec<(f64, usize)> = points
            .iter()
            .enumerate()
            .map(|(k, p)| (u.dot(&(p - first)), k))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut free = f64::NEG_INFINITY;
        for (at, k) in order {
            let Some(p) = points.get(k) else {
                continue;
            };
            let value = if orphaned {
                UNAVAILABLE.to_owned()
            } else {
                self.length(units, at.abs())
            };
            let replacement = a.text.as_deref().filter(|_| points.len() == 2 && k > 0);
            let (text, width) = self.value_text(&value, replacement);
            // Texts closer than their height are moved apart, with a bend in the line.
            let shown = at.max(free);
            free = shown + height * 1.3;
            let across = out.dot(&(p - first));
            let end = first + u * at + out * a.offset.abs();
            let bend = first + u * shown + out * (a.offset.abs() + 2.0 * height);
            let sign = (a.offset.abs() - across).signum();
            let start = p + out * (sign * self.sizes.extension_offset);
            let mut drawn = Drawn::default();
            // A point on the line has no extension line before the bend.
            let _ = drawn.polyline(Part::Extension, &[start, end, bend]);
            self.add(id, drawn, orphaned);
            let center = bend + out * (self.sizes.gap + width / 2.0);
            if replacement.is_some() {
                self.frame(id, center, rotation, (width, height), orphaned);
            }
            self.out.texts.push(Text {
                annotation: id,
                text,
                at: [center.x, center.y],
                align: Align::Center,
                rotation,
                height,
                overridden: replacement.is_some(),
                orphaned,
            });
        }
    }

    /// The segments between the `points` along `u`, on the line through `line_position`.
    fn chain(
        &mut self,
        id: ObjectId,
        a: &Annotation,
        (points, u, line_position): (&[Point2], Vector2, Point2),
        orphaned: bool,
    ) {
        let rotation = angle_of(u);
        let height = self.sizes.text_height;
        let replacement = a.text.as_deref().filter(|_| a.anchors.len() == 2);
        let units = spatial::unit_settings(self.snapshot);
        // How far the last text was raised that did not fit between its lines.
        let mut raised = 0.0;
        for pair in points.windows(2) {
            let definition = Definition {
                kind: dimension::Kind::Linear,
                points: pair.to_vec(),
                line_position,
                text_position: None,
                rotation,
            };
            let Ok(measured) = dimension::measure(&definition, &Tolerance::DEFAULT) else {
                continue;
            };
            let value = if orphaned {
                UNAVAILABLE.to_owned()
            } else {
                self.length(units, measured)
            };
            let (text, width) = self.value_text(&value, replacement);
            let Ok(drawn) =
                dimension::geometry(&definition, &self.sizes, width, &Tolerance::DEFAULT)
            else {
                continue;
            };
            let placement = drawn.text;
            self.add(id, drawn, orphaned);
            if let Some(mut p) = placement {
                // A text that fits between its lines stays between them, also where the arrows do
                // not fit beside it: in a chain it would else stand on its neighbour.
                // One that does not fit in a chain stands above the others, and the next above it.
                let fits = width <= measured;
                if fits || points.len() > 2 {
                    let middle = pair[0] + (pair[1] - pair[0]) * 0.5;
                    p.center = p.center + u * u.dot(&(middle - p.center));
                }
                raised = match fits {
                    false if points.len() > 2 && raised <= height * 1.3 => raised + height * 1.3,
                    _ => 0.0,
                };
                p.center += perp(direction(p.rotation)) * raised;
                let overridden = replacement.is_some();
                if overridden {
                    self.frame(id, p.center, p.rotation, (width, height), orphaned);
                }
                self.out.texts.push(Text {
                    annotation: id,
                    text,
                    at: [p.center.x, p.center.y],
                    align: Align::Center,
                    rotation: p.rotation,
                    height,
                    overridden,
                    orphaned,
                });
            }
        }
    }

    fn round_dimension(
        &mut self,
        id: ObjectId,
        a: &Annotation,
        kind: dimension::Kind,
        points: &[Point2],
        orphaned: bool,
    ) {
        let Some(definition) = round_definition(kind, points, a.offset, a.rotation) else {
            return;
        };
        let Ok(measured) = dimension::measure(&definition, &Tolerance::DEFAULT) else {
            return;
        };
        let units = spatial::unit_settings(self.snapshot);
        let value = if orphaned {
            UNAVAILABLE.to_owned()
        } else {
            match kind {
                dimension::Kind::AngularPoints => units.angle_text(measured, self.separator),
                dimension::Kind::Radial => {
                    format!("R {}", self.length(units, measured))
                }
                dimension::Kind::Diameter => {
                    format!("\u{d8} {}", self.length(units, measured))
                }
                _ => format!("\u{2312} {}", self.length(units, measured)),
            }
        };
        let (text, width) = self.value_text(&value, a.text.as_deref());
        let Ok(drawn) = dimension::geometry(&definition, &self.sizes, width, &Tolerance::DEFAULT)
        else {
            return;
        };
        let placement = drawn.text;
        self.add(id, drawn, orphaned);
        if let Some(p) = placement {
            self.out.texts.push(Text {
                annotation: id,
                text,
                at: [p.center.x, p.center.y],
                align: Align::Center,
                rotation: p.rotation,
                height: self.sizes.text_height,
                overridden: a.text.is_some(),
                orphaned,
            });
        }
    }

    fn note(&mut self, id: ObjectId, a: &Annotation, orphaned: bool) {
        let at = a.position.unwrap_or_default();
        let text = crate::keynote::shown(a.text.as_deref().unwrap_or_default());
        let lines = wrap(&text, a.wrap, self.height);
        if let Some(anchor) = a.anchors.first().filter(|_| a.leader) {
            let tip = point(resolve(self.snapshot, anchor).unwrap_or(anchor.at));
            let from = Point2::new(at[0], at[1] - self.height / 2.0);
            if let Ok(drawn) = leader_geometry(&[tip, from], Arrow::ClosedFilled, self.arrow, 0.0) {
                self.add(id, drawn, orphaned);
            }
        }
        self.out.texts.push(Text {
            annotation: id,
            text: lines.join("\n"),
            at,
            align: Align::TopLeft,
            rotation: 0.0,
            height: self.height,
            overridden: false,
            orphaned,
        });
    }

    /// The height of the ground at `p`, beside the building.
    fn outside(&self, p: [f64; 2]) -> Option<f64> {
        let ground = self
            .ground
            .get_or_init(|| crate::site_region::ground(self.snapshot));
        let piece = ground
            .iter()
            .find(|g| crate::topo::contains(&g.points, p))?;
        (!is_built(self.snapshot, p)).then(|| piece.plane.z(p))
    }

    /// A marker with its tip on the point, and the elevation above it.
    fn spot(&mut self, id: ObjectId, a: &Annotation, view: ObjectId, orphaned: bool) {
        let Some(anchor) = a.anchors.first() else {
            return;
        };
        let p = resolve(self.snapshot, anchor).unwrap_or(anchor.at);
        let h = self.height;
        let mut drawn = Drawn::default();
        let marker = [
            [p[0], p[1]],
            [p[0] - h * 0.5, p[1] + h * 0.7],
            [p[0] + h * 0.5, p[1] + h * 0.7],
            [p[0], p[1]],
        ]
        .map(point);
        let _ = drawn.polyline(Part::Frame, &marker);
        let _ = drawn.polyline(Part::Frame, &[point(p), point([p[0] + h * 5.0, p[1]])]);
        self.add(id, drawn, orphaned);
        let text = if orphaned {
            UNAVAILABLE.to_owned()
        } else {
            let units = spatial::unit_settings(self.snapshot);
            // Up is the second coordinate of a section; a plan reads the floor under the point.
            let side =
                crate::model_view::settings(self.snapshot, view).is_some_and(|s| s.is_drawing());
            let z = if side {
                p[1]
            } else {
                self.outside(p)
                    .or_else(|| elevation_at(self.snapshot, view, p))
                    .unwrap_or_default()
            };
            crate::section_datums::level_text("", z, units, self.separator)
                .trim()
                .to_owned()
        };
        self.out.texts.push(Text {
            annotation: id,
            text,
            at: [p[0] + h * 0.8, p[1] + h * 1.9],
            align: Align::TopLeft,
            rotation: 0.0,
            height: h,
            overridden: false,
            orphaned,
        });
    }

    fn tag(&mut self, id: ObjectId, a: &Annotation, orphaned: bool) {
        let Some(anchor) = a.anchors.first() else {
            return;
        };
        let base = resolve(self.snapshot, anchor).unwrap_or(anchor.at);
        let off = a.position.unwrap_or_default();
        let at = [base[0] + off[0], base[1] + off[1]];
        let text = match anchor.object.filter(|_| !orphaned) {
            Some(element) => {
                // The mark-only template is the first line of the plain text.
                tag_text(self.snapshot, element, a.text.as_deref(), self.separator)
                    .unwrap_or_default()
            }
            None => UNAVAILABLE.to_owned(),
        };
        let lines: Vec<&str> = text.lines().collect();
        let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
        let block = (
            text_width(widest, self.height),
            self.height * lines.len().max(1) as f64,
        );
        let edge = self.tag_outline(id, a.shape, at, block, orphaned);
        // A tag that stands away from its element is tied to it by a line.
        let far = off[0].hypot(off[1]);
        if far > TAG_LEADER {
            let keep = 1.0 - (edge.max(self.height) / far).min(1.0);
            let end = point([base[0] + off[0] * keep, base[1] + off[1] * keep]);
            let mut drawn = Drawn::default();
            if drawn.polyline(Part::Frame, &[point(base), end]).is_ok() {
                self.add(id, drawn, orphaned);
            }
        }
        self.out.texts.push(Text {
            annotation: id,
            text,
            at,
            align: Align::Center,
            rotation: 0.0,
            height: self.height,
            overridden: false,
            orphaned,
        });
    }
}

/// What the annotations of the plan view, section or elevation `view` draw, resolved against `snapshot`: pure, without a
/// window or a font, in the plan's model coordinates, with sizes taken from the view's scale (a
/// text of 2.5 mm on paper at the scale denominator). Dimension values are measured from the
/// resolved anchors and written in the project's length unit with `separator` as the decimal
/// separator. An orphaned annotation keeps drawing at the last known positions of its anchors,
/// with its value unavailable ([`UNAVAILABLE`]) and its parts marked orphaned. Empty when `view` is
/// not a plan view.
#[must_use]
pub fn drawing(snapshot: &Snapshot, view: ObjectId, separator: char) -> Drawing {
    let plan = spatial::type_of(snapshot, view).as_deref() == Some(PLAN_VIEW);
    // The crop field is a field of plan view records only.
    let crop = spatial::get(snapshot, view)
        .filter(|_| plan)
        .and_then(|v| crate::crop::of(&v.values));
    let mut entries: Vec<Entry> = crate::crop::family(snapshot, view)
        .into_iter()
        .flat_map(|v| of_view(snapshot, v))
        .collect();
    if let Some(crop) = &crop {
        entries.retain(|e| {
            let a = &e.annotation;
            a.kind == Kind::Matchline
                || a.anchors.iter().any(|n| crop.contains(n.at))
                || a.position
                    .is_some_and(|p| a.kind == Kind::Text && crop.contains(p))
        });
    }
    let mut out = draw(snapshot, view, separator, (&entries, crop.as_ref()));
    out.texts.extend(callout_names(snapshot, view));
    out
}

/// The lowest and highest point of the element `id`, in model meters.
fn heights(snapshot: &Snapshot, id: ObjectId) -> Option<(f64, f64)> {
    // The outline of a roof is flat; its ridge and its eaves are what is asked for.
    if spatial::type_of(snapshot, id).as_deref() == Some(types::ROOF) {
        let object = spatial::get(snapshot, id)?;
        let surface = crate::roof::Derived::of(snapshot, &object).ok()?.surface;
        return Some((surface.base - surface.drop, surface.top()));
    }
    crate::pick::outline(snapshot, &[], id)
        .concat()
        .iter()
        .fold(None, |found, p| {
            let (low, high) = found.unwrap_or((p[2], p[2]));
            Some((low.min(p[2]), high.max(p[2])))
        })
}

/// The box of the element `id` in the drawing of the section or elevation `view`: along the view
/// and up, `(low, high)`.
#[must_use]
pub fn side_extent(
    snapshot: &Snapshot,
    view: ObjectId,
    id: ObjectId,
) -> Option<([f64; 2], [f64; 2])> {
    let settings = crate::model_view::settings(snapshot, view)?;
    let (a, b) = settings.line?;
    let width = settings.width();
    if width <= 0.0 {
        return None;
    }
    let along = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
    crate::pick::outline(snapshot, &[], id)
        .concat()
        .iter()
        .map(|p| [(p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1], p[2]])
        .fold(None, |found, p| {
            let (low, high) = found.unwrap_or((p, p));
            Some((
                [low[0].min(p[0]), low[1].min(p[1])],
                [high[0].max(p[0]), high[1].max(p[1])],
            ))
        })
}

/// The doors, windows and openings of the building of `view`, with their boxes in its drawing.
fn side_openings(
    snapshot: &Snapshot,
    view: ObjectId,
) -> impl Iterator<Item = (ObjectId, ([f64; 2], [f64; 2]))> + '_ {
    let building = spatial::get(snapshot, view).and_then(|v| v.header.owner);
    [DOOR, WINDOW, types::WALL_OPENING]
        .into_iter()
        .flat_map(move |key| spatial::objects(snapshot, key))
        .filter(move |o| building_of(snapshot, o.id) == building)
        .filter_map(move |o| Some((o.id, side_extent(snapshot, view, o.id)?)))
}

/// The building the element `id` stands in (a level or grid is owned by it).
#[must_use]
pub fn building_of(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    let mut at = spatial::get(snapshot, id)?.header.owner;
    // Element, host wall, storey, building.
    for _ in 0..3 {
        let owner = at?;
        if spatial::type_of(snapshot, owner).as_deref() == Some(types::BUILDING) {
            return Some(owner);
        }
        at = spatial::get(snapshot, owner)?.header.owner;
    }
    None
}

/// The anchor a point `at` (along the view and up) of the section or elevation `view` takes: a
/// level, sill or head within `aperture`, else the point itself.
#[must_use]
pub fn side_snap(snapshot: &Snapshot, view: ObjectId, at: [f64; 2], aperture: f64) -> Anchor {
    let building = spatial::get(snapshot, view).and_then(|v| v.header.owner);
    let levels = building
        .map(|b| spatial::levels(snapshot, b))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|l| {
            let z = types::meters(&l.values, types::level::ELEVATION)?;
            Some((Role::Level, l.id, z))
        });
    let openings = side_openings(snapshot, view)
        .filter(|(_, (low, high))| (low[0] - aperture..=high[0] + aperture).contains(&at[0]))
        .flat_map(|(id, (low, high))| [(Role::Sill, id, low[1]), (Role::Head, id, high[1])]);
    // An opening comes before a level at the same height: it is the more specific one.
    openings
        .chain(levels)
        .filter(|(_, _, z)| (z - at[1]).abs() <= aperture)
        .min_by(|a, b| (a.2 - at[1]).abs().total_cmp(&(b.2 - at[1]).abs()))
        .map_or_else(
            || Anchor::free(at),
            |(role, id, z)| Anchor::on(role, id, [at[0], z]),
        )
}

/// The element a tag at `at` of the section or elevation `view` names: the smallest taggable
/// element whose box holds the point, openings before the rest.
#[must_use]
pub fn side_element(snapshot: &Snapshot, view: ObjectId, at: [f64; 2]) -> Option<ObjectId> {
    let building = spatial::get(snapshot, view).and_then(|v| v.header.owner);
    let holds = |(low, high): &([f64; 2], [f64; 2])| {
        (low[0]..=high[0]).contains(&at[0]) && (low[1]..=high[1]).contains(&at[1])
    };
    let area = |(low, high): &([f64; 2], [f64; 2])| (high[0] - low[0]) * (high[1] - low[1]);
    #[allow(clippy::type_complexity, reason = "the shape is used once")]
    let smallest = |found: Vec<(ObjectId, ([f64; 2], [f64; 2]))>| {
        found
            .into_iter()
            .filter(|(_, b)| holds(b))
            .min_by(|a, b| area(&a.1).total_cmp(&area(&b.1)))
            .map(|(id, _)| id)
    };
    smallest(side_openings(snapshot, view).collect()).or_else(|| {
        smallest(
            ELEMENTS
                .iter()
                .filter(|key| taggable(key))
                .flat_map(|key| spatial::objects(snapshot, key))
                .filter(|o| building_of(snapshot, o.id) == building)
                .filter_map(|o| Some((o.id, side_extent(snapshot, view, o.id)?)))
                .collect(),
        )
    })
}

/// The names of the callouts of the plan view `view`, above the upper left corner of each
/// rectangle.
fn callout_names(snapshot: &Snapshot, view: ObjectId) -> Vec<Text> {
    let Some(scale) = spatial::get(snapshot, view)
        .and_then(|v| crate::view::settings_of(snapshot, &v))
        .map(|s| s.scale)
    else {
        return Vec::new();
    };
    let height = paper::TEXT * scale / 1000.0;
    crate::crop::children(snapshot, view, false)
        .iter()
        .filter(|v| !crate::plan::unmarked(snapshot, v.id))
        .filter_map(|v| {
            let crop = crate::crop::of(&v.values)?;
            Some(Text {
                annotation: v.id,
                // On a sheet the callout is named by its short `detail/sheet` reference.
                text: crate::sheet::reference_label(snapshot, v.id).or_else(|| {
                    crate::types::text(&v.values, crate::types::plan_view::NAME).map(str::to_owned)
                })?,
                at: [crop.min[0], crop.max[1] + height * 1.5],
                align: Align::TopLeft,
                rotation: 0.0,
                height,
                overridden: false,
                orphaned: false,
            })
        })
        .collect()
}

/// The drawing of the single annotation `id` of the plan view `view` as it would be with the
/// data `moved` (a drag in progress): nothing is stored, the document is not touched.
#[must_use]
pub fn preview(
    snapshot: &Snapshot,
    view: ObjectId,
    separator: char,
    id: ObjectId,
    moved: Annotation,
) -> Drawing {
    let entry = Entry {
        id,
        view,
        annotation: moved,
    };
    draw(snapshot, view, separator, (&[entry], None))
}

fn draw(
    snapshot: &Snapshot,
    view: ObjectId,
    separator: char,
    (entries, crop): (&[Entry], Option<&Crop>),
) -> Drawing {
    let out = Drawing {
        source_revision: snapshot.revision(),
        ..Drawing::default()
    };
    let Some(object) = spatial::get(snapshot, view) else {
        return out;
    };
    let Some(scale) = (if spatial::type_of(snapshot, view).as_deref() == Some(PLAN_VIEW) {
        crate::view::settings_of(snapshot, &object).map(|s| s.scale)
    } else {
        crate::model_view::effective(snapshot, &object)
            .filter(crate::model_view::ModelView::is_drawing)
            .map(|s| s.scale)
    }) else {
        return out;
    };
    let mm = scale / 1000.0;
    let height = paper::TEXT * mm;
    let style = DimensionStyle::of(snapshot, view);
    let sizes = Sizes {
        text_height: style.text_height * mm,
        gap: paper::GAP * mm,
        arrow: style.arrow(),
        // A mark stands in the same proportion to a larger or smaller text.
        arrow_size: paper::ARROW * mm * style.text_height / paper::TEXT,
        extension_offset: paper::EXTENSION_OFFSET * mm,
        extension_beyond: paper::EXTENSION_BEYOND * mm,
        above: true,
    };
    let mut pen = Pen {
        snapshot,
        out,
        separator,
        height,
        sizes,
        arrow: paper::ARROW * mm,
        plain: style.plain,
        decimals: style.decimals,
        looks: std::collections::HashMap::new(),
        ground: std::cell::OnceCell::new(),
    };
    for entry in entries {
        let orphaned = entry.state(snapshot) == State::Orphaned;
        let a = &entry.annotation;
        match a.kind {
            Kind::Dimension => pen.dimension(entry.id, a, orphaned),
            Kind::Text => pen.note(entry.id, a, orphaned),
            Kind::RevisionCloud => pen.cloud(entry.id, a),
            Kind::Legend => pen.legend(entry.id, a),
            Kind::PlanRegion => pen.region(entry.id, a),
            Kind::Matchline => pen.matchline(entry.id, a, crop),
            Kind::Line if a.offset > 0.0 || a.text.is_some() => pen.line(entry.id, a),
            Kind::Line | Kind::Region | Kind::Mask | Kind::Insulation | Kind::BreakLine => {
                pen.detail(entry.id, a);
            }
            Kind::Component => pen.component(entry.id, a),
            Kind::Fabrication => pen.fabrication(entry.id, a, &object),
            Kind::TravelPath => pen.travel(entry.id, a, view),
            Kind::Tag => pen.tag(entry.id, a, orphaned),
            Kind::SpotElevation => pen.spot(entry.id, a, view, orphaned),
        }
    }
    pen.out
}

/// The dashes of `on` meters with gaps of `off` along `points`.
fn dashes(points: &[[f64; 2]], on: f64, off: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let (mut left, mut drawing) = (on, true);
    let mut current: Vec<[f64; 2]> = points.first().copied().into_iter().collect();
    for (a, b) in points.iter().zip(points.iter().skip(1)) {
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut done = 0.0;
        while length - done > left && out.len() < MAX_DASHES {
            done += left;
            let t = done / length;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if drawing {
                current.push(p);
                out.push(std::mem::take(&mut current));
            } else {
                current = vec![p];
            }
            drawing = !drawing;
            left = if drawing { on } else { off };
        }
        left -= length - done;
        if drawing {
            current.push(*b);
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// The gap between flat patterns drawn with texts `height` meters high, and the width of the text
/// above each.
#[must_use]
pub fn blank_room(height: f64) -> (f64, f64) {
    (2.5 * height, 9.0 * height)
}

/// The lineweight of annotation strokes, in millimeters.
pub const LINEWEIGHT: f64 = 0.18;
/// The lineweight of a matchline, in millimeters.
const MATCHLINE_WEIGHT: f64 = 0.7;
/// The most dashes of one annotation.
const MAX_DASHES: usize = 5_000;

/// A display primitive of `shape` drawn by the record `source`, in `color` and `lineweight`
/// millimeters, continuous and at every scale.
pub(crate) fn primitive(
    source: ObjectId,
    shape: arc_draft::display::Shape,
    part: u32,
    color: arc_base::Color,
    lineweight: f64,
) -> arc_draft::display::Primitive {
    use arc_doc::ColorValue;
    use arc_draft::appearance::{Source, Sourced};
    arc_draft::display::Primitive {
        shape,
        color: Some(Sourced {
            value: ColorValue {
                rgba: color,
                source: None,
            },
            source: Source::Object,
        }),
        linetype: Some(Sourced {
            value: None,
            source: Source::Object,
        }),
        lineweight: Some(Sourced {
            value: Some(lineweight),
            source: Source::Object,
        }),
        transparency: Some(Sourced {
            value: 0.0,
            source: Source::Default,
        }),
        linetype_scale: 1.0,
        continuous: false,
        layers: Vec::new(),
        draw_order: 0,
        source,
        path: Vec::new(),
        part,
        annotation_scale: None,
    }
}

/// The part of the fill of a masking region; an output without opaque fills leaves it out.
pub const MASK_PART: u32 = u32::MAX - 1;

/// The strokes and fills of `drawing` as display primitives of `arc-draft`, in the plan's
/// coordinates, for the extraction of a plan view and for sheets: one primitive per stroke and per
/// filled arrowhead, sourced at the annotation, with the part of the annotation as `part`.
/// Colors follow the screen convention of model primitives (light on a dark background), which a
/// sheet prints inverted: annotations are white, so they print black, and orphaned ones mid gray.
/// Texts are not primitives (no font is loaded here): the consumer draws [`Drawing::texts`].
#[must_use]
pub fn primitives(drawing: &Drawing) -> Vec<arc_draft::display::Primitive> {
    use arc_base::Color;
    use arc_draft::display::Shape;
    let make = |annotation: ObjectId, shape: Shape, part: u32, orphaned: bool, weight: f64| {
        let color = if orphaned {
            Color::new(0.5, 0.5, 0.5, 1.0)
        } else {
            Color::WHITE
        };
        primitive(annotation, shape, part, color, weight)
    };
    let strokes = drawing.strokes.iter().filter_map(|s| {
        Some(make(
            s.annotation,
            Shape::Stroke {
                curve: s.curve.clone(),
                drawn: None,
            },
            s.part as u32,
            s.orphaned,
            s.lineweight?,
        ))
    });
    let fill = |f: &Fill| {
        let shape = Shape::Fill(f.outline.clone());
        match f.background {
            Some(light) => {
                let color = Color::new(light, light, light, 1.0);
                let part = if light >= 1.0 {
                    MASK_PART
                } else {
                    Part::Frame as u32
                };
                primitive(f.annotation, shape, part, color, LINEWEIGHT)
            }
            // A fill keeps its lightness on paper, while a line is printed reversed.
            None => {
                let light = if f.orphaned { 0.5 } else { 0.0 };
                let color = Color::new(light, light, light, 1.0);
                primitive(f.annotation, shape, Part::Arrow as u32, color, LINEWEIGHT)
            }
        }
    };
    // A region lies under every line, so a mask covers the model and no annotation.
    let under = drawing.fills.iter().filter(|f| f.background.is_some());
    let arrows = drawing.fills.iter().filter(|f| f.background.is_none());
    under
        .map(fill)
        .chain(strokes)
        .chain(arrows.map(fill))
        .collect()
}

/// The value a dimension measures now, in meters, for each of its segments; empty while it is
/// orphaned or has no two anchors.
#[must_use]
pub fn measured(snapshot: &Snapshot, annotation: &Annotation) -> Vec<f64> {
    let Some(points) = annotation
        .anchors
        .iter()
        .map(|a| resolve(snapshot, a).map(point))
        .collect::<Option<Vec<_>>>()
    else {
        return Vec::new();
    };
    let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
        return Vec::new();
    };
    if let Some(kind) = annotation.style.round_kind() {
        return round_definition(kind, &points, annotation.offset, annotation.rotation)
            .and_then(|d| dimension::measure(&d, &Tolerance::DEFAULT).ok())
            .into_iter()
            .collect();
    }
    let Some(u) = (match annotation.style {
        style if style.directed() => Some(direction(annotation.rotation)),
        _ => unit(last - first),
    }) else {
        return Vec::new();
    };
    if matches!(annotation.style, Style::Baseline | Style::Ordinate) {
        return points
            .iter()
            .skip(1)
            .map(|p| ((p - first) as Vector2).dot(&u).abs())
            .collect();
    }
    points
        .windows(2)
        .map(|w| ((w[1] - w[0]) as Vector2).dot(&u).abs())
        .collect()
}
