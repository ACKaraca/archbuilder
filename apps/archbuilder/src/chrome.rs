//! The command tabs of the ArchBuilder window: which commands the buttons start, how they are
//! grouped, the contextual selection tab, the quick access buttons, the icon set and the status
//! texts. Each button submits the identifier of a command (or a typed word of the command line)
//! as if the user typed it; the shell draws the tabs and the status bar.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use arc_app::application::TabId;
use arc_app::commands;
use arc_app::settings::SettingValue;
use arc_app::shell::{
    ButtonSize, CommandGroup, CommandTab, ContextProbe, StartItem, StatusChoice, StatusItem,
    StatusProbe, StatusToggle, ToolItem,
};
use arc_base::ObjectId;
use arc_base::error::Value;
use arc_ui::Intent;
use archbuilder_commands::coordinates::{COORDINATES_QUERY, COORDINATES_RECENTER, COORDINATES_SET};
use archbuilder_commands::datum::{GRID_CREATE, REFERENCE_PLANE_CREATE, WORK_PLANE_SET};
use archbuilder_commands::edit;
use archbuilder_commands::floor::{FLOOR_CREATE, FLOOR_EDIT_BOUNDARY};
use archbuilder_commands::insert::{
    DOOR_PLACE, INSERT_FLIP_FACING, INSERT_FLIP_HAND, WINDOW_PLACE,
};
use archbuilder_commands::modify::{MODIFY_COPY, MODIFY_MIRROR, MODIFY_MOVE, MODIFY_ROTATE};
use archbuilder_commands::roof::{WALL_ATTACH_TOP, WALL_DETACH_TOP};
use archbuilder_commands::room::{ROOM_PLACE, ROOM_PLACE_ALL};
use archbuilder_commands::stair::STAIR_CREATE;
use archbuilder_commands::structure::{STOREY_ADD, STOREY_ADD_BASEMENT, STOREY_DELETE};
use archbuilder_commands::wall::{OBJECT_DELETE, WALL_CREATE};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

/// The ids of the prompts of the angle tool (first and second wall) and of the arc tools.
pub(crate) fn wall_prompts() -> [&'static str; 3] {
    [
        Message {
            message_id: "ab-prompt-annotation-angle-first",
        },
        Message {
            message_id: "ab-prompt-annotation-angle-second",
        },
        Message {
            message_id: "ab-prompt-annotation-arc-wall",
        },
    ]
    .map(|m| m.message_id)
}

/// The id of the spot elevation tool's prompt, here so the catalog check sees it is used.
pub(crate) fn spot_prompt() -> &'static str {
    Message {
        message_id: "ab-prompt-annotation-spot",
    }
    .message_id
}

/// The id of the prompt of a chain, baseline or ordinate dimension with two anchors or more.
pub(crate) fn running_prompt() -> &'static str {
    Message {
        message_id: "ab-prompt-annotation-running",
    }
    .message_id
}

/// The words of the command line that the buttons of the application start besides registered
/// commands (see `habits::typed_word`).
pub const TYPED_WORDS: &[&str] = &[
    "stairframe",
    "roomsurvey",
    "floorheating",
    "photomatch",
    "vehicle",
    "elevatortraffic",
    "electric",
    "pressure",
    "firesafety",
    "publish",
    "results",
    "rebarcheck",
    "crane",
    "lightning",
    "landscape",
    "acoustics",
    "masonry",
    "performance",
    "comfort",
    "maintenance",
    "scanbuild",
    "designs",
    "ratios",
    "permit",
    "renumber",
    "typical",
    "programme",
    "tiling",
    "frame",
    "drainage",
    "firewater",
    "gas",
    "plantroom",
    "lowvoltage",
    "cables",
    "kitchen",
    "bilingual",
    "precast",
    "envelope",
    "seating",
    "lettering",
    "fireplace",
    "escapelights",
    "furnish",
    "bridges",
    "solar",
    "freeform",
    "lateral",
    "keys",
    "details",
    "ifcdata",
    "keynotes",
    "colors",
    "groundmap",
    "cladding",
    "glassroof",
    "layers",
    "macros",
    "graphs",
    "library",
    "copyclip",
    "paste",
    "pastestorey",
    "hide",
    "isolate",
    "unhide",
    "reveal",
    "createsimilar",
    "matchtype",
    "edittype",
    "editfamily",
    "warnings",
    "assistant",
    "trace",
    "materials",
    "visibility",
    "plan",
    "3d",
    "style wireframe",
    "style hidden_line",
    "style shaded",
    "style shaded_with_edges",
    "style consistent_colors",
    "view3d",
    "savecamera",
    "addcamera",
    "play",
    "picture",
    "sectionbox",
];

/// The most tabs whose selection is remembered.
const MAX_TABS: usize = 256;

/// How many objects each tab has selected and the name of its working storey, as the controller
/// of the tab last saw them (the probes of the shell get no selection).
#[allow(
    clippy::type_complexity,
    reason = "the shape is described above and used once"
)]
static SEEN: Mutex<BTreeMap<TabId, (usize, Option<Picked>, Option<String>)>> =
    Mutex::new(BTreeMap::new());

/// What the elements of a selection are, for the tab offered and the commands in the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    /// Walls only.
    Walls,
    /// Doors and windows only.
    Openings,
    /// Floors, ceilings, shafts and vertical openings only.
    Floors,
    /// Other elements, or more than one of the kinds above.
    Other,
}

/// Records what `tab` has selected, whether an element is in it, and which storey the tab works
/// on, for the contextual tab and the status text.
pub fn publish(tab: TabId, selected: usize, picked: Option<Picked>, storey: Option<String>) {
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if seen.len() >= MAX_TABS && !seen.contains_key(&tab) {
        seen.clear();
    }
    seen.insert(tab, (selected, picked, storey));
}

/// The number of objects `tab` has selected.
#[must_use]
pub fn selected(tab: TabId) -> usize {
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&tab)
        .map_or(0, |(n, ..)| *n)
}

/// Whether `tab` has an element selected: something the tools of the Selection tab work on, not
/// only a storey, a view or another record of the project's structure.
#[must_use]
pub fn element_selected(tab: TabId) -> bool {
    picked(tab).is_some()
}

/// What `tab` has selected, when an element is in it.
#[must_use]
pub fn picked(tab: TabId) -> Option<Picked> {
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&tab)
        .and_then(|(_, picked, _)| *picked)
}

/// The commands of a selection that the options strip offers, taken from the buttons of its tab:
/// each as the line a click submits, its label and its tooltip.
pub(crate) fn quick_commands(picked: Picked) -> Vec<(String, String, Option<String>)> {
    // Move to Delete keep their places whatever is selected.
    const QUICK: [&str; 11] = [
        MODIFY_MOVE,
        MODIFY_COPY,
        MODIFY_ROTATE,
        MODIFY_MIRROR,
        OBJECT_DELETE,
        WALL_ATTACH_TOP,
        WALL_DETACH_TOP,
        edit::WALL_SPLIT,
        INSERT_FLIP_HAND,
        INSERT_FLIP_FACING,
        FLOOR_EDIT_BOUNDARY,
    ];
    let tabs = selection_tabs(selection_tab());
    let Some(tab) = tabs.into_iter().find(|(of, _)| *of == picked) else {
        return Vec::new();
    };
    let items: Vec<ToolItem> = tab.1.groups.into_iter().flat_map(|g| g.items).collect();
    QUICK
        .into_iter()
        // Among mixed elements a command of one kind would refuse the others.
        .filter(|line| {
            picked != Picked::Other
                || [
                    MODIFY_MOVE,
                    MODIFY_COPY,
                    MODIFY_ROTATE,
                    MODIFY_MIRROR,
                    OBJECT_DELETE,
                ]
                .contains(line)
        })
        .filter_map(|wanted| {
            items.iter().find_map(|item| match item {
                ToolItem::IconButton {
                    label, hint, line, ..
                } if line == wanted => Some((line.clone(), label.clone(), hint.clone())),
                _ => None,
            })
        })
        .collect()
}

/// The tools of joins, cuts, corners and paint: each button submits what the typed word does.
fn bodies_group() -> CommandGroup {
    use archbuilder_commands::bodies::{
        BODY_CUT_COMMAND, BODY_JOIN_COMMAND, BODY_REMOVE_CUT, BODY_SEPARATE, BODY_SWAP_PRIORITY,
    };
    let button = |label: Message, hint: Message, line: &str, icon: &str| {
        icon_button(label, Some(hint), line, icon, ButtonSize::Small)
    };
    group(
        Message {
            message_id: "ab-group-bodies",
        },
        vec![
            button(
                Message {
                    message_id: "ab-tool-body-join",
                },
                Message {
                    message_id: "ab-tool-body-join-hint",
                },
                BODY_JOIN_COMMAND,
                "link",
            ),
            button(
                Message {
                    message_id: "ab-tool-body-separate",
                },
                Message {
                    message_id: "ab-tool-body-separate-hint",
                },
                BODY_SEPARATE,
                "group-separate",
            ),
            button(
                Message {
                    message_id: "ab-tool-body-swap",
                },
                Message {
                    message_id: "ab-tool-body-swap-hint",
                },
                BODY_SWAP_PRIORITY,
                "compare",
            ),
            button(
                Message {
                    message_id: "ab-tool-body-cut",
                },
                Message {
                    message_id: "ab-tool-body-cut-hint",
                },
                BODY_CUT_COMMAND,
                "opening-vertical",
            ),
            button(
                Message {
                    message_id: "ab-tool-body-uncut",
                },
                Message {
                    message_id: "ab-tool-body-uncut-hint",
                },
                BODY_REMOVE_CUT,
                "opening-wall",
            ),
            button(
                Message {
                    message_id: "ab-tool-wall-corner",
                },
                Message {
                    message_id: "ab-tool-wall-corner-hint",
                },
                archbuilder_commands::corner::WALL_CORNER,
                "dimension-angle",
            ),
            button(
                Message {
                    message_id: "ab-tool-paint-face",
                },
                Message {
                    message_id: "ab-tool-paint-face-hint",
                },
                archbuilder_commands::face::FACE_PAINT,
                "materials",
            ),
            button(
                Message {
                    message_id: "ab-tool-wall-band",
                },
                Message {
                    message_id: "ab-tool-wall-band-hint",
                },
                archbuilder_commands::wall_band::WALL_ADD_BAND,
                "wall-band",
            ),
        ],
    )
}

