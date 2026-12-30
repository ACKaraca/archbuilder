//! The Sheets branch of the project browser and the sheet window (AB-SHEET-001, -002, -011): the
//! sheets of the project by number with their viewports numbered by detail, a menu on each (show,
//! publish as PDF, delete, remove a viewport), and a window that shows a sheet as the publication
//! draws it ([`archbuilder_io::publish::preview`]: lines, fills and text). A click on a viewport
//! or a sheet item selects it, a drag moves it ([`crate::sheet_edit`]); every change is a command.

use std::collections::BTreeSet;

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_draft::text_layout::{HAlign, VAlign};
use arc_ui::egui::{self, Color32, FontId, Pos2, Sense, Stroke, StrokeKind, Ui, Vec2};
use arc_ui::{Intent, Localize};
use archbuilder_commands::sheet as commands;
use archbuilder_commands::structure::OBJECT_SELECT;
use archbuilder_io::sheet_items::default_position;
use archbuilder_model::sheet::{self, ItemKind};

use crate::properties::kit::{self, Row};
use crate::sheet_edit::{Drag, hit};

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const SHEETS: Message = Message {
    message_id: "ab-outliner-sheets",
};
const SHEET_NEW: Message = Message {
    message_id: "ab-sheet-new",
};
const SHEET_IN_AREA: Message = Message {
    message_id: "ab-sheet-open-in-area",
};
const SHEET_IN_WINDOW: Message = Message {
    message_id: "ab-sheet-open-in-window",
};
const SHEET_SHOW: Message = Message {
    message_id: "ab-sheet-show",
};
const SHEET_SVG: Message = Message {
    message_id: "ab-sheet-export-svg",
};
const SHEET_PUBLISH: Message = Message {
    message_id: "ab-sheet-publish",
};
const SHEET_PUBLISH_DXF: Message = Message {
    message_id: "ab-sheet-publish-dxf",
};
const SHEET_PUBLISH_DWG: Message = Message {
    message_id: "ab-sheet-publish-dwg",
};
const SHEET_PUBLISH_EACH: Message = Message {
    message_id: "ab-sheet-publish-each",
};
const SHEET_SET_PUBLISH_EACH: Message = Message {
    message_id: "ab-sheet-set-publish-each",
};
const SHEET_DELETE: Message = Message {
    message_id: "ab-sheet-delete",
};
const SHEET_REMOVE_VIEW: Message = Message {
    message_id: "ab-sheet-remove-view",
};
const SHEET_TURN_LEFT: Message = Message {
    message_id: "ab-sheet-turn-left",
};
const SHEET_TURN_RIGHT: Message = Message {
    message_id: "ab-sheet-turn-right",
};
const SHEET_ROTATION: Message = Message {
    message_id: "ab-sheet-rotation",
};
const SHEET_COLORED: Message = Message {
    message_id: "ab-sheet-colored",
};
const SHEET_PLACE_HERE: Message = Message {
    message_id: "ab-sheet-place-here",
};
const SHEET_NO_VIEWS: Message = Message {
    message_id: "ab-sheet-no-views",
};
const SHEET_BLANK: Message = Message {
    message_id: "ab-sheet-blank",
};
const SHEET_PLACE_SCHEDULE: Message = Message {
    message_id: "ab-sheet-place-schedule",
};
const SHEET_NO_SCHEDULES: Message = Message {
    message_id: "ab-sheet-no-schedules",
};
const SHEET_NORTH_ARROW: Message = Message {
    message_id: "ab-sheet-add-north-arrow",
};
const SHEET_SINGLE_LINE: Message = Message {
    message_id: "ab-sheet-add-single-line",
};
const SHEET_PROGRAMME: Message = Message {
    message_id: "ab-sheet-programme",
};
const SHEET_HARDWARE: Message = Message {
    message_id: "ab-sheet-hardware",
};
const SHEET_DRAINS: Message = Message {
    message_id: "ab-sheet-drains",
};
const SHEET_RISERS: Message = Message {
    message_id: "ab-sheet-add-risers",
};
const ITEM_ISOMETRIC: Message = Message {
    message_id: "ab-sheet-item-isometric",
};
const SHEET_KEYNOTES: Message = Message {
    message_id: "ab-sheet-add-keynotes",
};
const SHEET_COLUMNS: Message = Message {
    message_id: "ab-sheet-columns",
};
const SHEET_ROAD: Message = Message {
    message_id: "ab-sheet-road",
};
const SHEET_FIGURES: Message = Message {
    message_id: "ab-sheet-figures",
};
const SHEET_PAYMENT: Message = Message {
    message_id: "ab-sheet-payment",
};
const SHEET_LEGEND: Message = Message {
    message_id: "ab-sheet-add-legend",
};
const SHEET_SCALE_BAR: Message = Message {
    message_id: "ab-sheet-add-scale-bar",
};
const ITEM_NORTH_ARROW: Message = Message {
    message_id: "ab-sheet-item-north-arrow",
};
const ITEM_SCALE_BAR: Message = Message {
    message_id: "ab-sheet-item-scale-bar",
};
const ITEM_SINGLE_LINE: Message = Message {
    message_id: "ab-sheet-item-single-line",
};
const ITEM_LEGEND: Message = Message {
    message_id: "ab-sheet-item-legend",
};
const SHEET_REMOVE_ITEM: Message = Message {
    message_id: "ab-sheet-remove-item",
};
const SHEET_EMPTY: Message = Message {
    message_id: "ab-sheet-empty",
};
const SHEET_NEW_MANY: Message = Message {
    message_id: "ab-sheet-new-many",
};
const SHEET_SETS: Message = Message {
    message_id: "ab-sheet-sets",
};
const SHEET_SET_NEW: Message = Message {
    message_id: "ab-sheet-set-new",
};
const SHEET_SET_NAME: Message = Message {
    message_id: "ab-sheet-set-name",
};
const SHEET_SET_PUBLISH: Message = Message {
    message_id: "ab-sheet-set-publish",
};
const SHEET_SET_DELETE: Message = Message {
    message_id: "ab-sheet-set-delete",
};
const SHEET_TITLE_BLOCK: Message = Message {
    message_id: "ab-sheet-title-block",
};
const SHEET_TITLE_BLOCK_BUILT_IN: Message = Message {
    message_id: "ab-sheet-title-block-built-in",
};
const SHEET_TITLE_BLOCK_EDIT: Message = Message {
    message_id: "ab-sheet-title-block-edit",
};
const SHEET_ALIGN: Message = Message {
    message_id: "ab-sheet-align",
};
const SHEET_ALIGN_NONE: Message = Message {
    message_id: "ab-sheet-align-none",
};

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The preview of a sheet, kept for the revision it was drawn from.
struct Shown {
    sheet: ObjectId,
    revision: u64,
    data: Option<archbuilder_io::publish::Preview>,
    /// The logo of the title block on the graphics card.
    logo: Option<egui::TextureHandle>,
    /// The other pictures of the sheet there, in their order.
    pictures: Vec<egui::TextureHandle>,
    /// The viewport whose menu is open.
    menu: Option<ObjectId>,
    /// Where the menu of the free paper was opened, in millimeters.
    paper: Option<[f64; 2]>,
    zoom: Zoom,
}

