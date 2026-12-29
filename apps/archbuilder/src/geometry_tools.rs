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
//!   Its option to clear takes the material of the region on top of the side a click names.
//! - **Lines** draws single lines of a drawing another way ([`crate::line_tool`]).
//!
//! The tools take only what the open view shows ([`Scene`]): in a plan view the elements its
//! drawing has under the pointer and the corners of its storey, in a model view what is not
//! hidden. A pair the command would refuse is drawn in the warning color with the reason, and a
//! click on it changes nothing. What was picked is looked at again when the document or the view
//! changes, so nothing is applied that is no longer shown.
//!
//! The controller calls [`GeometryTools`] with model points and typed text and runs the
//! invocations it returns; nothing here opens a window or a dialog.

use arc_base::math::Point3;
use arc_base::{Error, ObjectId};
use arc_command::Invocation;
use arc_command::prompt::{Accept, KeywordOption, PointDims, Prompt};
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_commands::bodies::{
    BODY_CUT_COMMAND, BODY_JOIN_COMMAND, BODY_REMOVE_CUT, BODY_SEPARATE, BODY_SWAP_PRIORITY,
    gives_way_in_join, refusal,
};
use archbuilder_commands::corner::WALL_CORNER;
use archbuilder_commands::face::{FACE_CLEAR, FACE_PAINT};
use archbuilder_commands::linework::SET_LINES;
use archbuilder_model::corner::Kind;
use archbuilder_model::types::{STOREY, WALL};
use archbuilder_model::wall::Wall;
use archbuilder_model::{bodies, face_region, names, pick, spatial};
use serde_json::json;

use crate::corner_tool::CornerTool;
use crate::line_tool::{Drawn, LineTool};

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
const NOTICE_FACE_NOTHING_PAINTED: Msg = Msg {
    message_id: "ab-notice-face-nothing-painted",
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
const OPTION_FACE_CLEAR: Msg = Msg {
    message_id: "ab-option-face-clear",
};
const OPTION_FACE_PAINT: Msg = Msg {
    message_id: "ab-option-face-paint",
};
const PROMPT_BODY_CUTTER: Msg = Msg {
    message_id: "ab-prompt-body-cutter",
};
const PROMPT_BODY_FIRST: Msg = Msg {
    message_id: "ab-prompt-body-first",
};
const PROMPT_BODY_OTHER: Msg = Msg {
    message_id: "ab-prompt-body-other",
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
const PROMPT_CORNER_APART: Msg = Msg {
    message_id: "ab-prompt-corner-step-apart",
};
const PROMPT_CORNER_BUTT: Msg = Msg {
    message_id: "ab-prompt-corner-step-butt",
};
const PROMPT_CORNER_JOINED: Msg = Msg {
    message_id: "ab-prompt-corner-step-joined",
};
const PROMPT_CORNER_MITER: Msg = Msg {
    message_id: "ab-prompt-corner-step-miter",
};
const PROMPT_CORNER_SQUARE: Msg = Msg {
    message_id: "ab-prompt-corner-step-square",
};
const PROMPT_CORNER_FIRST: Msg = Msg {
    message_id: "ab-prompt-corner-step-first",
};
const PROMPT_CORNER_LAST: Msg = Msg {
    message_id: "ab-prompt-corner-step-last",
};
const PROMPT_CORNER_WITHOUT: Msg = Msg {
    message_id: "ab-prompt-corner-step-without",
};
const PROMPT_FACE_CLEAR: Msg = Msg {
    message_id: "ab-prompt-face-clear",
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

/// How long after a right click the context menu stays closed: the click was a step back.
const MENU_CLOSED: std::time::Duration = std::time::Duration::from_millis(600);

/// What the open view shows: the tools take nothing else.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    /// The open view, so that a change of view is noticed; `None` for the model view.
    pub view: Option<ObjectId>,
    /// The storey the corner tool works on alone: that of an open plan view, or of the element
    /// the view ray meets. `None` where neither says one.
    pub storey: Option<ObjectId>,
    /// In a plan view, the elements its drawing has under the pointer, in picking order; in a
    /// 3D view, the one the view ray meets. `None` where the model says what is under the point.
    pub under: Option<&'a [ObjectId]>,
    /// Whether the view shows the element: a hidden one is never taken.
    pub shown: &'a dyn Fn(ObjectId) -> bool,
}

fn all(_: ObjectId) -> bool {
    true
}

impl Scene<'static> {
    /// A model view that shows everything.
    #[must_use]
    pub fn whole() -> Self {
        Self {
            view: None,
            storey: None,
            under: None,
            shown: &all,
        }
    }
}

impl Scene<'_> {
    /// The elements under `at` that the view shows, in picking order.
    fn stack(&self, snapshot: &Snapshot, at: [f64; 2], aperture: f64) -> Vec<ObjectId> {
        // Rooms are no bodies: none are handed to the pick, so a hover derives no room.
        let mut found = self.under.map_or_else(
            || pick::stack(snapshot, &[], at, aperture, None),
            <[ObjectId]>::to_vec,
        );
        found.retain(|id| (self.shown)(*id));
        found
    }
}

