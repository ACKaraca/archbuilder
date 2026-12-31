//! The everyday habits of the viewport that sit around the tools: Tab through the candidates under
//! the pointer, the context menu, double clicks, the clipboard, typed two-letter shortcuts, Space
//! and Repeat, selection commands, temporary hide and isolate, and the snap switch. The state is
//! [`Habits`]; the behavior is more methods of [`WallInteraction`], so the tools stay as they are.

use std::collections::BTreeSet;

use arc_app::settings::SettingValue;
use arc_app::shell::{
    ContextEntry, Interaction, InteractionContext, KeyInput, KeyReply, ViewRequest,
};
use arc_base::{Error, ObjectId, Result};
use arc_command::Invocation;
use arc_ui::egui::Key;
use arc_ui::{DynamicEvent, DynamicField, Intent, LineAction, PointerEvent, PointerKind};
use archbuilder_commands::coordinates::COORDINATES_SET;
use archbuilder_commands::error::codes;
use archbuilder_commands::floor::FLOOR_CREATE;
use archbuilder_commands::modify::{CLIPBOARD_PASTE, CLIPBOARD_PASTE_TO_STOREY};
use archbuilder_commands::project::{PROJECT_SET_INFO, PROJECT_SET_UNITS};
use archbuilder_commands::room::ROOM_PLACE;
use archbuilder_commands::structure::{OBJECT_SELECT, PROPERTY_SET, STOREY_DELETE};
use archbuilder_commands::wall::WALL_CREATE;
use archbuilder_io::command::{EXPORT_SHORTCUTS, IMPORT_SHORTCUTS};
use archbuilder_model::model_view::VisualStyle;
use archbuilder_model::spatial;
use archbuilder_model::types::{FLOOR, LEVEL, ROOM, STOREY, WALL};
use archbuilder_model::view_look::Look;

use super::{GRID, WallInteraction, insert_command};
use crate::display_dialog::Shown;
use crate::shortcuts::{self, Table, ui};
use crate::visibility::{self, Lists, Visibility};
use crate::{menu, selection};

/// The setting that switches snapping on and off.
pub const SNAP_SETTING: &str = "archbuilder.snap.enabled";
/// The setting of the fine grid step, in millimeters.
pub const GRID_SETTING: &str = "archbuilder.snap.grid_mm";

/// A message of the catalog, named by identifier.
struct Message {
    message_id: &'static str,
}
const SNAP_ON: Message = Message {
    message_id: "ab-snap-on",
};
const SNAP_MEETS: Message = Message {
    message_id: "ab-snap-meets",
};

const BANNER_HIDDEN: Message = Message {
    message_id: "ab-banner-hidden",
};
const BANNER_ISOLATED: Message = Message {
    message_id: "ab-banner-isolated",
};
const BANNER_REVEAL: Message = Message {
    message_id: "ab-banner-reveal",
};
const BANNER_RESET: Message = Message {
    message_id: "ab-banner-reset",
};
const NOTHING_TO_REPEAT: Message = Message {
    message_id: "ab-notice-nothing-to-repeat",
};
const COPIED: Message = Message {
    message_id: "ab-notice-copied",
};
const PASTED_STOREY: Message = Message {
    message_id: "ab-notice-pasted-storey",
};
const SELECTED_ID: Message = Message {
    message_id: "ab-notice-selected-id",
};
const SHORTCUTS_EXPORTED: Message = Message {
    message_id: "ab-notice-shortcuts-exported",
};
const SHORTCUTS_IMPORTED: Message = Message {
    message_id: "ab-notice-shortcuts-imported",
};
const MACRO_RAN: Message = Message {
    message_id: "ab-macro-ran",
};
const GRAPH_RAN: Message = Message {
    message_id: "ab-graph-ran",
};
const SNAP_NOTICE: Message = Message {
    message_id: "ab-notice-snap",
};
const STATE_ON: Message = Message {
    message_id: "ab-state-on",
};
const STATE_OFF: Message = Message {
    message_id: "ab-state-off",
};
const RENAME: Message = Message {
    message_id: "ab-rename-room",
};

/// A room being renamed in the dynamic input.
#[derive(Debug, Clone)]
pub(super) struct Rename {
    room: ObjectId,
    text: String,
}

/// The state of the habits of one tab.
pub(super) struct Habits {
    /// The command Repeat starts again.
    pub(super) last: Option<String>,
    memory: selection::Memory,
    table: Option<(String, Table)>,
    /// The command names the shortcuts must not cut short (see [`shortcuts::command_names`]).
    names: Option<(String, BTreeSet<String>)>,
    pub(super) vis: Visibility,
    pub(super) lists: Lists,
    /// The last pointer event over the viewport, for Tab.
    pub(super) pointer: Option<PointerEvent>,
    pub(super) rename: Option<Rename>,
    pub(super) banner: Option<String>,
    /// The walk that plays and the picture or video that is being saved.
    pub(super) filming: super::film::Filming,
    pub(super) view: Option<ViewRequest>,
    /// The plan view this tab shows, refreshed each frame.
    pub(super) plan: Option<ObjectId>,
    /// The model view (saved 3D view, section, elevation) this tab shows, refreshed each frame.
    pub(super) model: Option<ObjectId>,
    /// The camera of the 3D view while a plan view is shown: switching back restores it.
    pub(super) camera_3d: Option<arc_geom::view::ViewFrame>,
    /// The cameras of the views shown before, by view.
    cameras: std::collections::BTreeMap<ObjectId, arc_geom::view::ViewFrame>,
    /// The plan or model view the last frame showed, to notice when it is gone.
    pub(super) shown_plan: Option<ObjectId>,
    /// The visual style of the default 3D view (a session setting; a saved view keeps its own).
    pub(super) style_3d: VisualStyle,
    /// The rest of its display, for the session as well.
    pub(super) look_3d: Look,
    /// Where the project's north stands, for the sun of a 3D view.
    pub(super) true_north: f64,
    /// The 3D view shown in this frame and its display; `None` for a drawing.
    pub(super) shown_3d: Option<Shown>,
    /// The map of the ground of the 3D view that has no record.
    ground_3d: Option<archbuilder_model::ground_map::GroundMap>,
    /// The section box of the open 3D view.
    pub(super) section: Option<arc_gpu::display::Section>,
    /// The temporary lists alone (without what a plan view or a top view adds): the banner counts
    /// them.
    pub(super) temporary: Lists,
    /// Whether hidden elements are shown (reveal hidden).
    pub(super) reveal: bool,
    /// Whether snapping to points is on.
    pub(super) snap_on: bool,
    /// The fine grid step, in meters.
    pub(super) grid: f64,
    /// Set when a typed shortcut fired: an empty Enter that is the very next input confirms the
    /// shortcut instead of answering the prompt it started (see `EnterMark`).
    pub(super) swallow_enter: Option<EnterMark>,
}

/// The state of an Enter that may only confirm a typed shortcut.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum EnterMark {
    /// The shortcut fired; its command has not started yet.
    Armed,
    /// The command started and waits at the prompt with this key, the view as it was then.
    Waiting {
        prompt: String,
        camera: arc_geom::view::ViewFrame,
    },
}

impl Default for Habits {
    fn default() -> Self {
        Self {
            last: None,
            memory: selection::Memory::default(),
            table: None,
            names: None,
            vis: Visibility::default(),
            lists: Lists::default(),
            pointer: None,
            rename: None,
            banner: None,
            filming: super::film::Filming::default(),
            view: None,
            plan: None,
            model: None,
            camera_3d: None,
            cameras: std::collections::BTreeMap::new(),
            shown_plan: None,
            style_3d: VisualStyle::ShadedEdges,
            look_3d: Look::default(),
            true_north: 0.0,
            shown_3d: None,
            ground_3d: None,
            section: None,
            temporary: Lists::default(),
            reveal: false,
            snap_on: true,
            grid: GRID,
            swallow_enter: None,
        }
    }
}

impl Habits {
    /// The view change asked for since the last call, taken once.
    pub(super) fn take_view(&mut self) -> Option<ViewRequest> {
        self.view.take()
    }

    /// The field of the room rename, when one is open.
    pub(super) fn rename_field(&self) -> Option<DynamicField> {
        self.rename.as_ref().map(|r| DynamicField {
            label: RENAME.message_id.to_owned(),
            text: r.text.clone(),
            locked: true,
            focused: true,
            select_all: true,
            escape_cancels: true,
            ..DynamicField::default()
        })
    }
}

/// The prompt and label of the room rename.
pub(super) fn rename_label() -> &'static str {
    RENAME.message_id
}

