//! The tools of joins, cuts, corners and face regions in the viewport, without any windowing.
//!
//! One tool runs at a time. Each asks with a prompt for the status line, shows what the next click
//! would take before the click, steps back once per Escape and ends in one invocation, so one
//! undo step:
//!
//! - **Join, separate, swap priority, cut, remove cut** ask for two bodies (walls, columns, beams,
//!   floors, roofs). With exactly two bodies selected the command runs at once. The body under
//!   the pointer is outlined before the click; for a join the body that will give way is dashed.
//! - **Corner** asks for a wall corner, then steps through its arrangements with next and
//!   previous while the one in turn is ghosted, and applies it ([`crate::corner_tool`]).
//! - **Paint face** asks for a side of a wall (the side the pointer is on is marked), a height
//!   and a material, and makes one region: a band from the base to that height, or the whole side.
//!
//! The controller calls [`GeometryTools`] with model points and typed text and runs the
//! invocations it returns; nothing here opens a window or a dialog.

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_command::Invocation;
use arc_command::prompt::{Accept, KeywordOption, PointDims, Prompt};
use arc_doc::Snapshot;
use arc_ui::ProductOverlay;
use archbuilder_commands::bodies::{
    BODY_CUT_COMMAND, BODY_JOIN_COMMAND, BODY_REMOVE_CUT, BODY_SEPARATE, BODY_SWAP_PRIORITY,
};
use archbuilder_commands::corner::WALL_CORNER;
use archbuilder_commands::face::{FACE_PAINT, FACE_REGION_COMMAND};
use archbuilder_model::types::{STOREY, WALL};
use archbuilder_model::wall::Wall;
use archbuilder_model::{bodies, pick, spatial};
use serde_json::json;

use crate::corner_tool::CornerTool;

/// A message of the application, named by identifier.
struct Msg {
    message_id: &'static str,
}

const NOTICE_BODY_NOTHING_THERE: Msg = Msg {
    message_id: "ab-notice-body-nothing-there",
};
const NOTICE_CORNER_KEYS: Msg = Msg {
    message_id: "ab-notice-corner-keys",
};
const NOTICE_CORNER_NOTHING_THERE: Msg = Msg {
    message_id: "ab-notice-corner-nothing-there",
};
const NOTICE_FACE_HEIGHT: Msg = Msg {
    message_id: "ab-notice-face-height",
};
const NOTICE_FACE_MATERIAL: Msg = Msg {
    message_id: "ab-notice-face-material",
};
const NOTICE_FACE_NOTHING_THERE: Msg = Msg {
    message_id: "ab-notice-face-nothing-there",
};
const OPTION_CORNER_APPLY: Msg = Msg {
    message_id: "ab-option-corner-apply",
};
const OPTION_CORNER_NEXT: Msg = Msg {
    message_id: "ab-option-corner-next",
};
const OPTION_CORNER_PREVIOUS: Msg = Msg {
    message_id: "ab-option-corner-previous",
};
const PROMPT_BODY_CUTTER: Msg = Msg {
    message_id: "ab-prompt-body-cutter",
};
const PROMPT_BODY_FIRST: Msg = Msg {
    message_id: "ab-prompt-body-first",
};
const PROMPT_BODY_SECOND: Msg = Msg {
    message_id: "ab-prompt-body-second",
};
const PROMPT_BODY_TARGET: Msg = Msg {
    message_id: "ab-prompt-body-target",
};
const PROMPT_CORNER_PICK: Msg = Msg {
    message_id: "ab-prompt-corner-pick",
};
const PROMPT_CORNER_STEP: Msg = Msg {
    message_id: "ab-prompt-corner-step",
};
const PROMPT_FACE_HEIGHT: Msg = Msg {
    message_id: "ab-prompt-face-height",
};
const PROMPT_FACE_MATERIAL: Msg = Msg {
    message_id: "ab-prompt-face-material",
};
const PROMPT_FACE_PICK: Msg = Msg {
    message_id: "ab-prompt-face-pick",
};

/// The reach of a corner, in pick apertures: wall ends are found within 10 pixels, twice the
/// reach of a body.
const CORNER_REACH: f64 = 2.0;

/// How far a band reaches past the face, in meters, so that it follows a wall that grows.
const BEYOND: f64 = 10_000.0;

