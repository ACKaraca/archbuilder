//! The ArchBuilder desktop application (wiring only): the ArchBuilder type set and commands in the
//! windowed shell of `arc-app`. The outliner shows the project, site, building, storeys and the
//! walls of each storey, the property grid edits names, elevations and the fields of a wall
//! through the commands, and the viewport draws each level as a horizontal reference plane, with
//! its name and elevation as a label that faces the screen, and each wall as a shaded solid. The
//! wall tool ([`wall_tool`], [`interaction`]) places chains of walls with the pointer or typed
//! coordinates, the floor tool ([`floor_tool`]) makes floors from picked walls or a sketch, and the insert tool ([`insert_tool`]) places doors and windows in walls. The binary builds this product and starts the event loop; tests drive the same
//! product headless.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use arc_app::product::{
    Entry, Extractor, FileType, PathDialog, PathFilter, PathMode, Product, ProductBuilder,
};
use arc_app::settings::{Scope, Setting, SettingType, SettingValue};
use arc_app::shell::{
    self, CommandLinePanel, InitialView, OverlayProbe, ShellConfig, WorkPlaneProbe,
};
use arc_base::{Error, Result};
use arc_command::Clock;
use arc_doc::package::LockOwner;
use arc_gpu::extract;
use arc_ui::{Axis, Binding, Dock, DockLayout, Menu, MenuItem};
use archbuilder_commands::edit;
use archbuilder_commands::floor::{FLOOR_ADD_HOLE, FLOOR_CREATE};
use archbuilder_commands::insert::{
    DOOR_PLACE, INSERT_FLIP_FACING, INSERT_FLIP_HAND, WINDOW_PLACE,
};
use archbuilder_commands::modify::{
    CLIPBOARD_PASTE, CLIPBOARD_PASTE_TO_STOREY, MODIFY_COPY, MODIFY_MIRROR, MODIFY_MOVE,
    MODIFY_ROTATE,
};
use archbuilder_commands::roof::{ROOF_CREATE, WALL_ATTACH_TOP, WALL_DETACH_TOP};
use archbuilder_commands::room::{ROOM_PLACE, ROOM_PLACE_ALL};
use archbuilder_commands::stair::STAIR_CREATE;
use archbuilder_commands::structure::{
    OBJECT_SELECT, PROJECT_NEW, STOREY_ADD, STOREY_ADD_BASEMENT, STOREY_DELETE,
};
use archbuilder_commands::wall::{OBJECT_DELETE, WALL_CREATE};
use archbuilder_model::types::{DOOR, FLOOR, LEVEL, ROOF, STAIR, WALL, WINDOW};

mod acoustics_window;
pub mod annotation_tool;
pub mod annotation_view;
mod arcade_window;
pub mod assist;
mod bilingual_window;
mod bridges_window;
mod cabinet_window;
mod cable_window;
pub mod ceiling_view;
pub mod chrome;
pub mod circ_types;
pub mod clash_window;
pub mod clipboard;
mod cloud_view;
pub mod color_legend;
mod comfort_window;
mod compare_window;
pub mod component_picker;
pub mod corner_tool;
pub mod datum_tool;
pub mod datum_view;
pub mod detail_picker;
mod detail_window;
pub mod direct;
mod display_dialog;
mod drainage_window;
mod egress_window;
mod electric_window;
mod envelope_window;
mod escape_window;
pub mod extract_ceiling;
pub mod extract_circulation;
pub mod extract_component;
pub mod extract_datum;
pub mod extract_floor;
pub mod extract_floor_edge;
pub mod extract_foreign;
pub mod extract_insert;
pub mod extract_level;
pub mod extract_model_view;
pub mod extract_roof;
pub mod extract_roof_extrusion;
pub mod extract_roof_parts;
pub mod extract_run;
pub mod extract_spaces;
pub mod extract_stair;
pub mod extract_structure;
pub mod extract_topo;
pub mod extract_view;
pub mod extract_wall;
mod face_tool;
pub mod family_editor;
mod film_window;
mod filter_editor;
pub mod find_window;
mod finish;
pub mod fire_water_window;
pub mod floor_sketch;
pub mod floor_tool;
mod frame_window;
mod free_window;
mod furnish_window;
mod gas_window;
pub mod geometry_tools;
mod graph_window;
pub mod graphics_panel;
mod hardware_window;
mod hearth_window;
mod heating_window;
mod ifc_choice_window;
mod ifc_data_window;
pub mod in_place;
mod in_place_window;
pub mod insert_tool;
pub mod interaction;
pub mod issue_panel;
pub mod kept;
mod key_table_window;
mod keynote_window;
mod kitchen_window;
pub mod labels;
mod landscape_window;
mod lateral_window;
mod lettering_window;
mod library_window;
mod lightning_window;
pub mod line_tool;
mod low_voltage_window;
mod macro_window;
mod maintenance_window;
pub mod masonry_window;
mod match_window;
mod material_browser;
mod material_panel;
pub mod menu;
pub mod modify_tool;
mod numbering_window;
pub mod opening_view;
pub mod outliner;
pub mod overlap_view;
mod payment_window;
mod performance_window;
mod permit_window;
pub mod phase_panel;
mod photo;
pub mod picker;
pub mod plan_state;
mod plane_window;
mod plant_room_window;
mod precast_window;
mod presentation_panel;
mod pressure_window;
mod price_window;
mod printer;
mod programme_window;
pub mod properties;
mod publish_window;
mod radiator_window;
pub mod ramp_view;
mod range_window;
mod rebar_window;
mod register_window;
mod results_window;
pub mod roof_view;
pub mod room_tool;
pub mod room_view;
pub mod running;
mod sash_panel;
mod scan_window;
pub mod schedule_panel;
mod schedule_settings;
mod seating_window;
pub mod section_view;
pub mod selection;
pub mod settings_panel;
pub mod sheet_edit;
pub mod sheet_panel;
pub mod shortcuts;
mod site_window;
pub mod snap;
mod solar_window;
pub mod stair_tool;
pub mod stair_view;
mod stair_window;
mod style_menu;
mod sun_path;
mod survey_window;
mod switch_window;
mod targets_window;
mod tiling_window;
pub mod title_block_panel;
pub mod tool_type;
mod traffic_window;
pub mod type_panel;
mod typical_window;
pub mod vehicle_window;
mod ventilation_window;
mod versions;
pub mod view_bar;
mod view_rows;
pub mod view_tabs;
pub mod view_tint;
pub mod viewport_panel;
pub mod visibility;
pub mod wall_tool;
pub mod warnings_panel;
mod worked;

/// The viewport panel.
pub const VIEWPORT: &str = "archbuilder.viewport";
/// The property grid.
pub const PROPERTIES: &str = "archbuilder.properties";
/// The outliner.
pub const OUTLINER: &str = "archbuilder.outliner";
/// The command line.
pub const COMMAND_LINE: &str = "archbuilder.command_line";
/// The settings panel.
pub const SETTINGS: &str = "archbuilder.settings";
/// The type editor.
pub const TYPES: &str = "archbuilder.types";
/// The visibility and graphics panel of the open view.
pub const GRAPHICS: &str = "archbuilder.graphics";
/// The warnings panel.
pub const WARNINGS: &str = "archbuilder.warnings";
/// The schedule panel.
pub const SCHEDULES: &str = "archbuilder.schedules";
/// The materials panel.
pub const MATERIALS: &str = "archbuilder.materials";
/// The identifier of the coordination issues panel.
pub const ISSUES: &str = "archbuilder.issues";
/// The identifier of the phases panel.
pub const PHASES: &str = "archbuilder.phases";
/// The assistance panel.
pub const ASSIST: &str = "archbuilder.assist";
/// The family editor panel.
pub const FAMILY_EDITOR: &str = "archbuilder.family_editor";

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const TITLE: Message = Message {
    message_id: "ab-title",
};
const MENU_STRUCTURE: Message = Message {
    message_id: "ab-menu-structure",
};
const MENU_MODIFY: Message = Message {
    message_id: "ab-menu-modify",
};
const SHORTCUTS_EXPORT_TITLE: Message = Message {
    message_id: "ab-shortcuts-export-title",
};
const SHORTCUTS_IMPORT_TITLE: Message = Message {
    message_id: "ab-shortcuts-import-title",
};
const MENU_EXPORT: Message = Message {
    message_id: "ab-menu-export",
};
const MENU_IMPORT: Message = Message {
    message_id: "ab-menu-import",
};

