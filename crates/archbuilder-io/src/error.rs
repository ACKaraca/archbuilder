//! The error codes owned by `archbuilder-io`. Messages are in `locales/en-US/archbuilder-io.ftl`.

/// The error codes owned by `archbuilder-io`.
pub mod codes {
    use arc_base::{Category, ErrorCode};

    /// The document has no project, site and building to export.
    pub const NO_STRUCTURE: ErrorCode = ErrorCode {
        code: "ab.io.no_structure",
        category: Category::NotFound,
        message_id: "ab-io-no-structure",
    };
    /// The export command was given an empty path.
    pub const PATH_REQUIRED: ErrorCode = ErrorCode {
        code: "ab.io.path_required",
        category: Category::InvalidInput,
        message_id: "ab-io-path-required",
    };
    /// A mesh export of glTF asked for another unit than meters.
    pub const MESH_UNIT_UNSUPPORTED: ErrorCode = ErrorCode {
        code: "ab.io.mesh_unit_unsupported",
        category: Category::InvalidInput,
        message_id: "ab-io-mesh-unit-unsupported",
    };
    /// A mesh export has no element with a body to write.
    pub const MESH_EMPTY: ErrorCode = ErrorCode {
        code: "ab.io.mesh_empty",
        category: Category::NotFound,
        message_id: "ab-io-mesh-empty",
    };
    /// The mesh format is neither named nor given by the file extension.
    pub const MESH_FORMAT_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.io.mesh_format_unknown",
        category: Category::InvalidInput,
        message_id: "ab-io-mesh-format-unknown",
    };
    /// A tolerance or clearance is out of range, or a kind is unknown.
    pub const CLASH_PARAMETER: ErrorCode = ErrorCode {
        code: "ab.io.clash_parameter",
        category: Category::InvalidInput,
        message_id: "ab-io-clash-parameter",
    };
    /// An issue needs a title, a status of `open` or `closed` and an issue to change.
    pub const ISSUE_INVALID: ErrorCode = ErrorCode {
        code: "ab.io.issue_invalid",
        category: Category::InvalidInput,
        message_id: "ab-io-issue-invalid",
    };
    /// The file is not a spreadsheet workbook that can be read.
    pub const XLSX_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.xlsx_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-xlsx-unreadable",
    };
    /// The workbook does not name the elements of its rows.
    pub const XLSX_FOREIGN: ErrorCode = ErrorCode {
        code: "ab.io.xlsx_foreign",
        category: Category::InvalidInput,
        message_id: "ab-io-xlsx-foreign",
    };
    /// A changed cell of the workbook is refused; nothing was changed.
    pub const XLSX_CELL: ErrorCode = ErrorCode {
        code: "ab.io.xlsx_cell",
        category: Category::InvalidInput,
        message_id: "ab-io-xlsx-cell",
    };
    /// A text file has no keynotes, or keys that cannot be kept.
    pub const KEYNOTE_FILE: ErrorCode = ErrorCode {
        code: "ab.io.keynote_file",
        category: Category::InvalidInput,
        message_id: "ab-io-keynote-file",
    };
    /// The file is not a weather file with every hour of a year.
    pub const WEATHER_FILE: ErrorCode = ErrorCode {
        code: "ab.io.weather_file",
        category: Category::InvalidInput,
        message_id: "ab-io-weather-file",
    };
    /// The file is not one that says how a lamp spreads its light.
    pub const LIGHT_FILE: ErrorCode = ErrorCode {
        code: "ab.io.light_file",
        category: Category::InvalidInput,
        message_id: "ab-io-light-file",
    };
    /// No lamp is named or selected.
    pub const PICK_LAMP: ErrorCode = ErrorCode {
        code: "ab.io.pick_lamp",
        category: Category::InvalidInput,
        message_id: "ab-io-pick-lamp",
    };
    /// The hourly figures need the weather of the place.
    pub const NO_WEATHER: ErrorCode = ErrorCode {
        code: "ab.io.no_weather",
        category: Category::InvalidInput,
        message_id: "ab-io-no-weather",
    };
    /// The project has no wind: no weather, or a weather file that leaves it out.
    pub const NO_WIND: ErrorCode = ErrorCode {
        code: "ab.io.no_wind",
        category: Category::InvalidInput,
        message_id: "ab-io-no-wind",
    };
    /// The project has no work items to write a measurement book of.
    pub const REGISTER_EMPTY: ErrorCode = ErrorCode {
        code: "ab.io.register_empty",
        category: Category::InvalidInput,
        message_id: "ab-io-register-empty",
    };
    /// The month or the day is none of the year.
    pub const NO_SUCH_DAY: ErrorCode = ErrorCode {
        code: "ab.io.no_such_day",
        category: Category::InvalidInput,
        message_id: "ab-io-no-such-day",
    };
    /// No component to make labels for, or too many.
    pub const NO_LABELS: ErrorCode = ErrorCode {
        code: "ab.io.no_labels",
        category: Category::InvalidInput,
        message_id: "ab-io-no-labels",
    };
    /// The file is not a BCF file that can be read.
    pub const BCF_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.bcf_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-bcf-unreadable",
    };
    /// The requirements file, or the IFC file to check, cannot be read.
    pub const IDS_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.ids_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-ids-unreadable",
    };
    /// A file holds no prices that can be read.
    pub const PRICE_FILE: ErrorCode = ErrorCode {
        code: "ab.io.price_file",
        category: Category::InvalidInput,
        message_id: "ab-io-price-file",
    };
    /// The project has no rules for its IFC file.
    pub const NO_REQUIREMENTS: ErrorCode = ErrorCode {
        code: "ab.io.no_requirements",
        category: Category::InvalidInput,
        message_id: "ab-io-no-requirements",
    };
    /// The file to compare with cannot be read as a project.
    pub const COMPARE_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.compare_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-compare-unreadable",
    };
    /// A linked file cannot be read as a project or IFC file.
    pub const LINK_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.link_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-link-unreadable",
    };
    /// A file is no PNG or JPEG picture, or a too large one.
    pub const PICTURE_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.picture_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-picture-unreadable",
    };
    /// A picture or a video of a view is drawn by the window; a session without one has none.
    pub const PICTURE_NEEDS_WINDOW: ErrorCode = ErrorCode {
        code: "ab.io.picture_needs_window",
        category: Category::Unsupported,
        message_id: "ab-io-picture-needs-window",
    };
    /// A file that cannot be read as a photograph.
    pub const PHOTO_INVALID: ErrorCode = ErrorCode {
        code: "ab.io.photo_invalid",
        category: Category::InvalidInput,
        message_id: "ab-io-photo-invalid",
    };
    /// The file named as the sky is no picture all around.
    pub const SKY_INVALID: ErrorCode = ErrorCode {
        code: "ab.io.sky_invalid",
        category: Category::InvalidInput,
        message_id: "ab-io-sky-invalid",
    };
    /// A size, a background, a rate or a file extension that a picture or a video cannot have.
    pub const PICTURE_INVALID: ErrorCode = ErrorCode {
        code: "ab.io.picture_invalid",
        category: Category::InvalidInput,
        message_id: "ab-io-picture-invalid",
    };
    /// Neither the project nor its address tells the climate zone of the heat insulation report.
    pub const CLIMATE_ZONE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.io.climate_zone_unknown",
        category: Category::InvalidInput,
        message_id: "ab-io-climate-zone-unknown",
    };
    /// A video would be larger than its file format allows (2 GB).
    pub const VIDEO_TOO_LONG: ErrorCode = ErrorCode {
        code: "ab.io.video_too_long",
        category: Category::InvalidInput,
        message_id: "ab-io-video-too-long",
    };
    /// An underlay file cannot be read as a DXF or DWG drawing.
    pub const UNDERLAY_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.underlay_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-underlay-unreadable",
    };
    /// The model space of an underlay file holds no line.
    pub const UNDERLAY_EMPTY: ErrorCode = ErrorCode {
        code: "ab.io.underlay_empty",
        category: Category::InvalidInput,
        message_id: "ab-io-underlay-empty",
    };
    /// A place, factor, layer or pair of points of an underlay is not usable.
    pub const UNDERLAY_INVALID: ErrorCode = ErrorCode {
        code: "ab.io.underlay_invalid",
        category: Category::InvalidInput,
        message_id: "ab-io-underlay-invalid",
    };
    /// No link is named or selected, and the project has none or several.
    pub const LINK_NONE: ErrorCode = ErrorCode {
        code: "ab.io.link_none",
        category: Category::InvalidInput,
        message_id: "ab-io-link-none",
    };
    /// A linked model holds no grid line, storey or column.
    pub const FOLLOW_NOTHING: ErrorCode = ErrorCode {
        code: "ab.io.follow_nothing",
        category: Category::InvalidInput,
        message_id: "ab-io-follow-nothing",
    };
    /// Nothing here follows the linked model yet.
    pub const FOLLOW_NONE: ErrorCode = ErrorCode {
        code: "ab.io.follow_none",
        category: Category::InvalidInput,
        message_id: "ab-io-follow-none",
    };
    /// More elements than one link is followed in.
    pub const FOLLOW_TOO_MANY: ErrorCode = ErrorCode {
        code: "ab.io.follow_too_many",
        category: Category::InvalidInput,
        message_id: "ab-io-follow-too-many",
    };
    /// The file to link is the model that is open, or a copy of it.
    pub const LINK_SELF: ErrorCode = ErrorCode {
        code: "ab.io.link_self",
        category: Category::InvalidInput,
        message_id: "ab-io-link-self",
    };
    /// A linked file holds nothing that has a shape.
    pub const LINK_EMPTY: ErrorCode = ErrorCode {
        code: "ab.io.link_empty",
        category: Category::InvalidInput,
        message_id: "ab-io-link-empty",
    };
    /// A scan file cannot be read.
    pub const SCAN_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.scan_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-scan-unreadable",
    };
    /// A scan file has no point near enough to its first one.
    pub const SCAN_EMPTY: ErrorCode = ErrorCode {
        code: "ab.io.scan_empty",
        category: Category::InvalidInput,
        message_id: "ab-io-scan-empty",
    };
    /// The file given to the import is not an IFC file the reader can read.
    pub const IMPORT_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.io.import_unreadable",
        category: Category::InvalidInput,
        message_id: "ab-io-import-unreadable",
    };
    /// The build has no schema tables for the schema of the file, not even those of IFC4X3 that
    /// stand in for IFC4 and IFC2X3: the import cannot read its objects.
    pub const IMPORT_TABLES_MISSING: ErrorCode = ErrorCode {
        code: "ab.io.import_tables_missing",
        category: Category::Unsupported,
        message_id: "ab-io-import-tables-missing",
    };
    /// The mesh export of the selection was asked for with nothing selected.
    pub const MESH_SELECTION_EMPTY: ErrorCode = ErrorCode {
        code: "ab.io.mesh_selection_empty",
        category: Category::InvalidInput,
        message_id: "ab-io-mesh-selection-empty",
    };
    /// A publication names no sheet and the document has none.
    pub const PUBLISH_NO_SHEETS: ErrorCode = ErrorCode {
        code: "ab.io.publish_no_sheets",
        category: Category::NotFound,
        message_id: "ab-io-publish-no-sheets",
    };
    /// A publication names an object that is not a sheet.
    pub const PUBLISH_SHEET_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.io.publish_sheet_unknown",
        category: Category::InvalidInput,
        message_id: "ab-io-publish-sheet-unknown",
    };
    /// The project has no publish setup of that name.
    pub const PUBLISH_SETUP_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.io.publish_setup_unknown",
        category: Category::NotFound,
        message_id: "ab-io-publish-setup-unknown",
    };
    /// The project has no precast panels.
    pub const PRECAST_NONE: ErrorCode = ErrorCode {
        code: "ab.io.precast_none",
        category: Category::Conflict,
        message_id: "ab-io-precast-none",
    };
    /// The project has no steel to make.
    pub const STEEL_NONE: ErrorCode = ErrorCode {
        code: "ab.io.steel_none",
        category: Category::Conflict,
        message_id: "ab-io-steel-none",
    };
    /// A sheet could not be drawn or the PDF could not be written.
    pub const PUBLISH_FAILED: ErrorCode = ErrorCode {
        code: "ab.io.publish_failed",
        category: Category::Internal,
        message_id: "ab-io-publish-failed",
    };
    /// A DXF publication was given both a sheet and a view, or neither.
    pub const PUBLISH_DXF_TARGET: ErrorCode = ErrorCode {
        code: "ab.io.publish_dxf_target",
        category: Category::InvalidInput,
        message_id: "ab-io-publish-dxf-target",
    };
    /// A DXF publication names a view that is not a plan view or draws nothing.
    pub const PUBLISH_VIEW_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.io.publish_view_unknown",
        category: Category::InvalidInput,
        message_id: "ab-io-publish-view-unknown",
    };
}

