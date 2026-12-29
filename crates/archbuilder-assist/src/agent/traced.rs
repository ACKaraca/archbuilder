//! A drawing under the plans becomes a storey: what [`recognize`] finds in the lines of an underlay
//! becomes calls on the working copy, so the storey is a proposal like any other change. A drawing
//! with the plans of several storeys becomes all of them, one over the other.

use std::collections::BTreeMap;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{Registry, Session};
use arc_doc::Snapshot;
use archbuilder_model::family::library;
use archbuilder_model::recognize::{self, Found, Kind, Meaning, Opening, Plan, Sheet, Stair, Wall};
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
    /// Whether each plan whose title names a storey becomes that storey. The plan of the ground
    /// floor, or the lowest one, stands on `storey`.
    pub storeys: bool,
}

/// A plan on its storey.
struct Floor {
    storey: ObjectId,
    /// Up to the next level, in meters.
    height: Option<f64>,
    /// The title of the plan.
    title: String,
    /// The storeys above that the plan stands for too.
    same: Vec<ObjectId>,
    found: Found,
}

/// The most storeys between two plans.
const REACH: i32 = 60;
/// How high a storey is when nothing tells it.
const STOREY: f64 = 3.0;
/// The least and the greatest height of a riser.
const RISER: (f64, f64) = (0.13, 0.205);

/// The narrowest door with two leaves.
const DOUBLE: f64 = 1.25;

/// To whole steps of half a centimeter: lines of a drawing are rarely exact.
fn rounded(v: f64) -> f64 {
    (v * 200.0).round() / 200.0
}

fn wall_name(floor: usize, k: usize) -> String {
    format!("wall{floor}_{k}")
}

fn piece_name(family: &str) -> String {
    format!("piece_{family}")
}

/// The door or window `opening` of `wall`.
fn insert(floor: usize, opening: &Opening, wall: &Wall) -> Step {
    let mut params = Map::new();
    params.insert("wall".into(), reference(wall_name(floor, opening.wall)));
    params.insert("distance".into(), json!(opening.at));
    params.insert("width".into(), json!(rounded(opening.width)));
    for (key, value) in [("height", opening.height), ("sill", opening.sill)] {
        if let Some(value) = value {
            params.insert(key.into(), json!(value));
        }
    }
    let command = match opening.kind {
        Kind::Window => "archbuilder.window.place",
        Kind::Passage => "archbuilder.opening.place",
        Kind::Door => {
            if let Some([hinge, open]) = opening.swing {
                // The direction of the wall at the opening, which an arc changes along its way.
                let half = opening.width * 0.5;
                let from = wall.point(opening.at - half);
                let to = wall.point(opening.at + half);
                let along = [to[0] - from[0], to[1] - from[1]];
                let seen = |p: [f64; 2]| [p[0] - from[0], p[1] - from[1]];
                let (h, o) = (seen(hinge), seen(open));
                let left = along[0] * o[1] - along[1] * o[0] > 0.0;
                let at = (along[0] * h[0] + along[1] * h[1]) / along[0].hypot(along[1]);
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
                let toward_end = at > half;
                params.insert("flip_hand".into(), json!(!double && toward_end != left));
            }
            "archbuilder.door.place"
        }
    };
    Step::new(command, Value::Object(params)).optional()
}

