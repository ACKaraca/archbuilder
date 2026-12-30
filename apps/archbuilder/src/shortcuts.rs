//! Two-letter command shortcuts, typed over the viewport or in the command line.
//!
//! Typing over the viewport goes to the command line, where the text shows as it accumulates. With no
//! command running, the text is resolved like a command name: a complete shortcut starts its command
//! at once ([`immediate`]) unless a longer command name starts with it (`wa` could become `wall`,
//! so it waits); anything else waits for Enter or Space, which start the shortcut it is, else the
//! command name or alias it names.
//!
//! The table is [`defaults`] with the overrides of the setting [`SETTING`] applied. The setting is
//! text: bindings separated by `;`, each `XX=command`; an empty command removes the default
//! binding of `XX`. The same table is exported and imported as a small JSON file
//! ([`Table::to_json`], [`Table::from_json`]).

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, Result};

/// The setting that holds the overrides of the default table.
pub const SETTING: &str = "archbuilder.shortcuts";

/// The most bindings a table or an imported file holds.
const MAX_BINDINGS: usize = 1024;

/// The format name of the exported file.
const FORMAT: &str = "archbuilder-shortcuts";

/// What the commands named by the default table are: registered commands and the interface
/// commands the controller handles itself (see [`crate::interaction`]).
pub mod ui {
    /// Moves the selection by small steps: `x` to the right and `y` up, on the screen.
    pub const NUDGE: &str = "archbuilder.view.nudge";
    /// Steps to the next or previous snap candidate under the pointer (F4, Shift+F4).
    pub const NEXT_SNAP: &str = "archbuilder.view.next_snap";
    /// Repeats the last command.
    pub const REPEAT: &str = "archbuilder.view.repeat";
    /// Selects every object of the active storey that is not hidden.
    pub const SELECT_ALL: &str = "archbuilder.select.all";
    /// Selects every object of the kinds in the selection.
    pub const SELECT_KIND: &str = "archbuilder.select.all_of_kind";
    /// Restores the previous selection.
    pub const SELECT_PREVIOUS: &str = "archbuilder.select.previous";
    /// Keeps only the walls (or doors, windows, floors, rooms) of the selection; the kind is the
    /// `kind` parameter.
    pub const SELECT_ONLY: &str = "archbuilder.select.only";
    /// Selects objects by identifier; the identifiers are the `objects` parameter or typed.
    pub const SELECT_ID: &str = "archbuilder.select.by_id";
    /// Copies the selection to the clipboard.
    pub const COPY: &str = "archbuilder.clipboard.copy";
    /// Copies the selection to the clipboard and deletes it (one undo step).
    pub const CUT: &str = "archbuilder.clipboard.cut";
    /// Hides the selected objects.
    pub const HIDE: &str = "archbuilder.view.hide";
    /// Shows only the selected objects.
    pub const ISOLATE: &str = "archbuilder.view.isolate";
    /// Hides every object of the kinds in the selection.
    pub const HIDE_KIND: &str = "archbuilder.view.hide_category";
    /// Shows only the objects of the kinds in the selection.
    pub const ISOLATE_KIND: &str = "archbuilder.view.isolate_category";
    /// Ends the temporary hide and isolation.
    pub const RESET_VISIBILITY: &str = "archbuilder.view.reset";
    /// Makes a plan view (the `view` parameter), the plan view of the active storey (`plan`) or the
    /// Saves a copy of the default 3D view, with its camera when `shown` says it is open.
    pub const DUPLICATE_DEFAULT_3D: &str = "archbuilder.view.duplicate_default_3d";
    /// Saves a copy of the default 3D view and places it on a sheet (`sheet`, `x`, `y`).
    pub const PLACE_DEFAULT_3D: &str = "archbuilder.sheet.place_default_3d";
    /// 3D view (`3d`) the view of the viewport.
    pub const OPEN_VIEW: &str = "archbuilder.view.open";
    /// Sets the visual style (the `style` parameter: `wireframe`, `hidden_line`, `shaded`,
    /// `shaded_with_edges`, `consistent_colors`) of the open 3D view.
    pub const VIEW_STYLE: &str = "archbuilder.view.visual_style";
    /// Sets how the open 3D view is displayed (the parameters of `archbuilder.view.set_display`
    /// but the view); without parameters opens the window with the options.
    pub const VIEW_DISPLAY: &str = "archbuilder.view.display_options";
    /// Makes a saved 3D view of the viewport's camera and opens it.
    pub const NEW_VIEW_3D: &str = "archbuilder.view.new_3d";
    /// Stores the viewport's camera in the open saved 3D view.
    pub const SAVE_CAMERA: &str = "archbuilder.view.save_camera";
    /// Adds the viewport's camera to the walk of the open 3D view.
    pub const ADD_CAMERA: &str = "archbuilder.view.add_camera";
    /// Plays the walk of the open 3D view, or stops it.
    pub const PLAY: &str = "archbuilder.view.play";
    /// Opens the window that saves the 3D view as a picture and its walk as a video.
    pub const PICTURE: &str = "archbuilder.view.picture";
    /// Opens the window with the diagrams of the frame analysis.
    pub const RESULTS: &str = "archbuilder.view.results";
    /// Opens the window with the energy, the carbon and the daylight of the building.
    pub const PERFORMANCE: &str = "archbuilder.view.performance";
    /// Opens the window that finds a building in the linked scans.
    pub const SCAN: &str = "archbuilder.scan.window";
    /// Opens the window that holds the design options and volumes for the site against each other.
    pub const COMPARE: &str = "archbuilder.view.compare";
    /// Opens the window with the upkeep of the equipment and the data sheets of the rooms.
    pub const MAINTENANCE: &str = "archbuilder.view.maintenance";
    /// Opens the window with the comfort of the rooms, the wind and the sun on the facades.
    pub const COMFORT: &str = "archbuilder.view.comfort";
    /// Opens or closes the window that publishes sets of files and prints.
    pub const PUBLISH: &str = "archbuilder.file.publish_window";
    /// Opens or closes the window with the light of the rooms and the loads of the panels.
    pub const ELECTRIC: &str = "archbuilder.view.electric";
    /// Opens the window of the reinforcement check.
    pub const REBAR_CHECK: &str = "archbuilder.view.rebar_check";
    /// Opens the window of the pressures of ducts and pipes.
    pub const PRESSURE: &str = "archbuilder.view.pressure";
    /// Opens the window of leaving the building in a fire.
    pub const EGRESS: &str = "archbuilder.view.egress";
    /// Opens or closes the window of the development ratios and the room program.
    pub const TARGETS: &str = "archbuilder.project.targets_window";
    /// Opens or closes the window of the permit drawings.
    pub const PERMIT: &str = "archbuilder.project.permit_window";
    /// Opens or closes the window of the key tables.
    pub const KEY_TABLES: &str = "archbuilder.schedule.key_tables_window";
    /// Opens or closes the window of the detail library.
    pub const DETAILS: &str = "archbuilder.detail.library_window";
    /// Opens or closes the window of the keynotes.
    pub const KEYNOTES: &str = "archbuilder.keynote.window";
    /// Opens or closes the window of the price library.
    pub const PRICES: &str = "archbuilder.view.prices";
    /// Opens or closes the window of the codes and requirements of the IFC file.
    pub const IFC_DATA: &str = "archbuilder.view.ifc_data";
    /// Opens or closes the window that numbers elements.
    pub const NUMBERING: &str = "archbuilder.element.numbering_window";
    /// Opens or closes the window of the door hardware.
    pub const HARDWARE: &str = "archbuilder.door.hardware_window";
    /// Opens or closes the window of the construction programme.
    pub const PROGRAMME: &str = "archbuilder.project.programme_window";
    /// Opens or closes the window of the tiles.
    pub const TILING: &str = "archbuilder.room.tiling_window";
    /// Opens or closes the window of rain and waste water.
    pub const DRAINAGE: &str = "archbuilder.system.drainage_window";
    /// Opens or closes the window of the water against fire.
    pub const FIRE_WATER: &str = "archbuilder.system.fire_water_window";
    /// Opens or closes the window of the second language of the sheets.
    pub const BILINGUAL: &str = "archbuilder.sheet.bilingual_window";
    /// Opens or closes the window of the kitchen.
    pub const KITCHEN: &str = "archbuilder.room.kitchen_window";
    /// Opens or closes the window of how a stair is built.
    pub const STAIR_BUILD: &str = "archbuilder.structure.stair_window";
    /// Opens or closes the window of the masonry check.
    pub const MASONRY: &str = "archbuilder.view.masonry";
    /// Opens or closes the window of the protection against lightning.
    pub const LIGHTNING: &str = "archbuilder.view.lightning";
    /// Opens or closes the window of the building site.
    pub const SITE_WORKS: &str = "archbuilder.view.site_works";
    /// Opens or closes the window of the landscape.
    pub const LANDSCAPE: &str = "archbuilder.view.landscape";
    /// Opens or closes the window of the room acoustics.
    pub const ACOUSTICS: &str = "archbuilder.view.acoustics";
    /// Opens or closes the window of the elevator traffic.
    pub const ELEVATOR_TRAFFIC: &str = "archbuilder.elevator.traffic_window";
    /// Opens or closes the window of vehicles and their ramps.
    pub const VEHICLE: &str = "archbuilder.vehicle.window";
    /// Opens or closes the window that puts the model in a photograph.
    pub const PHOTO_MATCH: &str = "archbuilder.view.photo_window";
    /// Opens or closes the window of the floor heating.
    pub const FLOOR_HEATING: &str = "archbuilder.room.heating_window";
    /// Opens or closes the window of a room measured by tape.
    pub const ROOM_SURVEY: &str = "archbuilder.room.survey_window";
    /// Opens or closes the window of the precast panels.
    pub const PRECAST: &str = "archbuilder.structure.precast_window";
    /// Opens or closes the window of the cables and trays.
    pub const CABLES: &str = "archbuilder.system.cable_window";
    /// Opens or closes the window of the gas installation.
    pub const GAS: &str = "archbuilder.system.gas_window";
    /// Opens or closes the window of the plant room.
    pub const PLANT_ROOM: &str = "archbuilder.system.plant_room_window";
    /// Opens or closes the window that furnishes rooms.
    pub const FURNISH: &str = "archbuilder.view.furnish_window";
    /// Opens or closes the window of the auditorium and the stand.
    pub const SEATING: &str = "archbuilder.view.seating_window";
    /// Opens or closes the window of letters and signs.
    pub const LETTERING: &str = "archbuilder.view.lettering_window";
    /// Opens or closes the window of the fireplace and the pool.
    pub const HEARTH: &str = "archbuilder.view.hearth_window";
    /// Opens or closes the window of the ventilation.
    pub const VENTILATION: &str = "archbuilder.view.ventilation_window";
    /// Opens or closes the window of arcades and surrounds.
    pub const ARCADES: &str = "archbuilder.view.arcade_window";
    /// Opens or closes the window of the made-to-measure cabinets.
    pub const CABINETS: &str = "archbuilder.view.cabinet_window";
    /// Opens or closes the window that chooses from an IFC file.
    pub const IFC_CHOICE: &str = "archbuilder.view.ifc_choice_window";
    /// Opens or closes the window of the switches and their lamps.
    pub const SWITCHES: &str = "archbuilder.view.switch_window";
    /// Opens or closes the window of the radiators.
    pub const RADIATORS: &str = "archbuilder.view.radiator_window";
    /// Opens or closes the window that finds a tool by its name.
    pub const FIND_TOOL: &str = "archbuilder.view.find_tool";
    /// Opens or closes the window of the escape lighting.
    pub const ESCAPE_LIGHTING: &str = "archbuilder.view.escape_window";
    /// Opens or closes the window of the thermal bridges.
    pub const BRIDGES: &str = "archbuilder.view.bridges_window";
    /// Opens or closes the window of the low voltage.
    pub const LOW_VOLTAGE: &str = "archbuilder.system.low_voltage_window";
    /// Opens or closes the window of earthquake and wind.
    pub const LATERAL: &str = "archbuilder.structure.lateral_window";
    /// Opens or closes the window of free forms.
    pub const FREE: &str = "archbuilder.view.free_window";
    /// Opens or closes the dialog that starts an element modeled in place.
    pub const IN_PLACE: &str = "archbuilder.view.in_place";
    /// Starts a session for a new element: its `name` and `category`.
    pub const IN_PLACE_START: &str = "archbuilder.view.in_place_start";
    /// Opens a session on an element modeled in place: the `element`, else the selected one.
    pub const IN_PLACE_EDIT: &str = "archbuilder.view.in_place_edit";
    /// Does a word of the open session: `do`.
    pub const IN_PLACE_DO: &str = "archbuilder.view.in_place_do";
    /// Opens or closes the window of the solar panels.
    pub const SOLAR: &str = "archbuilder.view.solar_window";
    /// Opens or closes the window of cold, damp and noise.
    pub const ENVELOPE: &str = "archbuilder.view.envelope_window";
    /// Opens or closes the window of the frames of roofs, walls and floors.
    pub const FRAME: &str = "archbuilder.structure.frame_window";
    /// Opens or closes the window of the clash rules.
    pub const CLASH_RULES: &str = "archbuilder.view.clash_rules_window";
    /// Opens or closes the window of the typical storeys.
    pub const TYPICAL: &str = "archbuilder.storey.typical_window";
    /// Opens the window of a plan view's range and underlay (`view`, else the open plan).
    pub const PLAN_RANGE: &str = "archbuilder.view.range_window";
    /// Opens or closes the window of the work plane.
    pub const WORK_PLANE_WINDOW: &str = "archbuilder.work_plane.window";
    /// Waits for a click on a face to set the work plane.
    pub const PICK_FACE: &str = "archbuilder.work_plane.pick_face";
    /// Waits for a click on an element to take the work plane it keeps.
    pub const PICK_ELEMENT: &str = "archbuilder.work_plane.pick_element";
    /// Shows or hides the work plane in the open view.
    pub const SHOW_PLANE: &str = "archbuilder.work_plane.show_here";
    /// Steps through the maps of the ground of the open view.
    pub const GROUND_MAP: &str = "archbuilder.view.ground_map_next";
    /// Opens or closes the window of the colours of the rooms of a plan.
    pub const COLOR_ROOMS: &str = "archbuilder.view.color_rooms_window";
    /// Opens or closes the window of the macros.
    pub const MACROS: &str = "archbuilder.macro.window";
    /// Opens or closes the window of the material browser.
    pub const MATERIAL_BROWSER: &str = "archbuilder.materials.browser";
    /// Opens or closes the window of the shared library.
    pub const LIBRARY: &str = "archbuilder.view.library_window";
    /// Runs a macro: its `text` or its `name`.
    pub const MACRO_RUN: &str = "archbuilder.macro.run";
    /// Opens or closes the window of the node graphs.
    pub const GRAPHS: &str = "archbuilder.graph.window";
    /// Runs a node graph: the record `graph` or the one called `name`.
    pub const GRAPH_RUN: &str = "archbuilder.graph.run";
    /// Switches the section box of the open saved 3D view on or off.
    pub const SECTION_BOX: &str = "archbuilder.view.toggle_section_box";
    /// Shows the hidden elements of the open view, colored, or hides them again.
    pub const REVEAL: &str = "archbuilder.view.reveal_hidden";
    /// Hides the selected elements in the plan view that is open: the view's own list, saved and
    /// undone with the document.
    pub const HIDE_IN_VIEW: &str = "archbuilder.view.hide_in_view";
    /// Shows every element the open plan view's own list hides again.
    pub const SHOW_IN_VIEW: &str = "archbuilder.view.show_in_view";
    /// Frames the whole drawing.
    pub const ZOOM_EXTENTS: &str = "archbuilder.view.zoom_extents";
    /// Switches snapping on or off (the `on` parameter, else the opposite of now).
    pub const SNAP: &str = "archbuilder.view.snap";
    /// Writes the shortcut table to a file (the `path` parameter, else next to the document).
    pub const EXPORT_SHORTCUTS: &str = "archbuilder.shortcuts.export";
    /// Reads a shortcut table from a file (the `path` parameter).
    pub const IMPORT_SHORTCUTS: &str = "archbuilder.shortcuts.import";
    /// Selects every object whose type is the type of a selected object.
    pub const SELECT_TYPE: &str = "archbuilder.select.all_of_type";
    /// Picks a type in the type selector (the `name` parameter): the next type of the running
    /// tool, else the type of the selected objects of that kind.
    pub const TYPE_PICK: &str = "archbuilder.type.pick";
    /// Starts the tool of the selected wall, floor, door or window with its type.
    pub const CREATE_SIMILAR: &str = "archbuilder.type.create_similar";
    /// Asks for a source object, then gives the objects clicked next its type.
    pub const MATCH_TYPE: &str = "archbuilder.type.match_pick";
    /// Opens the type editor on the type of the selection.
    pub const EDIT_TYPE: &str = "archbuilder.type.edit";
    /// Opens the family editor on the family of the selection.
    pub const EDIT_FAMILY: &str = "archbuilder.view.family_editor";
    /// Brings the assistance panel to the front.
    pub const ASSIST: &str = "archbuilder.view.assist";
    /// Opens the window that makes elements from the lines of an underlay.
    pub const TRACE: &str = "archbuilder.view.trace";
    /// Brings the warnings panel to the front.
    pub const WARNINGS: &str = "archbuilder.view.warnings";
    /// Brings the materials panel to the front.
    pub const MATERIALS: &str = "archbuilder.view.materials";
    /// Brings the visibility and graphics panel of the open view to the front.
    pub const GRAPHICS: &str = "archbuilder.view.graphics";
    /// Selects the objects of the `objects` parameter and frames them in the view.
    pub const ZOOM_TO: &str = "archbuilder.view.zoom_to";
}

