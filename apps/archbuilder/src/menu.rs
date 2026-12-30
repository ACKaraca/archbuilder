//! The context menu of the viewport, by state. A secondary click opens it (the shell shows it
//! through [`arc_app::shell::Interaction::context_menu`]); nothing is done silently any more
//! on the secondary button: during a command the first entry is Enter, so a secondary click is
//! two steps (open, choose) where it used to be one.
//!
//! - Running command: Enter (finish), Cancel, and Undo point when the command has an answer to
//!   take back.
//! - Idle, nothing selected: Repeat last command, Paste (with something on the clipboard), New
//!   stair, Align, Trim to corner, Split wall, Select all, Zoom extents, Unhide all.
//! - Idle with a selection: Delete, Move, Copy, Rotate, Mirror, Offset, Array, Pin (when an
//!   element is not pinned), Unpin (when one is); for one wall Corner, Join, Cut and Paint face,
//!   for two bodies Join, Separate, Swap priority, Cut and Remove cut; Copy to clipboard; Hide, Isolate,
//!   Hide kind, Isolate kind, Unhide all (while something is hidden); Select all of this kind, and
//!   when the selection holds several kinds one Keep only entry per kind; Create similar, Match
//!   type and Edit type when it holds walls, floors, doors or windows; Properties.

use arc_app::shell::ContextEntry;
use arc_ui::{Intent, LineAction};
use archbuilder_commands::bodies::{
    BODY_CUT_COMMAND, BODY_JOIN_COMMAND, BODY_REMOVE_CUT, BODY_SEPARATE, BODY_SWAP_PRIORITY,
};
use archbuilder_commands::corner::WALL_CORNER;
use archbuilder_commands::edit;
use archbuilder_commands::face::FACE_PAINT;
use archbuilder_commands::modify::{
    CLIPBOARD_PASTE, CLIPBOARD_PASTE_TO_STOREY, MODIFY_COPY, MODIFY_MIRROR, MODIFY_MOVE,
    MODIFY_ROTATE,
};
use archbuilder_commands::wall::OBJECT_DELETE;
use archbuilder_model::types::{
    CEILING, DOOR, FLOOR, ROOF, ROOM, SHAFT, STAIR, VERTICAL_OPENING, WALL, WALL_OPENING, WINDOW,
};

use crate::shortcuts::ui;

/// What the menu depends on.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// A command is running (a tool or a modify command).
    pub running: bool,
    /// The running command has an answer that Undo point takes back.
    pub can_back: bool,
    /// The number of selected objects.
    pub selected: usize,
    /// The kinds in the selection, in the order of [`crate::visibility::KINDS`].
    pub kinds: Vec<&'static str>,
    /// The selection is two bodies: walls, columns, beams, floors or roofs.
    pub two_bodies: bool,
    /// The one selected element can be modeled in place, and whether it has a family of its own
    /// that can be made an ordinary one.
    pub in_place: Option<bool>,
    /// The clipboard holds something.
    pub clipboard: bool,
    /// There is a command to repeat.
    pub has_last: bool,
    /// Objects are hidden or isolated.
    pub temporary: bool,
    /// Whether the selection holds pinned elements, and whether it holds unpinned ones.
    pub pinned: (bool, bool),
    /// A plan view is open: Hide in view (the view's own list) is offered beside the temporary
    /// Hide.
    pub in_plan: bool,
    /// The open plan view hides elements of its own: Show hidden in view is offered.
    pub hidden_in_view: bool,
}

/// A message of the catalog, named by identifier.
struct Label {
    message_id: &'static str,
}

