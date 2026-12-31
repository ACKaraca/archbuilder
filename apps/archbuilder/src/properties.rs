//! The property grid: the fields of the selected objects with readable names and values, lengths
//! in the project's unit. A storey shows its level's elevation as its own. A wall, floor, door or
//! window shows its type as a choice second (one choice retypes the whole selection) and the
//! values its type decides read-only. An edit becomes an
//! intent for `archbuilder.property.set`.

use arc_app::shell::{Action, Panel, PanelContext, ShellAction};
use arc_base::Dimension;
use arc_doc::schema::FieldDecl;
use arc_doc::{Bound, Object, Snapshot, Value, ValueType};
use arc_ui::egui::{Align, Layout, ScrollArea, Ui};
use arc_ui::{
    GridContext, Intent, Localize, PropertyGrid, PropertyModel, PropertyObject, PropertyRow,
    Shown as Mixture,
};
use archbuilder_commands::family_project::VALUE_FIELD as FAMILY_VALUE_FIELD;
use archbuilder_commands::project_parameter::FIELD_PREFIX as PARAMETER_FIELD;
use archbuilder_commands::structure::PROPERTY_SET;
use archbuilder_model::element_type::{self as et, TypeKind};
use archbuilder_model::expr::{DataType, Evaluated, Stored};
use archbuilder_model::spatial;
use archbuilder_model::types::{
    self, BUILDING, DOOR, ELEVATION_RANGE, FLOOR, LEVEL, PROJECT, ROOF, ROOM, SITE, STAIR, STOREY,
    WALL, WINDOW, level, storey,
};
use archbuilder_model::units::UnitKind;
use archbuilder_model::view::PlanView;

pub mod kit;
pub(crate) mod picture;
mod running_view;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

/// What a derived value shows while the extraction workers still derive it.
const PENDING: &str = "…";

/// The readable name of every field, enum variant and aspect the grid can show.
const LABELS: &[(&str, Message)] = &[
    (
        "option",
        Message {
            message_id: "ab-prop-design-option",
        },
    ),
    (
        "path",
        Message {
            message_id: "ab-prop-link-path",
        },
    ),
    (
        "underlay_scale",
        Message {
            message_id: "ab-prop-underlay-scale",
        },
    ),
    (
        "model_unit",
        Message {
            message_id: "ab-prop-model-unit",
        },
    ),
    (
        "y_up",
        Message {
            message_id: "ab-prop-model-y-up",
        },
    ),
    (
        "model_size",
        Message {
            message_id: "ab-prop-model-size",
        },
    ),
    (
        "underlay_page",
        Message {
            message_id: "ab-prop-underlay-page",
        },
    ),
    (
        "underlay_everywhere",
        Message {
            message_id: "ab-prop-underlay-everywhere",
        },
    ),
    (
        "underlay_storey",
        Message {
            message_id: "ab-prop-underlay-storey",
        },
    ),
    (
        "hash",
        Message {
            message_id: "ab-prop-link-hash",
        },
    ),
    (
        "z",
        Message {
            message_id: "ab-prop-point-z",
        },
    ),
    (
        "interval",
        Message {
            message_id: "ab-prop-interval",
        },
    ),
    (
        "material",
        Message {
            message_id: "ab-prop-material",
        },
    ),
    (
        "point_count",
        Message {
            message_id: "ab-prop-point-count",
        },
    ),
    (
        "earth_cut",
        Message {
            message_id: "ab-prop-earth-cut",
        },
    ),
    (
        "earth_fill",
        Message {
            message_id: "ab-prop-earth-fill",
        },
    ),
    (
        "earth_back",
        Message {
            message_id: "ab-prop-earth-back",
        },
    ),
    (
        "space",
        Message {
            message_id: "ab-prop-pit-space",
        },
    ),
    (
        "batter",
        Message {
            message_id: "ab-prop-batter",
        },
    ),
    (
        "filled",
        Message {
            message_id: "ab-prop-pit-filled",
        },
    ),
    (
        "road_width",
        Message {
            message_id: "ab-prop-road-width",
        },
    ),
    (
        "walk_width",
        Message {
            message_id: "ab-prop-walk-width",
        },
    ),
    (
        "road_radius",
        Message {
            message_id: "ab-prop-road-radius",
        },
    ),
    (
        "road_grade",
        Message {
            message_id: "ab-prop-road-grade",
        },
    ),
    (
        "bench_height",
        Message {
            message_id: "ab-prop-pit-bench-height",
        },
    ),
    (
        "bench_width",
        Message {
            message_id: "ab-prop-pit-bench-width",
        },
    ),
    (
        "ramp_width",
        Message {
            message_id: "ab-prop-pit-ramp-width",
        },
    ),
    (
        "ramp_grade",
        Message {
            message_id: "ab-prop-pit-ramp-grade",
        },
    ),
    (
        "ramp_side",
        Message {
            message_id: "ab-prop-pit-ramp-side",
        },
    ),
    (
        "cross_slope",
        Message {
            message_id: "ab-prop-cross-slope",
        },
    ),
    (
        "one_sided",
        Message {
            message_id: "ab-prop-one-sided",
        },
    ),
    (
        "curve_radius",
        Message {
            message_id: "ab-prop-curve-radius",
        },
    ),
    (
        "road_heights",
        Message {
            message_id: "ab-prop-road-heights",
        },
    ),
    (
        "road_length",
        Message {
            message_id: "ab-prop-road-length",
        },
    ),
    (
        "closure",
        Message {
            message_id: "ab-prop-closure",
        },
    ),
    (
        "setback",
        Message {
            message_id: "ab-prop-setback",
        },
    ),
    (
        "stall_width",
        Message {
            message_id: "ab-prop-stall-width",
        },
    ),
    (
        "stall_depth",
        Message {
            message_id: "ab-prop-stall-depth",
        },
    ),
    (
        "stall_angle",
        Message {
            message_id: "ab-prop-stall-angle",
        },
    ),
    (
        "accessible",
        Message {
            message_id: "ab-prop-accessible",
        },
    ),
    (
        "stall_count",
        Message {
            message_id: "ab-prop-stall-count",
        },
    ),
    (
        "domain",
        Message {
            message_id: "ab-prop-run-domain",
        },
    ),
    (
        "diameter",
        Message {
            message_id: "ab-prop-run-diameter",
        },
    ),
    (
        "insulation",
        Message {
            message_id: "ab-prop-run-insulation",
        },
    ),
    (
        "lining",
        Message {
            message_id: "ab-prop-run-lining",
        },
    ),
    (
        "run_system",
        Message {
            message_id: "ab-prop-run-system",
        },
    ),
    (
        "run_type",
        Message {
            message_id: "ab-prop-run-type",
        },
    ),
    (
        "hanger_spacing",
        Message {
            message_id: "ab-prop-run-hanger-spacing",
        },
    ),
    (
        "hanger_group",
        Message {
            message_id: "ab-prop-run-hanger-group",
        },
    ),
    (
        "run_size",
        Message {
            message_id: "ab-prop-run-size",
        },
    ),
    (
        "run_length",
        Message {
            message_id: "ab-prop-run-length",
        },
    ),
    (
        "duct",
        Message {
            message_id: "ab-variant-run-duct",
        },
    ),
    (
        "pipe",
        Message {
            message_id: "ab-variant-run-pipe",
        },
    ),
    (
        "tray",
        Message {
            message_id: "ab-variant-run-tray",
        },
    ),
    (
        "conduit",
        Message {
            message_id: "ab-variant-run-conduit",
        },
    ),
    (
        "rect",
        Message {
            message_id: "ab-variant-run-rect",
        },
    ),
    (
        "round",
        Message {
            message_id: "ab-variant-run-round",
        },
    ),
    (
        "oval",
        Message {
            message_id: "ab-variant-run-oval",
        },
    ),
    (
        "ladder",
        Message {
            message_id: "ab-variant-run-ladder",
        },
    ),
    (
        "show_ducts",
        Message {
            message_id: "ab-prop-view-show-ducts",
        },
    ),
    (
        "show_pipes",
        Message {
            message_id: "ab-prop-view-show-pipes",
        },
    ),
    (
        "show_electrical",
        Message {
            message_id: "ab-prop-view-show-electrical",
        },
    ),
    (
        "phase_created",
        Message {
            message_id: "ab-prop-phase-created",
        },
    ),
    (
        "phase_demolished",
        Message {
            message_id: "ab-prop-phase-demolished",
        },
    ),
    (
        "ifc_class",
        Message {
            message_id: "ab-prop-ifc-class",
        },
    ),
    (
        "predefined_type",
        Message {
            message_id: "ab-prop-predefined-type",
        },
    ),
    (
        "object_type",
        Message {
            message_id: "ab-prop-object-type",
        },
    ),
    (
        "tag",
        Message {
            message_id: "ab-prop-tag",
        },
    ),
    (
        "source_schema",
        Message {
            message_id: "ab-prop-source-schema",
        },
    ),
    (
        "foreign_extent",
        Message {
            message_id: "ab-prop-foreign-extent",
        },
    ),
    (
        "work_plane",
        Message {
            message_id: "ab-prop-work-plane",
        },
    ),
    (
        "parameters",
        Message {
            message_id: "ab-prop-parameters",
        },
    ),
    (
        "cut",
        Message {
            message_id: "ab-prop-view-cut",
        },
    ),
    (
        "bottom",
        Message {
            message_id: "ab-prop-view-bottom",
        },
    ),
    (
        "depth",
        Message {
            message_id: "ab-prop-view-depth",
        },
    ),
    (
        "top",
        Message {
            message_id: "ab-prop-view-top",
        },
    ),
    (
        "overhead",
        Message {
            message_id: "ab-prop-view-overhead",
        },
    ),
    (
        "scale",
        Message {
            message_id: "ab-prop-view-scale",
        },
    ),
    (
        "detail",
        Message {
            message_id: "ab-prop-view-detail",
        },
    ),
    (
        "underlay",
        Message {
            message_id: "ab-prop-view-underlay",
        },
    ),
    (
        "show_walls",
        Message {
            message_id: "ab-prop-view-show-walls",
        },
    ),
    (
        "show_floors",
        Message {
            message_id: "ab-prop-view-show-floors",
        },
    ),
    (
        "show_roofs",
        Message {
            message_id: "ab-prop-view-show-roofs",
        },
    ),
    (
        "show_ceilings",
        Message {
            message_id: "ab-prop-view-show-ceilings",
        },
    ),
    (
        "show_doors",
        Message {
            message_id: "ab-prop-view-show-doors",
        },
    ),
    (
        "show_windows",
        Message {
            message_id: "ab-prop-view-show-windows",
        },
    ),
    (
        "show_stairs",
        Message {
            message_id: "ab-prop-view-show-stairs",
        },
    ),
    (
        "show_rooms",
        Message {
            message_id: "ab-prop-view-show-rooms",
        },
    ),
    (
        "show_openings",
        Message {
            message_id: "ab-prop-view-show-openings",
        },
    ),
    (
        "show_railings",
        Message {
            message_id: "ab-prop-view-show-railings",
        },
    ),
    (
        "show_ramps",
        Message {
            message_id: "ab-prop-view-show-ramps",
        },
    ),
    (
        "show_components",
        Message {
            message_id: "ab-prop-view-show-components",
        },
    ),
    (
        "view_storey",
        Message {
            message_id: "ab-prop-view-view-storey",
        },
    ),
    (
        "view_hidden",
        Message {
            message_id: "ab-prop-view-view-hidden",
        },
    ),
    (
        "coarse",
        Message {
            message_id: "ab-prop-view-coarse",
        },
    ),
    (
        "medium",
        Message {
            message_id: "ab-prop-view-medium",
        },
    ),
    (
        "fine",
        Message {
            message_id: "ab-prop-view-fine",
        },
    ),
    (
        "height_offset",
        Message {
            message_id: "ab-prop-height-offset",
        },
    ),
    (
        "grid_x",
        Message {
            message_id: "ab-prop-grid-x",
        },
    ),
    (
        "grid_y",
        Message {
            message_id: "ab-prop-grid-y",
        },
    ),
    (
        "grid_rotation",
        Message {
            message_id: "ab-prop-grid-rotation",
        },
    ),
    (
        "ceiling_area",
        Message {
            message_id: "ab-prop-ceiling-area",
        },
    ),
    (
        "ceiling_volume",
        Message {
            message_id: "ab-prop-ceiling-volume",
        },
    ),
    (
        "floor_slope",
        Message {
            message_id: "ab-prop-floor-slope",
        },
    ),
    (
        "ceiling_slope",
        Message {
            message_id: "ab-prop-ceiling-slope",
        },
    ),
    (
        "ceiling_storey",
        Message {
            message_id: "ab-prop-ceiling-storey",
        },
    ),
    (
        "rise",
        Message {
            message_id: "ab-prop-rise",
        },
    ),
    (
        "opening_wall",
        Message {
            message_id: "ab-prop-opening-wall",
        },
    ),
    (
        "shaft_base",
        Message {
            message_id: "ab-prop-shaft-base",
        },
    ),
    (
        "shaft_top",
        Message {
            message_id: "ab-prop-shaft-top",
        },
    ),
    (
        "shaft_span",
        Message {
            message_id: "ab-prop-shaft-span",
        },
    ),
    (
        "shaft_area",
        Message {
            message_id: "ab-prop-shaft-area",
        },
    ),
    (
        "shaft_default",
        Message {
            message_id: "ab-prop-shaft-default",
        },
    ),
    (
        "cut_host",
        Message {
            message_id: "ab-prop-cut-host",
        },
    ),
    (
        "cut_area",
        Message {
            message_id: "ab-prop-cut-area",
        },
    ),
    (
        "extrusion_type",
        Message {
            message_id: "ab-prop-extrusion-type",
        },
    ),
    (
        "extrusion_area",
        Message {
            message_id: "ab-prop-extrusion-area",
        },
    ),
    (
        "extrusion_volume",
        Message {
            message_id: "ab-prop-extrusion-volume",
        },
    ),
    (
        "edge_floor",
        Message {
            message_id: "ab-prop-edge-floor",
        },
    ),
    (
        "edge_length",
        Message {
            message_id: "ab-prop-edge-length",
        },
    ),
    (
        "edge_volume",
        Message {
            message_id: "ab-prop-edge-volume",
        },
    ),
    (
        "room_height",
        Message {
            message_id: "ab-prop-room-height",
        },
    ),
    (
        "room_unbounded",
        Message {
            message_id: "ab-prop-room-unbounded",
        },
    ),
    (
        "room_bounded_by",
        Message {
            message_id: "ab-prop-room-bounded-by",
        },
    ),
    (
        "roof_storey",
        Message {
            message_id: "ab-prop-roof-storey",
        },
    ),
    (
        "roof_slope",
        Message {
            message_id: "ab-prop-roof-slope",
        },
    ),
    (
        "roof_area",
        Message {
            message_id: "ab-prop-roof-area",
        },
    ),
    (
        "roof_top",
        Message {
            message_id: "ab-prop-roof-top",
        },
    ),
    (
        "roof_follows",
        Message {
            message_id: "ab-prop-roof-follows",
        },
    ),
    (
        "roof_attached",
        Message {
            message_id: "ab-prop-roof-attached",
        },
    ),
    (
        "overhang",
        Message {
            message_id: "ab-prop-overhang",
        },
    ),
    (
        "wall_attached",
        Message {
            message_id: "ab-prop-wall-attached",
        },
    ),
    (
        "slope_unit",
        Message {
            message_id: "ab-prop-slope-unit",
        },
    ),
    (
        "area_unit",
        Message {
            message_id: "ab-prop-area-unit",
        },
    ),
    (
        "volume_unit",
        Message {
            message_id: "ab-prop-volume-unit",
        },
    ),
    (
        "angle_unit",
        Message {
            message_id: "ab-prop-angle-unit",
        },
    ),
    (
        "length_precision",
        Message {
            message_id: "ab-prop-length-precision",
        },
    ),
    (
        "area_precision",
        Message {
            message_id: "ab-prop-area-precision",
        },
    ),
    (
        "volume_precision",
        Message {
            message_id: "ab-prop-volume-precision",
        },
    ),
    (
        "angle_precision",
        Message {
            message_id: "ab-prop-angle-precision",
        },
    ),
    (
        "slope_precision",
        Message {
            message_id: "ab-prop-slope-precision",
        },
    ),
    (
        "length_rounding",
        Message {
            message_id: "ab-prop-length-rounding",
        },
    ),
    (
        "area_rounding",
        Message {
            message_id: "ab-prop-area-rounding",
        },
    ),
    (
        "volume_rounding",
        Message {
            message_id: "ab-prop-volume-rounding",
        },
    ),
    (
        "angle_rounding",
        Message {
            message_id: "ab-prop-angle-rounding",
        },
    ),
    (
        "slope_rounding",
        Message {
            message_id: "ab-prop-slope-rounding",
        },
    ),
    (
        "square_meter",
        Message {
            message_id: "ab-unit-square-meter",
        },
    ),
    (
        "square_centimeter",
        Message {
            message_id: "ab-unit-square-centimeter",
        },
    ),
    (
        "square_millimeter",
        Message {
            message_id: "ab-unit-square-millimeter",
        },
    ),
    (
        "square_foot",
        Message {
            message_id: "ab-unit-square-foot",
        },
    ),
    (
        "cubic_meter",
        Message {
            message_id: "ab-unit-cubic-meter",
        },
    ),
    (
        "liter",
        Message {
            message_id: "ab-unit-liter",
        },
    ),
    (
        "cubic_foot",
        Message {
            message_id: "ab-unit-cubic-foot",
        },
    ),
    (
        "cubic_yard",
        Message {
            message_id: "ab-unit-cubic-yard",
        },
    ),
    (
        "degree",
        Message {
            message_id: "ab-unit-degree",
        },
    ),
    (
        "radian",
        Message {
            message_id: "ab-unit-radian",
        },
    ),
    (
        "gradian",
        Message {
            message_id: "ab-unit-gradian",
        },
    ),
    (
        "status",
        Message {
            message_id: "ab-prop-status",
        },
    ),
    (
        "issue_date",
        Message {
            message_id: "ab-prop-issue-date",
        },
    ),
    (
        "author",
        Message {
            message_id: "ab-prop-author",
        },
    ),
    (
        "organization",
        Message {
            message_id: "ab-prop-organization",
        },
    ),
    (
        "description",
        Message {
            message_id: "ab-prop-description",
        },
    ),
    (
        "long_name",
        Message {
            message_id: "ab-prop-long-name",
        },
    ),
    (
        "occupancy_type",
        Message {
            message_id: "ab-prop-occupancy-type",
        },
    ),
    (
        "year_of_construction",
        Message {
            message_id: "ab-prop-year-of-construction",
        },
    ),
    (
        "construction_method",
        Message {
            message_id: "ab-prop-construction-method",
        },
    ),
    (
        "base_x",
        Message {
            message_id: "ab-prop-base-x",
        },
    ),
    (
        "base_y",
        Message {
            message_id: "ab-prop-base-y",
        },
    ),
    (
        "base_z",
        Message {
            message_id: "ab-prop-base-z",
        },
    ),
    (
        "survey_x",
        Message {
            message_id: "ab-prop-survey-x",
        },
    ),
    (
        "survey_y",
        Message {
            message_id: "ab-prop-survey-y",
        },
    ),
    (
        "survey_z",
        Message {
            message_id: "ab-prop-survey-z",
        },
    ),
    (
        "true_north",
        Message {
            message_id: "ab-prop-true-north",
        },
    ),
    (
        "map_scale",
        Message {
            message_id: "ab-prop-map-scale",
        },
    ),
    (
        "crs",
        Message {
            message_id: "ab-prop-crs",
        },
    ),
    (
        "eastings",
        Message {
            message_id: "ab-prop-eastings",
        },
    ),
    (
        "northings",
        Message {
            message_id: "ab-prop-northings",
        },
    ),
    (
        "survey_height",
        Message {
            message_id: "ab-prop-survey-height",
        },
    ),
    (
        "precision_distance",
        Message {
            message_id: "ab-prop-precision-distance",
        },
    ),
    (
        "north",
        Message {
            message_id: "ab-prop-view-north",
        },
    ),
    (
        "project_north",
        Message {
            message_id: "ab-prop-north-project",
        },
    ),
    (
        "face",
        Message {
            message_id: "ab-prop-work-plane-face",
        },
    ),
    (
        "degrees",
        Message {
            message_id: "ab-slope-degrees",
        },
    ),
    (
        "percent",
        Message {
            message_id: "ab-slope-percent",
        },
    ),
    (
        "roof_slopes_mixed",
        Message {
            message_id: "ab-prop-roof-slopes-mixed",
        },
    ),
    (
        "rise_run",
        Message {
            message_id: "ab-slope-rise-run",
        },
    ),
    (
        "type",
        Message {
            message_id: "ab-prop-type",
        },
    ),
    (
        "double_swing",
        Message {
            message_id: "ab-op-double-swing",
        },
    ),
    (
        "sliding",
        Message {
            message_id: "ab-op-sliding",
        },
    ),
    (
        "core_center",
        Message {
            message_id: "ab-loc-core-center",
        },
    ),
    (
        "core_exterior",
        Message {
            message_id: "ab-loc-core-exterior",
        },
    ),
    (
        "core_interior",
        Message {
            message_id: "ab-loc-core-interior",
        },
    ),
    (
        "shape",
        Message {
            message_id: "ab-prop-stair-shape",
        },
    ),
    (
        "turn",
        Message {
            message_id: "ab-prop-stair-turn",
        },
    ),
    (
        "tread",
        Message {
            message_id: "ab-prop-stair-tread",
        },
    ),
    (
        "max_riser",
        Message {
            message_id: "ab-prop-stair-max-riser",
        },
    ),
    (
        "waist",
        Message {
            message_id: "ab-prop-stair-waist",
        },
    ),
    (
        "carriage",
        Message {
            message_id: "ab-prop-stair-carriage",
        },
    ),
    (
        "string_width",
        Message {
            message_id: "ab-prop-stair-string-width",
        },
    ),
    (
        "string_depth",
        Message {
            message_id: "ab-prop-stair-string-depth",
        },
    ),
    (
        "tread_plate",
        Message {
            message_id: "ab-prop-stair-tread-plate",
        },
    ),
    (
        "open_risers",
        Message {
            message_id: "ab-prop-stair-open-risers",
        },
    ),
    (
        "tread_material",
        Message {
            message_id: "ab-prop-stair-tread-material",
        },
    ),
    (
        "pinned",
        Message {
            message_id: "ab-prop-pinned",
        },
    ),
    (
        "colored",
        Message {
            message_id: "ab-prop-colored",
        },
    ),
    (
        "mirror",
        Message {
            message_id: "ab-prop-mirror",
        },
    ),
    (
        "profile",
        Message {
            message_id: "ab-prop-profile",
        },
    ),
    (
        "origin_x",
        Message {
            message_id: "ab-prop-origin-x",
        },
    ),
    (
        "origin_y",
        Message {
            message_id: "ab-prop-origin-y",
        },
    ),
    (
        "category",
        Message {
            message_id: "ab-prop-category",
        },
    ),
    (
        "hosting",
        Message {
            message_id: "ab-prop-hosting",
        },
    ),
    (
        "ifc_entity",
        Message {
            message_id: "ab-prop-ifc-entity",
        },
    ),
    (
        "ifc_type",
        Message {
            message_id: "ab-prop-ifc-type",
        },
    ),
    (
        "license",
        Message {
            message_id: "ab-prop-license",
        },
    ),
    (
        "version",
        Message {
            message_id: "ab-prop-version",
        },
    ),
    (
        "title",
        Message {
            message_id: "ab-prop-title",
        },
    ),
    (
        "order",
        Message {
            message_id: "ab-prop-order",
        },
    ),
    (
        "railing_left",
        Message {
            message_id: "ab-prop-stair-railing-left",
        },
    ),
    (
        "railing_right",
        Message {
            message_id: "ab-prop-stair-railing-right",
        },
    ),
    (
        "straight",
        Message {
            message_id: "ab-stair-shape-straight",
        },
    ),
    (
        "l_turn",
        Message {
            message_id: "ab-stair-shape-l-turn",
        },
    ),
    (
        "u_turn",
        Message {
            message_id: "ab-stair-shape-u-turn",
        },
    ),
    (
        "two_beams",
        Message {
            message_id: "ab-stairs-two-beams",
        },
    ),
    (
        "middle_beam",
        Message {
            message_id: "ab-stairs-middle-beam",
        },
    ),
    (
        "cheeks",
        Message {
            message_id: "ab-stairs-cheeks",
        },
    ),
    (
        "l_winder",
        Message {
            message_id: "ab-stair-shape-l-winder",
        },
    ),
    (
        "u_winder",
        Message {
            message_id: "ab-stair-shape-u-winder",
        },
    ),
    (
        "spiral",
        Message {
            message_id: "ab-stair-shape-spiral",
        },
    ),
    (
        "stair_direction",
        Message {
            message_id: "ab-prop-stair-direction",
        },
    ),
    (
        "stair_risers",
        Message {
            message_id: "ab-prop-stair-risers",
        },
    ),
    (
        "stair_riser",
        Message {
            message_id: "ab-prop-stair-riser",
        },
    ),
    (
        "stair_runs",
        Message {
            message_id: "ab-prop-stair-runs",
        },
    ),
    (
        "stair_stride",
        Message {
            message_id: "ab-prop-stair-stride",
        },
    ),
    (
        "stair_volume",
        Message {
            message_id: "ab-prop-stair-volume",
        },
    ),
    (
        "stair_storey",
        Message {
            message_id: "ab-prop-stair-storey",
        },
    ),
    (
        "material_none",
        Message {
            message_id: "ab-prop-material-none",
        },
    ),
    (
        "stair_level_above",
        Message {
            message_id: "ab-stair-top-default",
        },
    ),
    (
        "name",
        Message {
            message_id: "ab-prop-name",
        },
    ),
    (
        "number",
        Message {
            message_id: "ab-prop-number",
        },
    ),
    (
        "client",
        Message {
            message_id: "ab-prop-client",
        },
    ),
    (
        "address",
        Message {
            message_id: "ab-prop-address",
        },
    ),
    (
        "length_unit",
        Message {
            message_id: "ab-prop-length-unit",
        },
    ),
    (
        "template",
        Message {
            message_id: "ab-prop-template",
        },
    ),
    (
        "elevation",
        Message {
            message_id: "ab-prop-elevation",
        },
    ),
    (
        "elevation_base",
        Message {
            message_id: "ab-prop-elevation-base",
        },
    ),
    (
        "storey",
        Message {
            message_id: "ab-prop-storey",
        },
    ),
    (
        "level",
        Message {
            message_id: "ab-prop-level",
        },
    ),
    (
        "start_x",
        Message {
            message_id: "ab-prop-start-x",
        },
    ),
    (
        "start_y",
        Message {
            message_id: "ab-prop-start-y",
        },
    ),
    (
        "end_x",
        Message {
            message_id: "ab-prop-end-x",
        },
    ),
    (
        "end_y",
        Message {
            message_id: "ab-prop-end-y",
        },
    ),
    (
        "thickness",
        Message {
            message_id: "ab-prop-thickness",
        },
    ),
    (
        "height",
        Message {
            message_id: "ab-prop-height",
        },
    ),
    (
        "base_offset",
        Message {
            message_id: "ab-prop-base-offset",
        },
    ),
    (
        "offset",
        Message {
            message_id: "ab-prop-offset",
        },
    ),
    (
        "family_name",
        Message {
            message_id: "ab-prop-type",
        },
    ),
    (
        "location_line",
        Message {
            message_id: "ab-prop-location-line",
        },
    ),
    (
        "top_constraint",
        Message {
            message_id: "ab-prop-top-constraint",
        },
    ),
    (
        "start_join",
        Message {
            message_id: "ab-prop-start-join",
        },
    ),
    (
        "end_join",
        Message {
            message_id: "ab-prop-end-join",
        },
    ),
    (
        "top_offset",
        Message {
            message_id: "ab-prop-top-offset",
        },
    ),
    (
        "room_bounding",
        Message {
            message_id: "ab-prop-room-bounding",
        },
    ),
    (
        "arc_radius",
        Message {
            message_id: "ab-prop-wall-arc-radius",
        },
    ),
    (
        "arc_angle",
        Message {
            message_id: "ab-prop-wall-arc-angle",
        },
    ),
    (
        "arc_length",
        Message {
            message_id: "ab-prop-wall-arc-length",
        },
    ),
    (
        "lean_exterior",
        Message {
            message_id: "ab-prop-wall-lean-exterior",
        },
    ),
    (
        "lean_interior",
        Message {
            message_id: "ab-prop-wall-lean-interior",
        },
    ),
    (
        "wall_profile",
        Message {
            message_id: "ab-prop-wall-profile",
        },
    ),
    (
        "wall_bands",
        Message {
            message_id: "ab-prop-wall-bands",
        },
    ),
    (
        "skin",
        Message {
            message_id: "ab-prop-skin",
        },
    ),
    (
        "skin_none",
        Message {
            message_id: "ab-prop-skin-none",
        },
    ),
    (
        "skin_gap",
        Message {
            message_id: "ab-prop-skin-gap",
        },
    ),
    (
        "skin_panels",
        Message {
            message_id: "ab-prop-skin-panels",
        },
    ),
    (
        "skin_bars",
        Message {
            message_id: "ab-prop-skin-bars",
        },
    ),
    (
        "floor_area",
        Message {
            message_id: "ab-prop-floor-area",
        },
    ),
    (
        "floor_volume",
        Message {
            message_id: "ab-prop-floor-volume",
        },
    ),
    (
        "floor_walls",
        Message {
            message_id: "ab-prop-floor-walls",
        },
    ),
    (
        "floor_storey",
        Message {
            message_id: "ab-prop-floor-storey",
        },
    ),
    (
        "wall_volume",
        Message {
            message_id: "ab-prop-wall-volume",
        },
    ),
    (
        "curtain_panels",
        Message {
            message_id: "ab-prop-curtain-panels",
        },
    ),
    (
        "curtain_mullions",
        Message {
            message_id: "ab-prop-curtain-mullions",
        },
    ),
    (
        "department",
        Message {
            message_id: "ab-prop-department",
        },
    ),
    (
        "fire_zone",
        Message {
            message_id: "ab-prop-fire-zone",
        },
    ),
    (
        "hardware",
        Message {
            message_id: "ab-schedule-col-hardware",
        },
    ),
    (
        "fire_rating",
        Message {
            message_id: "ab-prop-fire-rating",
        },
    ),
    (
        "floor_finish",
        Message {
            message_id: "ab-prop-floor-finish",
        },
    ),
    (
        "wall_finish",
        Message {
            message_id: "ab-prop-wall-finish",
        },
    ),
    (
        "ceiling_finish",
        Message {
            message_id: "ab-prop-ceiling-finish",
        },
    ),
    (
        "base_finish",
        Message {
            message_id: "ab-prop-base-finish",
        },
    ),
    (
        "upper_constraint",
        Message {
            message_id: "ab-prop-upper-constraint",
        },
    ),
    (
        "upper_offset",
        Message {
            message_id: "ab-prop-upper-offset",
        },
    ),
    (
        "x",
        Message {
            message_id: "ab-prop-point-x",
        },
    ),
    (
        "y",
        Message {
            message_id: "ab-prop-point-y",
        },
    ),
    (
        "room_area",
        Message {
            message_id: "ab-prop-room-area",
        },
    ),
    (
        "room_perimeter",
        Message {
            message_id: "ab-prop-room-perimeter",
        },
    ),
    (
        "room_volume",
        Message {
            message_id: "ab-prop-room-volume",
        },
    ),
    (
        "strong",
        Message {
            message_id: "ab-strength-strong",
        },
    ),
    (
        "weak",
        Message {
            message_id: "ab-strength-weak",
        },
    ),
    (
        "none",
        Message {
            message_id: "ab-strength-none",
        },
    ),
    (
        "points",
        Message {
            message_id: "ab-source-points",
        },
    ),
    (
        "grid",
        Message {
            message_id: "ab-source-grid",
        },
    ),
    (
        "reference_plane",
        Message {
            message_id: "ab-source-reference-plane",
        },
    ),
    (
        "bulge",
        Message {
            message_id: "ab-prop-bulge",
        },
    ),
    (
        "head_start",
        Message {
            message_id: "ab-prop-head-start",
        },
    ),
    (
        "head_end",
        Message {
            message_id: "ab-prop-head-end",
        },
    ),
    (
        "strength",
        Message {
            message_id: "ab-prop-strength",
        },
    ),
    (
        "bounded",
        Message {
            message_id: "ab-prop-bounded",
        },
    ),
    (
        "source",
        Message {
            message_id: "ab-prop-source",
        },
    ),
    (
        "active",
        Message {
            message_id: "ab-prop-active",
        },
    ),
    (
        "shown",
        Message {
            message_id: "ab-prop-shown",
        },
    ),
    (
        "room_state",
        Message {
            message_id: "ab-prop-room-state",
        },
    ),
    (
        "enclosed",
        Message {
            message_id: "ab-room-state-enclosed",
        },
    ),
    (
        "unenclosed",
        Message {
            message_id: "ab-room-state-unenclosed",
        },
    ),
    (
        "redundant",
        Message {
            message_id: "ab-room-state-redundant",
        },
    ),
    (
        "level_above",
        Message {
            message_id: "ab-room-upper-default",
        },
    ),
    (
        "auto",
        Message {
            message_id: "ab-join-auto",
        },
    ),
    (
        "butt",
        Message {
            message_id: "ab-join-butt",
        },
    ),
    (
        "square",
        Message {
            message_id: "ab-join-square",
        },
    ),
    (
        "disallowed",
        Message {
            message_id: "ab-join-disallowed",
        },
    ),
    (
        "unconnected",
        Message {
            message_id: "ab-top-unconnected",
        },
    ),
    (
        "wall_storey",
        Message {
            message_id: "ab-prop-wall-storey",
        },
    ),
    (
        "distance",
        Message {
            message_id: "ab-prop-distance",
        },
    ),
    (
        "width",
        Message {
            message_id: "ab-prop-width",
        },
    ),
    (
        "sill",
        Message {
            message_id: "ab-prop-sill",
        },
    ),
    (
        "frame_width",
        Message {
            message_id: "ab-prop-frame-width",
        },
    ),
    (
        "frame_depth",
        Message {
            message_id: "ab-prop-frame-depth",
        },
    ),
    (
        "operation",
        Message {
            message_id: "ab-prop-operation",
        },
    ),
    (
        "hand",
        Message {
            message_id: "ab-prop-hand",
        },
    ),
    (
        "facing",
        Message {
            message_id: "ab-prop-facing",
        },
    ),
    (
        "insert_wall",
        Message {
            message_id: "ab-prop-insert-wall",
        },
    ),
    (
        "single_swing",
        Message {
            message_id: "ab-op-single-swing",
        },
    ),
    (
        "fixed",
        Message {
            message_id: "ab-op-fixed",
        },
    ),
    (
        "casement",
        Message {
            message_id: "ab-op-casement",
        },
    ),
    (
        "left",
        Message {
            message_id: "ab-hand-left",
        },
    ),
    (
        "right",
        Message {
            message_id: "ab-hand-right",
        },
    ),
    (
        "center",
        Message {
            message_id: "ab-loc-center",
        },
    ),
    (
        "exterior",
        Message {
            message_id: "ab-loc-exterior",
        },
    ),
    (
        "interior",
        Message {
            message_id: "ab-loc-interior",
        },
    ),
    (
        "meter",
        Message {
            message_id: "ab-unit-meter",
        },
    ),
    (
        "millimeter",
        Message {
            message_id: "ab-unit-millimeter",
        },
    ),
    (
        "centimeter",
        Message {
            message_id: "ab-unit-centimeter",
        },
    ),
    (
        "foot",
        Message {
            message_id: "ab-unit-foot",
        },
    ),
    (
        "inch",
        Message {
            message_id: "ab-unit-inch",
        },
    ),
    (
        "project",
        Message {
            message_id: "ab-base-project",
        },
    ),
    (
        "survey",
        Message {
            message_id: "ab-base-survey",
        },
    ),
    (
        "identity",
        Message {
            message_id: "ab-aspect-identity",
        },
    ),
    (
        "range",
        Message {
            message_id: "ab-aspect-range",
        },
    ),
    (
        "graphics",
        Message {
            message_id: "ab-aspect-graphics",
        },
    ),
    (
        "geometry",
        Message {
            message_id: "ab-aspect-geometry",
        },
    ),
    (
        "units",
        Message {
            message_id: "ab-aspect-units",
        },
    ),
    (
        "data",
        Message {
            message_id: "ab-aspect-data",
        },
    ),
];

