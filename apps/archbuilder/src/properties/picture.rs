//! The small picture of a type: layers to scale (standing for walls, lying for floors, roofs and
//! ceilings) or the front view of a door or window, and the choice list of types that shows it.

use arc_app::shell::PanelContext;
use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use arc_ui::Localize;
use arc_ui::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2};
use arc_ui::theme::{Colors, Theme, tokens};
use archbuilder_model::element_type::{self as et, Function, InsertType, Layers, TypeKind};
use archbuilder_model::insert::Operation;

use super::kit;

/// The most layers drawn and the most types listed.
const MAX_LAYERS: usize = 64;
const MAX_ROWS: usize = 500;

/// A message of the catalog.
struct Message {
    message_id: &'static str,
}

const SEARCH: Message = Message {
    message_id: "ab-types-search",
};
const NOTHING: Message = Message {
    message_id: "ab-types-search-none",
};

/// The color of a layer by what it does.
pub(crate) fn layer_color(function: Function, colors: &Colors) -> Color32 {
    match function {
        Function::Structure => colors.text_muted,
        Function::Substrate => colors.text_disabled,
        Function::Thermal => colors.warning,
        Function::Membrane => colors.info,
        Function::Finish => colors.control_hover,
    }
}

/// The layers from the exterior (or top) side, to scale.
pub(crate) fn layered(ui: &Ui, rect: Rect, layers: &Layers, standing: bool, theme: &Theme) {
    let total = layers.total();
    let line = Stroke::new(theme.metrics.stroke, theme.colors.border);
    ui.painter()
        .rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    if total <= 0.0 {
        return;
    }
    let length = if standing {
        rect.width()
    } else {
        rect.height()
    };
    let mut at = 0.0_f32;
    for layer in layers.layers.iter().take(MAX_LAYERS) {
        #[allow(clippy::cast_possible_truncation, reason = "pixels")]
        let size = (layer.thickness / total) as f32 * length;
        let cell = if standing {
            Rect::from_min_size(
                pos2(rect.left() + at, rect.top()),
                Vec2::new(size, rect.height()),
            )
        } else {
            Rect::from_min_size(
                pos2(rect.left(), rect.top() + at),
                Vec2::new(rect.width(), size),
            )
        };
        let color = layer_color(layer.function, &theme.colors);
        if layer.function == Function::Membrane {
            ui.painter().line_segment(
                [
                    cell.min,
                    if standing {
                        cell.left_bottom()
                    } else {
                        cell.right_top()
                    },
                ],
                Stroke::new(theme.metrics.indicator, color),
            );
        } else {
            ui.painter().rect_filled(cell, 0.0, color);
            ui.painter()
                .rect_stroke(cell, 0.0, line, StrokeKind::Middle);
        }
        at += size;
    }
}

/// The front of a door or window to the proportions of its size.
pub(crate) fn front(ui: &Ui, rect: Rect, insert: &InsertType, door: bool, theme: &Theme) {
    let (w, h) = (insert.width.max(0.01), insert.height.max(0.01));
    #[allow(clippy::cast_possible_truncation, reason = "pixels")]
    let scale = (f64::from(rect.width()) / w).min(f64::from(rect.height()) / h) as f32;
    #[allow(clippy::cast_possible_truncation, reason = "pixels")]
    let size = Vec2::new(w as f32 * scale, h as f32 * scale);
    let outer = Rect::from_center_size(rect.center(), size);
    let line = Stroke::new(theme.metrics.stroke, theme.colors.text_muted);
    let painter = ui.painter();
    painter.rect_stroke(outer, 0.0, line, StrokeKind::Inside);
    let inner = outer.shrink((size.x.min(size.y) * 0.1).max(1.0));
    painter.rect_stroke(inner, 0.0, line, StrokeKind::Inside);
    match insert.operation {
        Operation::DoubleSwing | Operation::Sliding | Operation::Folding => {
            painter.line_segment([inner.center_top(), inner.center_bottom()], line);
        }
        Operation::SingleSwing | Operation::Casement => {
            painter.line_segment([inner.left_top(), inner.right_center()], line);
            painter.line_segment([inner.right_center(), inner.left_bottom()], line);
        }
        _ => {}
    }
    if door {
        painter.circle_filled(
            pos2(inner.right() - inner.width() * 0.2, inner.center().y),
            theme.metrics.stroke * 1.5,
            line.color,
        );
    }
}

/// The picture of the type `object` of `kind` in a box of `size`.
pub(crate) fn picture(ui: &mut Ui, size: Vec2, kind: TypeKind, object: &Object) -> egui::Response {
    let theme = tokens(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    if kind.layered() {
        if let Some(layers) = Layers::from_values(&object.values) {
            layered(ui, rect, &layers, kind == TypeKind::Wall, &theme);
        }
    } else if let Some(insert) = InsertType::from_values(&object.values) {
        front(ui, rect, &insert, kind == TypeKind::Door, &theme);
    }
    response
}

/// The thickness of a layered type or the size of a door or window, in millimeters.
pub(crate) fn measure(kind: TypeKind, object: &Object) -> String {
    let mm = |m: f64| (m * 1000.0).round();
    if kind.layered() {
        Layers::from_values(&object.values)
            .map(|l| format!("{} mm", mm(l.total())))
            .unwrap_or_default()
    } else {
        InsertType::from_values(&object.values)
            .map(|t| format!("{} × {}", mm(t.width), mm(t.height)))
            .unwrap_or_default()
    }
}

/// The choice list of the types of `kind`: each with its picture, name and size, with a search
/// field. Returns the type picked.
pub(crate) fn type_choice(
    ui: &mut Ui,
    cx: &PanelContext<'_>,
    snapshot: &Snapshot,
    kind: TypeKind,
    current: Option<ObjectId>,
) -> Option<ObjectId> {
    let localize: &dyn Localize = cx.localize;
    let say = |m: &Message| {
        localize
            .message(m.message_id, &[])
            .unwrap_or_else(|| m.message_id.to_owned())
    };
    let types = et::of_kind(snapshot, kind);
    let theme = tokens(ui);
    let thumb = Vec2::new(theme.metrics.row_height * 1.6, theme.metrics.row_height);
    let mut picked = None;
    ui.horizontal(|ui| {
        let shown = current.and_then(|id| types.iter().find(|t| t.id == id));
        if let Some(t) = shown {
            picture(ui, thumb, kind, t);
        }
        let _ = kit::combo(("archbuilder-type-choice", kind.key()))
            .width(ui.available_width())
            .selected_text(shown.map(|t| et::name(t).to_owned()).unwrap_or_default())
            .height(theme.metrics.row_height * 14.0)
            .show_ui(ui, |ui| {
                let id = ui.make_persistent_id("search");
                let mut text = ui.data_mut(|d| d.get_temp::<String>(id).unwrap_or_default());
                kit::search_field(ui, &mut text, &say(&SEARCH));
                let wanted = text.to_lowercase();
                ui.data_mut(|d| d.insert_temp(id, text));
                let mut any = false;
                for t in types
                    .iter()
                    .filter(|t| et::name(t).to_lowercase().contains(&wanted))
                    .take(MAX_ROWS)
                {
                    any = true;
                    ui.horizontal(|ui| {
                        picture(ui, thumb, kind, t);
                        let on = current == Some(t.id);
                        let label = format!("{}   {}", et::name(t), measure(kind, t));
                        if ui.selectable_label(on, label).clicked() && !on {
                            picked = Some(t.id);
                            ui.close();
                        }
                    });
                }
                if !any {
                    kit::muted(ui, say(&NOTHING));
                }
            });
    });
    picked
}