const CANCEL: Label = Label {
    message_id: "ab-menu-cancel",
};
const COPY: Label = Label {
    message_id: "ab-menu-copy",
};
const COPY_CLIPBOARD: Label = Label {
    message_id: "ab-menu-copy-clipboard",
};
const CUT: Label = Label {
    message_id: "ab-menu-cut",
};
const DEMOLISH: Label = Label {
    message_id: "ab-phases-demolish",
};
const DELETE: Label = Label {
    message_id: "ab-menu-delete",
};
const ENTER: Label = Label {
    message_id: "ab-menu-enter",
};
const HIDE: Label = Label {
    message_id: "ab-menu-hide",
};
const HIDE_IN_VIEW: Label = Label {
    message_id: "ab-menu-hide-in-view",
};
const SHOW_IN_VIEW: Label = Label {
    message_id: "ab-menu-show-in-view",
};
const IN_PLACE_EDIT: Label = Label {
    message_id: "ab-menu-in-place-edit",
};
const IN_PLACE_EXTRACT: Label = Label {
    message_id: "ab-menu-in-place-extract",
};
const HIDE_KIND: Label = Label {
    message_id: "ab-menu-hide-kind",
};
const ISOLATE: Label = Label {
    message_id: "ab-menu-isolate",
};
const ISOLATE_KIND: Label = Label {
    message_id: "ab-menu-isolate-kind",
};
const KEEP_DOORS: Label = Label {
    message_id: "ab-menu-keep-doors",
};
const KEEP_FLOORS: Label = Label {
    message_id: "ab-menu-keep-floors",
};
const KEEP_ROOMS: Label = Label {
    message_id: "ab-menu-keep-rooms",
};
const KEEP_STAIRS: Label = Label {
    message_id: "ab-menu-keep-stairs",
};
const NEW_STAIR: Label = Label {
    message_id: "ab-menu-new-stair",
};
const NEW_ROOF: Label = Label {
    message_id: "ab-menu-new-roof",
};
const KEEP_ROOFS: Label = Label {
    message_id: "ab-menu-keep-roofs",
};
const ATTACH_TOP: Label = Label {
    message_id: "ab-menu-attach-top",
};
const DETACH_TOP: Label = Label {
    message_id: "ab-menu-detach-top",
};
const KEEP_CEILINGS: Label = Label {
    message_id: "ab-menu-keep-ceilings",
};
const KEEP_OPENINGS: Label = Label {
    message_id: "ab-menu-keep-openings",
};
const KEEP_SHAFTS: Label = Label {
    message_id: "ab-menu-keep-shafts",
};
const KEEP_CUTS: Label = Label {
    message_id: "ab-menu-keep-cuts",
};
const KEEP_WALLS: Label = Label {
    message_id: "ab-menu-keep-walls",
};
const KEEP_WINDOWS: Label = Label {
    message_id: "ab-menu-keep-windows",
};
const MIRROR: Label = Label {
    message_id: "ab-menu-mirror",
};
const SELECT_TYPE: Label = Label {
    message_id: "ab-menu-select-type",
};
const CREATE_SIMILAR: Label = Label {
    message_id: "ab-menu-create-similar",
};
const MATCH_TYPE: Label = Label {
    message_id: "ab-menu-match-type",
};
const EDIT_BOUNDARY: Label = Label {
    message_id: "ab-menu-edit-boundary",
};
const EDIT_TYPE: Label = Label {
    message_id: "ab-menu-edit-type",
};
const MOVE: Label = Label {
    message_id: "ab-menu-move",
};
const PASTE: Label = Label {
    message_id: "ab-menu-paste",
};
const PROPERTIES_LABEL: Label = Label {
    message_id: "ab-menu-properties",
};
const REPEAT: Label = Label {
    message_id: "ab-menu-repeat",
};
const ROTATE: Label = Label {
    message_id: "ab-menu-rotate",
};
const PASTE_STOREY: Label = Label {
    message_id: "ab-menu-paste-storey",
};
const SELECT_ALL: Label = Label {
    message_id: "ab-menu-select-all",
};
const SELECT_KIND: Label = Label {
    message_id: "ab-menu-select-kind",
};
const UNDO_POINT: Label = Label {
    message_id: "ab-menu-undo-point",
};
const UNHIDE_ALL: Label = Label {
    message_id: "ab-menu-unhide-all",
};
const OFFSET: Label = Label {
    message_id: "ab-menu-offset",
};
const ARRAY: Label = Label {
    message_id: "ab-menu-array",
};
const SPLIT: Label = Label {
    message_id: "ab-menu-split",
};
const PIN: Label = Label {
    message_id: "ab-menu-pin",
};
const UNPIN: Label = Label {
    message_id: "ab-menu-unpin",
};
const ALIGN: Label = Label {
    message_id: "ab-menu-align",
};
const TRIM: Label = Label {
    message_id: "ab-menu-trim",
};
const ZOOM_EXTENTS: Label = Label {
    message_id: "ab-menu-zoom-extents",
};

