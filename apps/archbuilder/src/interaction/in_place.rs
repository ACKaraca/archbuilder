//! The session of an element modeled in place in the window: the pointer, the typed words and
//! numbers and the buttons reach [`crate::in_place::Session`] here, and Finish runs the one
//! command that puts the element into the project. While a session is open in a tab, the tools of
//! the model wait: only the views, the snaps and the file commands work beside it.

use arc_app::shell::InteractionContext;
use arc_base::error::Value;
use arc_base::math::Point3;
use arc_base::{Error, ObjectId, Result};
use arc_command::Invocation;
use arc_command::prompt::{Accept, KeywordOption, Prompt};
use arc_ui::egui::PointerButton;
use arc_ui::{Intent, LineAction, OverlayColor, PointerEvent, PointerKind, ProductOverlay};
use archbuilder_commands::in_place_session::IN_PLACE_FINISH;
use archbuilder_model::family::def::{Category, FormKind};
use archbuilder_model::family::forming::{self, Dial, Part};
use archbuilder_model::spatial;
use archbuilder_model::units::{UnitKind, length_text};

use super::WallInteraction;
use crate::in_place::{self, Kind, Motion, Pen, Session, Stage, Tool};
use crate::shortcuts::ui;

/// A message of the application, named by identifier.
struct Msg {
    message_id: &'static str,
}

const SELECT: Msg = Msg {
    message_id: "ab-prompt-in-place",
};
const PLANE: Msg = Msg {
    message_id: "ab-prompt-in-place-plane",
};
const OUTLINE: Msg = Msg {
    message_id: "ab-prompt-in-place-outline",
};
const PATH: Msg = Msg {
    message_id: "ab-prompt-in-place-path",
};
const TOP: Msg = Msg {
    message_id: "ab-prompt-in-place-top",
};
const AXIS: Msg = Msg {
    message_id: "ab-prompt-in-place-axis",
};
const SECTION: Msg = Msg {
    message_id: "ab-prompt-in-place-section",
};
const SECTION_END: Msg = Msg {
    message_id: "ab-prompt-in-place-section-end",
};
const RESHAPE: Msg = Msg {
    message_id: "ab-prompt-in-place-reshape",
};
const MOVE: Msg = Msg {
    message_id: "ab-prompt-in-place-move",
};
const ROTATE: Msg = Msg {
    message_id: "ab-prompt-in-place-rotate",
};
const MIRROR: Msg = Msg {
    message_id: "ab-prompt-in-place-mirror",
};
const CUT: Msg = Msg {
    message_id: "ab-prompt-in-place-cut",
};
const START: Msg = Msg {
    message_id: "ab-prompt-in-place-start",
};
const OPENED: Msg = Msg {
    message_id: "ab-notice-in-place-opened",
};
const FINISHED: Msg = Msg {
    message_id: "ab-notice-in-place-finished",
};
const CANCELLED: Msg = Msg {
    message_id: "ab-notice-in-place-cancelled",
};
const BUSY: Msg = Msg {
    message_id: "ab-notice-in-place-busy",
};
const NONE: Msg = Msg {
    message_id: "ab-notice-in-place-none",
};
const UNKNOWN: Msg = Msg {
    message_id: "ab-notice-in-place-unknown",
};

/// The keywords of the session, in the order the prompt offers them: the word, the label and the
/// shortcut letter.
const KEYWORDS: [(&str, Msg, char); 13] = [
    (
        "finish",
        Msg {
            message_id: "ab-keyword-in-place-finish",
        },
        'f',
    ),
    (
        "cancel",
        Msg {
            message_id: "ab-keyword-in-place-cancel",
        },
        'x',
    ),
    (
        "line",
        Msg {
            message_id: "ab-keyword-in-place-line",
        },
        'l',
    ),
    (
        "rectangle",
        Msg {
            message_id: "ab-keyword-in-place-rectangle",
        },
        'r',
    ),
    (
        "polygon",
        Msg {
            message_id: "ab-keyword-in-place-polygon",
        },
        'g',
    ),
    (
        "circle",
        Msg {
            message_id: "ab-keyword-in-place-circle",
        },
        'c',
    ),
    (
        "arc",
        Msg {
            message_id: "ab-keyword-in-place-arc",
        },
        'a',
    ),
    (
        "spline",
        Msg {
            message_id: "ab-keyword-in-place-spline",
        },
        's',
    ),
    (
        "pick",
        Msg {
            message_id: "ab-keyword-in-place-pick",
        },
        'p',
    ),
    (
        "add",
        Msg {
            message_id: "ab-keyword-in-place-add",
        },
        'n',
    ),
    (
        "straight",
        Msg {
            message_id: "ab-keyword-in-place-straight",
        },
        't',
    ),
    (
        "delete",
        Msg {
            message_id: "ab-keyword-in-place-delete",
        },
        'd',
    ),
    (
        "done",
        Msg {
            message_id: "ab-keyword-in-place-done",
        },
        'e',
    ),
];