/// The readable name of each kind of object, for the heading of the grid.
const KINDS: &[(&str, Message)] = &[
    (
        archbuilder_model::types::ANNOTATION,
        Message {
            message_id: "ab-kind-annotation",
        },
    ),
    (
        archbuilder_model::types::COMPONENT,
        Message {
            message_id: "ab-kind-component",
        },
    ),
    (
        archbuilder_model::types::FAMILY_INSERT,
        Message {
            message_id: "ab-kind-family-insert",
        },
    ),
    (
        PROJECT,
        Message {
            message_id: "ab-kind-project",
        },
    ),
    (
        SITE,
        Message {
            message_id: "ab-kind-site",
        },
    ),
    (
        BUILDING,
        Message {
            message_id: "ab-kind-building",
        },
    ),
    (
        STOREY,
        Message {
            message_id: "ab-kind-storey",
        },
    ),
    (
        LEVEL,
        Message {
            message_id: "ab-kind-level",
        },
    ),
    (
        WALL,
        Message {
            message_id: "ab-kind-wall",
        },
    ),
    (
        FLOOR,
        Message {
            message_id: "ab-kind-floor",
        },
    ),
    (
        ROOM,
        Message {
            message_id: "ab-kind-room",
        },
    ),
    (
        DOOR,
        Message {
            message_id: "ab-kind-door",
        },
    ),
    (
        WINDOW,
        Message {
            message_id: "ab-kind-window",
        },
    ),
    (
        STAIR,
        Message {
            message_id: "ab-kind-stair",
        },
    ),
    (
        types::RAILING,
        Message {
            message_id: "ab-kind-railing",
        },
    ),
    (
        types::RAMP,
        Message {
            message_id: "ab-kind-ramp",
        },
    ),
    (
        ROOF,
        Message {
            message_id: "ab-kind-roof",
        },
    ),
    (
        types::CEILING,
        Message {
            message_id: "ab-kind-ceiling",
        },
    ),
    (
        types::PLAN_VIEW,
        Message {
            message_id: "ab-kind-plan-view",
        },
    ),
    (
        types::MODEL_VIEW,
        Message {
            message_id: "ab-kind-model-view",
        },
    ),
    (
        types::WALL_OPENING,
        Message {
            message_id: "ab-kind-wall-opening",
        },
    ),
    (
        types::SHAFT,
        Message {
            message_id: "ab-kind-shaft",
        },
    ),
    (
        types::VERTICAL_OPENING,
        Message {
            message_id: "ab-kind-vertical-opening",
        },
    ),
    (
        types::FLOOR_EDGE,
        Message {
            message_id: "ab-kind-floor-edge",
        },
    ),
    (
        types::ROOF_EXTRUSION,
        Message {
            message_id: "ab-kind-roof-extrusion",
        },
    ),
    (
        types::RUN,
        Message {
            message_id: "ab-kind-run",
        },
    ),
    (
        types::ELEVATOR,
        Message {
            message_id: "ab-kind-elevator",
        },
    ),
    (
        types::COLUMN,
        Message {
            message_id: "ab-kind-column",
        },
    ),
    (
        types::BEAM,
        Message {
            message_id: "ab-kind-beam",
        },
    ),
    (
        types::FOUNDATION,
        Message {
            message_id: "ab-kind-foundation",
        },
    ),
    (
        types::BEAM_SYSTEM,
        Message {
            message_id: "ab-kind-beam-system",
        },
    ),
    (
        types::TRUSS,
        Message {
            message_id: "ab-kind-truss",
        },
    ),
    (
        types::REBAR,
        Message {
            message_id: "ab-kind-rebar",
        },
    ),
    (
        types::MASS,
        Message {
            message_id: "ab-kind-mass",
        },
    ),
    (
        types::CONNECTION,
        Message {
            message_id: "ab-kind-connection",
        },
    ),
    (
        types::SEPARATION,
        Message {
            message_id: "ab-kind-separation",
        },
    ),
    (
        types::TERRAIN,
        Message {
            message_id: "ab-kind-terrain",
        },
    ),
    (
        types::PAD,
        Message {
            message_id: "ab-kind-pad",
        },
    ),
    (
        types::LINK,
        Message {
            message_id: "ab-kind-link",
        },
    ),
    (
        types::UNDERLAY,
        Message {
            message_id: "ab-kind-underlay",
        },
    ),
    (
        types::SHEET,
        Message {
            message_id: "ab-kind-sheet",
        },
    ),
    (
        types::SHEET_VIEWPORT,
        Message {
            message_id: "ab-kind-sheet-viewport",
        },
    ),
    (
        types::PROPERTY_LINE,
        Message {
            message_id: "ab-kind-property-line",
        },
    ),
    (
        types::SITE_REGION,
        Message {
            message_id: "ab-kind-site-region",
        },
    ),
    (
        types::AREA_SCHEME,
        Message {
            message_id: "ab-kind-area-scheme",
        },
    ),
    (
        types::AREA,
        Message {
            message_id: "ab-kind-area",
        },
    ),
    (
        types::GROUP_INSTANCE,
        Message {
            message_id: "ab-kind-group-instance",
        },
    ),
    (
        types::FOREIGN_ELEMENT,
        Message {
            message_id: "ab-kind-foreign-element",
        },
    ),
    (
        types::DORMER,
        Message {
            message_id: "ab-kind-dormer",
        },
    ),
    (
        types::ROOF_EDGE,
        Message {
            message_id: "ab-kind-roof-edge",
        },
    ),
    (
        types::GRID,
        Message {
            message_id: "ab-kind-grid",
        },
    ),
    (
        types::REFERENCE_PLANE,
        Message {
            message_id: "ab-kind-reference-plane",
        },
    ),
    (
        types::WORK_PLANE,
        Message {
            message_id: "ab-kind-work-plane",
        },
    ),
];

/// The message identifier of the readable name of the kind `key`.
#[must_use]
pub fn kind_message(key: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, m)| m.message_id)
}

/// The heading of a selection of several kinds of object.
const OBJECTS: Message = Message {
    message_id: "ab-prop-objects",
};
const EMPTY_TITLE: Message = Message {
    message_id: "ab-prop-empty-title",
};
const EMPTY: Message = Message {
    message_id: "ab-prop-empty",
};
const MIXED: Message = Message {
    message_id: "ab-prop-mixed-types",
};
/// Why the base elevation of a building and the reference of a level's elevation are not
/// editable.
const NOT_EDITABLE: Message = Message {
    message_id: "ab-prop-not-editable",
};
const NOT_KEPT: Message = Message {
    message_id: "ab-hold-broken",
};
const RESTORE: Message = Message {
    message_id: "ab-hold-restore",
};
const DEFAULT_VIEW: Message = Message {
    message_id: "ab-prop-view-default-note",
};

/// Labels of the fields of separation lines, area schemes and areas.
const SPACE_LABELS: [(&str, Message); 15] = [
    (
        "mass_floors",
        Message {
            message_id: "ab-prop-mass-floors",
        },
    ),
    (
        "mass_volume",
        Message {
            message_id: "ab-prop-mass-volume",
        },
    ),
    (
        "top_size",
        Message {
            message_id: "ab-prop-mass-top-size",
        },
    ),
    (
        "top_turn",
        Message {
            message_id: "ab-prop-mass-top-turn",
        },
    ),
    (
        "top_x",
        Message {
            message_id: "ab-prop-mass-top-x",
        },
    ),
    (
        "top_y",
        Message {
            message_id: "ab-prop-mass-top-y",
        },
    ),
    (
        "belly",
        Message {
            message_id: "ab-prop-mass-belly",
        },
    ),
    (
        "void",
        Message {
            message_id: "ab-prop-mass-void",
        },
    ),
    (
        "frame",
        Message {
            message_id: "ab-prop-mass-frame",
        },
    ),
    (
        "gross_floor_area",
        Message {
            message_id: "ab-prop-mass-area",
        },
    ),
    (
        "scheme",
        Message {
            message_id: "ab-prop-area-scheme",
        },
    ),
    (
        "usage",
        Message {
            message_id: "ab-prop-area-usage",
        },
    ),
    (
        "rule",
        Message {
            message_id: "ab-prop-area-rule",
        },
    ),
    (
        "area_size",
        Message {
            message_id: "ab-prop-area-size",
        },
    ),
    (
        "area_perimeter",
        Message {
            message_id: "ab-prop-area-perimeter",
        },
    ),
];

