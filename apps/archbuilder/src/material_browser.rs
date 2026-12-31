//! The material browser: a window over the materials of the project and those of the starter
//! library, with a picture of each, and tabs that hold the rows of the material form
//! ([`crate::material_panel`]). Every change is one command: Apply, New, Duplicate, Delete, Add
//! to project, Import and Paste are each one undo step.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_base::bitmap::Bitmap;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Color32, Pos2, Sense, Ui, Vec2};
use arc_ui::{Intent, Localize};
use archbuilder_commands::material::{
    MATERIAL_ADD_FROM_LIBRARY, MATERIAL_CREATE, MATERIAL_DELETE, MATERIAL_DUPLICATE, color_text,
};
use archbuilder_io::material::{
    MATERIAL_EXPORT, MATERIAL_IMPORT, MATERIAL_PASTE, MATERIAL_SET_PICTURE, exchange_text,
};
use archbuilder_model::material::{Class, Library, Material, Pattern, used_names};
use archbuilder_model::materials::{self, Entry};
use archbuilder_model::{names, texture};

use crate::material_panel::{
    self as form, APPLY, CLASSES, DELETE, EDIT, Message, REVERT, class_name, say,
};
use crate::properties::kit;

const TITLE: Message = Message {
    message_id: "ab-materials-browser",
};
const LANGUAGE: Message = Message {
    message_id: "ab-materials-language",
};
const PROJECT: Message = Message {
    message_id: "ab-materials-project",
};
const LIBRARY: Message = Message {
    message_id: "ab-materials-library",
};
const SEARCH: Message = Message {
    message_id: "ab-materials-search",
};
const ALL_CLASSES: Message = Message {
    message_id: "ab-materials-all-classes",
};
const NEW: Message = Message {
    message_id: "ab-materials-add",
};
const NEW_NAME: Message = Message {
    message_id: "ab-materials-untitled",
};
const DUPLICATE: Message = Message {
    message_id: "ab-materials-duplicate",
};
const REPLACE: Message = Message {
    message_id: "ab-materials-replace",
};
const EXPORT: Message = Message {
    message_id: "ab-materials-export",
};
const IMPORT: Message = Message {
    message_id: "ab-materials-import",
};
const COPY: Message = Message {
    message_id: "ab-materials-copy",
};
const PASTE: Message = Message {
    message_id: "ab-materials-paste",
};
const CONFLICT: Message = Message {
    message_id: "ab-materials-conflict",
};
const KEEP: Message = Message {
    message_id: "ab-materials-conflict-keep",
};
const OVERWRITE: Message = Message {
    message_id: "ab-materials-conflict-overwrite",
};
const RENAME: Message = Message {
    message_id: "ab-materials-conflict-rename",
};
const ADD_TO_PROJECT: Message = Message {
    message_id: "ab-materials-add-to-project",
};
const FROM_PROJECT: Message = Message {
    message_id: "ab-materials-from-project",
};
const IN_USE: Message = Message {
    message_id: "ab-materials-in-use",
};
const NOTHING: Message = Message {
    message_id: "ab-materials-nothing",
};
const CHOOSE_ONE: Message = Message {
    message_id: "ab-materials-choose-one",
};
const CHOOSE: Message = Message {
    message_id: "ab-materials-choose",
};
const TAB_IDENTITY: Message = Message {
    message_id: "ab-materials-section-about",
};
const TAB_GRAPHICS: Message = Message {
    message_id: "ab-materials-tab-graphics",
};
const TAB_APPEARANCE: Message = Message {
    message_id: "ab-materials-section-look",
};
const TAB_PHYSICAL: Message = Message {
    message_id: "ab-materials-tab-physical",
};
const TAB_THERMAL: Message = Message {
    message_id: "ab-materials-tab-thermal",
};

const TABS: [Message; 5] = [
    TAB_IDENTITY,
    TAB_GRAPHICS,
    TAB_APPEARANCE,
    TAB_PHYSICAL,
    TAB_THERMAL,
];