/// What a click, a typed line or a key leaves for the controller to do.
#[derive(Debug, Default)]
pub struct Reply {
    /// The command to run: one undo step.
    pub run: Option<Invocation>,
    /// A notice to say, by message identifier.
    pub notice: Option<&'static str>,
}

impl Reply {
    fn run(invocation: Invocation) -> Self {
        Self {
            run: Some(invocation),
            notice: None,
        }
    }

    fn say(notice: &'static str) -> Self {
        Self {
            run: None,
            notice: Some(notice),
        }
    }
}

/// The side of a wall the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Side {
    wall: ObjectId,
    exterior: bool,
}

#[derive(Debug)]
enum State {
    /// Two bodies for a join or cut command; `first` once it is picked.
    Pair {
        command: &'static str,
        first: Option<ObjectId>,
        /// The name of the first body, for the prompt.
        name: String,
    },
    /// The corner tool.
    Corner(CornerTool),
    /// A side of a wall, then the height of the band, then the material.
    Face {
        side: Option<Side>,
        /// The height once it is given: `None` inside for the whole side.
        height: Option<Option<f64>>,
    },
}

/// The tools of joins, cuts, corners and face regions of one tab.
#[derive(Debug, Default)]
pub struct GeometryTools {
    state: Option<State>,
    overlays: Vec<ProductOverlay>,
    /// The hatch of the overlaps of the revision in `seen`.
    hatch: Vec<ProductOverlay>,
    seen: Option<u64>,
}

/// The command a typed word or a command identifier starts as a tool here.
#[must_use]
pub fn command_of(word: &str) -> Option<&'static str> {
    Some(match word.trim().to_lowercase().as_str() {
        "join" | "govdebirlestir" | "gövdebirleştir" | BODY_JOIN_COMMAND => BODY_JOIN_COMMAND,
        "unjoin" | "govdeayir" | "gövdeayır" | BODY_SEPARATE => BODY_SEPARATE,
        "swapjoin" | "onceliktakas" | "önceliktakas" | BODY_SWAP_PRIORITY => BODY_SWAP_PRIORITY,
        "cutbody" | "govdekes" | "gövdekes" | BODY_CUT_COMMAND => BODY_CUT_COMMAND,
        "uncut" | "kesmekaldir" | "kesmekaldır" | BODY_REMOVE_CUT => BODY_REMOVE_CUT,
        "corner" | "kose" | "köşe" | WALL_CORNER => WALL_CORNER,
        "paintface" | "yuzeyboya" | "yüzeyboya" | FACE_PAINT => FACE_PAINT,
        _ => return None,
    })
}

fn body_at(
    snapshot: &Snapshot,
    at: [f64; 2],
    aperture: f64,
    not: Option<ObjectId>,
) -> Option<ObjectId> {
    // Rooms are no bodies: none are handed to the pick, so a hover derives no room.
    pick::stack(snapshot, &[], at, aperture, None)
        .into_iter()
        .find(|id| Some(*id) != not && bodies::is_body(snapshot, *id))
}

fn outline_of(snapshot: &Snapshot, id: ObjectId, dashed: bool) -> Vec<ProductOverlay> {
    spatial::get(snapshot, id)
        .and_then(|o| bodies::prisms(snapshot, &o))
        .unwrap_or_default()
        .into_iter()
        .map(|prism| closed(&prism.outline, prism.z.0, dashed))
        .collect()
}

fn closed(points: &[[f64; 2]], z: f64, dashed: bool) -> ProductOverlay {
    let mut ring: Vec<Point3> = points.iter().map(|p| Point3::new(p[0], p[1], z)).collect();
    ring.extend(ring.first().copied());
    ProductOverlay::Path {
        points: ring,
        dashed,
    }
}

/// The side of the wall under the pointer: the exterior side is on the left of its direction.
fn side_at(snapshot: &Snapshot, at: [f64; 2], aperture: f64) -> Option<Side> {
    let wall = pick::stack(snapshot, &[], at, aperture, None)
        .into_iter()
        .find(|id| spatial::type_of(snapshot, *id).as_deref() == Some(WALL))?;
    let data = spatial::get(snapshot, wall).and_then(|o| Wall::from_values(&o.values))?;
    let (p, along, _) = data.nearest(at);
    let t = data.tangent_at(along);
    let across = t[0] * (at[1] - p[1]) - t[1] * (at[0] - p[0]);
    // On the baseline of a wall by its center the exterior side is taken.
    Some(Side {
        wall,
        exterior: across >= 0.0,
    })
}