/// What a click, a typed line or a key leaves for the controller to do.
#[derive(Debug, Default)]
pub struct Reply {
    /// The command to run: one undo step.
    pub run: Option<Invocation>,
    /// A notice to say, by message identifier.
    pub notice: Option<&'static str>,
    /// What the command would refuse: said instead of running it.
    pub refused: Option<Error>,
}

impl Reply {
    pub(crate) fn run(invocation: Invocation) -> Self {
        Self {
            run: Some(invocation),
            ..Self::default()
        }
    }

    pub(crate) fn say(notice: &'static str) -> Self {
        Self {
            notice: Some(notice),
            ..Self::default()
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
        /// The next click takes paint away instead of choosing a side to paint.
        clear: bool,
    },
    /// Single lines of a drawing.
    Lines(LineTool),
}

/// The tools of joins, cuts, corners and face regions of one tab.
#[derive(Debug, Default)]
pub struct GeometryTools {
    state: Option<State>,
    overlays: Vec<ProductOverlay>,
    /// The hatches of the overlaps of the revision in `seen`, and which of them the view
    /// showed when `hatch`, their overlays, was made.
    marks: Vec<crate::overlap_view::Hatch>,
    seen: Option<(u64, Vec<bool>)>,
    hatch: Vec<ProductOverlay>,
    /// The plan drawing read last, and the elements it draws.
    drawn: Option<(
        std::sync::Arc<archbuilder_model::plan::Built>,
        std::sync::Arc<std::collections::BTreeSet<ObjectId>>,
    )>,
    /// What the command would refuse for the pair under the pointer, and where the pointer is.
    refused: Option<(Error, [f64; 2])>,
    /// The revision and the view the picked things were looked at in.
    looked: Option<(u64, Option<ObjectId>)>,
    /// When a right click stepped back: the context menu stays closed for a moment.
    stepped: Option<std::time::Instant>,
}

/// The command a typed word or a command identifier starts as a tool here.
#[must_use]
pub fn command_of(word: &str) -> Option<&'static str> {
    // Compared as names are, so that the capital and the dotless letters of any keyboard are
    // the same word: the words below are in that folded form (every i has its dot).
    Some(match names::fold(word).as_str() {
        "join" | "govdebirlestir" | "gövdebirleştir" | BODY_JOIN_COMMAND => BODY_JOIN_COMMAND,
        "unjoin" | "govdeayir" | "gövdeayir" | BODY_SEPARATE => BODY_SEPARATE,
        "swapjoin" | "onceliktakas" | "önceliktakas" | BODY_SWAP_PRIORITY => BODY_SWAP_PRIORITY,
        "cutbody" | "govdekes" | "gövdekes" | BODY_CUT_COMMAND => BODY_CUT_COMMAND,
        "uncut" | "kesmekaldir" | BODY_REMOVE_CUT => BODY_REMOVE_CUT,
        "corner" | "kose" | "köşe" | WALL_CORNER => WALL_CORNER,
        "paintface" | "yuzeyboya" | "yüzeyboya" | FACE_PAINT => FACE_PAINT,
        "linework" | "cizgiduzenle" | "çizgidüzenle" | SET_LINES => SET_LINES,
        _ => return None,
    })
}

/// Whether `word` is one of the words that start a tool here and no command identifier: such a
/// word starts a tool only while nothing else waits for text.
#[must_use]
pub fn is_word(word: &str) -> bool {
    command_of(word).is_some_and(|command| names::fold(word) != command)
}