/// What an import does with a name the project has, and its label.
const CONFLICTS: [(&str, Message); 3] =
    [("keep", KEEP), ("overwrite", OVERWRITE), ("rename", RENAME)];

/// The most pictures of materials kept.
const MOST_PICTURES: usize = 256;

/// What was copied, for pasting into this or another open project.
static COPIED: Mutex<String> = Mutex::new(String::new());

#[derive(Default)]
struct Window {
    open: bool,
    /// Whether the library is listed instead of the project.
    library: bool,
    search: String,
    class: Option<Class>,
    /// The material of the project in the form.
    chosen: Option<ObjectId>,
    /// A material to choose by name, as soon as the project is read.
    wanted: Option<String>,
    /// The material of the library shown.
    key: Option<&'static str>,
    /// The checked rows: identifiers of project materials, keys of library materials.
    checked: BTreeSet<String>,
    tab: usize,
    form: Option<(ObjectId, Material, Material)>,
    /// What takes the place of a used material that is deleted.
    replacement: Option<ObjectId>,
    conflict: usize,
    pictures: HashMap<u64, egui::TextureHandle>,
}

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::default());
}

/// Opens the window, or closes it when it is open.
pub fn toggle() {
    WINDOW.with_borrow_mut(|w| w.open = !w.open);
}

/// Opens the window with the material `id` of the project chosen.
pub fn open(id: Option<ObjectId>) {
    WINDOW.with_borrow_mut(|w| {
        w.open = true;
        w.library = false;
        w.chosen = id.or(w.chosen);
    });
}

/// The button beside a material typed as `name`: the materials of the project and the library to
/// choose from, and "Edit..." of the typed one. A library material that is chosen is
/// noted in `taken` and comes into the project when the layers are applied.
pub fn choice(
    ui: &mut Ui,
    localize: &dyn Localize,
    snapshot: &Snapshot,
    name: &mut String,
    taken: &mut Vec<Taken>,
) {
    kit::picker(ui, "materials", &say(localize, &CHOOSE), |ui| {
        if ui.button(say(localize, &EDIT)).clicked() {
            open(None);
            WINDOW.with_borrow_mut(|w| w.wanted = Some(name.clone()));
            ui.close();
        }
        ui.separator();
        let language = say(localize, &LANGUAGE);
        let project = Library::of(snapshot);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for (_, m) in project.iter() {
                    if ui.button(&m.name).clicked() {
                        name.clone_from(&m.name);
                        ui.close();
                    }
                }
                ui.separator();
                kit::muted(ui, say(localize, &LIBRARY));
                for entry in materials::starter() {
                    let title = entry.name(&language);
                    if project.get(title).is_none() && ui.button(title).clicked() {
                        title.clone_into(name);
                        taken.push(Taken {
                            key: entry.key,
                            language: language.clone(),
                            name: title.to_owned(),
                        });
                        ui.close();
                    }
                }
            });
    });
}

/// A library material chosen in a layer that is still a draft: the command that applies the
/// draft adds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// The key in the library.
    pub key: &'static str,
    /// The language its name is in.
    pub language: String,
    /// The name the layer was given.
    pub name: String,
}

fn add_intent(keys: &[&str], language: &str) -> Intent {
    Intent::new(MATERIAL_ADD_FROM_LIBRARY)
        .with("keys", serde_json::json!(keys))
        .with("language", language)
}

/// The sRGB bytes of a linear color.
fn srgb(color: arc_base::Color) -> [f32; 3] {
    let [r, g, b, _] = color.to_srgb8();
    [r, g, b].map(f32::from)
}