/// The command a typed word names that is not a command of the tools, with its arguments.
/// The words of the model views: a visual style, a new saved 3D view, saving the camera and the
/// section box.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn view_word(first: &str, rest: &[String]) -> Option<Intent> {
    Some(match (first, rest) {
        ("demolish" | "yik" | "yık", []) => {
            Intent::new(archbuilder_commands::phase::ELEMENT_DEMOLISH)
        }
        ("renovationplans" | "tadilatplanlari" | "tadilatplanları", []) => {
            Intent::new(archbuilder_commands::phase::PHASE_PLANS)
        }
        ("display" | "gosterim" | "gösterim", []) => Intent::new(ui::VIEW_DISPLAY),
        ("style" | "stil", [style]) => Intent::new(ui::VIEW_STYLE).with("style", style.clone()),
        ("view3d" | "gorunum3b", []) => Intent::new(ui::NEW_VIEW_3D),
        ("savecamera" | "kamerakaydet", []) => Intent::new(ui::SAVE_CAMERA),
        ("addcamera" | "kameraekle", []) => Intent::new(ui::ADD_CAMERA),
        ("play" | "oynat", []) => Intent::new(ui::PLAY),
        ("results" | "sonuclar" | "sonuçlar", []) => Intent::new(ui::RESULTS),
        ("performance" | "performans", []) => Intent::new(ui::PERFORMANCE),
        ("comfort" | "konfor", []) => Intent::new(ui::COMFORT),
        ("scanbuild" | "taramadan", []) => Intent::new(ui::SCAN),
        ("designs" | "tasarimlar" | "tasarımlar", []) => Intent::new(ui::COMPARE),
        ("maintenance" | "bakim" | "bakım", []) => Intent::new(ui::MAINTENANCE),
        ("ratios" | "emsal", []) => Intent::new(ui::TARGETS),
        ("permit" | "ruhsat", []) => Intent::new(ui::PERMIT),
        ("layers" | "katman", []) => Intent::new(archbuilder_commands::split_layers::SPLIT_LAYERS),
        ("cladding" | "kaplama", []) => {
            Intent::new(archbuilder_commands::skin::SKIN_SET).with("only", "walls")
        }
        ("glassroof" | "camcati", []) => {
            Intent::new(archbuilder_commands::skin::SKIN_SET).with("only", "roofs")
        }
        ("publish" | "print" | "yayin" | "yayın" | "yazdir" | "yazdır", []) => {
            Intent::new(ui::PUBLISH)
        }
        ("electric" | "elektrik", []) => Intent::new(ui::ELECTRIC),
        ("masonry" | "yigma" | "yığma", []) => Intent::new(ui::MASONRY),
        ("acoustics" | "akustik" | "odaakustigi" | "odaakustiği", []) => {
            Intent::new(ui::ACOUSTICS)
        }
        ("lightning" | "paratoner" | "yildirim" | "yıldırım", []) => Intent::new(ui::LIGHTNING),
        ("crane" | "vinc" | "vinç" | "santiye" | "şantiye", []) => Intent::new(ui::SITE_WORKS),
        ("landscape" | "peyzaj", []) => Intent::new(ui::LANDSCAPE),
        ("rebarcheck" | "donatidenetimi" | "donatıdenetimi", []) => Intent::new(ui::REBAR_CHECK),
        ("pressure" | "basinc" | "basınç", []) => Intent::new(ui::PRESSURE),
        ("firesafety" | "yangin" | "yangın", []) => Intent::new(ui::EGRESS),
        ("details" | "detaylar", []) => Intent::new(ui::DETAILS),
        ("prices" | "fiyatlar", []) => Intent::new(ui::PRICES),
        ("ifcdata" | "ifcverisi", []) => Intent::new(ui::IFC_DATA),
        ("keynotes" | "anahtarnotlar", []) => Intent::new(ui::KEYNOTES),
        ("keys" | "anahtar", []) => Intent::new(ui::KEY_TABLES),
        ("colors" | "renkler", []) => Intent::new(ui::COLOR_ROOMS),
        ("groundmap" | "arazimap" | "araziharitasi", []) => Intent::new(ui::GROUND_MAP),
        ("renumber" | "numarala", []) => Intent::new(ui::NUMBERING),
        ("programme" | "yapimprogrami" | "yapımprogramı", []) => Intent::new(ui::PROGRAMME),
        ("hardware" | "kapidonanimi" | "kapıdonanımı", []) => Intent::new(ui::HARDWARE),
        ("tiling" | "karolaj", []) => Intent::new(ui::TILING),
        ("frame" | "karkas", []) => Intent::new(ui::FRAME),
        ("lateral" | "deprem" | "yatayyuk" | "yatayyük", []) => Intent::new(ui::LATERAL),
        ("inplace" | "yerindemodelle", []) => Intent::new(ui::IN_PLACE),
        ("inplace", [word]) => Intent::new(ui::IN_PLACE_DO).with("do", word.clone()),
        ("editinplace" | "yerindeduzenle" | "yerindedüzenle", []) => {
            Intent::new(ui::IN_PLACE_EDIT)
        }
        ("freeform" | "serbestbicim" | "serbestbiçim", []) => Intent::new(ui::FREE),
        ("solar" | "gunespaneli" | "güneşpaneli", []) => Intent::new(ui::SOLAR),
        (
            "envelope" | "yogusma" | "yoğuşma" | "sesyalitimi" | "ts825" | "isiyalitim"
            | "ısıyalıtım",
            [],
        ) => Intent::new(ui::ENVELOPE),
        ("drainage" | "yagmursuyu" | "yağmursuyu" | "pissu", []) => Intent::new(ui::DRAINAGE),
        ("firewater" | "sprinkler" | "yangintesisati" | "yangıntesisatı", []) => {
            Intent::new(ui::FIRE_WATER)
        }
        ("kitchen" | "mutfak", []) => Intent::new(ui::KITCHEN),
        ("floorheating" | "yerdenisitma" | "yerdenısıtma", []) => Intent::new(ui::FLOOR_HEATING),
        ("elevatortraffic" | "asansorhesabi" | "asansörhesabı", []) => {
            Intent::new(ui::ELEVATOR_TRAFFIC)
        }
        ("vehicle" | "arac" | "araç", []) => Intent::new(ui::VEHICLE),
        ("photomatch" | "fotografayerlestir" | "fotoğrafayerleştir", []) => {
            Intent::new(ui::PHOTO_MATCH)
        }
        ("roomsurvey" | "rolove" | "rölöve", []) => Intent::new(ui::ROOM_SURVEY),
        ("bilingual" | "ikidil", []) => Intent::new(ui::BILINGUAL),
        ("stairframe" | "merdiventasiyici" | "merdiventaşıyıcı", []) => {
            Intent::new(ui::STAIR_BUILD)
        }
        ("precast" | "prefabrik", []) => Intent::new(ui::PRECAST),
        ("cables" | "kablolar" | "kablotavası" | "kablotavasi", []) => Intent::new(ui::CABLES),
        ("gas" | "gaz" | "dogalgaz" | "doğalgaz", []) => Intent::new(ui::GAS),
        ("plantroom" | "kazandairesi" | "hidrofor" | "sudeposu", []) => Intent::new(ui::PLANT_ROOM),
        ("furnish" | "tefris" | "tefriş", []) => Intent::new(ui::FURNISH),
        ("lettering" | "tabela" | "harf", []) => Intent::new(ui::LETTERING),
        ("fireplace" | "somine" | "şömine" | "pool" | "havuz", []) => Intent::new(ui::HEARTH),
        ("radiators" | "radyator" | "radyatör" | "petek", []) => Intent::new(ui::RADIATORS),
        ("ventilation" | "havalandirma" | "havalandırma", []) => Intent::new(ui::VENTILATION),
        ("arcade" | "revak" | "kemer" | "surround" | "söve" | "sove", []) => {
            Intent::new(ui::ARCADES)
        }
        ("cabinets" | "dolaplar" | "dolap", []) => Intent::new(ui::CABINETS),
        ("ifcchoose" | "ifcsec" | "ifcseç", []) => Intent::new(ui::IFC_CHOICE),
        ("switches" | "anahtarlar" | "vaviyen", []) => Intent::new(ui::SWITCHES),
        ("findtool" | "aracbul" | "araçbul", []) => Intent::new(ui::FIND_TOOL),
        ("escapelights" | "acilaydinlatma" | "acilaydınlatma", []) => {
            Intent::new(ui::ESCAPE_LIGHTING)
        }
        ("seating" | "oditoryum" | "tribun" | "tribün", []) => Intent::new(ui::SEATING),
        ("bridges" | "isikoprusu" | "ısıköprüsü", []) => Intent::new(ui::BRIDGES),
        ("lowvoltage" | "zayifakim" | "zayıfakım", []) => Intent::new(ui::LOW_VOLTAGE),
        ("typical" | "tipikkat", []) => Intent::new(ui::TYPICAL),
        ("workplane" | "calismaduzlemi" | "çalışmadüzlemi", []) => {
            Intent::new(ui::WORK_PLANE_WINDOW)
        }
        ("pickface" | "yuzsec" | "yüzseç", []) => Intent::new(ui::PICK_FACE),
        ("pickelement" | "ogesec" | "öğeseç", []) => Intent::new(ui::PICK_ELEMENT),
        ("showplane" | "duzlemgoster" | "düzlemgöster", []) => Intent::new(ui::SHOW_PLANE),
        ("clashrules" | "çakışmakuralları" | "cakismakurallari", []) => {
            Intent::new(ui::CLASH_RULES)
        }
        ("macros" | "makrolar", []) => Intent::new(ui::MACROS),
        ("library" | "kitaplik", []) => Intent::new(ui::LIBRARY),
        ("materialbrowser" | "malzemetarayici" | "malzemetarayıcı", []) => {
            Intent::new(ui::MATERIAL_BROWSER)
        }
        ("graphs" | "grafikler", []) => Intent::new(ui::GRAPHS),
        ("graph" | "grafik", name) if !name.is_empty() => {
            Intent::new(ui::GRAPH_RUN).with("name", name.join(" "))
        }
        ("macro" | "makro", name) if !name.is_empty() => {
            Intent::new(ui::MACRO_RUN).with("name", name.join(" "))
        }
        ("picture" | "goruntu" | "görüntü", []) => Intent::new(ui::PICTURE),
        ("sectionbox" | "kesitkutusu", []) => Intent::new(ui::SECTION_BOX),
        _ => return None,
    })
}

#[allow(
    clippy::cognitive_complexity,
    reason = "one arm for each typed word of the buttons"
)]
pub(super) fn typed_word(text: &str) -> Option<Intent> {
    let mut words = text.split_whitespace();
    let first = words.next()?.to_lowercase();
    let rest: Vec<String> = words.map(str::to_owned).collect();
    if let Some(intent) = view_word(&first, &rest) {
        return Some(intent);
    }
    Some(match first.as_str() {
        "selectid" | "selid" if !rest.is_empty() => {
            Intent::new(ui::SELECT_ID).with("objects", rest)
        }
        "selectall" if rest.is_empty() => Intent::new(ui::SELECT_ALL),
        "copyclip" if rest.is_empty() => Intent::new(ui::COPY),
        "paste" if rest.is_empty() => Intent::new(CLIPBOARD_PASTE),
        "pastestorey" if rest.is_empty() => Intent::new(CLIPBOARD_PASTE_TO_STOREY),
        "hide" if rest.is_empty() => Intent::new(ui::HIDE),
        "isolate" if rest.is_empty() => Intent::new(ui::ISOLATE),
        "plan" if rest.is_empty() => Intent::new(ui::OPEN_VIEW).with("view", "plan"),
        "3d" | "3b" if rest.is_empty() => Intent::new(ui::OPEN_VIEW).with("view", "3d"),
        "unhide" if rest.is_empty() => Intent::new(ui::RESET_VISIBILITY),
        "reveal" | "goster" if rest.is_empty() => Intent::new(ui::REVEAL),
        "assistant" | "asistan" if rest.is_empty() => Intent::new(ui::ASSIST),
        ui::TRACE | "trace" | "modelle" if rest.is_empty() => Intent::new(ui::TRACE),
        "warnings" | "uyarilar" if rest.is_empty() => Intent::new(ui::WARNINGS),
        "materials" | "malzemeler" if rest.is_empty() => Intent::new(ui::MATERIALS),
        "visibility" | "gorunurluk" if rest.is_empty() => Intent::new(ui::GRAPHICS),
        "snap" if rest.is_empty() => Intent::new(ui::SNAP),
        "repeat" if rest.is_empty() => Intent::new(ui::REPEAT),
        "cut" if rest.is_empty() => Intent::new(ui::CUT),
        "railing" | "korkuluk" if rest.is_empty() => {
            Intent::new(archbuilder_commands::circulation::RAILING_CREATE)
        }
        "ramp" | "rampa" if rest.is_empty() => {
            Intent::new(archbuilder_commands::circulation::RAMP_CREATE)
        }
        "createsimilar" | "benzerini" if rest.is_empty() => Intent::new(ui::CREATE_SIMILAR),
        "selecttype" | "tipisec" if rest.is_empty() => Intent::new(ui::SELECT_TYPE),
        "matchtype" | "tipesle" if rest.is_empty() => Intent::new(ui::MATCH_TYPE),
        "edittype" | "tipduzenle" if rest.is_empty() => Intent::new(ui::EDIT_TYPE),
        "editfamily" | "ailedüzenle" if rest.is_empty() => Intent::new(ui::EDIT_FAMILY),
        "editboundary" | "sinirduzenle" if rest.is_empty() => {
            Intent::new(archbuilder_commands::floor::FLOOR_EDIT_BOUNDARY)
        }
        "exportkeys" if rest.len() == 1 => {
            Intent::new(EXPORT_SHORTCUTS).with("path", rest[0].clone())
        }
        "importkeys" if rest.len() == 1 => {
            Intent::new(IMPORT_SHORTCUTS).with("path", rest[0].clone())
        }
        _ => return None,
    })
}

/// The intent that selects `ids` in the tab's selection.
pub(crate) fn select_intent(ids: &[ObjectId], mode: &str) -> Intent {
    Intent::new(OBJECT_SELECT)
        .with(
            "objects",
            ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
        )
        .with("mode", mode)
        .with("gesture", "command")
}

