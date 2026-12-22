//! The review of a proposal: its figures, a plan of each storey with the changes in color, the
//! list of changes to choose from, and Apply and Discard.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::error::Value;
use arc_base::{Cancel, ObjectId, Result};
use arc_command::{Permission, Session, Surface};
use arc_doc::Snapshot;
use arc_ui::egui::{self, CollapsingHeader, Pos2, Sense, Stroke, Ui, vec2};
use arc_ui::{Intent, Localize};
use archbuilder_assist::agent::codes::STALE;
use archbuilder_assist::agent::log::{Decision, Entry};
use archbuilder_assist::agent::query::storey_of;
use archbuilder_assist::agent::{Applied, ApplyOptions, Applying, Outcome, Proposal};
use archbuilder_model::insert::Insert;
use archbuilder_model::room::Room;
use archbuilder_model::wall::Wall;
use archbuilder_model::{spatial, types};

use super::{APPLIED, DISCARDED, Message, STEPS, STOP, count, error_line, say};

const PROPOSAL: Message = Message {
    message_id: "ab-assist-proposal",
};
const FIGURES: Message = Message {
    message_id: "ab-assist-figures",
};
const SUMMARY: Message = Message {
    message_id: "ab-assist-changes",
};
const ASSUMPTIONS: Message = Message {
    message_id: "ab-assist-assumptions",
};
const NEW_PROBLEMS: Message = Message {
    message_id: "ab-assist-new-problems",
};
const RULES: Message = Message {
    message_id: "ab-assist-rule-findings",
};
const SHOW_OBJECTS: Message = Message {
    message_id: "ab-assist-show-objects",
};
const ITEMS: Message = Message {
    message_id: "ab-assist-items",
};
const APPLY: Message = Message {
    message_id: "ab-assist-apply",
};
const APPLY_PART: Message = Message {
    message_id: "ab-assist-apply-part",
};
const DISCARD: Message = Message {
    message_id: "ab-assist-discard",
};
const REVIEW_SET: Message = Message {
    message_id: "ab-assist-review-set",
};
const NOT_CERTIFIED: Message = Message {
    message_id: "ab-assist-not-certified",
};

/// The lines of one storey.
struct Floor {
    name: String,
    /// Walls: start, end, thickness, and whether they are new or changed.
    walls: Vec<([f64; 2], [f64; 2], f64, bool)>,
    /// Openings, drawn over their wall.
    openings: Vec<([f64; 2], [f64; 2])>,
    rooms: Vec<([f64; 2], String)>,
}

/// A proposal, or an answer with objects to look at.
pub struct Review {
    outcome: Outcome,
    floors: Vec<Floor>,
    floor: usize,
    /// The items to apply.
    chosen: BTreeSet<usize>,
    /// The proposal while it is being applied, and what stops it.
    applying: Option<(Applying, Cancel)>,
}

/// What the person decided.
pub enum Verdict {
    Applied(Result<Applied>),
    Discarded,
}

impl Verdict {
    /// The line for the conversation, what the model is told, and the log entry. Without an entry
    /// the proposal stays open.
    pub fn tell(
        &self,
        review: &Review,
        cx: &PanelContext<'_>,
        localize: &dyn Localize,
    ) -> (String, Option<String>, Option<Entry>) {
        let Some(proposal) = &review.outcome.proposal else {
            return (String::new(), None, None);
        };
        let (line, note, decision, items) = match self {
            Self::Applied(Err(error)) => return (error_line(error, localize), None, None),
            Self::Applied(Ok(applied)) => {
                let whole = applied.items == proposal.items.len();
                (
                    say(localize, &APPLIED, &[("count", count(applied.items))]),
                    format!(
                        "The person applied {} of the {} items of the last proposal.",
                        applied.items,
                        proposal.items.len()
                    ),
                    if whole {
                        Decision::Applied
                    } else {
                        Decision::PartlyApplied
                    },
                    applied.items,
                )
            }
            Self::Discarded => (
                say(localize, &DISCARDED, &[]),
                "The person discarded the last proposal.".to_owned(),
                Decision::Discarded,
                0,
            ),
        };
        let entry = Entry::Decision {
            time: cx.app.product().headless().clock.now_unix_millis(),
            proposal: proposal.id.clone(),
            decision,
            items,
        };
        (line, Some(note), Some(entry))
    }
}