/// The contextual tabs, one for each kind of selection: the commands of `all` that work on it.
fn selection_tabs(all: CommandTab) -> [(Picked, CommandTab); 4] {
    use archbuilder_commands::bodies::{
        BODY_CUT_COMMAND, BODY_JOIN_COMMAND, BODY_REMOVE_CUT, BODY_SEPARATE, BODY_SWAP_PRIORITY,
    };
    use archbuilder_commands::corner::WALL_CORNER;
    use archbuilder_commands::face::FACE_PAINT;
    use archbuilder_commands::wall_band::WALL_ADD_BAND;

    let tab = |picked: Picked, label: Message, without: &[&str]| {
        let groups = all
            .groups
            .iter()
            .filter_map(|g| {
                let items: Vec<ToolItem> = g
                    .items
                    .iter()
                    .filter(|item| match item {
                        ToolItem::IconButton { line, .. } => !without.contains(&line.as_str()),
                        _ => true,
                    })
                    .cloned()
                    .collect();
                (!items.is_empty()).then(|| CommandGroup {
                    label: g.label.clone(),
                    items,
                })
            })
            .collect();
        (
            picked,
            CommandTab {
                label: label.message_id.to_owned(),
                groups,
                context: Some(ContextProbe(Arc::new(move |_, tab| {
                    self::picked(tab) == Some(picked)
                }))),
            },
        )
    };
    let walls = tab(
        Picked::Walls,
        Message {
            message_id: "ab-tab-walls",
        },
        &[
            "editfamily",
            INSERT_FLIP_HAND,
            INSERT_FLIP_FACING,
            FLOOR_EDIT_BOUNDARY,
        ],
    );
    let openings = tab(
        Picked::Openings,
        Message {
            message_id: "ab-tab-openings",
        },
        &[
            edit::WALL_SPLIT,
            edit::WALL_MERGE,
            edit::MODIFY_TRIM,
            edit::MODIFY_TRIM_TO,
            WALL_ATTACH_TOP,
            WALL_DETACH_TOP,
            FLOOR_EDIT_BOUNDARY,
            BODY_JOIN_COMMAND,
            BODY_SEPARATE,
            BODY_SWAP_PRIORITY,
            BODY_CUT_COMMAND,
            BODY_REMOVE_CUT,
            WALL_CORNER,
            FACE_PAINT,
            WALL_ADD_BAND,
        ],
    );
    let floors = tab(
        Picked::Floors,
        Message {
            message_id: "ab-tab-floors",
        },
        &[
            "editfamily",
            edit::WALL_SPLIT,
            edit::WALL_MERGE,
            INSERT_FLIP_HAND,
            INSERT_FLIP_FACING,
            WALL_ATTACH_TOP,
            WALL_DETACH_TOP,
            WALL_CORNER,
            FACE_PAINT,
            WALL_ADD_BAND,
        ],
    );
    let other = tab(
        Picked::Other,
        Message {
            message_id: "ab-tab-selection",
        },
        &[FLOOR_EDIT_BOUNDARY, WALL_CORNER, FACE_PAINT, WALL_ADD_BAND],
    );
    [walls, openings, floors, other]
}

/// An icon button with a label, an optional tooltip and the line it submits.
fn icon_button(
    label: Message,
    hint: Option<Message>,
    line: &str,
    icon: &str,
    size: ButtonSize,
) -> ToolItem {
    ToolItem::IconButton {
        label: label.message_id.to_owned(),
        hint: hint.map(|h| h.message_id.to_owned()),
        line: line.to_owned(),
        icon: icon.to_owned(),
        size,
    }
}

fn group(label: Message, items: Vec<ToolItem>) -> CommandGroup {
    CommandGroup {
        label: label.message_id.to_owned(),
        items,
    }
}

/// Copying between storeys and documents, on the Modify tab.
fn clipboard_group() -> CommandGroup {
    let button = |label: Message, hint: Option<Message>, word, icon| {
        icon_button(label, hint, word, icon, ButtonSize::Small)
    };
    group(
        Message {
            message_id: "ab-group-clipboard",
        },
        vec![
            button(
                Message {
                    message_id: "ab-menu-copy-clipboard",
                },
                Some(Message {
                    message_id: "ab-tool-copy-clipboard-hint",
                }),
                "copyclip",
                "clip-copy",
            ),
            button(
                Message {
                    message_id: "ab-menu-paste",
                },
                Some(Message {
                    message_id: "ab-tool-paste-hint",
                }),
                "paste",
                "clip-paste",
            ),
            button(
                Message {
                    message_id: "ab-menu-paste-storey",
                },
                Some(Message {
                    message_id: "ab-tool-paste-storey-hint",
                }),
                "pastestorey",
                "clip-storey",
            ),
        ],
    )
}

/// The Services tab: ducts, pipes, trays, conduits and their systems.
#[allow(clippy::too_many_lines, reason = "one entry per button")]
fn services_tab() -> CommandTab {
    CommandTab {
        label: Message {
            message_id: "ab-tab-services",
        }
        .message_id
        .to_owned(),
        groups: vec![
            group(
                Message {
                    message_id: "ab-group-runs",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-duct",
                        },
                        Some(Message {
                            message_id: "ab-tool-duct-hint",
                        }),
                        archbuilder_commands::run::DUCT_CREATE,
                        "duct",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-pipe",
                        },
                        Some(Message {
                            message_id: "ab-tool-pipe-hint",
                        }),
                        archbuilder_commands::run::PIPE_CREATE,
                        "pipe",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-tray",
                        },
                        Some(Message {
                            message_id: "ab-tool-tray-hint",
                        }),
                        archbuilder_commands::run::TRAY_CREATE,
                        "tray",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-conduit",
                        },
                        Some(Message {
                            message_id: "ab-tool-conduit-hint",
                        }),
                        archbuilder_commands::run::CONDUIT_CREATE,
                        "conduit",
                        ButtonSize::Large,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-systems",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-system",
                        },
                        Some(Message {
                            message_id: "ab-tool-system-hint",
                        }),
                        archbuilder_commands::run::SYSTEM_CREATE,
                        "system",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-system-assign",
                        },
                        Some(Message {
                            message_id: "ab-tool-system-assign-hint",
                        }),
                        archbuilder_commands::run::SYSTEM_ASSIGN,
                        "system-assign",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-system-size",
                        },
                        Some(Message {
                            message_id: "ab-tool-system-size-hint",
                        }),
                        archbuilder_commands::sizing::SYSTEM_SIZE,
                        "system-size",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-vehicle",
                        },
                        Some(Message {
                            message_id: "ab-tool-vehicle-hint",
                        }),
                        "vehicle",
                        "vehicle-way",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-elevator-traffic",
                        },
                        Some(Message {
                            message_id: "ab-tool-elevator-traffic-hint",
                        }),
                        "elevatortraffic",
                        "elevator-traffic",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-acoustics",
                        },
                        Some(Message {
                            message_id: "ab-tool-acoustics-hint",
                        }),
                        "acoustics",
                        "room-acoustics",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-floor-heating",
                        },
                        Some(Message {
                            message_id: "ab-tool-floor-heating-hint",
                        }),
                        "floorheating",
                        "floor-heating",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-drainage",
                        },
                        Some(Message {
                            message_id: "ab-tool-drainage-hint",
                        }),
                        "drainage",
                        "drainage",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-fire-water",
                        },
                        Some(Message {
                            message_id: "ab-tool-fire-water-hint",
                        }),
                        "firewater",
                        "fire-water",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-escape-lights",
                        },
                        Some(Message {
                            message_id: "ab-tool-escape-lights-hint",
                        }),
                        "escapelights",
                        "escape-lighting",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-gas",
                        },
                        Some(Message {
                            message_id: "ab-tool-gas-hint",
                        }),
                        "gas",
                        "gas",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-plant-room",
                        },
                        Some(Message {
                            message_id: "ab-tool-plant-room-hint",
                        }),
                        "plantroom",
                        "plant-room",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-low-voltage",
                        },
                        Some(Message {
                            message_id: "ab-tool-low-voltage-hint",
                        }),
                        "lowvoltage",
                        "low-voltage",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-pressure",
                        },
                        Some(Message {
                            message_id: "ab-tool-pressure-hint",
                        }),
                        "pressure",
                        "system-pressure",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-loads",
                        },
                        Some(Message {
                            message_id: "ab-tool-loads-hint",
                        }),
                        archbuilder_commands::loads::SPACE_LOADS,
                        "system-loads",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-envelope",
                        },
                        Some(Message {
                            message_id: "ab-tool-envelope-hint",
                        }),
                        "envelope",
                        "envelope",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-bridges",
                        },
                        Some(Message {
                            message_id: "ab-tool-bridges-hint",
                        }),
                        "bridges",
                        "bridges",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-solar",
                        },
                        Some(Message {
                            message_id: "ab-tool-solar-hint",
                        }),
                        "solar",
                        "solar",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-performance",
                        },
                        Some(Message {
                            message_id: "ab-tool-performance-hint",
                        }),
                        "performance",
                        "performance",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-comfort",
                        },
                        Some(Message {
                            message_id: "ab-tool-comfort-hint",
                        }),
                        "comfort",
                        "comfort",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-maintenance",
                        },
                        Some(Message {
                            message_id: "ab-tool-maintenance-hint",
                        }),
                        "maintenance",
                        "maintenance",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-run-openings",
                        },
                        Some(Message {
                            message_id: "ab-tool-run-openings-hint",
                        }),
                        archbuilder_commands::run::RUN_OPENINGS,
                        "run-opening",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-system-check",
                        },
                        Some(Message {
                            message_id: "ab-tool-system-check-hint",
                        }),
                        archbuilder_commands::run::SYSTEM_CHECK,
                        "system-check",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-run-draw-parts",
                        },
                        Some(Message {
                            message_id: "ab-tool-run-draw-parts-hint",
                        }),
                        archbuilder_commands::run_drawings::RUN_DRAW_PARTS,
                        "run-parts",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-run-draw-risers",
                        },
                        Some(Message {
                            message_id: "ab-tool-run-draw-risers-hint",
                        }),
                        archbuilder_commands::run_drawings::RUN_DRAW_RISERS,
                        "circuit",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-run-draw-isometric",
                        },
                        Some(Message {
                            message_id: "ab-tool-run-draw-isometric-hint",
                        }),
                        archbuilder_commands::run_drawings::RUN_DRAW_ISOMETRIC,
                        "isometric",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-share-hangers",
                        },
                        Some(Message {
                            message_id: "ab-tool-share-hangers-hint",
                        }),
                        archbuilder_commands::run::SHARE_HANGERS,
                        "hanger-share",
                        ButtonSize::Small,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-circuits",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-circuit",
                        },
                        Some(Message {
                            message_id: "ab-tool-circuit-hint",
                        }),
                        archbuilder_commands::circuit::CIRCUIT_CREATE,
                        "circuit",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-lightning",
                        },
                        Some(Message {
                            message_id: "ab-tool-lightning-hint",
                        }),
                        "lightning",
                        "lightning",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-electric",
                        },
                        Some(Message {
                            message_id: "ab-tool-electric-hint",
                        }),
                        "electric",
                        "electric",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-cables",
                        },
                        Some(Message {
                            message_id: "ab-tool-cables-hint",
                        }),
                        "cables",
                        "cable-tray",
                        ButtonSize::Large,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-equipment",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-services-place",
                        },
                        Some(Message {
                            message_id: "ab-tool-services-place-hint",
                        }),
                        archbuilder_commands::family_project::COMPONENT_PLACE,
                        "accessory",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-services-families",
                        },
                        Some(Message {
                            message_id: "ab-tool-services-families-hint",
                        }),
                        archbuilder_commands::family_project::FAMILY_LOAD_SERVICES,
                        "component",
                        ButtonSize::Large,
                    ),
                ],
            ),
        ],
        context: None,
    }
}

