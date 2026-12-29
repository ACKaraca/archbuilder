//! The division of a door or window type into panes, in the type panel: a picture of it to scale
//! in which a pane is picked by a click, ready divisions to start from, and the number, the size
//! and the way of opening of the columns and rows.

use arc_ui::Localize;
use arc_ui::egui::{self, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use arc_ui::theme::tokens;
use archbuilder_model::sash::{LEAST, MAX_COLUMNS, MAX_ROWS, Pane, Sash, Sashes, Size};

use crate::properties::kit;
use crate::type_panel::{Message, say};

const DIVISION: Message = Message {
    message_id: "ab-sash-division",
};
const SINGLE: Message = Message {
    message_id: "ab-sash-single",
};
const OWN: Message = Message {
    message_id: "ab-sash-own",
};
const COLUMNS: Message = Message {
    message_id: "ab-sash-columns",
};
const ROWS: Message = Message {
    message_id: "ab-sash-rows",
};
const COLUMN_WIDTH: Message = Message {
    message_id: "ab-sash-column-width",
};
const ROW_HEIGHT: Message = Message {
    message_id: "ab-sash-row-height",
};
const SHARE: Message = Message {
    message_id: "ab-sash-share",
};
const OPENS: Message = Message {
    message_id: "ab-sash-opens",
};
const NO_ROOM: Message = Message {
    message_id: "ab-sash-no-room",
};
const HINT: Message = Message {
    message_id: "ab-sash-hint",
};

/// The ways a pane opens, in the order of [`Sash::ALL`].
const WAYS: [Message; 12] = [
    Message {
        message_id: "ab-sash-fixed",
    },
    Message {
        message_id: "ab-sash-turn-left",
    },
    Message {
        message_id: "ab-sash-turn-right",
    },
    Message {
        message_id: "ab-sash-tilt",
    },
    Message {
        message_id: "ab-sash-tilt-turn-left",
    },
    Message {
        message_id: "ab-sash-tilt-turn-right",
    },
    Message {
        message_id: "ab-sash-awning",
    },
    Message {
        message_id: "ab-sash-slide-left",
    },
    Message {
        message_id: "ab-sash-slide-right",
    },
    Message {
        message_id: "ab-sash-panel",
    },
    Message {
        message_id: "ab-sash-door-left",
    },
    Message {
        message_id: "ab-sash-door-right",
    },
];

/// Divisions to start from, for windows and for doors.
const WINDOWS: [(Message, &str); 6] = [
    (
        Message {
            message_id: "ab-sash-ready-two",
        },
        "1=1:turn_left|1=1:tilt_turn_right",
    ),
    (
        Message {
            message_id: "ab-sash-ready-three",
        },
        "1=1:turn_left|1=1:fixed|1=1:tilt_turn_right",
    ),
    (
        Message {
            message_id: "ab-sash-ready-transom",
        },
        "1=1:tilt_turn_left/0.4m:tilt",
    ),
    (
        Message {
            message_id: "ab-sash-ready-spandrel",
        },
        "1=0.5m:fixed/1:turn_left|1=0.5m:fixed/1:tilt_turn_right",
    ),
    (
        Message {
            message_id: "ab-sash-ready-sliding",
        },
        "1=1:slide_right|1=1:slide_left",
    ),
    (
        Message {
            message_id: "ab-sash-ready-balcony",
        },
        "0.8m=1:door_left|1=0.9m:panel/1:fixed",
    ),
];
const DOORS: [(Message, &str); 5] = [
    (
        Message {
            message_id: "ab-sash-ready-door-two",
        },
        "1=1:door_left|1=1:door_right",
    ),
    (
        Message {
            message_id: "ab-sash-ready-door-side",
        },
        "0.9m=1:door_left|1=1:fixed",
    ),
    (
        Message {
            message_id: "ab-sash-ready-door-transom",
        },
        "1=2.05m:door_left/1:fixed",
    ),
    (
        Message {
            message_id: "ab-sash-ready-shop",
        },
        "1=1:fixed|0.9m=2.05m:door_left/1:fixed|0.9m=2.05m:door_right/1:fixed|1=1:fixed",
    ),
    (
        Message {
            message_id: "ab-sash-ready-door-sliding",
        },
        "1=1:fixed|1=1:slide_left|1=1:slide_right|1=1:fixed",
    ),
];

/// The outer size of a type and the width of its frame, in meters.
#[derive(Clone, Copy)]
pub(crate) struct Outer {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) frame: f64,
}