impl Review {
    /// `None` when there is nothing to review.
    pub fn of(outcome: Outcome) -> Option<Self> {
        if outcome.proposal.is_none() && outcome.citations.is_empty() {
            return None;
        }
        let floors = match (&outcome.preview, &outcome.proposal) {
            (Some(preview), Some(proposal)) => floors(preview, proposal),
            _ => Vec::new(),
        };
        let items = outcome.proposal.as_ref().map_or(0, |p| p.items.len());
        Some(Self {
            outcome,
            floors,
            floor: 0,
            chosen: (0..items).collect(),
            applying: None,
        })
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) -> Option<Verdict> {
        let localize = cx.localize;
        self.citations(ui, cx);
        self.outcome.proposal.as_ref()?;
        ui.strong(say(localize, &PROPOSAL, &[]));
        // The decision comes before the drawing, so it is in sight in a low panel too.
        let verdict = self.decide(ui, cx, tab);
        self.facts(ui, cx);
        ui.weak(say(localize, &NOT_CERTIFIED, &[]));
        self.plan(ui, cx);
        self.items(ui, localize);
        verdict
    }

    fn decide(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId) -> Option<Verdict> {
        let localize = cx.localize;
        let proposal = self.outcome.proposal.as_ref()?;
        let mut verdict = None;
        let idle = self.applying.is_none();
        let mut started = None;
        ui.horizontal_wrapped(|ui| {
            let whole = self.chosen.len() == proposal.items.len();
            let label = if whole { &APPLY } else { &APPLY_PART };
            let text =
                egui::RichText::new(say(localize, label, &[("count", count(self.chosen.len()))]))
                    .strong();
            if ui
                .add_enabled(idle && !self.chosen.is_empty(), egui::Button::new(text))
                .clicked()
            {
                started = Some(self.start(cx, tab, proposal, whole));
            }
            let discard = egui::Button::new(say(localize, &DISCARD, &[]));
            if ui.add_enabled(idle, discard).clicked() {
                verdict = Some(Verdict::Discarded);
            }
        });
        match started {
            Some(Ok(applying)) => self.applying = Some(applying),
            Some(Err(error)) => verdict = Some(Verdict::Applied(Err(error))),
            None => {}
        }
        verdict
    }

