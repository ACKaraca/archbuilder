//! The range and underlay rows of a plan view's properties.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Intent;
use arc_ui::Localize;
use arc_ui::egui::Ui;
use archbuilder_commands::view::VIEW_SET_SETTING;
use archbuilder_model::{plan_range, spatial, types, view_settings};

use crate::performance_window::{Message, Say};
use crate::properties::kit;
use crate::shortcuts::ui::PLAN_RANGE;

const RANGE: Message = Message {
    message_id: "ab-range-title",
};
const EDIT: Message = Message {
    message_id: "ab-range-edit",
};
const BASE: Message = Message {
    message_id: "ab-range-underlay-base",
};
const TOP: Message = Message {
    message_id: "ab-range-underlay-top",
};
const LOOK: Message = Message {
    message_id: "ab-range-underlay-look",
};
const NONE: Message = Message {
    message_id: "ab-range-underlay-none",
};
const NEXT: Message = Message {
    message_id: "ab-range-underlay-next",
};
const UNLIMITED: Message = Message {
    message_id: "ab-range-unlimited",
};
const DOWN: Message = Message {
    message_id: "ab-range-look-down",
};
const UP: Message = Message {
    message_id: "ab-range-look-up",
};

/// Draws the rows for `id` when it is a plan view; what was asked for, if anything.
pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    id: ObjectId,
    localize: &dyn Localize,
) -> Option<Intent> {
    if spatial::type_of(snapshot, id).as_deref() != Some(types::PLAN_VIEW) {
        return None;
    }
    let storey = crate::plan_state::storey_of(snapshot, id)?.0;
    let building = spatial::get(snapshot, storey)?.header.owner?;
    let say = Say {
        message: &|id, args| localize.message(id, args).unwrap_or_else(|| id.to_owned()),
        separator: '.',
    };
    let set = |key: &str, value: String| {
        Intent::new(VIEW_SET_SETTING)
            .with("view", id.to_string())
            .with("key", key)
            .with("value", value)
    };
    let stored = |key| view_settings::of_view(snapshot, id, key);
    let mut made = None;
    kit::field(ui, &say.text(&RANGE), |ui, _| {
        if ui.button(say.text(&EDIT)).clicked() {
            made = Some(Intent::new(PLAN_RANGE).with("view", id.to_string()));
        }
    });
    let levels: Vec<(String, String)> = std::iter::once(("none".to_owned(), say.text(&NONE)))
        .chain(spatial::levels(snapshot, building).iter().map(|l| {
            let name = types::text(&l.values, 0).unwrap_or_default();
            (l.id.to_string(), name.to_owned())
        }))
        .collect();
    let pair = |a: (&str, &Message), b: (&str, &Message)| {
        [a, b]
            .map(|(value, m)| (value.to_owned(), say.text(m)))
            .to_vec()
    };
    for (key, label, options) in [
        (plan_range::UNDERLAY_BASE, &BASE, levels),
        (
            plan_range::UNDERLAY_TOP,
            &TOP,
            pair(("next", &NEXT), ("unlimited", &UNLIMITED)),
        ),
        (
            plan_range::UNDERLAY_LOOK,
            &LOOK,
            pair(("down", &DOWN), ("up", &UP)),
        ),
    ] {
        let now = stored(key)
            .or_else(|| options.first().map(|o| o.0.clone()))
            .unwrap_or_default();
        kit::field(ui, &say.text(label), |ui, _| {
            let shown = options.iter().find(|o| o.0 == now).map(|o| o.1.clone());
            kit::combo(("view-row", key))
                .selected_text(shown.unwrap_or_default())
                .show_ui(ui, |ui| {
                    for (value, text) in &options {
                        if ui.selectable_label(*value == now, text).clicked() && *value != now {
                            made = Some(set(key, value.clone()));
                        }
                    }
                });
        });
    }
    made
}