/// The default bindings: two letters and the command each starts.
#[must_use]
pub fn defaults() -> Vec<(&'static str, &'static str)> {
    use archbuilder_commands::edit;
    use archbuilder_commands::floor::FLOOR_CREATE;
    use archbuilder_commands::insert::{DOOR_PLACE, WINDOW_PLACE};
    use archbuilder_commands::modify::{
        CLIPBOARD_PASTE, CLIPBOARD_PASTE_TO_STOREY, MODIFY_COPY, MODIFY_MIRROR, MODIFY_MOVE,
        MODIFY_ROTATE,
    };
    use archbuilder_commands::room::ROOM_PLACE;
    use archbuilder_commands::wall::{OBJECT_DELETE, WALL_CREATE};
    vec![
        ("WA", WALL_CREATE),
        ("DR", DOOR_PLACE),
        ("WN", WINDOW_PLACE),
        ("FL", FLOOR_CREATE),
        ("EB", archbuilder_commands::floor::FLOOR_EDIT_BOUNDARY),
        ("RM", ROOM_PLACE),
        ("ST", archbuilder_commands::stair::STAIR_CREATE),
        ("RF", archbuilder_commands::roof::ROOF_CREATE),
        ("AT", archbuilder_commands::roof::WALL_ATTACH_TOP),
        ("DT", archbuilder_commands::roof::WALL_DETACH_TOP),
        ("CL", archbuilder_commands::ceiling::CEILING_CREATE),
        ("OP", archbuilder_commands::insert::OPENING_PLACE),
        ("SH", archbuilder_commands::opening::SHAFT_CREATE),
        ("VO", archbuilder_commands::opening::VERTICAL_OPENING_CREATE),
        ("MV", MODIFY_MOVE),
        ("CP", MODIFY_COPY),
        ("RT", MODIFY_ROTATE),
        ("MR", MODIFY_MIRROR),
        ("AL", edit::MODIFY_ALIGN),
        ("OF", edit::MODIFY_OFFSET),
        ("TR", edit::MODIFY_TRIM),
        ("TB", edit::MODIFY_TRIM_TO),
        ("TM", edit::MODIFY_TRIM_MANY),
        ("SL", edit::WALL_SPLIT),
        ("MG", edit::WALL_MERGE),
        ("AR", edit::MODIFY_ARRAY),
        ("RA", edit::MODIFY_ARRAY_RADIAL),
        ("PN", edit::ELEMENT_PIN),
        ("UP", edit::ELEMENT_UNPIN),
        ("WR", ui::WARNINGS),
        ("VG", ui::GRAPHICS),
        ("DL", OBJECT_DELETE),
        ("CB", ui::COPY),
        ("CU", ui::CUT),
        ("PS", CLIPBOARD_PASTE),
        ("PT", CLIPBOARD_PASTE_TO_STOREY),
        ("RR", ui::REPEAT),
        ("SA", ui::SELECT_ALL),
        ("SK", ui::SELECT_KIND),
        ("WP", ui::PICK_FACE),
        ("SP", ui::SELECT_PREVIOUS),
        ("HD", ui::HIDE),
        ("IS", ui::ISOLATE),
        ("HK", ui::HIDE_KIND),
        ("IK", ui::ISOLATE_KIND),
        ("RV", ui::RESET_VISIBILITY),
        ("ZE", ui::ZOOM_EXTENTS),
        ("SN", ui::SNAP),
        ("CS", ui::CREATE_SIMILAR),
        ("MT", ui::MATCH_TYPE),
        ("UD", arc_app::commands::EDIT_UNDO),
    ]
}