/// Whether the prompt of `tool` offers `word`.
fn offers(tool: &Tool, word: &str) -> bool {
    match word {
        "finish" | "cancel" => true,
        "line" | "rectangle" | "polygon" | "circle" | "arc" | "spline" | "pick" => {
            matches!(tool, Tool::Draw(d) if d.stage != Stage::Axis)
                || word == "arc" && matches!(tool, Tool::Reshape(_))
        }
        "add" | "straight" | "delete" => matches!(tool, Tool::Reshape(_)),
        "done" => matches!(tool, Tool::Reshape(_) | Tool::Draw(_)),
        _ => false,
    }
}

fn prompt_of(tool: &Tool) -> &'static str {
    match tool {
        Tool::Select => SELECT.message_id,
        Tool::Plane => PLANE.message_id,
        Tool::Draw(d) => match (d.stage, d.kind) {
            (Stage::Base, Kind::Sweep | Kind::SweepBlend) => PATH.message_id,
            (Stage::Base, _) => OUTLINE.message_id,
            (Stage::Top, _) => TOP.message_id,
            (Stage::Axis, _) => AXIS.message_id,
            (Stage::Section, _) => SECTION.message_id,
            (Stage::SectionEnd, _) => SECTION_END.message_id,
        },
        Tool::Reshape(_) => RESHAPE.message_id,
        Tool::Displace(Motion::Move, _) => MOVE.message_id,
        Tool::Displace(Motion::Rotate, _) => ROTATE.message_id,
        Tool::Displace(Motion::Mirror, _) => MIRROR.message_id,
        Tool::Cut => CUT.message_id,
        Tool::Start(..) => START.message_id,
    }
}

/// What the controller keeps of the session of its tab.
#[derive(Debug, Default)]
pub(super) struct InPlace {
    /// Whether a session is open.
    pub(super) open: bool,
    prompt: Option<Prompt>,
    overlays: Vec<ProductOverlay>,
    /// The change of the session that is drawn, and where it is.
    drawn: Option<(u64, Option<ObjectId>)>,
    /// The plans that are drawn faded.
    plans: Vec<ObjectId>,
    pub(super) steps: usize,
}

impl WallInteraction {
    /// Opens a session: a new element with the `name` and `category` of the intent, or the element
    /// it names, else the selected one.
    pub(super) fn in_place_open(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
        edit: bool,
    ) -> Result<()> {
        if in_place::active(cx.tab()) {
            self.say(cx, BUSY.message_id, &[]);
            return Ok(());
        }
        let snapshot = cx.document()?.snapshot();
        let text = |key: &str| intent.params.get(key).and_then(|v| v.as_str());
        let session = if edit {
            let named = text("element").and_then(|t| t.parse().ok());
            let found = named
                .into_iter()
                .chain(cx.selection().iter().copied())
                .find(|id| in_place::editable(&snapshot, *id).is_some());
            let Some(id) = found else {
                self.say(cx, NONE.message_id, &[]);
                return Ok(());
            };
            Session::edit(&snapshot, id)?
        } else {
            let category = text("category").and_then(Category::parse);
            let Some((storey, _)) = self
                .habits
                .plan
                .and_then(|v| crate::plan_state::storey_of(&snapshot, v))
                .or_else(|| crate::wall_tool::storey_for(&snapshot, cx.selection()))
            else {
                self.say(cx, NONE.message_id, &[]);
                return Ok(());
            };
            Session::new(
                &snapshot,
                storey,
                text("name").unwrap_or_default(),
                category.unwrap_or(Category::GenericModel),
            )?
        };
        self.stop_all();
        in_place::open(cx.tab(), session);
        self.in_place = InPlace {
            open: true,
            ..InPlace::default()
        };
        crate::in_place_window::session_opened();
        self.say(cx, OPENED.message_id, &[]);
        Ok(())
    }