/// Labels of the fields of elevators, dormers, roof edge elements and stairs by sketch.
const ROOF_LABELS: [(&str, Message); 44] = [
    (
        "dimension_hold",
        Message {
            message_id: "ab-prop-dimension-hold",
        },
    ),
    (
        "hold_free",
        Message {
            message_id: "ab-hold-free",
        },
    ),
    (
        "hold_locked",
        Message {
            message_id: "ab-hold-locked",
        },
    ),
    (
        "hold_equal",
        Message {
            message_id: "ab-hold-equal",
        },
    ),
    (
        "tag_shape",
        Message {
            message_id: "ab-prop-tag-shape",
        },
    ),
    (
        "tag_says",
        Message {
            message_id: "ab-prop-tag-says",
        },
    ),
    (
        "component_shape",
        Message {
            message_id: "ab-prop-component-shape",
        },
    ),
    (
        "component_size",
        Message {
            message_id: "ab-prop-component-size",
        },
    ),
    (
        "component_spacing",
        Message {
            message_id: "ab-prop-component-spacing",
        },
    ),
    (
        "component_turn",
        Message {
            message_id: "ab-prop-component-turn",
        },
    ),
    (
        "line_weight",
        Message {
            message_id: "ab-prop-line-weight",
        },
    ),
    (
        "travel_width",
        Message {
            message_id: "ab-prop-travel-width",
        },
    ),
    (
        "region_cut",
        Message {
            message_id: "ab-prop-region-cut",
        },
    ),
    (
        "region_below",
        Message {
            message_id: "ab-prop-region-below",
        },
    ),
    (
        "text",
        Message {
            message_id: "ab-prop-annotation-text",
        },
    ),
    (
        "override_text",
        Message {
            message_id: "ab-prop-annotation-override",
        },
    ),
    (
        "wrap",
        Message {
            message_id: "ab-prop-annotation-wrap",
        },
    ),
    (
        "car_width",
        Message {
            message_id: "ab-prop-car-width",
        },
    ),
    (
        "car_depth",
        Message {
            message_id: "ab-prop-car-depth",
        },
    ),
    (
        "clearance",
        Message {
            message_id: "ab-prop-clearance",
        },
    ),
    (
        "door_width",
        Message {
            message_id: "ab-prop-door-width",
        },
    ),
    (
        "pit",
        Message {
            message_id: "ab-prop-pit",
        },
    ),
    (
        "overrun",
        Message {
            message_id: "ab-prop-overrun",
        },
    ),
    (
        "style",
        Message {
            message_id: "ab-prop-style",
        },
    ),
    (
        "wall_height",
        Message {
            message_id: "ab-prop-wall-height",
        },
    ),
    (
        "pitch",
        Message {
            message_id: "ab-prop-pitch",
        },
    ),
    (
        "role",
        Message {
            message_id: "ab-prop-role",
        },
    ),
    (
        "headroom",
        Message {
            message_id: "ab-prop-headroom",
        },
    ),
    (
        "direction",
        Message {
            message_id: "ab-prop-direction",
        },
    ),
    (
        "incline",
        Message {
            message_id: "ab-prop-incline",
        },
    ),
    (
        "elevator_stops",
        Message {
            message_id: "ab-prop-elevator-stops",
        },
    ),
    (
        "elevator_shaft",
        Message {
            message_id: "ab-prop-elevator-shaft",
        },
    ),
    (
        "elevator_span",
        Message {
            message_id: "ab-prop-elevator-span",
        },
    ),
    (
        "dormer_roof",
        Message {
            message_id: "ab-prop-dormer-roof",
        },
    ),
    (
        "dormer_opening",
        Message {
            message_id: "ab-prop-dormer-opening",
        },
    ),
    (
        "dormer_volume",
        Message {
            message_id: "ab-prop-dormer-volume",
        },
    ),
    (
        "roof_edge_roof",
        Message {
            message_id: "ab-prop-roof-edge-roof",
        },
    ),
    (
        "gable",
        Message {
            message_id: "ab-prop-gable",
        },
    ),
    (
        "shed",
        Message {
            message_id: "ab-prop-shed",
        },
    ),
    (
        "skylight",
        Message {
            message_id: "ab-prop-skylight",
        },
    ),
    (
        "dormer_length",
        Message {
            message_id: "ab-prop-dormer-length",
        },
    ),
    (
        "fascia",
        Message {
            message_id: "ab-prop-fascia",
        },
    ),
    (
        "gutter",
        Message {
            message_id: "ab-prop-gutter",
        },
    ),
    (
        "sketch",
        Message {
            message_id: "ab-prop-sketch",
        },
    ),
];

/// Labels of the fields and choices of model views (3D views, sections, elevations).
const VIEW_LABELS: [(&str, Message); 49] = [
    (
        "decimals_project",
        Message {
            message_id: "ab-prop-dimension-decimals-project",
        },
    ),
    (
        "aligned",
        Message {
            message_id: "ab-prop-dimension-style-aligned",
        },
    ),
    (
        "linear",
        Message {
            message_id: "ab-prop-dimension-style-linear",
        },
    ),
    (
        "angular",
        Message {
            message_id: "ab-prop-dimension-style-angular",
        },
    ),
    (
        "radial",
        Message {
            message_id: "ab-prop-dimension-style-radial",
        },
    ),
    (
        "tag_box",
        Message {
            message_id: "ab-tag-shape-box",
        },
    ),
    (
        "tag_circle",
        Message {
            message_id: "ab-tag-shape-circle",
        },
    ),
    (
        "tag_hexagon",
        Message {
            message_id: "ab-tag-shape-hexagon",
        },
    ),
    (
        "tag_diamond",
        Message {
            message_id: "ab-tag-shape-diamond",
        },
    ),
    (
        "tag_capsule",
        Message {
            message_id: "ab-tag-shape-capsule",
        },
    ),
    (
        "tag_plain",
        Message {
            message_id: "ab-tag-shape-plain",
        },
    ),
    (
        "baseline",
        Message {
            message_id: "ab-prop-dimension-style-baseline",
        },
    ),
    (
        "ordinate",
        Message {
            message_id: "ab-prop-dimension-style-ordinate",
        },
    ),
    (
        "dimension_terminator",
        Message {
            message_id: "ab-prop-dimension-terminator",
        },
    ),
    (
        "dimension_text_height",
        Message {
            message_id: "ab-prop-dimension-text-height",
        },
    ),
    (
        "dimension_decimals",
        Message {
            message_id: "ab-prop-dimension-decimals",
        },
    ),
    (
        "dimension_units",
        Message {
            message_id: "ab-prop-dimension-units",
        },
    ),
    (
        "terminator_tick",
        Message {
            message_id: "ab-prop-terminator-tick",
        },
    ),
    (
        "terminator_arrow",
        Message {
            message_id: "ab-prop-terminator-arrow",
        },
    ),
    (
        "terminator_open",
        Message {
            message_id: "ab-prop-terminator-open",
        },
    ),
    (
        "terminator_dot",
        Message {
            message_id: "ab-prop-terminator-dot",
        },
    ),
    (
        "terminator_none",
        Message {
            message_id: "ab-prop-terminator-none",
        },
    ),
    (
        "view_template",
        Message {
            message_id: "ab-prop-view-template",
        },
    ),
    (
        "kind",
        Message {
            message_id: "ab-prop-mv-kind",
        },
    ),
    (
        "perspective",
        Message {
            message_id: "ab-prop-mv-perspective",
        },
    ),
    (
        "eye_x",
        Message {
            message_id: "ab-prop-mv-eye-x",
        },
    ),
    (
        "eye_y",
        Message {
            message_id: "ab-prop-mv-eye-y",
        },
    ),
    (
        "eye_z",
        Message {
            message_id: "ab-prop-mv-eye-z",
        },
    ),
    (
        "target_x",
        Message {
            message_id: "ab-prop-mv-target-x",
        },
    ),
    (
        "target_y",
        Message {
            message_id: "ab-prop-mv-target-y",
        },
    ),
    (
        "target_z",
        Message {
            message_id: "ab-prop-mv-target-z",
        },
    ),
    (
        "fov",
        Message {
            message_id: "ab-prop-mv-fov",
        },
    ),
    (
        "section_box",
        Message {
            message_id: "ab-prop-mv-section-box",
        },
    ),
    (
        "box_min_x",
        Message {
            message_id: "ab-prop-mv-box-min-x",
        },
    ),
    (
        "box_min_y",
        Message {
            message_id: "ab-prop-mv-box-min-y",
        },
    ),
    (
        "box_min_z",
        Message {
            message_id: "ab-prop-mv-box-min-z",
        },
    ),
    (
        "box_max_x",
        Message {
            message_id: "ab-prop-mv-box-max-x",
        },
    ),
    (
        "box_max_y",
        Message {
            message_id: "ab-prop-mv-box-max-y",
        },
    ),
    (
        "box_max_z",
        Message {
            message_id: "ab-prop-mv-box-max-z",
        },
    ),
    (
        "crop",
        Message {
            message_id: "ab-prop-mv-crop",
        },
    ),
    (
        "camera",
        Message {
            message_id: "ab-prop-mv-camera",
        },
    ),
    (
        "three_d_view",
        Message {
            message_id: "ab-prop-mv-three-d",
        },
    ),
    (
        "section_view",
        Message {
            message_id: "ab-prop-mv-section",
        },
    ),
    (
        "elevation_view",
        Message {
            message_id: "ab-prop-mv-elevation",
        },
    ),
    (
        "wireframe",
        Message {
            message_id: "ab-prop-mv-wireframe",
        },
    ),
    (
        "hidden_line",
        Message {
            message_id: "ab-prop-mv-hidden-line",
        },
    ),
    (
        "shaded",
        Message {
            message_id: "ab-prop-mv-shaded",
        },
    ),
    (
        "shaded_with_edges",
        Message {
            message_id: "ab-prop-mv-shaded-edges",
        },
    ),
    (
        "consistent_colors",
        Message {
            message_id: "ab-prop-mv-consistent",
        },
    ),
];

/// Labels of the fields of ramps and railings.
const CIRC_LABELS: [(&str, Message); 26] = [
    (
        "length",
        Message {
            message_id: "ab-prop-circ-length",
        },
    ),
    (
        "landing_start",
        Message {
            message_id: "ab-prop-circ-landing-start",
        },
    ),
    (
        "landing_end",
        Message {
            message_id: "ab-prop-circ-landing-end",
        },
    ),
    (
        "form",
        Message {
            message_id: "ab-prop-circ-form",
        },
    ),
    (
        "slab",
        Message {
            message_id: "ab-prop-circ-slab",
        },
    ),
    (
        "solid",
        Message {
            message_id: "ab-prop-circ-solid",
        },
    ),
    (
        "side",
        Message {
            message_id: "ab-prop-circ-side",
        },
    ),
    (
        "none",
        Message {
            message_id: "ab-prop-circ-none",
        },
    ),
    (
        "start_extension",
        Message {
            message_id: "ab-prop-circ-start-extension",
        },
    ),
    (
        "end_extension",
        Message {
            message_id: "ab-prop-circ-end-extension",
        },
    ),
    (
        "extension_length",
        Message {
            message_id: "ab-prop-circ-extension-length",
        },
    ),
    (
        "horizontal",
        Message {
            message_id: "ab-prop-circ-horizontal",
        },
    ),
    (
        "return_wall",
        Message {
            message_id: "ab-prop-circ-return-wall",
        },
    ),
    (
        "return_floor",
        Message {
            message_id: "ab-prop-circ-return-floor",
        },
    ),
    (
        "ramp_slope",
        Message {
            message_id: "ab-prop-circ-ramp-slope",
        },
    ),
    (
        "ramp_rise",
        Message {
            message_id: "ab-prop-circ-ramp-rise",
        },
    ),
    (
        "ramp_runs",
        Message {
            message_id: "ab-prop-circ-ramp-runs",
        },
    ),
    (
        "ramp_volume",
        Message {
            message_id: "ab-prop-circ-ramp-volume",
        },
    ),
    (
        "ramp_type_name",
        Message {
            message_id: "ab-prop-circ-ramp-type-name",
        },
    ),
    (
        "railing_type_name",
        Message {
            message_id: "ab-prop-circ-railing-type-name",
        },
    ),
    (
        "railing_host",
        Message {
            message_id: "ab-prop-circ-railing-host",
        },
    ),
    (
        "railing_length",
        Message {
            message_id: "ab-prop-circ-railing-length",
        },
    ),
    (
        "railing_posts",
        Message {
            message_id: "ab-prop-circ-railing-posts",
        },
    ),
    (
        "railing_balusters",
        Message {
            message_id: "ab-prop-circ-railing-balusters",
        },
    ),
    (
        "railing_gap",
        Message {
            message_id: "ab-prop-circ-railing-gap",
        },
    ),
    (
        "railing_continues",
        Message {
            message_id: "ab-prop-circ-railing-continues",
        },
    ),
];

/// The names of the fields and choices of structural elements.
const STRUCTURE_LABELS: &[(&str, Message)] = &[
    (
        "capital_size",
        Message {
            message_id: "ab-prop-struct-capital-size",
        },
    ),
    (
        "capital_depth",
        Message {
            message_id: "ab-prop-struct-capital-depth",
        },
    ),
    (
        "drop_size",
        Message {
            message_id: "ab-prop-struct-drop-size",
        },
    ),
    (
        "drop_depth",
        Message {
            message_id: "ab-prop-struct-drop-depth",
        },
    ),
    (
        "both_ways",
        Message {
            message_id: "ab-prop-struct-both-ways",
        },
    ),
    (
        "stem_top",
        Message {
            message_id: "ab-prop-struct-stem-top",
        },
    ),
    (
        "stem_bottom",
        Message {
            message_id: "ab-prop-struct-stem-bottom",
        },
    ),
    (
        "toe",
        Message {
            message_id: "ab-prop-struct-toe",
        },
    ),
    (
        "retaining_wall",
        Message {
            message_id: "ab-prop-struct-retaining-wall",
        },
    ),
    (
        "lintel",
        Message {
            message_id: "ab-prop-struct-lintel",
        },
    ),
    (
        "holes",
        Message {
            message_id: "ab-prop-struct-holes",
        },
    ),
    (
        "lean_x",
        Message {
            message_id: "ab-prop-struct-lean-x",
        },
    ),
    (
        "lean_y",
        Message {
            message_id: "ab-prop-struct-lean-y",
        },
    ),
    (
        "kinks",
        Message {
            message_id: "ab-prop-struct-kinks",
        },
    ),
    (
        "bend",
        Message {
            message_id: "ab-prop-struct-bend",
        },
    ),
    (
        "inner_radius",
        Message {
            message_id: "ab-prop-stair-inner-radius",
        },
    ),
    (
        "revolved",
        Message {
            message_id: "ab-prop-roof-revolved",
        },
    ),
    (
        "at_end",
        Message {
            message_id: "ab-prop-struct-at-end",
        },
    ),
    (
        "bolt_diameter",
        Message {
            message_id: "ab-prop-struct-bolt-diameter",
        },
    ),
    (
        "rows",
        Message {
            message_id: "ab-prop-struct-rows",
        },
    ),
    (
        "columns",
        Message {
            message_id: "ab-prop-struct-columns",
        },
    ),
    (
        "base_plate",
        Message {
            message_id: "ab-prop-struct-base-plate",
        },
    ),
    (
        "end_plate",
        Message {
            message_id: "ab-prop-struct-end-plate",
        },
    ),
    (
        "fin_plate",
        Message {
            message_id: "ab-prop-struct-fin-plate",
        },
    ),
    (
        "start",
        Message {
            message_id: "ab-prop-struct-start",
        },
    ),
    (
        "end",
        Message {
            message_id: "ab-prop-struct-end",
        },
    ),
    (
        "host",
        Message {
            message_id: "ab-prop-struct-host",
        },
    ),
    (
        "start_hook",
        Message {
            message_id: "ab-prop-struct-start-hook",
        },
    ),
    (
        "end_hook",
        Message {
            message_id: "ab-prop-struct-end-hook",
        },
    ),
    (
        "hook_length",
        Message {
            message_id: "ab-prop-struct-hook-length",
        },
    ),
    (
        "extension",
        Message {
            message_id: "ab-prop-struct-extension",
        },
    ),
    (
        "spiral",
        Message {
            message_id: "ab-prop-struct-spiral",
        },
    ),
    (
        "stock_length",
        Message {
            message_id: "ab-prop-struct-stock-length",
        },
    ),
    (
        "lap_length",
        Message {
            message_id: "ab-prop-struct-lap-length",
        },
    ),
    (
        "no_hook",
        Message {
            message_id: "ab-prop-struct-no-hook",
        },
    ),
    (
        "hook_90",
        Message {
            message_id: "ab-prop-struct-hook-90",
        },
    ),
    (
        "hook_135",
        Message {
            message_id: "ab-prop-struct-hook-135",
        },
    ),
    (
        "hook_180",
        Message {
            message_id: "ab-prop-struct-hook-180",
        },
    ),
    (
        "angle_cleat",
        Message {
            message_id: "ab-prop-struct-angle-cleat",
        },
    ),
    (
        "haunch",
        Message {
            message_id: "ab-prop-struct-haunch",
        },
    ),
    (
        "splice",
        Message {
            message_id: "ab-prop-struct-splice",
        },
    ),
    (
        "gusset",
        Message {
            message_id: "ab-prop-struct-gusset",
        },
    ),
    (
        "stiffener",
        Message {
            message_id: "ab-prop-struct-stiffener",
        },
    ),
    (
        "cap_plate",
        Message {
            message_id: "ab-prop-struct-cap-plate",
        },
    ),
    (
        "reach",
        Message {
            message_id: "ab-prop-struct-reach",
        },
    ),
    (
        "weld",
        Message {
            message_id: "ab-prop-struct-weld",
        },
    ),
    (
        "b420c",
        Message {
            message_id: "ab-prop-struct-b420c",
        },
    ),
    (
        "b500b",
        Message {
            message_id: "ab-prop-struct-b500b",
        },
    ),
    (
        "b500c",
        Message {
            message_id: "ab-prop-struct-b500c",
        },
    ),
    (
        "layout",
        Message {
            message_id: "ab-prop-struct-layout",
        },
    ),
    (
        "cover",
        Message {
            message_id: "ab-prop-struct-cover",
        },
    ),
    (
        "end_spacing",
        Message {
            message_id: "ab-prop-struct-end-spacing",
        },
    ),
    (
        "end_length",
        Message {
            message_id: "ab-prop-struct-end-length",
        },
    ),
    (
        "count_x",
        Message {
            message_id: "ab-prop-struct-count-x",
        },
    ),
    (
        "count_y",
        Message {
            message_id: "ab-prop-struct-count-y",
        },
    ),
    (
        "longitudinal",
        Message {
            message_id: "ab-prop-struct-longitudinal",
        },
    ),
    (
        "ties",
        Message {
            message_id: "ab-prop-struct-ties",
        },
    ),
    (
        "mesh",
        Message {
            message_id: "ab-prop-struct-mesh",
        },
    ),
    (
        "first_face",
        Message {
            message_id: "ab-prop-struct-first-face",
        },
    ),
    (
        "second_face",
        Message {
            message_id: "ab-prop-struct-second-face",
        },
    ),
    (
        "stem_front",
        Message {
            message_id: "ab-prop-struct-stem-front",
        },
    ),
    (
        "stem_back",
        Message {
            message_id: "ab-prop-struct-stem-back",
        },
    ),
    (
        "second_section",
        Message {
            message_id: "ab-prop-struct-second-section",
        },
    ),
    (
        "third_section",
        Message {
            message_id: "ab-prop-struct-third-section",
        },
    ),
    (
        "web_section",
        Message {
            message_id: "ab-prop-struct-web-section",
        },
    ),
    (
        "boundary",
        Message {
            message_id: "ab-prop-struct-boundary",
        },
    ),
    (
        "spacing",
        Message {
            message_id: "ab-prop-struct-spacing",
        },
    ),
    (
        "count",
        Message {
            message_id: "ab-prop-struct-count",
        },
    ),
    (
        "z",
        Message {
            message_id: "ab-prop-struct-z",
        },
    ),
    (
        "panels",
        Message {
            message_id: "ab-prop-struct-panels",
        },
    ),
    (
        "max_spacing",
        Message {
            message_id: "ab-prop-struct-max-spacing",
        },
    ),
    (
        "pratt",
        Message {
            message_id: "ab-prop-struct-pratt",
        },
    ),
    (
        "howe",
        Message {
            message_id: "ab-prop-struct-howe",
        },
    ),
    (
        "warren",
        Message {
            message_id: "ab-prop-struct-warren",
        },
    ),
    (
        "bowstring",
        Message {
            message_id: "ab-prop-struct-bowstring",
        },
    ),
    (
        "under_column",
        Message {
            message_id: "ab-prop-struct-under-column",
        },
    ),
    (
        "under_wall",
        Message {
            message_id: "ab-prop-struct-under-wall",
        },
    ),
    (
        "path",
        Message {
            message_id: "ab-prop-struct-path",
        },
    ),
    (
        "piles_x",
        Message {
            message_id: "ab-prop-struct-piles-x",
        },
    ),
    (
        "piles_y",
        Message {
            message_id: "ab-prop-struct-piles-y",
        },
    ),
    (
        "pile_spacing",
        Message {
            message_id: "ab-prop-struct-pile-spacing",
        },
    ),
    (
        "pile_diameter",
        Message {
            message_id: "ab-prop-struct-pile-diameter",
        },
    ),
    (
        "pile_length",
        Message {
            message_id: "ab-prop-struct-pile-length",
        },
    ),
    (
        "isolated",
        Message {
            message_id: "ab-prop-struct-isolated",
        },
    ),
    (
        "strip",
        Message {
            message_id: "ab-prop-struct-strip",
        },
    ),
    (
        "raft",
        Message {
            message_id: "ab-prop-struct-raft",
        },
    ),
    (
        "pile_cap",
        Message {
            message_id: "ab-prop-struct-pile-cap",
        },
    ),
    (
        "pile",
        Message {
            message_id: "ab-prop-struct-pile",
        },
    ),
    (
        "web",
        Message {
            message_id: "ab-prop-struct-web",
        },
    ),
    (
        "flange",
        Message {
            message_id: "ab-prop-struct-flange",
        },
    ),
    (
        "radius",
        Message {
            message_id: "ab-prop-struct-radius",
        },
    ),
    (
        "material",
        Message {
            message_id: "ab-prop-struct-material",
        },
    ),
    (
        "class",
        Message {
            message_id: "ab-prop-struct-class",
        },
    ),
    (
        "rotation",
        Message {
            message_id: "ab-prop-struct-rotation",
        },
    ),
    (
        "top_level",
        Message {
            message_id: "ab-prop-struct-top-level",
        },
    ),
    (
        "section",
        Message {
            message_id: "ab-prop-struct-section",
        },
    ),
    (
        "justification",
        Message {
            message_id: "ab-prop-struct-justification",
        },
    ),
    (
        "usage",
        Message {
            message_id: "ab-prop-struct-usage",
        },
    ),
    (
        "top_host",
        Message {
            message_id: "ab-prop-struct-top-host",
        },
    ),
    (
        "start_z",
        Message {
            message_id: "ab-prop-struct-start-z",
        },
    ),
    (
        "end_z",
        Message {
            message_id: "ab-prop-struct-end-z",
        },
    ),
    (
        "justify_z",
        Message {
            message_id: "ab-prop-struct-justify-z",
        },
    ),
    (
        "justify_y",
        Message {
            message_id: "ab-prop-struct-justify-y",
        },
    ),
    (
        "cut_back",
        Message {
            message_id: "ab-prop-struct-cut-back",
        },
    ),
    (
        "member_length",
        Message {
            message_id: "ab-prop-struct-member-length",
        },
    ),
    (
        "member_volume",
        Message {
            message_id: "ab-prop-struct-member-volume",
        },
    ),
    (
        "member_mass",
        Message {
            message_id: "ab-prop-struct-member-mass",
        },
    ),
    (
        "section_area",
        Message {
            message_id: "ab-prop-struct-section-area",
        },
    ),
    (
        "rect",
        Message {
            message_id: "ab-prop-struct-rect",
        },
    ),
    (
        "round",
        Message {
            message_id: "ab-prop-struct-round",
        },
    ),
    (
        "i",
        Message {
            message_id: "ab-prop-struct-i",
        },
    ),
    (
        "channel",
        Message {
            message_id: "ab-prop-struct-channel",
        },
    ),
    (
        "angle",
        Message {
            message_id: "ab-prop-struct-angle",
        },
    ),
    (
        "tee",
        Message {
            message_id: "ab-prop-struct-tee",
        },
    ),
    (
        "rhs",
        Message {
            message_id: "ab-prop-struct-rhs",
        },
    ),
    (
        "chs",
        Message {
            message_id: "ab-prop-struct-chs",
        },
    ),
    (
        "deck",
        Message {
            message_id: "ab-prop-struct-deck",
        },
    ),
    (
        "cored",
        Message {
            message_id: "ab-prop-struct-cored",
        },
    ),
    (
        "concrete",
        Message {
            message_id: "ab-prop-struct-concrete",
        },
    ),
    (
        "steel",
        Message {
            message_id: "ab-prop-struct-steel",
        },
    ),
    (
        "timber",
        Message {
            message_id: "ab-prop-struct-timber",
        },
    ),
    (
        "aluminium",
        Message {
            message_id: "ab-prop-struct-aluminium",
        },
    ),
    (
        "gravity",
        Message {
            message_id: "ab-prop-struct-gravity",
        },
    ),
    (
        "lateral",
        Message {
            message_id: "ab-prop-struct-lateral",
        },
    ),
    (
        "front",
        Message {
            message_id: "ab-prop-struct-front",
        },
    ),
    (
        "back",
        Message {
            message_id: "ab-prop-struct-back",
        },
    ),
    (
        "front_left",
        Message {
            message_id: "ab-prop-struct-front-left",
        },
    ),
    (
        "front_right",
        Message {
            message_id: "ab-prop-struct-front-right",
        },
    ),
    (
        "back_left",
        Message {
            message_id: "ab-prop-struct-back-left",
        },
    ),
    (
        "back_right",
        Message {
            message_id: "ab-prop-struct-back-right",
        },
    ),
    (
        "girder",
        Message {
            message_id: "ab-prop-struct-girder",
        },
    ),
    (
        "joist",
        Message {
            message_id: "ab-prop-struct-joist",
        },
    ),
    (
        "shoring",
        Message {
            message_id: "ab-tool-shore",
        },
    ),
    (
        "purlin",
        Message {
            message_id: "ab-prop-struct-purlin",
        },
    ),
    (
        "tie",
        Message {
            message_id: "ab-prop-struct-tie",
        },
    ),
    (
        "grade",
        Message {
            message_id: "ab-prop-struct-grade",
        },
    ),
    (
        "brace",
        Message {
            message_id: "ab-prop-struct-brace",
        },
    ),
];