/// The line of a side of a wall in plan.
fn side_line(snapshot: &Snapshot, side: Side) -> Option<ProductOverlay> {
    let data = spatial::get(snapshot, side.wall).and_then(|o| Wall::from_values(&o.values))?;
    let (low, high) = data.extent();
    let offset = if side.exterior { high } else { low };
    let marks = data.facet_marks();
    let points = marks
        .iter()
        .map(|s| {
            let (p, t) = (data.point_at(*s), data.tangent_at(*s));
            Point3::new(p[0] - t[1] * offset, p[1] + t[0] * offset, 0.0)
        })
        .collect();
    Some(ProductOverlay::Path {
        points,
        dashed: false,
    })
}

impl GeometryTools {
    /// Idle tools.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// True while a tool runs.
    #[must_use]
    pub fn running(&self) -> bool {
        self.state.is_some()
    }

    /// Ends the tool that runs; nothing changes.
    pub fn stop(&mut self) {
        self.state = None;
        self.overlays.clear();
    }

    /// What the tool draws: the body, corner or side the next click takes.
    #[must_use]
    pub fn overlays(&self) -> &[ProductOverlay] {
        &self.overlays
    }

    /// Looks at the document as it is now: the hatch of its overlaps is made again when its
    /// revision is another than the one seen last, and costs nothing otherwise.
    pub fn watch(&mut self, snapshot: &Snapshot) {
        let revision = snapshot.revision();
        if self.seen != Some(revision) {
            self.seen = Some(revision);
            self.hatch = crate::overlap_view::hatch(snapshot);
        }
    }

    /// The hatch of the bodies that share space without being joined: on screen, whether a
    /// tool runs or not, and never on paper.
    #[must_use]
    pub fn hatch(&self) -> &[ProductOverlay] {
        &self.hatch
    }

    /// Starts the tool of `command` (see [`command_of`]). A join or cut command with exactly two
    /// bodies selected runs at once on them, in the order they were selected; with one body
    /// selected it is the first and the tool asks for the second.
    pub fn start(
        &mut self,
        command: &'static str,
        snapshot: &Snapshot,
        selection: &[ObjectId],
    ) -> Reply {
        self.stop();
        match command {
            WALL_CORNER => self.state = Some(State::Corner(CornerTool::new())),
            FACE_PAINT => {
                self.state = Some(State::Face {
                    side: None,
                    height: None,
                });
            }
            _ => {
                let picked: Vec<ObjectId> = selection
                    .iter()
                    .copied()
                    .filter(|id| bodies::is_body(snapshot, *id))
                    .collect();
                if let ([first, second], 2) = (picked.as_slice(), selection.len()) {
                    return Reply::run(pair(command, *first, *second));
                }
                let first = picked.first().copied().filter(|_| picked.len() == 1);
                self.state = Some(State::Pair {
                    command,
                    first,
                    name: first.map_or_else(String::new, |id| bodies::name_of(snapshot, id)),
                });
                if let Some(id) = first {
                    self.overlays = outline_of(snapshot, id, false);
                }
            }
        }
        Reply::default()
    }