/// Whether the command is one Repeat starts again.
fn repeatable(command: &str) -> bool {
    use archbuilder_commands::edit;
    use archbuilder_commands::insert::{DOOR_PLACE, WINDOW_PLACE};
    use archbuilder_commands::modify::{MODIFY_COPY, MODIFY_MIRROR, MODIFY_MOVE, MODIFY_ROTATE};
    use archbuilder_commands::wall::OBJECT_DELETE;
    [
        edit::MODIFY_ALIGN,
        edit::MODIFY_OFFSET,
        edit::MODIFY_TRIM,
        edit::MODIFY_TRIM_TO,
        edit::MODIFY_TRIM_MANY,
        edit::WALL_SPLIT,
        edit::WALL_MERGE,
        edit::MODIFY_ARRAY,
        edit::MODIFY_ARRAY_RADIAL,
        WALL_CREATE,
        DOOR_PLACE,
        WINDOW_PLACE,
        FLOOR_CREATE,
        ROOM_PLACE,
        archbuilder_commands::stair::STAIR_CREATE,
        archbuilder_commands::circulation::RAILING_CREATE,
        archbuilder_commands::circulation::RAMP_CREATE,
        archbuilder_commands::roof::ROOF_CREATE,
        archbuilder_commands::ceiling::CEILING_CREATE,
        archbuilder_commands::insert::OPENING_PLACE,
        archbuilder_commands::opening::SHAFT_CREATE,
        MODIFY_MOVE,
        MODIFY_COPY,
        MODIFY_ROTATE,
        MODIFY_MIRROR,
        OBJECT_DELETE,
        CLIPBOARD_PASTE,
    ]
    .contains(&command)
}

/// Commands that change nothing without values: their buttons open the project in the properties
/// panel, where its information, units and location are edited.
pub(super) const OPENS_PROPERTIES: [&str; 3] =
    [PROJECT_SET_INFO, PROJECT_SET_UNITS, COORDINATES_SET];

/// The name of the wall the point `at` is on (see [`crate::snap::wall_named`]).
fn wall_at(cx: &InteractionContext<'_>, at: [f64; 2], elevation: Option<f64>) -> Option<String> {
    crate::snap::wall_named(&cx.document().ok()?.snapshot(), at, elevation)
}

/// The kind of the view `id` as the usage data names it.
fn kind_of(snapshot: &arc_doc::Snapshot, id: ObjectId) -> &'static str {
    use archbuilder_model::model_view::ViewKind;
    match archbuilder_model::model_view::settings(snapshot, id).map(|v| v.kind) {
        None => "plan",
        Some(ViewKind::ThreeD) => "three_d",
        Some(ViewKind::Section) => "section",
        Some(ViewKind::Elevation) => "elevation",
    }
}

impl WallInteraction {
    /// Whether an empty Enter only confirms the typed shortcut `mark` remembers: no input and
    /// no view change came between, the command still waits at the prompt it started with, and
    /// Enter does not answer that prompt (a default, an optional text, a selection to take, a
    /// paste in place).
    pub(super) fn confirms_shortcut(
        &self,
        cx: &InteractionContext<'_>,
        mark: Option<&EnterMark>,
    ) -> bool {
        let Some(EnterMark::Waiting { prompt, camera }) = mark else {
            return false;
        };
        let out = self.output();
        let Some(now) = out.prompt else {
            // An instant command: nothing runs now. Its own view change (zoom extents) does not
            // count as something between.
            return prompt.is_empty() && !self.line_active();
        };
        let enter_answers = now.default.is_some()
            || now
                .accepts
                .iter()
                .any(|a| matches!(a, arc_command::prompt::Accept::Text { min_chars: 0, .. }))
            || self.modify.gathering()
            || self.modify.pastes();
        cx.camera() == camera && now.key == *prompt && out.status.answers == 0 && !enter_answers
    }

    /// Whether a command or an input is running, so that typing belongs to it.
    fn busy(&self) -> bool {
        self.tool_running()
            || self.modify.running()
            || self.direct.active()
            || self.habits.rename.is_some()
            || self.sketching.is_some()
    }