/// The command tabs: Architecture, Modify, View, Manage and Exchange, and the Selection tab that
/// shows while the active document has a selection.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one entry per button")]
pub fn command_tabs() -> Vec<CommandTab> {
    let mut tabs = vec![
        CommandTab {
            label: Message {
                message_id: "ab-tab-architecture",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-assist",
                    },
                    vec![icon_button(
                        Message {
                            message_id: "ab-panel-assist",
                        },
                        Some(Message {
                            message_id: "ab-tool-assist-hint",
                        }),
                        "assistant",
                        "assist",
                        ButtonSize::Large,
                    )],
                ),
                group(
                    Message {
                        message_id: "ab-group-build",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-wall",
                            },
                            Some(Message {
                                message_id: "ab-tool-wall-hint",
                            }),
                            WALL_CREATE,
                            "wall",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-curtain-wall",
                            },
                            Some(Message {
                                message_id: "ab-tool-curtain-wall-hint",
                            }),
                            archbuilder_commands::curtain::CURTAIN_WALL,
                            "curtain-wall",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-cladding",
                            },
                            Some(Message {
                                message_id: "ab-tool-cladding-hint",
                            }),
                            "cladding",
                            "cladding",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-door",
                            },
                            Some(Message {
                                message_id: "ab-tool-door-hint",
                            }),
                            DOOR_PLACE,
                            "door",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-window",
                            },
                            Some(Message {
                                message_id: "ab-tool-window-hint",
                            }),
                            WINDOW_PLACE,
                            "window",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-floors-roofs",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-floor",
                            },
                            Some(Message {
                                message_id: "ab-tool-floor-hint",
                            }),
                            FLOOR_CREATE,
                            "floor",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-roof",
                            },
                            Some(Message {
                                message_id: "ab-tool-roof-hint",
                            }),
                            archbuilder_commands::roof::ROOF_CREATE,
                            "roof",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-ceiling",
                            },
                            Some(Message {
                                message_id: "ab-tool-ceiling-hint",
                            }),
                            archbuilder_commands::ceiling::CEILING_CREATE,
                            "ceiling",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-floor-slope",
                            },
                            Some(Message {
                                message_id: "ab-tool-floor-slope-hint",
                            }),
                            archbuilder_commands::floor_slope::FLOOR_SET_SLOPE,
                            "floor-slope",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-floor-edge",
                            },
                            Some(Message {
                                message_id: "ab-tool-floor-edge-hint",
                            }),
                            archbuilder_commands::floor_edge::FLOOR_EDGE_CREATE,
                            "floor-edge",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-roof-extrusion",
                            },
                            Some(Message {
                                message_id: "ab-tool-roof-extrusion-hint",
                            }),
                            archbuilder_commands::roof_extrusion::ROOF_EXTRUSION_CREATE,
                            "roof-extrusion",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-vault",
                            },
                            Some(Message {
                                message_id: "ab-tool-vault-hint",
                            }),
                            archbuilder_commands::vault::VAULT_CREATE,
                            "vault",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-dome",
                            },
                            Some(Message {
                                message_id: "ab-tool-dome-hint",
                            }),
                            archbuilder_commands::vault::DOME_CREATE,
                            "dome",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-glass-roof",
                            },
                            Some(Message {
                                message_id: "ab-tool-glass-roof-hint",
                            }),
                            "glassroof",
                            "glass-roof",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-dormer",
                            },
                            Some(Message {
                                message_id: "ab-tool-dormer-hint",
                            }),
                            archbuilder_commands::roof_parts::DORMER_CREATE,
                            "dormer",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-skylight",
                            },
                            Some(Message {
                                message_id: "ab-tool-skylight-hint",
                            }),
                            archbuilder_commands::roof_parts::SKYLIGHT_CREATE,
                            "skylight",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-roof-edge",
                            },
                            Some(Message {
                                message_id: "ab-tool-roof-edge-hint",
                            }),
                            archbuilder_commands::roof_parts::ROOF_EDGE_CREATE,
                            "roof-edge",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-circulation",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-stair",
                            },
                            Some(Message {
                                message_id: "ab-tool-stair-hint",
                            }),
                            STAIR_CREATE,
                            "stair",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-railing",
                            },
                            Some(Message {
                                message_id: "ab-tool-railing-hint",
                            }),
                            archbuilder_commands::circulation::RAILING_CREATE,
                            "railing",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-ramp",
                            },
                            Some(Message {
                                message_id: "ab-tool-ramp-hint",
                            }),
                            archbuilder_commands::circulation::RAMP_CREATE,
                            "ramp",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-elevator",
                            },
                            Some(Message {
                                message_id: "ab-tool-elevator-hint",
                            }),
                            archbuilder_commands::elevator::ELEVATOR_CREATE,
                            "elevator",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-escalator",
                            },
                            Some(Message {
                                message_id: "ab-tool-escalator-hint",
                            }),
                            archbuilder_commands::elevator::ESCALATOR_CREATE,
                            "escalator",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-moving-walk",
                            },
                            Some(Message {
                                message_id: "ab-tool-moving-walk-hint",
                            }),
                            archbuilder_commands::elevator::MOVING_WALK_CREATE,
                            "moving-walk",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-stair-sketch",
                            },
                            Some(Message {
                                message_id: "ab-tool-stair-sketch-hint",
                            }),
                            archbuilder_commands::stair::STAIR_CREATE_SKETCH,
                            "stair-sketch",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-rooms",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-room",
                            },
                            Some(Message {
                                message_id: "ab-tool-room-hint",
                            }),
                            ROOM_PLACE,
                            "room",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-room-all",
                            },
                            Some(Message {
                                message_id: "ab-tool-room-all-hint",
                            }),
                            ROOM_PLACE_ALL,
                            "room-all",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mass",
                            },
                            Some(Message {
                                message_id: "ab-tool-mass-hint",
                            }),
                            archbuilder_commands::mass::MASS_CREATE,
                            "mass",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mass-push",
                            },
                            Some(Message {
                                message_id: "ab-tool-mass-push-hint",
                            }),
                            archbuilder_commands::mass::MASS_PUSH,
                            "mass-push",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mass-free",
                            },
                            Some(Message {
                                message_id: "ab-tool-mass-free-hint",
                            }),
                            "freeform",
                            "mass-free",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mass-wall",
                            },
                            Some(Message {
                                message_id: "ab-tool-mass-wall-hint",
                            }),
                            archbuilder_commands::mass::MASS_WALL,
                            "mass-wall",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mass-curtain",
                            },
                            Some(Message {
                                message_id: "ab-tool-mass-curtain-hint",
                            }),
                            archbuilder_commands::mass::MASS_CURTAIN,
                            "mass-curtain",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mass-build",
                            },
                            Some(Message {
                                message_id: "ab-tool-mass-build-hint",
                            }),
                            archbuilder_commands::mass::MASS_BUILD,
                            "mass-build",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-designs",
                            },
                            Some(Message {
                                message_id: "ab-tool-designs-hint",
                            }),
                            "designs",
                            "designs",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-separation",
                            },
                            Some(Message {
                                message_id: "ab-tool-separation-hint",
                            }),
                            archbuilder_commands::spaces::SEPARATION_CREATE,
                            "separation",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-area",
                            },
                            Some(Message {
                                message_id: "ab-tool-area-hint",
                            }),
                            archbuilder_commands::spaces::AREA_CREATE,
                            "area",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-area-plan",
                            },
                            Some(Message {
                                message_id: "ab-tool-area-plan-hint",
                            }),
                            archbuilder_commands::spaces::VIEW_CREATE_AREA_PLAN,
                            "area-plan",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-tiling",
                            },
                            Some(Message {
                                message_id: "ab-tool-tiling-hint",
                            }),
                            "tiling",
                            "tiling",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-ratios",
                            },
                            Some(Message {
                                message_id: "ab-tool-ratios-hint",
                            }),
                            "ratios",
                            "ratios",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-programme",
                            },
                            Some(Message {
                                message_id: "ab-tool-programme-hint",
                            }),
                            "programme",
                            "programme",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-renumber",
                            },
                            Some(Message {
                                message_id: "ab-tool-renumber-hint",
                            }),
                            "renumber",
                            "renumber",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-site",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-terrain",
                            },
                            Some(Message {
                                message_id: "ab-tool-terrain-hint",
                            }),
                            archbuilder_commands::site::TERRAIN_CREATE,
                            "terrain",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-pad",
                            },
                            Some(Message {
                                message_id: "ab-tool-pad-hint",
                            }),
                            archbuilder_commands::site::PAD_CREATE,
                            "pad",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-property-line",
                            },
                            Some(Message {
                                message_id: "ab-tool-property-line-hint",
                            }),
                            archbuilder_commands::site::PROPERTY_LINE_CREATE,
                            "property-line",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-site-region",
                            },
                            Some(Message {
                                message_id: "ab-tool-site-region-hint",
                            }),
                            archbuilder_commands::site::REGION_CREATE,
                            "site-region",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-parking",
                            },
                            Some(Message {
                                message_id: "ab-tool-parking-hint",
                            }),
                            archbuilder_commands::site::PARKING_CREATE,
                            "parking",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-road",
                            },
                            Some(Message {
                                message_id: "ab-tool-road-hint",
                            }),
                            archbuilder_commands::earth::ROAD_CREATE,
                            "road",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-road-level",
                            },
                            Some(Message {
                                message_id: "ab-tool-road-level-hint",
                            }),
                            archbuilder_commands::road_levels::ROAD_LEVEL,
                            "road-level",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-road-heights",
                            },
                            Some(Message {
                                message_id: "ab-tool-road-heights-hint",
                            }),
                            archbuilder_commands::road_levels::ROAD_MARK_HEIGHTS,
                            "road-heights",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-site-works",
                            },
                            Some(Message {
                                message_id: "ab-tool-site-works-hint",
                            }),
                            "crane",
                            "tower-crane",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-landscape",
                            },
                            Some(Message {
                                message_id: "ab-tool-landscape-hint",
                            }),
                            "landscape",
                            "landscape",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-plant",
                            },
                            Some(Message {
                                message_id: "ab-tool-plant-hint",
                            }),
                            archbuilder_commands::planting::PLANT,
                            "plant",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-excavate",
                            },
                            Some(Message {
                                message_id: "ab-tool-excavate-hint",
                            }),
                            archbuilder_commands::earth::EXCAVATE,
                            "excavate",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-shore",
                            },
                            Some(Message {
                                message_id: "ab-tool-shore-hint",
                            }),
                            archbuilder_commands::shoring::SHORE,
                            "shore",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-ground-map",
                            },
                            Some(Message {
                                message_id: "ab-tool-ground-map-hint",
                            }),
                            "groundmap",
                            "ground-map",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-terrain-file",
                            },
                            Some(Message {
                                message_id: "ab-tool-terrain-file-hint",
                            }),
                            archbuilder_commands::site::TERRAIN_IMPORT_POINTS,
                            "terrain-file",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-setout",
                            },
                            Some(Message {
                                message_id: "ab-tool-setout-hint",
                            }),
                            archbuilder_commands::setout::EXPORT_SETOUT,
                            "setout",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-terrain-scan",
                            },
                            Some(Message {
                                message_id: "ab-tool-terrain-scan-hint",
                            }),
                            archbuilder_io::scan_terrain::FROM_SCAN,
                            "terrain-scan",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-scan-build",
                            },
                            Some(Message {
                                message_id: "ab-tool-scan-build-hint",
                            }),
                            "scanbuild",
                            "scan-build",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-room-survey",
                            },
                            Some(Message {
                                message_id: "ab-tool-room-survey-hint",
                            }),
                            "roomsurvey",
                            "room-survey",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-datum",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-grid",
                            },
                            Some(Message {
                                message_id: "ab-tool-grid-hint",
                            }),
                            GRID_CREATE,
                            "grid",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-reference-plane",
                            },
                            Some(Message {
                                message_id: "ab-tool-reference-plane-hint",
                            }),
                            REFERENCE_PLANE_CREATE,
                            "reference-plane",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-work-plane",
                            },
                            Some(Message {
                                message_id: "ab-tool-work-plane-hint",
                            }),
                            WORK_PLANE_SET,
                            "work-plane",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-components",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-component",
                            },
                            Some(Message {
                                message_id: "ab-tool-component-hint",
                            }),
                            archbuilder_commands::family_project::COMPONENT_PLACE,
                            "component",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-kitchen",
                            },
                            Some(Message {
                                message_id: "ab-tool-kitchen-hint",
                            }),
                            "kitchen",
                            "kitchen",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-furnish",
                            },
                            Some(Message {
                                message_id: "ab-tool-furnish-hint",
                            }),
                            "furnish",
                            "furnish",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-seating",
                            },
                            Some(Message {
                                message_id: "ab-tool-seating-hint",
                            }),
                            "seating",
                            "seating",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-lettering",
                            },
                            Some(Message {
                                message_id: "ab-tool-lettering-hint",
                            }),
                            "lettering",
                            "lettering",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-hearth",
                            },
                            Some(Message {
                                message_id: "ab-tool-hearth-hint",
                            }),
                            "fireplace",
                            "hearth",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-body-draw",
                            },
                            Some(Message {
                                message_id: "ab-tool-body-draw-hint",
                            }),
                            archbuilder_commands::in_place::FAMILY_DRAW,
                            "body-draw",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-body-turn",
                            },
                            Some(Message {
                                message_id: "ab-tool-body-turn-hint",
                            }),
                            archbuilder_commands::in_place::FAMILY_TURN,
                            "body-turn",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-body-sweep",
                            },
                            Some(Message {
                                message_id: "ab-tool-body-sweep-hint",
                            }),
                            archbuilder_commands::in_place::FAMILY_SWEEP,
                            "body-sweep",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-span",
                            },
                            Some(Message {
                                message_id: "ab-tool-span-hint",
                            }),
                            archbuilder_commands::in_place::COMPONENT_SPAN,
                            "span",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-body-add",
                            },
                            Some(Message {
                                message_id: "ab-tool-body-add-hint",
                            }),
                            archbuilder_commands::in_place::FAMILY_DRAW_ADD,
                            "body-add",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-body-hole",
                            },
                            Some(Message {
                                message_id: "ab-tool-body-hole-hint",
                            }),
                            archbuilder_commands::in_place::FAMILY_DRAW_CUT,
                            "body-cut",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-openings",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-opening",
                            },
                            Some(Message {
                                message_id: "ab-tool-opening-hint",
                            }),
                            archbuilder_commands::insert::OPENING_PLACE,
                            "opening-wall",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-shaft",
                            },
                            Some(Message {
                                message_id: "ab-tool-shaft-hint",
                            }),
                            archbuilder_commands::opening::SHAFT_CREATE,
                            "opening-shaft",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-cut",
                            },
                            Some(Message {
                                message_id: "ab-tool-cut-hint",
                            }),
                            archbuilder_commands::opening::VERTICAL_OPENING_CREATE,
                            "opening-vertical",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-dormer-opening",
                            },
                            Some(Message {
                                message_id: "ab-tool-dormer-opening-hint",
                            }),
                            archbuilder_commands::opening::DORMER_OPENING_CREATE,
                            "opening-dormer",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-rehost",
                            },
                            Some(Message {
                                message_id: "ab-tool-rehost-hint",
                            }),
                            archbuilder_commands::insert::INSERT_REHOST,
                            "opening-rehost",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-type",
                    },
                    vec![crate::tool_type::toolbar_item()],
                ),
            ],
            context: None,
        },
        services_tab(),
        CommandTab {
            label: Message {
                message_id: "ab-tab-structure",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-columns",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-column",
                            },
                            Some(Message {
                                message_id: "ab-tool-column-hint",
                            }),
                            archbuilder_commands::structural::COLUMN_CREATE,
                            "column",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-columns-grids",
                            },
                            Some(Message {
                                message_id: "ab-tool-columns-grids-hint",
                            }),
                            archbuilder_commands::structural::COLUMN_AT_GRIDS,
                            "column-grid",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-column-top",
                            },
                            Some(Message {
                                message_id: "ab-tool-column-top-hint",
                            }),
                            archbuilder_commands::structural::COLUMN_ATTACH_TOP,
                            "column-top",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-column-lean",
                            },
                            Some(Message {
                                message_id: "ab-tool-column-lean-hint",
                            }),
                            archbuilder_commands::member_shape::COLUMN_LEAN,
                            "column-lean",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-column-capital",
                            },
                            Some(Message {
                                message_id: "ab-tool-column-capital-hint",
                            }),
                            archbuilder_commands::concrete::COLUMN_CAPITAL,
                            "column-capital",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-framing",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-beam",
                            },
                            Some(Message {
                                message_id: "ab-tool-beam-hint",
                            }),
                            archbuilder_commands::structural::BEAM_CREATE,
                            "beam",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-beams-grids",
                            },
                            Some(Message {
                                message_id: "ab-tool-beams-grids-hint",
                            }),
                            archbuilder_commands::structural::BEAM_ON_GRIDS,
                            "beam-grid",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-brace",
                            },
                            Some(Message {
                                message_id: "ab-tool-brace-hint",
                            }),
                            archbuilder_commands::structural::BRACE_CREATE,
                            "brace",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-beam-bend",
                            },
                            Some(Message {
                                message_id: "ab-tool-beam-bend-hint",
                            }),
                            archbuilder_commands::member_shape::BEAM_BEND,
                            "beam-bend",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-beam-crank",
                            },
                            Some(Message {
                                message_id: "ab-tool-beam-crank-hint",
                            }),
                            archbuilder_commands::member_shape::BEAM_CRANK,
                            "beam-crank",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-beam-hole",
                            },
                            Some(Message {
                                message_id: "ab-tool-beam-hole-hint",
                            }),
                            archbuilder_commands::concrete::BEAM_HOLE,
                            "beam-hole",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-lintel",
                            },
                            Some(Message {
                                message_id: "ab-tool-lintel-hint",
                            }),
                            archbuilder_commands::concrete::LINTEL_CREATE,
                            "lintel",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-beam-system",
                            },
                            Some(Message {
                                message_id: "ab-tool-beam-system-hint",
                            }),
                            archbuilder_commands::framing::BEAM_SYSTEM_CREATE,
                            "beam-system",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-frame",
                            },
                            Some(Message {
                                message_id: "ab-tool-frame-hint",
                            }),
                            "frame",
                            "frame",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-floor-ribs",
                            },
                            Some(Message {
                                message_id: "ab-tool-floor-ribs-hint",
                            }),
                            archbuilder_commands::concrete::FLOOR_RIBS,
                            "floor-ribs",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-truss",
                            },
                            Some(Message {
                                message_id: "ab-tool-truss-hint",
                            }),
                            archbuilder_commands::framing::TRUSS_CREATE,
                            "truss",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-foundations",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-footing",
                            },
                            Some(Message {
                                message_id: "ab-tool-footing-hint",
                            }),
                            archbuilder_commands::foundation::FOOTING_CREATE,
                            "footing",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-footing-columns",
                            },
                            Some(Message {
                                message_id: "ab-tool-footing-columns-hint",
                            }),
                            archbuilder_commands::foundation::FOOTING_UNDER_COLUMNS,
                            "footing",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-retaining-wall",
                            },
                            Some(Message {
                                message_id: "ab-tool-retaining-wall-hint",
                            }),
                            archbuilder_commands::concrete::RETAINING_WALL_CREATE,
                            "retaining-wall",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-footing-strip",
                            },
                            Some(Message {
                                message_id: "ab-tool-footing-strip-hint",
                            }),
                            archbuilder_commands::foundation::FOOTING_STRIP,
                            "footing-strip",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-footing-walls",
                            },
                            Some(Message {
                                message_id: "ab-tool-footing-walls-hint",
                            }),
                            archbuilder_commands::foundation::FOOTING_UNDER_WALLS,
                            "footing-strip",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-raft",
                            },
                            Some(Message {
                                message_id: "ab-tool-raft-hint",
                            }),
                            archbuilder_commands::foundation::RAFT_CREATE,
                            "raft",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-pile",
                            },
                            Some(Message {
                                message_id: "ab-tool-pile-hint",
                            }),
                            archbuilder_commands::foundation::PILE_CREATE,
                            "pile",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-pile-cap",
                            },
                            Some(Message {
                                message_id: "ab-tool-pile-cap-hint",
                            }),
                            archbuilder_commands::foundation::PILE_CAP_CREATE,
                            "pile-cap",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-reinforcement",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-rebar-cage",
                            },
                            Some(Message {
                                message_id: "ab-tool-rebar-cage-hint",
                            }),
                            archbuilder_commands::rebar::REBAR_CAGE,
                            "rebar-cage",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-rebar-area",
                            },
                            Some(Message {
                                message_id: "ab-tool-rebar-area-hint",
                            }),
                            archbuilder_commands::rebar::REBAR_AREA,
                            "rebar-area",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-bvbs",
                            },
                            Some(Message {
                                message_id: "ab-tool-bvbs-hint",
                            }),
                            archbuilder_commands::bvbs::EXPORT_BVBS,
                            "bending",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-precast",
                            },
                            Some(Message {
                                message_id: "ab-tool-precast-hint",
                            }),
                            "precast",
                            "precast",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-stair-build",
                            },
                            Some(Message {
                                message_id: "ab-tool-stair-build-hint",
                            }),
                            "stairframe",
                            "stair-build",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-analysis",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-analytical-check",
                            },
                            Some(Message {
                                message_id: "ab-tool-analytical-check-hint",
                            }),
                            archbuilder_commands::analytical::ANALYTICAL_CHECK,
                            "analytical",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-analytical-solve",
                            },
                            Some(Message {
                                message_id: "ab-tool-analytical-solve-hint",
                            }),
                            archbuilder_commands::analytical::ANALYTICAL_SOLVE,
                            "analytical-solve",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-results",
                            },
                            Some(Message {
                                message_id: "ab-tool-results-hint",
                            }),
                            "results",
                            "results",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-lateral",
                            },
                            Some(Message {
                                message_id: "ab-tool-lateral-hint",
                            }),
                            "lateral",
                            "lateral",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-rebar-check",
                            },
                            Some(Message {
                                message_id: "ab-tool-rebar-check-hint",
                            }),
                            "rebarcheck",
                            "rebar-check",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-masonry",
                            },
                            Some(Message {
                                message_id: "ab-tool-masonry-hint",
                            }),
                            "masonry",
                            "masonry",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-connections",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-base-plate",
                            },
                            Some(Message {
                                message_id: "ab-tool-base-plate-hint",
                            }),
                            archbuilder_commands::connection::BASE_PLATE,
                            "base-plate",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-end-plate",
                            },
                            Some(Message {
                                message_id: "ab-tool-end-plate-hint",
                            }),
                            archbuilder_commands::connection::END_PLATE,
                            "end-plate",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-fin-plate",
                            },
                            Some(Message {
                                message_id: "ab-tool-fin-plate-hint",
                            }),
                            archbuilder_commands::connection::FIN_PLATE,
                            "fin-plate",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-angle-cleat",
                            },
                            Some(Message {
                                message_id: "ab-tool-angle-cleat-hint",
                            }),
                            archbuilder_commands::connection::ANGLE_CLEAT,
                            "angle-cleat",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-haunch",
                            },
                            Some(Message {
                                message_id: "ab-tool-haunch-hint",
                            }),
                            archbuilder_commands::connection::HAUNCH,
                            "haunch",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-splice",
                            },
                            Some(Message {
                                message_id: "ab-tool-splice-hint",
                            }),
                            archbuilder_commands::connection::SPLICE,
                            "splice",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-gusset",
                            },
                            Some(Message {
                                message_id: "ab-tool-gusset-hint",
                            }),
                            archbuilder_commands::connection::GUSSET,
                            "gusset",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-stiffener",
                            },
                            Some(Message {
                                message_id: "ab-tool-stiffener-hint",
                            }),
                            archbuilder_commands::connection::STIFFENER,
                            "stiffener",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-steel",
                            },
                            Some(Message {
                                message_id: "ab-tool-steel-hint",
                            }),
                            archbuilder_io::steel_file::EXPORT_STEEL,
                            "steel-shop",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-cap-plate",
                            },
                            Some(Message {
                                message_id: "ab-tool-cap-plate-hint",
                            }),
                            archbuilder_commands::connection::CAP_PLATE,
                            "cap-plate",
                            ButtonSize::Small,
                        ),
                    ],
                ),
            ],
            context: None,
        },
        CommandTab {
            label: Message {
                message_id: "ab-tab-modify",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-transform",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-move",
                            },
                            Some(Message {
                                message_id: "ab-tool-move-hint",
                            }),
                            MODIFY_MOVE,
                            "move",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-copy",
                            },
                            Some(Message {
                                message_id: "ab-tool-copy-hint",
                            }),
                            MODIFY_COPY,
                            "copy",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-rotate",
                            },
                            Some(Message {
                                message_id: "ab-tool-rotate-hint",
                            }),
                            MODIFY_ROTATE,
                            "rotate",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-mirror",
                            },
                            Some(Message {
                                message_id: "ab-tool-mirror-hint",
                            }),
                            MODIFY_MIRROR,
                            "mirror",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                clipboard_group(),
                group(
                    Message {
                        message_id: "ab-group-edit",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-align",
                            },
                            Some(Message {
                                message_id: "ab-tool-align-hint",
                            }),
                            edit::MODIFY_ALIGN,
                            "align",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-offset",
                            },
                            Some(Message {
                                message_id: "ab-tool-offset-hint",
                            }),
                            edit::MODIFY_OFFSET,
                            "offset",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-trim",
                            },
                            Some(Message {
                                message_id: "ab-tool-trim-hint",
                            }),
                            edit::MODIFY_TRIM,
                            "trim",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-trim-to",
                            },
                            Some(Message {
                                message_id: "ab-tool-trim-to-hint",
                            }),
                            edit::MODIFY_TRIM_TO,
                            "trim-boundary",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-split",
                            },
                            Some(Message {
                                message_id: "ab-tool-split-hint",
                            }),
                            edit::WALL_SPLIT,
                            "split",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-split-layers",
                            },
                            Some(Message {
                                message_id: "ab-tool-split-layers-hint",
                            }),
                            archbuilder_commands::split_layers::SPLIT_LAYERS,
                            "split-layers",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-merge",
                            },
                            Some(Message {
                                message_id: "ab-tool-merge-hint",
                            }),
                            edit::WALL_MERGE,
                            "merge",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-array",
                            },
                            Some(Message {
                                message_id: "ab-tool-array-hint",
                            }),
                            edit::MODIFY_ARRAY,
                            "array",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-array-radial",
                            },
                            Some(Message {
                                message_id: "ab-tool-array-radial-hint",
                            }),
                            edit::MODIFY_ARRAY_RADIAL,
                            "array-radial",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                bodies_group(),
                group(
                    Message {
                        message_id: "ab-group-element",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-pin",
                            },
                            Some(Message {
                                message_id: "ab-tool-pin-hint",
                            }),
                            edit::ELEMENT_PIN,
                            "pin",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-unpin",
                            },
                            Some(Message {
                                message_id: "ab-tool-unpin-hint",
                            }),
                            edit::ELEMENT_UNPIN,
                            "unpin",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-delete",
                            },
                            None,
                            OBJECT_DELETE,
                            "delete",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-types",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-menu-match-type",
                            },
                            None,
                            "matchtype",
                            "match-type",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-create-similar",
                            },
                            None,
                            "createsimilar",
                            "create-similar",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-edit-type",
                            },
                            None,
                            "edittype",
                            "types",
                            ButtonSize::Small,
                        ),
                    ],
                ),
            ],
            context: None,
        },
        CommandTab {
            label: Message {
                message_id: "ab-tab-view",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-navigate",
                    },
                    vec![
                        ToolItem::ZoomExtentsIcon {
                            label: Message {
                                message_id: "ab-tool-zoom-extents",
                            }
                            .message_id
                            .to_owned(),
                            hint: None,
                            icon: "zoom-extents".to_owned(),
                            size: ButtonSize::Small,
                        },
                        icon_button(
                            Message {
                                message_id: "ab-tool-plan",
                            },
                            Some(Message {
                                message_id: "ab-tool-plan-hint",
                            }),
                            "plan",
                            "plan-view",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-view-3d",
                            },
                            Some(Message {
                                message_id: "ab-tool-view-3d-hint",
                            }),
                            "3d",
                            "view-3d",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-measure",
                            },
                            Some(Message {
                                message_id: "ab-tool-measure-hint",
                            }),
                            archbuilder_commands::measure::MEASURE,
                            "measure",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-graphics",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-shadows",
                            },
                            Some(Message {
                                message_id: "ab-tool-shadows-hint",
                            }),
                            archbuilder_commands::sun::VIEW_SUN,
                            "shadows",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-sun-study",
                            },
                            Some(Message {
                                message_id: "ab-tool-sun-study-hint",
                            }),
                            archbuilder_commands::sun::SUN_STUDY,
                            "sun-study",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-color-rooms",
                            },
                            Some(Message {
                                message_id: "ab-tool-color-rooms-hint",
                            }),
                            "colors",
                            "color-rooms",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-graphics",
                            },
                            Some(Message {
                                message_id: "ab-tool-graphics-hint",
                            }),
                            "visibility",
                            "view-graphics",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-lines",
                            },
                            Some(Message {
                                message_id: "ab-tool-lines-hint",
                            }),
                            archbuilder_commands::linework::SET_LINES,
                            "linework",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-presentation",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-photo-match",
                            },
                            Some(Message {
                                message_id: "ab-tool-photo-match-hint",
                            }),
                            "photomatch",
                            "photo-match",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-picture",
                            },
                            Some(Message {
                                message_id: "ab-tool-picture-hint",
                            }),
                            "picture",
                            "picture",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-walkthrough",
                            },
                            Some(Message {
                                message_id: "ab-tool-walkthrough-hint",
                            }),
                            archbuilder_commands::walk::VIEW_CREATE_WALK,
                            "walkthrough",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-add-camera",
                            },
                            Some(Message {
                                message_id: "ab-tool-add-camera-hint",
                            }),
                            "addcamera",
                            "add-camera",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-play",
                            },
                            Some(Message {
                                message_id: "ab-tool-play-hint",
                            }),
                            "play",
                            "play",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-model-views",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-view-3d-new",
                            },
                            Some(Message {
                                message_id: "ab-tool-view-3d-new-hint",
                            }),
                            "view3d",
                            "view-3d-new",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-save-camera",
                            },
                            Some(Message {
                                message_id: "ab-tool-save-camera-hint",
                            }),
                            "savecamera",
                            "save-camera",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-section-box",
                            },
                            Some(Message {
                                message_id: "ab-tool-section-box-hint",
                            }),
                            "sectionbox",
                            "section-box",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-section",
                            },
                            Some(Message {
                                message_id: "ab-tool-section-hint",
                            }),
                            "archbuilder.view.create_section",
                            "section",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-section-stepped",
                            },
                            Some(Message {
                                message_id: "ab-tool-section-stepped-hint",
                            }),
                            archbuilder_commands::model_view::VIEW_CREATE_STEPPED,
                            "section-stepped",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-draw-crop",
                            },
                            Some(Message {
                                message_id: "ab-tool-draw-crop-hint",
                            }),
                            archbuilder_commands::crop::VIEW_DRAW_CROP,
                            "crop-draw",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-plan-region",
                            },
                            Some(Message {
                                message_id: "ab-tool-plan-region-hint",
                            }),
                            archbuilder_commands::detail::PLAN_REGION,
                            "plan-region",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-matchline",
                            },
                            Some(Message {
                                message_id: "ab-tool-matchline-hint",
                            }),
                            archbuilder_commands::detail::MATCHLINE,
                            "matchline",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-travel-path",
                            },
                            Some(Message {
                                message_id: "ab-tool-travel-path-hint",
                            }),
                            archbuilder_commands::travel::TRAVEL_PATH,
                            "travel-path",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-escape",
                            },
                            Some(Message {
                                message_id: "ab-tool-escape-hint",
                            }),
                            archbuilder_commands::travel::TRAVEL_ESCAPE,
                            "escape-route",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-egress",
                            },
                            Some(Message {
                                message_id: "ab-tool-egress-hint",
                            }),
                            "firesafety",
                            "fire-safety",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-elevations",
                            },
                            Some(Message {
                                message_id: "ab-tool-elevations-hint",
                            }),
                            "archbuilder.view.create_elevations",
                            "elevation",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-visual-style",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-style-wireframe",
                            },
                            None,
                            "style wireframe",
                            "style-wireframe",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-style-hidden-line",
                            },
                            None,
                            "style hidden_line",
                            "style-hidden-line",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-style-shaded",
                            },
                            None,
                            "style shaded",
                            "style-shaded",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-style-shaded-with-edges",
                            },
                            None,
                            "style shaded_with_edges",
                            "style-shaded-edges",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-style-consistent-colors",
                            },
                            None,
                            "style consistent_colors",
                            "style-consistent",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-visibility",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-menu-hide",
                            },
                            None,
                            "hide",
                            "hide",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-isolate",
                            },
                            None,
                            "isolate",
                            "isolate",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-unhide-all",
                            },
                            None,
                            "unhide",
                            "reveal",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-reveal",
                            },
                            Some(Message {
                                message_id: "ab-tool-reveal-hint",
                            }),
                            "reveal",
                            "reveal-hidden",
                            ButtonSize::Small,
                        ),
                    ],
                ),
            ],
            context: None,
        },
        CommandTab {
            label: Message {
                message_id: "ab-tab-annotate",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-dimension",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-dimension-hint",
                            }),
                            archbuilder_commands::annotation::DIMENSION,
                            "dimension",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-chain-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-chain-dimension-hint",
                            }),
                            archbuilder_commands::annotation::CHAIN_DIMENSION,
                            "dimension-chain",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-baseline-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-baseline-dimension-hint",
                            }),
                            archbuilder_commands::annotation::BASELINE_DIMENSION,
                            "dimension-baseline",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-ordinate-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-ordinate-dimension-hint",
                            }),
                            archbuilder_commands::annotation::ORDINATE_DIMENSION,
                            "dimension-ordinate",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-angle-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-angle-dimension-hint",
                            }),
                            archbuilder_commands::annotation::ANGLE_DIMENSION,
                            "dimension-angle",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-radius-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-radius-dimension-hint",
                            }),
                            archbuilder_commands::annotation::RADIUS_DIMENSION,
                            "dimension-radius",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-diameter-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-diameter-dimension-hint",
                            }),
                            archbuilder_commands::annotation::DIAMETER_DIMENSION,
                            "dimension-diameter",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-arc-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-arc-dimension-hint",
                            }),
                            archbuilder_commands::annotation::ARC_DIMENSION,
                            "dimension-arc",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-wall-dimension",
                            },
                            Some(Message {
                                message_id: "ab-tool-wall-dimension-hint",
                            }),
                            archbuilder_commands::annotation::WALL_DIMENSION,
                            "wall-dimension",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-detail",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-detail-line",
                            },
                            Some(Message {
                                message_id: "ab-tool-detail-line-hint",
                            }),
                            archbuilder_commands::detail::DETAIL_LINE,
                            "detail-line",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-detail-region",
                            },
                            Some(Message {
                                message_id: "ab-tool-detail-region-hint",
                            }),
                            archbuilder_commands::detail::DETAIL_REGION,
                            "detail-region",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-detail-mask",
                            },
                            Some(Message {
                                message_id: "ab-tool-detail-mask-hint",
                            }),
                            archbuilder_commands::detail::DETAIL_MASK,
                            "detail-mask",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-detail-insulation",
                            },
                            Some(Message {
                                message_id: "ab-tool-detail-insulation-hint",
                            }),
                            archbuilder_commands::detail::DETAIL_INSULATION,
                            "detail-insulation",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-detail-component",
                            },
                            Some(Message {
                                message_id: "ab-tool-detail-component-hint",
                            }),
                            archbuilder_commands::detail::DETAIL_COMPONENT,
                            "detail-component",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-detail-break",
                            },
                            Some(Message {
                                message_id: "ab-tool-detail-break-hint",
                            }),
                            archbuilder_commands::detail::DETAIL_BREAK,
                            "detail-break",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-details",
                            },
                            Some(Message {
                                message_id: "ab-tool-details-hint",
                            }),
                            "details",
                            "details",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-keynotes",
                            },
                            Some(Message {
                                message_id: "ab-tool-keynotes-hint",
                            }),
                            "keynotes",
                            "keynotes",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-drafting",
                            },
                            Some(Message {
                                message_id: "ab-tool-drafting-hint",
                            }),
                            archbuilder_commands::crop::VIEW_CREATE_DRAFTING,
                            "view-drafting",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-wall-legend",
                            },
                            Some(Message {
                                message_id: "ab-tool-wall-legend-hint",
                            }),
                            archbuilder_commands::detail::LEGENDS[0].0,
                            "legend",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-door-legend",
                            },
                            Some(Message {
                                message_id: "ab-tool-door-legend-hint",
                            }),
                            archbuilder_commands::detail::LEGENDS[1].0,
                            "legend",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-window-legend",
                            },
                            Some(Message {
                                message_id: "ab-tool-window-legend-hint",
                            }),
                            archbuilder_commands::detail::LEGENDS[2].0,
                            "legend",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-revision",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-revision-new",
                            },
                            Some(Message {
                                message_id: "ab-tool-revision-new-hint",
                            }),
                            archbuilder_commands::revision::REVISION_CREATE,
                            "revision-new",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-revision-cloud",
                            },
                            Some(Message {
                                message_id: "ab-tool-revision-cloud-hint",
                            }),
                            archbuilder_commands::revision::REVISION_CLOUD,
                            "revision-cloud",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-revision-issue",
                            },
                            Some(Message {
                                message_id: "ab-tool-revision-issue-hint",
                            }),
                            archbuilder_commands::revision::REVISION_ISSUE,
                            "revision-issue",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-text",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-text-note",
                            },
                            Some(Message {
                                message_id: "ab-tool-text-note-hint",
                            }),
                            archbuilder_commands::annotation::TEXT,
                            "text-note",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-replace-text",
                            },
                            Some(Message {
                                message_id: "ab-tool-replace-text-hint",
                            }),
                            archbuilder_commands::annotation::REPLACE_TEXT,
                            "text-replace",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-tag",
                            },
                            Some(Message {
                                message_id: "ab-tool-tag-hint",
                            }),
                            archbuilder_commands::annotation::TAG,
                            "tag",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-tag-all",
                            },
                            Some(Message {
                                message_id: "ab-tool-tag-all-hint",
                            }),
                            archbuilder_commands::annotation::TAG_ALL,
                            "tag-all",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-tag-match",
                            },
                            Some(Message {
                                message_id: "ab-tool-tag-match-hint",
                            }),
                            archbuilder_commands::annotation::TAG_MATCH,
                            "tag-match",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-tag-arrange",
                            },
                            Some(Message {
                                message_id: "ab-tool-tag-arrange-hint",
                            }),
                            archbuilder_commands::annotation::ARRANGE,
                            "tag-arrange",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-spot-elevation",
                            },
                            Some(Message {
                                message_id: "ab-tool-spot-elevation-hint",
                            }),
                            archbuilder_commands::annotation::SPOT,
                            "spot-elevation",
                            ButtonSize::Small,
                        ),
                    ],
                ),
            ],
            context: None,
        },
        CommandTab {
            label: Message {
                message_id: "ab-tab-manage",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-storeys",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-add-storey",
                            },
                            Some(Message {
                                message_id: "ab-tool-add-storey-hint",
                            }),
                            STOREY_ADD,
                            "storey-add",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-add-basement",
                            },
                            Some(Message {
                                message_id: "ab-tool-add-basement-hint",
                            }),
                            STOREY_ADD_BASEMENT,
                            "storey-basement",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-delete-storey",
                            },
                            Some(Message {
                                message_id: "ab-tool-delete-storey-hint",
                            }),
                            STOREY_DELETE,
                            "storey-delete",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-typical-storeys",
                            },
                            Some(Message {
                                message_id: "ab-tool-typical-storeys-hint",
                            }),
                            "typical",
                            "storey-typical",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-types",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-menu-edit-type",
                            },
                            None,
                            "edittype",
                            "types",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-edit-family",
                            },
                            Some(Message {
                                message_id: "ab-tool-edit-family-hint",
                            }),
                            "editfamily",
                            "edit-family",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-create-similar",
                            },
                            None,
                            "createsimilar",
                            "create-similar",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-menu-match-type",
                            },
                            None,
                            "matchtype",
                            "match-type",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-checks",
                    },
                    vec![icon_button(
                        Message {
                            message_id: "ab-panel-warnings",
                        },
                        None,
                        "warnings",
                        "warnings",
                        ButtonSize::Large,
                    )],
                ),
                group(
                    Message {
                        message_id: "ab-group-materials",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-panel-materials",
                            },
                            Some(Message {
                                message_id: "ab-tool-materials-hint",
                            }),
                            "materials",
                            "materials",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-materials-from-types",
                            },
                            None,
                            archbuilder_commands::material::MATERIAL_CREATE_MISSING,
                            "parameters",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-families",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-library",
                            },
                            Some(Message {
                                message_id: "ab-tool-library-hint",
                            }),
                            archbuilder_commands::family_project::FAMILY_LOAD_LIBRARY,
                            "library",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-load-family",
                            },
                            Some(Message {
                                message_id: "ab-tool-load-family-hint",
                            }),
                            archbuilder_commands::family_project::FAMILY_LOAD,
                            "load-family",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-groups",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-group-create",
                            },
                            Some(Message {
                                message_id: "ab-tool-group-create-hint",
                            }),
                            archbuilder_commands::group::GROUP_CREATE,
                            "group-create",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-group-place",
                            },
                            Some(Message {
                                message_id: "ab-tool-group-place-hint",
                            }),
                            archbuilder_commands::group::GROUP_PLACE,
                            "group-place",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-group-select",
                            },
                            Some(Message {
                                message_id: "ab-tool-group-select-hint",
                            }),
                            archbuilder_commands::group::GROUP_SELECT,
                            "select",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-group-edit",
                            },
                            Some(Message {
                                message_id: "ab-tool-group-edit-hint",
                            }),
                            archbuilder_commands::group::GROUP_EDIT,
                            "group-edit",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-group-separate",
                            },
                            Some(Message {
                                message_id: "ab-tool-group-separate-hint",
                            }),
                            archbuilder_commands::group::GROUP_SEPARATE,
                            "group-separate",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-parameters",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-variables",
                            },
                            Some(Message {
                                message_id: "ab-tool-variables-hint",
                            }),
                            archbuilder_commands::parameter::VARIABLE_CREATE,
                            "variables",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-project-parameters",
                            },
                            Some(Message {
                                message_id: "ab-tool-project-parameters-hint",
                            }),
                            archbuilder_commands::project_parameter::PARAMETER_CREATE,
                            "parameters",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-sets",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-set-create",
                            },
                            Some(Message {
                                message_id: "ab-tool-set-create-hint",
                            }),
                            archbuilder_commands::selection::SET_CREATE,
                            "set",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-set-select",
                            },
                            Some(Message {
                                message_id: "ab-tool-set-select-hint",
                            }),
                            archbuilder_commands::selection::SET_SELECT,
                            "select",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-set-draw",
                            },
                            Some(Message {
                                message_id: "ab-tool-set-draw-hint",
                            }),
                            archbuilder_commands::set_drawings::SET_DRAW,
                            "set-draw",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-location",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-project-location",
                            },
                            Some(Message {
                                message_id: "ab-tool-project-location-hint",
                            }),
                            COORDINATES_SET,
                            "project-location",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-coordinates",
                            },
                            Some(Message {
                                message_id: "ab-tool-coordinates-hint",
                            }),
                            COORDINATES_QUERY,
                            "coordinates",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-recenter",
                            },
                            Some(Message {
                                message_id: "ab-tool-recenter-hint",
                            }),
                            COORDINATES_RECENTER,
                            "recenter",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-project",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-project-info",
                            },
                            Some(Message {
                                message_id: "ab-tool-project-info-hint",
                            }),
                            archbuilder_commands::project::PROJECT_SET_INFO,
                            "project-info",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-units",
                            },
                            Some(Message {
                                message_id: "ab-tool-units-hint",
                            }),
                            archbuilder_commands::project::PROJECT_SET_UNITS,
                            "units",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-purge",
                            },
                            Some(Message {
                                message_id: "ab-tool-purge-hint",
                            }),
                            archbuilder_commands::project::PROJECT_PURGE,
                            "purge",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-macros",
                            },
                            Some(Message {
                                message_id: "ab-tool-macros-hint",
                            }),
                            "macros",
                            "macros",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-graphs",
                            },
                            Some(Message {
                                message_id: "ab-tool-graphs-hint",
                            }),
                            "graphs",
                            "graphs",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-shared-library",
                            },
                            Some(Message {
                                message_id: "ab-tool-shared-library-hint",
                            }),
                            "library",
                            "shared-library",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-transfer-standards",
                            },
                            Some(Message {
                                message_id: "ab-tool-transfer-standards-hint",
                            }),
                            archbuilder_io::standards::TRANSFER_STANDARDS,
                            "transfer-standards",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-model",
                    },
                    vec![icon_button(
                        Message {
                            message_id: "ab-tool-statistics",
                        },
                        Some(Message {
                            message_id: "ab-tool-statistics-hint",
                        }),
                        archbuilder_commands::stats::STATISTICS,
                        "statistics",
                        ButtonSize::Large,
                    )],
                ),
                group(
                    Message {
                        message_id: "ab-group-shortcuts",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-shortcuts-export",
                            },
                            None,
                            archbuilder_io::command::EXPORT_SHORTCUTS,
                            "shortcuts",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-shortcuts-import",
                            },
                            None,
                            archbuilder_io::command::IMPORT_SHORTCUTS,
                            "shortcuts",
                            ButtonSize::Small,
                        ),
                    ],
                ),
            ],
            context: None,
        },
        CommandTab {
            label: Message {
                message_id: "ab-tab-exchange",
            }
            .message_id
            .to_owned(),
            groups: vec![
                group(
                    Message {
                        message_id: "ab-group-underlay",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-underlay",
                            },
                            Some(Message {
                                message_id: "ab-tool-underlay-hint",
                            }),
                            archbuilder_io::underlay::UNDERLAY_ADD,
                            "underlay",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-underlay-trace",
                            },
                            Some(Message {
                                message_id: "ab-tool-underlay-trace-hint",
                            }),
                            "trace",
                            "underlay-trace",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-underlay-align",
                            },
                            Some(Message {
                                message_id: "ab-tool-underlay-align-hint",
                            }),
                            archbuilder_io::underlay::UNDERLAY_ALIGN,
                            "align",
                            ButtonSize::Small,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-underlay-reload",
                            },
                            Some(Message {
                                message_id: "ab-tool-underlay-reload-hint",
                            }),
                            archbuilder_io::underlay::UNDERLAY_RELOAD,
                            "underlay-reload",
                            ButtonSize::Small,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-ifc",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-link",
                            },
                            Some(Message {
                                message_id: "ab-tool-link-hint",
                            }),
                            archbuilder_io::link::LINK_ADD,
                            "link",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-link-reload",
                            },
                            Some(Message {
                                message_id: "ab-tool-link-reload-hint",
                            }),
                            archbuilder_io::link::LINK_RELOAD,
                            "underlay-reload",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-link-follow",
                            },
                            Some(Message {
                                message_id: "ab-tool-link-follow-hint",
                            }),
                            archbuilder_io::follow::FOLLOW,
                            "link-follow",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-link-take-over",
                            },
                            Some(Message {
                                message_id: "ab-tool-link-take-over-hint",
                            }),
                            archbuilder_io::follow::TAKE_OVER,
                            "link-take-over",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-import-ifc",
                            },
                            None,
                            archbuilder_io::import::IMPORT_IFC,
                            "import-ifc",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-export-ifc",
                            },
                            None,
                            archbuilder_io::command::EXPORT_IFC,
                            "export-ifc",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-coordination",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-clash",
                            },
                            None,
                            archbuilder_io::issue::ISSUE_FROM_CLASHES,
                            "clash",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-access-check",
                            },
                            Some(Message {
                                message_id: "ab-tool-access-check-hint",
                            }),
                            archbuilder_io::issue::ISSUE_FROM_ACCESS,
                            "access-check",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-code-check",
                            },
                            Some(Message {
                                message_id: "ab-tool-code-check-hint",
                            }),
                            archbuilder_io::issue::ISSUE_FROM_CODE,
                            "code-check",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-check-ids",
                            },
                            None,
                            archbuilder_io::issue::ISSUE_FROM_IDS,
                            "check-rules",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-ifc-data",
                            },
                            Some(Message {
                                message_id: "ab-tool-ifc-data-hint",
                            }),
                            "ifcdata",
                            "ifc-data",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-compare",
                            },
                            None,
                            archbuilder_io::compare::COMPARE,
                            "compare",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-export-cobie",
                            },
                            None,
                            archbuilder_io::cobie::EXPORT_COBIE,
                            "export-data",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-export-gbxml",
                            },
                            None,
                            archbuilder_io::gbxml::EXPORT_GBXML,
                            "export-data",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-export-bcf",
                            },
                            None,
                            archbuilder_io::issue::EXPORT_BCF,
                            "export-ifc",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-import-bcf",
                            },
                            None,
                            archbuilder_io::issue::IMPORT_BCF,
                            "import-ifc",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-publish",
                    },
                    vec![
                        icon_button(
                            Message {
                                message_id: "ab-tool-permit",
                            },
                            Some(Message {
                                message_id: "ab-tool-permit-hint",
                            }),
                            "permit",
                            "permit",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-publish-pdf",
                            },
                            Some(Message {
                                message_id: "ab-tool-publish-pdf-hint",
                            }),
                            archbuilder_io::publish::PUBLISH_PDF,
                            "publish-pdf",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-bilingual",
                            },
                            Some(Message {
                                message_id: "ab-tool-bilingual-hint",
                            }),
                            "bilingual",
                            "bilingual",
                            ButtonSize::Large,
                        ),
                        icon_button(
                            Message {
                                message_id: "ab-tool-publish-window",
                            },
                            Some(Message {
                                message_id: "ab-tool-publish-window-hint",
                            }),
                            "publish",
                            "print",
                            ButtonSize::Large,
                        ),
                    ],
                ),
                group(
                    Message {
                        message_id: "ab-group-mesh",
                    },
                    vec![icon_button(
                        Message {
                            message_id: "ab-tool-export-mesh",
                        },
                        Some(Message {
                            message_id: "ab-tool-export-mesh-hint",
                        }),
                        archbuilder_io::command::EXPORT_MESH,
                        "export-mesh",
                        ButtonSize::Large,
                    )],
                ),
            ],
            context: None,
        },
    ];
    tabs.extend(selection_tabs(selection_tab()).map(|(_, tab)| tab));
    tabs
}