/// The action that carries `intent` out. A command of the window alone is not registered: only a
/// start reaches the controller, an intent ends on the command line as unknown.
pub(crate) fn action(intent: arc_ui::Intent) -> arc_app::shell::Action {
    let window = [
        ui::PLAN_RANGE,
        ui::PICK_FACE,
        ui::PICK_ELEMENT,
        ui::OPEN_VIEW,
        ui::CLASH_RULES,
    ];
    if window.contains(&intent.command.as_str()) {
        arc_app::shell::Action::Start(intent)
    } else {
        arc_app::shell::Action::Intent(intent)
    }
}

/// A table of bindings, by upper-case letter pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    map: BTreeMap<String, String>,
}

/// `text` with the dotless and dotted i of a Turkish keyboard read as the letter i.
fn latin_i(text: &str) -> String {
    text.replace(['ı', 'İ'], "i")
}

/// `keys` as a binding key: two ASCII letters, upper case.
fn key_of(keys: &str) -> Option<String> {
    let k = latin_i(keys.trim()).to_ascii_uppercase();
    (k.len() == 2 && k.bytes().all(|b| b.is_ascii_uppercase())).then_some(k)
}

impl Default for Table {
    fn default() -> Self {
        Self {
            map: defaults()
                .into_iter()
                .map(|(k, c)| (k.to_owned(), c.to_owned()))
                .collect(),
        }
    }
}