    /// Ends the session and draws the model again as it is.
    fn in_place_end(&mut self, cx: &InteractionContext<'_>) {
        let project = in_place::close(cx.tab());
        let plans = std::mem::take(&mut self.in_place).plans;
        crate::view_tint::fade(false);
        cx.ask_extraction(&project.into_iter().chain(plans).collect::<Vec<_>>());
    }

    fn in_place_finish(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let state = in_place::with(cx.tab(), |s| {
            // What is drawn or changed is taken first, as by Enter.
            let pending = match &s.tool {
                Tool::Draw(d) => !d.loops.is_empty() || !d.open.points.is_empty(),
                Tool::Reshape(_) => true,
                _ => false,
            };
            if pending {
                s.enter()?;
            }
            // A form that still asks for something keeps the session open.
            if s.drawing() {
                return Ok(None);
            }
            if s.element().is_some() && !s.changed() {
                return Ok(Some(None));
            }
            s.params().map(|p| Some(Some(p)))
        });
        // `None`: nothing to finish yet. `Some(None)`: nothing changed.
        let Some(params) = state.transpose()?.flatten() else {
            return Ok(());
        };
        if let Some(params) = params {
            let mut invocation = Invocation::new(IN_PLACE_FINISH, params);
            invocation.seed = self.next_seed();
            // The session stays open when the element is refused.
            let made = cx.invoke(invocation)?.value;
            self.say(cx, FINISHED.message_id, &[]);
            let element = made.get("element").and_then(|v| v.as_str());
            if let Some(id) = element.and_then(|t| t.parse::<ObjectId>().ok()) {
                cx.ask(super::habits::select_intent(&[id], "replace"));
            }
        }
        self.in_place_end(cx);
        Ok(())
    }

    /// What `word` does in the session; `None` for a word it does not know.
    #[allow(clippy::too_many_lines, reason = "one arm per word")]
    pub(super) fn in_place_word(
        &mut self,
        cx: &InteractionContext<'_>,
        word: &str,
    ) -> Option<Result<()>> {
        let tab = cx.tab();
        let on = |f: &mut dyn FnMut(&mut Session) -> Result<()>| {
            Some(in_place::with(tab, f).unwrap_or(Ok(())))
        };
        let start = |tool: Tool| {
            on(&mut |s| {
                if s.selected.is_empty() {
                    return Err(Error::new(
                        archbuilder_commands::error::codes::NOTHING_SELECTED,
                    ));
                }
                s.tool = tool.clone();
                Ok(())
            })
        };
        let kind = match word {
            "extrude" => Some(Kind::Extrude),
            "blend" => Some(Kind::Blend),
            "revolve" => Some(Kind::Revolve),
            "sweep" => Some(Kind::Sweep),
            "sweepblend" => Some(Kind::SweepBlend),
            _ => None,
        };
        if let Some(kind) = kind {
            return on(&mut |s| {
                s.draw(kind);
                Ok(())
            });
        }
        // In an outline that is changed, `arc` bends a side; else it is a pen.
        let reshaping =
            in_place::with(tab, |s| matches!(s.tool, Tool::Reshape(_))).unwrap_or(false);
        if reshaping && matches!(word, "add" | "delete" | "straight" | "arc") {
            return on(&mut |s| {
                s.corner_word(word);
                Ok(())
            });
        }
        if let Some((pen, _)) = Pen::ALL.iter().find(|(_, w)| *w == word) {
            return on(&mut |s| {
                s.choose(*pen);
                Ok(())
            });
        }
        if let Some(id) = word.strip_prefix("start:") {
            let start = archbuilder_model::family::starts::find(id)?;
            let values = crate::in_place_window::start_values(start);
            return on(&mut |s| {
                s.tool = Tool::Start(start.id, values.clone());
                Ok(())
            });
        }
        match word {
            "finish" => Some(self.in_place_finish(cx)),
            "cancel" => {
                self.in_place_end(cx);
                self.say(cx, CANCELLED.message_id, &[]);
                Some(Ok(()))
            }
            "done" => on(&mut Session::enter),
            "undo" => on(&mut |s| {
                s.undo();
                Ok(())
            }),
            "redo" => on(&mut |s| {
                s.redo();
                Ok(())
            }),
            "void" | "solid" => on(&mut |s| {
                s.void = word == "void";
                Ok(())
            }),
            "makevoid" | "makesolid" => on(&mut |s| {
                let kind = if word == "makevoid" {
                    FormKind::Void
                } else {
                    FormKind::Solid
                };
                let keys = s.selected.clone();
                s.change(|def| forming::set_kind(def, &keys, kind))
            }),
            "plane" => on(&mut |s| {
                s.tool = Tool::Plane;
                Ok(())
            }),
            "workplane" => {
                let snapshot = cx.document().map(arc_doc::Document::snapshot);
                let view = snapshot
                    .as_ref()
                    .ok()
                    .and_then(|s| super::open_view_of(cx, s));
                on(&mut |s| match &snapshot {
                    Ok(snapshot) => s.use_work_plane(snapshot, view),
                    Err(_) => Ok(()),
                })
            }
            "level" => on(&mut |s| {
                s.use_level();
                Ok(())
            }),
            "move" => start(Tool::Displace(Motion::Move, Vec::new())),
            "rotate" => start(Tool::Displace(Motion::Rotate, Vec::new())),
            "mirror" => start(Tool::Displace(Motion::Mirror, Vec::new())),
            "cut" => start(Tool::Cut),
            "join" | "separate" => on(&mut |s| {
                let keys = s.selected.clone();
                s.change(|def| forming::join(def, &keys, word == "join"))
            }),
            "delete" => on(&mut |s| {
                let keys = std::mem::take(&mut s.selected);
                s.change(|def| forming::remove(def, &keys))
            }),
            "outline" => on(&mut |s| s.reshape(Part::Base)),
            "top" => on(&mut |s| s.reshape(Part::End)),
            "section" => on(&mut |s| s.reshape(Part::Section)),
            "all" => on(&mut |s| {
                s.selected = s.def.forms.iter().map(|f| f.key.clone()).collect();
                Ok(())
            }),
            _ => None,
        }
    }