impl Shown {
    fn new(sheet: ObjectId) -> Self {
        Self {
            sheet,
            revision: 0,
            data: None,
            logo: None,
            pictures: Vec::new(),
            menu: None,
            paper: None,
            zoom: Zoom::default(),
        }
    }
}

/// The most the sheet window magnifies the fitted page.
const MAX_ZOOM: f32 = 20.0;

/// How the page stands in the sheet window: magnified `factor` times from the fitted size and
/// moved by `pan` from the upper left corner.
#[derive(Debug, Clone, Copy)]
struct Zoom {
    factor: f32,
    pan: Vec2,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            factor: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

impl Zoom {
    /// Magnifies by `by`, keeping what lies at `at` (from the window's upper left corner) there.
    fn by(&mut self, by: f32, at: Vec2) {
        let factor = (self.factor * by).clamp(1.0, MAX_ZOOM);
        self.pan = at - (at - self.pan) * (factor / self.factor);
        self.factor = factor;
        if factor <= 1.0 {
            self.pan = Vec2::ZERO;
        }
    }
}

/// The state of the branch: the sheet whose window is open.
#[derive(Default)]
pub struct SheetsBranch {
    shown: Option<Shown>,
    /// The viewport or item being dragged in the window.
    drag: Option<Drag>,
    /// The window of the title block types, when it is open.
    blocks: Option<crate::title_block_panel::Editor>,
    /// The project and its sheets when last drawn: one that joins them was just made, and opens.
    known: Option<(ObjectId, BTreeSet<ObjectId>)>,
    /// Where the sheet fills the drawing area instead of standing in a window.
    area: Option<egui::Rect>,
}

/// The numbers the next `count` new sheets take: `A-101`, `A-102`, those not in use.
fn next_numbers(snapshot: &Snapshot, count: usize) -> Vec<String> {
    let taken = |n: &str| {
        sheet::sheets(snapshot).iter().any(|s| {
            archbuilder_model::names::same(
                archbuilder_model::types::text(&s.values, 0).unwrap_or_default(),
                n,
            )
        })
    };
    (101..)
        .map(|n| format!("A-{n}"))
        .filter(|n| !taken(n))
        .take(count)
        .collect()
}

/// The number the next new sheet takes.
#[must_use]
pub fn next_number(snapshot: &Snapshot) -> String {
    next_numbers(snapshot, 1).pop().unwrap_or_default()
}

/// The command that makes `count` sheets with the next free numbers.
#[must_use]
pub fn new_sheets(snapshot: &Snapshot, count: usize) -> Intent {
    let rows: Vec<serde_json::Value> = next_numbers(snapshot, count)
        .into_iter()
        .map(|number| serde_json::json!({ "number": number }))
        .collect();
    Intent::new(commands::SHEET_CREATE_MANY).with("sheets", rows)
}

/// The names of the sheet sets of the project, in name order.
#[must_use]
pub fn set_names(snapshot: &Snapshot) -> Vec<String> {
    let mut names: Vec<String> =
        archbuilder_model::spatial::objects(snapshot, archbuilder_model::types::SHEET_SET)
            .iter()
            .filter_map(|o| archbuilder_model::types::text(&o.values, 0).map(str::to_owned))
            .collect();
    names.sort();
    names
}

/// The command that puts `sheet` into the set `name` (made when there is none), or takes it out
/// when it is in it; a set that would be left empty is deleted.
#[must_use]
pub fn toggle_in_set(snapshot: &Snapshot, name: &str, sheet: ObjectId) -> Intent {
    let mut members = sheet::set_of(snapshot, name).map_or_else(Vec::new, |(_, m)| m);
    if members.contains(&sheet) {
        members.retain(|m| *m != sheet);
    } else {
        members.push(sheet);
    }
    if members.is_empty() {
        return Intent::new(commands::SHEET_SET_DELETE).with("name", name);
    }
    Intent::new(commands::SHEET_SET_SAVE)
        .with("name", name)
        .with(
            "sheets",
            members.iter().map(ToString::to_string).collect::<Vec<_>>(),
        )
}

/// The other plan viewports on any sheet that `viewport` can be aligned with (those of its scale),
/// each with its sheet number, detail number and title; none when it shows no plan view.
#[must_use]
pub fn aligns_with(snapshot: &Snapshot, viewport: ObjectId) -> Vec<(ObjectId, String)> {
    let scale = |viewport: &sheet::Viewport| {
        let view = viewport.view;
        let object = archbuilder_model::spatial::get(snapshot, view)?;
        (archbuilder_model::spatial::type_of(snapshot, view).as_deref()
            == Some(archbuilder_model::types::PLAN_VIEW))
        .then(|| archbuilder_model::view::settings_of(snapshot, &object))
        .flatten()
        .map(|s| (s.scale, viewport.turn(snapshot)))
    };
    let all: Vec<(String, sheet::Placed)> = sheet::sheets(snapshot)
        .iter()
        .flat_map(|s| {
            let number = archbuilder_model::types::text(&s.values, 0)
                .unwrap_or_default()
                .to_owned();
            sheet::viewports(snapshot, s.id)
                .into_iter()
                .map(move |p| (number.clone(), p))
        })
        .collect();
    let Some(own) = all
        .iter()
        .find(|(_, p)| p.object.id == viewport)
        .and_then(|(_, p)| scale(&p.viewport))
    else {
        return Vec::new();
    };
    all.iter()
        .filter(|(_, p)| p.object.id != viewport)
        .filter(|(_, p)| {
            scale(&p.viewport)
                .is_some_and(|s| (s.0 - own.0).abs() < 1.0e-9 && (s.1 - own.1).abs() < 1.0e-9)
        })
        .map(|(number, p)| {
            let title = viewport_title(snapshot, p);
            (p.object.id, format!("{number} / {}  {title}", p.detail))
        })
        .collect()
}

/// The title of a viewport row: its own title, else the name of its view.
fn viewport_title(snapshot: &Snapshot, placed: &sheet::Placed) -> String {
    if placed.viewport.title.is_empty() {
        archbuilder_model::spatial::get(snapshot, placed.viewport.view)
            .and_then(|v| archbuilder_model::types::text(&v.values, 0).map(str::to_owned))
            .unwrap_or_default()
    } else {
        placed.viewport.title.clone()
    }
}

/// A view of the project browser on its way to the sheet window.
pub struct DraggedView(pub ObjectId);

/// Whether the view `id` can go onto a sheet: a drawing that is on none yet.
#[must_use]
pub fn fits_sheet(snapshot: &Snapshot, id: ObjectId) -> bool {
    archbuilder_model::drawing::is_placeable(snapshot, id)
        && sheet::viewport_of_view(snapshot, id).is_none()
}

/// The command that places `view` on `sheet` with its middle at `at`, in millimeters.
fn place_view(sheet: ObjectId, view: ObjectId, at: [f64; 2]) -> Action {
    Action::Intent(
        Intent::new(commands::SHEET_PLACE_VIEW)
            .with("sheet", sheet.to_string())
            .with("view", view.to_string())
            .with("x", at[0])
            .with("y", at[1]),
    )
}

/// The views that can go onto a sheet, as a menu of the empty paper at `at`.
fn free_paper_menu(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    snapshot: &Snapshot,
    sheet: ObjectId,
    at: [f64; 2],
) {
    use archbuilder_model::types::{MODEL_VIEW, PLAN_VIEW};
    ui.label(say(cx.localize, &SHEET_PLACE_HERE));
    let views: Vec<_> = [PLAN_VIEW, MODEL_VIEW]
        .into_iter()
        .flat_map(|key| archbuilder_model::spatial::objects(snapshot, key))
        .filter(|v| fits_sheet(snapshot, v.id))
        .collect();
    if views.is_empty() {
        ui.weak(say(cx.localize, &SHEET_NO_VIEWS));
    }
    egui::ScrollArea::vertical()
        .max_height(400.0)
        .show(ui, |ui| {
            for v in views {
                let name = archbuilder_model::types::text(&v.values, 0).unwrap_or_default();
                if ui.button(name).clicked() {
                    cx.actions.push(place_view(sheet, v.id, at));
                    ui.close();
                }
            }
        });
}

/// The command that places an item of `kind` on `sheet` at its default position.
fn place_intent(
    snapshot: &Snapshot,
    sheet: ObjectId,
    kind: ItemKind,
    schedule: Option<ObjectId>,
    viewport: Option<ObjectId>,
) -> Intent {
    let (x, y) = default_position(snapshot, sheet, kind, viewport);
    let mut intent = Intent::new(commands::SHEET_PLACE_ITEM)
        .with("sheet", sheet.to_string())
        .with("kind", kind.name())
        .with("x", x)
        .with("y", y);
    if let Some(s) = schedule {
        intent = intent.with("schedule", s.to_string());
    }
    if let Some(v) = viewport {
        intent = intent.with("viewport", v.to_string());
    }
    intent
}

/// The row of what stands on a sheet.
fn part<'a>(label: &'a str, icon: &'a str) -> Row<'a> {
    Row {
        label,
        icon: Some(icon),
        depth: 3,
        tree_item: true,
        ..Row::default()
    }
}

/// The menu of the title block types of a sheet; whether their window is asked for.
fn title_block_menu(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    snapshot: &Snapshot,
    sheet: ObjectId,
) -> bool {
    let mut edit = false;
    ui.menu_button(say(cx.localize, &SHEET_TITLE_BLOCK), |ui| {
        let now = archbuilder_model::title_block::of_sheet(snapshot, sheet).map(|(id, _)| id);
        let built_in = (None, say(cx.localize, &SHEET_TITLE_BLOCK_BUILT_IN));
        let types = archbuilder_model::title_block::all(snapshot);
        let types = types.iter().map(|o| {
            let name = archbuilder_model::types::text(&o.values, 0).unwrap_or_default();
            (Some(o.id), name.to_owned())
        });
        for (id, name) in std::iter::once(built_in).chain(types) {
            if ui.selectable_label(id == now, name).clicked() {
                let mut intent =
                    Intent::new(archbuilder_commands::title_block::SHEET_SET_TITLE_BLOCK)
                        .with("sheets", arc_ui::object_list(&[sheet]));
                if let Some(id) = id {
                    intent = intent.with("title_block", id.to_string());
                }
                cx.actions.push(Action::Intent(intent));
                ui.close();
            }
        }
        ui.separator();
        if ui
            .button(say(cx.localize, &SHEET_TITLE_BLOCK_EDIT))
            .clicked()
        {
            edit = true;
            ui.close();
        }
    });
    edit
}

/// The menu of the viewport `placed`, in the list and in the sheet window.
fn view_menu(ui: &mut Ui, cx: &mut PanelContext<'_>, snapshot: &Snapshot, placed: &sheet::Placed) {
    let id = placed.object.id;
    let set = || Intent::new(commands::SHEET_SET_VIEW).with("viewport", id.to_string());
    let quarter = std::f64::consts::FRAC_PI_2;
    let rotation = placed.viewport.rotation;
    for (label, to) in [
        (&SHEET_TURN_LEFT, rotation + quarter),
        (&SHEET_TURN_RIGHT, rotation - quarter),
    ] {
        if ui.button(say(cx.localize, label)).clicked() {
            cx.actions.push(Action::Intent(set().with("rotation", to)));
            ui.close();
        }
    }
    ui.horizontal(|ui| {
        ui.label(say(cx.localize, &SHEET_ROTATION));
        // What is dragged or typed is kept until it is let go, so one drag is one step to undo.
        let kept = ui.scope_id().with(("ab-sheet-rotation", id));
        let mut degrees = ui
            .data(|d| d.get_temp::<f64>(kept))
            .unwrap_or(rotation.to_degrees());
        let field = ui.add(
            kit::number(&mut degrees)
                .range(-180.0..=180.0)
                .max_decimals(2)
                .suffix("°"),
        );
        if field.drag_stopped() || field.lost_focus() {
            ui.data_mut(|d| d.remove::<f64>(kept));
            if (degrees - rotation.to_degrees()).abs() > 1.0e-6 {
                cx.actions
                    .push(Action::Intent(set().with("rotation", degrees.to_radians())));
            }
        } else if field.changed() {
            ui.data_mut(|d| d.insert_temp(kept, degrees));
        }
    });
    let pictorial = archbuilder_model::model_view::settings(snapshot, placed.viewport.view)
        .is_some_and(|v| !v.is_drawing());
    let colored = placed.viewport.colored;
    if pictorial
        && ui
            .selectable_label(colored, say(cx.localize, &SHEET_COLORED))
            .clicked()
    {
        cx.actions
            .push(Action::Intent(set().with("colored", !colored)));
        ui.close();
    }
    ui.separator();
    ui.menu_button(say(cx.localize, &SHEET_ALIGN), |ui| {
        let others = aligns_with(snapshot, placed.object.id);
        if others.is_empty() {
            ui.weak(say(cx.localize, &SHEET_ALIGN_NONE));
        }
        for (with, label) in others {
            if ui.button(label).clicked() {
                cx.actions.push(Action::Intent(
                    Intent::new(commands::SHEET_ALIGN_VIEW)
                        .with("viewport", placed.object.id.to_string())
                        .with("with", with.to_string()),
                ));
                ui.close();
            }
        }
    });
    if ui.button(say(cx.localize, &SHEET_REMOVE_VIEW)).clicked() {
        cx.actions.push(Action::Intent(
            Intent::new(commands::SHEET_REMOVE_VIEW).with("viewport", placed.object.id.to_string()),
        ));
        ui.close();
    }
}

fn logo_texture(ui: &Ui, pixels: &arc_base::bitmap::Bitmap) -> egui::TextureHandle {
    let side = |n: u32| usize::try_from(n).unwrap_or_default();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [side(pixels.width()), side(pixels.height())],
        pixels.rgba(),
    );
    ui.ctx()
        .load_texture("ab-title-block-logo", image, egui::TextureOptions::LINEAR)
}