fn body_at(
    snapshot: &Snapshot,
    at: [f64; 2],
    aperture: f64,
    not: Option<ObjectId>,
    scene: &Scene<'_>,
) -> Option<ObjectId> {
    scene
        .stack(snapshot, at, aperture)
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
fn side_at(snapshot: &Snapshot, at: [f64; 2], aperture: f64, scene: &Scene<'_>) -> Option<Side> {
    let wall = scene
        .stack(snapshot, at, aperture)
        .into_iter()
        .find(|id| spatial::type_of(snapshot, *id).as_deref() == Some(WALL))?;
    let data = spatial::get(snapshot, wall).and_then(|o| Wall::from_values(&o.values))?;
    let (p, along, _) = data.nearest(at);
    let t = data.tangent_at(along);
    let across = t[0] * (at[1] - p[1]) - t[1] * (at[0] - p[0]);
    let (low, high) = data.extent();
    Some(Side {
        wall,
        // Told from the middle of the wall, as the location line may lie on a face; on the
        // middle the exterior side is taken.
        exterior: across >= f64::midpoint(low, high),
    })
}

/// The painted region last made on `side` of which something shows.
fn paint_on_top(snapshot: &Snapshot, side: Side) -> Option<ObjectId> {
    let face = if side.exterior {
        face_region::Face::Exterior
    } else {
        face_region::Face::Interior
    };
    let wall = spatial::get(snapshot, side.wall)?;
    face_region::painted(snapshot, &wall)
        .into_iter()
        .rev()
        .find(|p| p.face == face && !p.material.is_empty() && p.area != Some(0.0))
        .map(|p| p.region)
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
        self.refused = None;
        self.looked = None;
    }

    /// What the command would refuse for the pair under the pointer, and where the pointer is:
    /// the reason the controller writes there ([`Self::say_at`]).
    #[must_use]
    pub fn refused(&self) -> Option<(&Error, [f64; 2])> {
        self.refused.as_ref().map(|(error, at)| (error, *at))
    }

    /// Writes `text` at `at` in the warning color: the one line of a refusal at the pointer.
    pub fn say_at(&mut self, at: [f64; 2], text: String) {
        self.overlays.push(
            ProductOverlay::Label {
                at: Point3::new(at[0], at[1], 0.0),
                text,
            }
            .colored(OverlayColor::Warning),
        );
    }

    /// A right click while a tool runs: one step back, as Escape, and no menu. False when no
    /// tool runs.
    pub fn right_click(&mut self) -> bool {
        if !self.running() {
            return false;
        }
        self.escape();
        self.stepped = Some(std::time::Instant::now());
        true
    }

    /// Whether the context menu stays closed: a tool runs, or a right click just stepped back.
    #[must_use]
    pub fn keeps_menu_closed(&self) -> bool {
        self.running() || self.stepped.is_some_and(|at| at.elapsed() < MENU_CLOSED)
    }

    /// Looks at what was picked again when the document or the open view is another than at
    /// the last look: after an undo, a command or a change of view the tool never holds what is
    /// no longer there or no longer shown. A picked corner is picked again where it was (its
    /// arrangements may be others now); a body or a side that is gone, and anything picked in
    /// another view, is dropped, and the tool asks for it again.
    pub fn watch(&mut self, snapshot: &Snapshot, scene: &Scene<'_>) {
        let now = (snapshot.revision(), scene.view);
        if self.looked == Some(now) || self.state.is_none() {
            self.looked = Some(now);
            return;
        }
        let other_view = self.looked.is_some_and(|(_, view)| view != scene.view);
        self.looked = Some(now);
        let there =
            |id: ObjectId| !other_view && spatial::get(snapshot, id).is_some() && (scene.shown)(id);
        match self.state.as_mut() {
            Some(State::Pair { first, name, .. }) if first.is_some_and(|id| !there(id)) => {
                *first = None;
                name.clear();
            }
            Some(State::Lines(tool)) if other_view => tool.back(),
            Some(State::Corner(tool)) => {
                // Picked again where it was; no corner there any more ends the pick.
                let kept = !other_view && tool.again(snapshot, scene.shown);
                if !kept {
                    tool.cancel();
                }
            }
            Some(State::Face { side, height, .. }) if side.is_some_and(|s| !there(s.wall)) => {
                *side = None;
                *height = None;
            }
            _ => {}
        }
        self.refused = None;
        self.overlays.clear();
        self.corner_overlays();
    }

    /// What the tool draws: the body, corner or side the next click takes.
    #[must_use]
    pub fn overlays(&self) -> &[ProductOverlay] {
        &self.overlays
    }

    /// Sees the document as it is now, in a view that shows the elements `shows` says: the
    /// hatches are made again when the revision is another, and their overlays when the view
    /// shows other pairs than before. Costs one question for each body of an overlap otherwise.
    pub fn see(&mut self, snapshot: &Snapshot, shows: &dyn Fn(ObjectId) -> bool) {
        let revision = snapshot.revision();
        let fresh = self.seen.as_ref().is_none_or(|(seen, _)| *seen != revision);
        if fresh {
            self.marks = crate::overlap_view::hatches(snapshot);
        }
        let mask: Vec<bool> = self
            .marks
            .iter()
            .map(|h| h.bodies.iter().all(|id| shows(*id)))
            .collect();
        if fresh || self.seen.as_ref().is_none_or(|(_, seen)| *seen != mask) {
            let keep = |id: ObjectId| {
                self.marks
                    .iter()
                    .zip(&mask)
                    .any(|(h, on)| *on && h.bodies.contains(&id))
            };
            self.hatch = crate::overlap_view::shown(&self.marks, &keep);
            self.seen = Some((revision, mask));
        }
    }

    /// The elements the plan drawing `built` draws, read once for a drawing; none while the
    /// drawing is not built.
    pub fn drawn(
        &mut self,
        built: Option<&std::sync::Arc<archbuilder_model::plan::Built>>,
    ) -> std::sync::Arc<std::collections::BTreeSet<ObjectId>> {
        let Some(built) = built else {
            return std::sync::Arc::default();
        };
        // The passes of a drawing are kept while what they read is unchanged: the drawing read
        // before is held, so its passes cannot be freed and their places taken by others.
        let same = |a: &archbuilder_model::plan::Built, b: &archbuilder_model::plan::Built| {
            std::sync::Arc::ptr_eq(&a.floors, &b.floors)
                && std::sync::Arc::ptr_eq(&a.geometry, &b.geometry)
                && std::sync::Arc::ptr_eq(&a.notes, &b.notes)
        };
        if let Some((known, set)) = &self.drawn
            && same(known, built)
        {
            return std::sync::Arc::clone(set);
        }
        let set: std::collections::BTreeSet<ObjectId> = built
            .results()
            .iter()
            .flat_map(|r| r.links.iter().map(|l| l.source))
            .collect();
        let set = std::sync::Arc::new(set);
        self.drawn = Some((std::sync::Arc::clone(built), std::sync::Arc::clone(&set)));
        set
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
            SET_LINES => self.state = Some(State::Lines(LineTool::new())),
            FACE_PAINT => {
                self.state = Some(State::Face {
                    side: None,
                    height: None,
                    clear: false,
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
                // Separate and swap priority take no body along with the first one.
                let apart = matches!(*command, BODY_SEPARATE | BODY_SWAP_PRIORITY);
                match (first, cutting) {
                    (None, false) => pick(PROMPT_BODY_FIRST.message_id),
                    (None, true) => pick(PROMPT_BODY_TARGET.message_id),
                    (Some(_), false) if apart => pick(PROMPT_BODY_OTHER.message_id),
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
                // The prompt names the arrangement in turn, and the wall it is about.
                Some(shown) => Prompt::new(
                    "corner-step",
                    match shown.kind {
                        Kind::Joined => PROMPT_CORNER_JOINED,
                        Kind::Miter => PROMPT_CORNER_MITER,
                        Kind::Butt => PROMPT_CORNER_BUTT,
                        Kind::Square => PROMPT_CORNER_SQUARE,
                        Kind::First => PROMPT_CORNER_FIRST,
                        Kind::Last => PROMPT_CORNER_LAST,
                        Kind::Without => PROMPT_CORNER_WITHOUT,
                        Kind::Apart => PROMPT_CORNER_APART,
                    }
                    .message_id,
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
                .with_arg("count", shown.count.to_string())
                .with_arg("wall", tool.wall_name().unwrap_or_default().to_owned()),
            },
            State::Lines(tool) => tool.prompt(),
            State::Face {
                side: None, clear, ..
            } => {
                // The strip offers the other of the two: clear while painting, and back.
                let (id, option) = if *clear {
                    let paint = KeywordOption::new("paint", OPTION_FACE_PAINT.message_id);
                    (PROMPT_FACE_CLEAR, paint.with_shortcut('p'))
                } else {
                    let clear = KeywordOption::new("clear", OPTION_FACE_CLEAR.message_id);
                    (PROMPT_FACE_PICK, clear.with_shortcut('c'))
                };
                Prompt::new("face-pick", id.message_id, Accept::keywords([option])).or(
                    Accept::Pick {
                        types: vec![WALL.to_owned()],
                    },
                )
            }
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

    /// The pointer moved to `at`: shows what a click there would take. A pair the command would
    /// refuse is drawn in the warning color, and [`Self::refused`] has the reason.
    pub fn hover(&mut self, snapshot: &Snapshot, at: [f64; 2], aperture: f64, scene: &Scene<'_>) {
        self.watch(snapshot, scene);
        match &self.state {
            Some(State::Pair { command, first, .. }) => {
                let candidate = body_at(snapshot, at, aperture, *first, scene);
                let pair = first.zip(candidate);
                let refused = pair.and_then(|(a, b)| refusal(snapshot, command, a, b));
                // In a join the body that gives way is dashed, by the rule the command joins
                // with (so also where two bodies are equal); before the first pick, the body
                // under the pointer.
                let loser = pair
                    .filter(|_| *command == BODY_JOIN_COMMAND && refused.is_none())
                    .map(|(a, b)| gives_way_in_join(snapshot, a, b));
                let mut out = Vec::new();
                if let Some(first) = first {
                    out.extend(outline_of(snapshot, *first, loser == Some(*first)));
                }
                if let Some(candidate) = candidate {
                    let dashed = first.is_none() || loser == Some(candidate);
                    out.extend(outline_of(snapshot, candidate, dashed));
                }
                if refused.is_some() {
                    out = out
                        .into_iter()
                        .map(|o| o.colored(OverlayColor::Warning))
                        .collect();
                }
                self.overlays = out;
                self.refused = refused.map(|error| (error, at));
            }
            Some(State::Face { side: None, .. }) => {
                self.overlays = side_at(snapshot, at, aperture, scene)
                    .and_then(|side| side_line(snapshot, side))
                    .into_iter()
                    .collect();
            }
            _ => {}
        }
    }

    /// Whether the tool of single lines runs, which works on the open drawing.
    #[must_use]
    pub fn on_lines(&self) -> bool {
        matches!(self.state, Some(State::Lines(_)))
    }

    /// The pointer of the tool of single lines at `at` of the drawing `drawn`: a click, or a move
    /// that shows what a click would take.
    pub fn line_pointer(
        &mut self,
        drawn: Option<&Drawn>,
        (at, aperture): ([f64; 2], f64),
        shown: &dyn Fn(ObjectId) -> bool,
        click: bool,
    ) -> Reply {
        let Some(State::Lines(tool)) = &mut self.state else {
            return Reply::default();
        };
        let reply = if click {
            tool.click(drawn, at, aperture, shown)
        } else {
            Reply::default()
        };
        self.overlays = if reply.run.is_some() {
            Vec::new()
        } else {
            tool.hover(drawn, at, aperture, shown)
        };
        reply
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

    /// A click at `at`. A pair the command would refuse is not run: the reply has the refusal,
    /// nothing changes and the tool asks for the second body again.
    pub fn click(
        &mut self,
        snapshot: &Snapshot,
        at: [f64; 2],
        aperture: f64,
        scene: &Scene<'_>,
    ) -> Reply {
        self.watch(snapshot, scene);
        match self.state.as_mut() {
            Some(State::Pair {
                command,
                first,
                name,
            }) => {
                let Some(body) = body_at(snapshot, at, aperture, *first, scene) else {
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
                        if let Some(refused) = refusal(snapshot, command, one, body) {
                            return Reply {
                                refused: Some(refused),
                                ..Reply::default()
                            };
                        }
                        let invocation = pair(command, one, body);
                        self.stop();
                        Reply::run(invocation)
                    }
                }
            }
            Some(State::Corner(tool)) => {
                // In a plan view the corners of its storey; in a model view those of every
                // storey, of walls the view shows.
                let storeys = scene.storey.map_or_else(
                    || {
                        spatial::objects(snapshot, STOREY)
                            .iter()
                            .map(|o| o.id)
                            .collect()
                    },
                    |storey| vec![storey],
                );
                let reach = CORNER_REACH * aperture;
                let found = storeys
                    .into_iter()
                    .any(|storey| tool.pick(snapshot, storey, at, reach, scene.shown));
                self.corner_overlays();
                if found {
                    Reply::default()
                } else {
                    Reply::say(NOTICE_CORNER_NOTHING_THERE.message_id)
                }
            }
            Some(State::Face { side, clear, .. }) if side.is_none() => {
                match side_at(snapshot, at, aperture, scene) {
                    Some(found) if *clear => {
                        let Some(region) = paint_on_top(snapshot, found) else {
                            return Reply::say(NOTICE_FACE_NOTHING_PAINTED.message_id);
                        };
                        self.stop();
                        let params = json!({"region": region.to_string()});
                        Reply::run(Invocation::new(FACE_CLEAR, params))
                    }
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
    pub fn text(&mut self, snapshot: &Snapshot, text: &str, scene: &Scene<'_>) -> Reply {
        self.watch(snapshot, scene);
        let word = text.trim();
        match self.state.as_mut() {
            Some(State::Lines(tool)) => tool.text(word),
            Some(State::Corner(tool)) if tool.running() => {
                // The words of the options in the languages of the catalogs, compared as names
                // are (see [`command_of`]).
                match names::fold(word).as_str() {
                    "next" | "n" | "sonraki" => tool.next(),
                    "previous" | "p" | "onceki" | "önceki" => tool.previous(),
                    "" | "apply" | "a" | "uygula" => {
                        let run = tool.apply();
                        self.stop();
                        return Reply {
                            run,
                            ..Reply::default()
                        };
                    }
                    _ => return Reply::say(NOTICE_CORNER_KEYS.message_id),
                }
                self.corner_overlays();
                Reply::default()
            }
            Some(State::Face {
                side: None, clear, ..
            }) => {
                match names::fold(word).as_str() {
                    "clear" | "c" | "temizle" => *clear = true,
                    "paint" | "p" | "boya" => *clear = false,
                    _ => {}
                }
                Reply::default()
            }
            Some(State::Face {
                side: Some(_),
                height,
                ..
            }) if height.is_none() => {
                // Enter takes the whole side; a number is the height of the band in meters, and
                // a text with a unit says its own.
                let parsed = if word.is_empty() {
                    Some(None)
                } else {
                    // With a point or a comma for the decimals, with or without a unit.
                    let units = spatial::unit_settings(snapshot);
                    let length = archbuilder_model::units::UnitKind::Length;
                    units
                        .parse(length, word, '.')
                        .or_else(|| units.parse(length, word, ','))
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
                ..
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
                Reply::run(Invocation::new(FACE_PAINT, params))
            }
            _ => Reply::default(),
        }
    }

    /// Escape: one step back. False when the tool ended with it.
    pub fn escape(&mut self) -> bool {
        match self.state.as_mut() {
            Some(State::Pair { first, .. }) if first.is_some() => *first = None,
            Some(State::Corner(tool)) if tool.running() => tool.cancel(),
            Some(State::Lines(tool)) if tool.in_parts() => tool.back(),
            Some(State::Face { height, .. }) if height.is_some() => *height = None,
            Some(State::Face { side, .. }) if side.is_some() => *side = None,
            Some(State::Face { clear, .. }) if *clear => *clear = false,
            _ => {
                self.stop();
                return false;
            }
        }
        self.overlays.clear();
        self.refused = None;
        true
    }
}

fn pair(command: &str, first: ObjectId, second: ObjectId) -> Invocation {
    Invocation::new(
        command,
        json!({"first": first.to_string(), "second": second.to_string()}),
    )
}