impl Table {
    /// The default table with the overrides of the setting text applied; malformed parts are
    /// skipped.
    #[must_use]
    pub fn with_overrides(text: &str) -> Self {
        let mut table = Self::default();
        for part in text.split(';').take(MAX_BINDINGS) {
            let Some((keys, command)) = part.split_once('=') else {
                continue;
            };
            let Some(key) = key_of(keys) else {
                continue;
            };
            let command = command.trim();
            if command.is_empty() {
                table.map.remove(&key);
            } else {
                table.map.insert(key, command.to_owned());
            }
        }
        table
    }

    /// The setting text that turns the default table into this one.
    #[must_use]
    pub fn overrides(&self) -> String {
        let base = Self::default();
        let mut parts: Vec<String> = self
            .map
            .iter()
            .filter(|(k, c)| base.map.get(*k) != Some(*c))
            .map(|(k, c)| format!("{k}={c}"))
            .collect();
        parts.extend(
            base.map
                .keys()
                .filter(|k| !self.map.contains_key(*k))
                .map(|k| format!("{k}=")),
        );
        parts.join(";")
    }

    /// The command bound to `keys` (two letters, any case).
    #[must_use]
    pub fn command(&self, keys: &str) -> Option<&str> {
        self.map.get(&key_of(keys)?).map(String::as_str)
    }

