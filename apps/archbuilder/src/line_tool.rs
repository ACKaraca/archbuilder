//! The tool that draws single lines of the open plan, section or elevation another way
//! ([`archbuilder_model::linework`]), without any windowing.
//!
//! The strip offers the looks; a number is a line weight in millimeters and `#rrggbb` a color. A
//! click gives the look to the line under the pointer, or in parts to what lies between two more
//! clicks on it. The option to restore shows the lines drawn another way, the hidden ones
//! included, and a click makes the one under the pointer usual again. The tool stays until Escape.

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_command::Invocation;
use arc_command::prompt::{Accept, KeywordOption, PointDims, Prompt};
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_commands::linework::SET_LINES;
use archbuilder_model::linework::{self, Hit, Line, Look};
use archbuilder_model::{graphics, names, plan, spatial};
use serde_json::json;

use crate::annotation_view::Side;
use crate::geometry_tools::Reply;

/// A message of the application, named by identifier.
struct Msg {
    message_id: &'static str,
}

const PICK: Msg = Msg {
    message_id: "ab-prompt-line-pick",
};
const FROM: Msg = Msg {
    message_id: "ab-prompt-line-from",
};
const TO: Msg = Msg {
    message_id: "ab-prompt-line-to",
};
const RESTORE: Msg = Msg {
    message_id: "ab-prompt-line-restore",
};
const NOTHING_THERE: Msg = Msg {
    message_id: "ab-notice-line-nothing-there",
};
const NO_DRAWING: Msg = Msg {
    message_id: "ab-notice-line-no-drawing",
};
const UNKNOWN: Msg = Msg {
    message_id: "ab-notice-line-words",
};
const OPTION_HIDE: Msg = Msg {
    message_id: "ab-option-line-hide",
};
const OPTION_THIN: Msg = Msg {
    message_id: "ab-option-line-thin",
};
const OPTION_THICK: Msg = Msg {
    message_id: "ab-option-line-thick",
};
const OPTION_DASHED: Msg = Msg {
    message_id: "ab-option-line-dashed",
};
const OPTION_DOTTED: Msg = Msg {
    message_id: "ab-option-line-dotted",
};
const OPTION_RESTORE: Msg = Msg {
    message_id: "ab-option-line-restore",
};
const OPTION_PART: Msg = Msg {
    message_id: "ab-option-line-part",
};
const OPTION_WHOLE: Msg = Msg {
    message_id: "ab-option-line-whole",
};

/// The weights of thin and thick lines, in millimeters.
const THIN: f64 = 0.13;
const THICK: f64 = 0.5;

/// The open drawing.
pub struct Drawn {
    /// The view.
    pub view: ObjectId,
    results: Vec<std::sync::Arc<arc_view::ViewResult>>,
    side: Option<Side>,
    lines: Vec<Line>,
}

impl Drawn {
    /// The drawing of the plan view `view`, or of the section or elevation; `None` while it is
    /// not made, or for a view that is no drawing.
    #[must_use]
    pub fn of(snapshot: &Snapshot, view: ObjectId, in_plan: bool) -> Option<Self> {
        let object = spatial::get(snapshot, view)?;
        let (results, side) = if in_plan {
            let built = crate::plan_state::peek(snapshot, view)?;
            let kept = [&built.floors, &built.geometry].map(std::sync::Arc::clone);
            (kept.to_vec(), None)
        } else {
            let side = Side::of(snapshot, view)?;
            let filter = crate::plan_state::filter(view);
            let cancel = arc_base::Cancel::new();
            let built = plan::build_vertical(snapshot, &object, &filter, &cancel)?;
            (vec![built], Some(side))
        };
        Some(Self {
            view,
            results,
            side,
            lines: linework::of_view(snapshot, &object),
        })
    }

    /// The point of the drawing at the model point `p`.
    #[must_use]
    pub fn at(&self, p: Point3) -> [f64; 2] {
        self.side.map_or([p.x, p.y], |side| side.drawn(p))
    }

    fn path(&self, points: &[[f64; 2]], dashed: bool) -> ProductOverlay {
        let place = |p: &[f64; 2]| {
            self.side
                .map_or(Point3::new(p[0], p[1], 0.0), |side| side.model(*p))
        };
        ProductOverlay::Path {
            points: points.iter().map(place).collect(),
            dashed,
        }
    }
}