fn entry(id: &str, label: Message, make: fn() -> Box<dyn shell::Panel>) -> Entry {
    Entry {
        id: id.into(),
        message_id: label.message_id.into(),
        factory: Arc::new(make),
    }
}

const TEMPLATE_TITLE: Message = Message {
    message_id: "ab-template-title",
};
const TRANSFER_STANDARDS_TITLE: Message = Message {
    message_id: "ab-transfer-standards-title",
};

const EXPORT_IFC_TITLE: Message = Message {
    message_id: "ab-export-ifc-title",
};

const IMPORT_IFC_TITLE: Message = Message {
    message_id: "ab-import-ifc-title",
};

/// The open dialog of File > Import > IFC.
fn import_ifc_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: IMPORT_IFC_TITLE.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-import-ifc-filter".into(),
            extensions: vec!["ifc".into(), "ifczip".into()],
        }],
        default_name: None,
    }
}

/// The open dialog of the requirements check.
fn ids_dialog() -> PathDialog {
    let title = Message {
        message_id: "ab-ids-open-title",
    };
    PathDialog {
        mode: PathMode::Open,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-ids-filter".into(),
            extensions: vec!["ids".into()],
        }],
        default_name: None,
    }
}

/// The open dialog of the model comparison.
fn compare_dialog() -> PathDialog {
    let title = Message {
        message_id: "ab-compare-open-title",
    };
    PathDialog {
        mode: PathMode::Open,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-compare-filter".into(),
            extensions: vec!["archb".into()],
        }],
        default_name: None,
    }
}

/// The save dialog of the COBie export.
fn cobie_dialog() -> PathDialog {
    let title = Message {
        message_id: "ab-cobie-save-title",
    };
    PathDialog {
        mode: PathMode::Save,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-cobie-filter".into(),
            extensions: vec!["xlsx".into()],
        }],
        default_name: Some("cobie.xlsx".into()),
    }
}

/// The save dialog of the gbXML export.
fn gbxml_dialog() -> PathDialog {
    let title = Message {
        message_id: "ab-gbxml-save-title",
    };
    PathDialog {
        mode: PathMode::Save,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-gbxml-filter".into(),
            extensions: vec!["xml".into()],
        }],
        default_name: Some("energy.xml".into()),
    }
}

/// The dialogs of the BCF buttons.
fn bcf_dialog(mode: PathMode) -> PathDialog {
    let title = if mode == PathMode::Save {
        Message {
            message_id: "ab-bcf-save-title",
        }
    } else {
        Message {
            message_id: "ab-bcf-open-title",
        }
    };
    PathDialog {
        default_name: (mode == PathMode::Save).then(|| "{document}.bcf".into()),
        mode,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-bcf-filter".into(),
            extensions: vec!["bcf".into(), "bcfzip".into()],
        }],
    }
}

/// The open dialog of the link button.
fn link_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: Message {
            message_id: "ab-link-add-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: "ab-link-filter".into(),
            extensions: ["archb", "ifc"]
                .into_iter()
                .chain(archbuilder_io::cloud::EXTENSIONS)
                .chain(archbuilder_io::model_file::EXTENSIONS)
                .chain(archbuilder_io::map_file::EXTENSIONS)
                .map(Into::into)
                .collect(),
        }],
        default_name: None,
    }
}

/// The open dialog of the underlay button.
fn underlay_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: Message {
            message_id: "ab-underlay-add-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: "ab-underlay-filter".into(),
            extensions: ["dxf", "dwg", "png", "jpg", "jpeg", "pdf"]
                .map(Into::into)
                .into(),
        }],
        default_name: None,
    }
}

/// The open dialog of a file put on a sheet.
fn sheet_file_dialog() -> PathDialog {
    PathDialog {
        title: Message {
            message_id: "ab-sheet-import-title",
        }
        .message_id
        .into(),
        ..underlay_dialog()
    }
}

const LOGO_TITLE: Message = Message {
    message_id: "ab-title-block-logo-title",
};

/// The dialog that asks for the picture of a material.
fn picture_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: Message {
            message_id: "ab-material-picture-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-material-picture-filter",
            }
            .message_id
            .into(),
            extensions: ["png", "jpg", "jpeg"].map(Into::into).into(),
        }],
        default_name: None,
    }
}

/// The dialogs of the export and import of materials.
fn materials_dialog(mode: PathMode) -> PathDialog {
    let save = mode == PathMode::Save;
    let title = if save {
        Message {
            message_id: "ab-materials-export-title",
        }
    } else {
        Message {
            message_id: "ab-materials-import-title",
        }
    };
    PathDialog {
        default_name: save.then(|| "materials.archbmat".into()),
        mode,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-materials-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["archbmat".into()],
        }],
    }
}

/// The save dialog of picture.
fn save_picture_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-film-picture-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-film-picture-filter",
            }
            .message_id
            .into(),
            extensions: ["png", "jpg"].map(Into::into).into(),
        }],
        default_name: Some("{document}.png".into()),
    }
}

/// The save dialog of the page for the browser.
fn save_presentation_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-film-page-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-film-page-filter",
            }
            .message_id
            .into(),
            extensions: ["html"].map(Into::into).into(),
        }],
        default_name: Some("{document}.html".into()),
    }
}

/// The save dialog of video.
fn save_video_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-film-video-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-film-video-filter",
            }
            .message_id
            .into(),
            extensions: vec!["avi".into()],
        }],
        default_name: Some("{document}.avi".into()),
    }
}

/// The save dialog of File > Export > IFC.
fn export_ifc_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: EXPORT_IFC_TITLE.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-export-ifc-filter".into(),
            extensions: vec!["ifc".into()],
        }],
        default_name: Some("{document}.ifc".into()),
    }
}

/// The open dialog of the commands that read another document: the template of a new project and
/// the document standards are copied from.
fn document_dialog(title: &str) -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: title.into(),
        filters: vec![PathFilter {
            message_id: "ab-file-archb".into(),
            extensions: vec!["archb".into()],
        }],
        default_name: None,
    }
}

const FAMILY_LOAD_TITLE: Message = Message {
    message_id: "ab-family-load-title",
};

/// The open dialog of Manage > Load family: a family package or a document.
fn family_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: FAMILY_LOAD_TITLE.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-family-load-filter".into(),
            extensions: vec!["archbfam".into(), "archb".into()],
        }],
        default_name: None,
    }
}

const SVG_TITLE: Message = Message {
    message_id: "ab-svg-title",
};
const SVG_FILTER: Message = Message {
    message_id: "ab-svg-filter",
};

const PUBLISH_PDF_TITLE: Message = Message {
    message_id: "ab-publish-pdf-title",
};

/// The save dialog of Publish PDF: every sheet of the project, or the one the command names.
fn publish_pdf_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: PUBLISH_PDF_TITLE.message_id.into(),
        filters: vec![PathFilter {
            message_id: "ab-publish-pdf-filter".into(),
            extensions: vec!["pdf".into()],
        }],
        default_name: Some("{document}.pdf".into()),
    }
}

const PUBLISH_DXF_TITLE: Message = Message {
    message_id: "ab-publish-dxf-title",
};

const PUBLISH_DWG_TITLE: Message = Message {
    message_id: "ab-publish-dwg-title",
};

const PUBLISH_PACKAGE_TITLE: Message = Message {
    message_id: "ab-publish-package-title",
};

/// The save dialog of File > Export > DXF or DWG: the plan view that is shown, or the sheet the
/// command names.
fn publish_cad_dialog(title: &Message, filter: &Message, extension: &str) -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: title.message_id.into(),
        filters: vec![PathFilter {
            message_id: filter.message_id.into(),
            extensions: vec![extension.into()],
        }],
        default_name: Some(format!("{{document}}.{extension}")),
    }
}