const PART_MATERIAL_LABEL: Message = Message {
    message_id: "ab-prop-part-material",
};
const UNDERLAY_LAYER_LABEL: Message = Message {
    message_id: "ab-prop-underlay-layer",
};

/// The readable name of a field or variant; the rows of a roof's edges are numbered from 1.
/// The label of the field `name`.
pub(crate) fn label_text(localize: &dyn Localize, name: &str) -> String {
    const SLOPED: Message = Message {
        message_id: "ab-prop-roof-edge-sloped",
    };
    const SLOPE: Message = Message {
        message_id: "ab-prop-roof-edge-slope",
    };
    const OVERHANG: Message = Message {
        message_id: "ab-prop-roof-edge-overhang",
    };
    if let Some(shape) = name.strip_prefix(SHAPE_NAME) {
        if let Some(own) = archbuilder_model::detail_part::name_of(shape) {
            return own.to_owned();
        }
        return crate::detail_picker::name_of(shape)
            .and_then(|id| localize.message(id, &[]))
            .unwrap_or_else(|| shape.to_owned());
    }
    if let Some(part) = name.strip_prefix(PART_MATERIAL) {
        return localize
            .message(
                PART_MATERIAL_LABEL.message_id,
                &[("name", arc_base::error::Value::Text(part.into()))],
            )
            .unwrap_or_else(|| part.to_owned());
    }
    if let Some(layer) = name.strip_prefix(UNDERLAY_LAYER) {
        return localize
            .message(
                UNDERLAY_LAYER_LABEL.message_id,
                &[("name", arc_base::error::Value::Text(layer.into()))],
            )
            .unwrap_or_else(|| layer.to_owned());
    }
    for (prefix, message) in [
        ("roof_edge_sloped_", &SLOPED),
        ("roof_edge_slope_", &SLOPE),
        ("roof_edge_overhang_", &OVERHANG),
    ] {
        if let Some(k) = name
            .strip_prefix(prefix)
            .and_then(|k| k.parse::<i64>().ok())
        {
            return localize
                .message(
                    message.message_id,
                    &[("n", arc_base::error::Value::Int(k + 1))],
                )
                .unwrap_or_else(|| name.to_owned());
        }
    }
    if let Some(key) = name.strip_prefix(FAMILY_VALUE_FIELD) {
        return key.to_owned();
    }
    LABELS
        .iter()
        .chain(CIRC_LABELS.iter())
        .chain(ROOF_LABELS.iter())
        .chain(SPACE_LABELS.iter())
        .chain(VIEW_LABELS.iter())
        .chain(STRUCTURE_LABELS.iter())
        .find(|(n, _)| *n == name)
        .map_or_else(|| name.to_owned(), |(_, m)| say(localize, m))
}

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// What the grid shows of one object.
struct Shown {
    key: String,
    fields: Vec<FieldDecl>,
    values: Vec<Option<Value>>,
    read_only: Vec<String>,
}

/// The graphics rows of a view: the settings and lists are edited in the Visibility window and are
/// not listed, the template is shown by name, and what the template sets is read-only.
fn view_rows(
    snapshot: &Snapshot,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    let template = fields
        .iter()
        .position(|f| f.name == "template")
        .and_then(|at| match values.get(at) {
            Some(Some(Value::Reference(id))) => spatial::get(snapshot, *id),
            _ => None,
        })
        .and_then(|t| types::text(&t.values, 0).map(str::to_owned));
    let follows = archbuilder_model::crop::parent(snapshot, object).is_some()
        && archbuilder_model::crop::is_dependent(&object.values);
    for name in [
        "settings",
        "template",
        "overrides",
        "filters",
        "crop_box",
        "parent",
        "dependent",
        "drafting",
        "element_overrides",
        "linework",
    ] {
        if let Some(at) = fields.iter().position(|f| f.name == name) {
            fields.remove(at);
            if at < values.len() {
                values.remove(at);
            }
        }
    }
    values.resize(fields.len(), None);
    read_only.extend(
        fields
            .iter()
            .filter(|f| {
                // A dependent view takes everything but its name from the view it was made from.
                (follows && f.name != "name")
                    || archbuilder_model::graphics::controls(snapshot, object, &f.name)
            })
            .map(|f| f.name.clone()),
    );
    dimension_rows(snapshot, object, fields, values);
    if follows {
        read_only.extend(DIMENSION_ROWS.iter().map(|row| (*row).to_owned()));
    }
    fields.push(text_field("view_template"));
    values.push(Some(Value::String(template.unwrap_or_default())));
    read_only.push("view_template".to_owned());
}

/// The rows of the dimension style of a view; edits are
/// `archbuilder.annotation.dimension_style` ([`dimension_edits`]).
const DIMENSION_ROWS: [&str; 4] = [
    archbuilder_model::annotation::DIMENSION_TERMINATOR,
    archbuilder_model::annotation::DIMENSION_TEXT,
    archbuilder_model::annotation::DIMENSION_DECIMALS,
    archbuilder_model::annotation::DIMENSION_UNITS,
];

/// Adds the rows of the dimension style of a plan view, section or elevation.
fn dimension_rows(
    snapshot: &Snapshot,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
) {
    use archbuilder_model::annotation::{DimensionStyle, MAX_DECIMALS, TERMINATORS, TEXT_RANGE};
    // A 3D view has no dimensions.
    if archbuilder_model::model_view::settings(snapshot, object.id).is_some_and(|s| !s.is_drawing())
    {
        return;
    }
    let style = DimensionStyle::of(snapshot, object.id);
    let marks = (0_u32..)
        .zip(TERMINATORS)
        .map(|(code, key)| arc_doc::EnumVariant::new(format!("terminator_{key}"), code))
        .collect();
    // The decimals of the project's units first, then each number of them.
    let places = std::iter::once(arc_doc::EnumVariant::new("decimals_project", 0))
        .chain(
            (0..=MAX_DECIMALS).map(|d| arc_doc::EnumVariant::new(d.to_string(), u32::from(d) + 1)),
        )
        .collect();
    let [mark, text, decimals, units] = DIMENSION_ROWS;
    for (field, value) in [
        (
            FieldDecl::new(mark, ValueType::Enum(marks)),
            u32::try_from(style.terminator).ok().map(Value::Enum),
        ),
        (
            FieldDecl::new(text, ValueType::F64).with_bound(Bound::Real {
                min: TEXT_RANGE.0,
                max: TEXT_RANGE.1,
            }),
            Some(Value::F64(style.text_height)),
        ),
        (
            FieldDecl::new(decimals, ValueType::Enum(places)),
            Some(Value::Enum(style.decimals.map_or(0, |d| u32::from(d) + 1))),
        ),
        (
            FieldDecl::new(units, ValueType::Bool),
            Some(Value::Bool(!style.plain)),
        ),
    ] {
        fields.push(field.in_aspect("graphics"));
        values.push(value);
    }
}

/// The commands that make the grid edit `intent` of a view's dimension style, one per view; `None`
/// for any other field.
#[must_use]
pub fn dimension_edits(intent: &Intent) -> Option<Vec<Intent>> {
    let params = &intent.params;
    let field = params.get("field")?.as_str()?;
    let at = DIMENSION_ROWS.iter().position(|row| *row == field)?;
    let value = params.get("value").cloned().unwrap_or_default();
    let value = match at {
        0 => value
            .as_u64()
            .and_then(|code| usize::try_from(code).ok())
            .and_then(|code| archbuilder_model::annotation::TERMINATORS.get(code))
            .map(|key| serde_json::Value::from(*key))?,
        // The first choice, -1 for the command, is the decimals of the project's units.
        2 => serde_json::Value::from(value.as_i64()? - 1),
        _ => value,
    };
    let name = ["terminator", "text_height", "decimals", "units"].get(at)?;
    let views = params.get("objects")?.as_array()?;
    Some(
        views
            .iter()
            .map(|view| {
                Intent::new(archbuilder_commands::annotation::DIMENSION_STYLE)
                    .with("view", view.clone())
                    .with(name, value.clone())
            })
            .collect(),
    )
}

/// The elevation field of a storey, with the range of a level's elevation, so a value outside it is
/// refused at the field with the range named.
fn length_field() -> FieldDecl {
    let (min, max) = ELEVATION_RANGE;
    FieldDecl::new("elevation", ValueType::Quantity(Dimension::LENGTH))
        .with_bound(Bound::Real { min, max })
        .in_aspect("geometry")
}

/// The fields of a kind that the application keeps for itself, not shown as rows.
const KEPT: &[(&str, &str)] = &[
    (types::LINK, "followed"),
    (types::FAMILY, "family"),
    (types::FAMILY, "checksum"),
    (types::FAMILY_TYPE, "photometry"),
    (types::GROUP, "levels"),
    (types::GROUP, "member_levels"),
    (types::GROUP, "origin_x"),
    (types::GROUP, "origin_y"),
    (types::GROUP, "revision"),
    (types::GROUP_INSTANCE, "checks"),
    (types::GROUP_INSTANCE, "definition"),
    (types::GROUP_INSTANCE, "exclusions"),
    (types::GROUP_INSTANCE, "level_map"),
    (types::GROUP_INSTANCE, "mirror"),
    (types::GROUP_INSTANCE, "offset_exceptions"),
    (types::GROUP_INSTANCE, "text_exceptions"),
    (types::PROJECT, "detail_parts"),
    (types::PROJECT, "electric"),
    (types::PROJECT, "key_tables"),
    (types::PROJECT, "keynotes"),
    (types::PROJECT, "weather"),
    (types::PROJECT, "air"),
    (types::SITE_REGION, "works"),
    (types::PROJECT, "second_language"),
    (types::PROJECT, "clash_rules"),
    (types::PROJECT, "hardware"),
    (types::COMPONENT, "upkeep"),
    (types::DOOR, "sashes"),
    (types::WINDOW, "sashes"),
    (types::DOOR, "surround"),
    (types::WINDOW, "surround"),
    (types::DOOR_TYPE, "sashes"),
    (types::WINDOW_TYPE, "sashes"),
    (types::PROJECT, "cad_layers"),
    (types::PROJECT, "classification"),
    (types::PROJECT, "requirements"),
    (types::PROJECT, "price_lists"),
    (types::PROJECT, "payments"),
    (types::PROJECT, "contacts"),
    (types::PROJECT, "programme"),
    (types::PROJECT, "drainage"),
    (types::PROJECT, "envelope"),
    (types::PROJECT, "lateral"),
    (types::PROJECT, "fire_water"),
    (types::ROOM, "tiling"),
    (types::ROOM, "heating"),
    (types::BEAM_SYSTEM, "frame"),
    (types::MASS, "pulls"),
    (types::MASS, "panels"),
    (types::MASS, "body"),
    (types::WORK_ITEM, "analysis"),
    (types::PROJECT, "performance"),
    (types::PROJECT, "publishing"),
    (types::PROJECT, "targets"),
    (types::PROJECT, "template_source"),
    (types::PROJECT, "view_scales"),
];

/// The rows of the object `id` that would show the name of a field instead of a label.
#[doc(hidden)]
#[must_use]
pub fn rows_without_label(snapshot: &Snapshot, id: arc_base::ObjectId) -> Vec<String> {
    let localize = crate::messages("en-US");
    let Some((localize, object)) = localize.zip(spatial::get(snapshot, id)) else {
        return Vec::new();
    };
    let Some(key) = spatial::type_of(snapshot, id) else {
        return Vec::new();
    };
    let label = |name: &str| label_text(&*localize, name);
    shown(snapshot, &key, &object, &label)
        .into_iter()
        .flat_map(|s| s.fields)
        .map(|f| f.name)
        .filter(|n| label(n) == **n && parameter_label(snapshot, &*localize, n).is_none())
        .map(|n| n.to_string())
        .collect()
}