/// Every command of a selection, whatever it holds.
#[allow(clippy::too_many_lines, reason = "one entry per button")]
fn selection_tab() -> CommandTab {
    CommandTab {
        label: Message {
            message_id: "ab-tab-selection",
        }
        .message_id
        .to_owned(),
        groups: vec![
            group(
                Message {
                    message_id: "ab-group-family",
                },
                vec![icon_button(
                    Message {
                        message_id: "ab-tool-edit-family",
                    },
                    Some(Message {
                        message_id: "ab-tool-edit-family-hint",
                    }),
                    "editfamily",
                    "edit-family",
                    ButtonSize::Large,
                )],
            ),
            group(
                Message {
                    message_id: "ab-group-transform",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-move",
                        },
                        Some(Message {
                            message_id: "ab-tool-move-hint",
                        }),
                        MODIFY_MOVE,
                        "move",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-copy",
                        },
                        Some(Message {
                            message_id: "ab-tool-copy-hint",
                        }),
                        MODIFY_COPY,
                        "copy",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-rotate",
                        },
                        Some(Message {
                            message_id: "ab-tool-rotate-hint",
                        }),
                        MODIFY_ROTATE,
                        "rotate",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-mirror",
                        },
                        Some(Message {
                            message_id: "ab-tool-mirror-hint",
                        }),
                        MODIFY_MIRROR,
                        "mirror",
                        ButtonSize::Large,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-edit",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-align",
                        },
                        Some(Message {
                            message_id: "ab-tool-align-hint",
                        }),
                        edit::MODIFY_ALIGN,
                        "align",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-offset",
                        },
                        Some(Message {
                            message_id: "ab-tool-offset-hint",
                        }),
                        edit::MODIFY_OFFSET,
                        "offset",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-trim",
                        },
                        Some(Message {
                            message_id: "ab-tool-trim-hint",
                        }),
                        edit::MODIFY_TRIM,
                        "trim",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-trim-to",
                        },
                        Some(Message {
                            message_id: "ab-tool-trim-to-hint",
                        }),
                        edit::MODIFY_TRIM_TO,
                        "trim-boundary",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-split",
                        },
                        Some(Message {
                            message_id: "ab-tool-split-hint",
                        }),
                        edit::WALL_SPLIT,
                        "split",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-split-layers",
                        },
                        Some(Message {
                            message_id: "ab-tool-split-layers-hint",
                        }),
                        archbuilder_commands::split_layers::SPLIT_LAYERS,
                        "split-layers",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-merge",
                        },
                        Some(Message {
                            message_id: "ab-tool-merge-hint",
                        }),
                        edit::WALL_MERGE,
                        "merge",
                        ButtonSize::Small,
                    ),
                ],
            ),
            bodies_group(),
            group(
                Message {
                    message_id: "ab-group-arrays",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-array",
                        },
                        Some(Message {
                            message_id: "ab-tool-array-hint",
                        }),
                        edit::MODIFY_ARRAY,
                        "array",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-array-radial",
                        },
                        Some(Message {
                            message_id: "ab-tool-array-radial-hint",
                        }),
                        edit::MODIFY_ARRAY_RADIAL,
                        "array-radial",
                        ButtonSize::Small,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-element",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-pin",
                        },
                        Some(Message {
                            message_id: "ab-tool-pin-hint",
                        }),
                        edit::ELEMENT_PIN,
                        "pin",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-unpin",
                        },
                        Some(Message {
                            message_id: "ab-tool-unpin-hint",
                        }),
                        edit::ELEMENT_UNPIN,
                        "unpin",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-menu-delete",
                        },
                        Some(Message {
                            message_id: "ab-tool-delete-hint",
                        }),
                        OBJECT_DELETE,
                        "delete",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-menu-edit-boundary",
                        },
                        Some(Message {
                            message_id: "ab-tool-edit-boundary-hint",
                        }),
                        FLOOR_EDIT_BOUNDARY,
                        "edit-family",
                        ButtonSize::Small,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-hosted",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-flip-hand",
                        },
                        Some(Message {
                            message_id: "ab-tool-flip-hand-hint",
                        }),
                        INSERT_FLIP_HAND,
                        "move",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-flip-facing",
                        },
                        Some(Message {
                            message_id: "ab-tool-flip-facing-hint",
                        }),
                        INSERT_FLIP_FACING,
                        "mirror",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-attach-top",
                        },
                        Some(Message {
                            message_id: "ab-tool-attach-top-hint",
                        }),
                        WALL_ATTACH_TOP,
                        "wall-attach",
                        ButtonSize::Small,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-detach-top",
                        },
                        Some(Message {
                            message_id: "ab-tool-detach-top-hint",
                        }),
                        WALL_DETACH_TOP,
                        "wall-detach",
                        ButtonSize::Small,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-type",
                },
                vec![crate::tool_type::toolbar_item()],
            ),
        ],
        context: None,
    }
}

