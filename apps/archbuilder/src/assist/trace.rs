//! The window that makes elements from the lines of an underlay: which underlay, on which storey,
//! and what its layers stand for.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::Localize;
use arc_ui::egui::{self, ScrollArea, Ui};
use arc_ui::theme::tokens;
use archbuilder_assist::agent::traced::Tracing;
use archbuilder_model::recognize::{Meaning, Sheet, meaning_of};
use archbuilder_model::{spatial, types, underlay};

use super::{Message, say};
use crate::properties::kit;

pub const TITLE: Message = Message {
    message_id: "ab-assist-trace",
};
const HINT: Message = Message {
    message_id: "ab-assist-trace-hint",
};
const NONE: Message = Message {
    message_id: "ab-assist-trace-none",
};
const UNDERLAY: Message = Message {
    message_id: "ab-assist-trace-underlay",
};
const STOREY: Message = Message {
    message_id: "ab-assist-trace-storey",
};
const LAYERS: Message = Message {
    message_id: "ab-assist-trace-layers",
};
const START: Message = Message {
    message_id: "ab-assist-trace-start",
};
const PICTURE: Message = Message {
    message_id: "ab-assist-trace-picture",
};
const READ: Message = Message {
    message_id: "ab-assist-trace-read",
};
const UNKNOWN: Message = Message {
    message_id: "ab-assist-trace-unknown",
};
const SEVERAL: Message = Message {
    message_id: "ab-assist-trace-several",
};
const SEVERAL_HINT: Message = Message {
    message_id: "ab-assist-trace-several-hint",
};
const MEANINGS: [(Meaning, Message); 8] = [
    (
        Meaning::Wall,
        Message {
            message_id: "ab-assist-trace-wall",
        },
    ),
    (
        Meaning::Door,
        Message {
            message_id: "ab-assist-trace-door",
        },
    ),
    (
        Meaning::Window,
        Message {
            message_id: "ab-assist-trace-window",
        },
    ),
    (
        Meaning::Column,
        Message {
            message_id: "ab-assist-trace-column",
        },
    ),
    (
        Meaning::Name,
        Message {
            message_id: "ab-assist-trace-name",
        },
    ),
    (
        Meaning::Stair,
        Message {
            message_id: "ab-assist-trace-stair",
        },
    ),
    (
        Meaning::Furniture,
        Message {
            message_id: "ab-assist-trace-furniture",
        },
    ),
    (
        Meaning::Ignored,
        Message {
            message_id: "ab-assist-trace-ignored",
        },
    ),
];

/// The name of an object, whose first field it is.
fn name_of(values: &[Option<arc_doc::Value>], field: usize) -> String {
    types::text(values, field).unwrap_or_default().to_owned()
}

/// The window.
#[derive(Default)]
pub struct TraceForm {
    pub open: bool,
    underlay: Option<ObjectId>,
    storey: Option<ObjectId>,
    /// What a person chose for layers.
    meanings: BTreeMap<String, Meaning>,
    /// The underlay the layers were read from, with the hash of its drawing, and those drawn:
    /// a large drawing takes too long to read in every frame.
    layers: Option<(ObjectId, String, Vec<String>)>,
    /// The titles of the plans that name storeys, once there are two.
    plans: Vec<String>,
    /// Whether each of them becomes its own storey.
    several: bool,
    /// The picture whose lines are to be read, once a person asks for it.
    pub picture: Option<ObjectId>,
    /// The underlays there were before that: the new one is chosen when it comes.
    before: Vec<ObjectId>,
}