const EXPORT_MESH_TITLE: Message = Message {
    message_id: "ab-export-mesh-title",
};

/// The save dialog of Export mesh: the extension the person picks or types names the format.
fn export_mesh_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: EXPORT_MESH_TITLE.message_id.into(),
        filters: vec![
            PathFilter {
                message_id: "ab-export-mesh-filter-obj".into(),
                extensions: vec!["obj".into()],
            },
            PathFilter {
                message_id: "ab-export-mesh-filter-stl".into(),
                extensions: vec!["stl".into()],
            },
            PathFilter {
                message_id: "ab-export-mesh-filter-gltf".into(),
                extensions: vec!["gltf".into()],
            },
            PathFilter {
                message_id: "ab-export-mesh-filter-glb".into(),
                extensions: vec!["glb".into()],
            },
            PathFilter {
                message_id: "ab-export-mesh-filter-step".into(),
                extensions: vec!["step".into(), "stp".into()],
            },
            PathFilter {
                message_id: "ab-export-mesh-filter-usd".into(),
                extensions: vec!["usda".into()],
            },
        ],
        default_name: Some("{document}.obj".into()),
    }
}

const XLSX_TITLE: Message = Message {
    message_id: "ab-xlsx-title",
};
const XLSX_FILTER: Message = Message {
    message_id: "ab-xlsx-filter",
};

/// The dialog of the shortcut file commands: a JSON file.
fn shortcuts_dialog(mode: PathMode, title: &str) -> PathDialog {
    PathDialog {
        mode,
        title: title.into(),
        filters: vec![PathFilter {
            message_id: "ab-shortcuts-filter".into(),
            extensions: vec!["json".into()],
        }],
        default_name: Some("archbuilder-shortcuts.json".into()),
    }
}

/// The settings of the application: the typed shortcuts, snapping and the fine grid step.
fn register_settings(builder: &mut ProductBuilder) -> Result<()> {
    builder.setting(Setting {
        key: shortcuts::SETTING,
        ty: SettingType::Text,
        default: SettingValue::Text(String::new()),
        scope: Scope::User,
        message_id: "ab-setting-shortcuts",
    })?;
    builder.setting(Setting {
        key: interaction::SNAP_SETTING,
        ty: SettingType::Bool,
        default: SettingValue::Bool(true),
        scope: Scope::User,
        message_id: "ab-setting-snap-enabled",
    })?;
    builder.setting(Setting {
        key: interaction::GRID_SETTING,
        ty: SettingType::Int { min: 1, max: 1000 },
        default: SettingValue::Int(10),
        scope: Scope::User,
        message_id: "ab-setting-snap-grid",
    })?;
    assist::register(builder)
}

fn xlsx_dialog(mode: PathMode) -> PathDialog {
    let save = mode == PathMode::Save;
    let open_title = Message {
        message_id: "ab-xlsx-open-title",
    };
    PathDialog {
        mode,
        title: if save { &XLSX_TITLE } else { &open_title }
            .message_id
            .into(),
        filters: vec![PathFilter {
            message_id: XLSX_FILTER.message_id.into(),
            extensions: vec!["xlsx".into()],
        }],
        default_name: save.then(|| "schedule.xlsx".into()),
    }
}

fn keynote_dialog(mode: PathMode) -> PathDialog {
    PathDialog {
        mode,
        title: Message {
            message_id: "ab-keynotes-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-keynotes-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["txt".into()],
        }],
        default_name: (mode == PathMode::Save).then(|| "keynotes.txt".into()),
    }
}

fn light_dialog() -> PathDialog {
    PathDialog {
        title: Message {
            message_id: "ab-light-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-light-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["ies".into(), "ldt".into()],
        }],
        ..weather_dialog()
    }
}

fn weather_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: Message {
            message_id: "ab-weather-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-weather-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["epw".into()],
        }],
        default_name: None,
    }
}

fn price_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: Message {
            message_id: "ab-price-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-price-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["xlsx".into(), "csv".into(), "txt".into()],
        }],
        default_name: None,
    }
}

fn terrain_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Open,
        title: Message {
            message_id: "ab-terrain-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-terrain-file-filter",
            }
            .message_id
            .into(),
            extensions: ["csv", "txt", "xyz"]
                .into_iter()
                .chain(archbuilder_commands::height_file::EXTENSIONS)
                .map(Into::into)
                .collect(),
        }],
        default_name: None,
    }
}

/// The save dialog of the heat insulation report.
fn insulation_dialog() -> PathDialog {
    PathDialog {
        title: Message {
            message_id: "ab-insulation-file-title",
        }
        .message_id
        .into(),
        ..save_presentation_dialog()
    }
}

fn cables_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-cables-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-cables-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["csv".into()],
        }],
        default_name: Some("{document}.csv".into()),
    }
}

fn steel_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-steel-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-steel-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["zip".into()],
        }],
        default_name: Some("{document}-steel.zip".into()),
    }
}

fn labels_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-labels-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-labels-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["html".into()],
        }],
        default_name: Some("{document}-labels.html".into()),
    }
}

fn precast_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-precast-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-precast-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["zip".into()],
        }],
        default_name: Some("{document}-panels.zip".into()),
    }
}

fn cuts_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-cuts-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-cuts-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["csv".into()],
        }],
        default_name: Some("{document}-cuts.csv".into()),
    }
}

fn signs_dialog() -> PathDialog {
    PathDialog {
        title: Message {
            message_id: "ab-signs-file-title",
        }
        .message_id
        .into(),
        default_name: Some("{document}-signs.csv".into()),
        ..cuts_dialog()
    }
}

fn bvbs_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-bvbs-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-bvbs-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["abs".into()],
        }],
        default_name: Some("{document}.abs".into()),
    }
}

fn setout_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-setout-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-setout-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["csv".into()],
        }],
        default_name: Some("{document}.csv".into()),
    }
}

fn hardware_dialog() -> PathDialog {
    PathDialog {
        title: Message {
            message_id: "ab-hardware-file-title",
        }
        .message_id
        .into(),
        ..programme_dialog()
    }
}

fn programme_dialog() -> PathDialog {
    PathDialog {
        mode: PathMode::Save,
        title: Message {
            message_id: "ab-programme-file-title",
        }
        .message_id
        .into(),
        filters: vec![PathFilter {
            message_id: Message {
                message_id: "ab-programme-file-filter",
            }
            .message_id
            .into(),
            extensions: vec!["csv".into()],
        }],
        default_name: Some("{document}.csv".into()),
    }
}

