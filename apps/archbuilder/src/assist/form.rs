//! What to design without words: the kind of building, its storeys, area and dwellings, all of
//! which may stay open, and the designs to choose from side by side.

use arc_base::Result;
use arc_base::error::Value;
use arc_ui::Localize;
use arc_ui::controls::{focus_ring, hairline};
use arc_ui::egui::{
    DragValue, Painter, Pos2, Rect, Role, Sense, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo,
    vec2,
};
use arc_ui::theme::tokens;
use archbuilder_assist::plan::{Plan, Use};
use archbuilder_assist::{Brief, BuildingType, Rules, Shape, options};

use super::{Message, say};
use crate::properties::kit;

const KIND: Message = Message {
    message_id: "ab-assist-form-kind",
};
const OPEN: Message = Message {
    message_id: "ab-assist-form-open",
};
const STOREYS: Message = Message {
    message_id: "ab-assist-form-storeys",
};
const AREA: Message = Message {
    message_id: "ab-assist-form-area",
};
const DWELLINGS: Message = Message {
    message_id: "ab-assist-form-dwellings",
};
const AUTOMATIC: Message = Message {
    message_id: "ab-assist-form-automatic",
};
const CHOOSE: Message = Message {
    message_id: "ab-assist-form-choose",
};
const OPTION: Message = Message {
    message_id: "ab-assist-form-option",
};
const KINDS: [(BuildingType, Message); 9] = [
    (
        BuildingType::House,
        Message {
            message_id: "ab-assist-kind-house",
        },
    ),
    (
        BuildingType::Apartment,
        Message {
            message_id: "ab-assist-kind-apartment",
        },
    ),
    (
        BuildingType::Estate,
        Message {
            message_id: "ab-assist-kind-estate",
        },
    ),
    (
        BuildingType::Office,
        Message {
            message_id: "ab-assist-kind-office",
        },
    ),
    (
        BuildingType::School,
        Message {
            message_id: "ab-assist-kind-school",
        },
    ),
    (
        BuildingType::Clinic,
        Message {
            message_id: "ab-assist-kind-clinic",
        },
    ),
    (
        BuildingType::Public,
        Message {
            message_id: "ab-assist-kind-public",
        },
    ),
    (
        BuildingType::Hotel,
        Message {
            message_id: "ab-assist-kind-hotel",
        },
    ),
    (
        BuildingType::Dormitory,
        Message {
            message_id: "ab-assist-kind-dormitory",
        },
    ),
];
const SHAPE: Message = Message {
    message_id: "ab-assist-form-shape",
};
const SHAPES: [(Shape, Message); 5] = [
    (
        Shape::Bar,
        Message {
            message_id: "ab-assist-shape-bar",
        },
    ),
    (
        Shape::L,
        Message {
            message_id: "ab-assist-shape-l",
        },
    ),
    (
        Shape::U,
        Message {
            message_id: "ab-assist-shape-u",
        },
    ),
    (
        Shape::Courtyard,
        Message {
            message_id: "ab-assist-shape-courtyard",
        },
    ),
    (
        Shape::T,
        Message {
            message_id: "ab-assist-shape-t",
        },
    ),
];
/// How many designs there are to choose from.
const COUNT: u32 = 3;

/// The fields; zero and no kind leave the choice to the design.
#[derive(Default)]
pub struct Form {
    kind: Option<BuildingType>,
    shape: Shape,
    storeys: u32,
    area: f64,
    units: u32,
}