    /// An action of the line while a session is open; `None` leaves it to the window as before.
    pub(super) fn in_place_line(
        &mut self,
        cx: &InteractionContext<'_>,
        action: &LineAction,
    ) -> Option<Result<()>> {
        if !in_place::active(cx.tab()) {
            return None;
        }
        let tab = cx.tab();
        let step = |f: fn(&mut Session) -> bool| {
            in_place::with(tab, f);
            Some(Ok(()))
        };
        match action {
            LineAction::ClearInput => None,
            LineAction::Cancel => step(Session::escape),
            LineAction::Back => step(Session::undo),
            LineAction::Repeat => Some(Ok(())),
            LineAction::Submit(text) => Some(self.in_place_text(cx, text)),
            LineAction::Invoke(intent) | LineAction::CancelThen(intent) => {
                let command = intent.command.as_str();
                match command {
                    arc_app::commands::EDIT_UNDO => step(Session::undo),
                    arc_app::commands::EDIT_REDO => step(Session::redo),
                    arc_app::commands::SELECT_CLEAR => step(Session::escape),
                    archbuilder_commands::wall::OBJECT_DELETE => self.in_place_word(cx, "delete"),
                    ui::SELECT_ALL => self.in_place_word(cx, "all"),
                    ui::IN_PLACE_DO => {
                        let word = intent.params.get("do").and_then(|v| v.as_str());
                        word.and_then(|w| self.in_place_word(cx, w))
                    }
                    // The views, the display and the application work on; the model waits.
                    _ if command.starts_with("app.") || command.starts_with("archbuilder.view") => {
                        None
                    }
                    _ => {
                        self.say(cx, BUSY.message_id, &[]);
                        Some(Ok(()))
                    }
                }
            }
        }
    }