/// A ball of the material: its texture lit from the upper left, with its shine and transparency.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "sides are small, and channels are clamped to a byte"
)]
fn ball(m: &Material, pixels: Option<&Bitmap>, side: usize) -> egui::ColorImage {
    let plain = srgb(m.color);
    let shine = 1.0 - m.roughness.clamp(0.0, 1.0) as f32;
    let light = [-0.45_f32, 0.55, 0.70];
    let mut out = Vec::with_capacity(side * side);
    for row in 0..side {
        for column in 0..side {
            let x = (column as f32 + 0.5) / side as f32 * 2.0 - 1.0;
            let y = 1.0 - (row as f32 + 0.5) / side as f32 * 2.0;
            let off = x.hypot(y);
            if off > 1.0 {
                out.push(Color32::TRANSPARENT);
                continue;
            }
            let z = (1.0 - off * off).sqrt();
            let base = pixels
                .and_then(|p| {
                    let at = |k: usize, of: u32| (k * of as usize / side).min(of as usize - 1);
                    let start =
                        (at(row, p.height()) * p.width() as usize + at(column, p.width())) * 4;
                    let rgb = p.rgba().get(start..start + 3)?;
                    Some([rgb[0], rgb[1], rgb[2]].map(f32::from))
                })
                .unwrap_or(plain);
            let facing = (x * light[0] + y * light[1] + z * light[2]).max(0.0);
            let mirrored = (2.0 * facing * z - light[2]).max(0.0);
            let gloss = mirrored.powf(4.0 + 60.0 * shine) * shine;
            let diffuse = if m.extra.emission > 0.0 {
                1.1
            } else if m.extra.metallic {
                0.25 + 0.55 * facing
            } else {
                0.35 + 0.7 * facing
            };
            let [r, g, b] = [0, 1, 2].map(|c| {
                // A metal reflects in its own color.
                let tint = if m.extra.metallic { base[c] } else { 255.0 };
                (base[c] * diffuse + tint * gloss).clamp(0.0, 255.0) as u8
            });
            let alpha = 1.0 - 0.75 * m.transparency.clamp(0.0, 1.0) as f32 * z;
            let alpha = (alpha * 255.0).round() as u8;
            out.push(Color32::from_rgba_unmultiplied(r, g, b, alpha));
        }
    }
    egui::ColorImage::new([side, side], out)
}

/// A square that shows a pattern in its color, four pixels for a millimeter on the sheet.
fn pattern_square(ui: &mut Ui, pattern: Pattern, color: Option<arc_base::Color>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(96.0, 48.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    let [r, g, b] = color.map_or([140.0; 3], srgb).map(|c| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a byte"
        )]
        let byte = c as u8;
        byte
    });
    let ink = Color32::from_rgb(r, g, b);
    if pattern == Pattern::Solid {
        painter.rect_filled(rect, 0.0, ink);
    }
    for line in pattern.lines() {
        #[expect(clippy::cast_possible_truncation, reason = "a few millimeters")]
        let px = |v: f64| (v * 4.0) as f32;
        #[expect(clippy::cast_possible_truncation, reason = "an angle")]
        let (sin, cos) = (line.angle as f32).to_radians().sin_cos();
        // Up on the sheet is up on the screen.
        let (along, across) = (Vec2::new(cos, -sin), Vec2::new(-sin, -cos));
        let origin = rect.left_bottom() + Vec2::new(px(line.origin.x), -px(line.origin.y));
        let dashes: Vec<f32> = line.dashes.iter().map(|d| px(*d)).collect();
        let whole: f32 = dashes.iter().map(|d| d.abs()).sum();
        for k in -64_i16..=64 {
            let start: Pos2 =
                origin + (along * px(line.shift) + across * px(line.spacing)) * f32::from(k);
            // The part of the endless line near the square.
            let middle = (rect.center() - start).dot(along);
            let (from, to) = (middle - 60.0, middle + 60.0);
            let stroke = |a: f32, b: f32| {
                let ends = [start + along * a, start + along * b];
                painter.line_segment(ends, egui::Stroke::new(1.0, ink));
            };
            if whole <= 0.0 {
                stroke(from, to);
                continue;
            }
            let mut at = (from / whole).floor() * whole;
            while at < to {
                for d in &dashes {
                    if *d >= 0.0 {
                        stroke(at, at + d.max(1.0));
                    }
                    at += d.abs();
                }
            }
        }
    }
}