/// The buttons of the quick access row: file commands, undo and redo.
#[must_use]
pub fn quick_access() -> Vec<ToolItem> {
    let q = |label: Message, hint: Message, line: &str, icon: &str| {
        icon_button(label, Some(hint), line, icon, ButtonSize::Small)
    };
    vec![
        q(
            Message {
                message_id: "ab-tool-new",
            },
            Message {
                message_id: "ab-tool-new-hint",
            },
            commands::FILE_NEW,
            "new",
        ),
        q(
            Message {
                message_id: "ab-tool-open",
            },
            Message {
                message_id: "ab-tool-open-hint",
            },
            commands::FILE_OPEN,
            "open",
        ),
        q(
            Message {
                message_id: "ab-tool-save",
            },
            Message {
                message_id: "ab-tool-save-hint",
            },
            commands::FILE_SAVE,
            "save",
        ),
        q(
            Message {
                message_id: "ab-tool-save-as",
            },
            Message {
                message_id: "ab-tool-save-as-hint",
            },
            commands::FILE_SAVE_AS,
            "save-as",
        ),
        q(
            Message {
                message_id: "ab-tool-undo",
            },
            Message {
                message_id: "ab-tool-undo-hint",
            },
            commands::EDIT_UNDO,
            "undo",
        ),
        q(
            Message {
                message_id: "ab-tool-redo",
            },
            Message {
                message_id: "ab-tool-redo-hint",
            },
            commands::EDIT_REDO,
            "redo",
        ),
    ]
}