/// The loss reasons of the IFC export.
pub mod reasons {
    use arc_io_common::loss::{Outcome, Reason, Severity};

    /// An object that was not exported at all.
    pub const NOT_EXPORTED: Reason = Reason {
        code: "ab.io.ifc.object_not_exported",
        outcome: Outcome::Dropped,
        severity: Severity::Error,
        message_id: "ab-io-loss-object-not-exported",
    };
    /// A kind of object the IFC export does not carry (linked files, property lines).
    pub const NOT_SUPPORTED: Reason = Reason {
        code: "ab.io.ifc.object_not_supported",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-object-not-supported",
    };
    /// An element written without its body.
    pub const BODY_NOT_EXPORTED: Reason = Reason {
        code: "ab.io.ifc.body_not_exported",
        outcome: Outcome::Dropped,
        severity: Severity::Error,
        message_id: "ab-io-loss-body-not-exported",
    };
    /// The bolts of a steel connection, whose plates are written.
    pub const BOLTS_NOT_EXPORTED: Reason = Reason {
        code: "ab.io.ifc.bolts_not_exported",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-bolts-not-exported",
    };
    /// A quantity left out of a quantity set.
    pub const QUANTITY_NOT_EXPORTED: Reason = Reason {
        code: "ab.io.ifc.quantity_not_exported",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-quantity-not-exported",
    };
    /// A room that no closed loop of walls encloses: it has no region to write as a space.
    pub const ROOM_UNENCLOSED: Reason = Reason {
        code: "ab.io.ifc.room_unenclosed",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-room-unenclosed",
    };
    /// A room whose region another room already holds: one space for each region.
    pub const ROOM_REDUNDANT: Reason = Reason {
        code: "ab.io.ifc.room_redundant",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-room-redundant",
    };
    /// A casement window: IFC4 has no operation attribute on the window itself.
    pub const WINDOW_OPERATION: Reason = Reason {
        code: "ab.io.ifc.window_operation_approximated",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-window-operation",
    };
    /// A floor edge element: IFC4 has no element for an edge of a slab, so it is written as a
    /// molding covering that carries its swept body.
    pub const FLOOR_EDGE_AS_COVERING: Reason = Reason {
        code: "ab.io.ifc.floor_edge_as_covering",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-floor-edge-as-covering",
    };
    /// A floor edge element that names edges its floor no longer has: those edges are not written.
    pub const FLOOR_EDGE_ORPHAN: Reason = Reason {
        code: "ab.io.ifc.floor_edge_orphan",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-floor-edge-orphan",
    };
    /// A family instance whose family names no IFC entity the export writes (a generic model or
    /// specialty equipment without one, or an unknown entity): it is left out and named here with
    /// the entity, instead of becoming a proxy.
    pub const FAMILY_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.family_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-family-not-written",
    };
    /// The shared nested children of a family instance: they are elements of their own, and the
    /// export does not write them yet (neither as elements nor in the parent's body).
    pub const FAMILY_SHARED_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.family_shared_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-family-shared-not-written",
    };
    /// Parameters of a type or an instance IFC cannot hold (family type) are written as text.
    pub const FAMILY_PARAMETER_AS_TEXT: Reason = Reason {
        code: "ab.io.ifc.family_parameter_as_text",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-family-parameter-as-text",
    };
    /// A dormer: IFC4 has no dormer element, so it is written as the opening in its roof, a wall
    /// for each of its front and cheek walls and a roof for its own small roof.
    pub const DORMER_AS_PARTS: Reason = Reason {
        code: "ab.io.ifc.dormer_as_parts",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-dormer-as-parts",
    };
    /// A fascia: IFC4 has no fascia, so it is written as a molding covering that carries its
    /// swept body.
    pub const FASCIA_AS_COVERING: Reason = Reason {
        code: "ab.io.ifc.fascia_as_covering",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-fascia-as-covering",
    };
    /// A roof edge element that names edges its roof no longer has or that define no slope: those
    /// edges are not written.
    pub const ROOF_EDGE_ORPHAN: Reason = Reason {
        code: "ab.io.ifc.roof_edge_orphan",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-roof-edge-orphan",
    };
    /// The issue date of the project: IFC4 has no attribute for it, so it is left out.
    pub const ISSUE_DATE_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.issue_date_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-issue-date-not-written",
    };
    /// The color, hatch and physical, carbon and cost values given to a material: the file names
    /// the material in its layer sets and holds nothing else of it.
    pub const MATERIAL_DATA_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.material_data_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-material-data-not-written",
    };
    /// A reference plane or work plane: a drawing aid with no IFC building element, left out.
    pub const DATUM_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.datum_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-datum-not-written",
    };
    /// A join or a cut of two bodies: the bodies are written already resolved (the space one
    /// takes from the other is gone from it), so a reader never subtracts twice; the relation
    /// between the two elements is not in the file. One item per record, on its first body.
    pub const BODY_RELATION_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.body_relation_not_written",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-body-relation-not-written",
    };
    /// A wall with painted regions that are written as coverings: the area of the wall's own
    /// finish on that side is not reduced in the file, so a reader that adds the finish of the
    /// wall and its coverings counts the painted area twice. One item per wall, counting its
    /// coverings.
    pub const FACE_REGION_FINISH_NOT_REDUCED: Reason = Reason {
        code: "ab.io.ifc.face_region_finish_not_reduced",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-face-region-finish-not-reduced",
    };
    /// A covering of a painted region that is in the IFC file without the relation to its wall
    /// or to its material, because the record of the wall or of the covering was not found in
    /// the written file. One item per covering, with its wall.
    pub const COVERING_NOT_RELATED: Reason = Reason {
        code: "ab.io.ifc.covering_not_related",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-covering-not-related",
    };
    /// The regions of the faces of an element with a material of their own that are not in the
    /// IFC file: those of an element that is not a wall, of a wall that is left out or written
    /// as a curtain wall, of a leaning wall, of a face other than the two sides of a wall (its
    /// top, its ends), and one whose shape could not be made a body. One item per element,
    /// counting them.
    pub const FACE_REGION_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.face_region_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-face-region-not-written",
    };
    /// The annotations of a plan view (dimensions, text notes, tags): they are drawn from the model
    /// in the view, so they are not in the IFC file. One item per plan view, counting them.
    pub const ANNOTATION_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.annotation_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-annotation-not-written",
    };
    /// Members of a selection set that are not in the IFC file (an element that was not exported):
    /// the group is written with the members that are.
    pub const SET_MEMBER_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.selection_set_member_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-selection-set-member-not-written",
    };
    /// The exported file does not conform to the IFC schema it declares: a finding of the
    /// conformance check (levels 1 to 3 of the reader of the foundation), which runs only when the
    /// schema tables are present in the build.
    pub const VALIDATION_CONFORMANCE: Reason = Reason {
        code: "ab.io.ifc.validation_conformance",
        outcome: Outcome::Failed,
        severity: Severity::Error,
        message_id: "ab-io-validation-conformance",
    };
    /// The grid lines of a building are all in one direction: `IfcGrid` needs a U and a V family
    /// of axes, so no grid is written and each line is named.
    pub const GRID_ONE_DIRECTION: Reason = Reason {
        code: "ab.io.ifc.grid_one_direction",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-grid-one-direction",
    };
    /// A curtain wall with doors or windows as panels: IFC4 aggregates them in the curtain wall,
    /// which the writer of the foundation does not do, so each fills an opening in the wall.
    pub const CURTAIN_PANEL_FILLED: Reason = Reason {
        code: "ab.io.ifc.curtain_panel_filled",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-curtain-panel-filled",
    };
    /// An arc edge of a boundary or an arched opening, written as chords within the model's
    /// flattening tolerance: IFC bodies here are faceted.
    pub const ARC_FACETED: Reason = Reason {
        code: "ab.io.ifc.arc_faceted",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-arc-faceted",
    };
    /// A shaft or vertical opening whose cut could not be applied to the body of the element it
    /// passes through: the element's body is written without it, the opening is still in the file.
    pub const CUT_NOT_APPLIED: Reason = Reason {
        code: "ab.io.ifc.cut_not_applied",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-cut-not-applied",
    };
    /// The exported file could not be read back by the independent reader.
    pub const VALIDATION_UNREADABLE: Reason = Reason {
        code: "ab.io.ifc.validation_unreadable",
        outcome: Outcome::Failed,
        severity: Severity::Error,
        message_id: "ab-io-validation-unreadable",
    };
    /// An object of the model is not in the exported file.
    pub const VALIDATION_MISSING: Reason = Reason {
        code: "ab.io.ifc.validation_missing",
        outcome: Outcome::Failed,
        severity: Severity::Error,
        message_id: "ab-io-validation-missing",
    };
    /// Two entities of the exported file share a `GlobalId`.
    pub const VALIDATION_DUPLICATE_ID: Reason = Reason {
        code: "ab.io.ifc.validation_duplicate_id",
        outcome: Outcome::Failed,
        severity: Severity::Error,
        message_id: "ab-io-validation-duplicate-id",
    };
    /// The exported file holds a number of products other than the export counted.
    pub const VALIDATION_COUNT: Reason = Reason {
        code: "ab.io.ifc.validation_count",
        outcome: Outcome::Failed,
        severity: Severity::Error,
        message_id: "ab-io-validation-count",
    };

    /// The parameters, types, layers and quantities of the elements: a mesh holds triangles.
    pub const MESH_PARAMETERS_NOT_CARRIED: Reason = Reason {
        code: "ab.io.mesh.parameters_not_carried",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-mesh-parameters",
    };
    /// Hosting, attachments, joins and room relations: a mesh holds no relations.
    pub const MESH_RELATIONS_NOT_CARRIED: Reason = Reason {
        code: "ab.io.mesh.relations_not_carried",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-mesh-relations",
    };
    /// Objects without a body: rooms, grids, reference and work planes, selection sets.
    pub const MESH_OBJECT_NOT_EXPORTED: Reason = Reason {
        code: "ab.io.mesh.object_not_exported",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-mesh-object",
    };
    /// A family instance hosted by a wall: the mesh export does not derive its body yet (its
    /// opening is in the wall).
    pub const MESH_HOSTED_FAMILY_NOT_EXPORTED: Reason = Reason {
        code: "ab.io.mesh.hosted_family_not_exported",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-mesh-hosted-family",
    };
    /// An element whose solid could not be derived or meshed.
    pub const MESH_BODY_FAILED: Reason = Reason {
        code: "ab.io.mesh.body_failed",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-mesh-body-failed",
    };
    /// Curved edges and surfaces are written as triangles.
    pub const MESH_CURVES_FACETED: Reason = Reason {
        code: "ab.io.mesh.curves_faceted",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-mesh-curves",
    };
    /// The images over the materials are not in the file.
    pub const MESH_IMAGES_NOT_CARRIED: Reason = Reason {
        code: "ab.io.mesh.images_not_carried",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-mesh-images",
    };
    /// OBJ and STL record no unit.
    pub const MESH_UNIT_NOT_RECORDED: Reason = Reason {
        code: "ab.io.mesh.unit_not_recorded",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-mesh-unit",
    };

    /// A product without a native counterpart, kept as a foreign element with its class, data and mesh.
    pub const IMPORT_PRESERVED: Reason = Reason {
        code: "ab.io.ifc.import_preserved",
        outcome: Outcome::Preserved,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-preserved",
    };

    /// A foreign element whose geometry the file did not give or the reader did not evaluate.
    pub const IMPORT_NO_GEOMETRY: Reason = Reason {
        code: "ab.io.ifc.import_no_geometry",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-no-geometry",
    };

    /// A wall cut by the slabs that meet it is imported whole; the model cuts it again.
    pub const IMPORT_NOTCH_REGENERATED: Reason = Reason {
        code: "ab.io.ifc.import_notch_regenerated",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-notch-regenerated",
    };

    /// A product whose body is not the shape its native kind has, kept as a foreign element.
    pub const IMPORT_SHAPE_NOT_RECOGNIZED: Reason = Reason {
        code: "ab.io.ifc.import_shape_not_recognized",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-shape-not-recognized",
    };

    /// A flat roof slab made a floor, because a roof of the model has sloped edges.
    pub const IMPORT_ROOF_AS_FLOOR: Reason = Reason {
        code: "ab.io.ifc.import_roof_as_floor",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-roof-as-floor",
    };

    /// The layers of an element do not add up to its body; the type has one layer of the body's thickness.
    pub const IMPORT_LAYERS_MISMATCH: Reason = Reason {
        code: "ab.io.ifc.import_layers_mismatch",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-layers-mismatch",
    };

    /// The swing side of a door or window is not derived from the file.
    pub const IMPORT_SWING_ASSUMED: Reason = Reason {
        code: "ab.io.ifc.import_swing_assumed",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-swing-assumed",
    };

    /// A door or window the model's rules refuse in its wall (it overlaps another, or reaches past
    /// the wall's ends or top), kept as a foreign element instead of refusing the import.
    pub const IMPORT_INSERT_REFUSED: Reason = Reason {
        code: "ab.io.ifc.import_insert_refused",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-insert-refused",
    };

    /// A door or window whose wall was not mapped, kept as a foreign element.
    pub const IMPORT_INSERT_UNHOSTED: Reason = Reason {
        code: "ab.io.ifc.import_insert_unhosted",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-insert-unhosted",
    };

    /// An opening element without a filling; the wall keeps no opening.
    pub const IMPORT_OPENING_UNFILLED: Reason = Reason {
        code: "ab.io.ifc.import_opening_unfilled",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-opening-unfilled",
    };

    /// A product that is not an element and has no native counterpart.
    pub const IMPORT_NOT_CARRIED: Reason = Reason {
        code: "ab.io.ifc.import_not_carried",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-not-carried",
    };

    /// A product that a choice of the import leaves out.
    pub const IMPORT_LEFT_OUT: Reason = Reason {
        code: "ab.io.ifc.import_left_out",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-left-out",
    };
    /// A type object that no product uses.
    pub const IMPORT_TYPE_UNUSED: Reason = Reason {
        code: "ab.io.ifc.import_type_unused",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-type-unused",
    };

    /// The reference latitude and longitude of a site.
    pub const IMPORT_SITE_DATA: Reason = Reason {
        code: "ab.io.ifc.import_site_data",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-site-data",
    };

    /// A part of an aggregate imported as an element of its own.
    pub const IMPORT_AGGREGATION_FLATTENED: Reason = Reason {
        code: "ab.io.ifc.import_aggregation_flattened",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-aggregation-flattened",
    };

    /// A product with no storey of its own, placed in the lowest storey of its building.
    pub const IMPORT_STOREY_ASSUMED: Reason = Reason {
        code: "ab.io.ifc.import_storey_assumed",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-storey-assumed",
    };
    /// The body of a door or window is the model's own frame and leaf, not the source's.
    pub const IMPORT_INSERT_REGENERATED: Reason = Reason {
        code: "ab.io.ifc.import_insert_regenerated",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-insert-regenerated",
    };
    /// A grid axis of the file matches a grid line of the document by its grid's `GlobalId` and
    /// its tag, but lies elsewhere: the document's line is kept as it is.
    pub const IMPORT_GRID_MOVED: Reason = Reason {
        code: "ab.io.ifc.import_grid_moved",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-grid-moved",
    };
    /// The file was read through the IFC4X3 tables, which stand in for its own schema in a build
    /// without them. Records that could not be mapped are listed beside this item.
    pub const IMPORT_SCHEMA_FALLBACK: Reason = Reason {
        code: "ab.io.ifc.import_schema_fallback",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-import-schema-fallback",
    };
    /// A product the document already has, matched by its identifier and not imported again.
    pub const IMPORT_MATCHED: Reason = Reason {
        code: "ab.io.ifc.import_matched",
        outcome: Outcome::Preserved,
        severity: Severity::Info,
        message_id: "ab-io-loss-import-matched",
    };

    /// An imported room that no loop of walls encloses, written as a space without a body.
    pub const ROOM_BODY_MISSING: Reason = Reason {
        code: "ab.io.ifc.room_body_missing",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-room-body-missing",
    };
    /// A property of an imported object the writer has no value for (a list, bounded or table value).
    pub const FOREIGN_PROPERTY_NOT_WRITTEN: Reason = Reason {
        code: "ab.io.ifc.foreign_property_not_written",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-foreign-property-not-written",
    };

    /// A property of an imported object written with a type the writer has instead of its source type.
    pub const FOREIGN_PROPERTY_RETYPED: Reason = Reason {
        code: "ab.io.ifc.foreign_property_retyped",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-foreign-property-retyped",
    };

    /// A foreign element whose class the output schema does not have, written as a building element proxy.
    pub const FOREIGN_CLASS_CHANGED: Reason = Reason {
        code: "ab.io.ifc.foreign_class_changed",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-foreign-class-changed",
    };

    /// A loss of the DXF publication.
    pub const DXF_CURVE_FLATTENED: Reason = Reason {
        code: "ab.io.dxf.curve_flattened",
        outcome: Outcome::Approximated,
        severity: Severity::Warning,
        message_id: "ab-io-loss-dxf-curve-flattened",
    };

    /// A loss of the DXF publication.
    pub const DXF_CURVE_UNBOUNDED: Reason = Reason {
        code: "ab.io.dxf.curve_unbounded",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-dxf-curve-unbounded",
    };

    /// A loss of the DXF publication.
    pub const DXF_DASHES_SPLIT: Reason = Reason {
        code: "ab.io.dxf.dashes_split",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-dxf-dashes-split",
    };

    /// A loss of the DXF publication.
    pub const DXF_STROKE_COLOR: Reason = Reason {
        code: "ab.io.dxf.stroke_color",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-dxf-stroke-color",
    };

    /// A loss of the DXF publication.
    pub const DXF_TEXT_LAYOUT: Reason = Reason {
        code: "ab.io.dxf.text_layout",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-dxf-text-layout",
    };
    /// The picture of an underlay, which the file leaves out.
    pub const DXF_PICTURE: Reason = Reason {
        code: "ab.io.dxf.picture",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-dxf-picture",
    };

    /// A loss of the DXF publication.
    pub const DXF_VIEWPORT_BOUND: Reason = Reason {
        code: "ab.io.dxf.viewport_bound",
        outcome: Outcome::Approximated,
        severity: Severity::Info,
        message_id: "ab-io-loss-dxf-viewport-bound",
    };

    /// A loss of the DXF publication.
    pub const DXF_VIEW_SKIPPED: Reason = Reason {
        code: "ab.io.dxf.view_skipped",
        outcome: Outcome::Dropped,
        severity: Severity::Warning,
        message_id: "ab-io-loss-dxf-view-skipped",
    };

    /// A loss of the DXF publication.
    pub const DXF_ELEMENT_DATA: Reason = Reason {
        code: "ab.io.dxf.element_data",
        outcome: Outcome::Dropped,
        severity: Severity::Info,
        message_id: "ab-io-loss-dxf-element-data",
    };
}

pub use arc_io_common::loss::Reason;