    /// A typed line or a pressed button of the session: a word, numbers for what is drawn, or
    /// Enter.
    fn in_place_text(&mut self, cx: &InteractionContext<'_>, text: &str) -> Result<()> {
        let tab = cx.tab();
        let word = text.trim().to_lowercase();
        let word = word
            .strip_prefix("inplace")
            .map_or(word.as_str(), str::trim);
        if word.is_empty() {
            return in_place::with(tab, Session::enter).unwrap_or(Ok(()));
        }
        let snapshot = cx.document()?.snapshot();
        let units = spatial::unit_settings(&snapshot);
        let separator = cx.decimal_separator();
        // Numbers: two are parted by a space or a semicolon, and by a comma where that is not the
        // decimal sign.
        let parts: Vec<&str> = word
            .split(|c: char| c == ';' || c.is_whitespace() || (c == ',' && separator != ','))
            .filter(|p| !p.is_empty())
            .collect();
        let numbers: Option<Vec<f64>> = parts
            .iter()
            .map(|p| units.parse(UnitKind::Length, p, separator))
            .collect();
        let turning = in_place::with(
            tab,
            |s| matches!(&s.tool, Tool::Displace(Motion::Rotate, p) if !p.is_empty()),
        );
        if turning == Some(true)
            && let [one] = parts.as_slice()
            && let Some(angle) = units.parse(UnitKind::Angle, one, separator)
        {
            return in_place::with(tab, |s| s.typed_angle(angle)).map_or(Ok(()), |r| r.map(drop));
        }
        if let Some(numbers) = numbers
            && in_place::with(tab, |s| s.typed(&numbers)).transpose()? == Some(true)
        {
            return Ok(());
        }
        if let Some(result) = self.in_place_word(cx, word) {
            return result;
        }
        // A keyword by its letter or its name in the interface language.
        let language = cx.language().to_owned();
        let tool = in_place::with(tab, |s| s.tool.clone());
        let named = KEYWORDS.iter().find(|(id, label, key)| {
            tool.as_ref().is_some_and(|t| offers(t, id))
                && ((word.chars().count() == 1 && word.starts_with(*key))
                    || self.localizer(&language).is_some_and(|l| {
                        arc_ui::fold_case(&l.format(label.message_id, &[]).text, &language)
                            == arc_ui::fold_case(word, &language)
                    }))
        });
        if let Some((id, ..)) = named {
            return self.in_place_word(cx, id).unwrap_or(Ok(()));
        }
        // A view can still be opened or framed by its word.
        if let Some(intent) = self
            .habit_word(text)
            .filter(|i| i.command.starts_with("archbuilder.view") || i.command.starts_with("app."))
        {
            return self.intent(cx, &intent);
        }
        self.say(
            cx,
            UNKNOWN.message_id,
            &[("word", Value::from(text.trim()))],
        );
        Ok(())
    }

    /// The pointer while a session is open.
    pub(super) fn in_place_pointer(
        &mut self,
        cx: &InteractionContext<'_>,
        event: &PointerEvent,
    ) -> bool {
        let tab = cx.tab();
        let Some(ray) = event.model.and_then(|m| super::view_ray(cx, m)) else {
            return false;
        };
        let ppu = self.ppu.max(1.0e-6);
        let primary = event.button == Some(PointerButton::Primary);
        let Ok(snapshot) = cx.document().map(arc_doc::Document::snapshot) else {
            return false;
        };
        // Where the pointer is on the plane, snapped.
        let state = in_place::with(tab, |s| (s.working(), s.takes_points(), s.from(), s.storey));
        let Some((frame, points, from, storey)) = state else {
            return false;
        };
        let raw = in_place::on_plane(&frame, ray);
        let hit = raw.filter(|_| points).and_then(|p| {
            let unseen = self.unseen(cx);
            let at = PointerEvent {
                model: Some(Point3::new(p[0], p[1], 0.0)),
                ..*event
            };
            let below = super::scene_at(&snapshot, storey, &unseen, &at);
            let scene = in_place::with(tab, |s| s.scene(Some(below)))?;
            crate::snap::snap(&self.snap_input(&scene, p, event, from, &[], &[]))
        });
        let at = hit.as_ref().map(|h| h.point).or(raw);
        in_place::with(tab, |s| {
            s.cursor = at;
            s.snapped = hit;
        });
        match event.kind {
            PointerKind::Move => in_place::with(tab, |s| s.drag(ray, at)).unwrap_or(false),
            PointerKind::Press if primary => {
                let frame = Self::direct_frame(cx, ppu);
                let apart = |p: [f64; 3]| {
                    let [x, y] = frame.offset(&ray, p);
                    Some(x.hypot(y))
                };
                in_place::with(tab, |s| s.press(ray, &apart, ppu)).unwrap_or(false)
            }
            PointerKind::Release if primary => {
                in_place::with(tab, Session::release).unwrap_or(false)
            }
            PointerKind::Click if primary => {
                let faces = in_place::with(tab, |s| (s.takes_face(), s.element()));
                let model = faces.filter(|(takes, _)| *takes).and_then(|(_, own)| {
                    let mut hidden = self.habits.lists.hidden.clone();
                    hidden.extend(own);
                    hidden.extend(super::off_plan(cx, &snapshot));
                    in_place::face_under(&snapshot, &hidden, ray)
                });
                let add = event.modifiers.shift || event.modifiers.ctrl;
                let done = in_place::with(tab, |s| s.click(ray, at, model, ppu, add));
                if let Some(Err(error)) = done {
                    self.notice_error(cx, &error);
                }
                true
            }
            _ => false,
        }
    }