impl TraceForm {
    /// Opens the window on the underlay among `selection`, or the first one.
    pub fn open_on(
        &mut self,
        snapshot: &Snapshot,
        selection: &[ObjectId],
        active: Option<ObjectId>,
    ) {
        let all = drawings(snapshot);
        let is = |id: &ObjectId| all.iter().any(|(o, _)| o == id);
        self.open = true;
        self.underlay = selection
            .iter()
            .copied()
            .find(is)
            .or(self.underlay.filter(is))
            .or_else(|| all.first().map(|(id, _)| *id));
        self.storey = self
            .underlay
            .and_then(|id| spatial::get(snapshot, id))
            .and_then(|o| match o.values.get(types::underlay::STOREY) {
                Some(Some(arc_doc::Value::Reference(storey))) => Some(*storey),
                _ => None,
            })
            .or(active)
            .or_else(|| spatial::lowest_storey(snapshot).map(|s| s.id));
    }

    fn read_layers(&mut self, snapshot: &Snapshot) {
        let object = self.underlay.and_then(|id| spatial::get(snapshot, id));
        let Some(object) = object else {
            self.layers = None;
            return;
        };
        let hash = name_of(&object.values, types::underlay::HASH);
        if matches!(&self.layers, Some((id, h, _)) if *id == object.id && *h == hash) {
            return;
        }
        let drawing = underlay::drawing(&object.values).unwrap_or_default();
        let drawn = |k: usize| drawing.paths.iter().any(|p| usize::from(p.layer) == k);
        let layers = drawing.layers.iter().enumerate();
        let layers = layers.filter(|(k, _)| drawn(*k)).map(|(_, l)| l.clone());
        self.layers = Some((object.id, hash, layers.collect()));
        let sheet = Sheet::of_underlay(&object.values).unwrap_or_default();
        let plans = sheet.plans(&self.meanings);
        self.plans = plans.into_iter().map(|p| p.title).collect();
        self.several = self.plans.len() > 1;
    }

    /// Shows the window; what to trace, with the name of the underlay, once a person starts it.
    pub fn show(
        &mut self,
        ui: &Ui,
        localize: &dyn Localize,
        snapshot: &Snapshot,
        idle: bool,
    ) -> Option<(Tracing, String)> {
        if !self.open {
            return None;
        }
        let all = drawings(snapshot);
        if !all.iter().any(|(id, _)| Some(*id) == self.underlay) {
            self.underlay = all.first().map(|(id, _)| *id);
        }
        if !self.before.is_empty()
            && let Some((id, _)) = all.iter().find(|(id, _)| !self.before.contains(id))
        {
            self.underlay = Some(*id);
            self.before.clear();
        }
        self.read_layers(snapshot);
        let picture = self
            .underlay
            .filter(|id| spatial::get(snapshot, *id).is_some_and(|o| is_picture(&o)));
        let screen = ui.ctx().content_rect();
        let (mut open, mut start) = (true, false);
        egui::Window::new(say(localize, &TITLE, &[]))
            .id(egui::Id::unique("archbuilder-assist-trace"))
            .open(&mut open)
            .collapsible(false)
            .default_width(400.0)
            .default_pos(screen.center() - egui::vec2(200.0, 220.0))
            .show(ui.ctx(), |ui| {
                let gap = tokens(ui).metrics.margin;
                if all.is_empty() {
                    kit::note(ui, &say(localize, &NONE, &[]));
                    return;
                }
                kit::note(ui, &say(localize, &HINT, &[]));
                choice(ui, &say(localize, &UNDERLAY, &[]), &mut self.underlay, &all);
                if picture.is_some() {
                    kit::note(ui, &say(localize, &PICTURE, &[]));
                    ui.add_space(gap);
                    if kit::primary(ui, &say(localize, &READ, &[]), idle).clicked() {
                        self.picture = picture;
                        self.before = all.iter().map(|(id, _)| *id).collect();
                    }
                    return;
                }
                let storeys = storeys(snapshot);
                choice(ui, &say(localize, &STOREY, &[]), &mut self.storey, &storeys);
                if self.plans.len() > 1 {
                    ui.checkbox(&mut self.several, say(localize, &SEVERAL, &[]));
                    let list = self.plans.join(", ");
                    kit::note(
                        ui,
                        &say(localize, &SEVERAL_HINT, &[("list", list.as_str().into())]),
                    );
                }
                ui.add_space(gap);
                ui.label(arc_ui::fonts::title(say(localize, &LAYERS, &[])));
                let room = (screen.height() * 0.5).max(120.0);
                ScrollArea::vertical().max_height(room).show(ui, |ui| {
                    let layers = self.layers.as_ref().map_or(&[][..], |(_, _, l)| l);
                    for layer in layers {
                        meaning(ui, localize, layer, &mut self.meanings);
                    }
                });
                ui.add_space(gap);
                let ready = idle && self.storey.is_some();
                start = kit::primary(ui, &say(localize, &START, &[]), ready).clicked();
            });
        self.open = open && !start;
        let (underlay, storey) = (self.underlay?, self.storey?);
        let name = all.into_iter().find(|(id, _)| *id == underlay)?.1;
        start.then(|| {
            let meanings = self.meanings.clone();
            let ask = Tracing {
                underlay,
                storey,
                meanings,
                storeys: self.several,
            };
            (ask, name)
        })
    }
}