impl SheetsBranch {
    /// Opens a sheet that a command just made, when it made one alone: a new sheet, the sheet of a
    /// room or a diagram.
    fn open_the_new_one(&mut self, snapshot: &Snapshot) {
        let Some(project) = archbuilder_model::spatial::project(snapshot) else {
            return;
        };
        let now: BTreeSet<ObjectId> = sheet::sheets(snapshot).iter().map(|o| o.id).collect();
        if let Some((of, before)) = &self.known
            && *of == project.id
            && *before != now
        {
            let mut new = now.difference(before);
            if let (Some(made), None) = (new.next(), new.next()) {
                self.shown = Some(Shown::new(*made));
            }
        }
        self.known = Some((project.id, now));
    }

    /// Draws the branch, narrowed to what matches `filter`, and, when a sheet is open, its window.
    #[allow(clippy::too_many_lines, reason = "one menu per kind of row")]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        filter: &str,
    ) {
        let sheets: Vec<_> = sheet::sheets(snapshot)
            .into_iter()
            .filter_map(|o| sheet::Sheet::from_values(&o.values).map(|p| (o, p.label())))
            .filter(|(_, label)| arc_ui::matches_filter(label, filter, cx.language))
            .collect();
        let sets: Vec<_> = set_names(snapshot)
            .into_iter()
            .filter(|name| arc_ui::matches_filter(name, filter, cx.language))
            .collect();
        self.open_the_new_one(snapshot);
        let forced = !filter.is_empty();
        if forced && sheets.is_empty() && sets.is_empty() {
            self.window(ui, snapshot, cx);
            return;
        }
        let head = Row {
            label: &say(cx.localize, &SHEETS),
            note: &sheets.len().to_string(),
            strong: true,
            tree: true,
            ..Row::default()
        };
        let mut make = None;
        let (open, _) = kit::group(ui, "sheets", head, forced, |ui| {
            if kit::tool(ui, "plus", &say(cx.localize, &SHEET_NEW), true).clicked() {
                let number = next_number(snapshot);
                make = Some(Intent::new(commands::SHEET_CREATE).with("number", number));
            }
            kit::menu(ui, "more", &say(cx.localize, &SHEET_NEW_MANY), |ui| {
                kit::muted(ui, say(cx.localize, &SHEET_NEW_MANY));
                for count in [2, 5, 10] {
                    if ui.button(count.to_string()).clicked() {
                        make = Some(new_sheets(snapshot, count));
                        ui.close();
                    }
                }
                ui.separator();
                if ui
                    .add_enabled(
                        !sheets.is_empty(),
                        egui::Button::new(say(cx.localize, &SHEET_PUBLISH_EACH)),
                    )
                    .clicked()
                {
                    make = Some(
                        Intent::new(archbuilder_io::publish::PUBLISH_PDF).with("separate", true),
                    );
                    ui.close();
                }
            });
        });
        cx.actions.extend(make.map(Action::Intent));
        if open {
            if sheets.is_empty() && !forced {
                kit::padded(ui, |ui| kit::muted(ui, say(cx.localize, &SHEET_EMPTY)));
            }
            for (object, label) in &sheets {
                let row = Row {
                    label,
                    icon: Some("sheet"),
                    depth: 1,
                    tree: true,
                    selected: self.shown.as_ref().is_some_and(|s| s.sheet == object.id),
                    ..Row::default()
                };
                let placed_views = sheet::viewports(snapshot, object.id);
                let placed_items = sheet::items(snapshot, object.id);
                let salt = object.id.to_string();
                let (inside, r) = if placed_views.is_empty() && placed_items.is_empty() {
                    (false, kit::row(ui, &row, |_| {}))
                } else {
                    kit::branch(ui, &salt, row, forced)
                };
                if r.double_clicked() {
                    self.shown = Some(Shown::new(object.id));
                }
                r.context_menu(|ui| {
                    if ui.button(say(cx.localize, &SHEET_SHOW)).clicked() {
                        self.shown = Some(Shown::new(object.id));
                        ui.close();
                    }
                    if ui.button(say(cx.localize, &SHEET_PUBLISH)).clicked() {
                        cx.actions.push(Action::Intent(
                            Intent::new(archbuilder_io::publish::PUBLISH_PDF)
                                .with("sheets", arc_ui::object_list(&[object.id])),
                        ));
                        ui.close();
                    }
                    if ui.button(say(cx.localize, &SHEET_SVG)).clicked() {
                        cx.actions.push(Action::Intent(
                            Intent::new(archbuilder_io::publish::EXPORT_SVG)
                                .with("sheet", object.id.to_string()),
                        ));
                        ui.close();
                    }
                    ui.menu_button(say(cx.localize, &SHEET_PLACE_SCHEDULE), |ui| {
                        let schedules = archbuilder_model::schedule::all(snapshot);
                        if schedules.is_empty() {
                            ui.weak(say(cx.localize, &SHEET_NO_SCHEDULES));
                        }
                        for schedule in schedules {
                            if ui.button(&schedule.name).clicked() {
                                cx.actions.push(Action::Intent(place_intent(
                                    snapshot,
                                    object.id,
                                    ItemKind::Schedule,
                                    Some(schedule.id),
                                    None,
                                )));
                                ui.close();
                            }
                        }
                    });
                    let roads = archbuilder_model::road::all(snapshot);
                    if !roads.is_empty() {
                        ui.menu_button(say(cx.localize, &SHEET_ROAD), |ui| {
                            for (id, _) in roads {
                                let name = archbuilder_model::spatial::get(snapshot, id)
                                    .and_then(|o| {
                                        archbuilder_model::types::text(&o.values, 0)
                                            .map(str::to_owned)
                                    })
                                    .unwrap_or_default();
                                if ui.button(name).clicked() {
                                    let intent = place_intent(
                                        snapshot,
                                        object.id,
                                        ItemKind::Road,
                                        None,
                                        None,
                                    );
                                    cx.actions
                                        .push(Action::Intent(intent.with("road", id.to_string())));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if ui.button(say(cx.localize, &SHEET_NORTH_ARROW)).clicked() {
                        cx.actions.push(Action::Intent(place_intent(
                            snapshot,
                            object.id,
                            ItemKind::NorthArrow,
                            None,
                            None,
                        )));
                        ui.close();
                    }
                    let first = placed_views.first().map(|p| p.object.id);
                    for (label, kind) in [
                        (&SHEET_SINGLE_LINE, ItemKind::SingleLine),
                        (&SHEET_RISERS, ItemKind::Risers),
                        (&SHEET_LEGEND, ItemKind::Legend),
                        (&SHEET_KEYNOTES, ItemKind::Keynotes),
                        (&SHEET_FIGURES, ItemKind::Figures),
                        (&SHEET_COLUMNS, ItemKind::Columns),
                        (&SHEET_DRAINS, ItemKind::Drains),
                        (&SHEET_HARDWARE, ItemKind::Hardware),
                        (&SHEET_PAYMENT, ItemKind::Payment),
                        (&SHEET_PROGRAMME, ItemKind::Programme),
                    ] {
                        let of_views = !matches!(
                            kind,
                            ItemKind::SingleLine
                                | ItemKind::Risers
                                | ItemKind::Figures
                                | ItemKind::Columns
                                | ItemKind::Drains
                                | ItemKind::Hardware
                                | ItemKind::Payment
                                | ItemKind::Programme
                        );
                        if (first.is_some() || !of_views)
                            && ui.button(say(cx.localize, label)).clicked()
                        {
                            cx.actions.push(Action::Intent(place_intent(
                                snapshot,
                                object.id,
                                kind,
                                None,
                                first.filter(|_| of_views),
                            )));
                            ui.close();
                        }
                    }
                    ui.menu_button(say(cx.localize, &SHEET_SCALE_BAR), |ui| {
                        for placed in sheet::viewports(snapshot, object.id) {
                            let label =
                                format!("{}  {}", placed.detail, viewport_title(snapshot, &placed));
                            if ui.button(label).clicked() {
                                cx.actions.push(Action::Intent(place_intent(
                                    snapshot,
                                    object.id,
                                    ItemKind::ScaleBar,
                                    None,
                                    Some(placed.object.id),
                                )));
                                ui.close();
                            }
                        }
                    });
                    for (label, command) in [
                        (&SHEET_PUBLISH_DXF, archbuilder_io::publish_dxf::PUBLISH_DXF),
                        (&SHEET_PUBLISH_DWG, archbuilder_io::publish_dxf::PUBLISH_DWG),
                    ] {
                        if ui.button(say(cx.localize, label)).clicked() {
                            cx.actions.push(Action::Intent(
                                Intent::new(command).with("sheet", object.id.to_string()),
                            ));
                            ui.close();
                        }
                    }
                    if title_block_menu(ui, cx, snapshot, object.id) {
                        self.blocks.get_or_insert_default();
                    }
                    ui.menu_button(say(cx.localize, &SHEET_SETS), |ui| {
                        let names = set_names(snapshot);
                        for name in &names {
                            let inside = sheet::set_of(snapshot, name)
                                .is_some_and(|(_, m)| m.contains(&object.id));
                            if ui.selectable_label(inside, name).clicked() {
                                cx.actions
                                    .push(Action::Intent(toggle_in_set(snapshot, name, object.id)));
                                ui.close();
                            }
                        }
                        if ui.button(say(cx.localize, &SHEET_SET_NEW)).clicked() {
                            let word = say(cx.localize, &SHEET_SET_NAME);
                            let name = (1..)
                                .map(|n| format!("{word} {n}"))
                                .find(|n| sheet::set_of(snapshot, n).is_none())
                                .unwrap_or_default();
                            cx.actions
                                .push(Action::Intent(toggle_in_set(snapshot, &name, object.id)));
                            ui.close();
                        }
                    });
                    if ui.button(say(cx.localize, &SHEET_DELETE)).clicked() {
                        cx.actions.push(Action::Intent(
                            Intent::new(commands::SHEET_DELETE)
                                .with("sheet", object.id.to_string()),
                        ));
                        ui.close();
                    }
                });
                if !inside {
                    continue;
                }
                for placed in placed_views {
                    let label = format!("{}  {}", placed.detail, viewport_title(snapshot, &placed));
                    let row = kit::row(ui, &part(&label, "plan-view"), |_| {});
                    row.context_menu(|ui| view_menu(ui, cx, snapshot, &placed));
                }
                for (record, item) in placed_items {
                    let name = match item.kind {
                        ItemKind::Schedule => item
                            .schedule
                            .and_then(|s| archbuilder_model::spatial::get(snapshot, s))
                            .and_then(|s| {
                                archbuilder_model::types::text(&s.values, 0).map(str::to_owned)
                            })
                            .unwrap_or_default(),
                        ItemKind::NorthArrow => say(cx.localize, &ITEM_NORTH_ARROW),
                        ItemKind::ScaleBar => say(cx.localize, &ITEM_SCALE_BAR),
                        ItemKind::SingleLine => say(cx.localize, &ITEM_SINGLE_LINE),
                        ItemKind::Risers => say(cx.localize, &SHEET_RISERS),
                        ItemKind::Isometric => say(cx.localize, &ITEM_ISOMETRIC),
                        ItemKind::Keynotes => say(cx.localize, &SHEET_KEYNOTES),
                        ItemKind::Legend => say(cx.localize, &ITEM_LEGEND),
                        ItemKind::Figures => say(cx.localize, &SHEET_FIGURES),
                        ItemKind::Columns => say(cx.localize, &SHEET_COLUMNS),
                        ItemKind::Hardware => say(cx.localize, &SHEET_HARDWARE),
                        ItemKind::Drains => say(cx.localize, &SHEET_DRAINS),
                        ItemKind::Road => say(cx.localize, &SHEET_ROAD),
                        ItemKind::Payment => say(cx.localize, &SHEET_PAYMENT),
                        ItemKind::Programme => say(cx.localize, &SHEET_PROGRAMME),
                    };
                    let icon = match item.kind {
                        ItemKind::Schedule => "schedule",
                        ItemKind::NorthArrow => "recenter",
                        ItemKind::ScaleBar => "units",
                        ItemKind::SingleLine | ItemKind::Risers => "circuit",
                        ItemKind::Isometric => "isometric",
                        ItemKind::Keynotes => "tag",
                        ItemKind::Legend => "legend",
                        ItemKind::Figures
                        | ItemKind::Columns
                        | ItemKind::Payment
                        | ItemKind::Programme => "schedule",
                        ItemKind::Hardware => "hardware",
                        ItemKind::Drains => "circuit",
                        ItemKind::Road => "road",
                    };
                    let row = kit::row(ui, &part(&name, icon), |_| {});
                    row.context_menu(|ui| {
                        if ui.button(say(cx.localize, &SHEET_REMOVE_ITEM)).clicked() {
                            cx.actions.push(Action::Intent(
                                Intent::new(commands::SHEET_REMOVE_ITEM)
                                    .with("item", record.id.to_string()),
                            ));
                            ui.close();
                        }
                    });
                }
            }
            for name in sets {
                let count = sheet::set_of(snapshot, &name).map_or(0, |(_, m)| m.len());
                let row = Row {
                    label: &format!("{}: {name}", say(cx.localize, &SHEET_SETS)),
                    note: &count.to_string(),
                    icon: Some("set"),
                    depth: 1,
                    tree: true,
                    ..Row::default()
                };
                let row = kit::row(ui, &row, |_| {});
                row.context_menu(|ui| {
                    if ui.button(say(cx.localize, &SHEET_SET_PUBLISH)).clicked() {
                        cx.actions.push(Action::Intent(
                            Intent::new(archbuilder_io::publish::PUBLISH_PDF)
                                .with("set", name.clone()),
                        ));
                        ui.close();
                    }
                    if ui
                        .button(say(cx.localize, &SHEET_SET_PUBLISH_EACH))
                        .clicked()
                    {
                        cx.actions.push(Action::Intent(
                            Intent::new(archbuilder_io::publish::PUBLISH_PDF)
                                .with("set", name.clone())
                                .with("separate", true),
                        ));
                        ui.close();
                    }
                    if ui.button(say(cx.localize, &SHEET_SET_DELETE)).clicked() {
                        cx.actions.push(Action::Intent(
                            Intent::new(commands::SHEET_SET_DELETE).with("name", name.clone()),
                        ));
                        ui.close();
                    }
                });
            }
        }
        self.window(ui, snapshot, cx);
    }

    /// Draws `sheet` over `area` of the viewport panel: the window's page without its frame.
    pub(crate) fn in_area(
        &mut self,
        ui: &Ui,
        cx: &mut PanelContext<'_>,
        snapshot: &Snapshot,
        sheet: ObjectId,
        area: egui::Rect,
    ) {
        if self.shown.as_ref().is_none_or(|s| s.sheet != sheet) {
            self.shown = Some(Shown::new(sheet));
            self.drag = None;
        }
        self.area = Some(area);
        self.window(ui, snapshot, cx);
    }

    /// A browser's sheet goes where sheets were last: into the drawing area, or into its window.
    fn follow_sheets(&mut self, cx: &PanelContext<'_>) {
        let Some(tab) = cx.tab.filter(|_| self.area.is_none()) else {
            return;
        };
        if let Some(sheet) = crate::view_tabs::take_window(tab) {
            self.shown = Some(Shown::new(sheet));
        } else if crate::view_tabs::sheets_in_area(tab)
            && let Some(shown) = self.shown.take()
        {
            crate::view_tabs::open_sheet(tab, shown.sheet);
        }
    }

    /// The sheet window: the preview, drawn again when the document changed.
    #[allow(
        clippy::too_many_lines,
        reason = "one pass over the layers of the preview"
    )]
    fn window(&mut self, ui: &Ui, snapshot: &Snapshot, cx: &mut PanelContext<'_>) {
        self.follow_sheets(cx);
        let Self {
            shown,
            drag,
            blocks,
            area,
            ..
        } = self;
        if let Some(editor) = blocks
            && !editor.show(ui, cx, snapshot)
        {
            *blocks = None;
        }
        let Some(open_sheet) = shown.as_mut() else {
            return;
        };
        let revision = snapshot.revision();
        if open_sheet.data.is_none() || open_sheet.revision != revision {
            open_sheet.revision = revision;
            let language = archbuilder_model::spatial::language(snapshot).unwrap_or(cx.language);
            open_sheet.data =
                archbuilder_io::publish::preview(snapshot, open_sheet.sheet, language).ok();
            open_sheet.logo = open_sheet
                .data
                .as_ref()
                .and_then(|d| d.logo.as_ref())
                .map(|(_, pixels)| logo_texture(ui, pixels));
            open_sheet.pictures = open_sheet
                .data
                .iter()
                .flat_map(|d| &d.pictures)
                .map(|p| logo_texture(ui, &p.pixels))
                .collect();
        }
        let title = sheet::sheets(snapshot)
            .iter()
            .find(|s| s.id == open_sheet.sheet)
            .and_then(|s| sheet::Sheet::from_values(&s.values))
            .map(|s| s.label());
        let Some((title, data)) = title.zip(open_sheet.data.as_ref()) else {
            // The sheet is gone, or cannot be drawn.
            *shown = None;
            return;
        };
        let selected: Vec<ObjectId> = cx
            .view
            .as_deref()
            .map(|v| v.selection().to_vec())
            .unwrap_or_default();
        let mut open = true;
        // The page opens as large as the window leaves room for, whole; the wheel magnifies it,
        // a drag beside the viewports and items moves it and a double click fits it again.
        let zoom = &mut open_sheet.zoom;
        #[expect(clippy::cast_possible_truncation, reason = "paper millimeters")]
        let page = Vec2::new(data.width.max(1.0) as f32, data.height.max(1.0) as f32);
        let docked = *area;
        let mut moved = false;
        egui::Window::new(title)
            .open(&mut open)
            .resizable(true)
            .default_size(Vec2::new(
                WINDOW_WIDTH,
                WINDOW_WIDTH * page.y / page.x + 16.0,
            ))
            .min_size(Vec2::new(WINDOW_MIN, WINDOW_MIN * page.y / page.x))
            // Opens beside the panel that lists the sheets, whose top is below the menu bar and the
            // ribbon, not at the top left of the screen.
            .default_pos(ui.max_rect().right_top() + Vec2::splat(12.0))
            .docked(docked)
            .show(ui.ctx(), |ui| {
                let label = if docked.is_some() {
                    &SHEET_IN_WINDOW
                } else {
                    &SHEET_IN_AREA
                };
                moved = ui.button(say(cx.localize, label)).clicked();
                let room = ui.available_size();
                let fit = (room.x / page.x).min(room.y / page.y).max(0.01);
                let (rect, response) = ui.allocate_exact_size(room, Sense::click_and_drag());
                if let Some(at) = response.hover_pos() {
                    let by = ui.input(|i| (i.smooth_scroll_delta.y * 0.004).exp() * i.zoom_delta());
                    zoom.by(by, at - rect.min);
                }
                if response.double_clicked() {
                    *zoom = Zoom::default();
                }
                let k = f64::from(fit * zoom.factor);
                let sheet =
                    egui::Rect::from_min_size(rect.min + zoom.pan, page * fit * zoom.factor);
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, cx.colors.viewport);
                painter.rect_filled(sheet, 0.0, Color32::WHITE);
                #[expect(clippy::cast_possible_truncation, reason = "screen points")]
                let point = |p: &[f64; 2]| {
                    Pos2::new(
                        sheet.left() + (p[0] * k) as f32,
                        sheet.bottom() - (p[1] * k) as f32,
                    )
                };
                let millimeters = |p: Pos2| {
                    [
                        f64::from(p.x - sheet.left()) / k,
                        f64::from(sheet.bottom() - p.y) / k,
                    ]
                };
                for (picture, texture) in data.pictures.iter().zip(&open_sheet.pictures) {
                    let mut mesh = egui::epaint::Mesh::with_texture(texture.id());
                    let ends = [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)];
                    for (corner, (u, v)) in picture.corners.iter().zip(ends) {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: point(corner),
                            uv: Pos2::new(u, v),
                            color: Color32::WHITE,
                        });
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    painter.add(egui::Shape::mesh(mesh));
                }
                for (loops, tint) in &data.fills {
                    // shortcut: a hole is painted in the paper color over what lies under the
                    // region, not cut out of it; a fill under a hole of another fill is hidden.
                    for (n, l) in loops.iter().enumerate() {
                        let color = if n == 0 {
                            tint_color(*tint)
                        } else {
                            Color32::WHITE
                        };
                        let points: Vec<Pos2> = l.iter().map(point).collect();
                        fill(&painter, &points, color);
                    }
                }
                for (points, gray, line_width) in &data.lines {
                    #[expect(clippy::cast_possible_truncation, reason = "screen points")]
                    let stroke = Stroke::new(((line_width * k) as f32).max(0.6), gray_color(*gray));
                    let path: Vec<Pos2> = points.iter().map(point).collect();
                    painter.add(egui::Shape::line(path, stroke));
                }
                if let Some(((area, _), texture)) = data.logo.as_ref().zip(open_sheet.logo.as_ref())
                {
                    let [x0, y0, x1, y1] = *area;
                    painter.image(
                        texture.id(),
                        egui::Rect::from_two_pos(point(&[x0, y0]), point(&[x1, y1])),
                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                for t in &data.texts {
                    #[expect(clippy::cast_possible_truncation, reason = "screen points")]
                    let em = (t.height_mm * k) as f32;
                    // Text under about 2 px is a smear; zooming in shows it.
                    if em >= 2.0 {
                        // Half point steps, so zooming does not fill the glyph atlas.
                        text(&painter, t, point(&t.at), (em * 2.0).round() / 2.0);
                    }
                }
                let outline = |r: [f64; 4], color: Color32, width: f32| {
                    let a = point(&[r[0], r[1]]);
                    let b = point(&[r[2], r[3]]);
                    painter.rect_stroke(
                        egui::Rect::from_two_pos(a, b).expand(2.0),
                        0.0,
                        Stroke::new(width, color),
                        StrokeKind::Outside,
                    );
                };
                // The paper is light in every theme, so its marks take the color of the light one.
                let paper = arc_ui::ThemeId::Light.theme();
                let mark = paper.colors.viewport_selection;
                for h in data.handles.iter().filter(|h| selected.contains(&h.id)) {
                    outline(h.rect, mark, paper.metrics.stroke);
                }
                let pointer = response.interact_pointer_pos().map(millimeters);
                let page = [data.width, data.height];
                let tolerance = 3.0 / k;
                if response.drag_started() {
                    let grab = ui
                        .input(|i| i.pointer.press_origin())
                        .map(millimeters)
                        .or(pointer);
                    *drag = grab
                        .and_then(|g| hit(&data.handles, g, tolerance).map(|i| (i, g)))
                        .and_then(|(i, g)| data.handles.get(i).map(|h| Drag::begin(h, g, page)));
                }
                // A drag that took no viewport or item moves the page.
                if response.dragged() && drag.is_none() && zoom.factor > 1.0 {
                    zoom.pan += response.drag_delta();
                }
                if let Some((d, at)) = drag.as_ref().zip(pointer) {
                    outline(d.outline(at), mark, paper.metrics.focus_stroke);
                }
                if response.drag_stopped()
                    && let Some(d) = drag.take()
                    && let Some(intent) = pointer.and_then(|at| d.intent(at))
                {
                    cx.actions.push(Action::Intent(intent));
                }
                // The menu of the viewport under the pointer, as in the list.
                if response.secondary_clicked() {
                    open_sheet.menu = pointer
                        .and_then(|at| hit(&data.handles, at, tolerance))
                        .and_then(|i| data.handles.get(i))
                        .filter(|h| h.viewport)
                        .map(|h| h.id);
                    open_sheet.paper = pointer.filter(|_| open_sheet.menu.is_none());
                }
                if let Some(placed) = open_sheet.menu.and_then(|id| {
                    sheet::viewports(snapshot, open_sheet.sheet)
                        .into_iter()
                        .find(|p| p.object.id == id)
                }) {
                    response.context_menu(|ui| view_menu(ui, cx, snapshot, &placed));
                } else if let Some(at) = open_sheet.paper {
                    let on = open_sheet.sheet;
                    response.context_menu(|ui| free_paper_menu(ui, cx, snapshot, on, at));
                }
                // A view of the project browser dropped here goes where it is dropped.
                if response.dnd_hover_payload::<DraggedView>().is_some() {
                    painter.rect_stroke(
                        sheet,
                        0.0,
                        Stroke::new(paper.metrics.focus_stroke, mark),
                        StrokeKind::Inside,
                    );
                }
                if let Some(view) = response.dnd_release_payload::<DraggedView>()
                    && let Some(at) = ui.input(|i| i.pointer.latest_pos()).map(millimeters)
                {
                    cx.actions.push(place_view(open_sheet.sheet, view.0, at));
                }
                if data.handles.is_empty() {
                    painter.text(
                        sheet.center(),
                        egui::Align2::CENTER_CENTER,
                        say(cx.localize, &SHEET_BLANK),
                        FontId::proportional(14.0),
                        paper.colors.text_muted,
                    );
                }
                if response.clicked()
                    && let Some(at) = pointer
                    && let Some(h) =
                        hit(&data.handles, at, tolerance).and_then(|i| data.handles.get(i))
                {
                    cx.actions.push(Action::Intent(
                        Intent::new(OBJECT_SELECT).with("objects", vec![h.id.to_string()]),
                    ));
                }
            });
        if moved && let Some(tab) = cx.tab {
            let sheet = open_sheet.sheet;
            *shown = None;
            *drag = None;
            if docked.is_none() {
                crate::view_tabs::open_sheet(tab, sheet);
            } else if let Some(next) = crate::view_tabs::to_window(tab, sheet) {
                crate::view_tabs::show_item(cx, tab, next);
            }
            ui.ctx().request_repaint();
        }
        if !open {
            *shown = None;
            *drag = None;
        }
    }
}

/// The sheet window as the page of the drawing area: no frame, over `area`.
trait Docked {
    fn docked(self, area: Option<egui::Rect>) -> Self;
}

impl Docked for egui::Window<'_> {
    fn docked(self, area: Option<egui::Rect>) -> Self {
        let Some(area) = area else {
            return self;
        };
        self.id(egui::Id::unique("ab-sheet-in-area"))
            .title_bar(false)
            .frame(egui::Frame::NONE)
            .movable(false)
            .fixed_pos(area.min)
            .fixed_size(area.size())
            .order(egui::Order::Background)
    }
}