/// The calls that make `floor`, the `n`th; its slab waits for the walls.
fn steps(n: usize, floor: &Floor) -> Vec<Step> {
    let (found, storey) = (&floor.found, json!(floor.storey.to_string()));
    let mut out: Vec<Step> = Vec::new();
    for (k, wall) in found.walls.iter().enumerate() {
        let mut params = json!({
            "start": wall.start,
            "end": wall.end,
            "thickness": rounded(wall.thickness),
            "storey": storey,
        });
        if let Some(map) = params.as_object_mut().filter(|_| wall.bulge != 0.0) {
            map.insert("bulge".into(), json!(wall.bulge));
        }
        let step = Step::new("archbuilder.wall.create", params);
        out.push(step.bind(wall_name(n, k), "wall").optional());
    }
    for opening in &found.openings {
        if let Some(wall) = found.walls.get(opening.wall) {
            out.push(insert(n, opening, wall));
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
    for stair in &found.stairs {
        let mut params = json!({
            "storey": storey,
            "runs": stair.runs,
            "width": rounded(stair.width),
            "tread": rounded(stair.tread),
        });
        #[allow(clippy::cast_precision_loss, reason = "a few dozen")]
        let riser = floor.height.map(|h| h / stair.risers.max(1) as f64);
        // A plan that shows only the foot of its stair does not tell how many risers it has.
        if let (Some(riser), Some(map)) = (
            riser.filter(|r| (RISER.0..=RISER.1).contains(r)),
            params.as_object_mut(),
        ) {
            map.insert("max_riser".into(), json!(riser + 1.0e-6));
        }
        out.push(Step::new(STAIR, params).optional());
    }
    for piece in &found.pieces {
        let params = json!({
            "storey": storey,
            "type": reference(piece_name(piece.family)),
            "point": piece.at,
            "rotation": piece.rotation,
        });
        out.push(Step::new(PIECE, params).optional());
    }
    let rest = Step::new("archbuilder.room.place_all", json!({"storey": storey}));
    out.push(rest.optional());
    out
}

const STAIR: &str = "archbuilder.stair.create_sketch";
const PIECE: &str = "archbuilder.component.place";

/// Loads the furniture that `floors` show and keeps the first type of each family.
fn families(floors: &[Floor]) -> Option<Step> {
    let used = |key: &str| {
        let mut pieces = floors.iter().flat_map(|f| &f.found.pieces);
        pieces.any(|p| p.family == key)
    };
    // The result lists the families in the order of the library.
    let keys: Vec<&str> = library::FAMILIES
        .iter()
        .map(|f| f.0)
        .filter(|k| used(k))
        .collect();
    let load = Step::new(
        "archbuilder.family.load_library",
        json!({ "families": keys }),
    );
    let step = keys.iter().enumerate().fold(load, |step, (i, key)| {
        step.bind(piece_name(key), &format!("families/{i}/types/0/id"))
    });
    (!keys.is_empty()).then_some(step)
}

/// The elevations of the storeys from `first` on, `now` in the file and `told` by the plans with
/// the base storey at `base`: what is told, and between and beyond it even heights.
fn elevations(now: &[Option<f64>], told: &[Option<f64>], base: usize) -> Vec<f64> {
    let mut out = vec![now.get(base).copied().flatten().unwrap_or(0.0); now.len()];
    let gap = |k: usize| match (now[k], now[k + 1]) {
        (Some(a), Some(b)) if b - a > 1.0 => b - a,
        _ => STOREY,
    };
    // Up from the base, then down.
    let mut last = base;
    for k in base + 1..now.len() {
        if let Some(v) = told[k].filter(|v| *v - out[last] > 2.0) {
            #[allow(clippy::cast_precision_loss, reason = "at most 120 storeys")]
            let step = (v - out[last]) / (k - last) as f64;
            for j in last + 1..=k {
                out[j] = out[j - 1] + step;
            }
            last = k;
        } else {
            out[k] = out[k - 1] + gap(k - 1);
        }
    }
    for k in (0..base).rev() {
        out[k] = told[k]
            .filter(|v| out[k + 1] - *v > 2.0)
            .unwrap_or_else(|| out[k + 1] - gap(k));
    }
    out
}

/// What names the storey in the title of a plan: what stands before the word plan.
fn storey_name(title: &str) -> Option<String> {
    let words = title.split_whitespace();
    let name: Vec<&str> = words
        .take_while(|w| !w.to_uppercase().starts_with("PLAN"))
        .collect();
    let name = name.join(" ");
    (!name.is_empty() && name.chars().count() <= 60).then_some(name)
}

/// The calls that make the storeys of `plans` stand at their heights, and the storeys there are.
/// `None` in the second for one that is made; the result starts at the lowest.
fn arrange(
    snapshot: &Snapshot,
    storey: ObjectId,
    plans: &[(Plan, Found)],
    base: i32,
) -> (Vec<Step>, usize) {
    let building = spatial::get(snapshot, storey).and_then(|o| o.header.owner);
    let all = building.map_or_else(Vec::new, |b| spatial::storeys(snapshot, b));
    let at = all.iter().position(|s| s.storey.id == storey).unwrap_or(0);
    let floors = plans.iter().flat_map(|(p, _)| [p.floor, p.last]);
    let (low, high) = floors.fold((0, 0), |(a, b), f| (a.min(f - base), b.max(f - base)));
    let count = |v: i32| usize::try_from(v).unwrap_or(0);
    let below = count(-low).saturating_sub(at);
    let above = (at + count(high) + 1).saturating_sub(all.len());
    let mut now: Vec<Option<f64>> = vec![None; below];
    now.extend(all.iter().map(|s| Some(s.elevation())));
    now.extend(vec![None; above]);
    let ground = below + at;
    let index = |floor: i32| ground.checked_add_signed(isize::try_from(floor - base).ok()?);
    let zero = plans
        .iter()
        .find(|(p, _)| p.floor == base)
        .and_then(|(p, _)| p.level);
    let start = all.get(at).map_or(0.0, spatial::StoreyLevel::elevation);
    let mut told = vec![None; now.len()];
    let mut names = vec![None; now.len()];
    for (plan, _) in plans {
        if let Some(k) = index(plan.floor).filter(|k| *k < told.len()) {
            told[k] = plan.level.zip(zero).map(|(l, z)| start + l - z);
            names[k] = storey_name(&plan.title).filter(|_| plan.floor == plan.last);
        }
    }
    // What already stands somewhere stays there.
    let built = |id: ObjectId| !spatial::children(snapshot, types::WALL, id).is_empty();
    for (k, s) in all.iter().enumerate() {
        if built(s.storey.id) {
            told[below + k] = Some(s.elevation());
        }
    }
    let want = elevations(&now, &told, ground);
    let mut moves: Vec<(f64, f64, ObjectId)> = all
        .iter()
        .enumerate()
        .filter(|(_, s)| !built(s.storey.id))
        .map(|(k, s)| (s.elevation(), want[below + k], s.storey.id))
        .filter(|(a, b, _)| (a - b).abs() > 0.0005)
        .collect();
    // The highest goes up first and the lowest down first, so that none passes another.
    let order = |m: &(f64, f64, ObjectId)| if m.1 > m.0 { -m.0 } else { m.0 };
    moves.sort_by(|a, b| order(a).total_cmp(&order(b)));
    let mut out: Vec<Step> = moves
        .into_iter()
        .map(|(_, to, id)| {
            let params = json!({"level": id.to_string(), "elevation": rounded(to)});
            Step::new("archbuilder.level.set_elevation", params)
        })
        .collect();
    let taken: Vec<&str> = all
        .iter()
        .filter_map(|s| types::text(&s.storey.values, 0))
        .collect();
    let new = (0..below).chain(now.len() - above..now.len());
    for k in new {
        let mut params = json!({"elevation": rounded(want[k])});
        if let Some(map) = params.as_object_mut() {
            if let Some(b) = building {
                map.insert("building".into(), json!(b.to_string()));
            }
            if let Some(name) = names[k].take().filter(|n| !taken.contains(&n.as_str())) {
                map.insert("name".into(), json!(name));
            }
        }
        out.push(Step::new("archbuilder.storey.add", params));
    }
    (out, ground)
}

/// Gives each stair to the storey it leaves: a plan shows the stair that goes up from its storey
/// only to where it is cut, and the one that comes up to it as a whole.
fn share_stairs(floors: &mut [Floor]) {
    let near = |a: &Stair, b: &Stair| {
        let middle = |s: &Stair| {
            let points = s.runs.iter().flatten();
            #[allow(clippy::cast_precision_loss, reason = "a few flights")]
            let n = (s.runs.len() * 2).max(1) as f64;
            points.fold([0.0; 2], |m: [f64; 2], p| {
                [m[0] + p[0] / n, m[1] + p[1] / n]
            })
        };
        let (p, q) = (middle(a), middle(b));
        (p[0] - q[0]).hypot(p[1] - q[1]) < a.width.max(b.width) * 2.0
    };
    for k in 1..floors.len() {
        let (lower, upper) = floors.split_at_mut(k);
        let (Some(lower), Some(upper)) = (lower.last_mut(), upper.first_mut()) else {
            continue;
        };
        for stair in &upper.found.stairs {
            match lower.found.stairs.iter_mut().find(|s| near(s, stair)) {
                Some(own) if stair.risers > own.risers => own.clone_from(stair),
                _ => {}
            }
        }
    }
    // Nothing goes up from the highest plan; a stair only it shows comes from below.
    if let [.., lower, top] = floors
        && top.same.is_empty()
    {
        for stair in top.found.stairs.drain(..) {
            if !lower.found.stairs.iter().any(|s| near(s, &stair)) {
                lower.found.stairs.push(stair);
            }
        }
    }
}

/// How many steps of `command` ran.
fn made(steps: &[Step], report: &RunReport, command: &str) -> usize {
    let all = steps.iter().filter(|s| s.command == command).count();
    let not = report.skipped.iter().filter(|s| s.command == command);
    all - not.count().min(all)
}

/// What was made and what a person should look at.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn told(
    turkish: bool,
    floors: &[Floor],
    steps: &[Step],
    report: &RunReport,
    rooms: usize,
) -> String {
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
    if floors.len() > 1 {
        let list: Vec<&str> = floors.iter().map(|f| f.title.as_str()).collect();
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-storeys",
            },
            &[("list", &list.join(", "))],
        ));
    }
    let (stairs, pieces) = (count(STAIR), count(PIECE));
    if stairs != "0" || pieces != "0" {
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-inside",
            },
            &[("stairs", &stairs), ("pieces", &pieces)],
        ));
    }
    if let Some(layer) = floors.iter().find_map(|f| f.found.guessed.as_ref()) {
        lines.push(say(
            Message {
                message_id: "ab-assist-traced-guessed-layer",
            },
            &[("layer", layer)],
        ));
    } else if floors.iter().any(|f| f.found.walls.iter().any(|w| !w.sure)) {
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
        let all = floors.iter().flat_map(|f| &f.found.openings);
        let guessed = all.filter(|o| o.kind == kind && !o.sure).count();
        if guessed > 0 {
            lines.push(say(message, &[("count", &guessed.to_string())]));
        }
    }
    let unsure = [
        (
            floors
                .iter()
                .flat_map(|f| &f.found.stairs)
                .filter(|s| !s.sure)
                .count(),
            Message {
                message_id: "ab-assist-traced-guessed-stairs",
            },
        ),
        (
            floors
                .iter()
                .flat_map(|f| &f.found.pieces)
                .filter(|p| !p.sure)
                .count(),
            Message {
                message_id: "ab-assist-traced-guessed-pieces",
            },
        ),
    ];
    for (count, message) in unsure {
        if count > 0 {
            lines.push(say(message, &[("count", &count.to_string())]));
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
    let mut left: BTreeMap<&String, usize> = BTreeMap::new();
    for (layer, n) in floors.iter().flat_map(|f| &f.found.unused) {
        *left.entry(layer).or_default() += n;
    }
    let mut unused: Vec<(&String, usize)> = left.into_iter().collect();
    unused.sort_by_key(|u| std::cmp::Reverse(u.1));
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

/// The plans of `sheet` that name storeys, each with what it shows laid over the first storey.
fn plans(sheet: &Sheet, meanings: &BTreeMap<String, Meaning>) -> Vec<(Plan, Found)> {
    let mut out: Vec<(Plan, Found)> = sheet
        .plans(meanings)
        .into_iter()
        .map(|p| {
            let found = sheet.part(&p.area).found(meanings);
            (p, found)
        })
        .filter(|(_, f)| !f.walls.is_empty())
        .collect();
    let base = out.iter().position(|(p, _)| p.floor == 0).unwrap_or(0);
    let Some((floor, main)) = out.get(base).map(|(p, f)| (p.floor, f.clone())) else {
        return out;
    };
    out.retain(|(p, _)| (p.floor - floor).abs() <= REACH);
    for (p, _) in &mut out {
        p.last = p.last.min(floor + REACH);
    }
    for (plan, found) in &mut out {
        if plan.floor != floor {
            found.shift(recognize::over(&main, found));
        }
    }
    out
}

/// The storey the lines of an underlay show, as a proposal for the document of `snapshot`.
/// `progress` is told the number of steps done and of all steps.
///
/// # Errors
/// `ab.assist.underlay_has_no_lines` for a picture, `ab.assist.no_walls_found` when no two lines
/// make a wall; `base.cancelled`.
#[allow(clippy::too_many_lines, reason = "one step after the other")]
pub fn from_underlay(
    registry: &Registry,
    snapshot: &Snapshot,
    ask: &Tracing,
    language: &str,
    seed: u64,
    cancel: &Cancel,
    progress: Option<&dyn Fn(usize, usize)>,
) -> Result<Outcome> {
    let sheet = spatial::objects(snapshot, types::UNDERLAY)
        .into_iter()
        .find(|o| o.id == ask.underlay)
        .and_then(|o| Sheet::of_underlay(&o.values))
        .ok_or_else(|| Error::new(codes::UNDERLAY_HAS_NO_LINES))?;
    let mut workspace = Workspace::new(snapshot, seed)?;
    let session = session(language)?;
    let quiet = |salt: u64| RunOptions {
        cancel: cancel.clone(),
        ..RunOptions::new(seed ^ salt, "assist")
    };
    let mut floors = Vec::new();
    let several = if ask.storeys {
        plans(&sheet, &ask.meanings)
    } else {
        Vec::new()
    };
    if several.is_empty() {
        floors.push(Floor {
            storey: ask.storey,
            height: None,
            title: String::new(),
            same: Vec::new(),
            found: sheet.found(&ask.meanings),
        });
    } else {
        let first = several.first().map_or(0, |(p, _)| p.floor);
        let base = several
            .iter()
            .find(|(p, _)| p.floor == 0)
            .map_or(first, |(p, _)| p.floor);
        let (steps, ground) = arrange(snapshot, ask.storey, &several, base);
        drive(&mut workspace, registry, &session, &steps, &quiet(2))?;
        let now = workspace.snapshot();
        let building = spatial::get(&now, ask.storey).and_then(|o| o.header.owner);
        let all = building.map_or_else(Vec::new, |b| spatial::storeys(&now, b));
        let at = |floor: i32| {
            let k = isize::try_from(floor - base).ok()?;
            all.get(ground.checked_add_signed(k)?)
        };
        let own: Vec<i32> = several.iter().map(|(p, _)| p.floor).collect();
        for (plan, found) in several {
            // A storey with a plan of its own is as that one shows it.
            let same = (plan.floor + 1..=plan.last)
                .filter(|f| !own.contains(f))
                .filter_map(|f| at(f).map(|s| s.storey.id))
                .collect();
            if let Some(storey) = at(plan.floor) {
                floors.push(Floor {
                    storey: storey.storey.id,
                    height: None,
                    title: plan.title,
                    same,
                    found,
                });
            }
        }
        share_stairs(&mut floors);
    }
    if floors.iter().all(|f| f.found.walls.is_empty()) {
        return Err(Error::new(codes::NO_WALLS_FOUND));
    }
    cancel.check()?;
    let now = workspace.snapshot();
    for floor in &mut floors {
        floor.height = height_of(&now, floor.storey);
    }
    let steps: Vec<Step> = families(&floors)
        .into_iter()
        .chain(floors.iter().enumerate().flat_map(|(n, f)| steps(n, f)))
        .collect();
    let options = RunOptions {
        progress,
        ..quiet(0)
    };
    let report = drive(&mut workspace, registry, &session, &steps, &options)?;
    let after = workspace.snapshot();
    let slabs: Vec<Step> = floors
        .iter()
        .flat_map(|f| {
            let outlines = cleanup::storey_footprint(&after, f.storey);
            outlines.into_iter().map(|points| {
                let params = json!({"points": points, "storey": f.storey.to_string()});
                Step::new("archbuilder.floor.create", params).optional()
            })
        })
        .collect();
    drive(&mut workspace, registry, &session, &slabs, &quiet(1))?;
    let after = workspace.snapshot();
    let same: Vec<Step> = floors
        .iter()
        .flat_map(|f| f.same.iter().map(|s| (*s, f.storey)))
        // What a person has drawn on a storey stays.
        .filter(|(s, _)| spatial::children(&after, types::WALL, *s).is_empty())
        .map(|(storey, of)| {
            let params = json!({"storey": storey.to_string(), "of": of.to_string()});
            Step::new("archbuilder.storey.set_typical", params).optional()
        })
        .collect();
    drive(&mut workspace, registry, &session, &same, &quiet(3))?;
    let rooms = |s: &Snapshot| spatial::objects(s, types::ROOM).len();
    let after = workspace.snapshot();
    let new_rooms = rooms(&after).saturating_sub(rooms(snapshot));
    Ok(Outcome {
        answer: told(language == "tr", &floors, &steps, &report, new_rooms),
        proposal: workspace.proposal(language),
        findings: Some(findings_of(&workspace)),
        preview: Some(after),
        ..Outcome::empty()
    })
}

/// From the level of `storey` to the next one.
fn height_of(snapshot: &Snapshot, storey: ObjectId) -> Option<f64> {
    let building = spatial::get(snapshot, storey)?.header.owner?;
    let all = spatial::storeys(snapshot, building);
    let at = all.iter().position(|s| s.storey.id == storey)?;
    Some(all.get(at + 1)?.elevation() - all[at].elevation())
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