    /// Whether a binding starts with the letter `first`.
    #[must_use]
    pub fn begins_with(&self, first: char) -> bool {
        let f = match first {
            'ı' | 'İ' => 'I',
            c => c.to_ascii_uppercase(),
        };
        self.map.keys().any(|k| k.starts_with(f))
    }

    /// The bindings in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.map.iter().map(|(k, c)| (k.as_str(), c.as_str()))
    }

    /// The table as the text of a small JSON file.
    #[must_use]
    pub fn to_json(&self) -> String {
        let bindings: serde_json::Map<String, serde_json::Value> = self
            .map
            .iter()
            .map(|(k, c)| (k.clone(), serde_json::Value::String(c.clone())))
            .collect();
        let file = serde_json::json!({"format": FORMAT, "version": 1, "bindings": bindings});
        serde_json::to_string_pretty(&file).unwrap_or_default()
    }

    /// The table of an exported file. `known` says whether a command identifier can be started.
    ///
    /// # Errors
    /// `ab.cmd.shortcuts_invalid` when the text is not an exported table, has a key that is not
    /// two letters, or names a command that `known` refuses.
    pub fn from_json(text: &str, known: &dyn Fn(&str) -> bool) -> Result<Self> {
        let invalid = || Error::new(archbuilder_commands::error::codes::SHORTCUTS_INVALID);
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| invalid())?;
        if value.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT) {
            return Err(invalid());
        }
        let bindings = value
            .get("bindings")
            .and_then(serde_json::Value::as_object)
            .filter(|b| b.len() <= MAX_BINDINGS)
            .ok_or_else(invalid)?;
        let mut map = BTreeMap::new();
        for (keys, command) in bindings {
            let command = command.as_str().filter(|c| known(c)).ok_or_else(invalid)?;
            map.insert(key_of(keys).ok_or_else(invalid)?, command.to_owned());
        }
        Ok(Self { map })
    }
}