/// The fields of `object` as the grid shows them. A storey's fields are its name and its level's
/// name and elevation; a level's `storey` flag is shown and not editable.
#[allow(
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "one arm per kind of object"
)]
fn shown(
    snapshot: &Snapshot,
    key: &str,
    object: &Object,
    label: &dyn Fn(&str) -> String,
) -> Option<Shown> {
    let decl = snapshot.registry().get(key)?;
    let us = spatial::unit_settings(snapshot);
    let mut fields = decl.schema.fields.clone();
    let mut values = object.values.clone();
    let mut read_only = Vec::new();
    match key {
        // The hidden elements of a model view are counted by the view, not listed.
        types::MODEL_VIEW
            if fields.len() > types::model_view::HIDDEN
                && values.len() > types::model_view::HIDDEN =>
        {
            fields.remove(types::model_view::HIDDEN);
            values.remove(types::model_view::HIDDEN);
        }
        types::PLAN_VIEW => {
            // The hidden elements are counted, not listed (Show hidden in view of the context
            // menu shows them again); the storey is shown for orientation.
            // The grid overrides are set by `archbuilder.datum.set_view_extent`.
            if fields.len() > types::plan_view::DATUM_VIEWS
                && values.len() > types::plan_view::DATUM_VIEWS
            {
                fields.remove(types::plan_view::DATUM_VIEWS);
                values.remove(types::plan_view::DATUM_VIEWS);
            }
            if fields.len() > types::plan_view::HIDDEN && values.len() > types::plan_view::HIDDEN {
                fields.remove(types::plan_view::HIDDEN);
                values.remove(types::plan_view::HIDDEN);
            }
            // A top the view does not set shows the one it takes: the next level, else 3 m.
            if let Some(slot) = values.get_mut(types::plan_view::TOP)
                && slot.is_none()
                && let Some(settings) =
                    archbuilder_model::view::PlanView::from_values(&object.values)
                && let Some((_, level, above)) =
                    archbuilder_model::view::levels_of(snapshot, object)
            {
                let top = PlanView {
                    overhead: true,
                    ..settings
                }
                .range(level, above)
                .2;
                *slot = top.map(|t| types::length(t - level));
            }
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned));
            fields.push(text_field("view_storey"));
            values.push(storey.map(Value::String));
            read_only.push("view_storey".to_owned());
            let hidden = archbuilder_model::view::PlanView::from_values(&object.values)
                .map_or(0, |v| v.hidden.len());
            fields.push(text_field("view_hidden"));
            values.push(Some(Value::String(hidden.to_string())));
            read_only.push("view_hidden".to_owned());
        }
        // A grid's extent levels are set by `archbuilder.datum.set_extent`; a work plane shows
        // where it comes from and whether it is active and shown.
        types::GRID | types::WORK_PLANE => {
            let hidden: &[usize] = if key == types::GRID {
                &[
                    types::grid::BOTTOM_LEVEL,
                    types::grid::TOP_LEVEL,
                    types::grid::PATH,
                ]
            } else {
                &[
                    types::work_plane::TARGET,
                    3,
                    4,
                    5,
                    6,
                    7,
                    8,
                    9,
                    10,
                    11,
                    types::work_plane::FACE_ELEMENT,
                    types::work_plane::FACE,
                ]
            };
            for at in hidden.iter().rev() {
                if *at < fields.len() && *at < values.len() {
                    fields.remove(*at);
                    values.remove(*at);
                }
            }
            if key == types::WORK_PLANE {
                read_only.push("source".to_owned());
            }
        }
        STOREY => {
            let level = spatial::level_of(snapshot, object);
            fields = vec![
                fields.remove(storey::NAME),
                length_field(),
                text_field("level"),
            ];
            let elevation = level
                .as_ref()
                .and_then(|l| types::meters(&l.values, level::ELEVATION));
            let level_name = level
                .as_ref()
                .and_then(|l| types::text(&l.values, level::NAME))
                .map(|n| Value::String(n.to_owned()));
            values = vec![
                values.swap_remove(storey::NAME),
                elevation.map(types::length),
                level_name,
            ];
            read_only.push("level".to_owned());
        }
        LEVEL => {
            // The flag that says whether the level has a storey is the model's bookkeeping, not
            // something to read or edit; the reference of the elevation has no effect yet.
            fields.truncate(level::STOREY);
            values.truncate(level::STOREY);
            read_only.push("elevation_base".to_owned());
        }
        // A wall shows the storey it stands on, which only moving the wall could change.
        WALL => {
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned));
            // The join choices of the two ends stay in the grid; the rest of the record is shown
            // through the fields below.
            let joins: Vec<(FieldDecl, Option<Value>)> = (types::wall::START_JOIN
                ..=types::wall::END_JOIN)
                .filter_map(|at| Some((fields.get(at)?.clone(), values.get(at)?.clone())))
                .collect();
            fields.truncate(types::wall::TOP_LEVEL);
            values.truncate(types::wall::TOP_LEVEL);
            fields.push(text_field("wall_storey"));
            values.push(storey.map(Value::String));
            read_only.push("wall_storey".to_owned());
            // The volume of the joined solid, which counts a corner once, minus the openings.
            // Openings of the wall's doors and windows are subtracted.
            // The layers of the storey are derived on the extraction workers after an edit: until
            // they are, the volume shows as pending rather than holding the frame up.
            let volume = match archbuilder_model::cleanup::wall_net_volume_ready(snapshot, object) {
                Some(v) => v.map(|v| Value::String(us.volume_text(v, '.'))),
                None => Some(Value::String(PENDING.to_owned())),
            };
            fields.push(text_field("wall_volume"));
            values.push(volume);
            read_only.push("wall_volume".to_owned());
            // A curtain wall: the derived panels and mullions, which schedules and the export
            // read the same way.
            if let Some(curtain) = archbuilder_model::curtain::Derived::of(snapshot, object) {
                let (panels, mullions) = curtain.counts();
                let area: f64 = curtain.panels.iter().map(|p| p.area()).sum();
                let length: f64 = curtain.mullions.iter().map(|m| m.length()).sum();
                let orphans =
                    curtain.layout.orphans.edits.len() + curtain.layout.orphans.overrides.len();
                let mut panel_text = format!("{panels} / {}", us.area_text(area, '.'));
                if orphans > 0 {
                    panel_text.push_str(&format!(" ({orphans} orphaned)"));
                }
                fields.push(text_field("curtain_panels"));
                values.push(Some(Value::String(panel_text)));
                read_only.push("curtain_panels".to_owned());
                fields.push(text_field("curtain_mullions"));
                values.push(Some(Value::String(format!(
                    "{mullions} / {}",
                    us.length_text(length, '.')
                ))));
                read_only.push("curtain_mullions".to_owned());
            }
            // The top level is a choice below; editing the height disconnects the top.
            // A constrained wall shows the height its level gives.
            if let Some(wall) = archbuilder_model::wall::Wall::of(snapshot, object)
                && let Some(slot) = values.get_mut(types::wall::HEIGHT)
            {
                *slot = Some(types::length(wall.height));
            }
            // The top constraint is a choice: unconnected, or one of the levels above the base.
            let above = archbuilder_model::wall::Wall::levels_above(snapshot, object);
            let mut variants = vec![arc_doc::EnumVariant::new("unconnected", 0)];
            let mut current = 0;
            let top = archbuilder_model::wall::Wall::top_level(&object.values);
            for (code, l) in (1_u32..).zip(&above) {
                if let Some(name) = types::text(&l.values, level::NAME) {
                    variants.push(arc_doc::EnumVariant::new(name, code));
                    if top == Some(l.id) {
                        current = code;
                    }
                }
            }
            fields.push(
                FieldDecl::new("top_constraint", ValueType::Enum(variants)).in_aspect("geometry"),
            );
            values.push(Some(Value::Enum(current)));
            // The offset of a constrained top, and what the top is attached to (attach and
            // detach are commands of the context menu).
            if let Some(decl) = decl.schema.fields.get(types::wall::TOP_OFFSET) {
                fields.push(decl.clone());
                values.push(Some(types::length(archbuilder_model::wall::top_offset(
                    &object.values,
                ))));
            }
            let attached = archbuilder_model::wall::attachment(&object.values)
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|t| types::text(&t.values, 0).map(str::to_owned));
            fields.push(text_field("wall_attached"));
            values.push(attached.map(Value::String));
            read_only.push("wall_attached".to_owned());
            for (field, value) in joins {
                fields.push(field);
                values.push(value);
            }
            // The shape of the wall: the lean of each face is edited here; the profile and the
            // bands are edited by their commands and shown as a count. The raw arc ratio is not
            // shown.
            for at in [types::wall::LEAN_EXTERIOR, types::wall::LEAN_INTERIOR] {
                if let Some(decl) = decl.schema.fields.get(at) {
                    fields.push(decl.clone());
                    values.push(object.values.get(at).cloned().flatten());
                }
            }
            // A curved wall also shows its circle; each of the three can be typed.
            if let Some(arc) =
                archbuilder_model::wall::Wall::from_values(&object.values).and_then(|w| w.arc())
            {
                for (name, dimension, value) in [
                    ("arc_radius", Dimension::LENGTH, arc.radius),
                    ("arc_angle", Dimension::ANGLE, arc.sweep.abs()),
                    (
                        "arc_length",
                        Dimension::LENGTH,
                        arc.sweep.abs() * arc.radius,
                    ),
                ] {
                    fields.push(
                        FieldDecl::new(name, ValueType::Quantity(dimension)).in_aspect("geometry"),
                    );
                    values.push(Some(Value::Quantity(arc_base::Quantity::new(
                        value, dimension,
                    ))));
                }
            }
            if let Some(profile) = archbuilder_model::wall::Profile::of(&object.values) {
                let points: usize = profile.loops.iter().map(Vec::len).sum();
                fields.push(text_field("wall_profile"));
                values.push(Some(Value::String(format!(
                    "{points} / {}",
                    profile.loops.len().saturating_sub(1)
                ))));
                read_only.push("wall_profile".to_owned());
            }
            let bands = archbuilder_model::wall::Band::of(&object.values).len();
            if bands > 0 {
                fields.push(text_field("wall_bands"));
                values.push(Some(Value::String(bands.to_string())));
                read_only.push("wall_bands".to_owned());
            }
            skin_rows(snapshot, object, &mut fields, &mut values, &mut read_only);
            // Last: the fields above are found by their positions in the record.
            with_type(
                (snapshot, label),
                TypeKind::Wall,
                object,
                &mut fields,
                &mut values,
                &mut read_only,
            );
        }
        // A floor shows its storey, the area and volume derived from its boundary, and the walls
        // its edges follow; the boundary itself is edited by sketching.
        FLOOR => {
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned));
            let derived = archbuilder_model::floor::Derived::of(snapshot, object);
            let walls: Vec<String> = derived
                .as_ref()
                .map(|d| d.floor.walls())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|w| spatial::get(snapshot, w))
                .filter_map(|w| types::text(&w.values, 0).map(str::to_owned))
                .collect();
            fields.truncate(types::floor::VERTICES);
            values.truncate(types::floor::VERTICES);
            with_type(
                (snapshot, label),
                TypeKind::Floor,
                object,
                &mut fields,
                &mut values,
                &mut read_only,
            );
            let slope = derived.as_ref().and_then(|d| {
                d.arrow.map(|a| {
                    let unit = spatial::unit_settings(snapshot);
                    archbuilder_model::units::slope_text(
                        a.gradient(d.floor.top_offset).atan(),
                        unit,
                        '.',
                    )
                })
            });
            for (name, value) in [
                ("floor_storey", storey),
                ("floor_slope", slope),
                (
                    "floor_area",
                    derived.as_ref().map(|d| us.area_text(d.area(), '.')),
                ),
                (
                    "floor_volume",
                    derived.as_ref().map(|d| us.volume_text(d.volume(), '.')),
                ),
                (
                    "floor_walls",
                    Some(walls.join(", ")).filter(|w| !w.is_empty()),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                // The slope is typed: an angle, a percentage or a rise over a run.
                if name != "floor_slope" {
                    read_only.push(name.to_owned());
                }
            }
        }
        // A room shows its record, the upper limit as a choice, and what the walls make of it.
        ROOM => {
            use archbuilder_model::types::room as r;
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id));
            let above = storey
                .as_ref()
                .map(|s| archbuilder_model::room::levels_above(snapshot, s))
                .unwrap_or_default();
            let mut variants = vec![arc_doc::EnumVariant::new("level_above", 0)];
            let mut current = 0;
            let upper = match values.get(r::UPPER_LEVEL) {
                Some(Some(Value::Reference(id))) => Some(*id),
                _ => None,
            };
            for (code, l) in (1_u32..).zip(&above) {
                if let Some(name) = types::text(&l.values, level::NAME) {
                    variants.push(arc_doc::EnumVariant::new(name, code));
                    if upper == Some(l.id) {
                        current = code;
                    }
                }
            }
            // The rooms and their solids are derived on the extraction workers after an edit: until
            // they are, the derived values show as pending rather than holding the frame up.
            let rooms = object
                .header
                .owner
                .and_then(|owner| archbuilder_model::room::of_storey_ready(snapshot, owner));
            let entry = rooms
                .as_ref()
                .and_then(|r| r.iter().find(|e| e.id == object.id).cloned());
            let shape_ready = entry
                .as_ref()
                .and_then(|e| archbuilder_model::room::shape_ready(snapshot, e));
            let pending = rooms.is_none() || (entry.is_some() && shape_ready.is_none());
            let order = [
                r::NAME,
                r::NUMBER,
                r::DEPARTMENT,
                r::FLOOR_FINISH,
                r::WALL_FINISH,
                r::CEILING_FINISH,
                r::BASE_FINISH,
            ];
            let (decls, vals) = (fields.clone(), values.clone());
            fields = order
                .iter()
                .filter_map(|k| decls.get(*k).cloned())
                .collect();
            values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
            fields.push(
                FieldDecl::new("upper_constraint", ValueType::Enum(variants)).in_aspect("geometry"),
            );
            values.push(Some(Value::Enum(current)));
            for k in [r::UPPER_OFFSET, r::BASE_OFFSET, r::X, r::Y] {
                fields.extend(decls.get(k).cloned());
                values.push(vals.get(k).cloned().flatten());
            }
            // The room's solid: under the lowest ceiling, roof or slab above it.
            let shape = shape_ready.flatten();
            let derived = |f: fn(&archbuilder_model::room::Entry) -> Option<f64>, kind| {
                entry
                    .as_ref()
                    .and_then(f)
                    .map(|v| Value::String(us.text(kind, v, '.')))
            };
            for (name, value) in [
                (
                    "room_area",
                    entry
                        .as_ref()
                        .and_then(|e| shape.as_ref().map(|s| s.area).or_else(|| e.area()))
                        .map(|a| Value::String(us.area_text(a, '.'))),
                ),
                (
                    "room_perimeter",
                    derived(archbuilder_model::room::Entry::perimeter, UnitKind::Length),
                ),
                (
                    "room_volume",
                    shape
                        .as_ref()
                        .map(|s| Value::String(us.volume_text(s.volume, '.')))
                        .or_else(|| {
                            derived(archbuilder_model::room::Entry::volume, UnitKind::Volume)
                        }),
                ),
                (
                    "room_height",
                    shape
                        .as_ref()
                        .map(|s| Value::String(us.length_text(s.height, '.'))),
                ),
                (
                    "room_unbounded",
                    shape
                        .as_ref()
                        .map(|s| Value::String(us.length_text(s.unbounded, '.'))),
                ),
                (
                    "room_bounded_by",
                    shape.as_ref().map(|s| {
                        let names: Vec<String> = s
                            .bounds
                            .iter()
                            .filter_map(|b| {
                                let id = match b {
                                    archbuilder_model::room::Bound::Ceiling(id)
                                    | archbuilder_model::room::Bound::Roof(id)
                                    | archbuilder_model::room::Bound::Slab(id) => *id,
                                };
                                spatial::get(snapshot, id)
                                    .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                            })
                            .collect();
                        Value::String(names.join(", "))
                    }),
                ),
            ] {
                fields.push(text_field(name));
                values.push(if pending {
                    Some(Value::String(PENDING.to_owned()))
                } else {
                    value
                });
                read_only.push(name.to_owned());
            }
            let state = entry.as_ref().map(|e| e.state());
            fields.push(
                FieldDecl::new(
                    "room_state",
                    ValueType::Enum(vec![
                        arc_doc::EnumVariant::new("enclosed", 0),
                        arc_doc::EnumVariant::new("unenclosed", 1),
                        arc_doc::EnumVariant::new("redundant", 2),
                    ]),
                )
                .in_aspect("data"),
            );
            values.push(state.map(|s| {
                Value::Enum(match s {
                    archbuilder_model::room::State::Enclosed => 0,
                    archbuilder_model::room::State::Unenclosed => 1,
                    archbuilder_model::room::State::Redundant => 2,
                })
            }));
            read_only.push("room_state".to_owned());
        }
        // A stair shows its record (the direction as a reading in degrees: it is turned with the
        // rotate tools), the top level as a choice and what the levels make of it.
        STAIR => {
            use archbuilder_model::types::stair as st;
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id));
            let above = storey
                .as_ref()
                .map(|s| archbuilder_model::room::levels_above(snapshot, s))
                .unwrap_or_default();
            let mut variants = vec![arc_doc::EnumVariant::new("stair_level_above", 0)];
            let mut current = 0;
            let top = match values.get(st::TOP_LEVEL) {
                Some(Some(Value::Reference(id))) => Some(*id),
                _ => None,
            };
            for (code, l) in (1_u32..).zip(&above) {
                if let Some(name) = types::text(&l.values, level::NAME) {
                    variants.push(arc_doc::EnumVariant::new(name, code));
                    if top == Some(l.id) {
                        current = code;
                    }
                }
            }
            let placed = archbuilder_model::stair::Placed::of(snapshot, object);
            let layout = placed.as_ref().and_then(|p| p.layout.as_ref().ok());
            let direction = placed
                .as_ref()
                .map(|p| us.angle_text(p.stair.direction, '.'));
            let order = [
                st::NAME,
                st::SHAPE,
                st::TURN,
                st::WIDTH,
                st::TREAD,
                st::MAX_RISER,
                st::WAIST,
                st::RAILING_LEFT,
                st::RAILING_RIGHT,
                st::X,
                st::Y,
                st::HEADROOM,
                st::RADIUS,
            ];
            let spiral = placed
                .as_ref()
                .is_some_and(|p| p.stair.shape == archbuilder_model::stair::Shape::Spiral);
            // Only a spiral has an inner radius.
            let order = &order[..order.len() - usize::from(!spiral)];
            let (decls, vals) = (fields.clone(), values.clone());
            fields = order
                .iter()
                .filter_map(|k| decls.get(*k).cloned())
                .collect();
            values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
            fields.push(
                FieldDecl::new("top_constraint", ValueType::Enum(variants)).in_aspect("geometry"),
            );
            values.push(Some(Value::Enum(current)));
            let runs = layout.map(|l| {
                l.runs
                    .iter()
                    .map(|r| us.length_text(r.length, '.'))
                    .collect::<Vec<_>>()
                    .join(" + ")
            });
            for (name, value) in [
                (
                    "stair_storey",
                    storey
                        .as_ref()
                        .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned)),
                ),
                ("stair_direction", direction),
                ("stair_risers", layout.map(|l| l.risers.to_string())),
                ("stair_riser", layout.map(|l| us.length_text(l.riser, '.'))),
                ("stair_runs", runs),
                (
                    "stair_stride",
                    layout.map(|l| {
                        let warn = if l.stride_ok() { "" } else { " ⚠" };
                        format!("{}{warn}", us.length_text(l.stride(), '.'))
                    }),
                ),
                (
                    "stair_volume",
                    layout.map(|l| us.volume_text(l.volume(), '.')),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A ramp shows its record and what its levels make of it.
        types::RAMP => {
            use archbuilder_model::types::ramp as rp;
            let order = [
                rp::NAME,
                rp::WIDTH,
                rp::LENGTH,
                rp::LANDING_START,
                rp::LANDING_END,
                rp::THICKNESS,
                rp::FORM,
                rp::RISE,
                rp::X,
                rp::Y,
            ];
            let (decls, vals) = (fields.clone(), values.clone());
            fields = order
                .iter()
                .filter_map(|k| decls.get(*k).cloned())
                .collect();
            values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
            let placed = archbuilder_model::ramp::Placed::of(snapshot, object);
            let layout = placed.as_ref().and_then(|p| p.layout.as_ref().ok());
            let kind = placed
                .as_ref()
                .and_then(|p| p.ramp.ramp_type)
                .and_then(|t| spatial::get(snapshot, t))
                .and_then(|t| types::text(&t.values, 0).map(str::to_owned));
            for (name, value) in [
                (
                    "ramp_slope",
                    layout.map(|l| {
                        let warn = if l.exceeds() { " ⚠" } else { "" };
                        format!("{:.1} %{warn}", l.slope() * 100.0)
                    }),
                ),
                ("ramp_rise", layout.map(|l| us.length_text(l.height, '.'))),
                (
                    "ramp_runs",
                    layout.filter(|l| l.slopes().len() > 1).map(|l| {
                        l.slopes()
                            .iter()
                            .map(|s| format!("{:.1} %", s * 100.0))
                            .collect::<Vec<_>>()
                            .join(" · ")
                    }),
                ),
                (
                    "ramp_volume",
                    layout.map(|l| us.volume_text(l.volume(), '.')),
                ),
                ("ramp_type_name", kind),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A railing shows its side and extensions, and what its path and type make of it.
        types::RAILING => {
            use archbuilder_model::types::railing as rl;
            let order = [
                rl::NAME,
                rl::SIDE,
                rl::START_EXTENSION,
                rl::END_EXTENSION,
                rl::EXTENSION_LENGTH,
            ];
            let (decls, vals) = (fields.clone(), values.clone());
            fields = order
                .iter()
                .filter_map(|k| decls.get(*k).cloned())
                .collect();
            values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
            let derived = archbuilder_model::railing::Derived::of(snapshot, object).ok();
            let name_of = |at: usize| match object.values.get(at) {
                Some(Some(Value::Reference(id))) => spatial::get(snapshot, *id)
                    .and_then(|o| types::text(&o.values, 0).map(str::to_owned)),
                _ => None,
            };
            for (name, value) in [
                ("railing_type_name", name_of(rl::RAILING_TYPE)),
                ("railing_host", name_of(rl::HOST)),
                ("railing_continues", name_of(rl::CONTINUES_TO)),
                (
                    "railing_length",
                    derived.as_ref().map(|d| us.length_text(d.length(), '.')),
                ),
                (
                    "railing_posts",
                    derived.as_ref().map(|d| d.posts().len().to_string()),
                ),
                (
                    "railing_balusters",
                    derived.as_ref().map(|d| d.balusters().0.len().to_string()),
                ),
                (
                    "railing_gap",
                    derived.as_ref().map(|d| {
                        let gap = d.widest_gap();
                        let warn = if gap > archbuilder_model::railing::CLEAR_GAP_LIMIT {
                            " ⚠"
                        } else {
                            ""
                        };
                        format!("{:.0} mm{warn}", gap * 1000.0)
                    }),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A roof shows its type, base offset and overhang, one slope for its sloped edges, then
        // each edge (whether it slopes, its slope, its own overhang), and what derives from it.
        ROOF => roof_rows(
            (snapshot, label),
            object,
            &mut fields,
            &mut values,
            &mut read_only,
        ),
        // A ceiling shows its type, height and grid origin, what its slope arrow makes of it,
        // and the area and volume derived from its boundary (the boundary is edited by sketching).
        types::CEILING => {
            use archbuilder_model::types::ceiling as c;
            let storey = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned));
            let derived = spatial::get(snapshot, object.id)
                .and_then(|o| archbuilder_model::ceiling::derived(snapshot, &o));
            let order = [
                c::NAME,
                c::THICKNESS,
                c::HEIGHT_OFFSET,
                c::GRID_X,
                c::GRID_Y,
                c::GRID_ROTATION,
            ];
            let (decls, vals) = (fields.clone(), values.clone());
            fields = order
                .iter()
                .filter_map(|k| decls.get(*k).cloned())
                .collect();
            values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
            with_type(
                (snapshot, label),
                TypeKind::Ceiling,
                object,
                &mut fields,
                &mut values,
                &mut read_only,
            );
            let slope =
                archbuilder_model::ceiling::Ceiling::from_values(&object.values).and_then(|c| {
                    c.arrow.map(|a| {
                        let unit = spatial::unit_settings(snapshot);
                        archbuilder_model::units::slope_text(
                            a.gradient(c.height()).atan(),
                            unit,
                            '.',
                        )
                    })
                });
            for (name, value) in [
                ("ceiling_storey", storey),
                ("ceiling_slope", slope),
                (
                    "ceiling_area",
                    derived.as_ref().map(|d| us.area_text(d.area(), '.')),
                ),
                (
                    "ceiling_volume",
                    derived.as_ref().map(|d| us.volume_text(d.volume(), '.')),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                // The slope is typed: an angle, a percentage or a rise over a run.
                if name != "ceiling_slope" {
                    read_only.push(name.to_owned());
                }
            }
        }
        // A bare wall opening shows the wall that hosts it, its size, sill and arch.
        types::WALL_OPENING => {
            let host = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|w| types::text(&w.values, 0).map(str::to_owned));
            fields.push(text_field("opening_wall"));
            values.push(host.map(Value::String));
            read_only.push("opening_wall".to_owned());
        }
        // A shaft shows its base and top as choices among the levels, and its footprint's area.
        types::SHAFT => {
            use archbuilder_model::types::shaft as sh;
            let building = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|s| s.header.owner);
            let levels = building
                .map(|b| spatial::levels(snapshot, b))
                .unwrap_or_default();
            let choice = |name: &str, at: usize| {
                let mut variants = vec![arc_doc::EnumVariant::new("shaft_default", 0)];
                let mut current = 0;
                let set = match object.values.get(at) {
                    Some(Some(Value::Reference(id))) => Some(*id),
                    _ => None,
                };
                for (code, l) in (1_u32..).zip(&levels) {
                    if let Some(n) = types::text(&l.values, level::NAME) {
                        variants.push(arc_doc::EnumVariant::new(n, code));
                        if set == Some(l.id) {
                            current = code;
                        }
                    }
                }
                (
                    FieldDecl::new(name, ValueType::Enum(variants)).in_aspect("geometry"),
                    Some(Value::Enum(current)),
                )
            };
            let span = archbuilder_model::opening::shaft_span(snapshot, object);
            let order = [sh::NAME, sh::BASE_OFFSET, sh::TOP_OFFSET];
            let (decls, vals) = (fields.clone(), values.clone());
            fields = order
                .iter()
                .filter_map(|k| decls.get(*k).cloned())
                .collect();
            values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
            for (name, at) in [("shaft_base", sh::BASE_LEVEL), ("shaft_top", sh::TOP_LEVEL)] {
                let (f, v) = choice(name, at);
                fields.push(f);
                values.push(v);
            }
            for (name, value) in [
                (
                    "shaft_span",
                    span.as_ref().map(|s| {
                        format!(
                            "{} – {}",
                            us.length_text(s.z.0, '.'),
                            us.length_text(s.z.1, '.')
                        )
                    }),
                ),
                (
                    "shaft_area",
                    span.as_ref().map(|s| us.area_text(s.boundary.area(), '.')),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A vertical opening shows the element that hosts it and the area it cuts.
        types::VERTICAL_OPENING => {
            let host = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|w| types::text(&w.values, 0).map(str::to_owned));
            let area = archbuilder_model::floor::Floor::read(
                &object.values,
                archbuilder_model::floor::VERTICAL_SLOTS,
            )
            .and_then(|f| f.boundary_in(snapshot))
            .map(|b| us.area_text(b.area(), '.'));
            fields.truncate(types::vertical_opening::VERTICES);
            values.truncate(types::vertical_opening::VERTICES);
            for (name, value) in [("cut_host", host), ("cut_area", area)] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A roof by extrusion shows its plane's direction and distances, its type and what derives
        // from it; the profile is edited by the command.
        types::ROOF_EXTRUSION => {
            let derived = archbuilder_model::roof_extrusion::Derived::of(snapshot, object).ok();
            let kind =
                archbuilder_model::element_type::type_of(snapshot, TypeKind::Roof, &object.values)
                    .and_then(|t| types::text(&t.values, 0).map(str::to_owned));
            fields.truncate(types::roof_extrusion::ROOF_TYPE);
            values.truncate(types::roof_extrusion::ROOF_TYPE);
            read_only.push("thickness".to_owned());
            for (name, value) in [
                ("extrusion_type", kind),
                (
                    "extrusion_area",
                    derived
                        .as_ref()
                        .map(|d| us.area_text(d.surface_area(), '.')),
                ),
                (
                    "extrusion_volume",
                    derived.as_ref().map(|d| us.volume_text(d.volume(), '.')),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
            skin_rows(snapshot, object, &mut fields, &mut values, &mut read_only);
        }
        // An imported element shows the source's data read only, and the plan extent of its shape;
        // the mesh is shown as the shape, not as a value.
        types::FOREIGN_ELEMENT => {
            use archbuilder_model::types::foreign_element as f;
            if fields.len() > f::MESH && values.len() > f::MESH {
                fields.remove(f::MESH);
                values.remove(f::MESH);
            }
            let extent = archbuilder_model::foreign::bounds(&object.values)
                .map(|(lo, hi)| format!("{:.2} m × {:.2} m", hi[0] - lo[0], hi[1] - lo[1]));
            fields.push(text_field("foreign_extent"));
            values.push(extent.map(Value::String));
            read_only.extend(
                [
                    "ifc_class",
                    "predefined_type",
                    "object_type",
                    "tag",
                    "source_schema",
                    "foreign_extent",
                ]
                .map(str::to_owned),
            );
        }
        // A run shows the sizes of its section, its system and type by name, and what it measures.
        // Its path is edited with its points.
        types::RUN => {
            use archbuilder_model::run;
            let derived = run::derived(snapshot, object);
            values.resize(fields.len(), None);
            let round = derived
                .as_ref()
                .is_some_and(|d| d.run.shape == run::Shape::Round);
            let hidden: &[usize] = if round {
                &[
                    types::run::RUN_TYPE,
                    types::run::SYSTEM,
                    types::run::HEIGHT,
                    types::run::WIDTH,
                    types::run::PATH,
                ]
            } else {
                &[
                    types::run::RUN_TYPE,
                    types::run::SYSTEM,
                    types::run::DIAMETER,
                    types::run::PATH,
                ]
            };
            // Highest position first, so the ones still to go keep theirs.
            for at in hidden {
                if *at < fields.len() {
                    fields.remove(*at);
                    values.remove(*at);
                }
            }
            read_only.push("domain".to_owned());
            let run_type = derived
                .as_ref()
                .and_then(|d| d.run.run_type)
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned));
            for (name, value) in [
                (
                    "run_system",
                    derived
                        .as_ref()
                        .and_then(|d| d.system.as_ref().map(|s| s.name.clone())),
                ),
                ("run_type", run_type),
                ("run_size", derived.as_ref().map(|d| d.run.size_text())),
                (
                    "run_length",
                    derived.as_ref().map(|d| format!("{:.2} m", d.run.length())),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // An elevator shows its sizes, the levels it stops at and the span of its shaft.
        types::ELEVATOR => {
            let derived = archbuilder_model::elevator::derived(snapshot, object);
            let conveyor = archbuilder_model::elevator::Elevator::from_values(&values)
                .and_then(|e| e.conveyor);
            if let Some(conveyor) = conveyor {
                // The width of a step, the incline and, on a level walk, the length.
                use types::elevator as at;
                let mut rows = vec![at::NAME, at::X, at::Y, at::DIRECTION, at::CAR_WIDTH];
                rows.push(at::INCLINE);
                rows.extend(conveyor.is_level().then_some(at::LENGTH));
                fields = rows
                    .iter()
                    .filter_map(|k| fields.get(*k).cloned())
                    .collect();
                values = rows
                    .iter()
                    .filter_map(|k| values.get(*k).cloned())
                    .collect();
            }
            fields.truncate(types::elevator::TOP_LEVEL);
            values.truncate(types::elevator::TOP_LEVEL);
            for (name, value) in [
                (
                    "elevator_stops",
                    derived.as_ref().map(|d| d.stops.len().to_string()),
                ),
                (
                    "elevator_span",
                    derived
                        .as_ref()
                        .map(|d| format!("{:.2} m … {:.2} m", d.z().0, d.z().1)),
                ),
                (
                    "elevator_shaft",
                    derived.as_ref().map(|d| {
                        format!(
                            "{:.3} m²",
                            archbuilder_model::floor::signed_area(&d.elevator.shaft_outline())
                                .abs()
                        )
                    }),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A column or beam names its section and levels, and shows its derived measures.
        types::COLUMN
        | types::BEAM
        | types::FOUNDATION
        | types::BEAM_SYSTEM
        | types::TRUSS
        | types::REBAR
        | types::CONNECTION => {
            structure_rows(snapshot, object, &mut fields, &mut values, &mut read_only)
        }
        // A mass shows the floors inside its height and their area.
        types::MASS => {
            // A body modeled in place is changed in its session; its height only says how high it is.
            if types::text(&object.values, types::mass::BODY).is_some() {
                let shape = ["height", "top_size", "top_turn", "top_x", "top_y", "belly"];
                read_only.extend(shape.map(str::to_owned));
            }
            let floors = archbuilder_model::mass::floors(snapshot, object).len();
            let gross = archbuilder_model::mass::gross_area(snapshot, object);
            let volume = archbuilder_model::mass::volume(snapshot, object).unwrap_or(0.0);
            for (name, value) in [
                ("mass_floors", floors.to_string()),
                ("gross_floor_area", format!("{gross:.2} m²")),
                ("mass_volume", format!("{volume:.2} m³")),
            ] {
                fields.push(text_field(name));
                values.push(Some(Value::String(value)));
                read_only.push(name.to_owned());
            }
        }
        // An area shows the size and the perimeter its boundary gives.
        types::AREA => {
            let entry = archbuilder_model::area::entry(snapshot, object);
            for (name, value) in [
                (
                    "area_size",
                    entry
                        .as_ref()
                        .and_then(archbuilder_model::area::Entry::square_meters)
                        .map(|a| format!("{a:.2} m²")),
                ),
                (
                    "area_perimeter",
                    entry
                        .as_ref()
                        .and_then(archbuilder_model::area::Entry::perimeter)
                        .map(|p| format!("{p:.2} m")),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A link's file and geometry change by the reload command, its place here.
        types::LINK | types::UNDERLAY => {
            if let Some(at) = fields
                .iter()
                .position(|f| matches!(f.name.as_str(), "mesh" | "drawing"))
            {
                fields.remove(at);
                if at < values.len() {
                    values.remove(at);
                }
            }
            read_only.extend(["kind", "hash"].map(str::to_owned));
            // A new path reads the file there ([`link_edits`]).
            if key == types::LINK {
                model_rows(object, &mut fields, &mut values, &mut read_only);
            }
            if key == types::UNDERLAY {
                read_only.push("path".to_owned());
                underlay_rows(snapshot, object, &mut fields, &mut values, &mut read_only);
            }
        }
        // The points of a site element are edited by its commands; the grid shows what they give.
        types::TERRAIN | types::PAD | types::PROPERTY_LINE | types::SITE_REGION => {
            use archbuilder_model::topo;
            if let Some(at) = fields
                .iter()
                .position(|f| f.name == "points" || f.name == "boundary")
            {
                fields.remove(at);
                if at < values.len() {
                    values.remove(at);
                }
            }
            let mut derived: Vec<(&str, String)> = Vec::new();
            match key {
                types::TERRAIN => {
                    if let Some(t) = topo::Terrain::from_values(&object.values) {
                        derived.push(("point_count", t.points.len().to_string()));
                    }
                }
                types::PAD => {
                    if let Some(p) = topo::Pad::from_values(&object.values) {
                        let size = topo::area(&p.boundary).abs();
                        derived.push(("area_size", format!("{size:.2} m²")));
                    }
                    earthwork_rows(snapshot, object.id, &mut derived);
                }
                types::SITE_REGION => {
                    if let Some(r) =
                        archbuilder_model::site_region::Region::from_values(&object.values)
                    {
                        derived.push(("area_size", format!("{:.2} m²", r.area())));
                        if r.stalls.is_some() {
                            derived.push(("stall_count", r.stall_count().to_string()));
                        }
                        // A region shows the fields of its kind only.
                        let mut other: Vec<&str> = Vec::new();
                        if let Some(it) = &r.road {
                            let length = topo::measure(&it.axis(&r.points)).length;
                            derived.push(("road_length", us.length_text(length, '.')));
                            earthwork_rows(snapshot, object.id, &mut derived);
                        } else {
                            other.extend([
                                "road_width",
                                "walk_width",
                                "road_radius",
                                "road_grade",
                                "batter",
                                "cross_slope",
                                "one_sided",
                                "curve_radius",
                                "road_heights",
                            ]);
                        }
                        if r.stalls.is_none() {
                            other.extend([
                                "stall_width",
                                "stall_depth",
                                "stall_angle",
                                "accessible",
                            ]);
                        }
                        for name in other {
                            if let Some(at) = fields.iter().position(|f| f.name == name) {
                                fields.remove(at);
                                if at < values.len() {
                                    values.remove(at);
                                }
                            }
                        }
                    }
                }
                _ => {
                    if let Some(points) = topo::line_points(&object.values) {
                        let m = topo::measure(&points);
                        derived.push(("area_perimeter", format!("{:.2} m", m.length)));
                        derived.push(("closure", format!("{:.3} m", m.closure)));
                        if let Some(a) = m.area {
                            derived.push(("area_size", format!("{a:.2} m²")));
                        }
                    }
                }
            }
            for (name, value) in derived {
                fields.push(text_field(name));
                values.push(Some(Value::String(value)));
                read_only.push(name.to_owned());
            }
        }
        // A dormer shows its roof, the area of its opening and the volume of its parts.
        types::DORMER => {
            let host = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|w| types::text(&w.values, 0).map(str::to_owned));
            let derived = archbuilder_model::dormer::Derived::of(snapshot, object).ok();
            fields.truncate(types::dormer::PINNED);
            values.truncate(types::dormer::PINNED);
            for (name, value) in [
                (
                    "dormer_length",
                    derived.as_ref().map(|d| us.length_text(d.length, '.')),
                ),
                ("dormer_roof", host),
                (
                    "dormer_opening",
                    archbuilder_model::dormer::Dormer::from_values(&object.values).map(|d| {
                        format!(
                            "{:.3} m²",
                            archbuilder_model::floor::signed_area(&d.opening()).abs()
                        )
                    }),
                ),
                (
                    "dormer_volume",
                    derived.as_ref().map(|d| format!("{:.4} m³", d.volume())),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A roof edge element shows its role, its roof, the length it runs along and the volume of
        // its body; the edges are chosen by the command, the profile edited there.
        types::ROOF_EDGE => {
            let host = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|w| types::text(&w.values, 0).map(str::to_owned));
            let derived = archbuilder_model::roof_edge::Derived::of(snapshot, object);
            fields.truncate(types::roof_edge::PROFILE);
            values.truncate(types::roof_edge::PROFILE);
            for (name, value) in [
                ("roof_edge_roof", host),
                (
                    "edge_length",
                    derived.as_ref().map(|d| format!("{:.3} m", d.length())),
                ),
                (
                    "edge_volume",
                    derived.as_ref().map(|d| format!("{:.4} m³", d.volume())),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A floor edge shows its floor, the length it runs along and the volume of its body; the
        // edges are chosen by the command, the profile edited there.
        types::FLOOR_EDGE => {
            let host = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|w| types::text(&w.values, 0).map(str::to_owned));
            let derived = archbuilder_model::floor_edge::Derived::of(snapshot, object);
            fields.truncate(types::floor_edge::PROFILE);
            values.truncate(types::floor_edge::PROFILE);
            for (name, value) in [
                ("edge_floor", host),
                (
                    "edge_length",
                    derived.as_ref().map(|d| us.length_text(d.length(), '.')),
                ),
                (
                    "edge_volume",
                    derived.as_ref().map(|d| us.volume_text(d.volume(), '.')),
                ),
            ] {
                fields.push(text_field(name));
                values.push(value.map(Value::String));
                read_only.push(name.to_owned());
            }
        }
        // A door or a window shows the wall that hosts it; a door's sill is the wall's base.
        DOOR | WINDOW => {
            let host = object
                .header
                .owner
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|w| types::text(&w.values, 0).map(str::to_owned));
            fields.truncate(types::insert::INSERT_TYPE);
            values.truncate(types::insert::INSERT_TYPE);
            let kind = if key == DOOR {
                TypeKind::Door
            } else {
                TypeKind::Window
            };
            with_type(
                (snapshot, label),
                kind,
                object,
                &mut fields,
                &mut values,
                &mut read_only,
            );
            fields.push(text_field("insert_wall"));
            values.push(host.map(Value::String));
            read_only.push("insert_wall".to_owned());
        }
        // A placed component or hosted instance: the family's parameters, one row each.
        archbuilder_model::types::COMPONENT | archbuilder_model::types::FAMILY_INSERT => {
            // The plane a component was placed on is not picked here.
            read_only.push("work_plane".to_owned());
            family_value_rows(snapshot, object, &mut fields, &mut values, &mut read_only)
        }
        // The slope unit of a file from before it is degrees, shown as such.
        PROJECT => {
            if let Some(slot) = values.get_mut(types::project::SLOPE_UNIT)
                && slot.is_none()
            {
                *slot = Some(Value::Enum(
                    archbuilder_model::units::SlopeUnit::Degrees.code(),
                ));
            }
        }
        // An annotation shows what a person edits in the grid: a dimension its style and the text
        // that replaces its value, a note its text and wrap width. Edits are
        // `archbuilder.annotation.set` ([`annotation_edits`]).
        types::ANNOTATION => {
            use archbuilder_model::annotation::Kind;
            let annotation = archbuilder_model::annotation::Annotation::from_values(&object.values);
            let keep: &[(usize, &str)] = match annotation.as_ref().map(|a| a.kind) {
                Some(Kind::Component) => {
                    let rows: &[(usize, &str)] = &[
                        (types::annotation::TEXT, "component_shape"),
                        (types::annotation::OFFSET, "component_size"),
                        (types::annotation::ROTATION, "component_turn"),
                        (types::annotation::WRAP, "component_spacing"),
                    ];
                    // One that stands alone has no spacing.
                    let alone = annotation.as_ref().is_some_and(|a| a.anchors.len() < 2);
                    &rows[..rows.len() - usize::from(alone)]
                }
                Some(Kind::Dimension) => {
                    let rows: &[(usize, &str)] = &[
                        (types::annotation::STYLE, "style"),
                        (types::annotation::TEXT, "override_text"),
                        (types::annotation::HOLD, "dimension_hold"),
                    ];
                    // An angle or a radius keeps nothing.
                    let straight = annotation
                        .as_ref()
                        .is_some_and(archbuilder_model::hold::can_hold);
                    &rows[..rows.len() - usize::from(!straight)]
                }
                Some(Kind::Text) => &[
                    (types::annotation::TEXT, "text"),
                    (types::annotation::WRAP, "wrap"),
                ],
                Some(Kind::Tag) => &[
                    (types::annotation::SHAPE, "tag_shape"),
                    (types::annotation::TEXT, "tag_says"),
                ],
                Some(Kind::Matchline) => &[(types::annotation::TEXT, "text")],
                Some(Kind::TravelPath) => &[(types::annotation::OFFSET, "travel_width")],
                Some(Kind::Line) => &[(types::annotation::OFFSET, "line_weight")],
                Some(Kind::PlanRegion) => &[
                    (types::annotation::OFFSET, "region_cut"),
                    (types::annotation::WRAP, "region_below"),
                ],
                _ => &[],
            };
            let (mut kept_fields, mut kept_values) = (Vec::new(), Vec::new());
            for (at, name) in keep {
                if let (Some(decl), Some(value)) = (fields.get(*at), values.get(*at)) {
                    let mut decl = decl.clone();
                    (*name).clone_into(&mut decl.name);
                    let mut value = value.clone();
                    // Millimeters on paper, whatever the units of the project are.
                    if *name == "line_weight" {
                        decl = FieldDecl::new(*name, ValueType::F64);
                        value = annotation.as_ref().map(|a| Value::F64(a.offset));
                    }
                    kept_fields.push(decl);
                    kept_values.push(value);
                }
            }
            fields = kept_fields;
            values = kept_values;
            // Absent, the outline is the box.
            if fields.first().is_some_and(|f| f.name == "tag_shape")
                && let Some(slot @ None) = values.first_mut()
            {
                *slot = Some(Value::Enum(0));
            }
            if fields.last().is_some_and(|f| f.name == "dimension_hold")
                && let Some(slot @ None) = values.last_mut()
            {
                *slot = Some(Value::Enum(0));
            }
            // The name of the shape; another shape is another component.
            if let (Some("component_shape"), Some(Some(Value::String(key)))) =
                (fields.first().map(|f| f.name.as_str()), values.first_mut())
            {
                *key = label(&format!("{SHAPE_NAME}{key}"));
                read_only.push("component_shape".to_owned());
            }
        }
        // The building's base elevation has no effect yet: the levels carry the elevations.
        BUILDING => read_only.push("elevation".to_owned()),
        _ => {}
    }
    parameter_rows(
        snapshot,
        key,
        object,
        &mut fields,
        &mut values,
        &mut read_only,
    );
    material_row(snapshot, (key, object), &mut fields, &mut values);
    phase_rows(snapshot, &mut fields, &mut values, &mut read_only);
    // Every element shows its pinned flag last, whatever the arms above kept of its record.
    if let Some(at) = types::pinned_slot(key)
        && !fields.iter().any(|f| f.name == "pinned")
        && let Some(decl) = decl.schema.fields.get(at)
    {
        fields.push(decl.clone());
        values.push(object.values.get(at).cloned().flatten());
    }
    if matches!(key, types::PLAN_VIEW | types::MODEL_VIEW) {
        view_rows(snapshot, object, &mut fields, &mut values, &mut read_only);
    }
    // What the application keeps for itself is not a property to read or change.
    for (_, name) in KEPT.iter().filter(|(kind, _)| *kind == key) {
        if let Some(at) = fields.iter().position(|f| f.name == *name) {
            fields.remove(at);
            if at < values.len() {
                values.remove(at);
            }
        }
    }
    Some(Shown {
        key: key.to_owned(),
        fields,
        values,
        read_only,
    })
}

/// The names an element can take its material from: none, then every material of the document and
/// every name an element or a layer uses, in name order.
fn material_choices(snapshot: &Snapshot) -> Vec<String> {
    use archbuilder_model::material::{Library, used_names};
    let mut names: std::collections::BTreeMap<String, String> = used_names(snapshot)
        .into_iter()
        .map(|n| (archbuilder_model::names::fold(&n), n))
        .collect();
    for (_, m) in Library::of(snapshot).iter() {
        names.insert(archbuilder_model::names::fold(&m.name), m.name.clone());
    }
    std::iter::once(MATERIAL_NONE.to_owned())
        .chain(names.into_values())
        .collect()
}

/// The one material of an element as a choice among [`material_choices`].
fn material_row(
    snapshot: &Snapshot,
    (key, object): (&str, &Object),
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
) {
    let Some(at) = types::material_slot(key) else {
        return;
    };
    for name in ["material", "part_materials"] {
        if let Some(shown) = fields.iter().position(|f| f.name == name) {
            fields.remove(shown);
            if shown < values.len() {
                values.remove(shown);
            }
        }
    }
    let own = types::text(&object.values, at).unwrap_or_default();
    let choices = material_choices(snapshot);
    let mut row = |field: &str, own: &str| {
        let current = (0_u32..)
            .zip(&choices)
            .find(|(_, name)| archbuilder_model::names::same(name, own))
            .map_or(0, |(code, _)| code);
        let variants = (0_u32..)
            .zip(&choices)
            .map(|(code, name)| arc_doc::EnumVariant::new(name, code))
            .collect();
        fields.push(FieldDecl::new(field, ValueType::Enum(variants)).in_aspect("data"));
        values.push(Some(Value::Enum(current)));
    };
    row("material", own);
    if key != types::COMPONENT {
        return;
    }
    // One row for each part, by the material slots of the family; a single slot is the whole.
    let slots: std::collections::BTreeSet<String> =
        archbuilder_model::family::loaded::Component::of(object)
            .and_then(|c| archbuilder_model::family::loaded::place(snapshot, &c).ok())
            .into_iter()
            .flat_map(|p| p.solids)
            .map(|s| s.material)
            .collect();
    let text = types::text(&object.values, types::component::PART_MATERIALS).unwrap_or_default();
    let parts = archbuilder_model::material::parts_of(text);
    for slot in slots.iter().filter(|_| slots.len() > 1) {
        let own = parts.iter().find(|(p, _)| p == slot).map_or("", |p| p.1);
        row(&format!("{PART_MATERIAL}{slot}"), own);
    }
}

/// The grid edit `intent` with the name of the chosen material in place of its number.
/// The material of a part is one edit for each component, as each keeps the other parts.
fn material_edits(mut intent: Intent, snapshot: &Snapshot) -> Vec<Intent> {
    let field = intent.params.get("field").and_then(|f| f.as_str());
    let part = field.and_then(|f| f.strip_prefix(PART_MATERIAL));
    if intent.command != PROPERTY_SET || (part.is_none() && field != Some("material")) {
        return vec![intent];
    }
    let part = part.map(str::to_owned);
    let chosen = intent
        .params
        .get("value")
        .and_then(serde_json::Value::as_u64);
    if let Some(code) = chosen.and_then(|c| usize::try_from(c).ok()) {
        let name = material_choices(snapshot)
            .into_iter()
            .nth(code)
            .filter(|_| code > 0)
            .unwrap_or_default();
        intent = intent.with("value", name);
    }
    let Some(part) = part else {
        return vec![intent];
    };
    let name = intent.params.get("value").and_then(|v| v.as_str());
    let name = name.unwrap_or_default();
    let objects = intent.params.get("objects").and_then(|o| o.as_array());
    objects
        .into_iter()
        .flatten()
        .filter_map(|id| {
            let object = spatial::get(snapshot, id.as_str()?.parse().ok()?)?;
            let text = types::text(&object.values, types::component::PART_MATERIALS);
            Some(
                Intent::new(PROPERTY_SET)
                    .with("objects", vec![id.clone()])
                    .with("field", "part_materials")
                    .with(
                        "value",
                        archbuilder_model::material::with_part(
                            text.unwrap_or_default(),
                            &part,
                            name,
                        ),
                    ),
            )
        })
        .collect()
}

/// The phases of an element as read-only names (the phases panel changes them); nothing in a
/// document without phases.
fn phase_rows(
    snapshot: &Snapshot,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    let phases = archbuilder_model::phase::all(snapshot);
    // The design option too: the phases panel changes it.
    if let Some(at) = fields.iter().position(|f| f.name == "option") {
        fields.remove(at);
        let value = (at < values.len()).then(|| values.remove(at)).flatten();
        if let Some(Value::Reference(id)) = value {
            let name = spatial::get(snapshot, id)
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                .unwrap_or_default();
            fields.push(text_field("option"));
            values.push(Some(Value::String(name)));
            read_only.push("option".to_owned());
        }
    }
    for name in ["phase_created", "phase_demolished"] {
        let Some(at) = fields.iter().position(|f| f.name == name) else {
            continue;
        };
        fields.remove(at);
        let value = (at < values.len()).then(|| values.remove(at)).flatten();
        if phases.is_empty() {
            continue;
        }
        let shown = match value {
            Some(Value::Reference(id)) => phases
                .iter()
                .find(|p| p.id == id)
                .map_or_else(String::new, |p| p.name.clone()),
            _ => String::new(),
        };
        fields.push(text_field(name));
        values.push(Some(Value::String(shown)));
        read_only.push(name.to_owned());
    }
}

/// The row of a layer of an underlay: whether it is drawn. Its label is the name after the colon.
const UNDERLAY_LAYER: &str = "underlay_layer:";
/// The choice of no material of its own: that of the section, or the color of the kind.
const MATERIAL_NONE: &str = "material_none";
/// Before the material slot of a part of a component.
const PART_MATERIAL: &str = "part_material:";
/// Before the key of the shape of a detail component whose name is asked for.
const SHAPE_NAME: &str = "component_shape:";
/// The most layers of an underlay with a row; `archbuilder.underlay.set` takes every one.
const MAX_LAYER_ROWS: usize = 300;

/// Adds what the pad or road `id` moves in all terrains.
fn earthwork_rows(snapshot: &Snapshot, id: arc_base::ObjectId, rows: &mut Vec<(&str, String)>) {
    let mut sum = archbuilder_model::topo::Earthwork::default();
    for terrain in spatial::objects(snapshot, types::TERRAIN) {
        let Ok(graded) = archbuilder_model::topo::graded(snapshot, &terrain) else {
            continue;
        };
        for (_, work) in graded.earthwork.iter().filter(|(p, _)| *p == id) {
            sum.cut += work.cut;
            sum.fill += work.fill;
            sum.back += work.back;
        }
    }
    rows.push(("earth_cut", format!("{:.2} m³", sum.cut)));
    rows.push(("earth_fill", format!("{:.2} m³", sum.fill)));
    if sum.back > 0.0 {
        rows.push(("earth_back", format!("{:.2} m³", sum.back)));
    }
}

/// The rows of an underlay in place of its stored lists: the storey it is shown on, whether every
/// plan shows it, and each layer. Edits are `archbuilder.underlay.set` ([`underlay_edits`]).
fn underlay_rows(
    snapshot: &Snapshot,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    use archbuilder_model::underlay;
    for name in ["hidden_layers", "storey", "page", "kind", "hash"] {
        if let Some(at) = fields.iter().position(|f| f.name == name) {
            fields.remove(at);
            if at < values.len() {
                values.remove(at);
            }
        }
    }
    if let Some(scale) = fields.iter_mut().find(|f| f.name == "scale") {
        "underlay_scale".clone_into(&mut scale.name);
    }
    if let Some(page @ Some(_)) = object.values.get(types::underlay::PAGE) {
        fields.push(FieldDecl::new("underlay_page", ValueType::I64).in_aspect("data"));
        values.push(page.clone());
    }
    let storey = match object.values.get(types::underlay::STOREY) {
        Some(Some(Value::Reference(id))) => {
            spatial::get(snapshot, *id).and_then(|s| types::text(&s.values, 0).map(str::to_owned))
        }
        _ => None,
    };
    let mut flag = |name: String, on: bool| {
        fields.push(FieldDecl::new(name, ValueType::Bool).in_aspect("data"));
        values.push(Some(Value::Bool(on)));
    };
    flag("underlay_everywhere".to_owned(), storey.is_none());
    let hidden = underlay::hidden_layers(&object.values);
    let drawing = underlay::drawing(&object.values).unwrap_or_default();
    for layer in drawing.layers.iter().take(MAX_LAYER_ROWS) {
        flag(
            format!("{UNDERLAY_LAYER}{layer}"),
            !hidden.contains(&layer.as_str()),
        );
    }
    if let Some(storey) = storey {
        fields.push(text_field("underlay_storey"));
        values.push(Some(Value::String(storey)));
        read_only.push("underlay_storey".to_owned());
    }
}

/// The rows of a 3D model from a file: how long its unit is, which axis is up and how large it
/// is with them. Another link has none of them.
fn model_rows(
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    if types::text(&object.values, types::link::KIND) != Some(archbuilder_model::link::MODEL) {
        for name in ["scale", "y_up"] {
            if let Some(at) = fields.iter().position(|f| f.name == name) {
                fields.remove(at);
                if at < values.len() {
                    values.remove(at);
                }
            }
        }
        return;
    }
    if let Some(scale) = fields.iter_mut().find(|f| f.name == "scale") {
        "model_unit".clone_into(&mut scale.name);
    }
    if let Some((lo, hi)) = archbuilder_model::link::bounds(&object.values) {
        values.resize(fields.len(), None);
        fields.push(text_field("model_size"));
        let [x, y, z] = [0, 1, 2].map(|i: usize| hi[i] - lo[i]);
        values.push(Some(Value::String(format!("{x:.2} × {y:.2} × {z:.2} m"))));
        read_only.push("model_size".to_owned());
    }
}

/// The commands that make the grid edit `intent` of links: a new path reads the file there, any
/// other field is edited as it is.
#[must_use]
pub fn link_edits(intent: &Intent) -> Vec<Intent> {
    let of = |key: &str| intent.params.get(key);
    let field = of("field").and_then(|f| f.as_str());
    if field == Some("model_unit") {
        let mut stored = intent.clone();
        stored.params.insert("field".into(), "scale".into());
        return vec![stored];
    }
    if field != Some("path") {
        return vec![intent.clone()];
    }
    let objects = of("objects").and_then(|o| o.as_array());
    objects
        .into_iter()
        .flatten()
        .map(|id| {
            Intent::new(archbuilder_io::link::LINK_RELOAD)
                .with("link", id.clone())
                .with("path", of("value").cloned().unwrap_or_default())
        })
        .collect()
}

/// The commands that make the grid edit `intent` of underlays: a layer or the plans they are shown
/// in by `archbuilder.underlay.set`, the factor by the field it stands for, any other field as it
/// is. `storey` is that of the open plan, which an underlay taken from every plan stays in.
#[must_use]
pub fn underlay_edits(
    intent: &Intent,
    snapshot: &Snapshot,
    storey: Option<arc_base::ObjectId>,
) -> Vec<Intent> {
    use archbuilder_io::underlay::{UNDERLAY_RELOAD, UNDERLAY_SET};
    let params = &intent.params;
    let field = params.get("field").and_then(|f| f.as_str()).unwrap_or("");
    let on = params.get("value").and_then(serde_json::Value::as_bool);
    if field == "underlay_scale" {
        let mut stored = intent.clone();
        stored.params.insert("field".into(), "scale".into());
        return vec![stored];
    }
    let layer = field.strip_prefix(UNDERLAY_LAYER);
    if layer.is_none() && !["underlay_everywhere", "underlay_page"].contains(&field) {
        return vec![intent.clone()];
    }
    let objects = params.get("objects").and_then(|o| o.as_array());
    objects
        .into_iter()
        .flatten()
        .filter_map(|id| {
            if field == "underlay_page" {
                let page = params.get("value").cloned().unwrap_or_default();
                let reload = Intent::new(UNDERLAY_RELOAD).with("underlay", id.clone());
                return Some(reload.with("page", page));
            }
            let set = Intent::new(UNDERLAY_SET).with("underlay", id.clone());
            let Some(layer) = layer else {
                return Some(if on? {
                    set.with("everywhere", true)
                } else {
                    set.with("storey", storey?.to_string())
                });
            };
            let object = spatial::get(snapshot, id.as_str()?.parse().ok()?)?;
            let mut hidden = archbuilder_model::underlay::hidden_layers(&object.values);
            hidden.retain(|name| *name != layer);
            if !on? {
                hidden.push(layer);
            }
            Some(set.with("hidden", serde_json::json!(hidden)))
        })
        .collect()
}

/// The field of a parameter's value shows its formula after `=`; this one shows what it gives.
const PARAMETER_RESULT: &str = "parameter_value:";

/// The label of a parameter row (`parameter:<identifier>`): the parameter's display name; of its
/// result row, the name marked as the value.
fn parameter_label(snapshot: &Snapshot, localize: &dyn Localize, name: &str) -> Option<String> {
    const VALUE: Message = Message {
        message_id: "ab-prop-parameter-value",
    };
    let (identifier, result) = match name.strip_prefix(PARAMETER_FIELD) {
        Some(i) => (i, false),
        None => (name.strip_prefix(PARAMETER_RESULT)?, true),
    };
    let shown = archbuilder_model::parameter::all(snapshot)
        .into_iter()
        .find(|p| p.identifier == identifier)
        .map_or_else(|| identifier.to_owned(), |p| p.name);
    if !result {
        return Some(shown);
    }
    Some(
        localize
            .message(
                VALUE.message_id,
                &[("name", arc_base::error::Value::Text(shown.clone()))],
            )
            .unwrap_or(shown),
    )
}

/// A number with at most six decimals, without trailing zeros.
fn short(v: f64) -> String {
    let text = format!("{v:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A parameter value as the grid shows it: lengths in the project's unit, areas, volumes and
/// angles with their unit, the rest as they are.
fn parameter_text(snapshot: &Snapshot, data: DataType, value: &Evaluated) -> String {
    match value {
        Evaluated::Number(v) => match data {
            DataType::Length => {
                archbuilder_model::units::length_text(*v, spatial::length_unit(snapshot), '.')
            }
            DataType::Area => format!("{} m²", short(*v)),
            DataType::Volume => format!("{} m³", short(*v)),
            DataType::Angle => format!("{}°", short(v.to_degrees())),
            _ => short(*v),
        },
        Evaluated::Bool(b) => b.to_string(),
        Evaluated::Text(t) => t.clone(),
    }
}

/// The project parameters of `object` as rows grouped by the parameters' groups: a value or
/// `=formula` that edits through `archbuilder.property.set`, and for a formula a read-only row
/// with what it gives. A value set on the type is read-only on the element. The stored list
/// itself is not shown.
/// The family parameters of a placed component or hosted instance, one row each: the instance's
/// own value (a formula with its `=`, or a literal) for an instance parameter, edited through
/// `archbuilder.property.set` as `value.<key>`; the type's value for a type parameter, read-only.
fn family_value_rows(
    snapshot: &Snapshot,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    use archbuilder_model::family::def::Scope;
    use archbuilder_model::family::loaded::{Component, FamilyInsert, resolve, resolve_insert};
    let found = match spatial::type_of(snapshot, object.id).as_deref() {
        Some(archbuilder_model::types::COMPONENT) => {
            Component::of(object).and_then(|c| resolve(snapshot, &c).ok().map(|r| (r, c.values)))
        }
        Some(types::FAMILY_INSERT) => FamilyInsert::of(object)
            .and_then(|f| resolve_insert(snapshot, &f).ok().map(|r| (r, f.values))),
        _ => None,
    };
    let Some((resolved, own)) = found else {
        return;
    };
    // The keyed list of the instance's values is shown as the rows below.
    if let Some(at) = fields.iter().position(|f| f.name == "values") {
        fields.remove(at);
        if at < values.len() {
            values.remove(at);
        }
    }
    // The type is named as the list of components names it, not by its identifier.
    if let Some(at) = fields.iter().position(|f| f.name == "family_type")
        && let Some(slot) = values.get_mut(at)
    {
        let family = archbuilder_model::family::loaded::families(snapshot)
            .into_iter()
            .find(|f| f.record == resolved.ty.family)
            .map(|f| f.name)
            .unwrap_or_default();
        *slot = Some(Value::String(format!("{family}: {}", resolved.ty.name)));
        if let Some(field) = fields.get_mut(at) {
            *field = FieldDecl::new("family_name", ValueType::String).in_aspect("identity");
        }
        read_only.push("family_name".to_owned());
    }
    for p in &resolved.definition.parameters {
        let name = format!("{FAMILY_VALUE_FIELD}{}", p.key);
        let text = match p.scope {
            Scope::Instance => own
                .get(&p.key)
                .map(|stored| stored_text(snapshot, p.data, stored)),
            Scope::Type => resolved
                .ty
                .values
                .get(&p.key)
                .map(|stored| stored_text(snapshot, p.data, stored)),
        };
        fields.push(
            FieldDecl::new(&name, ValueType::String)
                .optional()
                .in_aspect("parameters"),
        );
        values.push(Some(Value::String(text.unwrap_or_default())));
        if p.scope != Scope::Instance {
            read_only.push(name);
        }
    }
}

/// The text of a stored parameter value: `=formula`, or the literal as the grid shows it.
fn stored_text(snapshot: &Snapshot, data: DataType, stored: &Stored) -> String {
    match stored.formula() {
        Some(f) => format!("={}", f.text()),
        None => match stored {
            Stored::Literal(e) => parameter_text(snapshot, data, e),
            Stored::Formula(_) => String::new(),
        },
    }
}

fn parameter_rows(
    snapshot: &Snapshot,
    key: &str,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    use archbuilder_model::parameter;
    if let Some(at) = fields.iter().position(|f| f.name == "parameters") {
        fields.remove(at);
        if at < values.len() {
            values.remove(at);
        }
    }
    if parameter::field_at(snapshot, key).is_none() {
        return;
    }
    let variables = archbuilder_model::variable::evaluate(snapshot).unwrap_or_default();
    // A document whose values do not evaluate (one from a newer build) shows no rows; the
    // commands refuse to leave one in that state.
    let rows = parameter::evaluate(snapshot, object, &variables).unwrap_or_default();
    for row in rows {
        let p = &row.parameter;
        let aspect = if p.group.is_empty() {
            "parameters"
        } else {
            p.group.as_str()
        };
        let name = format!("{PARAMETER_FIELD}{}", p.identifier);
        let formula = row.stored.as_ref().and_then(Stored::formula);
        let text = match formula {
            Some(f) => format!("={}", f.text()),
            None if row.source == parameter::Source::Unset => String::new(),
            None => parameter_text(snapshot, p.data, &row.value),
        };
        fields.push(
            FieldDecl::new(&name, ValueType::String)
                .optional()
                .in_aspect(aspect),
        );
        values.push(Some(Value::String(text)));
        if !p.set_on(key) {
            read_only.push(name);
        }
        if formula.is_some() {
            let result = format!("{PARAMETER_RESULT}{}", p.identifier);
            fields.push(
                FieldDecl::new(&result, ValueType::String)
                    .optional()
                    .in_aspect(aspect),
            );
            values.push(Some(Value::String(parameter_text(
                snapshot, p.data, &row.value,
            ))));
            read_only.push(result);
        }
    }
}

/// The rows of a column or beam: the section and top level by name (both editable), the floor a
/// column reaches and the derived length, volume, mass and section area.
fn structure_rows(
    snapshot: &Snapshot,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    let named = |value: &Option<Value>| match value {
        Some(Value::Reference(id)) => {
            spatial::get(snapshot, *id).and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        }
        _ => None,
    };
    if spatial::type_of(snapshot, object.id).as_deref() == Some(types::BEAM_SYSTEM) {
        // The frame of a roof or a wall follows it; other beam systems have a boundary.
        let framed = archbuilder_model::timber::of(&object.values).is_some();
        let left_out: &[&str] = if framed {
            &[
                "boundary",
                "direction",
                "rule",
                "spacing",
                "count",
                "z",
                "both_ways",
            ]
        } else {
            &["host", "second_section", "third_section"]
        };
        let mut kept = fields.iter().map(|f| !left_out.contains(&f.name.as_str()));
        values.retain(|_| kept.next().unwrap_or(true));
        fields.retain(|f| !left_out.contains(&f.name.as_str()));
    }
    for (field, value) in fields.iter_mut().zip(values.iter_mut()) {
        if matches!(
            field.name.as_str(),
            "section"
                | "second_section"
                | "third_section"
                | "host"
                | "web_section"
                | "top_level"
                | "top_host"
                | "under_column"
                | "under_wall"
                | "path"
                | "boundary"
        ) {
            if matches!(
                field.name.as_str(),
                "top_host" | "under_column" | "under_wall" | "path" | "boundary" | "host"
            ) {
                read_only.push(field.name.clone());
            }
            let text = Value::String(named(value).unwrap_or_default());
            *field = text_field(&field.name);
            *value = Some(text);
        }
    }
    let body = archbuilder_model::structural::body(snapshot, object);
    let b = body.as_ref();
    for (name, value) in [
        ("member_length", b.map(|b| format!("{:.3} m", b.length))),
        (
            "section_area",
            b.map(|b| format!("{:.1} cm²", b.area * 1e4)),
        ),
        ("member_volume", b.map(|b| format!("{:.4} m³", b.volume))),
        ("member_mass", b.map(|b| format!("{:.1} kg", b.mass()))),
    ] {
        fields.push(text_field(name));
        values.push(value.map(Value::String));
        read_only.push(name.to_owned());
    }
}

/// The glass of a roof or the cladding of a wall: the choice among the curtain wall types, the
/// distance of a cladding, and the panels and bars that derive from them. A curtain wall has none.
fn skin_rows(
    snapshot: &Snapshot,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    use archbuilder_model::{curtain, skin};
    let wall = spatial::type_of(snapshot, object.id).as_deref() == Some(WALL);
    if wall && curtain::is_curtain(snapshot, object) {
        return;
    }
    let own = skin::type_id(snapshot, object);
    let all = archbuilder_commands::curtain::all_types(snapshot);
    let mut variants = vec![arc_doc::EnumVariant::new("skin_none", 0)];
    let mut current = 0;
    for (code, id) in (1_u32..).zip(&all) {
        let Some(t) = spatial::get(snapshot, *id) else {
            continue;
        };
        variants.push(arc_doc::EnumVariant::new(et::name(&t), code));
        if own == Some(*id) {
            current = code;
        }
    }
    fields.push(FieldDecl::new("skin", ValueType::Enum(variants)).in_aspect("geometry"));
    values.push(Some(Value::Enum(current)));
    if own.is_none() {
        return;
    }
    if wall {
        fields.push(
            FieldDecl::new("skin_gap", ValueType::Quantity(Dimension::LENGTH))
                .optional()
                .in_aspect("geometry"),
        );
        values.push(Some(types::length(skin::gap(&object.values))));
    }
    let us = spatial::unit_settings(snapshot);
    let made = skin::Skin::of(snapshot, object).unwrap_or_default();
    for (name, value) in [
        (
            "skin_panels",
            format!("{} / {}", made.panels, us.area_text(made.area, '.')),
        ),
        ("skin_bars", us.length_text(made.bars, '.')),
    ] {
        fields.push(text_field(name));
        values.push(Some(Value::String(value)));
        read_only.push(name.to_owned());
    }
}

/// The rows of a roof: its type, base offset and overhang, one slope for its sloped edges, then
/// each edge (whether it slopes, its slope, its own overhang), and what derives from it.
fn roof_rows(
    (snapshot, label): (&Snapshot, &dyn Fn(&str) -> String),
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    use archbuilder_model::types::roof as rf;
    let derived = archbuilder_model::roof::Derived::of(snapshot, object).ok();
    let roof = archbuilder_model::roof::Roof::from_values(&object.values);
    let kept = archbuilder_model::roof::Roof::kept_slopes(&object.values);
    let us = spatial::unit_settings(snapshot);
    let text = |a: f64| us.slope_text(a, '.');
    let (decls, vals) = (fields.clone(), values.clone());
    let order = [rf::NAME, rf::THICKNESS, rf::BASE_OFFSET, rf::OVERHANG];
    *fields = order
        .iter()
        .filter_map(|k| decls.get(*k).cloned())
        .collect();
    *values = order.iter().filter_map(|k| vals.get(*k).cloned()).collect();
    with_type(
        (snapshot, label),
        TypeKind::Roof,
        object,
        fields,
        values,
        read_only,
    );
    skin_rows(snapshot, object, fields, values, read_only);
    // One slope when the sloped edges share it, else a note that they differ.
    let slopes: Vec<f64> = roof
        .iter()
        .flat_map(|r| r.edges.iter().filter_map(|e| e.slope))
        .collect();
    let shared = slopes
        .first()
        .copied()
        .filter(|a| slopes.iter().all(|b| (a - b).abs() < 1e-9));
    fields.push(FieldDecl::new("roof_slope", ValueType::String).in_aspect("geometry"));
    values.push(Some(Value::String(
        shared.map_or_else(|| label("roof_slopes_mixed"), text),
    )));
    let length = |name: String| {
        FieldDecl::new(&name, ValueType::Quantity(Dimension::LENGTH))
            .optional()
            .in_aspect("geometry")
    };
    for (k, edge) in roof.iter().flat_map(|r| r.edges.iter().enumerate()) {
        fields.push(
            FieldDecl::new(format!("roof_edge_sloped_{k}"), ValueType::Bool).in_aspect("geometry"),
        );
        values.push(Some(Value::Bool(edge.slope.is_some())));
        let slope = edge.slope.or_else(|| kept.get(k).copied());
        fields.push(
            FieldDecl::new(format!("roof_edge_slope_{k}"), ValueType::String).in_aspect("geometry"),
        );
        values.push(slope.map(|a| Value::String(text(a))));
        fields.push(length(format!("roof_edge_overhang_{k}")));
        // The overhang the edge has: its own, else the roof's.
        values
            .push(Some(types::length(edge.overhang.unwrap_or_else(|| {
                roof.as_ref().map_or(0.0, |r| r.overhang)
            }))));
    }
    let storey = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .and_then(|s| types::text(&s.values, storey::NAME).map(str::to_owned));
    let attached = spatial::objects(snapshot, WALL)
        .iter()
        .filter(|w| archbuilder_model::wall::attachment(&w.values) == Some(object.id))
        .count();
    let follows: Vec<String> = roof
        .as_ref()
        .map(archbuilder_model::roof::Roof::walls)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|w| spatial::get(snapshot, w))
        .filter_map(|w| types::text(&w.values, 0).map(str::to_owned))
        .collect();
    for (name, value) in [
        ("roof_storey", storey),
        (
            "roof_area",
            derived
                .as_ref()
                .map(|d| us.area_text(d.surface.plan_area(), '.')),
        ),
        (
            "roof_top",
            derived
                .as_ref()
                .map(|d| us.length_text(d.surface.top(), '.')),
        ),
        ("roof_attached", Some(attached.to_string())),
        (
            "roof_follows",
            Some(follows.join(", ")).filter(|w| !w.is_empty()),
        ),
    ] {
        fields.push(text_field(name));
        values.push(value.map(Value::String));
        read_only.push(name.to_owned());
    }
}

/// The type choice of an instance of `kind`: the types of the kind in their order (the grid sends
/// the number, which `archbuilder.property.set` of `type` reads), and the instance's.
fn type_field(snapshot: &Snapshot, kind: TypeKind, object: &Object) -> (FieldDecl, Option<Value>) {
    let all = et::of_kind(snapshot, kind);
    let own = et::type_id(kind, &object.values);
    let variants = (0_u32..)
        .zip(&all)
        .map(|(code, t)| arc_doc::EnumVariant::new(et::name(t), code))
        .collect();
    let current = (0_u32..)
        .zip(&all)
        .find(|(_, t)| Some(t.id) == own)
        .map(|(code, _)| Value::Enum(code));
    (
        FieldDecl::new("type", ValueType::Enum(variants)).in_aspect("identity"),
        current,
    )
}

/// Puts the type choice of `object` second, after the name, and makes the fields its type
/// decides read-only; a choice among them shows its value's label as text.
fn with_type(
    (snapshot, label): (&Snapshot, &dyn Fn(&str) -> String),
    kind: TypeKind,
    object: &Object,
    fields: &mut Vec<FieldDecl>,
    values: &mut Vec<Option<Value>>,
    read_only: &mut Vec<String>,
) {
    for (field, value) in fields.iter_mut().zip(values.iter_mut()) {
        if !et::is_copied(kind, &field.name) {
            continue;
        }
        read_only.push(field.name.clone());
        if let (ValueType::Enum(variants), Some(Value::Enum(code))) = (&field.value_type, &*value) {
            let text = variants
                .iter()
                .find(|v| v.code == *code)
                .map(|v| label(&v.name))
                .unwrap_or_default();
            *field = FieldDecl::new(&field.name, ValueType::String).in_aspect(&field.aspect);
            *value = Some(Value::String(text));
        }
    }
    let (field, value) = type_field(snapshot, kind, object);
    let at = 1.min(fields.len());
    fields.insert(at, field);
    values.insert(at, value);
}

fn text_field(name: &str) -> FieldDecl {
    FieldDecl::new(name, ValueType::String)
        .optional()
        .in_aspect("data")
}

/// The `archbuilder.annotation.set` calls that make the grid edit `intent` (`objects`, `field`,
/// `value`, or `change` of the wrap width) of annotations: one per object, none for a row the
/// command has no parameter for.
#[must_use]
pub fn annotation_edits(intent: &Intent, snapshot: &Snapshot) -> Vec<Intent> {
    use archbuilder_model::annotation::{Annotation, Hold, Style, TagShape};
    let params = &intent.params;
    let value = params.get("value");
    let (name, value) = match (params.get("field").and_then(|f| f.as_str()), value) {
        (Some("style"), Some(v)) => {
            let style = v
                .as_u64()
                .and_then(|c| u32::try_from(c).ok())
                .and_then(|c| Style::ALL.iter().find(|s| s.code() == c))
                .map(|s| s.name());
            ("style", style.map(serde_json::Value::from))
        }
        (Some("tag_shape"), Some(v)) => {
            let shape = v
                .as_u64()
                .and_then(|c| u32::try_from(c).ok())
                .and_then(|c| TagShape::ALL.iter().find(|s| s.code() == c))
                .and_then(|s| s.name().strip_prefix("tag_"));
            ("shape", shape.map(serde_json::Value::from))
        }
        (Some("dimension_hold"), Some(v)) => {
            let hold = v
                .as_u64()
                .and_then(|c| u32::try_from(c).ok())
                .and_then(|c| Hold::ALL.iter().find(|s| s.code() == c))
                .and_then(|s| s.name().strip_prefix("hold_"));
            ("hold", hold.map(serde_json::Value::from))
        }
        // Emptied, the tag says what it says by itself.
        (Some("tag_says"), v) => (
            "text",
            Some(
                v.filter(|v| v.is_string())
                    .cloned()
                    .unwrap_or_else(|| "".into()),
            ),
        ),
        (Some("text" | "override_text"), Some(v)) => ("text", v.is_string().then(|| v.clone())),
        (Some("wrap" | "region_below" | "component_spacing"), v) => {
            ("wrap", v.filter(|v| v.is_number()).cloned())
        }
        (Some("component_turn"), v) => ("rotation", v.filter(|v| v.is_number()).cloned()),
        (Some("region_cut" | "component_size" | "travel_width" | "line_weight"), v) => {
            ("offset", v.filter(|v| v.is_number()).cloned())
        }
        _ => return Vec::new(),
    };
    let Some(objects) = params.get("objects").and_then(|o| o.as_array()) else {
        return Vec::new();
    };
    let change = params.get("change").and_then(serde_json::Value::as_f64);
    objects
        .iter()
        .filter_map(|id| {
            let value = match change {
                // A note that does not wrap counts from nothing; the command checks the range.
                Some(change) if name == "wrap" => {
                    let object = spatial::get(snapshot, id.as_str()?.parse().ok()?)?;
                    let note = Annotation::from_values(&object.values)?;
                    serde_json::Value::from(note.wrap.unwrap_or(0.0) + change)
                }
                Some(change) if name == "rotation" => {
                    let object = spatial::get(snapshot, id.as_str()?.parse().ok()?)?;
                    let component = Annotation::from_values(&object.values)?;
                    serde_json::Value::from(component.rotation + change)
                }
                Some(change) if name == "offset" => {
                    let object = spatial::get(snapshot, id.as_str()?.parse().ok()?)?;
                    let region = Annotation::from_values(&object.values)?;
                    serde_json::Value::from(region.offset + change)
                }
                _ => value.clone()?,
            };
            Some(
                Intent::new(archbuilder_commands::annotation::SET)
                    .with("annotation", id.clone())
                    .with(name, value),
            )
        })
        .collect()
}

/// Takes the row of the type out of `model`.
fn take_type(model: &mut PropertyModel) -> Option<PropertyRow> {
    model.categories.iter_mut().find_map(|c| {
        let at = c.rows.iter().position(|r| {
            r.name == "type" && !r.read_only && matches!(r.value_type, ValueType::Enum(_))
        })?;
        Some(c.rows.remove(at))
    })
}

/// What stands above the property grid: what is selected and its type.
struct Heading<'a> {
    icon: &'a str,
    title: &'a str,
    count: usize,
}

impl Heading<'_> {
    /// Draws the heading; the type when another one is chosen.
    fn show(
        &self,
        ui: &mut Ui,
        type_row: Option<&PropertyRow>,
        localize: &dyn Localize,
    ) -> Option<Value> {
        let t = arc_ui::theme::tokens(ui);
        let mut chosen = None;
        kit::padded(ui, |ui| {
            let title = ui.horizontal(|ui| {
                if let Some(image) = kit::icon(ui, self.icon, t.metrics.icon, t.colors.accent) {
                    ui.add(image);
                }
                let title = ui.label(arc_ui::fonts::title(self.title));
                if self.count > 1 {
                    kit::muted(ui, self.count.to_string());
                }
                title.id
            });
            let Some(row) = type_row else {
                return;
            };
            let ValueType::Enum(variants) = &row.value_type else {
                return;
            };
            let current = match &row.shown {
                Mixture::Value(Value::Enum(code)) => variants.iter().find(|v| v.code == *code),
                _ => None,
            };
            let text = match (&row.shown, current) {
                (Mixture::Mixed, _) => say(localize, &MIXED),
                (_, Some(v)) => v.name.clone(),
                _ => String::new(),
            };
            let _ = kit::combo("archbuilder-properties-type")
                .width(ui.available_width())
                .selected_text(text)
                .show_ui(ui, |ui| {
                    for v in variants {
                        let on = current.is_some_and(|c| c.code == v.code);
                        if ui.selectable_label(on, &v.name).clicked() && !on {
                            chosen = Some(Value::Enum(v.code));
                        }
                    }
                })
                .response
                .labelled_by(title.inner);
        });
        arc_ui::controls::line_below(ui.painter(), ui.min_rect(), &t);
        chosen
    }
}

/// What the selection is called in the choice at the top of the palette.
fn selection_name(
    snapshot: &Snapshot,
    localize: &dyn Localize,
    ids: &[arc_base::ObjectId],
) -> String {
    let kind = ids
        .first()
        .and_then(|id| spatial::type_of(snapshot, *id))
        .and_then(|key| kind_message(&key))
        .and_then(|id| localize.message(id, &[]))
        .unwrap_or_default();
    format!("{kind} ({})", ids.len())
}

/// The open view's name in the choice at the top of the palette.
fn view_name(snapshot: &Snapshot, localize: &dyn Localize, id: arc_base::ObjectId) -> String {
    let key = spatial::type_of(snapshot, id).unwrap_or_default();
    let shown = if key == STOREY {
        types::PLAN_VIEW
    } else {
        &key
    };
    let kind = kind_message(shown)
        .and_then(|m| localize.message(m, &[]))
        .unwrap_or_default();
    let name = spatial::get(snapshot, id)
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default();
    format!("{kind}: {name}")
}

/// The choice between what the palette follows and the open view.
fn view_switch(ui: &mut Ui, first: &str, second: &str, view: &mut bool) {
    kit::combo("archbuilder-properties-shows")
        .width(ui.available_width())
        .selected_text(if *view { second } else { first })
        .show_ui(ui, |ui| {
            ui.selectable_value(view, false, first);
            ui.selectable_value(view, true, second);
        });
}

const OWN_WINDOW: Message = Message {
    message_id: "ab-prop-own-window",
};
/// Where the palette opens in a window of its own: larger than its place beside the drawing.
const OWN_WINDOW_RECT: [f32; 4] = [120.0, 60.0, 640.0, 760.0];
const EDIT_TYPE: Message = Message {
    message_id: "ab-types-edit",
};

/// The scale of the one view shown (or of a storey's default view).
fn view_scale_row(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    snapshot: &Snapshot,
    id: arc_base::ObjectId,
) {
    let Some(object) = spatial::get(snapshot, id) else {
        return;
    };
    let scale = archbuilder_model::view::settings_of(snapshot, &object)
        .map(|v| v.scale)
        .or_else(|| archbuilder_model::model_view::effective(snapshot, &object).map(|v| v.scale));
    let Some(scale) = scale else {
        return;
    };
    let free = !archbuilder_model::graphics::controls(snapshot, &object, "scale");
    let localize = cx.localize;
    let chosen = kit::field(ui, &label_text(localize, "scale"), |ui, _| {
        // The view bar has the same choice for the same view.
        ui.push_id("ab-prop-scale", |ui| {
            crate::view_bar::scale_choice(ui, localize, snapshot, id, scale, free)
        })
        .inner
    });
    cx.actions.extend(chosen.into_iter().map(Action::Intent));
}

/// The property grid panel.
#[derive(Default)]
pub struct PropertiesPanel {
    grid: PropertyGrid,
    held: Option<Held>,
    /// The running tool and the selection the choice at the top belongs to, and whether it asks
    /// for the open view instead.
    switched: (Switch, bool),
}

/// What the choice at the top of the palette stands for.
type Switch = (Option<TypeKind>, Vec<arc_base::ObjectId>);

/// What the grid shows of a selection. Making it reads every object and derives its quantities, so
/// it is kept until the document, the selection or the language changes.
struct Held {
    snapshot: Snapshot,
    ids: Vec<arc_base::ObjectId>,
    default_view: Option<arc_base::ObjectId>,
    language: String,
    model: PropertyModel,
    /// The type, which stands above the categories.
    type_row: Option<PropertyRow>,
    first_key: String,
    count: usize,
    mixed: bool,
    /// An object with a quantity still being derived. It arrives without a change of the
    /// document, so this one object is asked again each frame.
    pending: Option<arc_base::ObjectId>,
}

/// Whether a value of `shown` is still being derived.
fn waits(shown: &Shown) -> bool {
    shown
        .values
        .iter()
        .any(|v| matches!(v, Some(Value::String(text)) if text == PENDING))
}

fn still_pending(
    snapshot: &Snapshot,
    id: arc_base::ObjectId,
    label_of: &dyn Fn(&str) -> String,
) -> bool {
    spatial::type_of(snapshot, id)
        .zip(spatial::get(snapshot, id))
        .and_then(|(key, object)| shown(snapshot, &key, &object, label_of))
        .is_some_and(|s| waits(&s))
}

/// The rows of `ids`; `None` when none of them has rows. The language is left empty.
fn gather(
    snapshot: &Snapshot,
    ids: &[arc_base::ObjectId],
    default_view: Option<arc_base::ObjectId>,
    label_of: &dyn Fn(&str) -> String,
) -> arc_base::Result<Option<Held>> {
    // A selected storey stands for its level, which the grid shows through it.
    let covered: std::collections::BTreeSet<arc_base::ObjectId> = ids
        .iter()
        .filter_map(|id| {
            spatial::get(snapshot, *id)
                .filter(|_| spatial::type_of(snapshot, *id).as_deref() == Some(STOREY))
        })
        .filter_map(|storey| spatial::level_of(snapshot, &storey))
        .map(|level| level.id)
        .collect();
    let mut items: Vec<(Shown, &arc_base::ObjectId)> = ids
        .iter()
        .filter(|id| !covered.contains(id))
        .filter_map(|id| {
            if default_view == Some(*id) {
                let storey = spatial::get(snapshot, *id)?;
                let settings = archbuilder_model::view::settings_of(snapshot, &storey)?;
                let object = Object::new(
                    *id,
                    storey.version,
                    arc_doc::Header {
                        owner: Some(*id),
                        ..arc_doc::Header::default()
                    },
                    settings.values(),
                );
                return Some((shown(snapshot, types::PLAN_VIEW, &object, label_of)?, id));
            }
            let key = spatial::type_of(snapshot, *id)?;
            let object = spatial::get(snapshot, *id)?;
            Some((shown(snapshot, &key, &object, label_of)?, id))
        })
        .collect();
    let Some(first_key) = items.first().map(|(s, _)| s.key.clone()) else {
        return Ok(None);
    };
    // One view's scale is a drop-down above the grid ([`view_scale_row`]).
    if let [(only, _)] = items.as_mut_slice()
        && matches!(only.key.as_str(), types::PLAN_VIEW | types::MODEL_VIEW)
        && let Some(at) = only.fields.iter().position(|f| f.name == "scale")
    {
        only.fields.remove(at);
        if at < only.values.len() {
            only.values.remove(at);
        }
    }
    let pending = items.iter().find(|(s, _)| waits(s)).map(|(_, id)| **id);
    let objects: Vec<PropertyObject<'_>> = items
        .iter()
        .map(|(s, id)| PropertyObject {
            id: **id,
            fields: &s.fields,
            values: &s.values,
            read_only: &s.read_only,
            overridden: &[],
        })
        .collect();
    let mut model = PropertyModel::build(&objects)?;
    let type_row = take_type(&mut model);
    Ok(Some(Held {
        snapshot: snapshot.clone(),
        ids: ids.to_vec(),
        default_view,
        language: String::new(),
        model,
        type_row,
        mixed: items.iter().any(|(s, _)| s.key != first_key),
        count: items.len(),
        first_key,
        pending,
    }))
}

impl Panel for PropertiesPanel {
    fn flush(&self) -> bool {
        true
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass over the selection and the grid"
    )]
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let (Some(view), Some(tab)) = (cx.view.as_deref(), cx.tab) else {
            return;
        };
        let Ok(tab) = cx.app.tab(tab) else {
            return;
        };
        let localize = cx.localize;
        let snapshot_for_labels = tab.document().snapshot();
        let label_of = |name: &str| {
            parameter_label(&snapshot_for_labels, localize, name)
                .unwrap_or_else(|| label_text(localize, name))
        };
        let snapshot = tab.document().snapshot();
        let mut selected = view.selection().to_vec();
        let running = cx.tab.and_then(crate::running::read);
        // A tool of one command, unless an element tool runs.
        let one = cx
            .tab
            .filter(|_| running.is_none())
            .and_then(crate::running::tool)
            .and_then(|t| Some((running_view::tool_heading(cx.localize, t.command)?, t)));
        let switch = (running.as_ref().map(|r| r.kind), selected.clone());
        if self.switched.0 != switch {
            self.switched = (switch, false);
        }
        // With nothing selected, or when asked for, the grid shows the open view.
        let storey_view: Vec<arc_base::ObjectId> = cx
            .tab
            .and_then(|t| {
                crate::plan_state::current_in(t, &snapshot)
                    .or_else(|| crate::plan_state::model_in(t, &snapshot))
            })
            .into_iter()
            .collect();
        // What is shown, and the button that gives the palette a larger window of its own.
        let first = match (&running, &one) {
            (Some(run), _) => Some(running_view::heading(cx.localize, run.kind)),
            (None, Some((heading, _))) => Some(heading.clone()),
            (None, None) if !selected.is_empty() => {
                Some(selection_name(&snapshot, cx.localize, &selected))
            }
            (None, None) => None,
        };
        let second = storey_view
            .first()
            .map(|id| view_name(&snapshot, cx.localize, *id));
        let own_window = say(cx.localize, &OWN_WINDOW);
        let tooled = running.is_some() || one.is_some();
        kit::padded(ui, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if kit::tool(ui, "external-link", &own_window, true).clicked() {
                        cx.actions.push(Action::Shell(ShellAction::FloatPanel(
                            crate::PROPERTIES.to_owned(),
                            OWN_WINDOW_RECT,
                        )));
                    }
                    match (&first, &second) {
                        (Some(first), Some(second)) => {
                            view_switch(ui, first, second, &mut self.switched.1);
                        }
                        (Some(first), None) if tooled => {
                            ui.label(arc_ui::fonts::title(first.clone()));
                        }
                        _ => {}
                    }
                });
            });
        });
        // The switch holds only while there is a view to switch to.
        let view_shown = self.switched.1 && second.is_some();
        if let Some(run) = running.filter(|_| !view_shown) {
            if let Some((kind, id)) = running_view::show(ui, cx, &mut self.grid, &snapshot, &run)
                && let Some(tab) = cx.tab
            {
                crate::type_panel::open_window(tab, kind, id);
            }
            return;
        }
        if let Some((_, tool)) = one.filter(|_| !view_shown) {
            running_view::show_tool(ui, cx, &mut self.grid, &snapshot, &tool);
            return;
        }
        if view_shown {
            selected.clear();
        }
        let open_view = if selected.is_empty() {
            storey_view
        } else {
            Vec::new()
        };
        // A storey shown as its default view: its settings are those of a new view, and the first
        // edit makes the view (`archbuilder.view.set`).
        let default_view = open_view
            .first()
            .copied()
            .filter(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(STOREY));
        let shown_ids = if open_view.is_empty() {
            selected.as_slice()
        } else {
            open_view.as_slice()
        };
        let held = self.held.take().filter(|h| {
            h.snapshot.ptr_eq(&snapshot)
                && h.ids == shown_ids
                && h.default_view == default_view
                && h.language == cx.language
                && h.pending
                    .is_none_or(|id| still_pending(&snapshot, id, &label_of))
        });
        let held = match held {
            Some(held) => held,
            None => match gather(&snapshot, shown_ids, default_view, &label_of) {
                Ok(Some(gathered)) => Held {
                    language: cx.language.to_owned(),
                    ..gathered
                },
                Ok(None) => {
                    let title = say(cx.localize, &EMPTY_TITLE);
                    kit::empty(ui, &title, &say(cx.localize, &EMPTY), None);
                    return;
                }
                Err(error) => {
                    cx.actions.push(Action::Error(error));
                    return;
                }
            },
        };
        let Held {
            model,
            type_row,
            first_key,
            count,
            mixed,
            ..
        } = &held;
        let (count, mixed) = (*count, *mixed);
        let kind = KINDS
            .iter()
            .find(|(k, _)| k == first_key)
            .map(|(_, m)| say(cx.localize, m))
            .unwrap_or_default();
        let title = if mixed {
            cx.localize
                .message(
                    OBJECTS.message_id,
                    &[(
                        "count",
                        arc_base::error::Value::Int(i64::try_from(count).unwrap_or(i64::MAX)),
                    )],
                )
                .unwrap_or_else(|| count.to_string())
        } else {
            kind
        };
        let head = Heading {
            icon: if mixed {
                "select"
            } else {
                kit::element_icon(first_key)
            },
            title: &title,
            count: if mixed { 1 } else { count },
        };
        let chosen = head.show(ui, type_row.as_ref(), cx.localize);
        // The one type of the selection: its picture, and the window that edits it.
        if !mixed
            && let Some((kind, Some(id))) = crate::tool_type::shown(&snapshot, shown_ids)
            && let Some(object) = spatial::get(&snapshot, id)
            && kind != TypeKind::Family
        {
            let edit = say(cx.localize, &EDIT_TYPE);
            kit::padded(ui, |ui| {
                ui.horizontal(|ui| {
                    let row = arc_ui::theme::tokens(ui).metrics.row_height;
                    let size = arc_ui::egui::Vec2::new(row * 2.0, row * 1.5);
                    picture::picture(ui, size, kind, &object, &snapshot);
                    if ui.button(edit).clicked()
                        && let Some(tab) = cx.tab
                    {
                        crate::type_panel::open_window(tab, kind, id);
                    }
                });
            });
        }
        let retyped = type_row
            .as_ref()
            .zip(chosen)
            .map(|(row, value)| model.edit(PROPERTY_SET, row, &value));
        let units = spatial::unit_settings(&snapshot).display_units();
        let localize = cx.localize;
        let label = |name: &str| {
            parameter_label(&snapshot, localize, name).unwrap_or_else(|| label_text(localize, name))
        };
        let context = GridContext {
            localize,
            label: &label,
            units: &units,
            decimal_separator: crate::labels::decimal_separator(cx.language),
            edit_command: PROPERTY_SET,
        };
        let grid = &mut self.grid;
        let note = if default_view.is_some() {
            Some(say(cx.localize, &DEFAULT_VIEW))
        } else {
            matches!(first_key.as_str(), BUILDING | LEVEL).then(|| say(cx.localize, &NOT_EDITABLE))
        };
        // A dimension that no longer measures what it keeps can be put right.
        let not_kept = shown_ids
            .first()
            .copied()
            .filter(|_| count == 1 && first_key == types::ANNOTATION)
            .filter(|id| {
                spatial::get(&snapshot, *id)
                    .and_then(|o| archbuilder_model::annotation::Annotation::from_values(&o.values))
                    .is_some_and(|a| archbuilder_model::hold::is_broken(&snapshot, &a))
            });
        let mut restore = None;
        let mut row = None;
        if count == 1
            && !mixed
            && matches!(first_key.as_str(), types::PLAN_VIEW | types::MODEL_VIEW)
            && let Some(id) = shown_ids.first()
        {
            view_scale_row(ui, cx, &snapshot, *id);
        }
        let intent = ScrollArea::vertical()
            .id_salt("archbuilder-properties")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let intent = grid.show(ui, model, &context);
                let shown = default_view.or_else(|| shown_ids.first().copied());
                if let Some(id) = shown.filter(|_| count == 1) {
                    row = crate::view_rows::show(ui, &snapshot, id, localize);
                }
                // Why some fields cannot be edited, under the grid and inside its scroll area.
                if let Some(note) = note {
                    kit::padded(ui, |ui| kit::muted(ui, note));
                }
                if let Some(id) = not_kept {
                    kit::padded(ui, |ui| {
                        kit::muted(ui, say(localize, &NOT_KEPT));
                        if ui.button(say(localize, &RESTORE)).clicked() {
                            restore = Some(
                                Intent::new(archbuilder_commands::hold::RESTORE)
                                    .with("annotations", vec![id.to_string()]),
                            );
                        }
                    });
                }
                intent
            })
            .inner;
        cx.actions
            .extend(restore.into_iter().chain(row).map(crate::shortcuts::action));
        if let Some(intent) = retyped.or(intent) {
            // An edit of a storey's default view sets the view, made by the same step.
            let intent = match default_view {
                Some(storey) => Intent::new(archbuilder_commands::view::VIEW_SET)
                    .with("view", storey.to_string())
                    .with(
                        "field",
                        intent.params.get("field").cloned().unwrap_or_default(),
                    )
                    .with(
                        "value",
                        intent.params.get("value").cloned().unwrap_or_default(),
                    ),
                None => intent,
            };
            let edits = material_edits(intent, &snapshot);
            let [intent] = edits.as_slice() else {
                cx.actions.extend(edits.into_iter().map(Action::Intent));
                return;
            };
            let intent = intent.clone();
            if let Some(edits) = dimension_edits(&intent) {
                cx.actions.extend(edits.into_iter().map(Action::Intent));
            } else if first_key == types::ANNOTATION && !mixed {
                cx.actions.extend(
                    annotation_edits(&intent, &snapshot)
                        .into_iter()
                        .map(Action::Intent),
                );
            } else if first_key == types::LINK && !mixed {
                cx.actions
                    .extend(link_edits(&intent).into_iter().map(|edit| {
                        // The controller reads the file in its folder.
                        if edit.command == archbuilder_io::link::LINK_RELOAD {
                            Action::Start(edit)
                        } else {
                            Action::Intent(edit)
                        }
                    }));
            } else if first_key == types::UNDERLAY && !mixed {
                let storey = cx
                    .tab
                    .and_then(|t| crate::plan_state::current_in(t, &snapshot))
                    .and_then(|view| spatial::get(&snapshot, view))
                    .and_then(|view| archbuilder_model::view::levels_of(&snapshot, &view))
                    .map(|(storey, ..)| storey);
                cx.actions
                    .extend(
                        underlay_edits(&intent, &snapshot, storey)
                            .into_iter()
                            .map(|edit| {
                                // A page is read from the file: the controller does it in its folder.
                                if edit.command == archbuilder_io::underlay::UNDERLAY_RELOAD {
                                    Action::Start(edit)
                                } else {
                                    Action::Intent(edit)
                                }
                            }),
                    );
            } else {
                cx.actions.push(Action::Intent(intent));
            }
        }
        self.held = Some(held);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use std::sync::Arc;

    use arc_command::{Invocation, Invoker, Permission, Session, Surface};
    use arc_doc::graph::Evaluators;
    use arc_doc::{Document, DocumentConfig};
    use serde_json::json;

    use super::*;

    #[test]
    fn parameters_show_as_rows_with_formulas_and_their_values() {
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        let registry = archbuilder_commands::registry().unwrap();
        let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
        let run = |command: &str, params: serde_json::Value| {
            Invoker::new(&registry)
                .invoke(&document, &session, Invocation::new(command, params))
                .unwrap()
                .value
        };
        run("archbuilder.project.new", json!({}));
        let wall = run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
        )["wall"]
            .as_str()
            .unwrap()
            .to_owned();
        run(
            "archbuilder.parameter.create",
            json!({"name": "Mark", "data_type": "number", "categories": [WALL],
                   "formula": "2 * 3", "group": "Marks"}),
        );
        run(
            "archbuilder.parameter.create",
            json!({"name": "Cost", "data_type": "number", "categories": [WALL], "scope": "type"}),
        );
        let snapshot = document.snapshot();
        let object = spatial::get(&snapshot, wall.parse().unwrap()).unwrap();
        let shown = shown(&snapshot, WALL, &object, &|n: &str| n.to_owned()).unwrap();
        let at = |name: &str| shown.fields.iter().position(|f| f.name == name);
        assert!(at("parameters").is_none());
        let mark = at("parameter:Mark").unwrap();
        assert_eq!(shown.fields[mark].aspect, "Marks");
        assert_eq!(shown.values[mark], Some(Value::String("=2 * 3".into())));
        let result = at("parameter_value:Mark").unwrap();
        assert_eq!(shown.values[result], Some(Value::String("6".into())));
        assert!(shown.read_only.contains(&"parameter_value:Mark".to_owned()));
        // A type-scope value is edited on the type, not on the wall.
        assert!(at("parameter:Cost").is_some());
        assert!(shown.read_only.contains(&"parameter:Cost".to_owned()));
        assert!(!shown.read_only.contains(&"parameter:Mark".to_owned()));
    }
}
