//! The error codes owned by `archbuilder-commands`. Messages are in
//! `locales/en-US/archbuilder-commands.ftl`.

/// The error codes owned by `archbuilder-commands`.
pub mod codes {
    use arc_base::{Category, ErrorCode};

    /// A list of objects holds annotations and model elements: one edit changes one context.
    pub const ANNOTATION_MIXED: ErrorCode = ErrorCode {
        code: "ab.cmd.annotation_mixed",
        category: Category::InvalidInput,
        message_id: "ab-cmd-annotation-mixed",
    };
    /// An anchor names no element, or its role has no geometry on the element.
    pub const ANNOTATION_ANCHOR_UNRESOLVED: ErrorCode = ErrorCode {
        code: "ab.cmd.annotation_anchor_unresolved",
        category: Category::InvalidInput,
        message_id: "ab-cmd-annotation-anchor-unresolved",
    };
    /// An annotation has the wrong number of anchors, or the change does not fit its kind.
    pub const ANNOTATION_ANCHORS: ErrorCode = ErrorCode {
        code: "ab.cmd.annotation_anchors",
        category: Category::InvalidInput,
        message_id: "ab-cmd-annotation-anchors",
    };
    /// An anchor is on an element of another storey than the plan view's.
    pub const ANNOTATION_OTHER_STOREY: ErrorCode = ErrorCode {
        code: "ab.cmd.annotation_other_storey",
        category: Category::InvalidInput,
        message_id: "ab-cmd-annotation-other-storey",
    };
    /// The text of a note is empty.
    pub const ANNOTATION_TEXT_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.annotation_text_empty",
        category: Category::InvalidInput,
        message_id: "ab-cmd-annotation-text-empty",
    };
    /// A tag names something other than a door or a window.
    pub const ANNOTATION_TAG_TARGET: ErrorCode = ErrorCode {
        code: "ab.cmd.annotation_tag_target",
        category: Category::InvalidInput,
        message_id: "ab-cmd-annotation-tag-target",
    };
    /// The angle of a curved wall would leave the range its end can be slid or typed to.
    pub const ARC_SWEEP: ErrorCode = ErrorCode {
        code: "ab.cmd.arc_sweep",
        category: Category::InvalidInput,
        message_id: "ab-cmd-arc-sweep",
    };
    /// A radius is smaller than half the distance between the ends of the wall.
    pub const ARC_RADIUS: ErrorCode = ErrorCode {
        code: "ab.cmd.arc_radius",
        category: Category::InvalidInput,
        message_id: "ab-cmd-arc-radius",
    };
    /// The command edits the arc of a wall that is straight.
    pub const NOT_AN_ARC: ErrorCode = ErrorCode {
        code: "ab.cmd.not_an_arc",
        category: Category::InvalidInput,
        message_id: "ab-cmd-not-an-arc",
    };
    /// A wall would come to lie on the wall that ran on in its line.
    pub const WOULD_OVERLAP: ErrorCode = ErrorCode {
        code: "ab.cmd.would_overlap",
        category: Category::Conflict,
        message_id: "ab-cmd-would-overlap",
    };
    /// Two held curved walls cannot keep the corner they share: their ends stay on two circles.
    pub const CORNER_APART: ErrorCode = ErrorCode {
        code: "ab.cmd.corner_apart",
        category: Category::Conflict,
        message_id: "ab-cmd-corner-apart",
    };
    /// A change of a wall would cut one of its doors, windows or openings.
    pub const WOULD_CUT: ErrorCode = ErrorCode {
        code: "ab.cmd.would_cut",
        category: Category::Conflict,
        message_id: "ab-cmd-would-cut",
    };
    /// The outline of a face region is no closed polygon of three points or more.
    pub const FACE_OUTLINE: ErrorCode = ErrorCode {
        code: "ab.cmd.face_outline",
        category: Category::InvalidInput,
        message_id: "ab-cmd-face-outline",
    };
    /// No two wall ends meet at the point a corner command names.
    pub const NO_CORNER_AT: ErrorCode = ErrorCode {
        code: "ab.cmd.no_corner_at",
        category: Category::NotFound,
        message_id: "ab-cmd-no-corner-at",
    };
    /// A join or a cut does not name two different walls, columns, beams, floors or roofs.
    pub const BODY_PAIR: ErrorCode = ErrorCode {
        code: "ab.cmd.body_pair",
        category: Category::InvalidInput,
        message_id: "ab-cmd-body-pair",
    };
    /// Two bodies that do not touch are joined.
    pub const BODIES_APART: ErrorCode = ErrorCode {
        code: "ab.cmd.bodies_apart",
        category: Category::Conflict,
        message_id: "ab-cmd-bodies-apart",
    };
    /// A join or a cut would take space from a body that cannot give any.
    pub const BODY_FIXED: ErrorCode = ErrorCode {
        code: "ab.cmd.body_fixed",
        category: Category::Conflict,
        message_id: "ab-cmd-body-fixed",
    };
    /// A member through a floor would leave the floor in two pieces.
    pub const BODY_DIVIDES: ErrorCode = ErrorCode {
        code: "ab.cmd.body_divides",
        category: Category::Conflict,
        message_id: "ab-cmd-body-divides",
    };
    /// A join, a swap or a cut would close a ring of bodies that take space from each other.
    pub const BODY_RING: ErrorCode = ErrorCode {
        code: "ab.cmd.body_ring",
        category: Category::Conflict,
        message_id: "ab-cmd-body-ring",
    };
    /// A command works on a join or a cut that the pair does not have.
    pub const NOT_JOINED: ErrorCode = ErrorCode {
        code: "ab.cmd.not_joined",
        category: Category::Conflict,
        message_id: "ab-cmd-not-joined",
    };
    /// An export names a project file as its target.
    pub const EXPORT_OVER_PROJECT: ErrorCode = ErrorCode {
        code: "ab.cmd.export_over_project",
        category: Category::Conflict,
        message_id: "ab-cmd-export-over-project",
    };
    /// A new project is made in a document that already has one.
    pub const NOT_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.document_not_empty",
        category: Category::Conflict,
        message_id: "ab-cmd-document-not-empty",
    };
    /// No mass is named or selected to build from.
    pub const NO_MASS_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_mass_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-mass-selected",
    };
    /// No storey lies inside the height of the mass.
    pub const MASS_NO_STOREY: ErrorCode = ErrorCode {
        code: "ab.cmd.mass_no_storey",
        category: Category::InvalidInput,
        message_id: "ab-cmd-mass-no-storey",
    };
    /// No side of a mass is near the point given.
    pub const MASS_NO_SIDE: ErrorCode = ErrorCode {
        code: "ab.cmd.mass_no_side",
        category: Category::InvalidInput,
        message_id: "ab-cmd-mass-no-side",
    };
    /// No loaded family type has the name or identifier given.
    pub const FAMILY_TYPE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.family_type_unknown",
        category: Category::InvalidInput,
        message_id: "ab-cmd-family-type-unknown",
    };
    /// The object is not of the kind the command works on.
    pub const KIND_MISMATCH: ErrorCode = ErrorCode {
        code: "ab.cmd.kind_mismatch",
        category: Category::InvalidInput,
        message_id: "ab-cmd-kind-mismatch",
    };
    /// The document has no building to put a storey in.
    pub const NO_BUILDING: ErrorCode = ErrorCode {
        code: "ab.cmd.no_building",
        category: Category::NotFound,
        message_id: "ab-cmd-no-building",
    };
    /// The members of a selection set have no body to draw.
    pub const SET_NO_BODY: ErrorCode = ErrorCode {
        code: "ab.cmd.set_no_body",
        category: Category::InvalidInput,
        message_id: "ab-cmd-set-no-body",
    };
    /// An element cannot go where a locked or equal dimension needs it.
    pub const DIMENSION_HOLDS: ErrorCode = ErrorCode {
        code: "ab.cmd.dimension_holds",
        category: Category::Conflict,
        message_id: "ab-cmd-dimension-holds",
    };
    /// None of the elements is a wall or floor with layers outside its core that can be split.
    pub const NO_LAYERS_TO_SPLIT: ErrorCode = ErrorCode {
        code: "ab.cmd.no_layers_to_split",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-layers-to-split",
    };
    /// No wall, roof, vault or dome among the elements can take glass or a cladding.
    pub const NOTHING_TO_SKIN: ErrorCode = ErrorCode {
        code: "ab.cmd.nothing_to_skin",
        category: Category::InvalidInput,
        message_id: "ab-cmd-nothing-to-skin",
    };
    /// No key table has the name.
    pub const KEY_TABLE_NOT_FOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.key_table_not_found",
        category: Category::NotFound,
        message_id: "ab-cmd-key-table-not-found",
    };
    /// The project has no such detail component.
    pub const DETAIL_PART_NOT_FOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.detail_part_not_found",
        category: Category::NotFound,
        message_id: "ab-cmd-detail-part-not-found",
    };
    /// Nothing that a detail component can be made of.
    pub const DETAIL_PART_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.detail_part_empty",
        category: Category::InvalidInput,
        message_id: "ab-cmd-detail-part-empty",
    };
    /// A detail component that drawings still show is not deleted.
    pub const DETAIL_PART_USED: ErrorCode = ErrorCode {
        code: "ab.cmd.detail_part_used",
        category: Category::InvalidInput,
        message_id: "ab-cmd-detail-part-used",
    };
    /// The project has no such keynote.
    pub const KEYNOTE_NOT_FOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.keynote_not_found",
        category: Category::NotFound,
        message_id: "ab-cmd-keynote-not-found",
    };
    /// A view draws nothing, or too much to be drawn again without the model.
    pub const DETACH_SIZE: ErrorCode = ErrorCode {
        code: "ab.cmd.detach_size",
        category: Category::InvalidInput,
        message_id: "ab-cmd-detach-size",
    };
    /// There is no element of the kind to number.
    pub const NOTHING_TO_NUMBER: ErrorCode = ErrorCode {
        code: "ab.cmd.nothing_to_number",
        category: Category::InvalidInput,
        message_id: "ab-cmd-nothing-to-number",
    };
    /// There is no duct, pipe or tray to draw.
    pub const NO_RUNS: ErrorCode = ErrorCode {
        code: "ab.cmd.no_runs",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-runs",
    };
    /// No pipe or duct goes up and no panel has a circuit.
    pub const NO_RISERS: ErrorCode = ErrorCode {
        code: "ab.cmd.no_risers",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-risers",
    };
    /// No device with connectors is chosen.
    pub const CONNECT_NO_DEVICE: ErrorCode = ErrorCode {
        code: "ab.cmd.connect_no_device",
        category: Category::InvalidInput,
        message_id: "ab-cmd-connect-no-device",
    };
    /// Every connector of the devices has a pipe or duct.
    pub const CONNECT_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.connect_nothing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-connect-nothing",
    };
    /// No run and no device of the class is near enough.
    pub const CONNECT_NO_GOAL: ErrorCode = ErrorCode {
        code: "ab.cmd.connect_no_goal",
        category: Category::InvalidInput,
        message_id: "ab-cmd-connect-no-goal",
    };
    /// No room lacks a radiator, or every radiator has its pipes.
    pub const RADIATOR_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.radiator_nothing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-radiator-nothing",
    };
    /// The rooms that lack heat have no free place for a radiator.
    pub const RADIATOR_NO_SPACE: ErrorCode = ErrorCode {
        code: "ab.cmd.radiator_no_space",
        category: Category::InvalidInput,
        message_id: "ab-cmd-radiator-no-space",
    };
    /// There is nothing that gives heating water.
    pub const RADIATOR_NO_BOILER: ErrorCode = ErrorCode {
        code: "ab.cmd.radiator_no_boiler",
        category: Category::InvalidInput,
        message_id: "ab-cmd-radiator-no-boiler",
    };
    /// No room lacks an air terminal, or every terminal has its duct.
    pub const VENTILATION_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.ventilation_nothing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-ventilation-nothing",
    };
    /// There is no air handling unit.
    pub const VENTILATION_NO_UNIT: ErrorCode = ErrorCode {
        code: "ab.cmd.ventilation_no_unit",
        category: Category::InvalidInput,
        message_id: "ab-cmd-ventilation-no-unit",
    };
    /// No switch, or no lamp, is chosen.
    pub const SWITCH_CHOOSE: ErrorCode = ErrorCode {
        code: "ab.cmd.switch_choose",
        category: Category::InvalidInput,
        message_id: "ab-cmd-switch-choose",
    };
    /// Every lamp has a switch, or there is none.
    pub const SWITCH_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.switch_nothing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-switch-nothing",
    };
    /// A cabinet of this size and division cannot be built.
    pub const CABINET_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.cabinet_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-cabinet-invalid",
    };
    /// There is no cabinet.
    pub const NO_CABINET: ErrorCode = ErrorCode {
        code: "ab.cmd.no_cabinet",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-cabinet",
    };
    /// An arcade of this size and division cannot be built.
    pub const ARCADE_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.arcade_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-arcade-invalid",
    };
    /// The steps of a pool have no room.
    pub const POOL_STEPS: ErrorCode = ErrorCode {
        code: "ab.cmd.pool_steps",
        category: Category::InvalidInput,
        message_id: "ab-cmd-pool-steps",
    };
    /// There is no arcade.
    pub const NO_ARCADE: ErrorCode = ErrorCode {
        code: "ab.cmd.no_arcade",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-arcade",
    };
    /// No door or window is chosen for a surround.
    pub const SURROUND_CHOOSE: ErrorCode = ErrorCode {
        code: "ab.cmd.surround_choose",
        category: Category::InvalidInput,
        message_id: "ab-cmd-surround-choose",
    };
    /// Nothing of the gas installation can be added.
    pub const GAS_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.gas_nothing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-gas-nothing",
    };
    /// There is no room for the machines of the plant.
    pub const PLANT_NO_ROOM: ErrorCode = ErrorCode {
        code: "ab.cmd.plant_no_room",
        category: Category::InvalidInput,
        message_id: "ab-cmd-plant-no-room",
    };
    /// The font has no such letter.
    pub const LETTER_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.letter_unknown",
        category: Category::InvalidInput,
        message_id: "ab-cmd-letter-unknown",
    };
    /// There is no wall for the fireplace near the point.
    pub const HEARTH_NO_WALL: ErrorCode = ErrorCode {
        code: "ab.cmd.hearth_no_wall",
        category: Category::InvalidInput,
        message_id: "ab-cmd-hearth-no-wall",
    };
    /// The ways out have their lights and signs, or there are none.
    pub const ESCAPE_LIGHTING_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.escape_lighting_nothing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-escape-lighting-nothing",
    };
    /// No letters are selected.
    pub const NO_LETTERS: ErrorCode = ErrorCode {
        code: "ab.cmd.no_letters",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-letters",
    };
    /// None of the machines of the plant fits its room.
    pub const PLANT_NO_SPACE: ErrorCode = ErrorCode {
        code: "ab.cmd.plant_no_space",
        category: Category::InvalidInput,
        message_id: "ab-cmd-plant-no-space",
    };
    /// Fewer than two runs are selected for shared hangers.
    pub const TWO_RUNS: ErrorCode = ErrorCode {
        code: "ab.cmd.two_runs",
        category: Category::InvalidInput,
        message_id: "ab-cmd-two-runs",
    };
    /// The run is too short where an accessory should stand.
    pub const ACCESSORY_NO_ROOM: ErrorCode = ErrorCode {
        code: "ab.cmd.accessory_no_room",
        category: Category::InvalidInput,
        message_id: "ab-cmd-accessory-no-room",
    };
    /// Without the deleted wall a door or window of another wall would no longer fit.
    pub const DELETE_UNFITS: ErrorCode = ErrorCode {
        code: "ab.cmd.delete_unfits",
        category: Category::Conflict,
        message_id: "ab-cmd-delete-unfits",
    };
    /// The command names no object and the selection holds none it can use.
    pub const NOTHING_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.nothing_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-nothing-selected",
    };
    /// No section of the project has the name, and it is not a designation.
    pub const SECTION_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.section_unknown",
        category: Category::InvalidInput,
        message_id: "ab-cmd-section-unknown",
    };
    /// No crossing of grid lines, or no free span, to place a member at.
    pub const NO_GRID_CROSSING: ErrorCode = ErrorCode {
        code: "ab.cmd.no_grid_crossing",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-grid-crossing",
    };
    /// A selection holds an element a group cannot take in (only walls with their openings,
    /// components and rooms are taken).
    pub const GROUP_KIND_UNSUPPORTED: ErrorCode = ErrorCode {
        code: "ab.cmd.group_kind_unsupported",
        category: Category::InvalidInput,
        message_id: "ab-cmd-group-kind-unsupported",
    };
    /// A group definition has instances; they are separated or deleted first.
    pub const GROUP_IN_USE: ErrorCode = ErrorCode {
        code: "ab.cmd.group_in_use",
        category: Category::Conflict,
        message_id: "ab-cmd-group-in-use",
    };
    /// A generated element of an instance was changed directly; a regeneration would overwrite it.
    /// A wall of an instance was split and its other piece is no element of the instance.
    pub const GROUP_PIECE: ErrorCode = ErrorCode {
        code: "ab.cmd.group_piece",
        category: Category::Conflict,
        message_id: "ab-cmd-group-piece",
    };
    /// Edit the group instead, or separate the instance.
    pub const GROUP_EDITED: ErrorCode = ErrorCode {
        code: "ab.cmd.group_edited",
        category: Category::Conflict,
        message_id: "ab-cmd-group-edited",
    };
    /// A storey mapped by a group instance cannot be removed until the instance is separated.
    pub const GROUP_LEVEL_MAPPED: ErrorCode = ErrorCode {
        code: "ab.cmd.group_level_mapped",
        category: Category::Conflict,
        message_id: "ab-cmd-group-level-mapped",
    };
    /// The object has no such field, or the field cannot be edited.
    pub const FIELD_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.field_unknown",
        category: Category::InvalidInput,
        message_id: "ab-cmd-field-unknown",
    };
    /// The value does not fit the field.
    pub const VALUE_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.value_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-value-invalid",
    };
    /// No step of the history can be made into a macro.
    pub const MACRO_EMPTY: ErrorCode = ErrorCode {
        code: "ab.macro.empty",
        category: Category::InvalidInput,
        message_id: "ab-macro-empty",
    };
    /// A macro would have too many steps.
    pub const MACRO_TOO_LONG: ErrorCode = ErrorCode {
        code: "ab.macro.too_long",
        category: Category::InvalidInput,
        message_id: "ab-macro-too-long",
    };
    /// The text is not a macro this version reads.
    pub const MACRO_UNREADABLE: ErrorCode = ErrorCode {
        code: "ab.macro.unreadable",
        category: Category::InvalidInput,
        message_id: "ab-macro-unreadable",
    };
    /// The number of selected elements does not fit the steps of a macro.
    pub const MACRO_SELECT: ErrorCode = ErrorCode {
        code: "ab.macro.select",
        category: Category::InvalidInput,
        message_id: "ab-macro-select",
    };
    /// The element a macro was recorded on is gone and none is selected.
    pub const MACRO_SELECT_FIRST: ErrorCode = ErrorCode {
        code: "ab.macro.select_first",
        category: Category::InvalidInput,
        message_id: "ab-macro-select-first",
    };
    /// No macro of the folder has the name.
    pub const MACRO_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.macro.unknown",
        category: Category::NotFound,
        message_id: "ab-macro-unknown",
    };
    /// The project has no object of the name a macro uses.
    pub const MACRO_MISSING: ErrorCode = ErrorCode {
        code: "ab.macro.missing",
        category: Category::NotFound,
        message_id: "ab-macro-missing",
    };
    /// The last storey of a building is deleted.
    pub const LAST_STOREY: ErrorCode = ErrorCode {
        code: "ab.cmd.last_storey",
        category: Category::Conflict,
        message_id: "ab-cmd-last-storey",
    };
    /// A floor or ceiling is made where the same one already is.
    pub const ELEMENT_IDENTICAL: ErrorCode = ErrorCode {
        code: "ab.cmd.element_identical",
        category: Category::Conflict,
        message_id: "ab-cmd-element-identical",
    };
    /// A storey is given the elevation of another storey of its building.
    pub const STOREY_ELEVATION_TAKEN: ErrorCode = ErrorCode {
        code: "ab.cmd.storey_elevation_taken",
        category: Category::Conflict,
        message_id: "ab-cmd-storey-elevation-taken",
    };
    /// The storey a stair rises to is deleted: the stair would rise to the next level instead.
    pub const STOREY_HAS_STAIR: ErrorCode = ErrorCode {
        code: "ab.cmd.storey_has_stair",
        category: Category::Conflict,
        message_id: "ab-cmd-storey-has-stair",
    };
    /// A programme has a wrong day, a task without a name, or tasks that wait for each other.
    pub const PROGRAMME_UNSOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.programme_unsound",
        category: Category::InvalidInput,
        message_id: "ab-programme-unsound",
    };
    /// A first programme is asked for while the project has one.
    pub const PROGRAMME_THERE: ErrorCode = ErrorCode {
        code: "ab.cmd.programme_there",
        category: Category::Conflict,
        message_id: "ab-cmd-programme-there",
    };
    /// A set of door hardware has no name, a kind that is not known or a wrong count.
    pub const HARDWARE_UNSOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.hardware_unsound",
        category: Category::InvalidInput,
        message_id: "ab-cmd-hardware-unsound",
    };
    /// The project has no hardware set of that name.
    pub const HARDWARE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.hardware_unknown",
        category: Category::NotFound,
        message_id: "ab-cmd-hardware-unknown",
    };
    /// There is no door or window to fit out, or none has hardware.
    pub const HARDWARE_NO_DOOR: ErrorCode = ErrorCode {
        code: "ab.cmd.hardware_no_door",
        category: Category::NotFound,
        message_id: "ab-cmd-hardware-no-door",
    };
    /// There is nothing to build, or no programme.
    pub const PROGRAMME_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.programme_empty",
        category: Category::NotFound,
        message_id: "ab-cmd-programme-empty",
    };
    /// Something a storey has from its typical storey is changed on the storey itself.
    pub const TYPICAL_EDITED: ErrorCode = ErrorCode {
        code: "ab.cmd.typical_edited",
        category: Category::Conflict,
        message_id: "ab-cmd-typical-edited",
    };
    /// A typical storey is asked to follow another one, or the storey itself.
    pub const TYPICAL_CHAIN: ErrorCode = ErrorCode {
        code: "ab.cmd.typical_chain",
        category: Category::Conflict,
        message_id: "ab-cmd-typical-chain",
    };
    /// A storey that is not empty is to become as another one.
    pub const TYPICAL_NOT_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.typical_not_empty",
        category: Category::Conflict,
        message_id: "ab-cmd-typical-not-empty",
    };
    /// No storeys, or too many, are to be added at once.
    pub const TYPICAL_COUNT: ErrorCode = ErrorCode {
        code: "ab.cmd.typical_count",
        category: Category::InvalidInput,
        message_id: "ab-cmd-typical-count",
    };
    /// Every room and storey has its heads and cabinets already, or there is no room.
    pub const FIRE_WATER_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.fire_water_nothing",
        category: Category::Conflict,
        message_id: "ab-cmd-fire-water-nothing",
    };
    /// None of the elements is a wall or floor that can be divided into panels.
    pub const PRECAST_NO_HOST: ErrorCode = ErrorCode {
        code: "ab.cmd.precast_no_host",
        category: Category::Conflict,
        message_id: "ab-cmd-precast-no-host",
    };
    /// No wall of the room has a place for a sink and a hob.
    pub const KITCHEN_NO_ROOM: ErrorCode = ErrorCode {
        code: "ab.cmd.kitchen_no_room",
        category: Category::Conflict,
        message_id: "ab-cmd-kitchen-no-room",
    };
    /// A section that runs askew is to be cut open in 3D.
    pub const VIEW_SKEWED: ErrorCode = ErrorCode {
        code: "ab.cmd.view_skewed",
        category: Category::InvalidInput,
        message_id: "ab-cmd-view-skewed",
    };
    /// The project has no bars a bending machine could make.
    pub const BVBS_NONE: ErrorCode = ErrorCode {
        code: "ab.cmd.bvbs_none",
        category: Category::Conflict,
        message_id: "ab-cmd-bvbs-none",
    };
    /// The project has no circuits and no low voltage devices.
    pub const CABLES_NONE: ErrorCode = ErrorCode {
        code: "ab.cmd.cables_none",
        category: Category::Conflict,
        message_id: "ab-cmd-cables-none",
    };
    /// Every storey has its low voltage devices already, or there is no room.
    pub const LOW_VOLTAGE_NOTHING: ErrorCode = ErrorCode {
        code: "ab.cmd.low_voltage_nothing",
        category: Category::Conflict,
        message_id: "ab-cmd-low-voltage-nothing",
    };
    /// No stack or downpipe ends at the ground of a building.
    pub const NO_OUTLET: ErrorCode = ErrorCode {
        code: "ab.cmd.no_outlet",
        category: Category::Conflict,
        message_id: "ab-cmd-no-outlet",
    };
    /// No gutter lacks a downpipe, or none can be given one.
    pub const NO_DOWNPIPE: ErrorCode = ErrorCode {
        code: "ab.cmd.no_downpipe",
        category: Category::Conflict,
        message_id: "ab-cmd-no-downpipe",
    };
    /// The building has no floor on columns or walls that carry, or its frame cannot stand.
    pub const NO_LATERAL_FRAME: ErrorCode = ErrorCode {
        code: "ab.cmd.no_lateral_frame",
        category: Category::Conflict,
        message_id: "ab-cmd-no-lateral-frame",
    };
    /// No panel fits on the roofs.
    pub const NO_SOLAR: ErrorCode = ErrorCode {
        code: "ab.cmd.no_solar",
        category: Category::Conflict,
        message_id: "ab-cmd-no-solar",
    };
    /// No ceiling has a grid.
    pub const NO_CEILING_GRID: ErrorCode = ErrorCode {
        code: "ab.cmd.no_ceiling_grid",
        category: Category::Conflict,
        message_id: "ab-cmd-no-ceiling-grid",
    };
    /// A roof or a wall cannot be framed.
    pub const NO_FRAME: ErrorCode = ErrorCode {
        code: "ab.cmd.no_frame",
        category: Category::Conflict,
        message_id: "ab-cmd-no-frame",
    };
    /// A storey that walls stand on is deleted. The walls are not deleted with it.
    pub const STOREY_HAS_WALLS: ErrorCode = ErrorCode {
        code: "ab.cmd.storey_has_walls",
        category: Category::Conflict,
        message_id: "ab-cmd-storey-has-walls",
    };
    /// The end point of a wall is the start point.
    pub const WALL_END_SAME: ErrorCode = ErrorCode {
        code: "ab.cmd.wall_end_same",
        category: Category::InvalidInput,
        message_id: "ab-cmd-wall-end-same",
    };
    /// The points and values of a shape give no walls.
    pub const WALL_SHAPE: ErrorCode = ErrorCode {
        code: "ab.cmd.wall_shape",
        category: Category::InvalidInput,
        message_id: "ab-cmd-wall-shape",
    };
    /// The points and values of a sketched shape give no outline.
    pub const OUTLINE_SHAPE: ErrorCode = ErrorCode {
        code: "ab.cmd.outline_shape",
        category: Category::InvalidInput,
        message_id: "ab-cmd-outline-shape",
    };
    /// An arc of a shape is tighter than a wall of this thickness can be built.
    pub const WALL_TIGHT: ErrorCode = ErrorCode {
        code: "ab.cmd.wall_tight",
        category: Category::InvalidInput,
        message_id: "ab-cmd-wall-tight",
    };
    /// A door or window is placed and no wall is named, picked or selected.
    pub const NO_WALL_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_wall_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-wall-selected",
    };
    /// An insert command names no door or window and the selection holds none.
    pub const NO_INSERT_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_insert_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-insert-selected",
    };
    /// A click or point for a room is in no closed loop of walls.
    pub const ROOM_NO_REGION: ErrorCode = ErrorCode {
        code: "ab.cmd.room_no_region",
        category: Category::InvalidInput,
        message_id: "ab-cmd-room-no-region",
    };
    /// No detail line is selected or named for a vehicle to follow.
    pub const VEHICLE_NO_LINE: ErrorCode = ErrorCode {
        code: "ab.cmd.vehicle_no_line",
        category: Category::InvalidInput,
        message_id: "ab-cmd-vehicle-no-line",
    };
    /// A ramp by sketch or one that turns is not divided for a vehicle.
    pub const VEHICLE_RAMP_SHAPE: ErrorCode = ErrorCode {
        code: "ab.cmd.vehicle_ramp_shape",
        category: Category::InvalidInput,
        message_id: "ab-cmd-vehicle-ramp-shape",
    };
    /// The lengths measured in a room fit no shape.
    pub const SURVEY_NO_ROOM: ErrorCode = ErrorCode {
        code: "ab.cmd.survey_no_room",
        category: Category::InvalidInput,
        message_id: "ab-cmd-survey-no-room",
    };
    /// The region of a click or point already has a room.
    pub const ROOM_REGION_TAKEN: ErrorCode = ErrorCode {
        code: "ab.cmd.room_region_taken",
        category: Category::Conflict,
        message_id: "ab-cmd-room-region-taken",
    };
    /// No enclosed region of the storey is without a room.
    pub const ROOM_NONE_MISSING: ErrorCode = ErrorCode {
        code: "ab.cmd.room_none_missing",
        category: Category::Conflict,
        message_id: "ab-cmd-room-none-missing",
    };
    /// A region is enclosed by walls but its boundary cannot be resolved, so it gets no room.
    pub const ROOM_REGION_UNRESOLVED: ErrorCode = ErrorCode {
        code: "ab.cmd.room_region_unresolved",
        category: Category::Conflict,
        message_id: "ab-cmd-room-region-unresolved",
    };
    /// A point lies in a region smaller than the least room area: a sliver between walls.
    pub const ROOM_REGION_SLIVER: ErrorCode = ErrorCode {
        code: "ab.cmd.room_region_sliver",
        category: Category::Conflict,
        message_id: "ab-cmd-room-region-sliver",
    };
    /// Every region without a room is smaller than the least room area.
    pub const ROOM_ONLY_SLIVERS: ErrorCode = ErrorCode {
        code: "ab.cmd.room_only_slivers",
        category: Category::Conflict,
        message_id: "ab-cmd-room-only-slivers",
    };
    /// The walls or the click do not make a closed outline for a floor.
    pub const FLOOR_NO_LOOP: ErrorCode = ErrorCode {
        code: "ab.cmd.floor_no_loop",
        category: Category::InvalidInput,
        message_id: "ab-cmd-floor-no-loop",
    };
    /// Two walls that follow each other in a floor outline are parallel and do not meet.
    pub const FLOOR_WALLS_PARALLEL: ErrorCode = ErrorCode {
        code: "ab.cmd.floor_walls_parallel",
        category: Category::InvalidInput,
        message_id: "ab-cmd-floor-walls-parallel",
    };
    /// An operation that would cut or offset the outline of a floor with arc edges, which it
    /// cannot keep.
    pub const FLOOR_ARCS_UNSUPPORTED: ErrorCode = ErrorCode {
        code: "ab.cmd.floor_arcs_unsupported",
        category: Category::InvalidInput,
        message_id: "ab-cmd-floor-arcs-unsupported",
    };
    /// A hole is added and no floor is named or selected.
    pub const NO_FLOOR_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_floor_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-floor-selected",
    };
    /// A floor has too many loops or points.
    pub const FLOOR_TOO_BIG: ErrorCode = ErrorCode {
        code: "ab.cmd.floor_too_big",
        category: Category::InvalidInput,
        message_id: "ab-cmd-floor-too-big",
    };
    /// A modify command names only objects it cannot move (storeys, levels).
    pub const NOT_MOVABLE: ErrorCode = ErrorCode {
        code: "ab.cmd.not_movable",
        category: Category::InvalidInput,
        message_id: "ab-cmd-not-movable",
    };
    /// A door or window alone is rotated or mirrored.
    pub const INSERT_ALONE: ErrorCode = ErrorCode {
        code: "ab.cmd.insert_alone",
        category: Category::InvalidInput,
        message_id: "ab-cmd-insert-alone",
    };
    /// The two points of a mirror line coincide.
    pub const MIRROR_AXIS: ErrorCode = ErrorCode {
        code: "ab.cmd.mirror_axis",
        category: Category::InvalidInput,
        message_id: "ab-cmd-mirror-axis",
    };
    /// Two terrain points at one place in plan have different heights.
    pub const TERRAIN_TWO_HEIGHTS: ErrorCode = ErrorCode {
        code: "ab.site.two_heights",
        category: Category::InvalidInput,
        message_id: "ab-site-two-heights",
    };
    /// The primary option of a set cannot be deleted.
    pub const OPTION_PRIMARY: ErrorCode = ErrorCode {
        code: "ab.option.primary",
        category: Category::InvalidInput,
        message_id: "ab-option-primary",
    };
    /// A foreign element (an imported shape) cannot be mirrored: nothing is changed.
    pub const FOREIGN_MIRROR: ErrorCode = ErrorCode {
        code: "ab.cmd.foreign_mirror",
        category: Category::InvalidInput,
        message_id: "ab-cmd-foreign-mirror",
    };
    /// The shape of an imported element cannot be moved or copied (its mesh does not decode).
    pub const FOREIGN_SHAPE: ErrorCode = ErrorCode {
        code: "ab.cmd.foreign_shape",
        category: Category::InvalidInput,
        message_id: "ab-cmd-foreign-shape",
    };
    /// A point or value is typed while a modify command still waits for its objects.
    pub const SELECT_BEFORE_POINTS: ErrorCode = ErrorCode {
        code: "ab.cmd.select_before_points",
        category: Category::InvalidInput,
        message_id: "ab-cmd-select-before-points",
    };
    /// The clipboard holds nothing to paste.
    pub const CLIPBOARD_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.clipboard_empty",
        category: Category::InvalidInput,
        message_id: "ab-cmd-clipboard-empty",
    };
    /// Paste to storey needs a storey, and none is selected.
    pub const STOREY_NOT_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.storey_not_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-storey-not-selected",
    };
    /// A shortcut file is not an exported table or names something that cannot be bound.
    pub const SHORTCUTS_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.shortcuts_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-shortcuts-invalid",
    };
    /// An identifier typed to select objects names no object.
    pub const OBJECT_NOT_FOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.object_not_found",
        category: Category::InvalidInput,
        message_id: "ab-cmd-object-not-found",
    };
    /// A field of an instance comes from its type and is not edited on the instance.
    pub const FIELD_FROM_TYPE: ErrorCode = ErrorCode {
        code: "ab.cmd.field_from_type",
        category: Category::InvalidInput,
        message_id: "ab-cmd-field-from-type",
    };
    /// No type of the kind has the name or identifier given.
    pub const TYPE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.type_unknown",
        category: Category::InvalidInput,
        message_id: "ab-cmd-type-unknown",
    };
    /// A type is still used by instances and no replacement was given.
    pub const TYPE_IN_USE: ErrorCode = ErrorCode {
        code: "ab.cmd.type_in_use",
        category: Category::Conflict,
        message_id: "ab-cmd-type-in-use",
    };
    /// The file is not a template a project can start from: it holds no project, site, building
    /// and storey, or cannot be read as a document.
    pub const TEMPLATE_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.template_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-template-invalid",
    };
    /// A project is started from a template in a document that already has elements.
    pub const TEMPLATE_TARGET_HAS_ELEMENTS: ErrorCode = ErrorCode {
        code: "ab.cmd.template_target_has_elements",
        category: Category::Conflict,
        message_id: "ab-cmd-template-target-has-elements",
    };
    /// The last type of a kind cannot be deleted.
    pub const TYPE_LAST: ErrorCode = ErrorCode {
        code: "ab.cmd.type_last",
        category: Category::Conflict,
        message_id: "ab-cmd-type-last",
    };
    /// None of the objects is of the kind of the type.
    pub const TYPE_KIND: ErrorCode = ErrorCode {
        code: "ab.cmd.type_kind",
        category: Category::InvalidInput,
        message_id: "ab-cmd-type-kind",
    };
    /// No wall lies at the picked point.
    pub const NO_WALL_AT: ErrorCode = ErrorCode {
        code: "ab.cmd.no_wall_at",
        category: Category::NotFound,
        message_id: "ab-cmd-no-wall-at",
    };
    /// The command is for straight walls and the wall is an arc.
    pub const ARC_WALL_UNSUPPORTED: ErrorCode = ErrorCode {
        code: "ab.cmd.arc_wall_unsupported",
        category: Category::InvalidInput,
        message_id: "ab-cmd-arc-wall-unsupported",
    };
    /// No wall face, wall center line or floor edge lies at the picked point.
    pub const NO_LINE_AT: ErrorCode = ErrorCode {
        code: "ab.cmd.no_line_at",
        category: Category::NotFound,
        message_id: "ab-cmd-no-line-at",
    };
    /// A wall is picked into place and nothing that can be picked lies at the point.
    pub const NOTHING_TO_PICK: ErrorCode = ErrorCode {
        code: "ab.cmd.nothing_to_pick",
        category: Category::NotFound,
        message_id: "ab-cmd-nothing-to-pick",
    };
    /// A wall already has the baseline the new one would get.
    pub const WALL_THERE: ErrorCode = ErrorCode {
        code: "ab.cmd.wall_there",
        category: Category::InvalidInput,
        message_id: "ab-cmd-wall-there",
    };
    /// The two lines are parallel and never meet.
    pub const PARALLEL: ErrorCode = ErrorCode {
        code: "ab.cmd.parallel",
        category: Category::InvalidInput,
        message_id: "ab-cmd-parallel",
    };
    /// The same wall was picked twice.
    pub const SAME_WALL: ErrorCode = ErrorCode {
        code: "ab.cmd.same_wall",
        category: Category::InvalidInput,
        message_id: "ab-cmd-same-wall",
    };
    /// The wall to keep as it is is neither of the two picked.
    pub const FIXED_ELSEWHERE: ErrorCode = ErrorCode {
        code: "ab.cmd.fixed_elsewhere",
        category: Category::InvalidInput,
        message_id: "ab-cmd-fixed-elsewhere",
    };
    /// A split would leave a piece shorter than the shortest wall.
    pub const SPLIT_END: ErrorCode = ErrorCode {
        code: "ab.cmd.split_end",
        category: Category::InvalidInput,
        message_id: "ab-cmd-split-end",
    };
    /// A door or window lies across the split point.
    pub const SPLIT_INSERT: ErrorCode = ErrorCode {
        code: "ab.cmd.split_insert",
        category: Category::Conflict,
        message_id: "ab-cmd-split-insert",
    };
    /// Two walls are not collinear, do not touch end to end, or differ in type, height, base, top or location line.
    pub const MERGE_REFUSED: ErrorCode = ErrorCode {
        code: "ab.cmd.merge_refused",
        category: Category::Conflict,
        message_id: "ab-cmd-merge-refused",
    };
    /// A door or window can only be arrayed along its own wall.
    pub const ARRAY_INSERT: ErrorCode = ErrorCode {
        code: "ab.cmd.array_insert",
        category: Category::InvalidInput,
        message_id: "ab-cmd-array-insert",
    };
    /// The selection holds no wall or floor to offset, or the side point lies on its line.
    pub const NOTHING_TO_OFFSET: ErrorCode = ErrorCode {
        code: "ab.cmd.nothing_to_offset",
        category: Category::InvalidInput,
        message_id: "ab-cmd-nothing-to-offset",
    };
    /// The command names no roof and none is selected.
    pub const NO_ROOF_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_roof_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-roof-selected",
    };
    /// A roof has no edge or vertex with the given number.
    pub const ROOF_EDGE_INDEX: ErrorCode = ErrorCode {
        code: "ab.cmd.roof_edge_index",
        category: Category::InvalidInput,
        message_id: "ab-cmd-roof-edge-index",
    };
    /// No roof or floor is above a wall to attach its top to.
    pub const NO_ATTACH_TARGET: ErrorCode = ErrorCode {
        code: "ab.cmd.no_attach_target",
        category: Category::NotFound,
        message_id: "ab-cmd-no-attach-target",
    };
    /// A wall top can attach only to a roof or a floor.
    pub const ATTACH_TARGET_KIND: ErrorCode = ErrorCode {
        code: "ab.cmd.attach_target_kind",
        category: Category::InvalidInput,
        message_id: "ab-cmd-attach-target-kind",
    };
    /// A slope cannot be read or is outside the range of a roof edge.
    pub const SLOPE_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.slope_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-slope-invalid",
    };
    /// No ceiling is named or selected.
    pub const NO_CEILING_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_ceiling_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-ceiling-selected",
    };
    /// A work plane needs a level, a grid, a reference plane or three points that make a plane.
    pub const NO_WORK_PLANE: ErrorCode = ErrorCode {
        code: "ab.cmd.no_work_plane",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-work-plane",
    };
    /// A grid or reference plane needs two points, or a wall to take its line from.
    pub const NO_LINE: ErrorCode = ErrorCode {
        code: "ab.cmd.no_line",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-line",
    };
    /// No panel and devices are named or selected to make a circuit of.
    pub const NO_CIRCUIT_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_circuit_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-circuit-selected",
    };
    /// The project has no family type of a lamp that gives light.
    pub const NO_LAMP: ErrorCode = ErrorCode {
        code: "ab.cmd.no_lamp",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-lamp",
    };
    /// No floor, roof or ceiling is named or selected to host a vertical opening.
    pub const NO_HOST_SELECTED: ErrorCode = ErrorCode {
        code: "ab.cmd.no_host_selected",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-host-selected",
    };
    /// A setting of a view that its template sets.
    pub const VIEW_CONTROLLED: ErrorCode = ErrorCode {
        code: "ab.cmd.view_controlled",
        category: Category::Conflict,
        message_id: "ab-cmd-view-controlled",
    };
    /// Two points of a detail item in a row are the same.
    pub const DETAIL_POINTS_COINCIDE: ErrorCode = ErrorCode {
        code: "ab.cmd.detail_points_coincide",
        category: Category::InvalidInput,
        message_id: "ab-error-detail-points-coincide",
    };
    /// The outline of a region crosses itself.
    pub const DETAIL_SELF_CROSSING: ErrorCode = ErrorCode {
        code: "ab.cmd.detail_self_crossing",
        category: Category::InvalidInput,
        message_id: "ab-error-detail-self-crossing",
    };
    /// An issued revision is locked.
    pub const REVISION_ISSUED: ErrorCode = ErrorCode {
        code: "ab.cmd.revision_issued",
        category: Category::Conflict,
        message_id: "ab-error-revision-issued",
    };
    /// A revision with clouds is not deleted.
    pub const REVISION_HAS_CLOUDS: ErrorCode = ErrorCode {
        code: "ab.cmd.revision_has_clouds",
        category: Category::Conflict,
        message_id: "ab-error-revision-has-clouds",
    };
    /// A crop needs two corners or elements drawn in the view.
    pub const VIEW_CROP: ErrorCode = ErrorCode {
        code: "ab.cmd.view_crop",
        category: Category::InvalidInput,
        message_id: "ab-error-view-crop",
    };
    /// The label of a room is put at a point the room does not hold.
    pub const ROOM_LABEL_FAR: ErrorCode = ErrorCode {
        code: "ab.cmd.room_label_far",
        category: Category::InvalidInput,
        message_id: "ab-cmd-room-label-far",
    };
    /// Interior elevations need an enclosed room.
    pub const ROOM_NOT_ENCLOSED: ErrorCode = ErrorCode {
        code: "ab.cmd.room_not_enclosed",
        category: Category::InvalidInput,
        message_id: "ab-error-room-not-enclosed",
    };
    /// A plane of a view's range is out of order.
    pub const RANGE_ORDER: ErrorCode = ErrorCode {
        code: "ab.cmd.range_order",
        category: Category::InvalidInput,
        message_id: "ab-cmd-range-order",
    };
    /// A named view setting is out of bounds.
    pub const VIEW_SETTING: ErrorCode = ErrorCode {
        code: "ab.cmd.view_setting",
        category: Category::InvalidInput,
        message_id: "ab-cmd-view-setting",
    };
    /// The object named as a phase is not one, or the document has no phases.
    pub const PHASE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.phase_unknown",
        category: Category::NotFound,
        message_id: "ab-cmd-phase-unknown",
    };
    /// Nothing is built or demolished in the phase, so there is no storey to make plans of.
    pub const PHASE_NO_WORK: ErrorCode = ErrorCode {
        code: "ab.cmd.phase_no_work",
        category: Category::NotFound,
        message_id: "ab-cmd-phase-no-work",
    };
    /// An element would be demolished before it is created.
    pub const PHASE_ORDER: ErrorCode = ErrorCode {
        code: "ab.cmd.phase_order",
        category: Category::InvalidInput,
        message_id: "ab-cmd-phase-order",
    };
    /// A phase name is empty, too long or already used.
    pub const PHASE_NAME: ErrorCode = ErrorCode {
        code: "ab.cmd.phase_name",
        category: Category::InvalidInput,
        message_id: "ab-cmd-phase-name",
    };
    /// The document has the most phases it can hold.
    pub const PHASE_LIMIT: ErrorCode = ErrorCode {
        code: "ab.cmd.phase_limit",
        category: Category::InvalidInput,
        message_id: "ab-cmd-phase-limit",
    };
    /// A height file is no grid of heights that can be read.
    pub const HEIGHT_FILE: ErrorCode = ErrorCode {
        code: "ab.cmd.height_file",
        category: Category::InvalidInput,
        message_id: "ab-cmd-height-file",
    };
    /// A height file has no heights around the project.
    pub const HEIGHT_FAR: ErrorCode = ErrorCode {
        code: "ab.cmd.height_far",
        category: Category::InvalidInput,
        message_id: "ab-cmd-height-far",
    };
    /// Nothing says where on the earth the project stands.
    pub const PLACE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.place_unknown",
        category: Category::InvalidInput,
        message_id: "ab-cmd-place-unknown",
    };
    /// The project has nothing to set out.
    pub const SETOUT_EMPTY: ErrorCode = ErrorCode {
        code: "ab.cmd.setout_empty",
        category: Category::NotFound,
        message_id: "ab-cmd-setout-empty",
    };
    /// A line of a point file is not `x, y, z`, or the file is too large.
    pub const POINT_FILE: ErrorCode = ErrorCode {
        code: "ab.cmd.point_file",
        category: Category::InvalidInput,
        message_id: "ab-cmd-point-file",
    };
    /// No way of the asked width leads from the start of a path to its end.
    pub const TRAVEL_NO_WAY: ErrorCode = ErrorCode {
        code: "ab.cmd.travel_no_way",
        category: Category::NotFound,
        message_id: "ab-cmd-travel-no-way",
    };
    /// A storey has no door to the outside and no stair.
    pub const TRAVEL_NO_EXIT: ErrorCode = ErrorCode {
        code: "ab.cmd.travel_no_exit",
        category: Category::NotFound,
        message_id: "ab-cmd-travel-no-exit",
    };
    /// There is no level above for an escalator to climb to.
    pub const CONVEYOR_LEVEL: ErrorCode = ErrorCode {
        code: "ab.cmd.conveyor_level",
        category: Category::InvalidInput,
        message_id: "ab-cmd-conveyor-level",
    };
    /// A hole does not lie inside a straight beam.
    pub const HOLE_OUTSIDE: ErrorCode = ErrorCode {
        code: "ab.cmd.hole_outside",
        category: Category::InvalidInput,
        message_id: "ab-cmd-hole-outside",
    };
    /// No segment of a parking line has room for a stall.
    pub const PARKING_SHORT: ErrorCode = ErrorCode {
        code: "ab.cmd.parking_short",
        category: Category::InvalidInput,
        message_id: "ab-cmd-parking-short",
    };
    /// Nothing an excavation is made for stands in the ground.
    pub const NOTHING_SUNK: ErrorCode = ErrorCode {
        code: "ab.cmd.nothing_sunk",
        category: Category::InvalidInput,
        message_id: "ab-cmd-nothing-sunk",
    };
    /// The project has no price list of that name.
    pub const PRICE_LIST_NOT_FOUND: ErrorCode = ErrorCode {
        code: "ab.cmd.price_list_not_found",
        category: Category::NotFound,
        message_id: "ab-cmd-price-list-not-found",
    };
    /// The project has no work items to keep.
    pub const NO_BILL: ErrorCode = ErrorCode {
        code: "ab.cmd.no_bill",
        category: Category::InvalidInput,
        message_id: "ab-cmd-no-bill",
    };
    /// Plants are asked for where none or too many have room.
    pub const PLANT_COUNT: ErrorCode = ErrorCode {
        code: "ab.cmd.plant_count",
        category: Category::InvalidInput,
        message_id: "ab-cmd-plant-count",
    };
    /// The last plan view of a storey is deleted.
    pub const LAST_VIEW: ErrorCode = ErrorCode {
        code: "ab.cmd.last_view",
        category: Category::Conflict,
        message_id: "ab-cmd-last-view",
    };
    /// No selection set has the given name, or the document has none.
    pub const SET_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.set_unknown",
        category: Category::NotFound,
        message_id: "ab-cmd-set-unknown",
    };
    /// A sheet size asks for an ISO paper that is not A0 to A4.
    pub const SHEET_PAPER: ErrorCode = ErrorCode {
        code: "ab.cmd.sheet_paper",
        category: Category::InvalidInput,
        message_id: "ab-cmd-sheet-paper",
    };
    /// A sheet size is not a width and a height within the range of sheets.
    pub const SHEET_SIZE_INVALID: ErrorCode = ErrorCode {
        code: "ab.cmd.sheet_size_invalid",
        category: Category::InvalidInput,
        message_id: "ab-cmd-sheet-size-invalid",
    };
    /// No schedule has the given identifier or name.
    pub const SCHEDULE_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.schedule_unknown",
        category: Category::NotFound,
        message_id: "ab-cmd-schedule-unknown",
    };
    /// A schedule has no row with the given number.
    pub const SCHEDULE_ROW_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.cmd.schedule_row_unknown",
        category: Category::NotFound,
        message_id: "ab-cmd-schedule-row-unknown",
    };
    /// A cell of a calculated field is edited.
    pub const SCHEDULE_CELL_COMPUTED: ErrorCode = ErrorCode {
        code: "ab.cmd.schedule_cell_computed",
        category: Category::InvalidInput,
        message_id: "ab-cmd-schedule-cell-computed",
    };
    /// A cell of a measured or derived column is edited.
    pub const SCHEDULE_CELL_DERIVED: ErrorCode = ErrorCode {
        code: "ab.cmd.schedule_cell_derived",
        category: Category::InvalidInput,
        message_id: "ab-cmd-schedule-cell-derived",
    };
    /// A material color is not written `#rrggbb`.
    pub const MATERIAL_COLOR: ErrorCode = ErrorCode {
        code: "ab.cmd.material_color",
        category: Category::InvalidInput,
        message_id: "ab-cmd-material-color",
    };
    /// A value of a material is out of its range or not one of its choices.
    pub const MATERIAL_VALUE: ErrorCode = ErrorCode {
        code: "ab.cmd.material_value",
        category: Category::InvalidInput,
        message_id: "ab-cmd-material-value",
    };
    /// A material that a type uses is deleted.
    pub const MATERIAL_IN_USE: ErrorCode = ErrorCode {
        code: "ab.cmd.material_in_use",
        category: Category::Conflict,
        message_id: "ab-cmd-material-in-use",
    };
}