/// The icons of the application, by name: the SVG sources of `apps/archbuilder/icons`.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one entry per icon")]
pub fn icons() -> Vec<(String, String)> {
    macro_rules! icons {
        ($($name:literal),* $(,)?) => {
            vec![$(($name.to_owned(), include_str!(concat!("../icons/", $name, ".svg")).to_owned())),*]
        };
    }
    icons![
        "stair-build",
        "room-survey",
        "floor-heating",
        "bilingual",
        "kitchen",
        "designs",
        "scan-build",
        "maintenance",
        "comfort",
        "precast",
        "bending",
        "steel-shop",
        "cable-tray",
        "fire-water",
        "low-voltage",
        "gas",
        "plant-room",
        "seating",
        "lettering",
        "hearth",
        "escape-lighting",
        "furnish",
        "bridges",
        "isometric",
        "terrain-file",
        "setout",
        "sun-study",
        "base-plate",
        "end-plate",
        "fin-plate",
        "angle-cleat",
        "haunch",
        "splice",
        "gusset",
        "stiffener",
        "cap-plate",
        "analytical",
        "rebar-cage",
        "rebar-area",
        "clash",
        "beam-system",
        "truss",
        "link",
        "underlay",
        "underlay-reload",
        "underlay-trace",
        "footing",
        "footing-strip",
        "raft",
        "pile",
        "pile-cap",
        "column",
        "column-grid",
        "column-top",
        "beam",
        "beam-grid",
        "brace",
        "dimension",
        "terrain",
        "pad",
        "property-line",
        "site-region",
        "parking",
        "road",
        "excavate",
        "prices",
        "plant",
        "ground-map",
        "terrain-scan",
        "link-follow",
        "link-take-over",
        "wall-dimension",
        "text-note",
        "tag",
        "tag-all",
        "spot-elevation",
        "edit-family",
        "new",
        "open",
        "save",
        "save-as",
        "undo",
        "redo",
        "wall",
        "curtain-wall",
        "door",
        "window",
        "floor",
        "roof",
        "ceiling",
        "opening-wall",
        "opening-shaft",
        "opening-vertical",
        "opening-dormer",
        "opening-rehost",
        "stair",
        "floor-slope",
        "floor-edge",
        "roof-extrusion",
        "elevator",
        "duct",
        "pipe",
        "tray",
        "conduit",
        "system",
        "dormer",
        "skylight",
        "wall-band",
        "vault",
        "dome",
        "cladding",
        "glass-roof",
        "column-lean",
        "column-capital",
        "beam-hole",
        "lintel",
        "floor-ribs",
        "retaining-wall",
        "beam-bend",
        "beam-crank",
        "road-level",
        "road-heights",
        "shore",
        "hanger-share",
        "roof-edge",
        "stair-sketch",
        "separation",
        "mass",
        "mass-build",
        "mass-push",
        "mass-free",
        "mass-wall",
        "mass-curtain",
        "body-draw",
        "body-sweep",
        "body-turn",
        "body-add",
        "body-cut",
        "span",
        "tag-match",
        "tag-arrange",
        "details",
        "fire-safety",
        "ifc-data",
        "keynotes",
        "shadows",
        "color-rooms",
        "area",
        "area-plan",
        "set",
        "set-draw",
        "run-parts",
        "statistics",
        "variables",
        "parameters",
        "accessory",
        "component",
        "library",
        "load-family",
        "group-create",
        "group-place",
        "group-edit",
        "group-separate",
        "project-location",
        "coordinates",
        "recenter",
        "measure",
        "railing",
        "ramp",
        "grid",
        "reference-plane",
        "work-plane",
        "room",
        "room-all",
        "storey-add",
        "storey-basement",
        "storey-delete",
        "select",
        "clip-copy",
        "clip-paste",
        "clip-storey",
        "move",
        "copy",
        "rotate",
        "mirror",
        "align",
        "offset",
        "trim",
        "trim-boundary",
        "split",
        "split-layers",
        "merge",
        "array",
        "array-radial",
        "pin",
        "unpin",
        "delete",
        "match-type",
        "create-similar",
        "plan-view",
        "view-3d",
        "zoom-extents",
        "view-3d-new",
        "view-graphics",
        "linework",
        "legend",
        "reveal-hidden",
        "revision-new",
        "revision-cloud",
        "revision-issue",
        "detail-line",
        "detail-region",
        "detail-mask",
        "detail-insulation",
        "detail-component",
        "detail-break",
        "view-drafting",
        "save-camera",
        "picture",
        "walkthrough",
        "add-camera",
        "play",
        "section-box",
        "section",
        "section-stepped",
        "plan-region",
        "crop-draw",
        "matchline",
        "travel-path",
        "escape-route",
        "access-check",
        "escalator",
        "moving-walk",
        "elevation",
        "style-wireframe",
        "style-hidden-line",
        "style-shaded",
        "style-shaded-edges",
        "style-consistent",
        "hide",
        "isolate",
        "reveal",
        "types",
        "settings",
        "warnings",
        "materials",
        "assist",
        "shortcuts",
        "properties",
        "outliner",
        "export-ifc",
        "import-ifc",
        "project-info",
        "units",
        "purge",
        "transfer-standards",
        "shared-library",
        "export-mesh",
        "publish-pdf",
        "print",
        "analytical-solve",
        "results",
        "rebar-check",
        "tower-crane",
        "lightning",
        "landscape",
        "room-acoustics",
        "masonry",
        "elevator-traffic",
        "vehicle-way",
        "photo-match",
        "performance",
        "electric",
        "ratios",
        "permit",
        "renumber",
        "storey-typical",
        "programme",
        "tiling",
        "drainage",
        "envelope",
        "solar",
        "lateral",
        "frame",
        "macros",
        "graphs",
        "check-rules",
        "code-check",
        "circuit",
        "compare",
        "dimension-angle",
        "dimension-arc",
        "dimension-chain",
        "dimension-baseline",
        "dimension-ordinate",
        "dimension-diameter",
        "dimension-radius",
        "edit",
        "export-data",
        "keys",
        "import-data",
        "issues",
        "phases",
        "run-opening",
        "schedule",
        "sheet",
        "system-assign",
        "system-check",
        "system-loads",
        "system-size",
        "system-pressure",
        "text-replace",
        "view-ceiling",
        "view-elevation",
        "view-section",
        "wall-attach",
        "wall-detach",
    ]
}