/// The dialogs of the schedules, the keynotes, the prices, the weather and the lamps.
fn table_dialogs() -> [(&'static str, PathDialog); 10] {
    use archbuilder_io::keynote::{KEYNOTE_EXPORT, KEYNOTE_IMPORT};
    use archbuilder_io::xlsx::{SCHEDULE_EXPORT_XLSX, SCHEDULE_IMPORT_XLSX};
    [
        (
            archbuilder_commands::programme::PROGRAMME_EXPORT,
            programme_dialog(),
        ),
        (
            archbuilder_commands::hardware::HARDWARE_EXPORT,
            hardware_dialog(),
        ),
        (SCHEDULE_EXPORT_XLSX, xlsx_dialog(PathMode::Save)),
        (SCHEDULE_IMPORT_XLSX, xlsx_dialog(PathMode::Open)),
        (
            archbuilder_io::register_book::REGISTER_EXPORT,
            xlsx_dialog(PathMode::Save),
        ),
        (KEYNOTE_EXPORT, keynote_dialog(PathMode::Save)),
        (KEYNOTE_IMPORT, keynote_dialog(PathMode::Open)),
        (
            archbuilder_io::price_list::PRICE_LIST_IMPORT,
            price_dialog(),
        ),
        (archbuilder_io::weather::WEATHER_IMPORT, weather_dialog()),
        (archbuilder_io::light::LIGHT_READ_FILE, light_dialog()),
    ]
}

fn publish_package_dialog() -> PathDialog {
    PathDialog {
        title: PUBLISH_PACKAGE_TITLE.message_id.into(),
        ..publish_pdf_dialog()
    }
}

fn logo_dialog() -> PathDialog {
    PathDialog {
        title: LOGO_TITLE.message_id.into(),
        ..picture_dialog()
    }
}

/// The commands that take a file, each with the dialog that asks for it. A menu entry, a button or
/// the bare command name opens the dialog; without one, or when it is cancelled, the history says
/// how to type the path.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one entry per command")]
pub fn path_dialogs() -> Vec<(&'static str, PathDialog)> {
    let mut out = Vec::new();
    let mut add = |command, dialog| out.push((command, dialog));
    // File > Export > IFC asks for the file in a save dialog that starts with the document's name.
    add(archbuilder_io::command::EXPORT_IFC, export_ifc_dialog());
    add(archbuilder_io::import::IMPORT_IFC, import_ifc_dialog());
    add(archbuilder_io::import::IFC_CONTENTS, import_ifc_dialog());
    add(archbuilder_io::link::LINK_ADD, link_dialog());
    add(archbuilder_io::underlay::UNDERLAY_ADD, underlay_dialog());
    add(archbuilder_io::underlay::SHEET_IMPORT, sheet_file_dialog());
    add(
        archbuilder_commands::site::TERRAIN_IMPORT_POINTS,
        terrain_dialog(),
    );
    add(archbuilder_commands::setout::EXPORT_SETOUT, setout_dialog());
    add(archbuilder_commands::cable::EXPORT_CABLES, cables_dialog());
    add(archbuilder_io::steel_file::EXPORT_STEEL, steel_dialog());
    add(
        archbuilder_io::precast_file::EXPORT_PRECAST,
        precast_dialog(),
    );
    add(archbuilder_io::labels::EXPORT_LABELS, labels_dialog());
    add(archbuilder_commands::bvbs::EXPORT_BVBS, bvbs_dialog());
    add(
        archbuilder_commands::casework::CABINET_EXPORT,
        cuts_dialog(),
    );
    add(archbuilder_commands::lettering::SIGN_EXPORT, signs_dialog());
    add(
        archbuilder_io::material::MATERIAL_SET_PICTURE,
        picture_dialog(),
    );
    add(
        archbuilder_io::material::MATERIAL_EXPORT,
        materials_dialog(PathMode::Save),
    );
    add(
        archbuilder_io::material::MATERIAL_IMPORT,
        materials_dialog(PathMode::Open),
    );
    add(
        archbuilder_io::title_block::TITLE_BLOCK_SET_LOGO,
        logo_dialog(),
    );
    add(archbuilder_io::picture::SAVE_IMAGE, save_picture_dialog());
    add(archbuilder_io::picture::SAVE_VIDEO, save_video_dialog());
    add(
        archbuilder_io::picture::SAVE_PRESENTATION,
        save_presentation_dialog(),
    );
    add(
        archbuilder_io::insulation_page::SAVE_REPORT,
        insulation_dialog(),
    );
    add(archbuilder_io::issue::ISSUE_FROM_IDS, ids_dialog());
    add(
        archbuilder_io::ids::EXPORT_IDS,
        PathDialog {
            mode: PathMode::Save,
            title: Message {
                message_id: "ab-ids-save-title",
            }
            .message_id
            .into(),
            default_name: Some("{document}.ids".into()),
            ..ids_dialog()
        },
    );
    add(archbuilder_io::compare::COMPARE, compare_dialog());
    add(archbuilder_io::issue::ISSUE_FROM_COMPARE, compare_dialog());
    add(archbuilder_io::cobie::EXPORT_COBIE, cobie_dialog());
    add(archbuilder_io::gbxml::EXPORT_GBXML, gbxml_dialog());
    add(
        archbuilder_io::issue::EXPORT_BCF,
        bcf_dialog(PathMode::Save),
    );
    add(
        archbuilder_io::issue::IMPORT_BCF,
        bcf_dialog(PathMode::Open),
    );
    add(archbuilder_io::command::EXPORT_MESH, export_mesh_dialog());
    add(archbuilder_io::publish::PUBLISH_PDF, publish_pdf_dialog());
    add(
        archbuilder_io::package::PUBLISH_PACKAGE,
        publish_package_dialog(),
    );
    add(
        archbuilder_io::publish::EXPORT_SVG,
        PathDialog {
            mode: PathMode::Save,
            title: SVG_TITLE.message_id.into(),
            filters: vec![PathFilter {
                message_id: SVG_FILTER.message_id.into(),
                extensions: vec!["svg".into()],
            }],
            default_name: Some("{document}.svg".into()),
        },
    );
    add(
        archbuilder_io::publish_dxf::PUBLISH_DXF,
        publish_cad_dialog(
            &PUBLISH_DXF_TITLE,
            &Message {
                message_id: "ab-publish-dxf-filter",
            },
            "dxf",
        ),
    );
    add(
        archbuilder_io::publish_dxf::PUBLISH_DWG,
        publish_cad_dialog(
            &PUBLISH_DWG_TITLE,
            &Message {
                message_id: "ab-publish-dwg-filter",
            },
            "dwg",
        ),
    );
    // The shortcut table goes to and comes from a small JSON file.
    add(
        archbuilder_io::command::EXPORT_SHORTCUTS,
        shortcuts_dialog(PathMode::Save, SHORTCUTS_EXPORT_TITLE.message_id),
    );
    add(
        archbuilder_io::command::IMPORT_SHORTCUTS,
        shortcuts_dialog(PathMode::Open, SHORTCUTS_IMPORT_TITLE.message_id),
    );
    // The workbook of a schedule is saved where the person says, and read again once changed.
    for (command, dialog) in table_dialogs() {
        add(command, dialog);
    }
    // A template and the document standards come from are chosen in an open dialog.
    add(
        archbuilder_io::standards::NEW_FROM_TEMPLATE,
        document_dialog(TEMPLATE_TITLE.message_id),
    );
    add(
        archbuilder_io::standards::TRANSFER_STANDARDS,
        document_dialog(TRANSFER_STANDARDS_TITLE.message_id),
    );
    // Architecture > Component and Manage > Load family ask for the file in an open dialog.
    add(
        archbuilder_commands::family_project::FAMILY_LOAD,
        family_dialog(),
    );
    out
}

/// The first of the environment variables that is set, or `fallback`.
#[must_use]
pub fn env(names: &[&str], fallback: &str) -> String {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| fallback.to_owned())
}

/// The per-user data directory: `ARCHBUILDER_DATA`, else the platform's application data
/// directory with `archbuilder` appended.
#[must_use]
pub fn data_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("ARCHBUILDER_DATA")
        && !dir.is_empty()
    {
        return std::path::PathBuf::from(dir);
    }
    let base = if cfg!(target_os = "windows") {
        std::path::PathBuf::from(env(&["APPDATA"], "."))
    } else if cfg!(target_os = "macos") {
        std::path::PathBuf::from(env(&["HOME"], ".")).join("Library/Application Support")
    } else {
        std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|v| !v.is_empty())
            .map_or_else(
                || std::path::PathBuf::from(env(&["HOME"], ".")).join(".local/share"),
                std::path::PathBuf::from,
            )
    };
    base.join("archbuilder")
}

/// The product of the application: the type set and commands of `archbuilder-commands`, the shell
/// commands and settings, the `archb` package, four panels and the level extractor.
///
/// # Errors
/// The registries' errors; none occur for this set.
pub fn product(clock: Arc<dyn Clock>, owner: LockOwner) -> Result<Product> {
    product_with(clock, owner, Notices::default())
}

/// Lines of the start-up that the first window shows in its history, such as a file named on the
/// command line that could not be opened. The first document tab takes them.
pub type Notices = Arc<std::sync::Mutex<Vec<String>>>;

/// Where this build sends usage data to, if a person allows it: the address that was in the
/// environment when it was built. Builds from the source have none, so they neither ask nor send.
pub const USAGE_RECEIVER: Option<&str> = option_env!("ARCHBUILDER_USAGE_RECEIVER");