    /// The prompt for the status line.
    #[must_use]
    pub fn prompt(&self) -> Option<Prompt> {
        let pick = |id: &str| {
            Prompt::new(
                "geometry-pick",
                id,
                Accept::Pick {
                    types: bodies::KINDS.iter().map(|k| (*k).to_owned()).collect(),
                },
            )
        };
        Some(match self.state.as_ref()? {
            State::Pair {
                command,
                first,
                name,
            } => {
                let cutting = matches!(*command, BODY_CUT_COMMAND | BODY_REMOVE_CUT);
                match (first, cutting) {
                    (None, false) => pick(PROMPT_BODY_FIRST.message_id),
                    (None, true) => pick(PROMPT_BODY_TARGET.message_id),
                    (Some(_), false) => {
                        pick(PROMPT_BODY_SECOND.message_id).with_arg("name", name.clone())
                    }
                    (Some(_), true) => {
                        pick(PROMPT_BODY_CUTTER.message_id).with_arg("name", name.clone())
                    }
                }
            }
            State::Corner(tool) => match tool.shown() {
                None => Prompt::new(
                    "corner-pick",
                    PROMPT_CORNER_PICK.message_id,
                    Accept::Point {
                        dims: PointDims::Two,
                    },
                ),
                Some(shown) => Prompt::new(
                    "corner-step",
                    PROMPT_CORNER_STEP.message_id,
                    Accept::keywords([
                        KeywordOption::new("next", OPTION_CORNER_NEXT.message_id)
                            .with_shortcut('n'),
                        KeywordOption::new("previous", OPTION_CORNER_PREVIOUS.message_id)
                            .with_shortcut('p'),
                        KeywordOption::new("apply", OPTION_CORNER_APPLY.message_id)
                            .with_shortcut('a'),
                    ]),
                )
                .or(Accept::Point {
                    dims: PointDims::Two,
                })
                .with_arg("index", (shown.index + 1).to_string())
                .with_arg("count", shown.count.to_string()),
            },
            State::Face { side: None, .. } => Prompt::new(
                "face-pick",
                PROMPT_FACE_PICK.message_id,
                Accept::Pick {
                    types: vec![WALL.to_owned()],
                },
            ),
            State::Face { height: None, .. } => Prompt::new(
                "face-height",
                PROMPT_FACE_HEIGHT.message_id,
                Accept::Distance {
                    min: Some(0.0),
                    max: Some(BEYOND),
                },
            ),
            State::Face { .. } => Prompt::new(
                "face-material",
                PROMPT_FACE_MATERIAL.message_id,
                Accept::Text {
                    min_chars: 1,
                    max_chars: Some(200),
                },
            ),
        })
    }

    /// The pointer moved to `at`: shows what a click there would take.
    pub fn hover(&mut self, snapshot: &Snapshot, at: [f64; 2], aperture: f64) {
        match &self.state {
            Some(State::Pair { command, first, .. }) => {
                let candidate = body_at(snapshot, at, aperture, *first);
                let mut out = Vec::new();
                // In a join the body that gives way is dashed; else the body under the pointer.
                let gives_way = |own: ObjectId, other: Option<ObjectId>| -> bool {
                    let get = |id| spatial::get(snapshot, id);
                    *command == BODY_JOIN_COMMAND
                        && other
                            .and_then(|o| get(own).zip(get(o)))
                            .and_then(|(a, b)| bodies::table(snapshot, &a, &b))
                            == Some(false)
                };
                if let Some(first) = first {
                    out.extend(outline_of(snapshot, *first, gives_way(*first, candidate)));
                }
                if let Some(candidate) = candidate {
                    let dashed = first.is_none() || gives_way(candidate, *first);
                    out.extend(outline_of(snapshot, candidate, dashed));
                }
                self.overlays = out;
            }
            Some(State::Face { side: None, .. }) => {
                self.overlays = side_at(snapshot, at, aperture)
                    .and_then(|side| side_line(snapshot, side))
                    .into_iter()
                    .collect();
            }
            _ => {}
        }
    }

    fn corner_overlays(&mut self) {
        let Some(State::Corner(tool)) = &self.state else {
            return;
        };
        let mut out = Vec::new();
        if let (Some((_, ghost)), Some(shown), Some(at)) = (tool.ghost(), tool.shown(), tool.at()) {
            for facets in ghost {
                out.extend(facets.iter().map(|f| closed(f, 0.0, !shown.present)));
            }
            out.push(ProductOverlay::Label {
                at: Point3::new(at[0], at[1], 0.0),
                text: format!("{}/{}", shown.index + 1, shown.count),
            });
        }
        self.overlays = out;
    }