impl Window {
    /// The picture of a material, made once for each look.
    fn picture(
        &mut self,
        ui: &Ui,
        m: &Material,
        covering: Option<&Arc<Bitmap>>,
        side: usize,
    ) -> egui::TextureHandle {
        let mut hash = DefaultHasher::new();
        side.hash(&mut hash);
        color_text(m.color).hash(&mut hash);
        m.texture.code().hash(&mut hash);
        for value in [m.roughness, m.transparency, m.extra.emission.min(1.0)] {
            value.to_bits().hash(&mut hash);
        }
        m.extra.metallic.hash(&mut hash);
        covering.map(Arc::as_ptr).hash(&mut hash);
        let key = hash.finish();
        if let Some(found) = self.pictures.get(&key) {
            return found.clone();
        }
        if self.pictures.len() >= MOST_PICTURES {
            self.pictures.clear();
        }
        let made = covering.is_none().then(|| texture::repeat(m)).flatten();
        let image = ball(m, covering.map(Arc::as_ref).or(made.as_ref()), side);
        let handle = ui.ctx().load_texture(
            format!("ab-material-{key}"),
            image,
            egui::TextureOptions::LINEAR,
        );
        self.pictures.insert(key, handle.clone());
        handle
    }

    fn filters(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        ui.horizontal(|ui| {
            for (library, label) in [(false, &PROJECT), (true, &LIBRARY)] {
                if ui
                    .selectable_label(self.library == library, say(localize, label))
                    .clicked()
                    && self.library != library
                {
                    self.library = library;
                    self.checked.clear();
                }
            }
        });
        kit::search_field(ui, &mut self.search, &say(localize, &SEARCH));
        let name = |class: Option<Class>| {
            class.map_or_else(|| say(localize, &ALL_CLASSES), |c| class_name(localize, c))
        };
        kit::combo("ab-browser-class")
            .width(ui.available_width())
            .selected_text(name(self.class))
            .show_ui(ui, |ui| {
                let classes = CLASSES.iter().map(|(c, _)| Some(*c));
                for class in std::iter::once(None).chain(classes) {
                    ui.selectable_value(&mut self.class, class, name(class));
                }
            });
    }

    /// One row: its check, its picture, its name and whether it is used.
    fn entry_row(
        &mut self,
        ui: &mut Ui,
        (id, chosen): (&str, bool),
        (m, covering, name): (&Material, Option<&Arc<Bitmap>>, &str),
        used: Option<&str>,
    ) -> bool {
        ui.horizontal(|ui| {
            let mut checked = self.checked.contains(id);
            if ui.checkbox(&mut checked, "").changed() {
                if checked {
                    self.checked.insert(id.to_owned());
                } else {
                    self.checked.remove(id);
                }
            }
            let picture = self.picture(ui, m, covering, 48);
            ui.add(egui::Image::new(&picture).fit_to_exact_size(Vec2::splat(24.0)));
            let clicked = ui.selectable_label(chosen, name).clicked();
            if let Some(hint) = used {
                kit::muted(ui, "●").on_hover_text(hint);
            }
            clicked
        })
        .inner
    }

