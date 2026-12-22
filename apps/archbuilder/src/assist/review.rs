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
use arc_doc::{Object, Snapshot};
use arc_ui::egui::{self, CollapsingHeader, Pos2, Sense, Stroke, Ui, vec2};
use arc_ui::{Intent, Localize};
use archbuilder_assist::BuildingType;
use archbuilder_assist::agent::codes::STALE;
use archbuilder_assist::agent::design::Design;
use archbuilder_assist::agent::log::{Decision, Entry};
use archbuilder_assist::agent::query::storey_of;
use archbuilder_assist::agent::{Applied, ApplyOptions, Applying, Outcome, Proposal};
use archbuilder_assist::plan::Finding;
use archbuilder_model::insert::Insert;
use archbuilder_model::room::Room;
use archbuilder_model::wall::Wall;
use archbuilder_model::{spatial, types};

use super::{APPLIED, DISCARDED, Message, STEPS, STOP, count, error_line, say};

const PROPOSAL: Message = Message {
    message_id: "ab-assist-proposal",
};
const AREAS: Message = Message {
    message_id: "ab-assist-areas",
};
const BESIDE: Message = Message {
    message_id: "ab-assist-beside",
};
const STOREYS: Message = Message {
    message_id: "ab-assist-count-storeys",
};
const BUILDINGS: Message = Message {
    message_id: "ab-assist-count-buildings",
};
const DWELLINGS: Message = Message {
    message_id: "ab-assist-count-dwellings",
};
const ROOMS: Message = Message {
    message_id: "ab-assist-count-rooms",
};
const CLASSROOMS: Message = Message {
    message_id: "ab-assist-count-classrooms",
};
const GUEST_ROOMS: Message = Message {
    message_id: "ab-assist-count-guest-rooms",
};
const CONSULTING_ROOMS: Message = Message {
    message_id: "ab-assist-count-consulting-rooms",
};
const OFFICES: Message = Message {
    message_id: "ab-assist-count-offices",
};
const DESKS: Message = Message {
    message_id: "ab-assist-count-desks",
};
/// The remarks a design can be built with, by the key of the rule.
const REMARKS: [(&str, Message); 13] = [
    (
        "fire.lobby.area",
        Message {
            message_id: "ab-assist-remark-fire-lobby",
        },
    ),
    (
        "brief.shape",
        Message {
            message_id: "ab-assist-remark-shape",
        },
    ),
    (
        "site.width",
        Message {
            message_id: "ab-assist-remark-site-width",
        },
    ),
    (
        "site.depth",
        Message {
            message_id: "ab-assist-remark-site-depth",
        },
    ),
    (
        "brief.storeys",
        Message {
            message_id: "ab-assist-remark-storeys",
        },
    ),
    (
        "brief.units",
        Message {
            message_id: "ab-assist-remark-units",
        },
    ),
    (
        "brief.shops",
        Message {
            message_id: "ab-assist-remark-shops",
        },
    ),
    (
        "brief.shops_street",
        Message {
            message_id: "ab-assist-remark-shops-street",
        },
    ),
    (
        "brief.entrance_street",
        Message {
            message_id: "ab-assist-remark-entrance-street",
        },
    ),
    (
        "brief.main_rooms",
        Message {
            message_id: "ab-assist-remark-main-rooms",
        },
    ),
    (
        "brief.desks",
        Message {
            message_id: "ab-assist-remark-desks",
        },
    ),
    (
        "brief.rooms",
        Message {
            message_id: "ab-assist-remark-rooms",
        },
    ),
    (
        "brief.gross_area",
        Message {
            message_id: "ab-assist-remark-gross-area",
        },
    ),
    (
        "room.proportion",
        Message {
            message_id: "ab-assist-remark-proportion",
        },
    ),
];
const SUMMARY: Message = Message {
    message_id: "ab-assist-changes",
};
pub(super) const ASSUMPTIONS: Message = Message {
    message_id: "ab-assist-assumptions",
};
const NEW_PROBLEMS: Message = Message {
    message_id: "ab-assist-new-problems",
};
const RULES: Message = Message {
    message_id: "ab-assist-rule-findings",
};
pub(super) const SHOW_OBJECTS: Message = Message {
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
    /// How many of its objects the proposal touches.
    touched: usize,
    /// Walls and openings that the proposal deletes.
    removed: Vec<([f64; 2], [f64; 2])>,
    /// Openings, drawn over their wall.
    openings: Vec<([f64; 2], [f64; 2])>,
    rooms: Vec<([f64; 2], String)>,
}