const START_DESIGN: Message = Message {
    message_id: "ab-start-design",
};
const START_DESIGN_HINT: Message = Message {
    message_id: "ab-start-design-hint",
};
const START_SAMPLE: Message = Message {
    message_id: "ab-start-sample",
};
const START_SAMPLE_HINT: Message = Message {
    message_id: "ab-start-sample-hint",
};
const STATUS_STOREY: Message = Message {
    message_id: "ab-status-storey",
};
const STATUS_STOREY_HINT: Message = Message {
    message_id: "ab-status-storey-hint",
};
const STATUS_SELECTED: Message = Message {
    message_id: "ab-status-selected",
};
const STATUS_SCALE_HINT: Message = Message {
    message_id: "ab-status-scale-hint",
};

// Of the thread of the window: another window in the process has its own.
thread_local! {
    /// Set when a new project was started to design a building, until the assistant opens its window.
    static DESIGN: Cell<bool> = const { Cell::new(false) };
    /// Set when a new project was started to hold the sample house, until the assistant makes it.
    static SAMPLE: Cell<bool> = const { Cell::new(false) };
    /// Set when a person asks for elements from an underlay, until the assistant opens its window.
    static TRACE: Cell<bool> = const { Cell::new(false) };
}

/// Asks the assistant to open its design window in the next frame.
pub fn request_design() {
    DESIGN.set(true);
}

