//! The tabs of the command panel beside the first ones: site and mass, interior, calculations.

use std::sync::Arc;

use arc_app::shell::{ContextProbe, ToolItem};

use super::{ButtonSize, CommandTab, Message, group, icon_button};

/// The Site and Mass tab: the ground, what is measured on it, and the first volumes of a design.
#[allow(clippy::too_many_lines, reason = "one entry per button")]
pub(super) fn site_tab() -> CommandTab {
    CommandTab {
        label: Message {
            message_id: "ab-tab-site",
        }
        .message_id
        .to_owned(),
        groups: vec![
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
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-survey",
                },
                vec![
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
                    message_id: "ab-group-mass",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-mass",
                        },
                        Some(Message {
                            message_id: "ab-tool-mass-hint",
                        }),
                        archbuilder_commands::mass::MASS_CREATE,
                        "mass",
                        ButtonSize::Large,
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
                ],
            ),
        ],
        context: None,
    }
}

/// The Interior tab: what a room is fitted with, and bodies of any shape.
#[allow(clippy::too_many_lines, reason = "one entry per button")]
pub(super) fn interior_tab() -> CommandTab {
    CommandTab {
        label: Message {
            message_id: "ab-tab-interior",
        }
        .message_id
        .to_owned(),
        groups: vec![
            group(
                Message {
                    message_id: "ab-group-components",
                },
                vec![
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
                            message_id: "ab-tool-cabinets",
                        },
                        Some(Message {
                            message_id: "ab-tool-cabinets-hint",
                        }),
                        "cabinets",
                        "cabinets",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-arcade",
                        },
                        Some(Message {
                            message_id: "ab-tool-arcade-hint",
                        }),
                        "arcade",
                        "arcade",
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
                            message_id: "ab-tool-tiling",
                        },
                        Some(Message {
                            message_id: "ab-tool-tiling-hint",
                        }),
                        "tiling",
                        "tiling",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-hardware",
                        },
                        Some(Message {
                            message_id: "ab-tool-hardware-hint",
                        }),
                        "hardware",
                        "hardware",
                        ButtonSize::Large,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-own-bodies",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-in-place",
                        },
                        Some(Message {
                            message_id: "ab-tool-in-place-hint",
                        }),
                        "inplace",
                        "in-place",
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
        ],
        context: None,
    }
}

/// The tab of an open session of an element modeled in place: every button sends a word of the
/// session.
pub(super) fn in_place_tab() -> CommandTab {
    let button = |word: &str, icon: &str, size: ButtonSize| {
        crate::in_place_window::WORDS
            .iter()
            .find(|(id, ..)| *id == word)
            .map(|(_, label, hint)| ToolItem::IconButton {
                label: label.message_id.to_owned(),
                hint: Some(hint.message_id.to_owned()),
                line: format!("inplace {word}"),
                icon: icon.to_owned(),
                size,
            })
    };
    let of = |label: Message, items: &[(&str, &str)], size: ButtonSize| {
        let items = items.iter().filter_map(|(w, i)| button(w, i, size));
        group(label, items.collect())
    };
    CommandTab {
        label: Message {
            message_id: "ab-tab-in-place",
        }
        .message_id
        .to_owned(),
        groups: vec![
            of(
                Message {
                    message_id: "ab-group-in-place-end",
                },
                &[("finish", "session-finish"), ("cancel", "session-cancel")],
                ButtonSize::Large,
            ),
            of(
                Message {
                    message_id: "ab-group-in-place-forms",
                },
                &[
                    ("extrude", "body-draw"),
                    ("blend", "form-blend"),
                    ("revolve", "body-turn"),
                    ("sweep", "body-sweep"),
                    ("sweepblend", "form-sweep-blend"),
                ],
                ButtonSize::Large,
            ),
            of(
                Message {
                    message_id: "ab-group-in-place-plane",
                },
                &[
                    ("plane", "form-plane"),
                    ("workplane", "work-plane"),
                    ("level", "plan-view"),
                ],
                ButtonSize::Small,
            ),
            of(
                Message {
                    message_id: "ab-group-in-place-together",
                },
                &[
                    ("void", "body-cut"),
                    ("solid", "body-add"),
                    ("cut", "opening-vertical"),
                    ("join", "link"),
                    ("separate", "group-separate"),
                ],
                ButtonSize::Small,
            ),
            of(
                Message {
                    message_id: "ab-group-in-place-edit",
                },
                &[
                    ("outline", "edit"),
                    ("move", "move"),
                    ("rotate", "rotate"),
                    ("mirror", "mirror"),
                    ("delete", "delete"),
                ],
                ButtonSize::Small,
            ),
        ],
        context: Some(ContextProbe(Arc::new(|_, tab| {
            crate::in_place::active(tab)
        }))),
    }
}

/// The Calculations tab: what the building needs and uses, worked out from the model.
#[allow(clippy::too_many_lines, reason = "one entry per button")]
pub(super) fn calculations_tab() -> CommandTab {
    CommandTab {
        label: Message {
            message_id: "ab-tab-calculations",
        }
        .message_id
        .to_owned(),
        groups: vec![
            group(
                Message {
                    message_id: "ab-group-energy",
                },
                vec![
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
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-water-gas",
                },
                vec![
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
                            message_id: "ab-tool-radiators",
                        },
                        Some(Message {
                            message_id: "ab-tool-radiators-hint",
                        }),
                        "radiators",
                        "radiator",
                        ButtonSize::Large,
                    ),
                    icon_button(
                        Message {
                            message_id: "ab-tool-ventilation",
                        },
                        Some(Message {
                            message_id: "ab-tool-ventilation-hint",
                        }),
                        "ventilation",
                        "ventilation",
                        ButtonSize::Large,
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
                        ButtonSize::Large,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-safety",
                },
                vec![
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
                            message_id: "ab-tool-low-voltage",
                        },
                        Some(Message {
                            message_id: "ab-tool-low-voltage-hint",
                        }),
                        "lowvoltage",
                        "low-voltage",
                        ButtonSize::Large,
                    ),
                ],
            ),
            group(
                Message {
                    message_id: "ab-group-use",
                },
                vec![
                    icon_button(
                        Message {
                            message_id: "ab-tool-vehicle",
                        },
                        Some(Message {
                            message_id: "ab-tool-vehicle-hint",
                        }),
                        "vehicle",
                        "vehicle-way",
                        ButtonSize::Large,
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
                        ButtonSize::Large,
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
                ],
            ),
        ],
        context: None,
    }
}