/// The words that take arguments, so Space after them continues the text.
pub const ARGUMENT_NAMES: &[&str] = &[
    "selectid",
    "selid",
    "exportkeys",
    "importkeys",
    "pastestorey",
];

/// Words the line understands that no registered command carries.
const TYPED_WORDS: &[&str] = &[
    "selectall",
    "unhide",
    "reveal",
    "goster",
    "slab",
    "doseme",
    "döşeme",
    "kapi",
    "tasi",
    "taşı",
    "dondur",
    "hizala",
    "otele",
    "ötele",
    "kirp",
    "kırp",
    "bol",
    "böl",
    "birlestir",
    "birleştir",
    "dizi",
    "erase",
    "sil",
    "cut",
    "railing",
    "korkuluk",
    "ramp",
    "rampa",
    "createsimilar",
    "selecttype",
    "tipisec",
    "benzerini",
    "matchtype",
    "tipesle",
    "edittype",
    "tipduzenle",
    "repeat",
    "snap",
];

/// The command names and aliases a typed text could be the start of, read from the commands
/// themselves: every dot-separated part of an identifier, the user aliases, the labels in each
/// localizer (the whole label and each of its words), the identifiers of the shortcut table, and a
/// few words only the line knows. A command added to the product is in it without a list to keep.
#[must_use]
pub fn command_names(
    registries: &[&arc_command::Registry],
    localizers: &[&arc_app::locale::Localizer],
    table: &Table,
) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    let add_id = |id: &str, names: &mut BTreeSet<String>| {
        names.extend(id.split('.').map(str::to_lowercase));
    };
    for registry in registries {
        for spec in registry.iter() {
            add_id(spec.id(), &mut names);
            for localizer in localizers {
                let label = localizer.format(spec.label(), &[]).text.to_lowercase();
                names.extend(label.split_whitespace().map(str::to_owned));
                names.insert(label);
            }
        }
        for (alias, _) in registry.user_aliases() {
            names.insert(alias.to_lowercase());
        }
    }
    for (_, command) in table.iter() {
        add_id(command, &mut names);
    }
    names.extend(
        TYPED_WORDS
            .iter()
            .chain(ARGUMENT_NAMES)
            .map(|w| (*w).to_owned()),
    );
    names
}