    /// A click at `at`.
    pub fn click(&mut self, snapshot: &Snapshot, at: [f64; 2], aperture: f64) -> Reply {
        match self.state.as_mut() {
            Some(State::Pair {
                command,
                first,
                name,
            }) => {
                let Some(body) = body_at(snapshot, at, aperture, *first) else {
                    return Reply::say(NOTICE_BODY_NOTHING_THERE.message_id);
                };
                match *first {
                    None => {
                        *first = Some(body);
                        *name = bodies::name_of(snapshot, body);
                        self.overlays = outline_of(snapshot, body, false);
                        Reply::default()
                    }
                    Some(one) => {
                        let invocation = pair(command, one, body);
                        self.stop();
                        Reply::run(invocation)
                    }
                }
            }
            Some(State::Corner(tool)) => {
                let found = spatial::objects(snapshot, STOREY)
                    .iter()
                    .any(|storey| tool.pick(snapshot, storey.id, at, CORNER_REACH * aperture));
                self.corner_overlays();
                if found {
                    Reply::default()
                } else {
                    Reply::say(NOTICE_CORNER_NOTHING_THERE.message_id)
                }
            }
            Some(State::Face { side, .. }) if side.is_none() => {
                match side_at(snapshot, at, aperture) {
                    Some(found) => {
                        *side = Some(found);
                        self.overlays = side_line(snapshot, found).into_iter().collect();
                        Reply::default()
                    }
                    None => Reply::say(NOTICE_FACE_NOTHING_THERE.message_id),
                }
            }
            _ => Reply::default(),
        }
    }

    /// A line the user typed, or a keyword option that was chosen; an empty line is Enter.
    pub fn text(&mut self, snapshot: &Snapshot, text: &str) -> Reply {
        let word = text.trim();
        match self.state.as_mut() {
            Some(State::Corner(tool)) if tool.running() => {
                match word.to_lowercase().as_str() {
                    "next" | "n" => tool.next(),
                    "previous" | "p" => tool.previous(),
                    "" | "apply" | "a" => {
                        let run = tool.apply();
                        self.stop();
                        return Reply { run, notice: None };
                    }
                    _ => return Reply::say(NOTICE_CORNER_KEYS.message_id),
                }
                self.corner_overlays();
                Reply::default()
            }
            Some(State::Face {
                side: Some(_),
                height,
            }) if height.is_none() => {
                // Enter takes the whole side; a number is the height of the band in meters, and
                // a text with a unit says its own.
                let parsed = if word.is_empty() {
                    Some(None)
                } else {
                    spatial::unit_settings(snapshot)
                        .parse(archbuilder_model::units::UnitKind::Length, word, '.')
                        .or_else(|| word.replace(',', ".").parse::<f64>().ok())
                        .filter(|h| h.is_finite() && *h > 0.0 && *h < BEYOND)
                        .map(Some)
                };
                match parsed {
                    Some(given) => {
                        *height = Some(given);
                        Reply::default()
                    }
                    None => Reply::say(NOTICE_FACE_HEIGHT.message_id),
                }
            }
            Some(State::Face {
                side: Some(side),
                height: Some(height),
            }) => {
                if word.is_empty() {
                    return Reply::say(NOTICE_FACE_MATERIAL.message_id);
                }
                let mut params = json!({
                    "host": side.wall.to_string(),
                    "face": if side.exterior { "exterior" } else { "interior" },
                    "material": word,
                });
                if let (Some(h), Some(map)) = (*height, params.as_object_mut()) {
                    let band = [
                        [-BEYOND, -BEYOND],
                        [BEYOND, -BEYOND],
                        [BEYOND, h],
                        [-BEYOND, h],
                    ];
                    map.insert("outline".into(), json!(band));
                }
                self.stop();
                Reply::run(Invocation::new(FACE_REGION_COMMAND, params))
            }
            _ => Reply::default(),
        }
    }

    /// Escape: one step back. False when the tool ended with it.
    pub fn escape(&mut self) -> bool {
        match self.state.as_mut() {
            Some(State::Pair { first, .. }) if first.is_some() => *first = None,
            Some(State::Corner(tool)) if tool.running() => tool.cancel(),
            Some(State::Face { height, .. }) if height.is_some() => *height = None,
            Some(State::Face { side, .. }) if side.is_some() => *side = None,
            _ => {
                self.stop();
                return false;
            }
        }
        self.overlays.clear();
        true
    }
}

fn pair(command: &str, first: ObjectId, second: ObjectId) -> Invocation {
    Invocation::new(
        command,
        json!({"first": first.to_string(), "second": second.to_string()}),
    )
}