fn along(line: &Line) -> Vec<[f64; 2]> {
    std::iter::once(line.from)
        .chain(line.middle)
        .chain([line.to])
        .collect()
}

/// The tool.
#[derive(Debug, Default)]
pub struct LineTool {
    look: Look,
    /// Clicks make lines usual again.
    restore: bool,
    /// Clicks on a picked line say which part of it is meant.
    part: bool,
    /// The line whose part is asked for, and where the part starts once that is said.
    picked: Option<(Hit, Option<[f64; 2]>)>,
}

impl LineTool {
    /// The tool, which hides lines until another look is chosen.
    #[must_use]
    pub fn new() -> Self {
        Self {
            look: Look {
                hidden: true,
                ..Look::default()
            },
            ..Self::default()
        }
    }

    /// Whether the part of a picked line is asked for.
    #[must_use]
    pub fn in_parts(&self) -> bool {
        self.picked.is_some()
    }

    /// Lets go of the picked line.
    pub fn back(&mut self) {
        self.picked = None;
    }

    /// The prompt for the status line.
    #[must_use]
    pub fn prompt(&self) -> Prompt {
        let point = Accept::Point {
            dims: PointDims::Two,
        };
        if let Some((_, from)) = &self.picked {
            let id = if from.is_none() { FROM } else { TO };
            return Prompt::new("line-part", id.message_id, point);
        }
        let option = |word: &str, label: Msg, key: char| {
            KeywordOption::new(word, label.message_id).with_shortcut(key)
        };
        let part = if self.part {
            option("whole", OPTION_WHOLE, 'w')
        } else {
            option("part", OPTION_PART, 'p')
        };
        let words = [
            option("hide", OPTION_HIDE, 'h'),
            option("thin", OPTION_THIN, 'n'),
            option("thick", OPTION_THICK, 'k'),
            option("dashed", OPTION_DASHED, 'd'),
            option("dotted", OPTION_DOTTED, 'o'),
            option("restore", OPTION_RESTORE, 'r'),
            part,
        ];
        let id = if self.restore { RESTORE } else { PICK };
        Prompt::new("line-pick", id.message_id, Accept::keywords(words))
            .or(point)
            .with_arg("look", self.look_word())
    }

    /// The word of the look for the prompt: its option, the weight or the color.
    fn look_word(&self) -> String {
        match &self.look {
            Look { hidden: true, .. } => "hide".to_owned(),
            Look { line: Some(l), .. } => l.clone(),
            Look { color: Some(c), .. } => c.clone(),
            Look {
                weight: Some(w), ..
            } if *w == THIN => "thin".to_owned(),
            Look {
                weight: Some(w), ..
            } if *w == THICK => "thick".to_owned(),
            Look {
                weight: Some(w), ..
            } => format!("{w} mm"),
            Look { .. } => String::new(),
        }
    }

    /// A word of the strip, a weight or a color.
    pub fn text(&mut self, text: &str) -> Reply {
        let word = text.trim();
        let line = |t: graphics::LineType| Look {
            line: Some(t.name().to_owned()),
            ..Look::default()
        };
        let weight = |w: f64| Look {
            weight: Some(w),
            ..Look::default()
        };
        self.picked = None;
        let look = match names::fold(word).as_str() {
            "hide" | "h" | "gizle" => Look {
                hidden: true,
                ..Look::default()
            },
            "thin" | "n" | "ince" => weight(THIN),
            "thick" | "k" | "kalin" => weight(THICK),
            "dashed" | "d" | "kesikli" | "kesik" => line(graphics::LineType::Dashed),
            "dotted" | "o" | "noktali" => line(graphics::LineType::Dotted),
            "dash_dot" | "dashdot" => line(graphics::LineType::DashDot),
            "part" | "p" | "parça" | "parca" => {
                self.part = true;
                return Reply::default();
            }
            "whole" | "w" | "tamami" | "tümü" | "tumu" => {
                self.part = false;
                return Reply::default();
            }
            "restore" | "r" | "geri" => {
                self.restore = true;
                return Reply::default();
            }
            "" => return Reply::default(),
            _ if graphics::parse_color(word).is_some() => Look {
                color: Some(word.to_lowercase()),
                ..Look::default()
            },
            other => {
                let number = other.trim_end_matches("mm").trim().replace(',', ".");
                let look = number.parse::<f64>().map(weight).unwrap_or_default();
                if !look.sound() {
                    return Reply::say(UNKNOWN.message_id);
                }
                look
            }
        };
        self.restore = false;
        self.look = look;
        Reply::default()
    }