/// The rows that edit `sashes`, of a door type when `door`.
pub(crate) fn edit(
    ui: &mut Ui,
    localize: &dyn Localize,
    sashes: &mut Option<Sashes>,
    outer: Outer,
    door: bool,
) {
    let ready: &[(Message, &str)] = if door { &DOORS } else { &WINDOWS };
    kit::field(ui, &say(localize, &DIVISION, &[]), |ui, name| {
        let shown = sashes.map_or(&SINGLE, |s| {
            let text = s.to_text();
            ready
                .iter()
                .find(|(_, t)| *t == text)
                .map_or(&OWN, |(m, _)| m)
        });
        kit::combo("archbuilder-sash-division")
            .width(ui.available_width())
            .selected_text(say(localize, shown, &[]))
            .show_ui(ui, |ui| {
                ui.selectable_value(sashes, None, say(localize, &SINGLE, &[]));
                for (label, text) in ready {
                    ui.selectable_value(sashes, Sashes::parse(text), say(localize, label, &[]));
                }
            })
            .response
            .labelled_by(name);
    });
    let Some(sashes) = sashes else { return };
    let key = egui::Id::unique("archbuilder-sash-picked");
    let (mut c, mut r) = ui
        .data(|d| d.get_temp::<(usize, usize)>(key))
        .unwrap_or_default();
    c = c.min(sashes.columns().len() - 1);
    r = r.min(sashes.columns()[c].rows().len() - 1);
    let panes = sashes.panes(outer.width, outer.height, outer.frame);
    if let Some(picked) = panes
        .as_ref()
        .and_then(|panes| picture(ui, outer, sashes, panes, (c, r)))
    {
        (c, r) = picked;
    }
    let text = if panes.is_some() { &HINT } else { &NO_ROOM };
    kit::note(ui, &say(localize, text, &[]));

    let mut count = sashes.columns().len();
    number(ui, localize, &COLUMNS, &mut count, MAX_COLUMNS);
    sashes.set_count(count);
    c = c.min(count - 1);
    if let Some(column) = sashes.columns_mut().get_mut(c) {
        length(ui, localize, &COLUMN_WIDTH, &mut column.size);
        let mut count = column.rows().len();
        number(ui, localize, &ROWS, &mut count, MAX_ROWS);
        column.set_count(count);
        r = r.min(count - 1);
        if let Some(row) = column.rows_mut().get_mut(r) {
            length(ui, localize, &ROW_HEIGHT, &mut row.size);
            kit::field(ui, &say(localize, &OPENS, &[]), |ui, name| {
                let ways = || Sash::ALL.iter().zip(&WAYS);
                let shown = ways()
                    .find(|((s, _), _)| *s == row.sash)
                    .map_or(&WAYS[0], |(_, m)| m);
                kit::combo("archbuilder-sash-opens")
                    .width(ui.available_width())
                    .selected_text(say(localize, shown, &[]))
                    .show_ui(ui, |ui| {
                        for ((sash, _), label) in ways() {
                            ui.selectable_value(&mut row.sash, *sash, say(localize, label, &[]));
                        }
                    })
                    .response
                    .labelled_by(name);
            });
        }
    }
    ui.data_mut(|d| d.insert_temp(key, (c, r)));
}

fn number(
    ui: &mut Ui,
    localize: &dyn Localize,
    label: &Message,
    value: &mut usize,
    greatest: usize,
) {
    kit::field(ui, &say(localize, label, &[]), |ui, name| {
        ui.add(kit::number(value).range(1..=greatest).speed(0.05))
            .labelled_by(name);
    });
}

/// A size in millimeters; zero stands for an equal share.
fn length(ui: &mut Ui, localize: &dyn Localize, label: &Message, size: &mut Size) {
    let mut mm = match *size {
        Size::Meters(m) => (m * 1000.0).round(),
        Size::Share(_) => 0.0,
    };
    let share = say(localize, &SHARE, &[]);
    kit::field(ui, &say(localize, label, &[]), |ui, name| {
        let field = kit::number(&mut mm)
            .range(0.0..=20_000.0)
            .speed(5.0)
            .custom_formatter(move |v, _| {
                if v <= 0.0 {
                    share.clone()
                } else {
                    format!("{v:.0}")
                }
            });
        if ui.add(field).labelled_by(name).changed() {
            *size = if mm <= 0.0 {
                Size::default()
            } else {
                Size::Meters((mm / 1000.0).max(LEAST))
            };
        }
    });
}