/// The command a complete shortcut starts as soon as it is typed: `text` is exactly a shortcut and
/// no command name in `names` that is longer begins with it.
#[must_use]
pub fn immediate<'t>(table: &'t Table, names: &BTreeSet<String>, text: &str) -> Option<&'t str> {
    let lower = latin_i(text).to_lowercase();
    let command = table.command(&lower)?;
    let longer = names
        .range(lower.clone()..)
        .take_while(|n| n.starts_with(&lower))
        .any(|n| n.len() > lower.len());
    (!longer).then_some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> BTreeSet<String> {
        let mut shell = arc_command::Registry::new();
        arc_app::commands::register(&mut shell).unwrap();
        let mut product = archbuilder_commands::registry().unwrap();
        archbuilder_io::register(&mut product).unwrap();
        let english = crate::localizer(&["en-US".to_owned()]).unwrap();
        command_names(&[&product, &shell], &[&english], &Table::default())
    }

    #[test]
    fn a_complete_shortcut_starts_at_once_unless_a_longer_command_name_begins_with_it() {
        let table = Table::default();
        let names = names();
        // `mv` begins no other name: it starts at once; the others could become a longer name.
        assert_eq!(
            immediate(&table, &names, "mv"),
            Some(archbuilder_commands::modify::MODIFY_MOVE)
        );
        assert_eq!(
            immediate(&table, &names, "MV"),
            immediate(&table, &names, "mv")
        );
        for keys in ["wa", "sn", "is", "fl", "sa", "w", "wall"] {
            assert_eq!(immediate(&table, &names, keys), None, "{keys}");
        }
        // `save` is a shell command read from the registry, not from a list: `sa` waits for it.
        assert!(names.contains("save"));
        let without: BTreeSet<String> = BTreeSet::new();
        assert!(immediate(&table, &without, "sa").is_some());
        // The full names and the aliases are names, not shortcuts.
        for word in [
            "wall", "move", "m", "copy", "door", "window", "floor", "room", "delete",
        ] {
            assert!(
                table.command(word).is_none() && names.contains(word),
                "{word}"
            );
        }
        let custom = Table::with_overrides("ww=archbuilder.wall.create");
        assert_eq!(
            immediate(&custom, &names, "ww"),
            Some("archbuilder.wall.create")
        );
    }

    #[test]
    fn a28_the_dotless_and_dotted_i_of_a_turkish_keyboard_type_shortcuts() {
        let table = Table::default();
        for keys in ["ıs", "İS"] {
            assert_eq!(table.command(keys), table.command("is"), "{keys}");
        }
        assert!(table.command("ıs").is_some());
        assert!(table.begins_with('ı') && table.begins_with('İ'));
    }

    #[test]
    fn a_customized_binding_survives_export_and_import_and_the_setting_text() {
        let known = |c: &str| defaults().iter().any(|(_, d)| *d == c);
        let table =
            Table::with_overrides("ww=archbuilder.wall.create;wa=;dl=archbuilder.modify.move");
        assert_eq!(table.command("WW"), Some("archbuilder.wall.create"));
        assert_eq!(table.command("WA"), None);
        assert_eq!(table.command("dl"), Some("archbuilder.modify.move"));
        let file = table.to_json();
        let back = Table::from_json(&file, &known).unwrap();
        assert_eq!(back, table);
        // The setting text that rebuilds it holds only the differences.
        assert_eq!(Table::with_overrides(&back.overrides()), table);
        assert_eq!(Table::default().overrides(), "");
        // Bad files are refused: not ours, a bad key, an unknown command.
        for bad in [
            "{}",
            "not json",
            r#"{"format":"archbuilder-shortcuts","version":1,"bindings":{"W":"archbuilder.wall.create"}}"#,
            r#"{"format":"archbuilder-shortcuts","version":1,"bindings":{"WA":"no.such"}}"#,
        ] {
            assert_eq!(
                Table::from_json(bad, &known).unwrap_err().code(),
                "ab.cmd.shortcuts_invalid"
            );
        }
    }

    #[test]
    fn the_default_table_has_unique_two_letter_keys_and_no_prefix_trap() {
        let keys: Vec<&str> = defaults().iter().map(|(k, _)| *k).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len());
        assert!(keys.iter().all(|k| key_of(k).as_deref() == Some(*k)));
    }
}
