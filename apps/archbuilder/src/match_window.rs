//! The window that puts the model in a photograph: points of the plan are marked in it, the camera
//! follows from them, and the picture shows the model there with its shadow on the ground.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use arc_app::shell::{Action, PanelContext};
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use archbuilder_commands::model_view::VIEW_CREATE_3D;
use archbuilder_io::photo::Photograph;
use archbuilder_io::picture::SAVE_IMAGE;
use archbuilder_model::photo_match::{self, Found, MOST, Seen};
use archbuilder_model::types::PROPERTY_LINE;
use archbuilder_model::{cleanup, spatial, topo, units};

use crate::film_window::clock;
use crate::performance_window::{Message, Say, tall};
use crate::properties::kit;
use crate::tiling_window::length;

const TITLE: Message = Message {
    message_id: "ab-match-title",
};
const FILE: Message = Message {
    message_id: "ab-match-file",
};
#[cfg(windows)]
const CHOOSE: Message = Message {
    message_id: "ab-match-choose",
};
const OPEN: Message = Message {
    message_id: "ab-match-open",
};
const BAD: Message = Message {
    message_id: "ab-match-bad",
};
const HOW: Message = Message {
    message_id: "ab-match-how",
};
const HEIGHT: Message = Message {
    message_id: "ab-match-height",
};
const GROUND: Message = Message {
    message_id: "ab-match-ground",
};
const TOP: Message = Message {
    message_id: "ab-match-top",
};
const POINT: Message = Message {
    message_id: "ab-match-point",
};
const CLEAR: Message = Message {
    message_id: "ab-match-clear",
};
const OFF: Message = Message {
    message_id: "ab-match-off",
};
const FAR: Message = Message {
    message_id: "ab-match-far",
};
const CAMERA: Message = Message {
    message_id: "ab-match-camera",
};
const HOUR: Message = Message {
    message_id: "ab-match-hour",
};
const QUALITY: Message = Message {
    message_id: "ab-match-quality",
};
const VIEW: Message = Message {
    message_id: "ab-match-view",
};
const SAVE: Message = Message {
    message_id: "ab-match-save",
};

/// The longest side of the photograph in the window and in the picture, in pixels.
const SHOWN: u32 = 1600;
const SAVED: u32 = 3840;
/// The points are off this much, in halves of the height, when something is wrong.
const FAR_OFF: f64 = 0.04;

/// The lines of the model that are drawn over the photograph.
struct Model {
    snapshot: Snapshot,
    /// The outlines of the building and of the plot.
    walls: Vec<Vec<[f64; 2]>>,
    plot: Vec<Vec<[f64; 2]>>,
    /// The elevation of the top of the walls.
    top: f64,
}

struct Photo {
    size: (u32, u32),
    /// The size of the picture that is saved.
    whole: (u32, u32),
    file: PathBuf,
    texture: egui::TextureHandle,
}

#[derive(Default)]
struct Window {
    open: bool,
    model: Option<Model>,
    file: String,
    choosing: Option<Receiver<Option<PathBuf>>>,
    photo: Option<Photo>,
    bad: bool,
    /// The corner of the plan that is marked next.
    corner: Option<[f64; 2]>,
    height: f64,
    ground: f64,
    points: Vec<Seen>,
    found: Option<Found>,
    hour: f64,
    fine: bool,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window { hour: 12.0, ..Window::default() });
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| {
        w.open = !w.open;
        w.model = None;
    });
}

impl Model {
    fn of(snapshot: &Snapshot) -> Self {
        let storeys: Vec<_> = spatial::buildings(snapshot)
            .iter()
            .flat_map(|b| spatial::storeys(snapshot, b.id))
            .collect();
        let ground = storeys
            .iter()
            .filter(|s| s.elevation() > -0.5)
            .min_by(|a, b| a.elevation().total_cmp(&b.elevation()));
        let top = storeys
            .iter()
            .filter(|s| !spatial::walls(snapshot, s.storey.id).is_empty())
            .map(|s| s.elevation() + spatial::default_wall_height(snapshot, &s.storey))
            .fold(0.0, f64::max);
        Self {
            snapshot: snapshot.clone(),
            walls: ground.map_or_else(Vec::new, |s| {
                cleanup::storey_footprint(snapshot, s.storey.id)
            }),
            plot: spatial::objects(snapshot, PROPERTY_LINE)
                .iter()
                .filter_map(|o| topo::line_points(&o.values))
                .collect(),
            top,
        }
    }