impl Floor {
    /// The lowest and highest corner of the space around `point` up to the next walls; `None`
    /// where a side is open.
    fn free_around(&self, point: [f64; 2]) -> Option<[[f64; 2]; 2]> {
        let [x, y] = point;
        let (mut low, mut high) = ([f64::MIN; 2], [f64::MAX; 2]);
        let mut meet = |axis: usize, at: f64, half: f64| {
            if at < point[axis] {
                low[axis] = low[axis].max(at + half);
            } else {
                high[axis] = high[axis].min(at - half);
            }
        };
        for (start, end, thickness, _) in &self.walls {
            let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
            if (start[1] - y) * (end[1] - y) <= 0.0 && dy.abs() > 1e-6 {
                meet(0, start[0] + dx * (y - start[1]) / dy, thickness / 2.0);
            }
            if (start[0] - x) * (end[0] - x) <= 0.0 && dx.abs() > 1e-6 {
                meet(1, start[1] + dy * (x - start[0]) / dx, thickness / 2.0);
            }
        }
        let closed = (0..2).all(|i| low[i] > f64::MIN && high[i] < f64::MAX && low[i] < high[i]);
        closed.then_some([low, high])
    }
}

/// A proposal to decide on.
pub struct Review {
    outcome: Outcome,
    /// The new problems, in the interface language.
    problems: Vec<String>,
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
    /// `None` when there is nothing to review. `base` is the document without the changes,
    /// `problems` are those the changes would add.
    pub fn of(outcome: Outcome, base: &Snapshot, problems: Vec<String>) -> Option<Self> {
        outcome.proposal.as_ref()?;
        let floors = match (&outcome.preview, &outcome.proposal) {
            (Some(preview), Some(proposal)) => floors(base, preview, proposal),
            _ => Vec::new(),
        };
        let items = outcome.proposal.as_ref().map_or(0, |p| p.items.len());
        // The storey most affected comes into view.
        let floor = (0..floors.len())
            .rev()
            .max_by_key(|i| floors[*i].touched)
            .unwrap_or(0);
        Some(Self {
            outcome,
            problems,
            floors,
            floor,
            chosen: (0..items).collect(),
            applying: None,
        })
    }

    /// The proposal with the items that are chosen; `None` without any.
    pub fn chosen(&self) -> Option<Proposal> {
        let proposal = self.outcome.proposal.as_ref()?;
        let items: Vec<_> = proposal
            .runnable(&self.chosen)
            .into_iter()
            .filter_map(|i| proposal.items.get(i).cloned())
            .collect();
        (!items.is_empty()).then(|| Proposal {
            items,
            ..proposal.clone()
        })
    }

    /// Whether it is a whole building, which has a window of its own.
    pub fn is_design(&self) -> bool {
        self.outcome.design.is_some()
    }

    /// The review in the conversation: small changes to a building that is there.
    pub fn details(&mut self, ui: &mut Ui, cx: &PanelContext<'_>) {
        ui.strong(say(cx.localize, &PROPOSAL, &[]));
        self.facts(ui, cx);
        self.items(ui, cx.localize);
        self.storeys(ui);
        self.plan(ui, cx, 360.0);
        ui.weak(say(cx.localize, &NOT_CERTIFIED, &[]));
    }

    /// The decision and what it is about, without the drawing.
    pub fn choices(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        tab: TabId,
    ) -> Option<Verdict> {
        let verdict = self.decide(ui, cx, tab);
        self.facts(ui, cx);
        ui.weak(say(cx.localize, &NOT_CERTIFIED, &[]));
        self.items(ui, cx.localize);
        verdict
    }