    /// The kept line of `drawn` nearest to `at`, with the others that lie there too.
    fn kept(drawn: &Drawn, at: [f64; 2], aperture: f64) -> Vec<&Line> {
        let near = |l: &Line| {
            along(l)
                .windows(2)
                .filter_map(|w| Some(linework::distance(*w.first()?, *w.get(1)?, at)))
                .fold(f64::INFINITY, f64::min)
        };
        let nearest = drawn.lines.iter().map(near).fold(f64::INFINITY, f64::min);
        drawn
            .lines
            .iter()
            .filter(|l| nearest <= aperture && near(l) <= nearest + 1.0e-3)
            .collect()
    }

    /// What a click at `at` would take.
    #[must_use]
    pub fn hover(
        &self,
        drawn: Option<&Drawn>,
        at: [f64; 2],
        aperture: f64,
        shown: &dyn Fn(ObjectId) -> bool,
    ) -> Vec<ProductOverlay> {
        let Some(drawn) = drawn else {
            return Vec::new();
        };
        if self.restore {
            let under = Self::kept(drawn, at, aperture);
            return drawn
                .lines
                .iter()
                .map(|l| {
                    let hit = under.iter().any(|u| *u == l);
                    let color = if hit {
                        OverlayColor::Selection
                    } else {
                        OverlayColor::Warning
                    };
                    drawn.path(&along(l), !hit).colored(color)
                })
                .collect();
        }
        if let Some((hit, from)) = &self.picked {
            let mut out = vec![drawn.path(&hit.path, true)];
            if let Some(from) = from
                && let Some(line) = hit.lines(Some([*from, at]), &self.look).first()
            {
                out.push(drawn.path(&along(line), false));
            }
            return out;
        }
        Self::pick(drawn, at, aperture, shown)
            .map(|hit| drawn.path(&hit.path, false))
            .into_iter()
            .collect()
    }

    fn pick(
        drawn: &Drawn,
        at: [f64; 2],
        aperture: f64,
        shown: &dyn Fn(ObjectId) -> bool,
    ) -> Option<Hit> {
        let results: Vec<_> = drawn.results.iter().map(AsRef::as_ref).collect();
        linework::pick(&results, at, aperture, shown)
    }

    /// A click at `at`.
    pub fn click(
        &mut self,
        drawn: Option<&Drawn>,
        at: [f64; 2],
        aperture: f64,
        shown: &dyn Fn(ObjectId) -> bool,
    ) -> Reply {
        let Some(drawn) = drawn else {
            return Reply::say(NO_DRAWING.message_id);
        };
        if self.restore {
            let under = Self::kept(drawn, at, aperture);
            if under.is_empty() {
                return Reply::say(NOTHING_THERE.message_id);
            }
            return Reply::run(invocation(drawn.view, under.into_iter(), &Look::default()));
        }
        if let Some((hit, from)) = &mut self.picked {
            let Some(start) = *from else {
                *from = Some(at);
                return Reply::default();
            };
            let lines = hit.lines(Some([start, at]), &self.look);
            self.picked = None;
            if !lines.iter().all(Line::sound) {
                return Reply::say(NOTHING_THERE.message_id);
            }
            return Reply::run(invocation(drawn.view, lines.iter(), &self.look));
        }
        let Some(hit) = Self::pick(drawn, at, aperture, shown) else {
            return Reply::say(NOTHING_THERE.message_id);
        };
        if self.part && hit.middle.is_none() {
            self.picked = Some((hit, None));
            return Reply::default();
        }
        let lines = hit.lines(None, &self.look);
        Reply::run(invocation(drawn.view, lines.iter(), &self.look))
    }
}

/// The command that gives `lines` of `view` the look `look`.
fn invocation<'a>(
    view: ObjectId,
    lines: impl Iterator<Item = &'a Line>,
    look: &Look,
) -> Invocation {
    let lines: Vec<_> = lines
        .take(linework::MAX_LINES)
        .map(|l| {
            json!({
                "element": l.element.to_string(),
                "from": l.from,
                "to": l.to,
                "middle": l.middle,
            })
        })
        .collect();
    Invocation::new(
        SET_LINES,
        json!({
            "view": view.to_string(),
            "lines": lines,
            "hidden": look.hidden,
            "color": look.color,
            "weight": look.weight,
            "line_type": look.line,
        }),
    )
}