    fn corners(&self) -> impl Iterator<Item = &[f64; 2]> {
        self.walls.iter().chain(&self.plot).flatten()
    }
}

impl Window {
    fn load(&mut self, ctx: &egui::Context) {
        let file = PathBuf::from(self.file.trim());
        let read = Photograph::read(&file, SAVED);
        self.bad = read.is_err();
        let Ok(photo) = read else {
            return;
        };
        let whole = (photo.width, photo.height);
        let small = Photograph::read(Path::new(&file), SHOWN).unwrap_or(photo);
        let side = |n: u32| usize::try_from(n).unwrap_or_default();
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [side(small.width), side(small.height)],
            &small.rgba,
        );
        self.photo = Some(Photo {
            size: (small.width, small.height),
            whole,
            file,
            texture: ctx.load_texture("ab-match-photo", image, egui::TextureOptions::LINEAR),
        });
        self.points.clear();
        self.found = None;
    }

    fn chosen(&mut self, ctx: &egui::Context) {
        let Some(chosen) = &self.choosing else {
            return;
        };
        match chosen.try_recv() {
            Ok(file) => {
                self.choosing = None;
                if let Some(file) = file {
                    self.file = file.display().to_string();
                    self.load(ctx);
                }
            }
            Err(TryRecvError::Disconnected) => self.choosing = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    fn solve(&mut self) {
        self.found = photo_match::camera(&self.points, self.ground);
    }
}

/// Draws the window while it is open.
pub fn show(ui: &Ui, cx: &mut PanelContext<'_>) {
    WINDOW.with_borrow_mut(|w| {
        if !w.open {
            return;
        }
        let snapshot = cx
            .tab
            .and_then(|tab| Some(cx.app.tab(tab).ok()?.document().snapshot()));
        let Some(snapshot) = snapshot else {
            w.open = false;
            return;
        };
        if !(w.model.as_ref()).is_some_and(|m| m.snapshot.ptr_eq(&snapshot)) {
            w.model = Some(Model::of(&snapshot));
        }
        w.chosen(ui.ctx());
        let localize = cx.localize;
        let say = Say {
            message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
            separator: units::decimal_separator(cx.language),
        };
        let mut made = None;
        let mut stays = true;
        let row = arc_ui::theme::tokens(ui).metrics.row_height;
        egui::Window::new(say.text(&TITLE))
            .id(egui::Id::unique("ab-photo-match"))
            .open(&mut stays)
            .collapsible(true)
            .resizable(false)
            .default_width(row * 30.0)
            .default_pos(ui.max_rect().left_top() + Vec2::splat(16.0))
            .show(ui.ctx(), |ui| {
                tall(ui, |ui| {
                    file(ui, w, &say);
                    if w.photo.is_some() {
                        kit::note(ui, &say.text(&HOW));
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui(vec2(row * 9.0, row * 14.0), |ui| {
                                ui.vertical(|ui| plan(ui, w, &say));
                            });
                            ui.vertical(|ui| photograph(ui, w, &say));
                        });
                        made = results(ui, w, &say);
                    }
                });
            });
        w.open = stays;
        cx.actions.extend(made);
    });
}

fn file(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    kit::field(ui, &say.text(&FILE), |ui, label| {
        ui.add(kit::edit(&mut w.file).desired_width(ui.available_width()))
            .labelled_by(label);
    });
    ui.horizontal(|ui| {
        #[cfg(windows)]
        if ui.button(say.text(&CHOOSE)).clicked() && w.choosing.is_none() {
            w.choosing = Some(crate::library_window::aside(ui.ctx(), || {
                rfd::FileDialog::new()
                    .add_filter("JPEG, PNG", &["jpg", "jpeg", "png"])
                    .pick_file()
            }));
        }
        let named = !w.file.trim().is_empty();
        if ui
            .add_enabled(named, egui::Button::new(say.text(&OPEN)))
            .clicked()
        {
            w.load(ui.ctx());
        }
    });
    if w.bad {
        let bad = arc_ui::theme::tokens(ui).colors.error;
        ui.colored_label(bad, say.text(&BAD));
    }
}