    /// The drawing of a storey as large as there is room for it.
    pub fn drawing(&mut self, ui: &mut Ui, cx: &PanelContext<'_>) {
        self.storeys(ui);
        let tall = f64::from(ui.available_height()).max(120.0);
        self.plan(ui, cx, tall);
    }

    /// The buttons that apply and discard.
    pub fn decide(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        tab: TabId,
    ) -> Option<Verdict> {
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
        const FRAME: Duration = Duration::from_millis(100);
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

    fn facts(&self, ui: &mut Ui, cx: &PanelContext<'_>) {
        let localize = cx.localize;
        let Some(proposal) = &self.outcome.proposal else {
            return;
        };
        if let Some(design) = &self.outcome.design {
            let whole = |v: f64| Value::from(v.round());
            let m = &design.metrics;
            ui.strong(&design.brief.name);
            ui.label(figures(design, localize));
            ui.label(say(
                localize,
                &AREAS,
                &[("gross", whole(m.gross_area)), ("net", whole(m.net_area))],
            ));
            if design.beside {
                ui.colored_label(cx.colors.info, say(localize, &BESIDE, &[]));
            }
            if !design.findings.is_empty() {
                let title = say(localize, &RULES, &[("count", count(design.findings.len()))]);
                ui.colored_label(cx.colors.warning, title);
                for finding in &design.findings {
                    ui.label(format!("• {}", remark(finding, localize)));
                }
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
            for problem in self.problems.iter().take(8) {
                ui.label(format!("• {problem}"));
            }
        }
    }

    /// The storeys to look at.
    fn storeys(&mut self, ui: &mut Ui) {
        if self.floors.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for (index, floor) in self.floors.iter().enumerate() {
                    ui.selectable_value(&mut self.floor, index, &floor.name);
                }
            });
        }
    }

    /// The plan of the storey, not higher than `tall`.
    fn plan(&self, ui: &mut Ui, cx: &PanelContext<'_>, tall: f64) {
        let Some(floor) = self.floors.get(self.floor) else {
            return;
        };
        let ends = || {
            let walls = floor.walls.iter().flat_map(|w| [w.0, w.1]);
            walls.chain(floor.removed.iter().flat_map(|r| [r.0, r.1]))
        };
        let low = ends().fold([f64::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let high = ends().fold([f64::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
        let (width, depth) = (high[0] - low[0] + 1.0, high[1] - low[1] + 1.0);
        let room = ui.available_width().max(80.0);
        let scale = (f64::from(room) / width).min(tall / depth);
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
        for (start, end) in &floor.removed {
            let stroke = Stroke::new(pixels(0.3 * scale).max(2.0), cx.colors.error);
            painter.line_segment([at(*start), at(*end)], stroke);
        }
        // A name stands inside its room, in smaller letters or on two lines where the room is
        // small, and is left out where even that does not fit.
        let usual = pixels(scale * 0.35).clamp(9.0, 14.0);
        for (point, name) in &floor.rooms {
            let Some([low, high]) = floor.free_around(*point) else {
                continue;
            };
            let space = egui::Rect::from_two_pos(at(low), at(high)).shrink(2.0);
            let text = [usual, 9.0, 7.5].into_iter().find_map(|size| {
                let font = egui::FontId::proportional(size);
                let text = painter.layout(name.clone(), font, cx.colors.text, space.width());
                (text.size().x <= space.width() && text.size().y <= space.height()).then_some(text)
            });
            if let Some(text) = text {
                let rect = egui::Rect::from_center_size(space.center(), text.size());
                painter.galley(rect.min, text, cx.colors.text);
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

/// How much there is of what is counted.
fn figures(design: &Design, localize: &dyn Localize) -> String {
    let m = &design.metrics;
    let main = match design.brief.building_type {
        BuildingType::School => &CLASSROOMS,
        BuildingType::Hotel | BuildingType::Dormitory => &GUEST_ROOMS,
        BuildingType::Clinic => &CONSULTING_ROOMS,
        _ => &OFFICES,
    };
    let several = |n: u32| if n > 1 { n } else { 0 };
    [
        (&BUILDINGS, several(m.buildings)),
        (&STOREYS, m.storeys),
        (&DWELLINGS, m.units),
        (main, m.main_rooms),
        (&DESKS, m.desks),
        (&ROOMS, m.rooms),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(message, n)| say(localize, message, &[("count", Value::from(i64::from(n)))]))
    .collect::<Vec<_>>()
    .join(", ")
}

fn remark(finding: &Finding, localize: &dyn Localize) -> String {
    let message = REMARKS.iter().find(|(rule, _)| *rule == finding.rule);
    let Some((_, message)) = message else {
        // A rule of a rule set of one's own.
        return format!(
            "{}: {:.2} ({:.2})",
            finding.rule, finding.value, finding.limit
        );
    };
    let round = |v: f64| Value::from((v * 10.0).round() / 10.0);
    let room = finding.room.clone().unwrap_or_default();
    say(
        localize,
        message,
        &[
            ("value", round(finding.value)),
            ("limit", round(finding.limit)),
            ("room", Value::from(room)),
        ],
    )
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

/// The two ends of an opening on its wall.
fn opening(snapshot: &Snapshot, object: &Object) -> Option<([f64; 2], [f64; 2])> {
    let insert = Insert::of(snapshot, object)?;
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
}

/// The storeys with walls that the proposal touches, the lowest first.
fn floors(base: &Snapshot, snapshot: &Snapshot, proposal: &Proposal) -> Vec<Floor> {
    let touched: BTreeSet<ObjectId> = proposal
        .items
        .iter()
        .flat_map(|i| i.created.iter().chain(&i.changed))
        .map(|t| t.id)
        .collect();
    let named = |object: &Object| {
        types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned()
    };
    let several = spatial::buildings(snapshot).len() > 1;
    let mut found: BTreeMap<ObjectId, (Floor, bool)> = BTreeMap::new();
    let mut place = |id: ObjectId, put: &mut dyn FnMut(&mut Floor)| {
        let Some(storey) = storey_of(snapshot, id) else {
            return;
        };
        let (floor, any) = found.entry(storey.id).or_insert_with(|| {
            let mut name = named(&storey);
            if several && let Some(building) = storey.header.owner {
                let building = spatial::get(snapshot, building);
                let building = building.as_deref().map_or_else(String::new, named);
                // The storeys of an added building carry its name already.
                if !name.starts_with(&building) {
                    name = format!("{building} · {name}");
                }
            }
            let floor = Floor {
                name,
                walls: Vec::new(),
                touched: 0,
                removed: Vec::new(),
                openings: Vec::new(),
                rooms: Vec::new(),
            };
            (floor, false)
        });
        put(floor);
        *any |= touched.contains(&id);
        floor.touched += usize::from(touched.contains(&id));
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
            let line = opening(snapshot, &object);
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
    // What is deleted is only in the document without the changes.
    for item in proposal.items.iter().flat_map(|i| &i.deleted) {
        let Some(object) = spatial::get(base, item.id) else {
            continue;
        };
        let line = match Wall::of(base, &object) {
            Some(wall) => Some((wall.start, wall.end)),
            None => opening(base, &object),
        };
        if let (Some(line), Some(storey)) = (line, storey_of(base, item.id))
            && let Some((floor, any)) = found.get_mut(&storey.id)
        {
            floor.removed.push(line);
            floor.touched += 1;
            *any = true;
        }
    }
    let mut out: Vec<(String, f64, Floor)> = found
        .into_iter()
        .filter(|(_, (floor, any))| *any && !(floor.walls.is_empty() && floor.removed.is_empty()))
        .map(|(id, (floor, _))| {
            let height = spatial::get(snapshot, id)
                .and_then(|s| spatial::level_of(snapshot, &s))
                .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
                .unwrap_or(0.0);
            let building = spatial::get(snapshot, id)
                .and_then(|s| spatial::get(snapshot, s.header.owner?))
                .map_or_else(String::new, |b| named(&b));
            (building, height, floor)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out.into_iter().map(|(.., floor)| floor).collect()
}