    /// The command that is running, for Repeat.
    fn running_command(&self) -> Option<&'static str> {
        if self.modify.running() {
            self.modify.current().map(|r| r.command)
        } else if self.rooms.running() {
            Some(ROOM_PLACE)
        } else if self.datums.running() {
            self.datums.command()
        } else if self.stairs.running() {
            Some(self.stairs.command())
        } else if self.floors.running() {
            Some(self.floors.state().map_or(FLOOR_CREATE, |s| {
                if s.roof {
                    archbuilder_commands::roof::ROOF_CREATE
                } else {
                    s.command
                }
            }))
        } else if let Some(state) = self.inserts.state() {
            Some(insert_command(state.kind))
        } else if self.tool.active() {
            Some(WALL_CREATE)
        } else {
            None
        }
    }

    /// Remembers the running command as the one Repeat starts.
    pub(super) fn note_last(&mut self) {
        if let Some(command) = self.running_command() {
            self.habits.last = Some(command.to_owned());
        }
    }

    /// Notes a command started by an intent as the one to repeat, when it is repeatable.
    pub(super) fn note_intent(&mut self, intent: &Intent) {
        if intent.params.is_empty() && repeatable(&intent.command) {
            self.habits.last = Some(intent.command.clone());
        }
    }

    /// Says `id` in the history, in the interface language.
    pub(super) fn say(
        &mut self,
        cx: &InteractionContext<'_>,
        id: &str,
        args: &[(&str, arc_base::error::Value)],
    ) {
        if let Some(l) = self.localizer(cx.language()) {
            let text = l.format(id, args).text;
            self.push_notice(text);
        }
    }

    pub(super) fn note_result(&mut self, cx: &InteractionContext<'_>, result: Result<()>) {
        if let Err(error) = result {
            self.notice_error(cx, &error);
        }
    }

    /// The step of every frame: the selection memory, the settings the habits read, and the lists
    /// of what is hidden.
    #[allow(clippy::too_many_lines, reason = "one step after the other")]
    pub(super) fn habit_frame(&mut self, cx: &InteractionContext<'_>) {
        self.habits.memory.observe(cx.selection());
        self.habits.snap_on = !matches!(cx.setting(SNAP_SETTING), Some(SettingValue::Bool(false)));
        #[allow(clippy::cast_precision_loss, reason = "a step of at most 1000 mm")]
        if let Some(SettingValue::Int(mm)) = cx.setting(GRID_SETTING) {
            self.habits.grid = if mm > 0 { mm as f64 / 1000.0 } else { GRID };
        }
        let Ok(snapshot) = cx.document().map(|d| d.snapshot()) else {
            return;
        };
        if let Some(ids) = crate::programme_window::take_waiting() {
            self.habits.vis.wait(ids);
        }
        self.habits.temporary = self.habits.vis.lists(&snapshot).clone();
        self.habits.lists = if self.habits.reveal {
            Lists::default() // shortcut: the 3D view does not tint what is hidden here.
        } else {
            self.habits.temporary.clone()
        };
        // In a view from above the roofs of the storey are drawn as their plan symbol, so the
        // walls the plan cuts stay in view.
        let rooms = crate::room_view::shared();
        if rooms.view().is_some()
            && let Some(storey) = rooms.active()
        {
            self.habits.lists.hidden.extend(
                spatial::children(&snapshot, archbuilder_model::types::ROOF, storey)
                    .iter()
                    .map(|o| o.id),
            );
        }
        let hidden_rooms: Vec<ObjectId> = if self.habits.vis.active() {
            // The stairs' plan symbols are drawn with the rooms and hide with them.
            spatial::objects(&snapshot, ROOM)
                .iter()
                .chain(spatial::objects(&snapshot, archbuilder_model::types::STAIR).iter())
                .chain(spatial::objects(&snapshot, archbuilder_model::types::ROOF).iter())
                .map(|o| o.id)
                .filter(|id| !self.habits.vis.shows(&snapshot, *id))
                .collect()
        } else {
            Vec::new()
        };
        crate::room_view::shared().set_hidden(hidden_rooms);
        // The drawings of the plan views are objects of their own: the 3D view hides them, a plan
        // view shows only its own drawing, which the temporary state filters instead.
        cx.ask_extraction(&crate::versions::changed(&snapshot));
        self.habits.plan = crate::plan_state::current_in(cx.tab(), &snapshot);
        self.habits.model = crate::plan_state::model_in(cx.tab(), &snapshot);
        self.habits.shown_3d = None;
        self.habits.section = None;
        if self.habits.plan.is_none()
            && let Some(view) = self.habits.model
        {
            self.model_frame(cx, &snapshot, view);
            if !archbuilder_model::model_view::settings(&snapshot, view)
                .is_some_and(|s| s.is_drawing())
            {
                self.hide_datums(cx, &snapshot);
            }
            self.habits.banner = self.banner(cx);
            return;
        }
        match self.habits.plan {
            Some(view) => {
                self.habits.shown_plan = Some(view);
                let temporary = &self.habits.temporary;
                let filter = super::views::filter(&snapshot, temporary, self.habits.reveal);
                if crate::plan_state::set_filter(view, filter) {
                    cx.ask_extraction(&[view]);
                }
                self.habits.lists = Lists {
                    hidden: Vec::new(),
                    isolated: Some(vec![view]),
                };
            }
            None => {
                // The view shown is gone (an undo removed it, or its storey): back to the 3D view
                // and its camera.
                if self.habits.shown_plan.take().is_some() {
                    crate::plan_state::set(cx.tab(), None);
                    self.habits.view = Some(
                        self.habits
                            .camera_3d
                            .take()
                            .map_or(ViewRequest::Extents, ViewRequest::Camera),
                    );
                }
                let kept = (self.habits.style_3d, self.habits.look_3d);
                let now = crate::display_dialog::preview(cx.tab(), None).unwrap_or(kept);
                let (changed, styled) =
                    crate::view_tint::refresh(&snapshot, None, now, self.habits.ground_3d.clone());
                cx.ask_extraction(&changed);
                self.habits.lists.hidden.extend(styled);
                // The drawings are objects of their own (a storey's for its default view).
                let drawings = super::views::drawings(&snapshot);
                self.habits.lists.hidden.extend(drawings);
                self.hide_datums(cx, &snapshot);
                let (style, look) = kept;
                self.habits.shown_3d = Some(Shown {
                    tab: cx.tab(),
                    view: None,
                    style,
                    look,
                    locked: false,
                });
            }
        }
        self.habits.true_north =
            archbuilder_model::coordinates::Coordinates::of(&snapshot).true_north;
        self.habits.banner = self.banner(cx);
    }

    /// Leaves the datums a 3D view does not draw ([`crate::plan_state::Extras`]) out of the frame;
    /// a selected one is drawn.
    fn hide_datums(&mut self, cx: &InteractionContext<'_>, snapshot: &arc_doc::Snapshot) {
        use archbuilder_model::types::{GRID as GRID_KIND, LEVEL, REFERENCE_PLANE};
        let extras = crate::plan_state::extras_shown(cx.tab(), snapshot);
        for (key, on) in [
            (LEVEL, extras.levels),
            (GRID_KIND, extras.grids),
            (REFERENCE_PLANE, extras.grids),
        ] {
            if on {
                continue;
            }
            self.habits.lists.hidden.extend(
                spatial::objects(snapshot, key)
                    .iter()
                    .map(|o| o.id)
                    .filter(|id| !cx.selection().contains(id)),
            );
        }
    }

    /// The text of the banner while something is hidden or isolated.
    fn banner(&mut self, cx: &InteractionContext<'_>) -> Option<String> {
        if let Some(text) = self.film_banner(cx) {
            return Some(text);
        }
        if self.habits.reveal {
            let localizer = self.localizer(cx.language())?;
            return Some(localizer.format(BANNER_REVEAL.message_id, &[]).text);
        }
        if !self.habits.vis.active() {
            return None;
        }
        let (hidden, isolated) = (
            self.habits.temporary.hidden.len(),
            self.habits.temporary.isolated.as_ref().map(Vec::len),
        );
        let count = |n: usize| {
            (
                "count",
                arc_base::error::Value::Int(i64::try_from(n).unwrap_or(0)),
            )
        };
        let localizer = self.localizer(cx.language())?;
        let mut parts: Vec<String> = Vec::new();
        if hidden > 0 {
            parts.push(
                localizer
                    .format(BANNER_HIDDEN.message_id, &[count(hidden)])
                    .text,
            );
        }
        if let Some(n) = isolated {
            parts.push(
                localizer
                    .format(BANNER_ISOLATED.message_id, &[count(n)])
                    .text,
            );
        }
        parts.push(localizer.format(BANNER_RESET.message_id, &[]).text);
        Some(parts.join("  |  "))
    }

    /// The centers of the rooms of `storey`, for the snap; none while snapping is off.
    pub(super) fn room_centers(
        &mut self,
        cx: &InteractionContext<'_>,
        storey: ObjectId,
    ) -> Vec<[f64; 2]> {
        if !self.habits.snap_on {
            return Vec::new();
        }
        let Ok(document) = cx.document() else {
            return Vec::new();
        };
        self.picker.centers(&document.snapshot(), storey)
    }

    /// The snap input of an event on `scene`, with the grid and the switch of the habits, the
    /// points that throw guides and the point held last.
    pub(super) fn snap_input<'a>(
        &'a self,
        scene: &'a crate::snap::Scene,
        pointer: [f64; 2],
        event: &PointerEvent,
        from: Option<[f64; 2]>,
        centers: &'a [[f64; 2]],
        tracked: &'a [[f64; 2]],
    ) -> crate::snap::Input<'a> {
        let mut input = scene.input(pointer, event.pixels_per_unit, from);
        input.centers = centers;
        input.object_snaps = self.habits.snap_on && !event.modifiers.alt;
        self.snap_session().apply(&mut input);
        input.tracked = tracked;
        input.crossing = self.crossing;
        input.keep = self.last_point.filter(|_| event.modifiers.shift);
        input
    }

    /// The settings and the memory the snaps read.
    pub(super) fn snap_session(&self) -> crate::snap::Session<'_> {
        crate::snap::Session {
            grid: self.habits.grid,
            datums: &self.datum_snap.0,
            datum_points: &self.datum_snap.1,
            rested: self.rested.points(),
            held: self.held_snap,
            skip: self.snap_skip,
            // Tool scenes are built without what is not shown.
            unseen: &[],
        }
    }

    /// The points that throw guides: the start of the gesture and those the pointer rested on.
    pub(super) fn tracked(&self, start: Option<[f64; 2]>) -> Vec<[f64; 2]> {
        start
            .into_iter()
            .chain(self.rested.points().iter().copied())
            .collect()
    }

    /// Shows what the pointer of a tool snapped to and remembers it.
    pub(super) fn took_snap(
        &mut self,
        cx: &InteractionContext<'_>,
        hit: Option<&crate::snap::Snapped>,
    ) {
        self.angle = hit.and_then(|h| h.degrees.map(|d| (h.point, d)));
        self.guides = hit.map_or_else(Vec::new, |h| h.guides.clone());
        self.snap = hit
            .filter(|h| h.kind.said_by_marker())
            .and_then(|h| h.kind.marker().map(|kind| (kind, h.point)));
        self.snap_name = hit.filter(|h| !h.kind.said_by_marker()).and_then(|h| {
            let text = self.snap_text(cx, h.kind, h.point, self.elevation())?;
            Some((text, h.point))
        });
        self.last_point = hit.map(|h| h.point);
        self.remember_snap(hit.map(|h| (h.kind, h.point)));
    }

    /// The short name of what was snapped to, "On Wall 3" for a wall's face or baseline.
    pub(super) fn snap_text(
        &mut self,
        cx: &InteractionContext<'_>,
        kind: crate::snap::Kind,
        at: [f64; 2],
        elevation: Option<f64>,
    ) -> Option<String> {
        use crate::snap::Kind;
        let name = kind.name()?;
        let wall = matches!(kind, Kind::Face | Kind::Meets | Kind::Nearest)
            .then(|| wall_at(cx, at, elevation))
            .flatten();
        let l = self.localizer(cx.language())?;
        let on = if kind == Kind::Meets {
            SNAP_MEETS
        } else {
            SNAP_ON
        };
        Some(match wall {
            Some(wall) => l.format(on.message_id, &[("name", wall.into())]).text,
            None => l.format(name.message_id, &[]).text,
        })
    }

    /// Keeps the point snapped to: it holds the pointer, and a point rested on throws guides.
    pub(super) fn remember_snap(&mut self, hit: Option<(crate::snap::Kind, [f64; 2])>) {
        use crate::snap::Kind;
        self.held_snap = hit
            .filter(|(kind, _)| kind.marker().is_some())
            .map(|(_, at)| at);
        let point = hit
            .filter(|(kind, _)| {
                matches!(
                    kind,
                    Kind::Endpoint
                        | Kind::Corner
                        | Kind::Midpoint
                        | Kind::Center
                        | Kind::Intersection
                )
            })
            .map(|(_, at)| at);
        self.rested.note(point, std::time::Instant::now());
    }

    // ----- keys ----------------------------------------------------------------------------

    /// A key or typed text over the viewport.
    pub(super) fn habit_key(&mut self, cx: &InteractionContext<'_>, input: &KeyInput) -> KeyReply {
        let command = input.modifiers.command && !input.modifiers.alt;
        match (input.key, input.text.as_deref()) {
            // During a drag Tab and Space stay here: neither leaves the viewport nor ends
            // anything on the command line.
            (Some(Key::Tab), _) if self.direct.active() => KeyReply::Consumed,
            // A held Space acted already: it repeats until it is let go.
            (None, Some(" ")) if super::SPACE_USED.get() => KeyReply::Consumed,
            // Space during a drag of walls: the corner is taken along, or the neighbors are left.
            (None, Some(" ")) if self.direct.toggle() => {
                super::SPACE_USED.set(true);
                self.redo_drag(cx);
                KeyReply::Consumed
            }
            (None, Some(" ")) if self.direct.active() || self.band.is_some() => {
                super::SPACE_USED.set(true);
                KeyReply::Consumed
            }
            (Some(Key::Tab), _) if !self.busy() => self.tab_step(cx, input.modifiers.shift),
            (Some(Key::C), _) if command => {
                let r = self.copy_to_clipboard(cx);
                self.note_result(cx, r);
                KeyReply::Consumed
            }
            (Some(Key::X), _) if command => {
                let r = self.cut(cx);
                self.note_result(cx, r);
                KeyReply::Consumed
            }
            (Some(Key::V), _) if command => {
                let intent = Intent::new(if input.modifiers.shift {
                    CLIPBOARD_PASTE_TO_STOREY
                } else {
                    CLIPBOARD_PASTE
                });
                let r = self.intent(cx, &intent);
                self.note_result(cx, r);
                KeyReply::Consumed
            }
            (Some(Key::A), _) if command && !self.busy() => {
                let r = self.intent(cx, &Intent::new(ui::SELECT_ALL));
                self.note_result(cx, r);
                KeyReply::Consumed
            }
            (None, Some(" ")) => {
                // Space is Enter while a command runs, and repeats the last command otherwise.
                let r = if self.busy() && self.habits.rename.is_none() {
                    self.line(cx, LineAction::Submit(String::new()))
                } else if self.habits.rename.is_none() {
                    self.repeat(cx)
                } else {
                    return KeyReply::Pass;
                };
                self.note_result(cx, r);
                KeyReply::Consumed
            }
            _ => KeyReply::Pass,
        }
    }

    /// The shortcut table of the setting, made again only when the setting changed.
    pub(super) fn table(&mut self, cx: &InteractionContext<'_>) -> &Table {
        let setting = match cx.setting(shortcuts::SETTING) {
            Some(SettingValue::Text(t)) => t,
            _ => String::new(),
        };
        if self
            .habits
            .table
            .as_ref()
            .is_none_or(|(text, _)| *text != setting)
        {
            let table = Table::with_overrides(&setting);
            self.habits.table = Some((setting, table));
        }
        &self
            .habits
            .table
            .get_or_insert_with(|| (String::new(), Table::default()))
            .1
    }

    /// The command a typed line names when it is exactly a shortcut, while nothing runs.
    pub(super) fn shortcut_for(
        &mut self,
        cx: &InteractionContext<'_>,
        text: &str,
    ) -> Option<String> {
        if self.busy() {
            return None;
        }
        self.table(cx).command(text.trim()).map(str::to_owned)
    }

    /// The text of the command line, offered each frame: a complete shortcut starts at once, and
    /// a bare command word followed by Space is carried out like Enter.
    pub(super) fn habit_input(
        &mut self,
        cx: &InteractionContext<'_>,
        text: &str,
    ) -> Option<LineAction> {
        if self.busy() {
            return None;
        }
        self.table(cx);
        self.names(cx);
        let table = &self.habits.table.as_ref()?.1;
        let names = &self.habits.names.as_ref()?.1;
        if let Some(command) = shortcuts::immediate(table, names, text) {
            self.habits.swallow_enter = Some(EnterMark::Armed);
            return Some(LineAction::Invoke(Intent::new(command)));
        }
        let word = text.strip_suffix(' ')?.trim();
        if word.is_empty() || word.contains(' ') {
            return None;
        }
        let lower = word.to_lowercase();
        if shortcuts::ARGUMENT_NAMES.contains(&lower.as_str()) {
            return None;
        }
        if let Some(command) = table.command(&lower) {
            return Some(LineAction::Invoke(Intent::new(command)));
        }
        names
            .contains(&lower)
            .then(|| LineAction::Submit(word.to_owned()))
    }

    /// The command names of the product and the shell, made again when the language or the table
    /// changes.
    fn names(&mut self, cx: &InteractionContext<'_>) {
        let key = format!(
            "{}|{}",
            cx.language(),
            self.habits.table.as_ref().map_or("", |(t, _)| t.as_str())
        );
        if self.habits.names.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let mut shell = arc_command::Registry::new();
        let _ = arc_app::commands::register(&mut shell);
        let english = crate::localizer(&["en-US".to_owned()]).ok();
        let turkish = crate::localizer(&["tr-TR".to_owned()]).ok();
        let localizers: Vec<&arc_app::locale::Localizer> =
            english.iter().chain(turkish.iter()).collect();
        let table = self
            .habits
            .table
            .as_ref()
            .map_or_else(Table::default, |(_, t)| t.clone());
        let registries: Vec<&arc_command::Registry> = self
            .registry
            .iter()
            .chain(std::iter::once(&shell))
            .collect();
        let names = shortcuts::command_names(&registries, &localizers, &table);
        self.habits.names = Some((key, names));
    }

    /// Tab: the hover and the next click move to the next candidate under the pointer, Shift+Tab
    /// to the previous one.
    fn tab_step(&mut self, cx: &InteractionContext<'_>, back: bool) -> KeyReply {
        let Some(mut event) = self.habits.pointer else {
            return KeyReply::Pass;
        };
        if !self.picker.step(back) {
            return KeyReply::Pass;
        }
        event.kind = PointerKind::Move;
        event.button = None;
        self.pick_idle(cx, &event);
        KeyReply::Consumed
    }

    // ----- the context menu ------------------------------------------------------------------

    /// Whether the open plan view hides elements of its own.
    fn hidden_in_view(&self, cx: &InteractionContext<'_>) -> bool {
        let (Some(view), Ok(document)) = (self.habits.plan, cx.document()) else {
            return false;
        };
        spatial::get(&document.snapshot(), view)
            .and_then(|o| archbuilder_model::view::PlanView::from_values(&o.values))
            .is_some_and(|v| !v.hidden.is_empty())
    }

    /// The entries of the context menu for the state the tab is in.
    pub(super) fn habit_menu(&self, cx: &InteractionContext<'_>) -> Vec<ContextEntry> {
        if self.no_menu {
            return Vec::new();
        }
        let running = self.tool_running() || self.modify.running();
        let snapshot = cx.document().ok().map(arc_doc::Document::snapshot);
        let kinds = snapshot
            .as_ref()
            .map(|s| visibility::kinds_of(s, cx.selection()))
            .unwrap_or_default();
        let can_back = self.steps_back() > 0;
        menu::entries(&menu::State {
            running,
            can_back,
            selected: cx.selection().len(),
            two_bodies: cx.selection().len() == 2
                && snapshot.as_ref().is_some_and(|s| {
                    cx.selection()
                        .iter()
                        .all(|id| archbuilder_model::bodies::is_body(s, *id))
                }),
            kinds,
            in_place: match (snapshot.as_ref(), cx.selection()) {
                (Some(s), [id]) => crate::in_place::editable(s, *id).map(|own| {
                    own && spatial::type_of(s, *id).as_deref()
                        == Some(archbuilder_model::types::COMPONENT)
                }),
                _ => None,
            },
            clipboard: crate::clipboard::get().is_some(),
            has_last: self.habits.last.is_some(),
            temporary: self.habits.vis.active(),
            hidden_in_view: self.hidden_in_view(cx),
            // Hide in view on a storey's default view makes the view in the same step.
            in_plan: self.habits.plan.is_some(),
            pinned: snapshot.as_ref().map_or((false, false), |s| {
                let flags = cx.selection().iter().filter_map(|id| {
                    let key = spatial::type_of(s, *id)?;
                    let object = spatial::get(s, *id)?;
                    archbuilder_model::types::pinned_slot(&key)
                        .map(|_| archbuilder_model::types::is_pinned(&key, &object.values))
                });
                flags.fold((false, false), |(p, u), f| (p || f, u || !f))
            }),
        })
    }

    // ----- double click ----------------------------------------------------------------------

    /// A double click: on a wall, the walls joined to it; on a floor, its hole flow; on a room, an
    /// inline rename.
    pub(super) fn double_click(&mut self, cx: &InteractionContext<'_>, event: &PointerEvent) {
        if self.busy() {
            return;
        }
        // The first click has selected the element, in every view.
        if let ([id], Ok(document)) = (cx.selection(), cx.document())
            && crate::in_place::editable(&document.snapshot(), *id) == Some(true)
        {
            let edit = Intent::new(ui::IN_PLACE_EDIT).with("element", id.to_string());
            let r = self.in_place_open(cx, &edit, true);
            self.note_result(cx, r);
            return;
        }
        if cx.camera().forward().z >= -0.98 {
            return;
        }
        let (Some(id), Ok(document)) = (self.picker.last_picked(event.pixel), cx.document()) else {
            return;
        };
        let snapshot = document.snapshot();
        match spatial::type_of(&snapshot, id).as_deref() {
            Some(WALL) => {
                let chain = selection::wall_chain(&snapshot, id, &self.habits.vis);
                cx.ask(select_intent(&chain, "replace"));
            }
            Some(FLOOR | archbuilder_model::types::CEILING) => {
                // A double click on a floor or a ceiling opens its boundary sketch.
                let r = self.start_sketch(cx, Some(id));
                self.note_result(cx, r);
            }
            Some(ROOM) => {
                let name = spatial::get(&snapshot, id)
                    .and_then(|o| archbuilder_model::room::Room::from_values(&o.values))
                    .map(|r| r.name)
                    .unwrap_or_default();
                cx.ask(select_intent(&[id], "replace"));
                self.habits.rename = Some(Rename {
                    room: id,
                    text: name,
                });
            }
            _ => {}
        }
    }

    /// An edit of the room rename; true when it was for the rename.
    pub(super) fn rename_event(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &DynamicEvent,
    ) -> bool {
        let Some(rename) = self.habits.rename.as_mut() else {
            return false;
        };
        match event {
            DynamicEvent::Edited { text, .. } => rename.text.clone_from(text),
            DynamicEvent::Cancel { .. } => self.habits.rename = None,
            DynamicEvent::Enter { .. } => {
                let (room, name) = (rename.room, rename.text.trim().to_owned());
                self.habits.rename = None;
                if !name.is_empty() {
                    let mut invocation = Invocation::new(
                        PROPERTY_SET,
                        serde_json::json!({"objects": [room.to_string()], "field": "name", "value": name}),
                    );
                    invocation.seed = self.next_seed();
                    let r = cx.invoke(invocation).map(drop);
                    self.note_result(cx, r);
                }
            }
            DynamicEvent::Tab { .. } => {}
        }
        true
    }

    // ----- commands that are not documents' -------------------------------------------------------

    /// Repeats the last command, or says that there is none.
    pub(super) fn repeat(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let Some(command) = self.habits.last.clone() else {
            self.say(cx, NOTHING_TO_REPEAT.message_id, &[]);
            return Ok(());
        };
        self.intent(cx, &Intent::new(command))
    }

    /// Copies the selection (with the doors and windows its walls host) to the clipboard.
    fn copy_to_clipboard(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let snapshot = cx.document()?.snapshot();
        let objects: Vec<ObjectId> = cx
            .selection()
            .iter()
            .copied()
            .filter(|id| {
                spatial::type_of(&snapshot, *id)
                    .is_some_and(|k| archbuilder_model::types::is_element(&k))
                    && self.habits.vis.shows(&snapshot, *id)
            })
            .collect();
        let Some(base) = selection::base_point(&snapshot, &objects) else {
            return Err(Error::new(codes::NOTHING_SELECTED));
        };
        let content = archbuilder_commands::clip::capture(&snapshot, &objects)?;
        let count = content
            .get("items")
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len);
        let count = i64::try_from(count).unwrap_or(0);
        crate::clipboard::set(content, base);
        // The paste shortcut reaches the application while the system clipboard holds something.
        let noun = if count == 1 { "object" } else { "objects" };
        cx.ask_clipboard_text(&format!("ArchBuilder: {count} {noun}"));
        self.say(
            cx,
            COPIED.message_id,
            &[("count", arc_base::error::Value::Int(count))],
        );
        Ok(())
    }

    /// The clipboard content and its base point.
    fn clip_content(&self) -> Result<(serde_json::Value, [f64; 2])> {
        let clip = crate::clipboard::get().ok_or_else(|| Error::new(codes::CLIPBOARD_EMPTY))?;
        Ok(clip)
    }

    /// Paste: asks for the insertion point with the copy's base at the pointer; Enter or Space
    /// pastes in place. The copy goes into the storey the selection is in, else the lowest.
    fn paste(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let (content, base) = self.clip_content()?;
        let snapshot = cx.document()?.snapshot();
        let (storey, _) = self
            .working_storey(&snapshot, cx.selection())
            .ok_or_else(|| Error::new(codes::STOREY_NOT_SELECTED))?;
        self.stop_all();
        self.with_modify(cx, |tool, env, run| {
            tool.begin_paste(env, run, content, base, storey)
        })
    }

    /// Paste to storey: into the selected storey, else the one of the open plan, at the same
    /// plan position.
    fn paste_to_storey(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let (content, _) = self.clip_content()?;
        let snapshot = cx.document()?.snapshot();
        let storey = cx
            .selection()
            .iter()
            .copied()
            .find(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(STOREY))
            .or_else(|| Some(crate::plan_state::storey_of(&snapshot, self.habits.plan?)?.0))
            .ok_or_else(|| Error::new(codes::STOREY_NOT_SELECTED))?;
        self.stop_all();
        let mut invocation = Invocation::new(
            CLIPBOARD_PASTE_TO_STOREY,
            serde_json::json!({"content": content, "storey": storey.to_string()}),
        );
        invocation.seed = self.next_seed();
        cx.invoke(invocation)?;
        self.say(cx, PASTED_STOREY.message_id, &[]);
        Ok(())
    }

    /// Cut: copies the selection and deletes it, one undo step.
    fn cut(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        self.copy_to_clipboard(cx)?;
        self.intent(cx, &Intent::new(archbuilder_commands::wall::OBJECT_DELETE))
    }

    /// What Back can take back: the answers the user gave to the prompt in progress, the walls
    /// of the chain and the elements the running tool made. Answers a tool gave again itself are
    /// not the user's to step back through.
    pub(super) fn steps_back(&self) -> usize {
        let (replayed, made) = if self.floors.running() {
            (self.floors.replayed(), self.floors.made())
        } else if self.stairs.running() {
            (self.stairs.replayed(), self.stairs.made())
        } else {
            (0, 0)
        };
        let answers = self
            .current_line()
            .active()
            .map_or(0, |s| s.answers().len());
        answers.saturating_sub(replayed)
            + made
            + self.tool.chain().map_or(0, |c| c.walls)
            + self.in_place.steps
    }

    /// Undo while a command runs steps back inside it, and cancels it at its first prompt; the
    /// document is undone only when nothing runs.
    pub(super) fn undo(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        // During a drag or a box, undo ends that and nothing else.
        if self.gesture_live() {
            self.direct.cancel();
            self.band = None;
            self.refresh_direct(cx);
            return Ok(());
        }
        let running = self.tool_running() || self.modify.running();
        if !running {
            cx.ask(Intent::new(arc_app::commands::EDIT_UNDO));
            return Ok(());
        }
        if self.steps_back() > 0 {
            self.line(cx, LineAction::Back)
        } else {
            self.line(cx, LineAction::Cancel)
        }
    }

    /// The objects of the selection that hide, isolate and copy work on.
    fn hideable(&self, cx: &InteractionContext<'_>) -> Result<(arc_doc::Snapshot, Vec<ObjectId>)> {
        let snapshot = cx.document()?.snapshot();
        let ids: Vec<ObjectId> = cx
            .selection()
            .iter()
            .copied()
            .filter(|id| !visibility::kinds_of(&snapshot, &[*id]).is_empty())
            .collect();
        if ids.is_empty() {
            return Err(Error::new(codes::NOTHING_SELECTED));
        }
        Ok((snapshot, ids))
    }

    /// Makes the plan view of the `view` parameter (or the 3D view, for `3d`; the plan view of the
    /// active storey, for `plan`) the viewport's;
    /// with a `storey` parameter, that storey's first view, or its default view when it has none
    /// (a document from before plan views), which is not written to the document. A plan view looks straight down, framed on the
    /// storey's elements, and asks for its drawing; the 3D view gets its own camera back.
    pub(super) fn open_view(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let document = cx.document()?;
        let param = |k: &str| intent.params.get(k).and_then(serde_json::Value::as_str);
        let mismatch = || Error::new(codes::KIND_MISMATCH);
        // `plan` is the active storey: the one of the open view, else the selection's.
        let active = || {
            let snapshot = document.snapshot();
            self.habits
                .plan
                .and_then(|v| crate::plan_state::storey_of(&snapshot, v))
                .or_else(|| crate::wall_tool::storey_for(&snapshot, cx.selection()))
                .map(|(storey, _)| storey.to_string())
        };
        let storey_param = match (param("view"), param("storey")) {
            (Some("plan"), None) => Some(active().ok_or_else(mismatch)?),
            (_, storey) => storey.map(str::to_owned),
        };
        let view = match (param("view"), storey_param.as_deref()) {
            (_, Some(storey)) => {
                let storey: ObjectId = storey.parse().map_err(|_| mismatch())?;
                if spatial::type_of(&document.snapshot(), storey).as_deref() != Some(STOREY) {
                    return Err(mismatch());
                }
                // A storey without a view of its own shows its default view, which the document
                // does not hold: opening it changes nothing.
                let first = archbuilder_model::view::of_storey(&document.snapshot(), storey)
                    .first()
                    .map(|v| v.id);
                Some(first.unwrap_or(storey))
            }
            (Some("3d") | None, None) => None,
            (Some(text), None) => {
                let id: ObjectId = text.parse().map_err(|_| mismatch())?;
                if !matches!(
                    spatial::type_of(&document.snapshot(), id).as_deref(),
                    Some(
                        archbuilder_model::types::PLAN_VIEW | archbuilder_model::types::MODEL_VIEW
                    )
                ) {
                    return Err(mismatch());
                }
                Some(id)
            }
        };
        // The default 3D view's camera is kept while another view is shown.
        let was = self.habits.plan.or(self.habits.model);
        // So is that of every other view: going back to one shows it as it was left, and opening
        // the view that is open already frames it again.
        if let Some(left) = was.filter(|w| Some(*w) != view) {
            if self.habits.cameras.len() >= MAX_CAMERAS {
                self.habits.cameras.clear();
            }
            self.habits.cameras.insert(left, *cx.camera());
        }
        crate::plan_state::set(cx.tab(), view);
        crate::view_tabs::opened(cx.tab(), crate::view_tabs::Item::View(view));
        self.habits.plan = view;
        self.habits.shown_plan = view;
        self.habits.vis.reset();
        self.picker.reset();
        self.pick_hover.clear();
        match view {
            Some(id) => {
                arc_app::telemetry::count("views", kind_of(&document.snapshot(), id));
                if was.is_none() {
                    self.habits.camera_3d = Some(*cx.camera());
                }
                let snapshot = document.snapshot();
                self.habits.model =
                    archbuilder_model::model_view::is_model_view(&snapshot, id).then_some(id);
                let kept = self.habits.cameras.remove(&id).filter(|_| was != view);
                let flat = archbuilder_model::model_view::settings(&snapshot, id)
                    .is_none_or(|v| v.is_drawing());
                self.habits.view = Some(match (kept, self.habits.model) {
                    (Some(camera), _) => super::views::again(&camera, flat),
                    (None, Some(_)) => super::views::framing(&snapshot, id),
                    (None, None) => plan_framing(&snapshot, id),
                });
                self.habits.plan = view.filter(|_| self.habits.model.is_none());
                // A view is drawn only while it is open: it is built now.
                cx.ask_extraction(&[id]);
            }
            None => {
                arc_app::telemetry::count("views", "three_d");
                self.habits.model = None;
                self.habits.view = Some(
                    self.habits
                        .camera_3d
                        .take()
                        .map_or(ViewRequest::Extents, ViewRequest::Camera),
                );
            }
        }
        Ok(())
    }

    /// Hides the selected elements in the open plan view: the view's own hidden list, saved and
    /// undone with the document (the temporary hide is [`ui::HIDE`]).
    fn hide_in_view(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let (_, ids) = self.hideable(cx)?;
        let view = self
            .habits
            .plan
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?;
        let mut invocation = Invocation::new(
            archbuilder_commands::view::VIEW_HIDE,
            serde_json::json!({
                "view": view.to_string(),
                "objects": ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
            }),
        );
        invocation.seed = self.next_seed();
        let r = cx.invoke(invocation).map(drop);
        cx.ask(Intent::new(arc_app::commands::SELECT_CLEAR));
        r
    }

    /// Shows every element hidden in the open plan view's own list again (one undo step).
    fn show_in_view(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let view = self
            .habits
            .plan
            .ok_or_else(|| Error::new(codes::NOTHING_SELECTED))?;
        let mut invocation = Invocation::new(
            archbuilder_commands::view::VIEW_SHOW,
            serde_json::json!({"view": view.to_string()}),
        );
        invocation.seed = self.next_seed();
        cx.invoke(invocation).map(drop)
    }

    /// Switches snapping to `on`, or to the opposite of now.
    fn toggle_snap(&mut self, cx: &InteractionContext<'_>, on: Option<bool>) {
        let on = on.unwrap_or(!self.habits.snap_on);
        self.habits.snap_on = on;
        cx.ask_setting(SNAP_SETTING, Some(SettingValue::Bool(on)));
        let state = if on {
            STATE_ON.message_id
        } else {
            STATE_OFF.message_id
        };
        let state = self
            .localizer(cx.language())
            .map_or_else(|| state.to_owned(), |l| l.format(state, &[]).text);
        self.say(cx, SNAP_NOTICE.message_id, &[("state", state.into())]);
    }

    /// Runs a macro on what is selected, as one undo step, and selects what it made.
    /// Gives the open view the next map of the ground. The 3D view without a record keeps its map
    /// for the session.
    fn map_ground(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let snapshot = cx.document()?.snapshot();
        let view = crate::plan_state::current_in(cx.tab(), &snapshot)
            .or_else(|| self.habits.shown_3d.and_then(|s| s.view));
        match view {
            Some(view) => cx.ask(
                Intent::new(archbuilder_commands::earth::MAP_GROUND).with("view", view.to_string()),
            ),
            None => {
                self.habits.ground_3d =
                    archbuilder_model::ground_map::GroundMap::next(self.habits.ground_3d.as_ref());
            }
        }
        Ok(())
    }

    fn run_macro(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let (it, on_storey, offset, times) = crate::macro_window::asked(intent)?;
        let document = cx.document()?;
        let snapshot = document.snapshot();
        let storey = on_storey
            .then(|| crate::wall_tool::working_storey(&snapshot, cx.selection(), cx.session()))
            .flatten()
            .map(|(id, _)| id);
        let options = archbuilder_commands::macros::Options {
            selection: cx.selection(),
            storey,
            offset,
            times,
        };
        let made = it.play(document, &options, &mut |mut invocation| {
            invocation.seed = self.next_seed();
            cx.invoke(invocation)
        })?;
        if !made.is_empty() {
            cx.ask(select_intent(&made, "replace"));
        }
        let count = i64::try_from(made.len()).unwrap_or(i64::MAX);
        let args = [("name", it.name.into()), ("count", count.into())];
        self.say(cx, MACRO_RAN.message_id, &args);
        Ok(())
    }

    fn run_graph(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let document = cx.document()?;
        let snapshot = document.snapshot();
        let (id, graph) = crate::graph_window::asked(intent, &snapshot)?;
        let storey = crate::wall_tool::working_storey(&snapshot, cx.selection(), cx.session());
        let registry = &archbuilder_commands::registry()?;
        let ran = archbuilder_commands::graph::run(
            document,
            registry,
            (id, &graph),
            storey.map(|(id, _)| id),
            &mut |mut invocation| {
                invocation.seed = self.next_seed();
                cx.invoke(invocation)
            },
        );
        let results = match ran {
            Ok(results) => results,
            Err(e) => {
                crate::graph_window::ran(id, &graph, Err(&e));
                return Err(e);
            }
        };
        crate::graph_window::ran(id, &graph, Ok(&results));
        let made = archbuilder_model::spatial::get(&document.snapshot(), id)
            .map_or(0, |o| archbuilder_model::graph::made(&o).len());
        let count = i64::try_from(made).unwrap_or(i64::MAX);
        self.say(cx, GRAPH_RAN.message_id, &[("count", count.into())]);
        Ok(())
    }

    /// The interface commands: `None` when `intent` is not one of them.
    #[allow(clippy::too_many_lines, reason = "one arm per interface command")]
    pub(super) fn ui_intent(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Option<Result<()>> {
        if let Some(result) = self.type_intent(cx, intent) {
            return Some(result);
        }
        let command = intent.command.as_str();
        let plain = intent.params.is_empty();
        let result = match command {
            ui::OPEN_VIEW => self.open_view(cx, intent),
            ui::VIEW_STYLE => self.set_style(cx, intent),
            ui::VIEW_DISPLAY => self.set_display(cx, intent),
            ui::NEW_VIEW_3D => self.new_view_3d(cx),
            ui::DUPLICATE_DEFAULT_3D => self.duplicate_default_3d(cx, intent),
            ui::PLACE_DEFAULT_3D => self.place_default_3d(cx, intent),
            ui::SAVE_CAMERA => self.save_camera(cx),
            ui::ADD_CAMERA => self.add_camera(cx),
            ui::PLAY => self.play(cx),
            ui::PICTURE => {
                crate::film_window::toggle();
                Ok(())
            }
            ui::PERFORMANCE => {
                crate::performance_window::toggle();
                Ok(())
            }
            ui::SCAN => {
                crate::scan_window::toggle();
                Ok(())
            }
            ui::COMPARE => {
                crate::compare_window::toggle();
                Ok(())
            }
            ui::MAINTENANCE => {
                crate::maintenance_window::toggle();
                Ok(())
            }
            ui::COMFORT => {
                crate::comfort_window::toggle();
                Ok(())
            }
            ui::PUBLISH => {
                crate::publish_window::toggle();
                Ok(())
            }
            ui::ELECTRIC => {
                crate::electric_window::toggle();
                Ok(())
            }
            ui::REBAR_CHECK => {
                crate::rebar_window::toggle();
                Ok(())
            }
            ui::PRESSURE => {
                crate::pressure_window::toggle();
                Ok(())
            }
            ui::EGRESS => {
                crate::egress_window::toggle();
                Ok(())
            }
            ui::PERMIT => {
                crate::permit_window::toggle();
                Ok(())
            }
            ui::TARGETS => {
                crate::targets_window::toggle();
                Ok(())
            }
            ui::DETAILS => {
                crate::detail_window::toggle();
                Ok(())
            }
            ui::PRICES => {
                crate::price_window::toggle();
                Ok(())
            }
            ui::IFC_DATA => {
                crate::ifc_data_window::toggle();
                Ok(())
            }
            ui::KEYNOTES => {
                crate::keynote_window::toggle();
                Ok(())
            }
            ui::KEY_TABLES => {
                crate::key_table_window::toggle();
                Ok(())
            }
            ui::COLOR_ROOMS => {
                crate::color_legend::toggle();
                Ok(())
            }
            ui::GROUND_MAP => self.map_ground(cx),
            ui::NUMBERING => {
                crate::numbering_window::toggle();
                Ok(())
            }
            ui::PROGRAMME => {
                crate::programme_window::toggle();
                Ok(())
            }
            ui::HARDWARE => {
                crate::hardware_window::toggle();
                Ok(())
            }
            ui::TILING => {
                crate::tiling_window::toggle();
                Ok(())
            }
            ui::DRAINAGE => {
                crate::drainage_window::toggle();
                Ok(())
            }
            ui::FIRE_WATER => {
                crate::fire_water_window::toggle();
                Ok(())
            }
            ui::BILINGUAL => {
                crate::bilingual_window::toggle();
                Ok(())
            }
            ui::KITCHEN => {
                crate::kitchen_window::toggle();
                Ok(())
            }
            ui::FLOOR_HEATING => {
                crate::heating_window::toggle();
                Ok(())
            }
            ui::MASONRY => {
                crate::masonry_window::toggle();
                Ok(())
            }
            ui::LANDSCAPE => {
                crate::landscape_window::toggle();
                Ok(())
            }
            ui::LIGHTNING => {
                crate::lightning_window::toggle();
                Ok(())
            }
            ui::SITE_WORKS => {
                crate::site_window::toggle();
                Ok(())
            }
            ui::ACOUSTICS => {
                crate::acoustics_window::toggle();
                Ok(())
            }
            ui::ELEVATOR_TRAFFIC => {
                crate::traffic_window::toggle();
                Ok(())
            }
            ui::VEHICLE => {
                crate::vehicle_window::toggle();
                Ok(())
            }
            ui::PHOTO_MATCH => {
                crate::match_window::toggle();
                Ok(())
            }
            ui::ROOM_SURVEY => {
                crate::survey_window::toggle();
                Ok(())
            }
            ui::STAIR_BUILD => {
                crate::stair_window::toggle();
                Ok(())
            }
            ui::PRECAST => {
                crate::precast_window::toggle();
                Ok(())
            }
            ui::CABLES => {
                crate::cable_window::toggle();
                Ok(())
            }
            ui::GAS => {
                crate::gas_window::toggle();
                Ok(())
            }
            ui::PLANT_ROOM => {
                crate::plant_room_window::toggle();
                Ok(())
            }
            ui::FURNISH => {
                crate::furnish_window::toggle();
                Ok(())
            }
            ui::SEATING => {
                crate::seating_window::toggle();
                Ok(())
            }
            ui::LETTERING => {
                crate::lettering_window::toggle();
                Ok(())
            }
            ui::HEARTH => {
                crate::hearth_window::toggle();
                Ok(())
            }
            ui::RADIATORS => {
                crate::radiator_window::toggle();
                Ok(())
            }
            ui::VENTILATION => {
                crate::ventilation_window::toggle();
                Ok(())
            }
            ui::ARCADES => {
                crate::arcade_window::toggle();
                Ok(())
            }
            ui::CABINETS => {
                crate::cabinet_window::toggle();
                Ok(())
            }
            ui::IFC_CHOICE => {
                crate::ifc_choice_window::toggle();
                Ok(())
            }
            ui::SWITCHES => {
                crate::switch_window::toggle();
                Ok(())
            }
            ui::FIND_TOOL => {
                crate::find_window::toggle();
                Ok(())
            }
            ui::ESCAPE_LIGHTING => {
                crate::escape_window::toggle();
                Ok(())
            }
            ui::BRIDGES => {
                crate::bridges_window::toggle();
                Ok(())
            }
            ui::LOW_VOLTAGE => {
                crate::low_voltage_window::toggle();
                Ok(())
            }
            ui::LATERAL => {
                crate::lateral_window::toggle();
                Ok(())
            }
            ui::FREE => {
                crate::free_window::toggle();
                Ok(())
            }
            ui::IN_PLACE => {
                crate::in_place_window::toggle();
                Ok(())
            }
            ui::IN_PLACE_START => self.in_place_open(cx, intent, false),
            ui::IN_PLACE_EDIT => self.in_place_open(cx, intent, true),
            // Without a session its words do nothing.
            ui::IN_PLACE_DO => Ok(()),
            ui::SOLAR => {
                crate::solar_window::toggle();
                Ok(())
            }
            ui::ENVELOPE => {
                crate::envelope_window::toggle();
                Ok(())
            }
            ui::FRAME => {
                crate::frame_window::toggle();
                Ok(())
            }
            ui::CLASH_RULES => {
                crate::clash_window::toggle();
                Ok(())
            }
            ui::PLAN_RANGE => {
                crate::range_window::open(
                    intent
                        .params
                        .get("view")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|v| v.parse().ok()),
                );
                Ok(())
            }
            ui::PICK_FACE | ui::PICK_ELEMENT => {
                self.stop_all();
                crate::face_tool::start(if intent.command == ui::PICK_FACE {
                    crate::face_tool::Take::Face
                } else {
                    crate::face_tool::Take::Element
                });
                Ok(())
            }
            ui::SHOW_PLANE => {
                let shown = cx.document().ok().and_then(|d| {
                    let snapshot = d.snapshot();
                    crate::plan_state::current_in(cx.tab(), &snapshot)
                        .or_else(|| crate::plan_state::model_in(cx.tab(), &snapshot))
                });
                let made = Intent::new(archbuilder_commands::datum::WORK_PLANE_SHOW);
                self.intent(
                    cx,
                    &match shown {
                        Some(view) => made.with("view", view.to_string()),
                        None => made,
                    },
                )
            }
            ui::WORK_PLANE_WINDOW => {
                crate::plane_window::toggle();
                Ok(())
            }
            ui::TYPICAL => {
                crate::typical_window::toggle();
                Ok(())
            }
            ui::MACROS => {
                crate::macro_window::toggle();
                Ok(())
            }
            ui::MATERIAL_BROWSER => {
                crate::material_browser::toggle();
                Ok(())
            }
            ui::LIBRARY => {
                crate::library_window::toggle();
                Ok(())
            }
            ui::MACRO_RUN => self.run_macro(cx, intent),
            ui::GRAPHS => {
                crate::graph_window::toggle();
                Ok(())
            }
            ui::GRAPH_RUN => self.run_graph(cx, intent),
            ui::RESULTS => {
                crate::results_window::toggle();
                Ok(())
            }
            archbuilder_io::picture::SAVE_IMAGE => self.save_image(cx, intent),
            archbuilder_io::picture::SAVE_VIDEO => self.save_video(cx, intent),
            archbuilder_io::picture::SAVE_PRESENTATION => self.save_presentation(cx, intent),
            ui::SECTION_BOX => self.toggle_section_box(cx),
            ui::HIDE_IN_VIEW => self.hide_in_view(cx),
            ui::SHOW_IN_VIEW => self.show_in_view(cx),
            ui::REPEAT => self.repeat(cx),
            ui::COPY => self.copy_to_clipboard(cx),
            ui::CUT => self.cut(cx),
            arc_app::commands::EDIT_UNDO => self.undo(cx),
            CLIPBOARD_PASTE if plain => self.paste(cx),
            CLIPBOARD_PASTE_TO_STOREY if plain => self.paste_to_storey(cx),
            ui::SELECT_ALL => cx.document().map(|d| {
                let ids = selection::all(&d.snapshot(), &self.habits.vis);
                cx.ask(select_intent(&ids, "replace"));
            }),
            ui::SELECT_TYPE => self.hideable(cx).map(|(snapshot, ids)| {
                let all = selection::all_of_types_in(&snapshot, &ids, &self.habits.vis);
                cx.ask(select_intent(&all, "replace"));
            }),
            ui::SELECT_KIND => self.hideable(cx).map(|(snapshot, ids)| {
                let all = selection::all_of_kinds_in(&snapshot, &ids, &self.habits.vis);
                cx.ask(select_intent(&all, "replace"));
            }),
            ui::SELECT_ONLY => {
                let kind = intent
                    .params
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                cx.document().map(|d| {
                    let ids = selection::only(&d.snapshot(), cx.selection(), kind);
                    cx.ask(select_intent(&ids, "replace"));
                })
            }
            ui::SELECT_PREVIOUS => cx.document().map(|d| {
                let ids = self.habits.memory.previous(&d.snapshot());
                if !ids.is_empty() {
                    cx.ask(select_intent(&ids, "replace"));
                }
            }),
            ui::SELECT_ID => self.select_by_id(cx, intent),
            ui::HIDE => self.hideable(cx).map(|(snapshot, ids)| {
                self.habits.vis.hide(&snapshot, &ids);
                cx.ask(Intent::new(arc_app::commands::SELECT_CLEAR));
            }),
            ui::ISOLATE => self.hideable(cx).map(|(snapshot, ids)| {
                self.habits.vis.isolate(&snapshot, &ids);
            }),
            ui::HIDE_KIND => self.hideable(cx).map(|(snapshot, ids)| {
                self.habits
                    .vis
                    .hide_kinds(&visibility::kinds_of(&snapshot, &ids));
                cx.ask(Intent::new(arc_app::commands::SELECT_CLEAR));
            }),
            ui::ISOLATE_KIND => self.hideable(cx).map(|(snapshot, ids)| {
                self.habits
                    .vis
                    .isolate_kinds(&visibility::kinds_of(&snapshot, &ids));
            }),
            ui::REVEAL => {
                self.habits.reveal = !self.habits.reveal;
                Ok(())
            }
            ui::RESET_VISIBILITY => {
                self.habits.vis.reset();
                Ok(())
            }
            ui::ZOOM_EXTENTS => {
                // A plan view frames its storey's elements, not everything in the scene.
                self.habits.view = Some(match (self.habits.plan, cx.document()) {
                    (Some(view), Ok(d)) => plan_framing(&d.snapshot(), view),
                    (None, Ok(d)) => extents_3d(&d.snapshot(), cx.camera()),
                    _ => ViewRequest::Extents,
                });
                Ok(())
            }
            ui::NUDGE => self.nudge(cx, intent),
            ui::NEXT_SNAP => {
                self.next_snap(cx, intent);
                Ok(())
            }
            ui::SNAP => {
                let on = intent.params.get("on").and_then(serde_json::Value::as_bool);
                self.toggle_snap(cx, on);
                Ok(())
            }
            menu::PROPERTIES => {
                cx.ask_panel(crate::PROPERTIES);
                Ok(())
            }
            // With a plan open and no storey picked, the storey of the plan is meant.
            STOREY_DELETE if plain => {
                let snapshot = match cx.document() {
                    Ok(d) => d.snapshot(),
                    Err(error) => return Some(Err(error)),
                };
                let picked = cx.selection().iter().any(|id| {
                    matches!(
                        spatial::type_of(&snapshot, *id).as_deref(),
                        Some(STOREY | LEVEL)
                    )
                });
                let shown = self
                    .habits
                    .plan
                    .filter(|_| !picked)
                    .and_then(|v| crate::plan_state::storey_of(&snapshot, v));
                let (storey, _) = shown?;
                self.run(
                    cx,
                    STOREY_DELETE,
                    serde_json::json!({"storey": storey.to_string()}),
                )
                .map(drop)
            }
            _ if plain && OPENS_PROPERTIES.contains(&command) => cx.document().map(|d| {
                if let Some(project) = spatial::project(&d.snapshot()) {
                    cx.ask(select_intent(&[project.id], "replace"));
                }
                cx.ask_panel(crate::PROPERTIES);
            }),
            ui::GRAPHICS => {
                cx.ask_panel(crate::GRAPHICS);
                Ok(())
            }
            ui::ASSIST => {
                if intent.params.contains_key("design") {
                    crate::chrome::request_design();
                }
                if intent.params.contains_key("sample") {
                    crate::chrome::request_sample();
                }
                cx.ask_panel(crate::ASSIST);
                Ok(())
            }
            ui::TRACE => {
                crate::chrome::request_trace();
                cx.ask_panel(crate::ASSIST);
                Ok(())
            }
            ui::WARNINGS => {
                cx.ask_panel(crate::WARNINGS);
                Ok(())
            }
            ui::MATERIALS => {
                cx.ask_panel(crate::MATERIALS);
                Ok(())
            }
            ui::ZOOM_TO => cx.document().map(|d| {
                let snapshot = d.snapshot();
                let ids: Vec<ObjectId> = intent
                    .params
                    .get("objects")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str)
                    .filter_map(|t| t.parse::<ObjectId>().ok())
                    .filter(|id| spatial::get(&snapshot, *id).is_some())
                    .take(selection::MAX_SELECTED)
                    .collect();
                if !ids.is_empty() {
                    cx.ask(select_intent(&ids, "replace"));
                }
                if let Some((a, b)) = crate::warnings_panel::bounds(&snapshot, &ids) {
                    self.habits.view = Some(ViewRequest::Window { a, b });
                }
            }),
            EXPORT_SHORTCUTS => self.export_shortcuts(cx, intent),
            IMPORT_SHORTCUTS => self.import_shortcuts(cx, intent),
            _ => return None,
        };
        if result.is_ok() {
            arc_app::telemetry::used(command);
        }
        Some(result)
    }

    fn select_by_id(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let snapshot = cx.document()?.snapshot();
        let mut ids: Vec<ObjectId> = Vec::new();
        for text in intent
            .params
            .get("objects")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .take(selection::MAX_SELECTED)
        {
            let found = text
                .parse::<ObjectId>()
                .ok()
                .filter(|id| spatial::get(&snapshot, *id).is_some());
            match found {
                Some(id) => ids.push(id),
                None => return Err(Error::new(codes::OBJECT_NOT_FOUND).with_arg("id", text)),
            }
        }
        if ids.is_empty() {
            return Err(Error::new(codes::NOTHING_SELECTED));
        }
        let count = i64::try_from(ids.len()).unwrap_or(0);
        cx.ask(select_intent(&ids, "replace"));
        self.say(
            cx,
            SELECTED_ID.message_id,
            &[("count", arc_base::error::Value::Int(count))],
        );
        Ok(())
    }

    /// Runs the file command `command` on the file `path` names (a relative name is taken in the
    /// document's folder, as an export is) with a session that reaches that folder only.
    fn run_file_command(
        &mut self,
        cx: &InteractionContext<'_>,
        command: &str,
        intent: &Intent,
        extra: Option<(&str, String)>,
    ) -> Result<(String, arc_command::Outcome)> {
        let path = intent
            .params
            .get("path")
            .and_then(serde_json::Value::as_str)
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| Error::new(archbuilder_io::error::codes::PATH_REQUIRED))?;
        let (target, session) = Self::file_session(cx, path)?;
        let mut params = serde_json::json!({ "path": target.display().to_string() });
        if let (Some((key, value)), Some(map)) = (extra, params.as_object_mut()) {
            map.insert(key.to_owned(), serde_json::Value::String(value));
        }
        let mut invocation = Invocation::new(command.to_owned(), params);
        invocation.seed = self.next_seed();
        let (Some(registry), document) = (self.registry.as_ref(), cx.document()?) else {
            return Err(Error::new(arc_command::error::codes::PARAMS_INVALID));
        };
        let outcome = arc_app::telemetry::invoke(registry, document, &session, invocation)?;
        Ok((target.display().to_string(), outcome))
    }

    /// Writes the effective shortcut table to the file of the `path` parameter.
    fn export_shortcuts(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let setting = match cx.setting(shortcuts::SETTING) {
            Some(SettingValue::Text(t)) => t,
            _ => String::new(),
        };
        let text = Table::with_overrides(&setting).to_json();
        let (name, _) =
            self.run_file_command(cx, EXPORT_SHORTCUTS, intent, Some(("text", text)))?;
        self.say(cx, SHORTCUTS_EXPORTED.message_id, &[("path", name.into())]);
        Ok(())
    }

    /// Reads a shortcut table from the file of the `path` parameter and makes it the table.
    fn import_shortcuts(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let (_, outcome) = self.run_file_command(cx, IMPORT_SHORTCUTS, intent, None)?;
        let text = outcome
            .value
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let registry = self.registry.as_ref();
        let known = |c: &str| {
            shortcuts::defaults().iter().any(|(_, d)| *d == c)
                || registry.is_some_and(|r| r.get(c).is_some())
        };
        let table = Table::from_json(text, &known)?;
        let count = i64::try_from(table.iter().count()).unwrap_or(0);
        cx.ask_setting(
            shortcuts::SETTING,
            Some(SettingValue::Text(table.overrides())),
        );
        self.habits.table = None;
        self.say(
            cx,
            SHORTCUTS_IMPORTED.message_id,
            &[("count", arc_base::error::Value::Int(count))],
        );
        Ok(())
    }

    /// A word typed in the command line that names one of these commands.
    pub(super) fn habit_word(&self, text: &str) -> Option<Intent> {
        typed_word(text)
    }
}