/// The division to scale with its opening signs; the column and row of a pane that is clicked.
fn picture(
    ui: &mut Ui,
    outer: Outer,
    sashes: &Sashes,
    panes: &[Pane],
    picked: (usize, usize),
) -> Option<(usize, usize)> {
    let t = tokens(ui);
    let room = Vec2::new(ui.available_width(), t.metrics.row_height * 7.0);
    let (response, painter) = ui.allocate_painter(room, Sense::click());
    let area = response.rect.shrink(t.metrics.spacing);
    #[allow(clippy::cast_possible_truncation, reason = "pixels")]
    let (width, height) = (outer.width as f32, outer.height as f32);
    let scale = (area.width() / width).min(area.height() / height);
    let whole = Rect::from_center_size(area.center(), Vec2::new(width, height) * scale);
    #[allow(clippy::cast_possible_truncation, reason = "pixels")]
    let at = |x: f64, z: f64| {
        Pos2::new(
            whole.left() + x as f32 * scale,
            whole.bottom() - z as f32 * scale,
        )
    };
    let line = Stroke::new(t.metrics.stroke, t.colors.text);
    painter.rect_stroke(whole, 0.0, line, StrokeKind::Inside);
    let places = sashes
        .columns()
        .iter()
        .enumerate()
        .flat_map(|(c, column)| (0..column.rows().len()).map(move |r| (c, r)));
    let mut out = None;
    for (place, pane) in places.zip(panes) {
        let ((x0, x1), (z0, z1)) = (pane.x, pane.z);
        let rect = Rect::from_min_max(at(x0, z1), at(x1, z0));
        if place == picked {
            painter.rect_filled(rect, 0.0, t.colors.accent.gamma_multiply(0.25));
        }
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        for sign in signs(pane.sash) {
            let points = sign
                .iter()
                .map(|(u, v)| at(x0 + (x1 - x0) * u, z0 + (z1 - z0) * v))
                .collect();
            painter.add(Shape::line(points, line));
        }
        if response.clicked()
            && response
                .interact_pointer_pos()
                .is_some_and(|p| rect.contains(p))
        {
            out = Some(place);
        }
    }
    out
}

/// The sign of a way of opening, in shares of the pane: the point of a triangle is at the hinge.
fn signs(sash: Sash) -> Vec<Vec<(f64, f64)>> {
    let left = || vec![(1.0, 1.0), (0.0, 0.5), (1.0, 0.0)];
    let right = || vec![(0.0, 1.0), (1.0, 0.5), (0.0, 0.0)];
    let tilt = || vec![(0.0, 1.0), (0.5, 0.0), (1.0, 1.0)];
    let arrow = |a: f64, b: f64| {
        let back = (b - a) * 0.25;
        vec![
            (a, 0.5),
            (b, 0.5),
            (b - back, 0.55),
            (b, 0.5),
            (b - back, 0.45),
        ]
    };
    match sash {
        Sash::Fixed => Vec::new(),
        Sash::TurnLeft | Sash::DoorLeft => vec![left()],
        Sash::TurnRight | Sash::DoorRight => vec![right()],
        Sash::Tilt => vec![tilt()],
        Sash::TiltTurnLeft => vec![left(), tilt()],
        Sash::TiltTurnRight => vec![right(), tilt()],
        Sash::Awning => vec![vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]],
        Sash::SlideLeft => vec![arrow(0.75, 0.25)],
        Sash::SlideRight => vec![arrow(0.25, 0.75)],
        Sash::Panel => vec![vec![(0.0, 0.0), (1.0, 1.0)], vec![(0.0, 1.0), (1.0, 0.0)]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_division_reads_and_fits_a_usual_size() {
        for (list, width, height) in [(&WINDOWS[..], 1.8, 2.2), (&DOORS[..], 3.6, 2.6)] {
            for (label, text) in list {
                let sashes = Sashes::parse(text);
                assert_eq!(sashes.map(|s| s.to_text()).as_deref(), Some(*text));
                let panes = sashes.and_then(|s| s.panes(width, height, 0.05));
                assert!(panes.is_some(), "{}", label.message_id);
            }
        }
    }
}