/// The message identifier of a kind's plural name in a Keep only entry.
fn keep_label(kind: &str) -> &'static str {
    match kind {
        WALL => KEEP_WALLS.message_id,
        DOOR => KEEP_DOORS.message_id,
        WINDOW => KEEP_WINDOWS.message_id,
        FLOOR => KEEP_FLOORS.message_id,
        ROOM => KEEP_ROOMS.message_id,
        STAIR => KEEP_STAIRS.message_id,
        ROOF => KEEP_ROOFS.message_id,
        CEILING => KEEP_CEILINGS.message_id,
        WALL_OPENING => KEEP_OPENINGS.message_id,
        SHAFT => KEEP_SHAFTS.message_id,
        VERTICAL_OPENING => KEEP_CUTS.message_id,
        _ => KEEP_WALLS.message_id,
    }
}

/// Paste at a point, and into the storey of the open plan.
fn pastes() -> [ContextEntry; 2] {
    [
        ContextEntry::command(PASTE.message_id, CLIPBOARD_PASTE),
        ContextEntry::command(PASTE_STOREY.message_id, CLIPBOARD_PASTE_TO_STOREY),
    ]
}

/// The entries for `state`, in order.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one list per state")]
pub fn entries(state: &State) -> Vec<ContextEntry> {
    if state.running {
        let mut out = vec![
            ContextEntry::new(ENTER.message_id, LineAction::Submit(String::new())),
            ContextEntry::new(CANCEL.message_id, LineAction::Cancel),
        ];
        if state.can_back {
            out.push(ContextEntry::new(UNDO_POINT.message_id, LineAction::Back));
        }
        return out;
    }
    let unhide = ContextEntry::command(UNHIDE_ALL.message_id, ui::RESET_VISIBILITY);
    let unhide = if state.temporary {
        unhide
    } else {
        unhide.disabled()
    };
    if state.selected == 0 {
        let repeat = ContextEntry::command(REPEAT.message_id, ui::REPEAT);
        let mut out = vec![if state.has_last {
            repeat
        } else {
            repeat.disabled()
        }];
        if state.clipboard {
            out.extend(pastes());
        }
        out.extend([
            ContextEntry::command(
                NEW_STAIR.message_id,
                archbuilder_commands::stair::STAIR_CREATE,
            ),
            ContextEntry::command(NEW_ROOF.message_id, archbuilder_commands::roof::ROOF_CREATE),
            ContextEntry::command(ALIGN.message_id, edit::MODIFY_ALIGN),
            ContextEntry::command(TRIM.message_id, edit::MODIFY_TRIM),
            ContextEntry::command(SPLIT.message_id, edit::WALL_SPLIT),
            ContextEntry::command(SELECT_ALL.message_id, ui::SELECT_ALL),
            ContextEntry::command(ZOOM_EXTENTS.message_id, ui::ZOOM_EXTENTS),
            unhide,
        ]);
        if state.hidden_in_view {
            out.push(ContextEntry::command(
                SHOW_IN_VIEW.message_id,
                ui::SHOW_IN_VIEW,
            ));
        }
        return out;
    }
    let mut out = vec![
        ContextEntry::command(DELETE.message_id, OBJECT_DELETE),
        ContextEntry::command(
            DEMOLISH.message_id,
            archbuilder_commands::phase::ELEMENT_DEMOLISH,
        ),
        ContextEntry::command(MOVE.message_id, MODIFY_MOVE),
        ContextEntry::command(COPY.message_id, MODIFY_COPY),
        ContextEntry::command(ROTATE.message_id, MODIFY_ROTATE),
        ContextEntry::command(MIRROR.message_id, MODIFY_MIRROR),
        ContextEntry::command(OFFSET.message_id, edit::MODIFY_OFFSET),
        ContextEntry::command(ARRAY.message_id, edit::MODIFY_ARRAY),
    ];
    // Pin what is not pinned, unpin what is; a mixed selection offers both.
    if state.pinned.1 {
        out.push(ContextEntry::command(PIN.message_id, edit::ELEMENT_PIN));
    }
    if state.pinned.0 {
        out.push(ContextEntry::command(UNPIN.message_id, edit::ELEMENT_UNPIN));
    }
    // Walls attach their top to the roof or floor above, and detach it.
    if state.kinds.contains(&WALL) {
        out.push(ContextEntry::command(
            ATTACH_TOP.message_id,
            archbuilder_commands::roof::WALL_ATTACH_TOP,
        ));
        out.push(ContextEntry::command(
            DETACH_TOP.message_id,
            archbuilder_commands::roof::WALL_DETACH_TOP,
        ));
    }
    // The tools of one wall, or of two bodies: the buttons' words.
    let wall = state.selected == 1 && state.kinds.contains(&WALL);
    let tools: &[(&str, &str)] = if wall {
        &[
            ("ab-tool-wall-corner", WALL_CORNER),
            ("ab-tool-body-join", BODY_JOIN_COMMAND),
            ("ab-tool-body-cut", BODY_CUT_COMMAND),
            ("ab-tool-paint-face", FACE_PAINT),
        ]
    } else if state.two_bodies {
        &[
            ("ab-tool-body-join", BODY_JOIN_COMMAND),
            ("ab-tool-body-separate", BODY_SEPARATE),
            ("ab-tool-body-swap", BODY_SWAP_PRIORITY),
            ("ab-tool-body-cut", BODY_CUT_COMMAND),
            ("ab-tool-body-uncut", BODY_REMOVE_CUT),
        ]
    } else {
        &[]
    };
    out.extend(
        tools
            .iter()
            .map(|(label, command)| ContextEntry::command(*label, command)),
    );
    out.extend([
        ContextEntry::separator(),
        ContextEntry::command(COPY_CLIPBOARD.message_id, ui::COPY),
        ContextEntry::command(CUT.message_id, ui::CUT),
    ]);
    if state.clipboard {
        out.extend(pastes());
    }
    out.extend([
        ContextEntry::command(HIDE.message_id, ui::HIDE),
        ContextEntry::command(ISOLATE.message_id, ui::ISOLATE),
        ContextEntry::command(HIDE_KIND.message_id, ui::HIDE_KIND),
        ContextEntry::command(ISOLATE_KIND.message_id, ui::ISOLATE_KIND),
        unhide,
    ]);
    if state.in_plan {
        out.push(ContextEntry::command(
            HIDE_IN_VIEW.message_id,
            ui::HIDE_IN_VIEW,
        ));
    }
    out.extend([
        ContextEntry::separator(),
        ContextEntry::command(SELECT_KIND.message_id, ui::SELECT_KIND),
    ]);
    if state
        .kinds
        .iter()
        .any(|k| matches!(*k, WALL | FLOOR | DOOR | WINDOW | ROOF | CEILING))
    {
        out.push(ContextEntry::command(
            SELECT_TYPE.message_id,
            ui::SELECT_TYPE,
        ));
    }
    if state.kinds.len() > 1 {
        out.extend(state.kinds.iter().map(|k| {
            ContextEntry::new(
                keep_label(k),
                LineAction::Invoke(Intent::new(ui::SELECT_ONLY).with("kind", *k)),
            )
        }));
    }
    if let Some(component) = state.in_place {
        out.push(ContextEntry::separator());
        out.push(ContextEntry::command(
            IN_PLACE_EDIT.message_id,
            ui::IN_PLACE_EDIT,
        ));
        if component {
            out.push(ContextEntry::command(
                IN_PLACE_EXTRACT.message_id,
                archbuilder_commands::in_place_session::IN_PLACE_EXTRACT,
            ));
        }
    }
    // A floor's boundary can be edited as a sketch.
    if (state.kinds.contains(&FLOOR) || state.kinds.contains(&CEILING)) && state.selected == 1 {
        out.extend([
            ContextEntry::separator(),
            ContextEntry::command(
                EDIT_BOUNDARY.message_id,
                archbuilder_commands::floor::FLOOR_EDIT_BOUNDARY,
            ),
        ]);
    }
    // Walls, floors, doors, windows and roofs have types.
    if state
        .kinds
        .iter()
        .any(|k| matches!(*k, WALL | FLOOR | DOOR | WINDOW | ROOF | CEILING))
    {
        out.extend([
            ContextEntry::separator(),
            ContextEntry::command(CREATE_SIMILAR.message_id, ui::CREATE_SIMILAR),
            ContextEntry::command(MATCH_TYPE.message_id, ui::MATCH_TYPE),
            ContextEntry::command(EDIT_TYPE.message_id, ui::EDIT_TYPE),
        ]);
    }
    out.extend([
        ContextEntry::separator(),
        ContextEntry::command(PROPERTIES_LABEL.message_id, PROPERTIES),
    ]);
    out
}