    /// The step of every frame: what the session shows, and the bodies to draw again.
    pub(super) fn in_place_frame(&mut self, cx: &InteractionContext<'_>) {
        let tab = cx.tab();
        if !in_place::active(tab) {
            // The view of another tab stays as it is.
            crate::view_tint::fade(false);
            return;
        }
        crate::view_tint::fade(true);
        if let Some(plan) = self.habits.plan
            && !self.in_place.plans.contains(&plan)
        {
            self.in_place.plans.push(plan);
            cx.ask_extraction(&[plan]);
        }
        self.in_place.open = true;
        let f = cx.camera().forward();
        let solid = self.habits.shown_3d.is_some();
        let ppu = self.ppu;
        let units = cx
            .document()
            .map(|d| spatial::unit_settings(&d.snapshot()))
            .unwrap_or_default();
        let separator = cx.decimal_separator();
        let shown = in_place::with(tab, |s| {
            let mut overlays = s.overlays([f.x, f.y, f.z], ppu, solid);
            if let Some(hit) = &s.snapped
                && let Some(kind) = hit.kind.marker()
            {
                let p = s.working().point([hit.point[0], hit.point[1], 0.0]);
                overlays.push(ProductOverlay::Snap {
                    kind,
                    at: Point3::new(p[0], p[1], p[2]),
                });
            }
            if let Some((at, dial, value)) = s.pulled() {
                let text = if matches!(dial, Dial::From | Dial::Angle | Dial::Twist) {
                    let degrees = format!("{:.0}°", value.to_degrees());
                    degrees.replace('.', &separator.to_string())
                } else {
                    length_text(value, units, separator)
                };
                overlays.push(
                    ProductOverlay::Label {
                        at: Point3::new(at[0], at[1], at[2]),
                        text,
                    }
                    .colored(OverlayColor::Accent),
                );
            }
            let words = KEYWORDS.iter().filter(|(id, ..)| offers(&s.tool, id));
            let prompt = Prompt::new(
                "in-place",
                prompt_of(&s.tool),
                Accept::keywords(words.map(|(id, label, key)| {
                    KeywordOption::new(*id, label.message_id).with_shortcut(*key)
                })),
            );
            (overlays, prompt, s.element(), (s.revision, s.element()))
        });
        let Some((overlays, prompt, own, drawn)) = shown else {
            return;
        };
        self.in_place.overlays = overlays;
        self.in_place.prompt = Some(prompt);
        self.in_place.steps = 1;
        // The element itself is shown as the session has it.
        self.habits.lists.hidden.extend(own);
        if self.in_place.drawn != Some(drawn) {
            self.in_place.drawn = Some(drawn);
            let project = cx
                .document()
                .ok()
                .and_then(|d| spatial::project(&d.snapshot()))
                .map(|p| p.id);
            cx.ask_extraction(&project.into_iter().collect::<Vec<_>>());
        }
    }

    /// The prompt of the session.
    pub(super) fn in_place_prompt(&self) -> Option<Prompt> {
        self.in_place.prompt.clone().filter(|_| self.in_place.open)
    }

    /// What the session draws over the viewport.
    pub(super) fn in_place_overlays(&self) -> Vec<ProductOverlay> {
        self.in_place.overlays.clone()
    }
}