/// Whether an underlay is a picture, whose lines are still to be read.
fn is_picture(object: &arc_doc::Object) -> bool {
    let kind = types::text(&object.values, types::underlay::KIND);
    matches!(kind, Some("png" | "jpeg" | "pdf"))
}

/// The underlays with their names, those that hold lines first.
fn drawings(snapshot: &Snapshot) -> Vec<(ObjectId, String)> {
    let mut all = spatial::objects(snapshot, types::UNDERLAY).to_vec();
    all.sort_by_key(|o| is_picture(o));
    all.iter()
        .map(|o| (o.id, name_of(&o.values, types::underlay::NAME)))
        .collect()
}

fn storeys(snapshot: &Snapshot) -> Vec<(ObjectId, String)> {
    spatial::buildings(snapshot)
        .iter()
        .flat_map(|b| spatial::storeys(snapshot, b.id))
        .map(|s| (s.storey.id, name_of(&s.storey.values, 0)))
        .collect()
}

/// A choice among named objects.
fn choice(ui: &mut Ui, label: &str, chosen: &mut Option<ObjectId>, all: &[(ObjectId, String)]) {
    kit::field(ui, label, |ui, id| {
        let name = all.iter().find(|(o, _)| Some(*o) == *chosen);
        let _ = kit::combo(("assist-trace", label))
            .width(ui.available_width())
            .selected_text(name.map_or("", |(_, n)| n))
            .show_ui(ui, |ui| {
                for (object, name) in all {
                    ui.selectable_value(chosen, Some(*object), name);
                }
            })
            .response
            .labelled_by(id);
    });
}

/// What `layer` stands for: what a person chose, else what its name tells.
fn meaning(
    ui: &mut Ui,
    localize: &dyn Localize,
    layer: &str,
    meanings: &mut BTreeMap<String, Meaning>,
) {
    let told = meaning_of(layer);
    let before = meanings.get(layer).copied().or(told);
    let mut now = before;
    let name = |meaning: Option<Meaning>| {
        let message = MEANINGS.iter().find(|(m, _)| Some(*m) == meaning);
        say(localize, message.map_or(&UNKNOWN, |(_, m)| m), &[])
    };
    kit::field(ui, layer, |ui, label| {
        let _ = kit::combo(("assist-trace-layer", layer))
            .width(ui.available_width())
            .selected_text(name(now))
            .show_ui(ui, |ui| {
                if told.is_none() {
                    ui.selectable_value(&mut now, None, name(None));
                }
                for (meaning, _) in &MEANINGS {
                    ui.selectable_value(&mut now, Some(*meaning), name(Some(*meaning)));
                }
            })
            .response
            .labelled_by(label);
    });
    if now != before {
        match now {
            Some(meaning) => meanings.insert(layer.to_owned(), meaning),
            None => meanings.remove(layer),
        };
    }
}
