//! A drawing under the plans becomes a storey: what [`recognize`] finds in the lines of an underlay
//! becomes calls on the working copy, so the storey is a proposal like any other change.

use std::collections::BTreeMap;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{Registry, Session};
use arc_doc::Snapshot;
use archbuilder_model::recognize::{self, Found, Kind, Meaning, Opening, Wall};
use archbuilder_model::{cleanup, spatial, types};
use serde_json::{Map, Value, json};

use super::offline::say::{Message, say};
use super::work::{Reach, Workspace, session};
use super::{Outcome, codes, findings_of};
use crate::run::{RunOptions, RunReport};
use crate::steps::{Step, reference};

/// What becomes a model, and where.
#[derive(Debug, Clone)]
pub struct Tracing {
    /// The underlay.
    pub underlay: ObjectId,
    /// The storey the elements stand on.
    pub storey: ObjectId,
    /// What layers stand for, where their names do not tell it or tell it wrong.
    pub meanings: BTreeMap<String, Meaning>,
}

/// The narrowest door with two leaves.
const DOUBLE: f64 = 1.25;

/// To whole steps of half a centimeter: lines of a drawing are rarely exact.
fn rounded(v: f64) -> f64 {
    (v * 200.0).round() / 200.0
}

fn wall_name(k: usize) -> String {
    format!("wall{k}")
}

/// The door or window `opening` of `wall`.
fn insert(opening: &Opening, wall: &Wall) -> Step {
    let mut params = Map::new();
    params.insert("wall".into(), reference(wall_name(opening.wall)));
    params.insert("distance".into(), json!(opening.at));
    params.insert("width".into(), json!(rounded(opening.width)));
    let command = match opening.kind {
        Kind::Window => "archbuilder.window.place",
        Kind::Passage => "archbuilder.opening.place",
        Kind::Door => {
            if let Some([hinge, open]) = opening.swing {
                let along = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
                let from = |p: [f64; 2]| [p[0] - wall.start[0], p[1] - wall.start[1]];
                let (h, o) = (from(hinge), from(open));
                let length = along[0].hypot(along[1]);
                let left = along[0] * o[1] - along[1] * o[0] > 0.0;
                let at = (along[0] * h[0] + along[1] * h[1]) / length;
                let double = opening.width >= DOUBLE;
                let operation = if double {
                    "double_swing"
                } else {
                    "single_swing"
                };
                params.insert("operation".into(), json!(operation));
                // The exterior side of a wall is on the left of its line.
                params.insert("flip_facing".into(), json!(!left));
                // Seen from the side it opens to, the left end of the line is its end or its start.
                let toward_end = at > opening.at;
                params.insert("flip_hand".into(), json!(!double && toward_end != left));
            }
            "archbuilder.door.place"
        }
    };
    Step::new(command, Value::Object(params)).optional()
}

/// The calls that make `found` on `storey`; the floor waits for the walls.
fn steps(found: &Found, storey: ObjectId) -> Vec<Step> {
    let storey = json!(storey.to_string());
    let mut out: Vec<Step> = Vec::new();
    for (k, wall) in found.walls.iter().enumerate() {
        let params = json!({
            "start": wall.start,
            "end": wall.end,
            "thickness": rounded(wall.thickness),
            "storey": storey,
        });
        let step = Step::new("archbuilder.wall.create", params);
        out.push(step.bind(wall_name(k), "wall").optional());
    }
    for opening in &found.openings {
        if let Some(wall) = found.walls.get(opening.wall) {
            out.push(insert(opening, wall));
        }
    }
    for column in &found.columns {
        let [w, d] = column.size.map(|v| (v * 100.0).round());
        let params = json!({
            "at": column.at,
            "section": format!("{w}x{d}"),
            "rotation": column.rotation,
            "storey": storey,
        });
        out.push(Step::new("archbuilder.column.create", params).optional());
    }
    for name in &found.names {
        let mut params = json!({"points": [name.at], "name": name.name, "storey": storey});
        if let (Some(number), Some(map)) = (&name.number, params.as_object_mut()) {
            map.insert("number".into(), json!(number));
        }
        out.push(Step::new("archbuilder.room.place", params).optional());
    }
    let rest = Step::new("archbuilder.room.place_all", json!({"storey": storey}));
    out.push(rest.optional());
    out
}

/// How many steps of `command` ran.
fn made(steps: &[Step], report: &RunReport, command: &str) -> usize {
    let all = steps.iter().filter(|s| s.command == command).count();
    let not = report.skipped.iter().filter(|s| s.command == command);
    all - not.count().min(all)
}

