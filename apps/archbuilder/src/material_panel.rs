//! The materials panel: the materials of the active document, one of them in a form. Edits are
//! made in the form and sent together by Apply as one `archbuilder.material.set`, so one undo
//! step; New, Delete and "From types" send their commands. Which material a name in a layer
//! means is decided by the model ([`archbuilder_model::material`]); this panel only shows it.
//! Also the color of a material for the 3D view ([`shade`]) and the elements to draw again when
//! a material changes ([`dependents`]).

use arc_app::shell::{Action, Panel, PanelContext};
use arc_base::math::Point3;
use arc_base::{Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::Snapshot;
use arc_doc::events::Changes;
use arc_gpu::{Extraction, ImageItem, MeshInstance, MeshItem, RenderItem};
use arc_mesh::{NormalWeighting, TriMesh};
use arc_ui::egui::{self, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_commands::material::{
    MATERIAL_CREATE, MATERIAL_CREATE_MISSING, MATERIAL_DELETE, MATERIAL_SET, color_text,
};
use archbuilder_io::material::MATERIAL_SET_PICTURE;
use archbuilder_model::material::{Class, Library, Material, Pattern};
use archbuilder_model::spatial;
use archbuilder_model::texture::{self, Texture};
use archbuilder_model::types::{CEILING, FLOOR, MATERIAL, ROOF, WALL};

use crate::properties::kit;

/// A message of the application.
struct Message {
    message_id: &'static str,
}

const NONE: Message = Message {
    message_id: "ab-materials-none",
};
const NONE_HINT: Message = Message {
    message_id: "ab-materials-none-hint",
};
const ABOUT: Message = Message {
    message_id: "ab-materials-section-about",
};
const LOOK: Message = Message {
    message_id: "ab-materials-section-look",
};
const PHYSICS: Message = Message {
    message_id: "ab-materials-section-physics",
};
const ADD: Message = Message {
    message_id: "ab-materials-add",
};
const NEW_NAME: Message = Message {
    message_id: "ab-materials-new-name",
};
const FROM_TYPES: Message = Message {
    message_id: "ab-materials-from-types",
};
const APPLY: Message = Message {
    message_id: "ab-materials-apply",
};
const REVERT: Message = Message {
    message_id: "ab-materials-revert",
};
const DELETE: Message = Message {
    message_id: "ab-materials-delete",
};

const CLASSES: [(Class, Message); 10] = [
    (
        Class::Generic,
        Message {
            message_id: "ab-material-class-generic",
        },
    ),
    (
        Class::Concrete,
        Message {
            message_id: "ab-material-class-concrete",
        },
    ),
    (
        Class::Masonry,
        Message {
            message_id: "ab-material-class-masonry",
        },
    ),
    (
        Class::Metal,
        Message {
            message_id: "ab-material-class-metal",
        },
    ),
    (
        Class::Wood,
        Message {
            message_id: "ab-material-class-wood",
        },
    ),
    (
        Class::Insulation,
        Message {
            message_id: "ab-material-class-insulation",
        },
    ),
    (
        Class::Gypsum,
        Message {
            message_id: "ab-material-class-gypsum",
        },
    ),
    (
        Class::Glass,
        Message {
            message_id: "ab-material-class-glass",
        },
    ),
    (
        Class::Earth,
        Message {
            message_id: "ab-material-class-earth",
        },
    ),
    (
        Class::Finish,
        Message {
            message_id: "ab-material-class-finish",
        },
    ),
];

const PATTERNS: [(Pattern, Message); 13] = [
    (
        Pattern::None,
        Message {
            message_id: "ab-material-pattern-none",
        },
    ),
    (
        Pattern::Solid,
        Message {
            message_id: "ab-material-pattern-solid",
        },
    ),
    (
        Pattern::Concrete,
        Message {
            message_id: "ab-material-pattern-concrete",
        },
    ),
    (
        Pattern::Brick,
        Message {
            message_id: "ab-material-pattern-brick",
        },
    ),
    (
        Pattern::InsulationSoft,
        Message {
            message_id: "ab-material-pattern-insulation-soft",
        },
    ),
    (
        Pattern::InsulationRigid,
        Message {
            message_id: "ab-material-pattern-insulation-rigid",
        },
    ),
    (
        Pattern::Wood,
        Message {
            message_id: "ab-material-pattern-wood",
        },
    ),
    (
        Pattern::Earth,
        Message {
            message_id: "ab-material-pattern-earth",
        },
    ),
    (
        Pattern::Gravel,
        Message {
            message_id: "ab-material-pattern-gravel",
        },
    ),
    (
        Pattern::Gypsum,
        Message {
            message_id: "ab-material-pattern-gypsum",
        },
    ),
    (
        Pattern::Steel,
        Message {
            message_id: "ab-material-pattern-steel",
        },
    ),
    (
        Pattern::Tile,
        Message {
            message_id: "ab-material-pattern-tile",
        },
    ),
    (
        Pattern::Sand,
        Message {
            message_id: "ab-material-pattern-sand",
        },
    ),
];

const TEXTURES: [(Texture, Message); 14] = [
    (
        Texture::None,
        Message {
            message_id: "ab-material-texture-none",
        },
    ),
    (
        Texture::Brick,
        Message {
            message_id: "ab-material-texture-brick",
        },
    ),
    (
        Texture::Block,
        Message {
            message_id: "ab-material-texture-block",
        },
    ),
    (
        Texture::Tile,
        Message {
            message_id: "ab-material-texture-tile",
        },
    ),
    (
        Texture::Planks,
        Message {
            message_id: "ab-material-texture-planks",
        },
    ),
    (
        Texture::Parquet,
        Message {
            message_id: "ab-material-texture-parquet",
        },
    ),
    (
        Texture::Stone,
        Message {
            message_id: "ab-material-texture-stone",
        },
    ),
    (
        Texture::Concrete,
        Message {
            message_id: "ab-material-texture-concrete",
        },
    ),
    (
        Texture::Plaster,
        Message {
            message_id: "ab-material-texture-plaster",
        },
    ),
    (
        Texture::RoofTile,
        Message {
            message_id: "ab-material-texture-roof-tile",
        },
    ),
    (
        Texture::Seam,
        Message {
            message_id: "ab-material-texture-seam",
        },
    ),
    (
        Texture::Gravel,
        Message {
            message_id: "ab-material-texture-gravel",
        },
    ),
    (
        Texture::Grass,
        Message {
            message_id: "ab-material-texture-grass",
        },
    ),
    (
        Texture::Picture,
        Message {
            message_id: "ab-material-texture-picture",
        },
    ),
];

/// The numbers of the form: parameter name, label, upper bound and the value of a material.
type Number = (
    &'static str,
    Message,
    (f64, f64),
    fn(&mut Material) -> &mut f64,
);

const NUMBERS: [Number; 9] = [
    (
        "texture_size",
        Message {
            message_id: "ab-materials-texture-size",
        },
        archbuilder_model::texture::SIZE_RANGE,
        |m| &mut m.texture_size,
    ),
    (
        "transparency",
        Message {
            message_id: "ab-materials-transparency",
        },
        archbuilder_model::material::UNIT_RANGE,
        |m| &mut m.transparency,
    ),
    (
        "density",
        Message {
            message_id: "ab-materials-density",
        },
        archbuilder_model::material::DENSITY_RANGE,
        |m| &mut m.density,
    ),
    (
        "conductivity",
        Message {
            message_id: "ab-materials-conductivity",
        },
        archbuilder_model::material::CONDUCTIVITY_RANGE,
        |m| &mut m.conductivity,
    ),
    (
        "vapor_resistance",
        Message {
            message_id: "ab-materials-vapor",
        },
        archbuilder_model::material::VAPOR_RANGE,
        |m| &mut m.vapor_resistance,
    ),
    (
        "heat_capacity",
        Message {
            message_id: "ab-materials-heat-capacity",
        },
        archbuilder_model::material::HEAT_CAPACITY_RANGE,
        |m| &mut m.heat_capacity,
    ),
    (
        "carbon_factor",
        Message {
            message_id: "ab-materials-carbon",
        },
        archbuilder_model::material::CARBON_RANGE,
        |m| &mut m.carbon_factor,
    ),
    (
        "unit_cost",
        Message {
            message_id: "ab-materials-cost",
        },
        archbuilder_model::material::COST_RANGE,
        |m| &mut m.unit_cost,
    ),
    (
        "roughness",
        Message {
            message_id: "ab-materials-roughness",
        },
        archbuilder_model::material::UNIT_RANGE,
        |m| &mut m.roughness,
    ),
];

const NAME: Message = Message {
    message_id: "ab-materials-name",
};
const CLASS: Message = Message {
    message_id: "ab-materials-class",
};
const PATTERN: Message = Message {
    message_id: "ab-materials-pattern",
};
const TEXTURE: Message = Message {
    message_id: "ab-materials-texture",
};
const TEXTURE_ANGLE: Message = Message {
    message_id: "ab-materials-texture-angle",
};
const TEXTURE_FILE: Message = Message {
    message_id: "ab-materials-texture-file",
};
const COLOR: Message = Message {
    message_id: "ab-materials-color",
};
const CUT_COLOR: Message = Message {
    message_id: "ab-materials-cut-color",
};
const KEYNOTE: Message = Message {
    message_id: "ab-materials-keynote",
};
const DESCRIPTION: Message = Message {
    message_id: "ab-materials-description",
};

fn say(localize: &dyn Localize, message: &Message) -> String {
    localize
        .message(message.message_id, &[])
        .unwrap_or_else(|| message.message_id.to_owned())
}

/// The 3D color of the material named `name`, or `fallback` when there is no such material.
#[must_use]
pub fn shade(library: &Library, name: &str, fallback: Color) -> Color {
    library.get(name).map_or(fallback, Material::shade)
}

/// Adds `mesh` around `origin` to `extraction` with the look of the material named `name`: its
/// texture, else its color, else `fallback`.
///
/// # Errors
/// The errors of the normals of a mesh that is too large.
pub fn cover(
    extraction: &mut Extraction,
    snapshot: &Snapshot,
    library: &Library,
    name: &str,
    fallback: Color,
    (mesh, origin): (TriMesh, Point3),
) -> Result<()> {
    let covering = library
        .id(name)
        .and_then(|id| texture::covering(snapshot, id));
    // The texture lies along the normals of the faces.
    let mesh = if covering.is_some() {
        let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
        mesh.with_normals(NormalWeighting::Flat, 0.0, &tolerance, &limits)?
    } else {
        mesh
    };
    let geometry = extraction.add_geometry(mesh, origin);
    let color = shade(library, name, fallback);
    let mut instance = MeshInstance::new(color);
    instance.finish = library
        .get(name)
        .map_or_else(|| crate::finish::of_color(color), crate::finish::of);
    let mesh = MeshItem {
        geometry,
        origin,
        instances: vec![instance],
    };
    extraction.items.push(match covering {
        Some(c) => RenderItem::Surface(ImageItem {
            mesh,
            pixels: c.pixels,
            place: c.place,
        }),
        None => RenderItem::Mesh(mesh),
    });
    Ok(())
}

/// Adds `solids` with the look of the material named `name`, else in the color `fallback`; a solid
/// without corners stands at the height `base`.
///
/// # Errors
/// The errors of a solid that has no mesh, and `base.cancelled`.
pub fn cover_solids(
    extraction: &mut Extraction,
    snapshot: &Snapshot,
    (name, fallback): (&str, Color),
    solids: &[arc_geom::Polyhedron],
    base: f64,
    cancel: &arc_base::Cancel,
) -> Result<()> {
    let library = Library::of(snapshot);
    for solid in solids {
        cancel.check()?;
        let mesh = TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
        let origin = solid
            .vertices()
            .first()
            .copied()
            .unwrap_or_else(|| Point3::new(0.0, 0.0, base));
        cover(
            extraction,
            snapshot,
            &library,
            name,
            fallback,
            (mesh, origin),
        )?;
    }
    Ok(())
}

/// The elements to draw again after a commit that changed a material: every layered element and
/// every element of one material.
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    if !by_type.keys().any(|k| k.as_str() == MATERIAL) {
        return Vec::new();
    }
    [
        WALL,
        FLOOR,
        ROOF,
        archbuilder_model::types::ROOF_EXTRUSION,
        CEILING,
    ]
    .into_iter()
    .chain(archbuilder_model::types::MATERIAL_KEYS)
    .flat_map(|key| spatial::objects(snapshot, key))
    .map(|o| o.id)
    .collect()
}

/// The parameters of `archbuilder.material.set` for the values of `draft` that differ from
/// `saved`; `None` when nothing differs.
#[must_use]
pub fn changes(id: ObjectId, saved: &Material, draft: &Material) -> Option<Intent> {
    if saved == draft {
        return None;
    }
    let mut intent = Intent::new(MATERIAL_SET).with("material", id.to_string());
    let mut text = |name: &str, old: &str, new: &str| {
        if old != new {
            intent = std::mem::replace(&mut intent, Intent::new(MATERIAL_SET)).with(name, new);
        }
    };
    text("name", &saved.name, &draft.name);
    text("class", saved.class.name(), draft.class.name());
    text(
        "cut_pattern",
        saved.cut_pattern.name(),
        draft.cut_pattern.name(),
    );
    text("color", &color_text(saved.color), &color_text(draft.color));
    text("texture", saved.texture.name(), draft.texture.name());
    let cut = |m: &Material| m.cut_color.map(color_text).unwrap_or_default();
    text("cut_color", &cut(saved), &cut(draft));
    text("keynote", &saved.keynote, &draft.keynote);
    text("description", &saved.description, &draft.description);
    if (saved.texture_angle - draft.texture_angle).abs() > f64::EPSILON {
        intent = intent.with("texture_angle", draft.texture_angle.to_degrees());
    }
    let (mut a, mut b) = (saved.clone(), draft.clone());
    for (name, _, _, value) in &NUMBERS {
        let new = *value(&mut b);
        if (*value(&mut a) - new).abs() > f64::EPSILON {
            intent = intent.with(name, new);
        }
    }
    Some(intent)
}

/// An sRGB color button over a linear color.
pub(crate) fn color_button(ui: &mut Ui, color: &mut Color) {
    let hex = color_text(*color);
    let byte = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .unwrap_or(0)
    };
    let mut srgb = [byte(1), byte(3), byte(5)];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        let [r, g, b] = srgb.map(|c| {
            let s = f32::from(c) / 255.0;
            if s <= 0.040_45 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        });
        *color = Color::new(r, g, b, 1.0);
    }
}