/// The width the sheet window opens at, in points.
const WINDOW_WIDTH: f32 = 760.0;
/// The least width of the sheet window, in points.
const WINDOW_MIN: f32 = 320.0;

pub(crate) fn tint_color(c: arc_base::Color) -> Color32 {
    let [r, g, b, a] = c.to_srgb8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn gray_color(gray: f32) -> Color32 {
    let level = (gray.clamp(0.0, 1.0) * 255.0).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0..=255"
    )]
    Color32::from_gray(level as u8)
}

/// Paints the polygon `points`, which may be concave, as triangles.
fn fill(painter: &egui::Painter, points: &[Pos2], color: Color32) {
    let xy: Vec<[f64; 2]> = points
        .iter()
        .map(|p| [f64::from(p.x), f64::from(p.y)])
        .collect();
    let mut mesh = egui::epaint::Mesh::default();
    for p in points {
        mesh.colored_vertex(*p, color);
    }
    for [a, b, c] in ear_clip(&xy) {
        #[expect(clippy::cast_possible_truncation, reason = "at most 4096 vertices")]
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The triangles (indices into `polygon`) of a simple polygon, by ear clipping.
///
/// shortcut: a loop with more than 1000 vertices is cut as a fan, which is right only for a convex
/// one; a self-crossing loop gets some triangles wrong. Upgrade with `arc_geom::triangulate`.
pub(crate) fn ear_clip(polygon: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let n = polygon.len();
    if n < 3 {
        return Vec::new();
    }
    if n > 1000 {
        return (1..n - 1).map(|i| [0, i, i + 1]).collect();
    }
    let cross = |a: usize, b: usize, c: usize| {
        (polygon[b][0] - polygon[a][0]) * (polygon[c][1] - polygon[a][1])
            - (polygon[b][1] - polygon[a][1]) * (polygon[c][0] - polygon[a][0])
    };
    let twice_area: f64 = (0..n)
        .map(|i| {
            let (p, q) = (polygon[i], polygon[(i + 1) % n]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum();
    // Walk the loop in the direction in which a convex corner turns left.
    let mut ring: Vec<usize> = if twice_area >= 0.0 {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };
    let mut out = Vec::with_capacity(n - 2);
    while ring.len() > 3 {
        let m = ring.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            cross(a, b, c) > 0.0
                && !ring.iter().any(|&p| {
                    p != a
                        && p != b
                        && p != c
                        && polygon[p] != polygon[a]
                        && polygon[p] != polygon[b]
                        && polygon[p] != polygon[c]
                        && cross(a, b, p) >= 0.0
                        && cross(b, c, p) >= 0.0
                        && cross(c, a, p) >= 0.0
                })
        });
        // A loop with no ear left is degenerate (collinear points); cut it anyway to end.
        let i = ear.unwrap_or(0);
        out.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
        ring.remove(i);
    }
    if let [a, b, c] = ring[..] {
        out.push([a, b, c]);
    }
    out
}

/// Paints `t` with its anchor at `at`, scaled to `em` points, turned by its rotation.
fn text(painter: &egui::Painter, t: &archbuilder_io::publish::PreviewText, at: Pos2, em: f32) {
    use egui::epaint::TextShape;
    let galley = painter.layout_no_wrap(
        t.text.clone(),
        FontId::proportional(em),
        tint_color(t.color),
    );
    let size = galley.size();
    let first_line = size.y / t.text.lines().count().max(1) as f32;
    // Where the anchor lies in the unrotated block, from its top left corner.
    let x = match t.halign {
        HAlign::Left => 0.0,
        HAlign::Center => size.x / 2.0,
        HAlign::Right => size.x,
    };
    let y = match t.valign {
        VAlign::Top => 0.0,
        VAlign::Middle => size.y / 2.0,
        VAlign::Bottom => size.y,
        // shortcut: the baseline is taken as 80 % of a line's height, the font's own ascent is not
        // read; upgrade when the window needs exact baselines.
        VAlign::Baseline => first_line * 0.8,
    };
    #[expect(clippy::cast_possible_truncation, reason = "screen points")]
    let angle = -(t.rotation_rad as f32);
    let (sin, cos) = angle.sin_cos();
    let origin = at - Vec2::new(x * cos - y * sin, x * sin + y * cos);
    painter.add(TextShape::new(origin, galley, tint_color(t.color)).with_angle(angle));
}

#[cfg(test)]
mod tests {
    use arc_ui::egui::Vec2;

    use super::{MAX_ZOOM, Zoom, ear_clip};

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_and_stays_in_range() {
        let mut zoom = Zoom::default();
        let at = Vec2::new(200.0, 100.0);
        zoom.by(4.0, at);
        // The page point under the pointer is the same before and after.
        assert!(((at - zoom.pan) / zoom.factor - at).length() < 1e-3);
        zoom.by(1e6, at);
        assert!((zoom.factor - MAX_ZOOM).abs() < 1e-3);
        zoom.by(1e-6, at);
        assert_eq!((zoom.factor, zoom.pan), (1.0, Vec2::ZERO));
    }

    fn area(p: &[[f64; 2]], t: [usize; 3]) -> f64 {
        let (a, b, c) = (p[t[0]], p[t[1]], p[t[2]]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
    }

    #[test]
    fn a_concave_loop_is_covered_without_overlap_in_either_direction() {
        // An L: 3 squares of 1, area 3, with a reflex corner.
        let l = [
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ];
        for ring in [l.to_vec(), l.iter().rev().copied().collect::<Vec<_>>()] {
            let triangles = ear_clip(&ring);
            assert_eq!(triangles.len(), 4);
            let total: f64 = triangles.iter().map(|t| area(&ring, *t)).sum();
            assert!((total - 3.0).abs() < 1e-9, "{total}");
        }
    }
}