/// Whether the design window was asked for since the last call.
pub fn take_design_request() -> bool {
    DESIGN.take()
}

/// Asks the assistant to make the sample house in the next frame.
pub fn request_sample() {
    SAMPLE.set(true);
}

/// The request of the sample house as it stands in the conversation, once after it was asked for.
pub(crate) fn take_sample_request() -> Option<&'static str> {
    SAMPLE.take().then_some(START_SAMPLE.message_id)
}

/// Asks the assistant to open its window for underlays in the next frame.
pub fn request_trace() {
    TRACE.set(true);
}

/// Whether the window for underlays was asked for since the last call.
pub fn take_trace_request() -> bool {
    TRACE.take()
}

/// The entries of the start screen besides New and Open: a new project with the assistant, and a
/// finished house to look around in.
#[must_use]
pub fn start_items() -> Vec<StartItem> {
    let item = |label: Message, hint: Message, icon: &str, what: &str| StartItem {
        label: label.message_id.to_owned(),
        description: hint.message_id.to_owned(),
        icon: icon.to_owned(),
        intent: Intent::new(crate::shortcuts::ui::ASSIST).with(what, true),
    };
    vec![
        item(START_DESIGN, START_DESIGN_HINT, "mass-build", "design"),
        item(START_SAMPLE, START_SAMPLE_HINT, "storey-add", "sample"),
    ]
}

/// The storeys of the project, the highest first as in a section, each with what makes it the working storey of
/// `tab`: in a plan view its plan opens, elsewhere it is selected. `active` is the working one.
fn storey_choices(
    snapshot: &arc_doc::Snapshot,
    active: Option<ObjectId>,
    planned: bool,
) -> Vec<StatusChoice> {
    use archbuilder_model::{spatial, types};
    spatial::buildings(snapshot)
        .iter()
        .flat_map(|building| spatial::storeys(snapshot, building.id).into_iter().rev())
        .map(|found| {
            let id = found.storey.id;
            StatusChoice {
                label: types::text(&found.storey.values, types::storey::NAME)
                    .unwrap_or_default()
                    .to_owned(),
                current: active == Some(id),
                intent: if planned {
                    Intent::new(crate::shortcuts::ui::OPEN_VIEW).with("storey", id.to_string())
                } else {
                    Intent::new(archbuilder_commands::structure::OBJECT_SELECT)
                        .with("objects", vec![id.to_string()])
                        .with("mode", "replace")
                },
            }
        })
        .collect()
}

/// The status texts: how many objects the active tab has selected, the scale of its view with the
/// length unit of the project, and the storey it works on, which opens the list of storeys.
#[must_use]
pub fn status_text() -> StatusProbe {
    StatusProbe(Arc::new(|app, tab, localize| {
        let seen = SEEN
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&tab)
            .cloned();
        let (Some((selected, _, storey)), Ok(open)) = (seen, app.tab(tab)) else {
            return Vec::new();
        };
        let snapshot = open.document().snapshot();
        let mut out: Vec<StatusItem> = Vec::new();
        if selected > 0 {
            let count = i64::try_from(selected).unwrap_or(i64::MAX);
            let args = [("count", Value::Int(count))];
            out.push(arc_ui::resolve(localize, STATUS_SELECTED.message_id, &args).into());
        }
        let plan = crate::plan_state::current_in(tab, &snapshot);
        let scale = plan
            .and_then(|id| archbuilder_model::spatial::get(&snapshot, id))
            .and_then(|view| archbuilder_model::view::settings_of(&snapshot, &view))
            .map(|view| view.scale)
            .or_else(|| {
                let id = crate::plan_state::model_in(tab, &snapshot)?;
                Some(archbuilder_model::model_view::settings(&snapshot, id)?.scale)
            });
        let unit = archbuilder_model::spatial::length_unit(&snapshot)
            .unit()
            .map_or("", |unit| unit.symbol);
        out.push(StatusItem {
            text: scale.map_or_else(
                || unit.to_owned(),
                |scale| format!("1:{scale:.0} \u{b7} {unit}"),
            ),
            hint: Some(arc_ui::resolve(localize, STATUS_SCALE_HINT.message_id, &[])),
            choices: None,
        });
        if let Some(name) = storey {
            let active = crate::room_view::shared().active();
            let args = [("name", Value::Text(name))];
            out.push(StatusItem {
                text: arc_ui::resolve(localize, STATUS_STOREY.message_id, &args),
                hint: Some(arc_ui::resolve(
                    localize,
                    STATUS_STOREY_HINT.message_id,
                    &[],
                )),
                choices: Some(Arc::new(move || {
                    storey_choices(&snapshot, active, plan.is_some())
                })),
            });
        }
        out
    }))
}

const SNAP_LABEL: Message = Message {
    message_id: "ab-snap-label",
};
const SNAP_HINT: Message = Message {
    message_id: "ab-snap-hint",
};

/// The status bar toggles: snapping to points (a user setting, so it stays across sessions), which
/// F3 also flips. The toggle reaches the controller as the interface command
/// `archbuilder.view.snap`.
#[must_use]
pub fn status() -> Vec<StatusToggle> {
    vec![StatusToggle {
        label: SNAP_LABEL.message_id.to_owned(),
        hint: Some(SNAP_HINT.message_id.to_owned()),
        state: std::sync::Arc::new(|app, _| {
            Some(!matches!(
                app.settings()
                    .get(crate::interaction::SNAP_SETTING)
                    .map(|e| e.value),
                Ok(SettingValue::Bool(false))
            ))
        }),
        set: std::sync::Arc::new(|_, _, on| {
            Some(Intent::new(crate::shortcuts::ui::SNAP).with("on", on))
        }),
        key: Some(arc_ui::egui::Key::F3),
    }]
}