/// The panel.
#[derive(Default)]
pub struct MaterialPanel {
    /// The material in the form.
    chosen: Option<ObjectId>,
    /// The material as read when the form was filled, and the form.
    form: Option<(ObjectId, Material, Material)>,
    /// The name typed for a new material.
    new_name: String,
}

impl MaterialPanel {
    fn form(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let localize = cx.localize;
        let separator = archbuilder_model::units::decimal_separator(cx.language);
        let Some((id, _, draft)) = self.form.as_mut() else {
            return;
        };
        let mut pick = None;
        let number = |ui: &mut Ui, draft: &mut Material, number: &Number| {
            let (_, message, (low, high), value) = number;
            let step = ((high - low) / 1.0e4).clamp(0.01, 10.0);
            kit::field(ui, &say(localize, message), |ui, label| {
                let field = kit::number(value(draft))
                    .range(*low..=*high)
                    .speed(step)
                    .custom_formatter(move |v, _| {
                        archbuilder_model::schedule::plain(v).replace('.', &separator.to_string())
                    })
                    .custom_parser(|t| t.trim().replace(',', ".").parse().ok());
                ui.add(field).labelled_by(label);
            });
        };
        let text = |ui: &mut Ui, message: &Message, text: &mut String| {
            kit::field(ui, &say(localize, message), |ui, label| {
                let wide = ui.available_width();
                ui.add(kit::edit(text).desired_width(wide))
                    .labelled_by(label);
            });
        };
        kit::spread(ui, 3, kit::FORM, |ui, part| match part {
            0 => kit::section(ui, "material-about", &say(localize, &ABOUT), |ui| {
                text(ui, &NAME, &mut draft.name);
                let name = |class: Class| {
                    CLASSES
                        .iter()
                        .find(|(c, _)| *c == class)
                        .map(|(_, m)| say(localize, m))
                        .unwrap_or_default()
                };
                kit::field(ui, &say(localize, &CLASS), |ui, label| {
                    let _ = kit::combo("ab-materials-class")
                        .width(ui.available_width())
                        .selected_text(name(draft.class))
                        .show_ui(ui, |ui| {
                            for (class, _) in &CLASSES {
                                ui.selectable_value(&mut draft.class, *class, name(*class));
                            }
                        })
                        .response
                        .labelled_by(label);
                });
                text(ui, &KEYNOTE, &mut draft.keynote);
                text(ui, &DESCRIPTION, &mut draft.description);
            }),
            1 => kit::section(ui, "material-look", &say(localize, &LOOK), |ui| {
                let name = |pattern: Pattern| {
                    PATTERNS
                        .iter()
                        .find(|(p, _)| *p == pattern)
                        .map(|(_, m)| say(localize, m))
                        .unwrap_or_default()
                };
                kit::field(ui, &say(localize, &COLOR), |ui, _| {
                    color_button(ui, &mut draft.color);
                });
                kit::field(ui, &say(localize, &PATTERN), |ui, label| {
                    let _ = kit::combo("ab-materials-pattern")
                        .width(ui.available_width())
                        .selected_text(name(draft.cut_pattern))
                        .show_ui(ui, |ui| {
                            for (pattern, _) in &PATTERNS {
                                let text = name(*pattern);
                                ui.selectable_value(&mut draft.cut_pattern, *pattern, text);
                            }
                        })
                        .response
                        .labelled_by(label);
                });
                kit::field(ui, &say(localize, &CUT_COLOR), |ui, label| {
                    let mut own = draft.cut_color.is_some();
                    if ui.checkbox(&mut own, "").labelled_by(label).changed() {
                        draft.cut_color = own.then_some(draft.color);
                    }
                    if let Some(color) = draft.cut_color.as_mut() {
                        color_button(ui, color);
                    }
                });
                if texture_rows(ui, localize, draft) {
                    let intent = Intent::new(MATERIAL_SET_PICTURE);
                    pick = Some(intent.with("material", id.to_string()));
                }
                for n in NUMBERS.iter().filter(|n| is_look(n)) {
                    number(ui, draft, n);
                }
            }),
            _ => kit::section(ui, "material-physics", &say(localize, &PHYSICS), |ui| {
                for n in NUMBERS.iter().filter(|n| !is_look(n)) {
                    number(ui, draft, n);
                }
            }),
        });
        cx.actions.extend(pick.map(Action::Intent));
    }
}