    fn list(&mut self, ui: &mut Ui, localize: &dyn Localize, snapshot: &Snapshot, language: &str) {
        let wanted = names::fold(&self.search);
        let row = 28.0;
        let area = egui::ScrollArea::vertical()
            .id_salt("ab-browser-list")
            .auto_shrink([false, false]);
        if self.library {
            let shown: Vec<&Entry> = materials::starter()
                .iter()
                .filter(|e| self.class.is_none_or(|c| e.class() == c) && e.matches(&wanted))
                .collect();
            if shown.is_empty() {
                kit::note(ui, &say(localize, &NOTHING));
            }
            let project = Library::of(snapshot);
            area.show_rows(ui, row, shown.len(), |ui, rows| {
                for entry in shown.get(rows).unwrap_or_default() {
                    let m = entry.material(language);
                    let there = project.get(&m.name).map(|_| say(localize, &IN_USE));
                    let chosen = self.key == Some(entry.key);
                    let look = (&m, None, m.name.as_str());
                    if self.entry_row(ui, (entry.key, chosen), look, there.as_deref()) {
                        self.key = Some(entry.key);
                    }
                }
            });
            return;
        }
        let library = Library::of(snapshot);
        let used: BTreeSet<String> = used_names(snapshot)
            .iter()
            .map(|n| names::fold(n))
            .collect();
        let shown: Vec<(ObjectId, &Material)> = library
            .iter()
            .filter(|(_, m)| {
                self.class.is_none_or(|c| m.class == c)
                    && (names::fold(&m.name).contains(&wanted)
                        || names::fold(&m.extra.keywords).contains(&wanted))
            })
            .collect();
        if shown.is_empty() {
            kit::note(ui, &say(localize, &NOTHING));
        }
        area.show_rows(ui, row, shown.len(), |ui, rows| {
            for (id, m) in shown.get(rows).unwrap_or_default() {
                let covering = texture::covering(snapshot, *id).map(|c| c.pixels);
                let hint = used
                    .contains(&names::fold(&m.name))
                    .then(|| say(localize, &IN_USE));
                let chosen = self.chosen == Some(*id);
                let look = (*m, covering.as_ref(), m.name.as_str());
                if self.entry_row(ui, (&id.to_string(), chosen), look, hint.as_deref()) {
                    self.chosen = Some(*id);
                }
            }
        });
    }

    /// The buttons under the list of the project or of the library.
    fn buttons(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        language: &str,
        run: &mut Vec<Intent>,
    ) {
        if self.library {
            let mut keys: Vec<&str> = materials::starter()
                .iter()
                .map(|e| e.key)
                .filter(|k| self.checked.contains(*k))
                .collect();
            if keys.is_empty() {
                keys.extend(self.key);
            }
            let label = say(localize, &ADD_TO_PROJECT);
            if kit::primary(ui, &label, !keys.is_empty()).clicked() {
                run.push(add_intent(&keys, language));
                self.checked.clear();
            }
            return;
        }
        self.project_buttons(ui, localize, snapshot, run);
    }

    /// New, Duplicate, Delete and what a delete puts in the place of a used material.
    fn edit_buttons(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        run: &mut Vec<Intent>,
    ) {
        let project = Library::of(snapshot);
        ui.horizontal_wrapped(|ui| {
            if ui.button(say(localize, &NEW)).clicked() {
                let base = say(localize, &NEW_NAME);
                let name = std::iter::once(base.clone())
                    .chain((2..).map(|n| format!("{base} ({n})")))
                    .find(|n| project.get(n).is_none())
                    .unwrap_or(base);
                run.push(Intent::new(MATERIAL_CREATE).with("name", name));
            }
            let chosen = self.chosen.map(|id| id.to_string());
            let one = |command| {
                chosen
                    .as_ref()
                    .map(|id| Intent::new(command).with("material", id.as_str()))
            };
            let duplicate = egui::Button::new(say(localize, &DUPLICATE));
            if ui.add_enabled(chosen.is_some(), duplicate).clicked() {
                run.extend(one(MATERIAL_DUPLICATE));
            }
            let used = self.chosen.is_some_and(|id| {
                project.iter().any(|(i, m)| {
                    i == id && used_names(snapshot).iter().any(|n| names::same(n, &m.name))
                })
            });
            if used {
                let other = |id: Option<ObjectId>| {
                    project
                        .iter()
                        .find(|(i, _)| Some(*i) == id)
                        .map_or_else(|| say(localize, &REPLACE), |(_, m)| m.name.clone())
                };
                kit::combo("ab-browser-replace")
                    .selected_text(other(self.replacement))
                    .show_ui(ui, |ui| {
                        for (id, m) in project.iter().filter(|(i, _)| Some(*i) != self.chosen) {
                            ui.selectable_value(&mut self.replacement, Some(id), &m.name);
                        }
                    });
            }
            let replacement = self.replacement.filter(|r| used && Some(*r) != self.chosen);
            let ready = chosen.is_some() && (!used || replacement.is_some());
            let delete = egui::Button::new(say(localize, &DELETE));
            if ui.add_enabled(ready, delete).clicked()
                && let Some(mut intent) = one(MATERIAL_DELETE)
            {
                if let Some(other) = replacement {
                    intent = intent.with("replacement", other.to_string());
                }
                run.push(intent);
                self.replacement = None;
            }
        });
    }