    /// Runs the next commands of the proposal that is being applied, for a part of a second, and
    /// keeps the rest of the window closed until they are all done: what a person changed in
    /// between would be a part of the same undo step.
    pub fn advance(&mut self, ui: &Ui, cx: &mut PanelContext<'_>, tab: TabId) -> Option<Verdict> {
        const FRAME: Duration = Duration::from_millis(40);
        let (applying, cancel) = self.applying.as_mut()?;
        let localize = cx.localize;
        let (done, all) = applying.progress();
        egui::Modal::new(egui::Id::unique("archbuilder-assist-apply")).show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                let args = [("done", count(done)), ("all", count(all))];
                ui.label(say(localize, &STEPS, &args));
                if ui.button(say(localize, &STOP, &[])).clicked() {
                    cancel.cancel();
                }
            });
        });
        ui.ctx().request_repaint();
        let start = Instant::now();
        let document = cx.app.tab(tab).ok()?.document();
        let registry = &cx.app.product().headless().registry;
        while start.elapsed() < FRAME {
            let applied = match applying.step(registry, document) {
                Ok(None) => continue,
                Ok(Some(applied)) => Ok(applied),
                Err(error) => Err(error),
            };
            let back = applying.takes_all_back();
            self.applying = None;
            if applied
                .as_ref()
                .is_err_and(|e| back && e.code() != STALE.code)
                && let Some(proposal) = &mut self.outcome.proposal
            {
                // The content is what the proposal was made for, so it can be applied again.
                proposal.base_revision = document.snapshot().revision();
            }
            if applied.is_ok() {
                cx.actions
                    .push(Action::Line(arc_ui::LineAction::Invoke(Intent::new(
                        crate::shortcuts::ui::ZOOM_EXTENTS,
                    ))));
            }
            return Some(Verdict::Applied(applied));
        }
        None
    }

    /// Gets ready to run the chosen items on the document ([`Self::advance`] runs them).
    fn start(
        &self,
        cx: &PanelContext<'_>,
        tab: TabId,
        proposal: &Proposal,
        whole: bool,
    ) -> Result<(Applying, Cancel)> {
        let tab = cx.app.tab(tab)?;
        let product = cx.app.product().headless();
        // A document without edits refuses the commands: the session may only read.
        let permissions: &[Permission] = if tab.is_read_only() {
            &[Permission::Read]
        } else {
            &[Permission::Read, Permission::Edit]
        };
        let mut session = Session::new(Surface::Ui, permissions.iter().copied());
        session.clock = Arc::clone(&product.clock);
        // A designed building is whole; single changes are collected until somebody looked at them.
        let set = say(cx.localize, &REVIEW_SET, &[]);
        let cancel = Cancel::new();
        let applying = Applying::new(
            tab.document(),
            &session,
            proposal,
            &ApplyOptions {
                group: "assist",
                only: (!whole).then_some(&self.chosen),
                review_set: self.outcome.design.is_none().then_some(set.as_str()),
                cancel: cancel.clone(),
            },
        )?;
        Ok((applying, cancel))
    }

    /// The objects an answer is about.
    fn citations(&self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        for citation in &self.outcome.citations {
            let label = say(
                cx.localize,
                &SHOW_OBJECTS,
                &[
                    ("label", Value::from(citation.label.clone())),
                    ("count", count(citation.objects.len())),
                ],
            );
            if ui.button(label).clicked() {
                let ids: Vec<String> = citation.objects.iter().map(ToString::to_string).collect();
                cx.actions.push(Action::Line(arc_ui::LineAction::Invoke(
                    Intent::new(crate::shortcuts::ui::ZOOM_TO).with("objects", ids),
                )));
            }
        }
    }

    fn facts(&self, ui: &mut Ui, cx: &PanelContext<'_>) {
        let localize = cx.localize;
        let Some(proposal) = &self.outcome.proposal else {
            return;
        };
        if let Some(design) = &self.outcome.design {
            let whole = |v: f64| Value::from(v.round());
            let m = &design.metrics;
            ui.label(&design.brief.name);
            ui.label(say(
                localize,
                &FIGURES,
                &[
                    ("storeys", Value::from(i64::from(design.brief.storeys))),
                    ("gross", whole(m.gross_area)),
                    ("net", whole(m.net_area)),
                    ("units", Value::from(i64::from(m.units))),
                    ("rooms", Value::from(i64::from(m.rooms))),
                ],
            ));
            if !design.findings.is_empty() {
                ui.colored_label(
                    cx.colors.warning,
                    say(localize, &RULES, &[("count", count(design.findings.len()))]),
                );
            }
        }
        ui.label(say(
            localize,
            &SUMMARY,
            &[
                ("created", count(proposal.created)),
                ("changed", count(proposal.changed)),
                ("deleted", count(proposal.deleted)),
            ],
        ));
        if !self.outcome.assumptions.is_empty() {
            ui.label(say(localize, &ASSUMPTIONS, &[]));
            for line in &self.outcome.assumptions {
                ui.label(format!("• {line}"));
            }
        }
        let new = self
            .outcome
            .findings
            .as_ref()
            .and_then(|f| f["new"].as_i64())
            .unwrap_or(0);
        if new > 0 {
            ui.colored_label(
                cx.colors.warning,
                say(localize, &NEW_PROBLEMS, &[("count", Value::from(new))]),
            );
        }
    }

    fn plan(&mut self, ui: &mut Ui, cx: &PanelContext<'_>) {
        if self.floors.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for (index, floor) in self.floors.iter().enumerate() {
                    ui.selectable_value(&mut self.floor, index, &floor.name);
                }
            });
        }
        let Some(floor) = self.floors.get(self.floor) else {
            return;
        };
        let ends = || floor.walls.iter().flat_map(|w| [w.0, w.1]);
        let low = ends().fold([f64::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let high = ends().fold([f64::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
        let (width, depth) = (high[0] - low[0] + 1.0, high[1] - low[1] + 1.0);
        let room = ui.available_width().max(80.0);
        let scale = (f64::from(room) / width).min(360.0 / depth);
        let size = vec2(room, pixels(depth * scale));
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(area);
        let at = |p: [f64; 2]| {
            Pos2::new(
                area.left() + pixels((p[0] - low[0] + 0.5) * scale),
                area.bottom() - pixels((p[1] - low[1] + 0.5) * scale),
            )
        };
        for (start, end, thickness, new) in &floor.walls {
            let color = if *new {
                cx.colors.accent
            } else {
                cx.colors.text_muted
            };
            let stroke = Stroke::new(pixels(thickness * scale).max(1.0), color);
            painter.line_segment([at(*start), at(*end)], stroke);
        }
        for (start, end) in &floor.openings {
            let stroke = Stroke::new(pixels(0.45 * scale).max(1.5), cx.colors.surface);
            painter.line_segment([at(*start), at(*end)], stroke);
            painter.line_segment([at(*start), at(*end)], Stroke::new(1.0, cx.colors.text));
        }
        // Names that would cover each other are left out.
        let mut taken: Vec<egui::Rect> = Vec::new();
        for (point, name) in &floor.rooms {
            let font = egui::FontId::proportional(9.0);
            let text = painter.layout_no_wrap(name.clone(), font, cx.colors.text);
            let rect = egui::Rect::from_center_size(at(*point), text.size());
            if taken.iter().all(|t| !t.intersects(rect)) {
                painter.galley(rect.min, text, cx.colors.text);
                taken.push(rect);
            }
        }
    }

    /// The changes grouped by command, each group and each item with a check box.
    fn items(&mut self, ui: &mut Ui, localize: &dyn Localize) {
        let Some(proposal) = &self.outcome.proposal else {
            return;
        };
        let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (index, item) in proposal.items.iter().enumerate() {
            groups.entry(&item.label).or_default().push(index);
        }
        let mut chosen = self.chosen.clone();
        let title = say(localize, &ITEMS, &[("count", count(proposal.items.len()))]);
        CollapsingHeader::new(title)
            .id_salt("archbuilder-assist-items")
            .show(ui, |ui| {
                for (label, items) in &groups {
                    let name = localize
                        .message(label, &[])
                        .unwrap_or_else(|| (*label).to_owned());
                    let mut all = items.iter().all(|i| chosen.contains(i));
                    let text = format!("{name} ({})", items.len());
                    if ui.checkbox(&mut all, text).changed() {
                        for item in items {
                            set(&mut chosen, *item, all);
                        }
                    }
                    // A building has hundreds of items; single ones matter for small edits.
                    if items.len() > 1 && items.len() <= 20 {
                        ui.indent(label, |ui| {
                            for index in items {
                                let mut on = chosen.contains(index);
                                if ui.checkbox(&mut on, about(proposal, *index)).changed() {
                                    set(&mut chosen, *index, on);
                                }
                            }
                        });
                    }
                }
            });
        if chosen != self.chosen {
            // What was taken out takes along what was built on it.
            self.chosen = proposal.runnable(&chosen);
        }
    }
}

fn set(chosen: &mut BTreeSet<usize>, index: usize, on: bool) {
    if on {
        chosen.insert(index);
    } else {
        chosen.remove(&index);
    }
}

/// The first objects an item touches, by name.
fn about(proposal: &Proposal, index: usize) -> String {
    let Some(item) = proposal.items.get(index) else {
        return String::new();
    };
    let names: Vec<&str> = item
        .created
        .iter()
        .chain(&item.changed)
        .chain(&item.deleted)
        .map(|t| if t.name.is_empty() { &t.kind } else { &t.name })
        .take(3)
        .map(String::as_str)
        .collect();
    format!("{}. {}", index + 1, names.join(", "))
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "lengths on the screen in pixels"
)]
fn pixels(value: f64) -> f32 {
    value as f32
}

/// The storeys with walls that the proposal touches, the lowest first.
fn floors(snapshot: &Snapshot, proposal: &Proposal) -> Vec<Floor> {
    let touched: BTreeSet<ObjectId> = proposal
        .items
        .iter()
        .flat_map(|i| i.created.iter().chain(&i.changed))
        .map(|t| t.id)
        .collect();
    let mut found: BTreeMap<ObjectId, (Floor, bool)> = BTreeMap::new();
    let mut place = |id: ObjectId, put: &mut dyn FnMut(&mut Floor)| {
        let Some(storey) = storey_of(snapshot, id) else {
            return;
        };
        let (floor, any) = found.entry(storey.id).or_insert_with(|| {
            let name = types::text(&storey.values, 0)
                .unwrap_or_default()
                .to_owned();
            let floor = Floor {
                name,
                walls: Vec::new(),
                openings: Vec::new(),
                rooms: Vec::new(),
            };
            (floor, false)
        });
        put(floor);
        *any |= touched.contains(&id);
    };
    for object in spatial::objects(snapshot, types::WALL) {
        if let Some(wall) = Wall::of(snapshot, &object) {
            place(object.id, &mut |floor| {
                let new = touched.contains(&object.id);
                floor
                    .walls
                    .push((wall.start, wall.end, wall.thickness, new));
            });
        }
    }
    for kind in [types::DOOR, types::WINDOW] {
        for object in spatial::objects(snapshot, kind) {
            let line = Insert::of(snapshot, &object).and_then(|insert| {
                let host = spatial::get(snapshot, object.header.owner?)?;
                let wall = Wall::of(snapshot, &host)?;
                let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
                let length = d[0].hypot(d[1]).max(f64::MIN_POSITIVE);
                let at = |s: f64| {
                    [
                        wall.start[0] + d[0] / length * s,
                        wall.start[1] + d[1] / length * s,
                    ]
                };
                let half = insert.width / 2.0;
                Some((at(insert.distance - half), at(insert.distance + half)))
            });
            if let Some(line) = line {
                place(object.id, &mut |floor| floor.openings.push(line));
            }
        }
    }
    for object in spatial::objects(snapshot, types::ROOM) {
        if let Some(room) = Room::from_values(&object.values) {
            place(object.id, &mut |floor| {
                floor.rooms.push((room.point, room.name.clone()));
            });
        }
    }
    let mut out: Vec<(f64, Floor)> = found
        .into_iter()
        .filter(|(_, (floor, any))| *any && !floor.walls.is_empty())
        .map(|(id, (floor, _))| {
            let height = spatial::get(snapshot, id)
                .and_then(|s| spatial::level_of(snapshot, &s))
                .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
                .unwrap_or(0.0);
            (height, floor)
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, floor)| floor).collect()
}