/// The most views whose camera is kept.
const MAX_CAMERAS: usize = 256;

/// The window a plan view of an empty storey is framed on, in meters: about a small house.
const EMPTY_PLAN: ([f64; 2], [f64; 2]) = ([-3.0, -3.0], [15.0, 9.0]);

/// The 3D view framed on the building elements, with the camera's own direction. The scene's
/// extents would count the level planes too, which reach far past a house; they are the
/// fallback for a document without elements.
fn extents_3d(snapshot: &arc_doc::Snapshot, camera: &arc_geom::view::ViewFrame) -> ViewRequest {
    let Some((lo, hi)) = selection::element_box(snapshot) else {
        return ViewRequest::Extents;
    };
    let center = arc_base::math::Point3::new(
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    );
    let radius = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).hypot(hi[2] - lo[2]) / 2.0;
    // The aspect 1 fits the sphere in the narrower direction, so it fits in any viewport that is
    // not taller than wide. The factor is the shell's own margin of its zoom extents.
    arc_gpu::navigation::zoom_to_sphere(
        camera,
        &center,
        (radius * 1.1).max(0.5),
        1.0,
        &arc_base::Tolerance::DEFAULT,
    )
    .map_or(ViewRequest::Extents, ViewRequest::Camera)
}

/// The share of the larger side of a plan frame that is left empty on every side, so that a label
/// at the edge of the elements (a rubber-band length, a tag) is not clipped.
const PLAN_MARGIN: f64 = 0.1;
/// The least margin of a plan frame, in meters: a single wall has no height to take a share of.
const PLAN_MARGIN_MIN: f64 = 0.5;