    /// Export, import, copy and paste.
    fn project_buttons(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        run: &mut Vec<Intent>,
    ) {
        self.edit_buttons(ui, localize, snapshot, run);
        // The checked materials; without any, all go to a file and the chosen one is copied.
        let checked: Vec<ObjectId> = Library::of(snapshot)
            .iter()
            .map(|(id, _)| id)
            .filter(|id| self.checked.contains(&id.to_string()))
            .collect();
        ui.horizontal_wrapped(|ui| {
            if ui.button(say(localize, &EXPORT)).clicked() {
                let ids: Vec<String> = checked.iter().map(ToString::to_string).collect();
                run.push(Intent::new(MATERIAL_EXPORT).with("materials", serde_json::json!(ids)));
            }
            let conflict = CONFLICTS.get(self.conflict).map_or("keep", |c| c.0);
            if ui.button(say(localize, &IMPORT)).clicked() {
                run.push(Intent::new(MATERIAL_IMPORT).with("conflict", conflict));
            }
            let ids: Vec<ObjectId> = if checked.is_empty() {
                self.chosen.into_iter().collect()
            } else {
                checked.clone()
            };
            let copy = egui::Button::new(say(localize, &COPY));
            if ui.add_enabled(!ids.is_empty(), copy).clicked()
                && let Ok((text, _)) = exchange_text(snapshot, &ids)
            {
                *COPIED.lock().unwrap_or_else(PoisonError::into_inner) = text;
            }
            let copied = COPIED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let paste = egui::Button::new(say(localize, &PASTE));
            if ui.add_enabled(!copied.is_empty(), paste).clicked() {
                run.push(
                    Intent::new(MATERIAL_PASTE)
                        .with("text", copied)
                        .with("conflict", conflict),
                );
            }
        });
        kit::field(ui, &say(localize, &CONFLICT), |ui, label| {
            let name = |k: usize| {
                CONFLICTS
                    .get(k)
                    .map(|c| say(localize, &c.1))
                    .unwrap_or_default()
            };
            let _ = kit::combo("ab-browser-conflict")
                .width(ui.available_width())
                .selected_text(name(self.conflict))
                .show_ui(ui, |ui| {
                    for k in 0..CONFLICTS.len() {
                        ui.selectable_value(&mut self.conflict, k, name(k));
                    }
                })
                .response
                .labelled_by(label);
        });
        if ui.button(say(localize, &FROM_PROJECT)).clicked() {
            run.push(Intent::new(crate::shortcuts::ui::LIBRARY));
        }
    }