/// The plan of the building and the plot with their corners to choose from.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a drawing a few meters wide on a screen"
)]
fn plan(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let Some(model) = &w.model else {
        return;
    };
    let t = arc_ui::theme::tokens(ui);
    let size = vec2(ui.available_width(), t.metrics.row_height * 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, say.text(&HOW)));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 4.0, t.colors.field);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in model.corners() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] <= hi[0] {
        let area = rect.shrink(10.0);
        let scale = (f64::from(area.width()) / (hi[0] - lo[0]).max(0.01))
            .min(f64::from(area.height()) / (hi[1] - lo[1]).max(0.01));
        let middle = [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])];
        let at = |p: &[f64; 2]| {
            pos2(
                area.center().x + ((p[0] - middle[0]) * scale) as f32,
                area.center().y - ((p[1] - middle[1]) * scale) as f32,
            )
        };
        for (lines, color) in [
            (&model.plot, t.colors.text_muted),
            (&model.walls, t.colors.text),
        ] {
            for ring in lines {
                painter.add(Shape::closed_line(
                    ring.iter().map(at).collect(),
                    Stroke::new(1.5, color),
                ));
            }
        }
        for p in model.corners() {
            painter.circle_filled(at(p), 2.5, t.colors.text);
        }
        if let Some(p) = &w.corner {
            painter.circle_filled(at(p), 5.0, t.colors.accent);
        }
        if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            let far = |c: &&[f64; 2]| at(c).distance(p);
            w.corner = model
                .corners()
                .min_by(|a, b| far(a).total_cmp(&far(b)))
                .filter(|c| far(c) < 16.0)
                .copied();
        }
    }
    let ground = w.ground;
    length(ui, &say.text(&GROUND), &mut w.ground, (-100.0, 5000.0), 1.0);
    if ground.to_bits() != w.ground.to_bits() {
        w.solve();
    }
    length(ui, &say.text(&HEIGHT), &mut w.height, (-100.0, 1000.0), 1.0);
    let top = w.model.as_ref().map_or(0.0, |m| m.top);
    if ui.button(say.text(&TOP)).clicked() {
        w.height = top - w.ground;
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a place in a picture on a screen"
)]
fn photograph(ui: &mut Ui, w: &mut Window, say: &Say<'_>) {
    let Some(photo) = &w.photo else {
        return;
    };
    let shape = f64::from(photo.size.0) / f64::from(photo.size.1);
    let row = arc_ui::theme::tokens(ui).metrics.row_height;
    let wide = ui.available_width().min(row * 14.0 * shape as f32);
    let (rect, response) = ui.allocate_exact_size(vec2(wide, wide / shape as f32), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, say.text(&FILE)));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    painter.image(photo.texture.id(), rect, all, Color32::WHITE);
    let half = f64::from(rect.height()) / 2.0;
    let at = |s: [f64; 2]| {
        let c = rect.center();
        pos2(c.x + (s[0] * half) as f32, c.y - (s[1] * half) as f32)
    };
    if let (Some(found), Some(model)) = (&w.found, &w.model) {
        let line = |a: [f64; 3], b: [f64; 3], color: Color32| {
            let ends = [a, b].map(|p| photo_match::place(&found.camera, p));
            if let [Some(a), Some(b)] = ends {
                painter.line_segment([at(a), at(b)], Stroke::new(1.5, color));
            }
        };
        let up = |p: [f64; 2], z: f64| [p[0], p[1], z];
        for ring in &model.walls {
            for (k, a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % ring.len()];
                line(up(*a, w.ground), up(b, w.ground), Color32::YELLOW);
                line(up(*a, model.top), up(b, model.top), Color32::YELLOW);
                line(up(*a, w.ground), up(*a, model.top), Color32::YELLOW);
            }
        }
        for ring in &model.plot {
            for (k, a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % ring.len()];
                line(up(*a, w.ground), up(b, w.ground), Color32::LIGHT_BLUE);
            }
        }
    }
    for (k, p) in w.points.iter().enumerate() {
        painter.circle_filled(at(p.shown), 4.0, Color32::RED);
        painter.text(
            at(p.shown) + vec2(6.0, -6.0),
            egui::Align2::LEFT_BOTTOM,
            k + 1,
            egui::FontId::proportional(13.0),
            Color32::RED,
        );
    }
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
        && let Some(corner) = w.corner
        && w.points.len() < MOST
    {
        let c = rect.center();
        let seen = Seen {
            at: [corner[0], corner[1], w.ground + w.height],
            shown: [f64::from(p.x - c.x) / half, f64::from(c.y - p.y) / half],
        };
        // A point marked again moves.
        w.points.retain(|s| s.at != seen.at);
        w.points.push(seen);
        w.solve();
    }
}