/// The rectangle `(a, b)` grown by [`PLAN_MARGIN`] of its larger side on every side.
fn padded((a, b): ([f64; 2], [f64; 2])) -> ([f64; 2], [f64; 2]) {
    let side = (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
    let pad = (side * PLAN_MARGIN).max(PLAN_MARGIN_MIN);
    ([a[0] - pad, a[1] - pad], [b[0] + pad, b[1] + pad])
}

/// What the plan view `view` of `storey` shows, as a rectangle: the elements of the storey that the
/// view draws, its annotations and the heads of its grids. `None` when there is nothing.
fn plan_content(
    snapshot: &arc_doc::Snapshot,
    view: ObjectId,
    storey: ObjectId,
) -> Option<([f64; 2], [f64; 2])> {
    use archbuilder_model::plan::{DISCIPLINE_VIEW, outside_discipline};
    use archbuilder_model::view::{Category, settings_of};
    let settings = spatial::get(snapshot, view).and_then(|v| settings_of(snapshot, &v));
    let outside = archbuilder_model::view_settings::of_view(snapshot, view, DISCIPLINE_VIEW)
        .map(|d| outside_discipline(snapshot, &d))
        .unwrap_or_default();
    let drawn = |key: &str| {
        let at = Category::of_key(key).and_then(|c| Category::ALL.iter().position(|a| *a == c));
        at.zip(settings.as_ref())
            .and_then(|(at, s)| s.shown.get(at).copied())
            .unwrap_or(true)
    };
    let ids: Vec<ObjectId> = archbuilder_model::types::ELEMENTS
        .iter()
        .filter(|key| drawn(key))
        .flat_map(|key| spatial::children(snapshot, key, storey))
        .map(|o| o.id)
        .filter(|id| !outside.contains(id))
        .filter(|id| settings.as_ref().is_none_or(|s| !s.hidden.contains(id)))
        .collect();
    let elements = crate::warnings_panel::extent(snapshot, &ids)?;
    // The annotations and the grid heads stand around the elements.
    let notes = crate::annotation_view::drawing(snapshot, view, '.');
    let mut around: Vec<[f64; 2]> = notes.texts.iter().map(|t| t.at).collect();
    for stroke in &notes.strokes {
        around.extend(archbuilder_model::plan::flatten(&stroke.curve));
    }
    let level = crate::plan_state::storey_of(snapshot, view).map_or(0.0, |(_, level)| level);
    let over = settings.as_ref().map_or(&[][..], |s| &s.datum_views);
    around.extend(crate::datum_view::heads(snapshot, level, over));
    Some(
        around
            .into_iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .fold(elements, |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            }),
    )
}