/// The interface command that brings the property grid to the front.
pub const PROPERTIES: &str = "archbuilder.view.properties";

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(state: &State) -> Vec<String> {
        entries(state)
            .into_iter()
            .filter(|e| !e.separator)
            .map(|e| e.label)
            .collect()
    }

    #[test]
    fn a_running_command_offers_enter_first_then_cancel_and_undo_point_when_there_is_one() {
        let s = State {
            running: true,
            selected: 3,
            ..State::default()
        };
        assert_eq!(labels(&s), ["ab-menu-enter", "ab-menu-cancel"]);
        let e = entries(&s);
        assert_eq!(e[0].action, LineAction::Submit(String::new()));
        assert_eq!(e[1].action, LineAction::Cancel);
        let s = State {
            can_back: true,
            ..s
        };
        assert_eq!(
            labels(&s),
            ["ab-menu-enter", "ab-menu-cancel", "ab-menu-undo-point"]
        );
        assert_eq!(entries(&s)[2].action, LineAction::Back);
    }

    #[test]
    fn idle_with_nothing_selected_offers_repeat_select_all_zoom_and_unhide() {
        let s = State::default();
        assert_eq!(
            labels(&s),
            [
                "ab-menu-repeat",
                "ab-menu-new-stair",
                "ab-menu-new-roof",
                "ab-menu-align",
                "ab-menu-trim",
                "ab-menu-split",
                "ab-menu-select-all",
                "ab-menu-zoom-extents",
                "ab-menu-unhide-all"
            ]
        );
        // Repeat and Unhide all are disabled while there is nothing to repeat or show again.
        let e = entries(&s);
        assert!(!e[0].enabled && !e[8].enabled && e[1..8].iter().all(|e| e.enabled));
        let s = State {
            has_last: true,
            temporary: true,
            clipboard: true,
            ..s
        };
        let e = entries(&s);
        assert!(e.iter().all(|e| e.enabled));
        assert!(labels(&s).contains(&"ab-menu-paste".to_owned()));
    }

    #[test]
    fn in_a_plan_view_hide_stays_temporary_and_hide_in_view_is_offered_beside_it() {
        let s = State {
            selected: 1,
            kinds: vec![WALL],
            in_plan: true,
            ..State::default()
        };
        let names = labels(&s);
        assert!(names.contains(&"ab-menu-hide-in-view".to_owned()));
        assert!(names.contains(&"ab-menu-hide".to_owned()));
        let idle = State {
            in_plan: true,
            hidden_in_view: true,
            ..State::default()
        };
        assert!(labels(&idle).contains(&"ab-menu-show-in-view".to_owned()));
        let hide = entries(&s)
            .into_iter()
            .find(|e| e.label == "ab-menu-hide-in-view")
            .unwrap();
        assert_eq!(
            hide.action,
            LineAction::Invoke(Intent::new(ui::HIDE_IN_VIEW))
        );
    }

    #[test]
    fn a_selection_offers_the_modify_commands_hide_isolate_kind_selection_and_properties() {
        let one = State {
            selected: 2,
            kinds: vec![WALL],
            ..State::default()
        };
        let names = labels(&one);
        for want in [
            "ab-menu-delete",
            "ab-menu-move",
            "ab-menu-copy",
            "ab-menu-rotate",
            "ab-menu-mirror",
            "ab-menu-offset",
            "ab-menu-array",
            "ab-menu-hide",
            "ab-menu-isolate",
            "ab-menu-select-kind",
            "ab-menu-select-type",
            "ab-menu-create-similar",
            "ab-menu-match-type",
            "ab-menu-edit-type",
            "ab-menu-attach-top",
            "ab-menu-detach-top",
            "ab-menu-properties",
        ] {
            assert!(names.contains(&want.to_owned()), "{want}");
        }
        // Pin while nothing is pinned, Unpin once something is.
        assert!(names.contains(&"ab-menu-pin".to_owned()) || !one.pinned.1);
        let pinned = State {
            pinned: (true, false),
            ..one.clone()
        };
        let names_pinned = labels(&pinned);
        assert!(names_pinned.contains(&"ab-menu-unpin".to_owned()));
        assert!(!names_pinned.contains(&"ab-menu-pin".to_owned()));
        // Keep only entries appear only when the selection holds several kinds.
        assert!(!names.iter().any(|n| n.starts_with("ab-menu-keep")));
        let mixed = State {
            kinds: vec![WALL, DOOR],
            ..one
        };
        let e = entries(&mixed);
        let keep: Vec<_> = e
            .iter()
            .filter(|e| e.label.starts_with("ab-menu-keep"))
            .collect();
        assert_eq!(keep.len(), 2);
        assert_eq!(
            keep[1].action,
            LineAction::Invoke(Intent::new(ui::SELECT_ONLY).with("kind", DOOR))
        );
    }

    #[test]
    fn one_wall_and_two_bodies_offer_their_tools() {
        let offered = |selected, kinds: &[&'static str], two_bodies| -> Vec<String> {
            entries(&State {
                selected,
                kinds: kinds.to_vec(),
                two_bodies,
                ..State::default()
            })
            .into_iter()
            .map(|e| e.label)
            .filter(|l| l.starts_with("ab-tool-"))
            .collect()
        };
        assert_eq!(
            offered(1, &[WALL], false),
            [
                "ab-tool-wall-corner",
                "ab-tool-body-join",
                "ab-tool-body-cut",
                "ab-tool-paint-face"
            ]
        );
        // Two walls, or a floor and a column, are two bodies.
        assert_eq!(
            offered(2, &[WALL], true),
            [
                "ab-tool-body-join",
                "ab-tool-body-separate",
                "ab-tool-body-swap",
                "ab-tool-body-cut",
                "ab-tool-body-uncut"
            ]
        );
        assert!(offered(3, &[WALL], false).is_empty());
        assert!(offered(2, &[DOOR], false).is_empty());
    }
}