fn results(ui: &mut Ui, w: &mut Window, say: &Say<'_>) -> Option<Action> {
    let mut gone = None;
    for (k, p) in w.points.iter().enumerate() {
        ui.horizontal(|ui| {
            let words = [
                ("number", (k + 1).to_string()),
                ("x", say.number(p.at[0], 2)),
                ("y", say.number(p.at[1], 2)),
                ("z", say.number(p.at[2] - w.ground, 2)),
            ];
            ui.label(say.with(&POINT, &words));
            if ui.small_button("\u{d7}").clicked() {
                gone = Some(k);
            }
        });
    }
    if let Some(k) = gone {
        w.points.remove(k);
        w.solve();
    }
    if !w.points.is_empty() && ui.button(say.text(&CLEAR)).clicked() {
        w.points.clear();
        w.found = None;
    }
    let found = w.found?;
    let photo = w.photo.as_ref()?;
    // In halves of the height, so half of it is the part of the whole.
    let off = [("value", say.number(found.off * 50.0, 1))];
    if found.off > FAR_OFF {
        let bad = arc_ui::theme::tokens(ui).colors.error;
        ui.colored_label(bad, say.with(&FAR, &off));
    } else {
        ui.label(say.with(&OFF, &off));
    }
    let words = [
        ("height", say.number(found.camera.eye[2] - w.ground, 1)),
        ("angle", say.number(found.camera.fov.to_degrees(), 0)),
    ];
    ui.label(say.with(&CAMERA, &words));
    kit::field(ui, &say.text(&HOUR), |ui, label| {
        ui.add(
            egui::Slider::new(&mut w.hour, 0.0..=23.75)
                .step_by(0.25)
                .custom_formatter(|v, _| clock(v)),
        )
        .labelled_by(label);
    });
    ui.checkbox(&mut w.fine, say.text(&QUALITY));
    let mut made = None;
    ui.horizontal(|ui| {
        let camera = found.camera;
        if ui.button(say.text(&VIEW)).clicked() {
            made = Some(Action::Intent(
                Intent::new(VIEW_CREATE_3D)
                    .with("eye", serde_json::json!(camera.eye))
                    .with("target", serde_json::json!(camera.target))
                    .with("fov", camera.fov),
            ));
        }
        if kit::primary(ui, &say.text(&SAVE), true).clicked() {
            made = Some(Action::Start(
                Intent::new(SAVE_IMAGE)
                    .with("width", photo.whole.0)
                    .with("height", photo.whole.1)
                    .with("rendering", if w.fine { "photo" } else { "draft" })
                    .with("time", clock(w.hour))
                    .with("photo", photo.file.display().to_string())
                    .with("ground", w.ground)
                    .with(
                        "camera",
                        serde_json::json!({
                            "eye": camera.eye, "target": camera.target, "fov": camera.fov,
                        }),
                    ),
            ));
        }
    });
    made
}