/// What was made and what a person should look at.
fn told(turkish: bool, found: &Found, steps: &[Step], report: &RunReport, rooms: usize) -> String {
    let count = |command: &str| made(steps, report, command).to_string();
    let say = |message: Message, args: &[(&str, &str)]| say(turkish, &message, args);
    let mut lines = vec![say(
        Message {
            message_id: "ab-assist-traced-made",
        },
        &[
            ("walls", &count("archbuilder.wall.create")),
            ("doors", &count("archbuilder.door.place")),
            ("windows", &count("archbuilder.window.place")),
            ("columns", &count("archbuilder.column.create")),
            ("rooms", &rooms.to_string()),
        ],
    )];
    if let Some(layer) = &found.guessed {
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-guessed-layer",
            },
            &[("layer", layer)],
        ));
    } else if found.walls.iter().any(|w| !w.sure) {
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-guessed-walls",
            },
            &[],
        ));
    }
    for (kind, message) in [
        (
            Kind::Window,
            Message {
                message_id: "ab-assist-traced-guessed-windows",
            },
        ),
        (
            Kind::Passage,
            Message {
                message_id: "ab-assist-traced-passages",
            },
        ),
    ] {
        let guessed = found.openings.iter().filter(|o| o.kind == kind && !o.sure);
        let guessed = guessed.count();
        if guessed > 0 {
            lines.push(say(message, &[("count", &guessed.to_string())]));
        }
    }
    // Two names in one room are common, and nothing is lost when every region has its room.
    let refused = report
        .skipped
        .iter()
        .filter(|s| !s.command.starts_with("archbuilder.room."))
        .count();
    if refused > 0 {
        let refused = refused.to_string();
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-refused",
            },
            &[("count", &refused)],
        ));
    }
    let mut unused: Vec<(&String, &usize)> = found.unused.iter().collect();
    unused.sort_by(|a, b| b.1.cmp(a.1));
    if !unused.is_empty() {
        let list: Vec<String> = unused
            .iter()
            .take(12)
            .map(|(layer, n)| format!("{layer} ({n})"))
            .collect();
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-unused",
            },
            &[("list", &list.join(", "))],
        ));
    }
    lines.push(say(
        Message {
            message_id: "ab-assist-traced-heights",
        },
        &[],
    ));
    lines.join("\n\n")
}

/// The storey the lines of an underlay show, as a proposal for the document of `snapshot`.
/// `progress` is told the number of steps done and of all steps.
///
/// # Errors
/// `ab.assist.underlay_has_no_lines` for a picture, `ab.assist.no_walls_found` when no two lines
/// make a wall; `base.cancelled`.
pub fn from_underlay(
    registry: &Registry,
    snapshot: &Snapshot,
    ask: &Tracing,
    language: &str,
    seed: u64,
    cancel: &Cancel,
    progress: Option<&dyn Fn(usize, usize)>,
) -> Result<Outcome> {
    let found = spatial::objects(snapshot, types::UNDERLAY)
        .into_iter()
        .find(|o| o.id == ask.underlay)
        .and_then(|o| recognize::of_underlay(&o.values, &ask.meanings))
        .ok_or_else(|| Error::new(codes::UNDERLAY_HAS_NO_LINES))?;
    if found.walls.is_empty() {
        return Err(Error::new(codes::NO_WALLS_FOUND));
    }
    cancel.check()?;
    let mut workspace = Workspace::new(snapshot, seed)?;
    let session = session(language)?;
    let steps = steps(&found, ask.storey);
    let options = RunOptions {
        cancel: cancel.clone(),
        progress,
        ..RunOptions::new(seed, "assist")
    };
    let report = drive(&mut workspace, registry, &session, &steps, &options)?;
    let after = workspace.snapshot();
    let floors: Vec<Step> = cleanup::storey_footprint(&after, ask.storey)
        .into_iter()
        .map(|points| {
            let params = json!({"points": points, "storey": ask.storey.to_string()});
            Step::new("archbuilder.floor.create", params).optional()
        })
        .collect();
    let options = RunOptions {
        cancel: cancel.clone(),
        ..RunOptions::new(seed ^ 1, "assist")
    };
    drive(&mut workspace, registry, &session, &floors, &options)?;
    let rooms = |s: &Snapshot| spatial::objects(s, types::ROOM).len();
    let after = workspace.snapshot();
    let new_rooms = rooms(&after).saturating_sub(rooms(snapshot));
    Ok(Outcome {
        answer: told(language == "tr", &found, &steps, &report, new_rooms),
        proposal: workspace.proposal(language),
        findings: Some(findings_of(&workspace)),
        preview: Some(after),
        ..Outcome::empty()
    })
}

fn drive(
    workspace: &mut Workspace,
    registry: &Registry,
    session: &Session,
    steps: &[Step],
    options: &RunOptions<'_>,
) -> Result<RunReport> {
    let reach = Reach {
        objects: usize::MAX,
        ..Reach::default()
    };
    let document = workspace.document();
    crate::run::drive(registry, &document, steps, options, &mut |invocation| {
        workspace
            .run(registry, session, &reach, invocation)
            .map(|(value, ..)| value)
    })
}