/// [`product`] whose first tab shows `notices`.
///
/// # Errors
/// As [`product`].
#[allow(clippy::too_many_lines, reason = "one registration after another")]
pub fn product_with(clock: Arc<dyn Clock>, owner: LockOwner, notices: Notices) -> Result<Product> {
    let mut builder = ProductBuilder::new("archbuilder", env!("CARGO_PKG_VERSION"))
        .with_types(archbuilder_commands::types()?)
        .with_commands(archbuilder_commands::registry()?);
    arc_app::commands::register(builder.commands_mut())?;
    archbuilder_io::register(builder.commands_mut())?;
    let seed = Arc::new(AtomicU64::new(clock.now_unix_millis()));
    builder.interaction(move || {
        let lines = notices
            .lock()
            .map(|mut n| std::mem::take(&mut *n))
            .unwrap_or_default();
        Box::new(interaction::WallInteraction::new(&seed).with_notices(lines))
    });
    // A wall's solid derives from the elevation of its storey's level: a change of the level or
    // the storey extracts the storey's walls again.
    builder.extraction_dependents(|snapshot, changes| {
        let mut out = extract_wall::dependents(snapshot, changes);
        out.extend(extract_floor::dependents(snapshot, changes));
        out.extend(extract_stair::dependents(snapshot, changes));
        out.extend(extract_circulation::dependents(snapshot, changes));
        out.extend(extract_roof::dependents(snapshot, changes));
        out.extend(extract_ceiling::dependents(snapshot, changes));
        out.extend(extract_floor_edge::dependents(snapshot, changes));
        out.extend(extract_roof_parts::dependents(snapshot, changes));
        out.extend(extract_run::dependents(snapshot, changes));
        out.extend(extract_roof_extrusion::dependents(snapshot, changes));
        out.extend(extract_datum::dependents(snapshot, changes));
        out.extend(extract_level::dependents(snapshot, changes));
        out.extend(extract_view::dependents(snapshot, changes));
        out.extend(extract_spaces::dependents(snapshot, changes));
        out.extend(extract_topo::dependents(snapshot, changes));
        out.extend(extract_component::dependents(snapshot, changes));
        out.extend(extract_structure::dependents(snapshot, changes));
        out.extend(material_panel::dependents(snapshot, changes));
        out.sort_unstable();
        out.dedup();
        out
    });
    shell::prefs::register_settings(&mut builder)?;
    register_settings(&mut builder)?;
    // Only a build that knows a receiver has something to allow.
    if arc_app::telemetry::is_available() {
        arc_app::telemetry::register_settings(&mut builder)?;
    }
    for (command, dialog) in path_dialogs() {
        builder.path_dialog(command, dialog);
    }
    builder.package_extension("archb");
    // A new document is created with its project in one step: the starting content is no undo
    // step, and the document saves like any other.
    builder.new_document_command(PROJECT_NEW);
    builder.file_type(FileType {
        extension: "archb".into(),
        message_id: "ab-file-archb".into(),
        open: true,
        save: true,
    })?;
    let panels = [
        entry(
            VIEWPORT,
            Message {
                message_id: "ab-panel-viewport",
            },
            || {
                // A click in the viewport selects through the product's command, so a level
                // outline selects its storey.
                shell::panel(viewport_panel::HeaderViewport::new(OBJECT_SELECT))
            },
        ),
        entry(
            PROPERTIES,
            Message {
                message_id: "ab-panel-properties",
            },
            || shell::panel(properties::PropertiesPanel::default()),
        ),
        entry(
            OUTLINER,
            Message {
                message_id: "ab-panel-outliner",
            },
            || shell::panel(outliner::OutlinerPanel::default()),
        ),
        entry(
            TYPES,
            Message {
                message_id: "ab-panel-types",
            },
            || shell::panel(type_panel::TypePanel::default()),
        ),
        entry(
            FAMILY_EDITOR,
            Message {
                message_id: "ab-panel-family-editor",
            },
            || shell::panel(family_editor::FamilyEditorPanel::default()),
        ),
        entry(
            ASSIST,
            Message {
                message_id: "ab-panel-assist",
            },
            || shell::panel(assist::AssistPanel::default()),
        ),
        entry(
            SETTINGS,
            Message {
                message_id: "ab-panel-settings",
            },
            || shell::panel(settings_panel::SettingsPanel::default()),
        ),
        entry(
            GRAPHICS,
            Message {
                message_id: "ab-panel-graphics",
            },
            || shell::panel(graphics_panel::GraphicsPanel::default()),
        ),
        entry(
            WARNINGS,
            Message {
                message_id: "ab-panel-warnings",
            },
            || shell::panel(warnings_panel::WarningsPanel::default()),
        ),
        entry(
            MATERIALS,
            Message {
                message_id: "ab-panel-materials",
            },
            || shell::panel(material_panel::MaterialPanel::default()),
        ),
        entry(
            SCHEDULES,
            Message {
                message_id: "ab-panel-schedules",
            },
            || shell::panel(schedule_panel::SchedulePanel::default()),
        ),
        entry(
            ISSUES,
            Message {
                message_id: "ab-panel-issues",
            },
            || shell::panel(issue_panel::IssuePanel::default()),
        ),
        entry(
            PHASES,
            Message {
                message_id: "ab-panel-phases",
            },
            || shell::panel(phase_panel::PhasePanel::default()),
        ),
        entry(
            COMMAND_LINE,
            Message {
                message_id: "ab-panel-command-line",
            },
            || shell::panel(CommandLinePanel),
        ),
    ];
    for panel in panels {
        builder.panel(panel)?;
    }
    builder.extractor(Extractor {
        id: "archbuilder.level".into(),
        types: vec![LEVEL.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_level::extract_level(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.wall".into(),
        types: vec![WALL.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_wall::extract_wall(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.floor".into(),
        types: vec![FLOOR.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_floor::extract_floor(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.stair".into(),
        types: vec![STAIR.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_stair::extract_stair(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.ramp".into(),
        types: vec![archbuilder_model::types::RAMP.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_circulation::extract_ramp(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.railing".into(),
        types: vec![archbuilder_model::types::RAILING.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_circulation::extract_railing(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.roof".into(),
        types: vec![ROOF.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_roof::extract_roof(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.ceiling".into(),
        types: vec![archbuilder_model::types::CEILING.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_ceiling::extract_ceiling(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.roof_extrusion".into(),
        types: vec![archbuilder_model::types::ROOF_EXTRUSION.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_roof_extrusion::extract_roof_extrusion(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.floor_edge".into(),
        types: vec![archbuilder_model::types::FLOOR_EDGE.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_floor_edge::extract_floor_edge(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.roof_edge".into(),
        types: vec![archbuilder_model::types::ROOF_EDGE.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_roof_parts::extract_roof_edge(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.dormer".into(),
        types: vec![archbuilder_model::types::DORMER.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_roof_parts::extract_dormer(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.run".into(),
        types: vec![archbuilder_model::types::RUN.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_run::extract_run(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.elevator".into(),
        types: vec![archbuilder_model::types::ELEVATOR.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_roof_parts::extract_elevator(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.structure".into(),
        types: archbuilder_model::structural::KINDS
            .map(str::to_owned)
            .to_vec(),
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_structure::extract_structure(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.separation".into(),
        types: vec![archbuilder_model::types::SEPARATION.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_spaces::extract_separation(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.area".into(),
        types: vec![archbuilder_model::types::AREA.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_spaces::extract_area(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.mass".into(),
        types: vec![archbuilder_model::types::MASS.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_spaces::extract_mass(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.terrain".into(),
        types: vec![archbuilder_model::types::TERRAIN.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_topo::extract_terrain(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.site_region".into(),
        types: vec![archbuilder_model::types::SITE_REGION.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_topo::extract_region(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.site_line".into(),
        types: vec![
            archbuilder_model::types::PAD.to_owned(),
            archbuilder_model::types::PROPERTY_LINE.to_owned(),
        ],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_topo::extract_line(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.link".into(),
        types: vec![archbuilder_model::types::LINK.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            shell::extractor(|snapshot, object, cancel| {
                extract_topo::extract_link(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.shaft".into(),
        types: vec![archbuilder_model::types::SHAFT.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_ceiling::extract_shaft(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.grid".into(),
        types: vec![archbuilder_model::types::GRID.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_datum::extract_grid(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.reference_plane".into(),
        types: vec![archbuilder_model::types::REFERENCE_PLANE.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_datum::extract_reference_plane(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.work_plane".into(),
        types: vec![archbuilder_model::types::WORK_PLANE.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_datum::extract_work_plane(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.insert".into(),
        types: vec![
            DOOR.to_owned(),
            WINDOW.to_owned(),
            archbuilder_model::types::WALL_OPENING.to_owned(),
        ],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_insert::extract_insert(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.foreign_element".into(),
        types: vec![archbuilder_model::types::FOREIGN_ELEMENT.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_foreign::extract_foreign(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.component".into(),
        types: vec![archbuilder_model::types::COMPONENT.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_component::extract_component(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.plan_view".into(),
        // A storey stands for its default view while it has none of its own.
        types: vec![
            archbuilder_model::types::PLAN_VIEW.to_owned(),
            archbuilder_model::types::STOREY.to_owned(),
        ],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_view::extract_view(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.model_view".into(),
        types: vec![archbuilder_model::types::MODEL_VIEW.to_owned()],
        factory: Arc::new(|| -> extract::Extractor {
            view_tint::extractor(|snapshot, object, cancel| {
                extract_model_view::extract(snapshot, object, cancel)
            })
        }),
    })?;
    builder.extractor(Extractor {
        id: "archbuilder.versions".into(),
        types: vec![archbuilder_model::types::PROJECT.to_owned()],
        factory: Arc::new(|| -> extract::Extractor { Arc::new(versions::extract) }),
    })?;
    let product = builder.build(clock, owner)?;
    photo::keep_extractors(&product);
    Ok(product)
}

fn tabs(panels: &[&str]) -> Dock {
    Dock::Tabs {
        tabs: panels.iter().map(|p| (*p).to_owned()).collect(),
        active: 0,
    }
}

/// The menu bar: the shell's File and Edit menus, with an Export submenu in File, and the Structure
/// menu with the storey commands.
#[allow(clippy::too_many_lines, reason = "one entry per menu item")]
fn menu() -> Result<Menu> {
    let mut items = shell::default_menu()?.items().to_vec();
    // After Save As: File > Export > IFC.
    if let Some(MenuItem::Submenu { items: file, .. }) = items.first_mut() {
        let at = file
            .iter()
            .position(|i| matches!(i, MenuItem::Command { command } if command == arc_app::commands::FILE_SAVE_AS))
            .map_or(file.len(), |k| k + 1);
        // After New: File > New From Template.
        let after_new = file
            .iter()
            .position(|i| matches!(i, MenuItem::Command { command } if command == arc_app::commands::FILE_NEW))
            .map_or(0, |k| k + 1);
        file.insert(
            after_new,
            MenuItem::Command {
                command: archbuilder_io::standards::NEW_FROM_TEMPLATE.into(),
            },
        );
        file.insert(
            at + 1,
            MenuItem::Submenu {
                label: MENU_EXPORT.message_id.into(),
                items: [
                    archbuilder_io::command::EXPORT_IFC,
                    archbuilder_io::command::EXPORT_MESH,
                    archbuilder_io::publish::PUBLISH_PDF,
                    archbuilder_io::publish_dxf::PUBLISH_DXF,
                    archbuilder_io::publish_dxf::PUBLISH_DWG,
                    archbuilder_io::command::EXPORT_SHORTCUTS,
                ]
                .into_iter()
                .map(|c| MenuItem::Command { command: c.into() })
                .collect(),
            },
        );
        file.insert(
            at + 2,
            MenuItem::Submenu {
                label: MENU_IMPORT.message_id.into(),
                items: [
                    archbuilder_io::import::IMPORT_IFC,
                    archbuilder_io::command::IMPORT_SHORTCUTS,
                ]
                .into_iter()
                .map(|c| MenuItem::Command { command: c.into() })
                .collect(),
            },
        );
    }
    items.push(MenuItem::Submenu {
        label: MENU_STRUCTURE.message_id.into(),
        items: [
            STOREY_ADD,
            STOREY_ADD_BASEMENT,
            STOREY_DELETE,
            WALL_CREATE,
            DOOR_PLACE,
            WINDOW_PLACE,
            FLOOR_CREATE,
            FLOOR_ADD_HOLE,
            archbuilder_commands::floor::FLOOR_EDIT_BOUNDARY,
            ROOM_PLACE,
            ROOM_PLACE_ALL,
            STAIR_CREATE,
            ROOF_CREATE,
            archbuilder_commands::ceiling::CEILING_CREATE,
            archbuilder_commands::insert::OPENING_PLACE,
            archbuilder_commands::opening::SHAFT_CREATE,
            archbuilder_commands::opening::VERTICAL_OPENING_CREATE,
            WALL_ATTACH_TOP,
            WALL_DETACH_TOP,
            INSERT_FLIP_HAND,
            INSERT_FLIP_FACING,
        ]
        .into_iter()
        .map(|c| MenuItem::Command { command: c.into() })
        .collect(),
    });
    items.push(MenuItem::Submenu {
        label: MENU_MODIFY.message_id.into(),
        items: [
            MODIFY_MOVE,
            MODIFY_COPY,
            MODIFY_ROTATE,
            MODIFY_MIRROR,
            edit::MODIFY_ALIGN,
            edit::MODIFY_OFFSET,
            edit::MODIFY_TRIM,
            edit::MODIFY_TRIM_TO,
            edit::MODIFY_TRIM_MANY,
            edit::WALL_SPLIT,
            edit::WALL_MERGE,
            edit::MODIFY_ARRAY,
            edit::MODIFY_ARRAY_RADIAL,
            edit::ELEMENT_PIN,
            edit::ELEMENT_UNPIN,
            CLIPBOARD_PASTE,
            CLIPBOARD_PASTE_TO_STOREY,
            OBJECT_DELETE,
            archbuilder_commands::phase::ELEMENT_DEMOLISH,
        ]
        .into_iter()
        .map(|c| MenuItem::Command { command: c.into() })
        .collect(),
    });
    Menu::new(items)
}

/// The shell configuration: the project browser above the property grid on the left, the viewport
/// in the middle, the assistant on the right, the command line below; the menu bar and the command
/// tabs; key bindings for the file commands and Delete for the storey; the level labels and the
/// starting view. `seed` seeds the invocations (see [`ShellConfig::seed`]).
///
/// # Errors
/// None for this layout and menu; their validation errors otherwise.
#[allow(clippy::too_many_lines)]
pub fn config(seed: u64) -> Result<ShellConfig> {
    // A left column (project browser above the properties, types and settings), the viewport in
    // the middle and a short strip with the command line and the warnings below.
    let left = Dock::Split {
        axis: Axis::Vertical,
        fraction: 0.52,
        first: Box::new(tabs(&[OUTLINER])),
        second: Box::new(tabs(&[PROPERTIES, TYPES, MATERIALS])),
    };
    // The assistant stands beside the view: a conversation with previews is read, not glanced at.
    let top = Dock::Split {
        axis: Axis::Horizontal,
        fraction: 0.22,
        first: Box::new(left),
        second: Box::new(Dock::Split {
            axis: Axis::Horizontal,
            fraction: 0.69,
            first: Box::new(tabs(&[VIEWPORT])),
            second: Box::new(tabs(&[ASSIST])),
        }),
    };
    let root = Dock::Split {
        axis: Axis::Vertical,
        fraction: 0.76,
        first: Box::new(top),
        second: Box::new(tabs(&[
            COMMAND_LINE,
            WARNINGS,
            SCHEDULES,
            PHASES,
            ISSUES,
            GRAPHICS,
            // Here and not on the left, whose strip is too narrow for a fourth tab.
            SETTINGS,
        ])),
    };
    let binding = |keys: &str, command: &str| Binding {
        keys: keys.into(),
        command: command.into(),
    };
    Ok(ShellConfig {
        layout: DockLayout::new(root, Vec::new())?,
        menu: menu()?,
        bindings: vec![
            binding("Ctrl+N", arc_app::commands::FILE_NEW),
            binding("Ctrl+O", arc_app::commands::FILE_OPEN),
            binding("Ctrl+S", arc_app::commands::FILE_SAVE),
            binding("Ctrl+Shift+S", arc_app::commands::FILE_SAVE_AS),
            binding("Ctrl+W", arc_app::commands::FILE_CLOSE),
            binding("Ctrl+Q", arc_app::commands::APP_QUIT),
            binding("Ctrl+P", shortcuts::ui::PUBLISH),
            binding("Ctrl+F", shortcuts::ui::FIND_TOOL),
            binding("F11", arc_app::commands::FULL_SCREEN),
            // Ctrl+Z and Ctrl+Y are the shell's: the command line handles them once.
            // Delete removes the selected walls, else the selected storey.
            binding("Delete", OBJECT_DELETE),
        ],
        appearance: arc_ui::Appearance {
            theme: arc_ui::ThemeId::Dark,
            ..arc_ui::Appearance::default()
        },
        display: None,
        // The rooms' fills and tags follow the level labels; the shared room view learns the
        // selection and the active storey from the work-plane probe.
        overlays: Some(OverlayProbe(Arc::new(|app, tab, language| {
            // A plan view draws the lines of stairs, roofs, ceilings and openings itself; what stays
            // here is text (room tags, stair texts) and the marks of pinned elements.
            // A section or elevation shows its datums only; a saved 3D view is a 3D view.
            if let Some(out) = section_overlays(app, tab, language) {
                return out;
            }
            // A drafting view shows its own items and nothing of the model.
            if let Ok(t) = app.tab(tab) {
                let snapshot = t.document().snapshot();
                if let Some(view) = plan_state::current_in(tab, &snapshot)
                    .filter(|v| archbuilder_model::crop::is_drafting(&snapshot, *v))
                {
                    return annotation_view::overlays(
                        &snapshot,
                        view,
                        archbuilder_model::units::decimal_separator(language),
                    );
                }
            }
            let planned = app
                .tab(tab)
                .is_ok_and(|t| plan_state::current_in(tab, &t.document().snapshot()).is_some());
            let mut out = if planned || film_window::playing() {
                Vec::new()
            } else {
                labels::overlays(app, tab, language)
            };
            if let Ok(t) = app.tab(tab) {
                let snapshot = t.document().snapshot();
                let extras = plan_state::extras_shown(tab, &snapshot);
                let marks = match (planned, extras.rooms) {
                    (true, _) => room_view::Marks::Fills,
                    (false, true) => room_view::Marks::All,
                    (false, false) => room_view::Marks::Selected,
                };
                // The rooms as the open view sees the model: of its phase and its options.
                let seen = plan_state::current_in(tab, &snapshot)
                    .and_then(|v| archbuilder_model::design_option::seen_by(&snapshot, v));
                out.extend(room_view::shared().overlays_with(
                    seen.as_ref().unwrap_or(&snapshot),
                    language,
                    marks,
                ));
                out.extend(performance_window::overlays(
                    &snapshot,
                    room_view::shared().active(),
                ));
                out.extend(compare_window::overlays(planned));
                out.extend(scan_window::overlays(
                    &snapshot,
                    room_view::shared().active(),
                    planned,
                ));
                out.extend(comfort_window::overlays(
                    &snapshot,
                    room_view::shared().active(),
                    planned,
                ));
                out.extend(electric_window::overlays(
                    &snapshot,
                    room_view::shared().active(),
                ));
                if planned {
                    // The roofs are in the drawing (overhead when above the cut): no tint here.
                    out.extend(stair_view::labels(&snapshot, language));
                    let shows_ramps = plan_state::current_in(tab, &snapshot)
                        .and_then(|v| archbuilder_model::spatial::get(&snapshot, v))
                        .and_then(|o| archbuilder_model::view::settings_of(&snapshot, &o))
                        .is_none_or(|s| s.shows(archbuilder_model::view::Category::Ramp));
                    out.extend(ramp_view::labels(&snapshot, language, shows_ramps));
                } else {
                    out.extend(sun_path::overlays(&snapshot, language));
                    out.extend(results_window::overlays(&snapshot, language));
                    out.extend(stair_view::overlays(&snapshot, language));
                    out.extend(roof_view::overlays(&snapshot, language));
                    out.extend(ceiling_view::overlays(&snapshot, language));
                    if room_view::shared().view().is_some() {
                        out.extend(opening_view::overlays(&snapshot));
                    }
                }
                let level = planned
                    .then(|| room_view::shared().active())
                    .flatten()
                    .and_then(|s| archbuilder_model::spatial::get(&snapshot, s))
                    .map(|s| archbuilder_model::spatial::storey_elevation(&snapshot, &s));
                let (overrides, hidden) = plan_state::current_in(tab, &snapshot)
                    .and_then(|v| archbuilder_model::spatial::get(&snapshot, v))
                    .and_then(|o| archbuilder_model::view::PlanView::from_values(&o.values))
                    .map(|v| (v.datum_views, v.hidden))
                    .unwrap_or_default();
                if planned || extras.grids {
                    out.extend(datum_view::overlays(&snapshot, level, &overrides, &|id| {
                        hidden.contains(&id) || room_view::shared().is_hidden(id)
                    }));
                }
                // The marks lie flat at the storey: seen from the side they float before the walls.
                if planned || room_view::shared().view().is_some() {
                    out.extend(pin_marks(&snapshot));
                }
                if planned && let Some(view) = plan_state::current_in(tab, &snapshot) {
                    out.extend(annotation_view::room_labels(
                        &snapshot,
                        view,
                        language,
                        &|id| room_view::shared().is_hidden(id),
                    ));
                    out.extend(annotation_view::service_labels(
                        &snapshot,
                        view,
                        archbuilder_model::units::decimal_separator(language),
                    ));
                    out.extend(annotation_view::overlays(
                        &snapshot,
                        view,
                        archbuilder_model::units::decimal_separator(language),
                    ));
                    out.extend(crop_frame(&snapshot, view, level.unwrap_or(0.0)));
                }
            }
            out
        }))),
        work_plane: Some(WorkPlaneProbe(Arc::new(interaction::work_plane))),
        // Seen from the front and the right, from above: the levels are told apart at once.
        initial_view: Some(InitialView {
            toward_camera: [1.0, -1.4, 0.9],
        }),
        start_title: Some(TITLE.message_id.into()),
        start_items: chrome::start_items(),
        toolbar: Vec::new(),
        command_tabs: chrome::command_tabs(),
        // A selection offers its commands; the tab in use stays (editing behavior 9.4).
        offer_contextual_tabs: true,
        quick_access: chrome::quick_access(),
        icons: chrome::icons(),
        status: chrome::status(),
        status_text: Some(chrome::status_text()),
        seed,
    })
}

/// The dashed crop rectangle of the plan view `view`, when the view shows it.
fn crop_frame(
    snapshot: &arc_doc::Snapshot,
    view: arc_base::ObjectId,
    level: f64,
) -> Option<arc_ui::ProductOverlay> {
    let shown = archbuilder_model::view_settings::of_view(snapshot, view, view_bar::CROP_FRAME);
    if shown.as_deref() != Some("true") {
        return None;
    }
    let object = archbuilder_model::spatial::get(snapshot, view)?;
    let mut corners = archbuilder_model::crop::of(&object.values)?.corners();
    corners.extend(corners.first().copied());
    Some(arc_ui::ProductOverlay::Path {
        points: corners
            .into_iter()
            .map(|[x, y]| arc_base::math::Point3::new(x, y, level))
            .collect(),
        dashed: true,
    })
}

/// The overlays of the section or elevation `tab` shows; `None` for any other view.
fn section_overlays(
    app: &arc_app::application::Application,
    tab: arc_app::application::TabId,
    language: &str,
) -> Option<Vec<arc_ui::ProductOverlay>> {
    let snapshot = app.tab(tab).ok()?.document().snapshot();
    let id = plan_state::model_in(tab, &snapshot)?;
    let object = archbuilder_model::spatial::get(&snapshot, id)?;
    let settings = archbuilder_model::model_view::settings(&snapshot, id)?;
    let side = annotation_view::Side::of(&snapshot, id)?;
    let mut out = section_view::overlays(&snapshot, &object, &settings, language);
    let separator = archbuilder_model::units::decimal_separator(language);
    out.extend(side.overlays(&annotation_view::drawing(&snapshot, id, separator)));
    Some(out)
}

/// A small pin drawn at the middle of every pinned element, so pinned elements stand out in plan:
/// a ring with a needle below it.
fn pin_marks(snapshot: &arc_doc::Snapshot) -> Vec<arc_ui::ProductOverlay> {
    use arc_base::math::Point3;
    let mut out = Vec::new();
    for key in archbuilder_model::types::ELEMENTS {
        for object in archbuilder_model::spatial::objects(snapshot, key)
            .iter()
            .take(2000)
        {
            if !archbuilder_model::types::is_pinned(key, &object.values) {
                continue;
            }
            let Some(([x0, y0], [x1, y1])) = warnings_panel::bounds(snapshot, &[object.id]) else {
                continue;
            };
            let z = archbuilder_model::spatial::objects(snapshot, archbuilder_model::types::STOREY)
                .iter()
                .find(|s| Some(s.id) == storey_of(snapshot, object))
                .map_or(0.0, |s| {
                    archbuilder_model::spatial::storey_elevation(snapshot, s)
                })
                + 0.05;
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let r = 0.25;
            let ring: Vec<Point3> = (0..=16)
                .map(|k| {
                    let a = f64::from(k) * std::f64::consts::TAU / 16.0;
                    Point3::new(cx + r * a.cos(), cy + 0.7 + r * a.sin(), z)
                })
                .collect();
            let color = arc_ui::OverlayColor::Warning;
            for item in [
                arc_ui::ProductOverlay::Path {
                    points: ring,
                    dashed: false,
                },
                arc_ui::ProductOverlay::Line {
                    from: Point3::new(cx, cy, z),
                    to: Point3::new(cx, cy + 0.7 - r, z),
                },
            ] {
                out.push(arc_ui::ProductOverlay::Styled {
                    color,
                    item: Box::new(item),
                });
            }
        }
    }
    out
}

/// The storey an element stands on (a door or window through its wall).
fn storey_of(snapshot: &arc_doc::Snapshot, object: &arc_doc::Object) -> Option<arc_base::ObjectId> {
    let owner = object.header.owner?;
    match archbuilder_model::spatial::type_of(snapshot, owner).as_deref() {
        Some(archbuilder_model::types::WALL) => {
            archbuilder_model::spatial::get(snapshot, owner)?
                .header
                .owner
        }
        _ => Some(owner),
    }
}

/// The languages the operating system asks for, in the order the environment names them.
#[must_use]
pub fn os_locales() -> Vec<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|n| std::env::var(n).ok())
        .collect()
}

/// The prompt of a required parameter, which the application's catalogs word per parameter in
/// place of the shell's "enter the value of" text.
const PROMPT_PARAM: Message = Message {
    message_id: "cmd-prompt-param",
};

/// The message catalogs the application formats with, for the requested languages: the shell's
/// ([`arc_app::locale::shell_catalogs`]) with the English and Turkish messages of the application
/// and its crates appended.
///
/// # Errors
/// `app.locale.catalog_invalid` when a catalog does not parse.
pub fn localizer(requested: &[String]) -> Result<arc_app::locale::Localizer> {
    debug_assert!(!PROMPT_PARAM.message_id.is_empty());
    let mut catalogs = arc_app::locale::shell_catalogs()?;
    let english = [
        include_str!("../../../locales/en-US/archbuilder.ftl"),
        include_str!("../../../locales/en-US/archbuilder-assist.ftl"),
        include_str!("../../../locales/en-US/archbuilder-commands.ftl"),
        include_str!("../../../locales/en-US/archbuilder-io.ftl"),
        include_str!("../../../locales/en-US/archbuilder-model.ftl"),
    ]
    .concat();
    catalogs.append("en-US", &english)?;
    let turkish = [
        include_str!("../../../locales/tr-TR/archbuilder.ftl"),
        include_str!("../../../locales/tr-TR/archbuilder-assist.ftl"),
        include_str!("../../../locales/tr-TR/archbuilder-commands.ftl"),
        include_str!("../../../locales/tr-TR/archbuilder-io.ftl"),
        include_str!("../../../locales/tr-TR/archbuilder-model.ftl"),
    ]
    .concat();
    catalogs.append("tr-TR", &turkish)?;
    arc_app::locale::Localizer::new(catalogs, requested)
}

thread_local! {
    static MESSAGES: std::cell::RefCell<Option<(String, Rc<arc_app::locale::Localizer>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The messages of `language` for what is drawn in every frame: the catalogs are parsed once, not
/// again for each frame (the latest language of the thread is kept).
pub(crate) fn messages(language: &str) -> Option<Rc<arc_app::locale::Localizer>> {
    MESSAGES.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|(l, _)| l != language) {
            let localizer = Rc::new(localizer(&[language.to_owned()]).ok()?);
            *kept = Some((language.to_owned(), localizer));
        }
        kept.as_ref().map(|(_, l)| Rc::clone(l))
    })
}

/// Loads the user settings file into `app` and returns the language of the interface it asks
/// for (`system` and a missing setting follow `os_locales`), so the first document is named in
/// the saved language and not the operating system's. The shell reads the same file again when
/// it starts.
///
/// # Errors
/// The errors of reading the file and of the settings layer; a malformed file is set aside and
/// its problem is returned in the second element.
pub fn startup_language(
    app: &mut arc_app::application::Application,
    settings_file: &std::path::Path,
    localizer: &mut arc_app::locale::Localizer,
    os_locales: &[String],
) -> Result<(String, Option<Error>)> {
    let loaded = arc_app::settings_file::load(settings_file)?;
    app.settings_mut()
        .set_layer(arc_app::settings::Scope::User, loaded.table)?;
    arc_app::shell::prefs::apply_language(app, localizer, os_locales);
    Ok((
        localizer.active().language.as_str().to_owned(),
        loaded.set_aside.map(|a| a.problem),
    ))
}

/// The product part of the window title. The shell puts the active document's name and its
/// modified mark before it (`*house.archb - ArchBuilder`).
#[must_use]
pub fn title(localizer: &arc_app::locale::Localizer) -> String {
    localizer.format(TITLE.message_id, &[]).text
}

/// The line that says that `file`, named on the command line, could not be opened.
#[must_use]
pub fn not_opened(
    file: &std::path::Path,
    error: &Error,
    localizer: &arc_app::locale::Localizer,
) -> String {
    let message = if file.exists() { NOT_OPENED } else { MISSING };
    localizer
        .format(
            message.message_id,
            &[
                ("name", file.display().to_string().into()),
                ("reason", localizer.format_error(error).text.into()),
            ],
        )
        .text
}

const MISSING: Message = Message {
    message_id: "ab-start-missing",
};
const NOT_OPENED: Message = Message {
    message_id: "ab-start-not-opened",
};

/// The error of a start-up step, for the report on standard error.
#[must_use]
pub fn describe(error: &Error, localizer: Option<&arc_app::locale::Localizer>) -> String {
    match localizer {
        Some(l) => format!("{}: {}", error.code(), l.format_error(error).text),
        None => error.code().to_owned(),
    }
}

#[cfg(test)]
mod message_tests {
    use std::rc::Rc;

    #[test]
    fn the_messages_of_a_language_are_parsed_once_for_all_frames() {
        let get = |language| super::messages(language).ok_or(language);
        assert!(Rc::ptr_eq(&get("en").unwrap(), &get("en").unwrap()));
        let state = "ab-room-tag-unenclosed";
        let turkish = get("tr").unwrap().format(state, &[]).text;
        assert_ne!(turkish, get("en").unwrap().format(state, &[]).text);
    }
}