/// The camera of the plan view `view`: straight down at its level, framed on the elements of its
/// storey (on [`EMPTY_PLAN`] when the storey has none, so the view still looks straight down).
fn plan_framing(snapshot: &arc_doc::Snapshot, view: ObjectId) -> ViewRequest {
    let Some((storey, level)) = crate::plan_state::storey_of(snapshot, view) else {
        return ViewRequest::Extents;
    };
    let turn = archbuilder_model::coordinates::plan_rotation(snapshot, view);
    // A storey without elements shows the place of the building on it.
    let building =
        || selection::element_box(snapshot).map(|(lo, hi)| ([lo[0], lo[1]], [hi[0], hi[1]]));
    let (a, b) = plan_content(snapshot, view, storey)
        .or_else(building)
        .map_or(EMPTY_PLAN, padded);
    if turn.abs() < 1e-9 {
        ViewRequest::Plan { a, b, z: level }
    } else {
        super::views::turned_plan(a, b, level, turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_words_open_the_plan_and_the_3d_view() {
        for (text, view) in [
            ("plan", "plan"),
            ("PLAN", "plan"),
            ("3d", "3d"),
            ("3b", "3d"),
        ] {
            let intent = typed_word(text).unwrap();
            assert_eq!(intent.command, ui::OPEN_VIEW);
            assert_eq!(
                intent.params.get("view").and_then(|v| v.as_str()),
                Some(view)
            );
        }
        assert!(typed_word("plan now").is_none());
    }

    #[test]
    fn a_plan_frame_leaves_a_tenth_of_its_side_on_every_side() {
        let (a, b) = padded(([0.0, 0.0], [10.0, 6.0]));
        assert_eq!((a, b), ([-1.0, -1.0], [11.0, 7.0]));
        // A single wall has no height: the least margin applies.
        let (a, b) = padded(([0.0, 0.0], [2.0, 0.0]));
        assert_eq!((a, b), ([-0.5, -0.5], [2.5, 0.5]));
    }
}
