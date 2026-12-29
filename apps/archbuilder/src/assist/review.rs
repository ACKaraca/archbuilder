//! The review of a proposal: its figures, a plan of each storey with the changes in color, the
//! list of changes to choose from, and Apply and Discard.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::error::Value;
use arc_base::{Cancel, Result};
use arc_command::{Permission, Session, Surface};
use arc_ui::egui::{self, CollapsingHeader, Ui};
use arc_ui::theme::tokens;
use arc_ui::{Intent, Localize};
use archbuilder_assist::BuildingType;
use archbuilder_assist::agent::codes::STALE;
use archbuilder_assist::agent::design::Design;
use archbuilder_assist::agent::log::{Decision, Entry};
use archbuilder_assist::agent::{Applied, ApplyOptions, Applying, Outcome, Proposal};
use archbuilder_assist::plan::Finding;

use super::drawing::Floor;
use super::{APPLIED, DISCARDED, Message, STEPS, STOP, count, error_line, say};
use crate::properties::kit;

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
const REMARKS: [(&str, Message); 14] = [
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
    /// `None` when there is nothing to review. `floors` are the storeys to look at, `problems`
    /// those the changes would add.
    pub fn of(outcome: Outcome, floors: Vec<Floor>, problems: Vec<String>) -> Option<Self> {
        outcome.proposal.as_ref()?;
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
        ui.label(arc_ui::fonts::title(say(cx.localize, &PROPOSAL, &[])));
        self.facts(ui, cx);
        self.items(ui, cx.localize);
        self.storeys(ui);
        let tall = tokens(ui).metrics.row_height * 14.0;
        self.plan(ui, cx, tall);
        kit::note(ui, &say(cx.localize, &NOT_CERTIFIED, &[]));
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
        kit::note(ui, &say(cx.localize, &NOT_CERTIFIED, &[]));
        self.items(ui, cx.localize);
        verdict
    }

    /// The drawing of a storey as large as there is room for it.
    pub fn drawing(&mut self, ui: &mut Ui, cx: &PanelContext<'_>) {
        self.storeys(ui);
        let tall = ui
            .available_height()
            .max(tokens(ui).metrics.row_height * 5.0);
        self.plan(ui, cx, tall);
    }

    /// Applies all of the proposal, as its button does; the end when it cannot begin.
    pub fn apply_all(&mut self, cx: &PanelContext<'_>, tab: TabId) -> Option<Verdict> {
        let proposal = self.outcome.proposal.as_ref()?;
        match self.start(cx, tab, proposal, true) {
            Ok(applying) => {
                self.applying = Some(applying);
                None
            }
            Err(error) => Some(Verdict::Applied(Err(error))),
        }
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
        kit::line_with(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = tokens(ui).metrics.margin;
                let whole = self.chosen.len() == proposal.items.len();
                let label = if whole { &APPLY } else { &APPLY_PART };
                let text = say(localize, label, &[("count", count(self.chosen.len()))]);
                let ready = idle && !self.chosen.is_empty();
                if kit::primary(ui, &text, ready).clicked() {
                    started = Some(self.start(cx, tab, proposal, whole));
                }
                let discard = egui::Button::new(say(localize, &DISCARD, &[]));
                if ui.add_enabled(idle, discard).clicked() {
                    verdict = Some(Verdict::Discarded);
                }
            },
            |ui| {
                kit::line(ui, arc_ui::fonts::title(say(localize, &PROPOSAL, &[])));
            },
        );
        ui.add_space(tokens(ui).metrics.spacing);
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
        let (applying, cancel) = self.applying.as_mut()?;
        let applied = advance(ui, cx, tab, (applying, cancel))?;
        let back = applying.takes_all_back();
        self.applying = None;
        if applied
            .as_ref()
            .is_err_and(|e| back && e.code() != STALE.code)
            && let Some(proposal) = &mut self.outcome.proposal
            && let Ok(tab) = cx.app.tab(tab)
        {
            // The content is what the proposal was made for, so it can be applied again.
            proposal.base_revision = tab.document().snapshot().revision();
        }
        if applied.is_ok() {
            cx.actions
                .push(Action::Line(arc_ui::LineAction::Invoke(Intent::new(
                    crate::shortcuts::ui::ZOOM_EXTENTS,
                ))));
        }
        Some(Verdict::Applied(applied))
    }

    /// Gets ready to run the chosen items on the document ([`Self::advance`] runs them).
    fn start(
        &self,
        cx: &PanelContext<'_>,
        tab: TabId,
        proposal: &Proposal,
        whole: bool,
    ) -> Result<(Applying, Cancel)> {
        // A designed building is whole; single changes are collected until somebody looked at them.
        let set = say(cx.localize, &REVIEW_SET, &[]);
        let options = ApplyOptions {
            group: "assist",
            only: (!whole).then_some(&self.chosen),
            review_set: self.outcome.design.is_none().then_some(set.as_str()),
            cancel: Cancel::new(),
        };
        begin(cx, tab, proposal, &options)
    }

    fn facts(&self, ui: &mut Ui, cx: &PanelContext<'_>) {
        let localize = cx.localize;
        let Some(proposal) = &self.outcome.proposal else {
            return;
        };
        if let Some(design) = &self.outcome.design {
            let whole = |v: f64| Value::from(v.round());
            let m = &design.metrics;
            ui.label(arc_ui::fonts::title(&design.brief.name));
            ui.label(figures(design, localize));
            ui.label(say(
                localize,
                &AREAS,
                &[("gross", whole(m.gross_area)), ("net", whole(m.net_area))],
            ));
            if design.beside {
                kit::remark(ui, "info", cx.colors.info, say(localize, &BESIDE, &[]));
            }
            if !design.findings.is_empty() {
                let title = say(localize, &RULES, &[("count", count(design.findings.len()))]);
                kit::remark(ui, "warning", cx.colors.warning, title);
                for finding in &design.findings {
                    kit::note(ui, &format!("• {}", remark(finding, localize)));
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
            kit::muted(ui, say(localize, &ASSUMPTIONS, &[]));
            for line in &self.outcome.assumptions {
                kit::note(ui, &format!("• {line}"));
            }
        }
        let new = self
            .outcome
            .findings
            .as_ref()
            .and_then(|f| f["new"].as_i64())
            .unwrap_or(0);
        if new > 0 {
            let text = say(localize, &NEW_PROBLEMS, &[("count", Value::from(new))]);
            kit::remark(ui, "warning", cx.colors.warning, text);
            for problem in self.problems.iter().take(8) {
                kit::note(ui, &format!("• {problem}"));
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
    fn plan(&self, ui: &mut Ui, cx: &PanelContext<'_>, tall: f32) {
        if let Some(floor) = self.floors.get(self.floor) {
            floor.show(ui, cx, tall);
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
            .icon(kit::fold_mark)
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

/// Gets ready to run `proposal` on the document of `tab`; [`advance`] runs it.
pub(crate) fn begin(
    cx: &PanelContext<'_>,
    tab: TabId,
    proposal: &Proposal,
    options: &ApplyOptions<'_>,
) -> Result<(Applying, Cancel)> {
    let tab = cx.app.tab(tab)?;
    // A document without edits refuses the commands: the session may only read.
    let permissions: &[Permission] = if tab.is_read_only() {
        &[Permission::Read]
    } else {
        &[Permission::Read, Permission::Edit]
    };
    let mut session = Session::new(Surface::Ui, permissions.iter().copied());
    session.clock = Arc::clone(&cx.app.product().headless().clock);
    let applying = Applying::new(tab.document(), &session, proposal, options)?;
    Ok((applying, options.cancel.clone()))
}

/// Runs the next commands of `applying` for a part of a second, with how far it is and the button
/// that stops it over the window; the end of the run once it is there.
pub(crate) fn advance(
    ui: &Ui,
    cx: &PanelContext<'_>,
    tab: TabId,
    (applying, cancel): (&mut Applying, &Cancel),
) -> Option<Result<Applied>> {
    const FRAME: Duration = Duration::from_millis(100);
    let localize = cx.localize;
    let (done, all) = applying.progress();
    egui::Modal::new(egui::Id::unique("archbuilder-assist-apply")).show(ui.ctx(), |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().color(cx.colors.accent));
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
        match applying.step(registry, document) {
            Ok(None) => {}
            Ok(Some(applied)) => return Some(Ok(applied)),
            Err(error) => return Some(Err(error)),
        }
    }
    None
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