impl Form {
    pub fn show(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        let automatic = say(localize, &AUTOMATIC, &[]);
        let name = |kind: Option<BuildingType>| {
            let message = KINDS.iter().find(|(k, _)| Some(*k) == kind);
            say(localize, message.map_or(&OPEN, |(_, m)| m), &[])
        };
        let or_automatic = |value: f64| {
            if value > 0.0 {
                value.round().to_string()
            } else {
                automatic.clone()
            }
        };
        kit::field(ui, &say(localize, &KIND, &[]), |ui, label| {
            let _ = kit::combo("assist-kind")
                .width(ui.available_width())
                .selected_text(name(self.kind))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.kind, None, name(None));
                    for (kind, _) in &KINDS {
                        ui.selectable_value(&mut self.kind, Some(*kind), name(Some(*kind)));
                    }
                })
                .response
                .labelled_by(label);
        });
        let shape = |shape: Shape| {
            let message = SHAPES.iter().find(|(s, _)| *s == shape);
            say(localize, message.map_or(&AUTOMATIC, |(_, m)| m), &[])
        };
        kit::field(ui, &say(localize, &SHAPE, &[]), |ui, label| {
            let _ = kit::combo("assist-shape")
                .width(ui.available_width())
                .selected_text(shape(self.shape))
                .show_ui(ui, |ui| {
                    for form in Shape::ALL {
                        // A house is a bar or an L.
                        let house = matches!(form, Shape::Automatic | Shape::Bar | Shape::L);
                        if house || self.kind != Some(BuildingType::House) {
                            ui.selectable_value(&mut self.shape, form, shape(form));
                        }
                    }
                })
                .response
                .labelled_by(label);
        });
        let mut number = |message: &Message, value: DragValue<'_>| {
            kit::field(ui, &say(localize, message, &[]), |ui, label| {
                ui.add(value.custom_formatter(|v, _| or_automatic(v)))
                    .labelled_by(label);
            });
        };
        let storeys = DragValue::new(&mut self.storeys);
        number(&STOREYS, storeys.range(0..=40).speed(0.1));
        let area = DragValue::new(&mut self.area);
        number(&AREA, area.range(0.0..=100_000.0).speed(5.0));
        if self.kind.is_some_and(BuildingType::residential)
            && self.kind != Some(BuildingType::House)
        {
            let units = DragValue::new(&mut self.units);
            number(&DWELLINGS, units.range(0..=400).speed(0.2));
        }
    }

    /// Whether no field says anything.
    pub fn is_open(&self) -> bool {
        self.kind.is_none()
            && self.shape == Shape::Automatic
            && self.storeys == 0
            && self.area <= 0.0
            && self.units == 0
    }

    /// The brief of the text with what the fields say in its place.
    pub fn over(&self, text: Brief) -> Brief {
        Brief {
            building_type: self.kind.unwrap_or(text.building_type),
            shape: if self.shape == Shape::Automatic {
                text.shape
            } else {
                self.shape
            },
            storeys: Some(self.storeys).filter(|n| *n > 0).or(text.storeys),
            gross_area: Some(self.area).filter(|a| *a > 0.0).or(text.gross_area),
            units: Some(self.units)
                .filter(|n| *n > 0 && self.kind != Some(BuildingType::House))
                .or(text.units),
            ..text
        }
    }
}

/// The designs for one brief, and the one that was chosen.
#[derive(Default)]
pub struct Options {
    brief: Brief,
    plans: Vec<Plan>,
    chosen: usize,
}

impl Options {
    /// The designs for `brief`, the best first.
    ///
    /// # Errors
    /// The refusals of the brief and of the layouts.
    pub fn of(brief: Brief) -> Result<Self> {
        let rules = Rules::named(brief.rules.as_deref().unwrap_or("default"))?;
        Ok(Self {
            plans: options(&brief, &rules, COUNT)?,
            brief,
            chosen: 0,
        })
    }

    /// The chosen design.
    pub fn plan(&self) -> Option<&Plan> {
        self.plans.get(self.chosen)
    }

    /// The brief that gives the chosen design again.
    pub fn brief(&self) -> Brief {
        let plan = self.plan();
        Brief {
            seed: plan.map(|p| p.seed),
            shape: plan.map_or(self.brief.shape, |p| p.brief.shape),
            ..self.brief.clone()
        }
    }

    /// The designs side by side; the brief of another one when it is clicked.
    pub fn show(&mut self, ui: &mut Ui, localize: &dyn Localize, enabled: bool) -> Option<Brief> {
        if self.plans.len() < 2 {
            return None;
        }
        ui.label(arc_ui::fonts::title(say(localize, &CHOOSE, &[])));
        let m = tokens(ui).metrics;
        let mut picked = None;
        // As many columns as leave each picture the width of five rows.
        let gap = m.margin;
        let fit = (ui.available_width() + gap) / (m.row_height * 5.0 + gap);
        let columns = (1..=self.plans.len()).rev().find(|n| fit >= whole(*n));
        let columns = columns.unwrap_or(1);
        let wide = (ui.available_width() - gap * whole(columns - 1)) / whole(columns);
        for (row, plans) in self.plans.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, plan) in plans.iter().enumerate() {
                    let i = row * columns + column;
                    let rounded = |v: f64| Value::from(v.round());
                    let label = say(
                        localize,
                        &OPTION,
                        &[
                            ("number", super::count(i + 1)),
                            ("area", rounded(plan.metrics.gross_area)),
                            ("efficiency", rounded(plan.metrics.efficiency * 100.0)),
                        ],
                    );
                    let chosen = i == self.chosen;
                    let clicked = ui
                        .add_enabled_ui(enabled, |ui| card(ui, plan, &label, chosen, wide))
                        .inner;
                    if clicked && !chosen {
                        picked = Some(i);
                    }
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
        self.chosen = picked?;
        Some(self.brief())
    }
}

/// A small number as a factor.
fn whole(n: usize) -> f32 {
    u16::try_from(n).map_or(f32::MAX, f32::from)
}