/// The texture of `draft` with its turn; whether a picture is asked for.
fn texture_rows(ui: &mut Ui, localize: &dyn Localize, draft: &mut Material) -> bool {
    kit::field(ui, &say(localize, &TEXTURE), |ui, label| {
        let name = |texture: Texture| {
            TEXTURES
                .iter()
                .find(|(t, _)| *t == texture)
                .map(|(_, m)| say(localize, m))
                .unwrap_or_default()
        };
        let _ = kit::combo("ab-materials-texture")
            .width(ui.available_width())
            .selected_text(name(draft.texture))
            .show_ui(ui, |ui| {
                for (texture, _) in &TEXTURES {
                    let text = name(*texture);
                    ui.selectable_value(&mut draft.texture, *texture, text);
                }
            })
            .response
            .labelled_by(label);
    });
    let picked = kit::action(ui, "underlay", &say(localize, &TEXTURE_FILE), true).clicked();
    kit::field(ui, &say(localize, &TEXTURE_ANGLE), |ui, label| {
        let mut degrees = draft.texture_angle.to_degrees();
        let field = kit::number(&mut degrees)
            .range(-360.0..=360.0)
            .max_decimals(1)
            .suffix("°");
        if ui.add(field).labelled_by(label).changed() {
            draft.texture_angle = degrees.to_radians();
        }
    });
    picked
}