    /// The tabs of the material on the right.
    fn details(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        language: &str,
        run: &mut Vec<Intent>,
    ) {
        let project = Library::of(snapshot);
        // The form follows the choice and the document.
        let current = if self.library {
            None
        } else {
            project.iter().find(|(i, _)| Some(*i) == self.chosen)
        };
        match current {
            Some((id, m)) => {
                if !self
                    .form
                    .as_ref()
                    .is_some_and(|(i, saved, _)| *i == id && saved == m)
                {
                    self.form = Some((id, m.clone(), m.clone()));
                }
            }
            None => self.form = None,
        }
        let shown = if self.library {
            self.key
                .and_then(materials::find)
                .map(|e| e.material(language))
        } else {
            self.form.as_ref().map(|(_, _, draft)| draft.clone())
        };
        let Some(mut draft) = shown else {
            kit::note(ui, &say(localize, &CHOOSE_ONE));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for (k, tab) in TABS.iter().enumerate() {
                ui.selectable_value(&mut self.tab, k, say(localize, tab));
            }
        });
        ui.separator();
        if let Some((id, saved, edited)) = &mut self.form
            && let Some(intent) = form::changes(*id, saved, edited)
        {
            let (apply, revert) = (say(localize, &APPLY), say(localize, &REVERT));
            match kit::decision(ui, "ab-browser-decision", &apply, &revert, true) {
                Some(true) => run.push(intent),
                Some(false) => {
                    edited.clone_from(saved);
                    draft.clone_from(saved);
                }
                None => {}
            }
        }
        let id = self.form.as_ref().map(|f| f.0);
        egui::ScrollArea::vertical()
            .id_salt("ab-browser-details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // A material of the library is only looked at.
                let own = !self.library;
                let covering = id
                    .filter(|_| draft.texture == texture::Texture::Picture)
                    .and_then(|id| texture::covering(snapshot, id))
                    .map(|c| c.pixels);
                if self.tab == 2 {
                    let picture = self.picture(ui, &draft, covering.as_ref(), 128);
                    ui.add(egui::Image::new(&picture).fit_to_exact_size(Vec2::splat(128.0)));
                }
                ui.add_enabled_ui(own, |ui| match self.tab {
                    0 => form::identity_rows(ui, localize, &mut draft),
                    1 => {
                        form::surface_rows(ui, localize, &mut draft);
                        pattern_square(ui, draft.extra.surface_pattern, draft.extra.surface_color);
                        form::cut_rows(ui, localize, &mut draft);
                        pattern_square(ui, draft.cut_pattern, draft.cut_color);
                    }
                    2 => {
                        let picked = form::appearance_rows(ui, localize, &mut draft);
                        if picked && let Some(id) = id {
                            run.push(
                                Intent::new(MATERIAL_SET_PICTURE).with("material", id.to_string()),
                            );
                        }
                    }
                    3 => form::physical_rows(ui, localize, &mut draft),
                    _ => form::thermal_rows(ui, localize, &mut draft),
                });
            });
        if let Some((_, _, edited)) = &mut self.form {
            *edited = draft;
        }
    }
}

/// Draws the window while it is open and a project is shown.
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
        if let Some(name) = w.wanted.take() {
            let found = Library::of(&snapshot).id(&name);
            w.library = false;
            w.chosen = found.or(w.chosen);
        }
        let (localize, language) = (cx.localize, cx.language);
        let (mut run, mut stays) = (Vec::new(), true);
        egui::Window::new(say(localize, &TITLE))
            .id(egui::Id::unique("ab-material-browser"))
            .open(&mut stays)
            .resizable(true)
            .default_size([760.0, 520.0])
            .default_pos(ui.ctx().content_rect().center() - egui::vec2(380.0, 260.0))
            .show(ui.ctx(), |ui| {
                egui::Panel::left(egui::Id::unique("ab-browser-left"))
                    .default_size(300.0)
                    .show(ui, |ui| {
                        w.filters(ui, localize);
                        egui::Panel::bottom(egui::Id::unique("ab-browser-buttons"))
                            .resizable(false)
                            .show(ui, |ui| {
                                w.buttons(ui, localize, &snapshot, language, &mut run);
                            });
                        w.list(ui, localize, &snapshot, language);
                    });
                w.details(ui, localize, &snapshot, language, &mut run);
            });
        w.open = stays;
        // A window command is the controller's; the shell knows no such command.
        cx.actions.extend(run.into_iter().map(|intent| {
            if intent.command == crate::shortcuts::ui::LIBRARY {
                Action::Start(intent)
            } else {
                Action::Intent(intent)
            }
        }));
    });
}