/// One design to choose, `wide` points wide: its plan over its figures, the chosen one in a line
/// of the accent color with a check. Whether it was clicked.
fn card(ui: &mut Ui, plan: &Plan, label: &str, chosen: bool, wide: f32) -> bool {
    let t = tokens(ui);
    let (c, m) = (&t.colors, &t.metrics);
    let font = TextStyle::Small.resolve(ui.style());
    let color = if chosen { c.text } else { c.text_muted };
    let room = wide - m.spacing * 2.0;
    let text = ui.painter().layout(label.to_owned(), font, color, room);
    let picture = m.row_height * 3.5;
    // Two lines of figures, so that all cards are of one height.
    let figures = text.size().y.max(m.text_small * 2.8);
    let size = vec2(wide, picture + figures + m.spacing * 2.0);
    let (area, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), chosen, label));
    let painter = ui.painter_at(area);
    let fill = if response.hovered() {
        c.hover
    } else {
        c.viewport
    };
    painter.rect_filled(area, m.radius_control, fill);
    let above = Rect::from_min_size(area.min, vec2(wide, picture));
    draw(&painter, plan, above.shrink(m.margin), ui);
    painter.galley(
        above.left_bottom() + vec2(m.spacing, m.spacing * 0.5),
        text,
        color,
    );
    let line = if chosen {
        Stroke::new(m.focus_stroke, c.accent)
    } else {
        hairline(&t)
    };
    painter.rect_stroke(area, m.radius_control, line, StrokeKind::Inside);
    if chosen && let Some(check) = kit::icon(ui, "check", m.icon * 0.75, c.on_accent) {
        let corner =
            Rect::from_min_size(area.right_top() - vec2(m.icon, 0.0), vec2(m.icon, m.icon));
        painter.rect_filled(corner, m.radius_small, c.accent);
        check.paint_at(ui, corner.shrink(m.icon * 0.125));
    }
    focus_ring(&painter, &response, area, &t);
    response.clicked()
}

/// The chosen design while its building is made, as wide as `ui` and not higher than `tall`.
pub fn sketch(ui: &mut Ui, plan: &Plan, tall: f32) {
    let m = tokens(ui).metrics;
    let size = vec2(ui.available_width(), tall);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, m.radius_control, tokens(ui).colors.viewport);
    draw(&painter, plan, area.shrink(m.margin * 2.0), ui);
}

/// The storey most like the others in the middle of `area`: the outer walls strong, those between
/// rooms light, the ways tinted, so a layout is read at a glance.
fn draw(painter: &Painter, plan: &Plan, area: Rect, ui: &Ui) {
    let Some(building) = plan.buildings.first() else {
        return;
    };
    let Some(storey) = building.storeys.get(1).or(building.storeys.first()) else {
        return;
    };
    let t = tokens(ui);
    let (c, m) = (&t.colors, &t.metrics);
    let size = |v: i64| f32::from(i16::try_from(v / 10).unwrap_or(i16::MAX));
    let f = building.footprint;
    let (width, depth) = (size(f.width()).max(1.0), size(f.depth()).max(1.0));
    let scale = (area.width() / width).min(area.height() / depth);
    let place = Rect::from_center_size(area.center(), vec2(width, depth) * scale);
    let at = |x: i64, y: i64| {
        Pos2::new(
            place.left() + size(x - f.x0) * scale,
            place.bottom() - size(y - f.y0) * scale,
        )
    };
    for cell in &storey.cells {
        if matches!(
            cell.use_,
            Use::Corridor | Use::Hall | Use::Stair | Use::Elevator | Use::Lobby | Use::FireLobby
        ) {
            let r = cell.rect;
            let rect = Rect::from_two_pos(at(r.x0, r.y0), at(r.x1, r.y1));
            painter.rect_filled(rect, 0.0, c.control);
        }
    }
    let inner = Stroke::new(m.stroke, c.text_muted);
    let outer = Stroke::new(m.stroke * 2.0, c.text);
    // The outer walls last, over the ends of the inner ones.
    for outside in [false, true] {
        for cell in &storey.cells {
            let r = cell.rect;
            let (x, y) = (i64::midpoint(r.x0, r.x1), i64::midpoint(r.y0, r.y1));
            // Each side with a point just beyond its middle.
            for (from, to, beyond) in [
                ((r.x0, r.y0), (r.x1, r.y0), (x, r.y0 - 1)),
                ((r.x0, r.y1), (r.x1, r.y1), (x, r.y1 + 1)),
                ((r.x0, r.y0), (r.x0, r.y1), (r.x0 - 1, y)),
                ((r.x1, r.y0), (r.x1, r.y1), (r.x1 + 1, y)),
            ] {
                let other = storey.cells.iter().find(|o| {
                    let q = o.rect;
                    (q.x0..=q.x1).contains(&beyond.0) && (q.y0..=q.y1).contains(&beyond.1)
                });
                // Cells of one room have no wall between them.
                if other.is_none() != outside || other.is_some_and(|o| o.room == cell.room) {
                    continue;
                }
                let line = if outside { outer } else { inner };
                painter.line_segment([at(from.0, from.1), at(to.0, to.1)], line);
            }
        }
    }
}
