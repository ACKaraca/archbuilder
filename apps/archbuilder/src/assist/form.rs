//! What to design without words: the kind of building, its storeys, area and dwellings, all of
//! which may stay open, and the designs to choose from side by side.

use arc_base::Result;
use arc_base::error::Value;
use arc_ui::Localize;
use arc_ui::egui::{
    ComboBox, DragValue, Pos2, Rect, Sense, Stroke, StrokeKind, TextStyle, Ui, vec2,
};
use arc_ui::theme::Colors;
use archbuilder_assist::plan::{Plan, Use};
use archbuilder_assist::{Brief, BuildingType, Rules, Shape, options};

use super::{Message, say};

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
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(say(localize, &KIND, &[]));
            ComboBox::from_id_salt("assist-kind")
                .selected_text(name(self.kind))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.kind, None, name(None));
                    for (kind, _) in &KINDS {
                        ui.selectable_value(&mut self.kind, Some(*kind), name(Some(*kind)));
                    }
                })
                .response
                .labelled_by(label.id);
            let shape = |shape: Shape| {
                let message = SHAPES.iter().find(|(s, _)| *s == shape);
                say(localize, message.map_or(&AUTOMATIC, |(_, m)| m), &[])
            };
            // The label and its field go to the next line together.
            ui.allocate_ui(vec2(170.0, ui.spacing().interact_size.y), |ui| {
                ui.horizontal(|ui| {
                    let label = ui.label(say(localize, &SHAPE, &[]));
                    ComboBox::from_id_salt("assist-shape")
                        .selected_text(shape(self.shape))
                        .show_ui(ui, |ui| {
                            for form in Shape::ALL {
                                // A house is a bar or an L.
                                let house =
                                    matches!(form, Shape::Automatic | Shape::Bar | Shape::L);
                                if house || self.kind != Some(BuildingType::House) {
                                    ui.selectable_value(&mut self.shape, form, shape(form));
                                }
                            }
                        })
                        .response
                        .labelled_by(label.id);
                });
            });
            let mut number = |message: &Message, value: DragValue<'_>| {
                // The label and its value go to the next line together.
                let text = say(localize, message, &[]);
                let font = TextStyle::Body.resolve(ui.style());
                let wide = ui
                    .painter()
                    .layout_no_wrap(text.clone(), font, ui.visuals().text_color())
                    .size()
                    .x;
                ui.allocate_ui(vec2(wide + 90.0, ui.spacing().interact_size.y), |ui| {
                    ui.horizontal(|ui| {
                        let label = ui.label(text);
                        ui.add(value.custom_formatter(|v, _| or_automatic(v)))
                            .labelled_by(label.id);
                    });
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
        });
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

    /// The designs below each other; the brief of another one when it is clicked.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        localize: &dyn Localize,
        colors: &Colors,
        enabled: bool,
    ) -> Option<Brief> {
        if self.plans.len() < 2 {
            return None;
        }
        ui.label(say(localize, &CHOOSE, &[]));
        let mut picked = None;
        ui.vertical(|ui| {
            for (i, plan) in self.plans.iter().enumerate() {
                let whole = |v: f64| Value::from(v.round());
                let label = say(
                    localize,
                    &OPTION,
                    &[
                        ("number", super::count(i + 1)),
                        ("area", whole(plan.metrics.gross_area)),
                        ("efficiency", whole(plan.metrics.efficiency * 100.0)),
                    ],
                );
                let chosen = i == self.chosen;
                ui.add_enabled_ui(enabled, |ui| {
                    let button = ui.selectable_label(chosen, label).clicked();
                    if (sketch(ui, plan, chosen, colors, 90.0) || button) && !chosen {
                        picked = Some(i);
                    }
                });
            }
        });
        self.chosen = picked?;
        Some(self.brief())
    }
}

/// The storey most like the others, small; whether it was clicked.
pub fn sketch(ui: &mut Ui, plan: &Plan, chosen: bool, colors: &Colors, tall: f32) -> bool {
    let Some(building) = plan.buildings.first() else {
        return false;
    };
    let Some(storey) = building.storeys.get(1).or(building.storeys.first()) else {
        return false;
    };
    let size = |v: i64| f32::from(i16::try_from(v / 10).unwrap_or(i16::MAX));
    let f = building.footprint;
    let (width, depth) = (size(f.width()).max(1.0), size(f.depth()).max(1.0));
    let room = ui.available_width().max(40.0);
    let scale = ((room - 8.0) / width).min((tall - 8.0) / depth);
    let (area, response) = ui.allocate_exact_size(vec2(room, depth * scale + 8.0), Sense::click());
    let painter = ui.painter_at(area);
    let line = if chosen {
        colors.accent
    } else {
        colors.text_muted
    };
    for cell in &storey.cells {
        let at = |x: i64, y: i64| {
            Pos2::new(
                area.left() + 4.0 + size(x - f.x0) * scale,
                area.bottom() - 4.0 - size(y - f.y0) * scale,
            )
        };
        let rect = Rect::from_two_pos(
            at(cell.rect.x0, cell.rect.y0),
            at(cell.rect.x1, cell.rect.y1),
        );
        // The ways are tinted, so a layout is read at a glance.
        if matches!(
            cell.use_,
            Use::Corridor | Use::Hall | Use::Stair | Use::Elevator | Use::Lobby | Use::FireLobby
        ) {
            painter.rect_filled(rect, 0.0, line.gamma_multiply(0.3));
        }
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, line), StrokeKind::Middle);
    }
    response.clicked()
}