/// Whether a number is about how the material looks, not about its physics.
fn is_look(number: &Number) -> bool {
    matches!(number.0, "texture_size" | "transparency" | "roughness")
}

impl Panel for MaterialPanel {
    fn flush(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(tab) = cx.tab.and_then(|t| cx.app.tab(t).ok()) else {
            return;
        };
        let snapshot = tab.document().snapshot();
        let library = Library::of(&snapshot);
        let all: Vec<(ObjectId, &Material)> = library.iter().collect();
        if !self
            .chosen
            .is_some_and(|c| all.iter().any(|(i, _)| *i == c))
        {
            self.chosen = all.first().map(|(i, _)| *i);
        }
        let (chosen, new_name) = (&mut self.chosen, &mut self.new_name);
        let mut run = Vec::new();
        let current = *chosen;
        kit::header(
            ui,
            |ui| {
                let label = say(cx.localize, &DELETE);
                if kit::delete(ui, &label, current.is_some()).clicked()
                    && let Some(id) = current
                {
                    run.push(Intent::new(MATERIAL_DELETE).with("material", id.to_string()));
                }
                let label = say(cx.localize, &FROM_TYPES);
                if kit::tool(ui, "parameters", &label, true).clicked() {
                    run.push(Intent::new(MATERIAL_CREATE_MISSING));
                }
                kit::popup(ui, "plus", &say(cx.localize, &ADD), |ui| {
                    let hint = say(cx.localize, &NEW_NAME);
                    let field = ui.add(kit::edit(new_name).hint_text(hint));
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let name = new_name.trim().to_owned();
                    let label = say(cx.localize, &ADD);
                    let clicked = kit::primary(ui, &label, !name.is_empty()).clicked();
                    if clicked || (entered && !name.is_empty()) {
                        run.push(Intent::new(MATERIAL_CREATE).with("name", name));
                        new_name.clear();
                        ui.close();
                    }
                });
            },
            |ui| {
                let name = all
                    .iter()
                    .find(|(i, _)| Some(*i) == *chosen)
                    .map_or_else(|| say(cx.localize, &NONE), |(_, m)| m.name.clone());
                kit::combo("ab-materials-choose")
                    .width(ui.available_width().min(320.0))
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (id, m) in &all {
                            ui.selectable_value(chosen, Some(*id), &m.name);
                        }
                    });
            },
        );
        cx.actions.extend(run.into_iter().map(Action::Intent));
        // The form follows the choice and the document: an applied, undone or foreign change
        // fills it again.
        let current = all
            .iter()
            .find(|(i, _)| Some(*i) == self.chosen)
            .map(|(i, m)| (*i, (*m).clone()));
        match current {
            Some((id, material)) => {
                if !self
                    .form
                    .as_ref()
                    .is_some_and(|(i, saved, _)| *i == id && *saved == material)
                {
                    self.form = Some((id, material.clone(), material));
                }
            }
            None => self.form = None,
        }
        let Some((id, saved, draft)) = self.form.as_mut() else {
            let hint = say(cx.localize, &NONE_HINT);
            kit::empty(ui, &say(cx.localize, &NONE), &hint, None);
            return;
        };
        if let Some(intent) = changes(*id, saved, draft) {
            let (apply, revert) = (say(cx.localize, &APPLY), say(cx.localize, &REVERT));
            match kit::decision(ui, "ab-materials-decision", &apply, &revert, true) {
                Some(true) => cx.actions.push(Action::Intent(intent)),
                Some(false) => *draft = saved.clone(),
                None => {}
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("ab-materials")
            .auto_shrink([false, false])
            .show(ui, |ui| self.form(ui, cx));
    }
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn apply_sends_only_what_changed() {
        let id = ObjectId::from_u128(3);
        let saved = Material::of_class("Brick", Class::Masonry);
        assert!(changes(id, &saved, &saved).is_none());
        let mut draft = saved.clone();
        draft.density = 1700.0;
        draft.cut_pattern = Pattern::Solid;
        let intent = changes(id, &saved, &draft).unwrap();
        assert_eq!(intent.command, MATERIAL_SET);
        let mut keys: Vec<&str> = intent.params.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["cut_pattern", "density", "material"]);
    }
}
