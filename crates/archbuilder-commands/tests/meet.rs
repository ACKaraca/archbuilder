//! Walls that meet: the plan of `archbuilder_commands::meet` and the commands that run it. The
//! tests named `aNN_…` are the acceptance scenarios of `docs/product/editing-behavior.md`,
//! section 10, on the fixture Room R: A (0,0)-(5,0), B (5,0)-(5,4), C (5,4)-(0,4), D (0,4)-(0,0).

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_commands::meet::{self, FixedHint, Gesture, Impossible, Kept, Plan, Request};
use archbuilder_model::insert::hosted;
use archbuilder_model::spatial;
use archbuilder_model::transform::Xform;
use archbuilder_model::wall::Wall;
use common::Env;
use serde_json::{Value as Json, json};

fn wall_at(env: &Env, a: [f64; 2], b: [f64; 2]) -> ObjectId {
    env.run(
        "archbuilder.wall.create",
        json!({"start": a, "end": b, "thickness": 0.2}),
    )
    .unwrap()
    .value["wall"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// Room R: the walls A, B, C and D.
fn room_r(env: &Env) -> [ObjectId; 4] {
    let c = [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]];
    [0, 1, 2, 3].map(|k| wall_at(env, c[k], c[(k + 1) % 4]))
}

fn wall(env: &Env, id: ObjectId) -> Wall {
    let s = env.snapshot();
    Wall::from_values(&spatial::get(&s, id).unwrap().values).unwrap()
}

fn line(env: &Env, id: ObjectId) -> ([f64; 2], [f64; 2]) {
    let w = wall(env, id);
    (w.start, w.end)
}

fn near(a: [f64; 2], b: [f64; 2]) {
    assert!(
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9,
        "{a:?} vs {b:?}"
    );
}

fn plan(env: &Env, held: &[ObjectId], gesture: Gesture, toggled: bool) -> Result<Plan, Impossible> {
    meet::plan(
        &env.snapshot(),
        &Request {
            held,
            gesture,
            toggled,
        },
    )
}

fn undo(env: &Env) {
    env.document.undo().wait().unwrap();
}

fn move_end(env: &Env, id: ObjectId, to: [f64; 2], take: bool) -> arc_base::Result<Json> {
    env.run(
        "archbuilder.wall.move_end",
        json!({"wall": id, "end": "end", "to": to, "take_corner": take}),
    )
    .map(|o| o.value)
}

fn move_by(env: &Env, id: ObjectId, d: [f64; 2], leave: bool) -> arc_base::Result<Json> {
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [id], "displacement": d, "leave_neighbors": leave}),
    )
    .map(|o| o.value)
}

#[test]
fn a01_shortening_at_a_corner_changes_the_held_wall_only() {
    let env = Env::new();
    let [a, b, c, d] = room_r(&env);
    let before = env.dump();
    let others = [b, c, d].map(|id| wall(&env, id));
    let end = Gesture::End {
        end: 1,
        to: [4.0, 0.0],
    };
    let ghost = plan(&env, &[a], end, false).unwrap();
    assert_eq!((ghost.changes.len(), ghost.follows()), (1, 0));
    assert_eq!((ghost.opens(), ghost.closes()), (1, 0));
    assert_eq!(ghost.corners[0].at, [5.0, 0.0]);
    move_end(&env, a, [4.0, 0.0], false).unwrap();
    assert_eq!(line(&env, a), ([0.0, 0.0], [4.0, 0.0]));
    // Unchanged to the last digit.
    assert_eq!([b, c, d].map(|id| wall(&env, id)), others);
    undo(&env);
    assert_eq!(env.dump(), before);
}

#[test]
fn a02_the_corner_taken_along_shifts_the_peer_and_keeps_its_far_corner_by_length() {
    let env = Env::new();
    let [a, b, c, d] = room_r(&env);
    let before = env.dump();
    let end = Gesture::End {
        end: 1,
        to: [4.0, 0.0],
    };
    let ghost = plan(&env, &[a], end, true).unwrap();
    assert_eq!((ghost.follows(), ghost.opens()), (2, 0));
    move_end(&env, a, [4.0, 0.0], true).unwrap();
    assert_eq!(line(&env, a), ([0.0, 0.0], [4.0, 0.0]));
    assert_eq!(line(&env, b), ([4.0, 0.0], [4.0, 4.0]));
    assert_eq!(line(&env, c), ([4.0, 4.0], [0.0, 4.0]));
    assert_eq!(line(&env, d), ([0.0, 4.0], [0.0, 0.0]));
    undo(&env);
    assert_eq!(env.dump(), before);
}

/// A wall (0,0)-(9,0) split at x = 5: the two halves.
fn split_halves(env: &Env) -> (ObjectId, ObjectId) {
    let first = wall_at(env, [0.0, 0.0], [9.0, 0.0]);
    let made = env
        .run("archbuilder.wall.split", json!({"at": [5.0, 0.0]}))
        .unwrap()
        .value;
    let second = made["created"][0].as_str().unwrap().parse().unwrap();
    (first, second)
}

#[test]
fn a03_split_halves_are_independent_and_slide_together_on_request() {
    let env = Env::new();
    let (first, second) = split_halves(&env);
    move_end(&env, first, [4.0, 0.0], false).unwrap();
    assert_eq!(line(&env, first), ([0.0, 0.0], [4.0, 0.0]));
    assert_eq!(line(&env, second), ([5.0, 0.0], [9.0, 0.0]));
    undo(&env);
    move_end(&env, first, [4.0, 0.0], true).unwrap();
    assert_eq!(line(&env, first), ([0.0, 0.0], [4.0, 0.0]));
    assert_eq!(line(&env, second), ([4.0, 0.0], [9.0, 0.0]));
    undo(&env);
    // A typed length changes the selected half only, too.
    env.run(
        "archbuilder.wall.set_length",
        json!({"wall": first, "length": "4 m", "fixed": "start"}),
    )
    .unwrap();
    assert_eq!(line(&env, first), ([0.0, 0.0], [4.0, 0.0]));
    assert_eq!(line(&env, second), ([5.0, 0.0], [9.0, 0.0]));
}

#[test]
fn a04_dragging_into_the_other_half_is_refused_and_names_it() {
    let env = Env::new();
    let (first, second) = split_halves(&env);
    let before = env.dump();
    let end = Gesture::End {
        end: 1,
        to: [6.0, 0.0],
    };
    match plan(&env, &[first], end, false) {
        Err(Impossible::Overlap { other, .. }) => assert_eq!(other, second),
        other => panic!("{other:?}"),
    }
    let refused = move_end(&env, first, [6.0, 0.0], false).unwrap_err();
    assert_eq!(refused.code(), "ab.cmd.would_overlap");
    assert_eq!(env.dump(), before);
    // Beside the line it is no overlap, and with the corner taken along the halves slide.
    assert!(
        plan(
            &env,
            &[first],
            Gesture::End {
                end: 1,
                to: [6.0, 0.5]
            },
            false
        )
        .is_ok()
    );
    move_end(&env, first, [6.0, 0.0], true).unwrap();
    assert_eq!(line(&env, second), ([6.0, 0.0], [9.0, 0.0]));
}

#[test]
fn a05_a_rider_follows_a_turn_by_length() {
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let p = wall_at(&env, [2.0, 0.0], [2.0, 3.0]);
    let made = move_end(&env, a, [5.0, 1.0], false).unwrap();
    assert_eq!(line(&env, a), ([0.0, 0.0], [5.0, 1.0]));
    let (foot, top) = line(&env, p);
    near(foot, [2.0, 0.4]);
    assert_eq!(top, [2.0, 3.0]);
    assert_eq!(made["reconnected"], 1);
}

#[test]
fn a06_a_rider_left_behind_stays_and_is_named() {
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let p = wall_at(&env, [2.0, 0.0], [2.0, 3.0]);
    let end = Gesture::End {
        end: 1,
        to: [1.5, 0.0],
    };
    let ghost = plan(&env, &[a], end, false).unwrap();
    assert_eq!((ghost.follows(), ghost.opens()), (0, 1));
    assert_eq!(ghost.corners[0].at, [2.0, 0.0]);
    let made = move_end(&env, a, [1.5, 0.0], false).unwrap();
    assert_eq!(line(&env, a), ([0.0, 0.0], [1.5, 0.0]));
    assert_eq!(line(&env, p), ([2.0, 0.0], [2.0, 3.0]));
    let name = spatial::get(&env.snapshot(), p).unwrap().values[0].clone();
    assert_eq!(
        Some(arc_doc::Value::String(
            made["unjoined"][0].as_str().unwrap().to_owned()
        )),
        name
    );
}

#[test]
fn a07_a_whole_move_of_one_joined_wall_is_locked_to_its_normal() {
    let env = Env::new();
    let [a, b, c, d] = room_r(&env);
    let before = env.dump();
    let drag = Gesture::Move(Xform::Translate([0.7, -0.5]));
    let ghost = plan(&env, &[a], drag, false).unwrap();
    assert!(ghost.locked);
    near(ghost.offset.unwrap(), [0.0, -0.5]);
    assert_eq!((ghost.follows(), ghost.opens()), (2, 0));
    let made = move_by(&env, a, [0.7, -0.5], false).unwrap();
    near(
        [
            made["locked"][0].as_f64().unwrap(),
            made["locked"][1].as_f64().unwrap(),
        ],
        [0.0, -0.5],
    );
    let moved = wall(&env, a);
    assert_eq!((moved.start, moved.end), ([0.0, -0.5], [5.0, -0.5]));
    assert!((moved.length() - 5.0).abs() < 1e-12);
    assert_eq!(line(&env, b), ([5.0, -0.5], [5.0, 4.0]));
    assert_eq!(line(&env, d), ([0.0, 4.0], [0.0, -0.5]));
    assert_eq!(line(&env, c), ([5.0, 4.0], [0.0, 4.0]));
    undo(&env);
    assert_eq!(env.dump(), before);
}

#[test]
fn a08_a_whole_move_that_leaves_the_neighbors_moves_freely_and_opens_two_corners() {
    let env = Env::new();
    let [a, b, _, d] = room_r(&env);
    let others = [b, d].map(|id| wall(&env, id));
    let drag = Gesture::Move(Xform::Translate([0.7, -0.5]));
    let ghost = plan(&env, &[a], drag, true).unwrap();
    assert_eq!(
        (ghost.follows(), ghost.opens(), ghost.locked),
        (0, 2, false)
    );
    move_by(&env, a, [0.7, -0.5], true).unwrap();
    assert_eq!(line(&env, a), ([0.7, -0.5], [5.7, -0.5]));
    assert_eq!([b, d].map(|id| wall(&env, id)), others);
}

#[test]
fn a_wall_moved_along_itself_keeps_its_length() {
    // The defect: with a corner at one end, a move along the wall's own line made it shorter.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    let made = move_by(&env, a, [1.0, 0.0], false).unwrap();
    // Locked to the normal: nothing moves, and the result says so.
    assert_eq!(line(&env, a), ([0.0, 0.0], [5.0, 0.0]));
    assert_eq!(made["locked"], json!([0.0, 0.0]));
    // Leaving the neighbor, it moves as a whole.
    move_by(&env, a, [1.0, 0.0], true).unwrap();
    assert_eq!(line(&env, a), ([1.0, 0.0], [6.0, 0.0]));
    assert_eq!(line(&env, b), ([5.0, 0.0], [5.0, 4.0]));
}

#[test]
fn a09_a_typed_length_keeps_the_one_joined_end() {
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    assert_eq!(
        meet::fixed_end(&env.snapshot(), a, &FixedHint::default()),
        Some(1)
    );
    env.run(
        "archbuilder.wall.set_length",
        json!({"wall": a, "length": 4.2}),
    )
    .unwrap();
    let (start, end) = line(&env, a);
    near(start, [0.8, 0.0]);
    assert_eq!(end, [5.0, 0.0]);
    assert_eq!(line(&env, b), ([5.0, 0.0], [5.0, 4.0]));
}

#[test]
fn a10_a_typed_length_with_both_ends_joined_keeps_the_end_farther_from_the_click() {
    let env = Env::new();
    let [a, b, _, d] = room_r(&env);
    let click = FixedHint {
        click: Some([4.5, 0.0]),
        ..FixedHint::default()
    };
    assert_eq!(meet::fixed_end(&env.snapshot(), a, &click), Some(0));
    // The handle and the pin mark come first.
    let handle = FixedHint {
        handle: Some(0),
        ..click
    };
    assert_eq!(meet::fixed_end(&env.snapshot(), a, &handle), Some(1));
    let typed = Gesture::Length {
        fixed: 0,
        length: 5.3,
    };
    let ghost = plan(&env, &[a], typed, false).unwrap();
    assert_eq!((ghost.follows(), ghost.opens()), (0, 1));
    assert_eq!(ghost.corners[0].walls, [a.min(b), a.max(b)]);
    env.run(
        "archbuilder.wall.set_length",
        json!({"wall": a, "length": 5.3, "click": [4.5, 0.0]}),
    )
    .unwrap();
    assert_eq!(line(&env, a), ([0.0, 0.0], [5.3, 0.0]));
    assert_eq!(line(&env, b), ([5.0, 0.0], [5.0, 4.0]));
    undo(&env);
    env.run(
        "archbuilder.wall.set_length",
        json!({"wall": a, "length": 5.3, "fixed": "end"}),
    )
    .unwrap();
    let (start, end) = line(&env, a);
    near(start, [-0.3, 0.0]);
    assert_eq!(end, [5.0, 0.0]);
    assert_eq!(line(&env, d), ([0.0, 4.0], [0.0, 0.0]));
}

#[test]
fn a12_a_pinned_follower_stays_and_the_move_is_not_refused() {
    let env = Env::new();
    let [a, b, _, d] = room_r(&env);
    env.run("archbuilder.element.pin", json!({"objects": [b]}))
        .unwrap();
    let pinned = wall(&env, b);
    let drag = Gesture::Move(Xform::Translate([0.7, -0.5]));
    let ghost = plan(&env, &[a], drag, false).unwrap();
    let open: Vec<_> = ghost.corners.iter().filter(|c| c.opens).collect();
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].at, open[0].kept), ([5.0, 0.0], Some(Kept::Pinned)));
    move_by(&env, a, [0.7, -0.5], false).unwrap();
    assert_eq!(line(&env, a), ([0.0, -0.5], [5.0, -0.5]));
    assert_eq!(line(&env, d), ([0.0, 4.0], [0.0, -0.5]));
    assert_eq!(wall(&env, b), pinned);
    // A pinned wall cannot be held, and the reason says which.
    assert!(matches!(
        plan(&env, &[b], drag, false),
        Err(Impossible::Pinned { .. })
    ));
}

/// The arc wall of A16: from (0, 0) to (4, 0) about (2, 0) through (2, -2).
fn half_circle(env: &Env) -> ObjectId {
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "bulge": 1.0, "thickness": 0.2}),
    )
    .unwrap()
    .value["wall"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn a16_an_arc_end_slides_on_its_circle_and_radius_angle_and_length_can_be_typed() {
    let env = Env::new();
    let arc = half_circle(&env);
    let before = env.dump();
    // The end handle goes to the direction 315 degrees from the center.
    move_end(&env, arc, [2.0 + 3.0, -3.0], false).unwrap();
    let slid = wall(&env, arc);
    let a = slid.arc().unwrap();
    assert!((slid.end[0] - 3.414).abs() < 1e-3 && (slid.end[1] + 1.414).abs() < 1e-3);
    assert!((a.center[0] - 2.0).abs() < 1e-9 && a.center[1].abs() < 1e-9);
    assert!((a.radius - 2.0).abs() < 1e-9 && (slid.bulge - 0.668).abs() < 1e-3);
    assert!((slid.sweep().to_degrees() - 135.0).abs() < 1e-9);
    assert!((slid.length() - 4.712).abs() < 1e-3);
    undo(&env);
    assert_eq!(env.dump(), before);
    // The radius keeps both ends.
    env.run(
        "archbuilder.wall.set_arc",
        json!({"walls": [arc], "radius": 4.0}),
    )
    .unwrap();
    let flat = wall(&env, arc);
    assert_eq!((flat.start, flat.end), ([0.0, 0.0], [4.0, 0.0]));
    assert!((flat.arc().unwrap().radius - 4.0).abs() < 1e-9);
    undo(&env);
    // The angle and the arc length keep the center, the radius and one end.
    env.run(
        "archbuilder.wall.set_arc",
        json!({"walls": [arc], "angle": "90", "fixed": "start"}),
    )
    .unwrap();
    let quarter = wall(&env, arc);
    near(quarter.end, [2.0, -2.0]);
    assert!((quarter.arc().unwrap().radius - 2.0).abs() < 1e-9);
    undo(&env);
    env.run(
        "archbuilder.wall.set_arc",
        json!({"walls": [arc], "length": std::f64::consts::PI, "fixed": "end"}),
    )
    .unwrap();
    near(wall(&env, arc).start, [2.0, -2.0]);
    undo(&env);
    // Out of range, a straight wall and two values at once are refused.
    let refused = |params: Json| {
        env.run("archbuilder.wall.set_arc", params)
            .unwrap_err()
            .code()
    };
    assert_eq!(
        refused(json!({"walls": [arc], "angle": "350"})),
        "ab.cmd.arc_sweep"
    );
    assert_eq!(
        refused(json!({"walls": [arc], "radius": 1.0})),
        "ab.cmd.arc_radius"
    );
    assert_eq!(
        refused(json!({"walls": [arc], "radius": 3.0, "angle": "90"})),
        "cmd.params.invalid"
    );
    let straight = wall_at(&env, [0.0, 5.0], [4.0, 5.0]);
    assert_eq!(
        refused(json!({"walls": [straight], "radius": 3.0})),
        "ab.cmd.not_an_arc"
    );
    assert_eq!(env.dump().lines().count(), before.lines().count() + 1);
}

#[test]
fn a_door_on_an_arc_keeps_its_place_or_makes_the_result_impossible() {
    let env = Env::new();
    let arc = half_circle(&env);
    env.run(
        "archbuilder.door.place",
        json!({"wall": arc, "distance": 5.0, "width": 0.9}),
    )
    .unwrap();
    // The end slides back to 135 degrees: 4.71 m of arc are left and the door at 5 m falls off.
    let end = Gesture::End {
        end: 1,
        to: [5.0, -3.0],
    };
    assert!(matches!(
        plan(&env, &[arc], end, false),
        Err(Impossible::Cut { .. })
    ));
    assert_eq!(
        move_end(&env, arc, [5.0, -3.0], false).unwrap_err().code(),
        "ab.model.insert_outside"
    );
    // The start slides instead: the door keeps its distance from the end that stays.
    env.run(
        "archbuilder.wall.move_end",
        json!({"wall": arc, "end": "start", "to": [-1.0, -3.0]}),
    )
    .unwrap();
    let left = wall(&env, arc).length();
    let door = hosted(&env.snapshot(), arc)[0].1.distance;
    assert!((left - door - (2.0 * std::f64::consts::PI - 5.0)).abs() < 1e-9);
}

#[test]
fn peers_riders_and_carriers_of_a_curved_wall_are_found_on_the_arc() {
    let env = Env::new();
    let arc = half_circle(&env);
    // A wall whose end stands on the chord of the arc, 2 m from the arc itself, is no rider.
    let on_chord = wall_at(&env, [2.0, 0.0], [2.0, 3.0]);
    // A wall whose end stands on the lowest point of the arc is one.
    let on_arc = wall_at(&env, [2.0, -2.0], [2.0, -5.0]);
    let up = Gesture::Move(Xform::Translate([0.0, 1.0]));
    let ghost = plan(&env, &[arc], up, false).unwrap();
    let followers: Vec<ObjectId> = ghost
        .changes
        .iter()
        .filter(|c| !c.held)
        .map(|c| c.wall)
        .collect();
    assert_eq!(followers, [on_arc]);
    move_by(&env, arc, [0.0, 1.0], false).unwrap();
    assert_eq!(line(&env, on_chord), ([2.0, 0.0], [2.0, 3.0]));
    near(wall(&env, on_arc).start, [2.0, -1.0]);
    // A curved wall that is not held never changes: the corner opens and says why.
    let stem = wall_at(&env, [4.0, 1.0], [8.0, 1.0]);
    let ghost = plan(&env, &[stem], up, false).unwrap();
    assert_eq!(ghost.follows(), 0);
    assert_eq!(ghost.corners[0].kept, Some(Kept::Curved));
}

/// The wall of A31: 5 m with a door from 4.0 to 4.9 along it.
fn wall_with_door(env: &Env) -> ObjectId {
    let id = wall_at(env, [0.0, 0.0], [5.0, 0.0]);
    env.run(
        "archbuilder.door.place",
        json!({"wall": id, "distance": 4.45, "width": 0.9}),
    )
    .unwrap();
    id
}

#[test]
fn a31_a_door_that_would_be_cut_makes_the_ghost_impossible_and_nothing_changes() {
    let env = Env::new();
    let id = wall_with_door(&env);
    let before = env.dump();
    let end = Gesture::End {
        end: 1,
        to: [4.5, 0.0],
    };
    let Err(reason) = plan(&env, &[id], end, false) else {
        panic!("the door is cut");
    };
    assert!(matches!(reason, Impossible::Cut { .. }));
    assert_eq!(reason.error().code(), "ab.cmd.would_cut");
    // The command refuses with the fit rule, which tells the range the door needs.
    assert_eq!(
        move_end(&env, id, [4.5, 0.0], false).unwrap_err().code(),
        "ab.model.insert_outside"
    );
    assert_eq!(env.dump(), before);
    // No undo step either: undoing takes back the door, the last thing that was done.
    undo(&env);
    assert!(hosted(&env.snapshot(), id).is_empty());
}

/// The names of the two ends of a baseline, as the commands take them.
const END: [&str; 2] = ["start", "end"];

/// SplitMix64: the random stream of the test below.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> usize {
        usize::try_from(self.next() % n).unwrap()
    }

    /// A coordinate on a quarter-meter grid from -2 to 8, so that ends, corners, bodies and
    /// lines of the fixture are hit often.
    fn coordinate(&mut self) -> f64 {
        f64::from(u32::try_from(self.below(41)).unwrap()) * 0.25 - 2.0
    }
}

/// What a plan must hold whatever the commands do with it: no wall that is not held turns end
/// for end (nor a held one that is only moved), nothing changes by less than a nanometer, and
/// an end of a wall that is not held, once moved, still meets a wall.
fn sound(ids: &[ObjectId], fixture: &[Wall], ghost: &Plan, gesture: Gesture, round: usize) {
    let now: Vec<Wall> = ids
        .iter()
        .zip(fixture)
        .map(|(id, was)| {
            ghost
                .changes
                .iter()
                .find(|c| c.wall == *id)
                .map_or(*was, |c| c.new)
        })
        .collect();
    let gap = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    for change in &ghost.changes {
        let (old, new) = (&change.old, &change.new);
        let moved = gap(old.start, new.start).max(gap(old.end, new.end));
        assert!(
            moved > 1e-9 || (old.bulge - new.bulge).abs() > 1e-12,
            "round {round}: {} changes by {moved}",
            change.wall
        );
        let kept_direction = !change.held || matches!(gesture, Gesture::Move(_));
        if kept_direction && !old.is_arc() {
            let dot = (new.end[0] - new.start[0]) * (old.end[0] - old.start[0])
                + (new.end[1] - new.start[1]) * (old.end[1] - old.start[1]);
            assert!(dot > 0.0, "round {round}: {} is turned round", change.wall);
        }
        // A wall that follows moves one end along its line. (A peer taken along with a corner
        // shifts as a whole, and its far corner may open, which the plan then says.)
        let follows =
            !change.held && (gap(old.start, new.start) <= 1e-9 || gap(old.end, new.end) <= 1e-9);
        if !follows {
            continue;
        }
        for (was, end) in [(old.start, new.start), (old.end, new.end)] {
            if gap(was, end) <= 1e-9 {
                continue;
            }
            let meets = ids.iter().zip(&now).any(|(id, other)| {
                *id != change.wall && archbuilder_model::join::baseline_distance(other, end) <= 1e-4
            });
            assert!(
                meets,
                "round {round}: {} is left hanging at {end:?}",
                change.wall
            );
        }
    }
}

#[test]
fn a31_a_thousand_random_drags_and_moves_end_as_their_ghosts_show() {
    let env = Env::new();
    let [a, b, _, _] = room_r(&env);
    // A partition between A and C, a stem on it, a pinned wall, two halves in one line, a curved
    // wall on a corner, and doors on a held wall and on a follower.
    let partition = wall_at(&env, [3.0, 0.0], [3.0, 4.0]);
    wall_at(&env, [3.0, 2.0], [5.0, 2.0]);
    let pinned = wall_at(&env, [0.0, 0.0], [-2.0, -2.0]);
    env.run("archbuilder.element.pin", json!({"objects": [pinned]}))
        .unwrap();
    wall_at(&env, [5.0, 0.0], [8.0, 0.0]);
    env.run(
        "archbuilder.wall.create",
        json!({"start": [5.0, 4.0], "end": [7.0, 6.0], "bulge": 0.4, "thickness": 0.2}),
    )
    .unwrap();
    for (host, distance) in [(a, 1.5), (b, 3.0), (partition, 1.0)] {
        env.run(
            "archbuilder.door.place",
            json!({"wall": host, "distance": distance, "width": 0.9}),
        )
        .unwrap();
    }
    let walls: Vec<ObjectId> = common::walls(&env).iter().map(|o| o.id).collect();
    let fixture: Vec<Wall> = walls.iter().map(|id| wall(&env, *id)).collect();
    let before = env.dump();
    let mut random = Random(2026);
    let (mut normal, mut impossible) = (0, 0);
    for round in 0..1000 {
        let id = walls[random.below(walls.len() as u64)];
        let toggled = random.below(2) == 1;
        let to = [random.coordinate(), random.coordinate()];
        let (gesture, command, params) = match random.below(3) {
            0 => {
                let end = random.below(2);
                (
                    Gesture::End { end, to },
                    "archbuilder.wall.move_end",
                    json!({"wall": id, "end": END[end], "to": to,
                           "take_corner": toggled}),
                )
            }
            1 => (
                Gesture::Move(Xform::Translate(to)),
                "archbuilder.modify.move",
                json!({"objects": [id], "displacement": to, "leave_neighbors": toggled}),
            ),
            _ => {
                let fixed = random.below(2);
                let length = to[0].abs() + 0.25;
                (
                    Gesture::Length { fixed, length },
                    "archbuilder.wall.set_length",
                    json!({"wall": id, "length": length, "fixed": END[fixed]}),
                )
            }
        };
        let ghost = plan(&env, &[id], gesture, toggled);
        if let Ok(ghost) = &ghost {
            sound(&walls, &fixture, ghost, gesture, round);
        }
        let ran = env.run(command, params);
        match (&ghost, &ran) {
            (Ok(ghost), Ok(_)) => {
                normal += 1;
                // The command left exactly the ghost: every changed wall as shown, the rest as
                // they were.
                for (id, was) in walls.iter().zip(&fixture) {
                    let shown = ghost.changes.iter().find(|c| c.wall == *id);
                    let expected = shown.map_or(*was, |change| change.new);
                    assert_eq!(wall(&env, *id), expected, "round {round}: {id}");
                }
                // A gesture that changes nothing is no undo step.
                if env.dump() != before {
                    undo(&env);
                }
            }
            (Err(_), Err(_)) => impossible += 1,
            (Ok(_), Err(e)) => panic!("round {round}: a normal ghost, then refused: {e:?}"),
            (Err(reason), Ok(_)) => {
                panic!("round {round}: impossible ({reason:?}), yet the command ran")
            }
        }
        assert_eq!(env.dump(), before, "round {round}");
    }
    // Both outcomes were tried.
    assert!(normal > 300 && impossible > 30, "{normal} {impossible}");
}

#[test]
fn a34_a_split_at_a_door_is_refused_before_it_is_made_and_beside_it_moves_the_door_over() {
    let env = Env::new();
    let id = wall_with_door(&env);
    let snapshot = env.snapshot();
    // At 4.5 the door is in the way: the marker knows before the click, and the command agrees.
    assert!(matches!(
        meet::split_plan(&snapshot, id, 4.5, 0.0),
        Err(Impossible::Cut { .. })
    ));
    assert_eq!(
        env.run("archbuilder.wall.split", json!({"at": [4.5, 0.0]}))
            .unwrap_err()
            .code(),
        "ab.cmd.split_insert"
    );
    // At 3.0 the two lengths are known before the click.
    let shown = meet::split_plan(&snapshot, id, 3.0, 0.0).unwrap();
    assert_eq!((shown.lengths, shown.point), ([3.0, 2.0], [3.0, 0.0]));
    assert!(matches!(
        meet::split_plan(&snapshot, id, 0.0, 0.0),
        Err(Impossible::TooShort { .. })
    ));
    let made = env
        .run("archbuilder.wall.split", json!({"at": [3.0, 0.0]}))
        .unwrap();
    let second: ObjectId = made.value["created"][0].as_str().unwrap().parse().unwrap();
    assert_eq!(line(&env, id), ([0.0, 0.0], [3.0, 0.0]));
    assert_eq!(line(&env, second), ([3.0, 0.0], [5.0, 0.0]));
    // The door is on the second piece, from 1.0 to 1.9 along it.
    let snapshot = env.snapshot();
    assert!(hosted(&snapshot, id).is_empty());
    let (from, to) = hosted(&snapshot, second)[0].1.extent();
    assert!((from - 1.0).abs() < 1e-9 && (to - 1.9).abs() < 1e-9);
    // Each end handle moves only its own wall (A3).
    move_end(&env, id, [2.5, 0.0], false).unwrap();
    assert_eq!(line(&env, id), ([0.0, 0.0], [2.5, 0.0]));
    assert_eq!(line(&env, second), ([3.0, 0.0], [5.0, 0.0]));
}

#[test]
fn both_walls_of_a_corner_held_move_the_corner_as_one() {
    let env = Env::new();
    let [a, b, c, _] = room_r(&env);
    let end = Gesture::End {
        end: 1,
        to: [6.0, -1.0],
    };
    let ghost = plan(&env, &[a, b], end, false).unwrap();
    let new = |id: ObjectId| ghost.changes.iter().find(|c| c.wall == id).unwrap().new;
    assert_eq!((new(a).start, new(a).end), ([0.0, 0.0], [6.0, -1.0]));
    assert_eq!((new(b).start, new(b).end), ([6.0, -1.0], [5.0, 4.0]));
    assert_eq!((ghost.follows(), ghost.opens()), (0, 0));
    assert!(ghost.changes.iter().all(|change| change.wall != c));
    // The command takes the other held walls and leaves what the ghost showed, in one step.
    let before = env.dump();
    let made = env
        .run(
            "archbuilder.wall.move_end",
            json!({"wall": a, "end": "end", "to": [6.0, -1.0], "with": [b]}),
        )
        .unwrap()
        .value;
    assert_eq!(made["objects"], 2);
    assert_eq!(line(&env, a), ([0.0, 0.0], [6.0, -1.0]));
    assert_eq!(line(&env, b), ([6.0, -1.0], [5.0, 4.0]));
    assert_eq!(line(&env, c), ([5.0, 4.0], [0.0, 4.0]));
    undo(&env);
    assert_eq!(env.dump(), before);
}

#[test]
fn ends_with_a_disallowed_join_are_no_neighbors() {
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    env.run(
        "archbuilder.wall.disallow_join",
        json!({"walls": [b], "end": "start"}),
    )
    .unwrap();
    // Nothing follows, nothing locks and no corner is counted.
    let drag = Gesture::Move(Xform::Translate([0.7, -0.5]));
    let ghost = plan(&env, &[a], drag, false).unwrap();
    assert_eq!(
        (ghost.follows(), ghost.corners.len(), ghost.locked),
        (0, 0, false)
    );
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_a_plan_on_a_storey_of_2000_walls_and_280_doors() {
    // A 31 by 31 grid of rooms in wall pieces of one meter (1984 walls), a door in every seventh
    // wall. Run in release:
    // `cargo test --release -p archbuilder-commands --test meet -- --ignored --nocapture`.
    let env = Env::new();
    let mut walls = Vec::new();
    for i in 0..=31 {
        for k in 0..31 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            walls.push(wall_at(&env, [a, c], [b, c]));
            walls.push(wall_at(&env, [c, a], [c, b]));
        }
    }
    let mut doors = 0;
    for wall in walls.iter().step_by(7) {
        let placed = env.run(
            "archbuilder.door.place",
            json!({"wall": wall, "distance": 0.5, "width": 0.6}),
        );
        doors += usize::from(placed.is_ok());
    }
    println!("{} walls, {doors} doors", walls.len());
    // A wall in the middle of the grid, with peers at both ends and doors around it.
    let held = [walls[walls.len() / 2 + 8]];
    let timed = |name: &str, toggled: bool, gesture: &dyn Fn(u32) -> Gesture| {
        let started = std::time::Instant::now();
        let mut normal = 0;
        for round in 0..100 {
            normal += u32::from(plan(&env, &held, gesture(round), toggled).is_ok());
        }
        println!(
            "{name}: {:?} a plan, {normal} of 100 normal",
            started.elapsed() / 100
        );
    };
    let own = wall(&env, held[0]);
    let step = |round: u32| 0.002 * f64::from(round) + 0.05;
    let along = [own.end[0] - own.start[0], own.end[1] - own.start[1]];
    timed("end drag", false, &|r| Gesture::End {
        end: 1,
        to: [
            own.end[0] - along[0] * step(r),
            own.end[1] - along[1] * step(r),
        ],
    });
    timed("end drag, corner taken along", true, &|r| Gesture::End {
        end: 1,
        to: [
            own.end[0] - along[0] * step(r),
            own.end[1] - along[1] * step(r),
        ],
    });
    timed("whole move", false, &|r| {
        Gesture::Move(Xform::Translate([-along[1] * step(r), along[0] * step(r)]))
    });
    timed("whole move, neighbors left", true, &|r| {
        Gesture::Move(Xform::Translate([step(r), step(r)]))
    });
    // The command itself: the plan, the write, the rules of the transaction and the commit.
    let started = std::time::Instant::now();
    for round in 0..20_u32 {
        let to = [
            own.end[0] - along[0] * step(round),
            own.end[1] - along[1] * step(round),
        ];
        let _ = move_end(&env, held[0], to, false);
    }
    println!("the end drag as a command: {:?}", started.elapsed() / 20);
}

// The findings of the review of the plan function follow: each test fails without its fix.

fn mv(env: &Env, ids: &[ObjectId], d: [f64; 2]) -> arc_base::Result<Json> {
    env.run(
        "archbuilder.modify.move",
        json!({"objects": ids, "displacement": d}),
    )
    .map(|o| o.value)
}

#[test]
fn three_walls_in_one_corner_follow_the_same_way_in_every_creation_order() {
    // A (0,0)-(5,0), B (5,0)-(5,4), C (5,0)-(8,3): the three meet at (5, 0).
    let lines = [
        ([0.0, 0.0], [5.0, 0.0]),
        ([5.0, 0.0], [5.0, 4.0]),
        ([5.0, 0.0], [8.0, 3.0]),
    ];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        for up in [true, false] {
            let env = Env::new();
            let mut ids = [None; 3];
            for k in order {
                ids[k] = Some(wall_at(&env, lines[k].0, lines[k].1));
            }
            let [a, b, c] = ids.map(Option::unwrap);
            let made = mv(&env, &[a], [0.0, if up { 1.0 } else { -1.0 }]).unwrap();
            // A's end goes to the corner farthest out; the other wall stands on A's body.
            let (end, foot_b, foot_c) = if up {
                ([6.0, 1.0], [5.0, 1.0], [6.0, 1.0])
            } else {
                ([5.0, -1.0], [5.0, -1.0], [4.0, -1.0])
            };
            near(wall(&env, a).end, end);
            near(wall(&env, b).start, foot_b);
            near(wall(&env, c).start, foot_c);
            assert_eq!(wall(&env, b).end, [5.0, 4.0]);
            assert_eq!(wall(&env, c).end, [8.0, 3.0]);
            assert_eq!(made["reconnected"], 2, "{order:?} {up}");
            assert!(made.get("unjoined").is_none(), "{order:?} {up}: {made}");
        }
    }
}

#[test]
fn a_stem_between_two_held_halves_lands_on_the_half_it_meets() {
    let env = Env::new();
    let (first, second) = split_halves(&env);
    let stem = wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    mv(&env, &[first, second], [0.7, -0.5]).unwrap();
    near(wall(&env, first).end, [5.7, -0.5]);
    near(wall(&env, second).start, [5.7, -0.5]);
    near(wall(&env, stem).start, [5.0, -0.5]);
    assert_eq!(wall(&env, stem).end, [5.0, 4.0]);
}

#[test]
fn a_wall_that_its_corners_would_turn_end_for_end_is_impossible() {
    let too_short = |result: Result<Plan, Impossible>| match result {
        Err(Impossible::TooShort { wall, .. }) => wall,
        other => panic!("{other:?}"),
    };
    // Held: the corners of A's two ends would cross each other.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    wall_at(&env, [5.0, 0.0], [8.0, -3.0]);
    wall_at(&env, [-3.0, -3.0], [0.0, 0.0]);
    let up = Gesture::Move(Xform::Translate([0.0, 3.0]));
    assert_eq!(too_short(plan(&env, &[a], up, false)), a);
    let before = env.dump();
    assert_eq!(
        mv(&env, &[a], [0.0, 3.0]).unwrap_err().code(),
        "ab.model.wall_too_short"
    );
    assert_eq!(env.dump(), before);
    // Held: a nearly parallel peer would pull the end far behind the start.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    wall_at(&env, [5.0, 0.0], [10.0, 0.1]);
    let down = Gesture::Move(Xform::Translate([0.0, -0.5]));
    assert_eq!(too_short(plan(&env, &[a], down, false)), a);
    // Not held: a peer taken along with the corner would be turned by its far corner.
    let env = Env::new();
    let a = wall_at(&env, [5.0, -3.0], [5.0, 0.0]);
    let b = wall_at(&env, [2.0, 0.0], [5.0, 0.0]);
    wall_at(&env, [2.0, 0.0], [5.0, 3.0]);
    let end = Gesture::End {
        end: 1,
        to: [4.0, 2.5],
    };
    assert_eq!(too_short(plan(&env, &[a], end, true)), b);
}

#[test]
fn a_held_end_does_not_slide_past_the_end_of_its_carrier() {
    let env = Env::new();
    let carrier = wall_at(&env, [0.0, 0.0], [5.0, 5.0]);
    let stem = wall_at(&env, [2.0, 2.0], [2.0, 9.0]);
    let made = mv(&env, &[stem], [4.0, 0.0]).unwrap();
    // The carrier ends at (5, 5): the stem keeps its length and its corner opens.
    assert_eq!(line(&env, stem), ([6.0, 2.0], [6.0, 9.0]));
    assert_eq!(line(&env, carrier), ([0.0, 0.0], [5.0, 5.0]));
    assert_eq!(made["unjoined"].as_array().unwrap().len(), 1);
    // Within the carrier it still slides.
    env.document.undo().wait().unwrap();
    mv(&env, &[stem], [2.0, 0.0]).unwrap();
    near(wall(&env, stem).start, [4.0, 4.0]);
}

#[test]
fn a_wall_held_with_its_own_door_or_named_twice_is_one_held_wall() {
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    let door: ObjectId = env
        .run(
            "archbuilder.door.place",
            json!({"wall": a, "distance": 2.0}),
        )
        .unwrap()
        .value["insert"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let drag = Gesture::Move(Xform::Translate([0.7, -0.5]));
    for held in [vec![a, door], vec![a, a], vec![door, a]] {
        let ghost = plan(&env, &held, drag, false).unwrap();
        assert!(ghost.locked, "{held:?}");
        near(ghost.offset.unwrap(), [0.0, -0.5]);
    }
    // The command agrees with the plan.
    mv(&env, &[a, door], [0.7, -0.5]).unwrap();
    assert_eq!(line(&env, a), ([0.0, -0.5], [5.0, -0.5]));
}

#[test]
fn a_rider_that_stays_is_not_rewritten_and_a_pinned_door_that_keeps_its_place_refuses_nothing() {
    // The rider is drawn away from the wall, then toward it: the result is the same.
    for toward in [false, true] {
        let env = Env::new();
        let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
        let rider = if toward {
            wall_at(&env, [2.0, 3.0], [2.0, 0.0])
        } else {
            wall_at(&env, [2.0, 0.0], [2.0, 3.0])
        };
        let door: ObjectId = env
            .run(
                "archbuilder.door.place",
                json!({"wall": rider, "distance": 1.5}),
            )
            .unwrap()
            .value["insert"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        env.run("archbuilder.element.pin", json!({"objects": [door]}))
            .unwrap();
        let was = wall(&env, rider);
        // The end of A drags along A's own line, with odd numbers: the rider does not change.
        for x in [4.123_456_789, 6.987_654_321, 3.000_000_001] {
            let end = Gesture::End {
                end: 1,
                to: [x, 0.0],
            };
            let ghost = plan(&env, &[a], end, false).unwrap();
            assert_eq!(ghost.changes.len(), 1, "{toward} {x}");
            assert_eq!(ghost.kept, 0);
            move_end(&env, a, [x, 0.0], false).unwrap();
            assert_eq!(wall(&env, rider), was);
            undo(&env);
        }
        // A moves across: the rider follows, and its pinned door stands where it stood.
        let place = |env: &Env| {
            let s = env.snapshot();
            let item = &hosted(&s, rider)[0].1;
            wall(env, rider).point_at(item.distance)
        };
        let stood = place(&env);
        mv(&env, &[a], [0.0, -1.0]).unwrap();
        near(place(&env), stood);
        assert!((wall(&env, rider).length() - 4.0).abs() < 1e-9);
    }
}

#[test]
fn mirroring_a_joined_wall_names_no_corner_that_stays_closed() {
    let env = Env::new();
    let [a, b, _, d] = room_r(&env);
    let made = env
        .run(
            "archbuilder.modify.mirror",
            json!({"objects": [a], "axis": [[0.0, -1.0], [1.0, -1.0]], "keep": false}),
        )
        .unwrap()
        .value;
    // A lies on y = -2 now, B and D reach down to it: every corner is closed.
    near(wall(&env, b).start, [5.0, -2.0]);
    near(wall(&env, d).end, [0.0, -2.0]);
    assert!(made.get("unjoined").is_none(), "{made}");
    assert_eq!(made["reconnected"], 2);
}

#[test]
fn a_point_the_arc_goes_through_takes_the_plan_of_a_typed_radius() {
    let env = Env::new();
    let arc = half_circle(&env);
    let rider = wall_at(&env, [2.0, -2.0], [2.0, -5.0]);
    let door = json!({"wall": arc, "distance": std::f64::consts::PI, "width": 0.9});
    env.run("archbuilder.door.place", door).unwrap();
    let through = |y: f64| {
        let to = json!({"walls": [arc], "through": [2.0, y]});
        env.run("archbuilder.wall.set_arc", to).unwrap().value
    };
    let made = through(-1.0);
    near(wall(&env, rider).start, [2.0, -1.0]);
    assert!(made.get("unjoined").is_none(), "{made}");
    let at = hosted(&env.snapshot(), arc)[0].1.distance;
    assert!((at - wall(&env, arc).length() / 2.0).abs() < 1e-9);
    // On the chord the wall is straight, and the wall standing on it is still joined.
    through(0.0);
    assert!(!wall(&env, arc).is_arc());
    near(wall(&env, rider).start, [2.0, 0.0]);
    // A wall the new arc does not meet: its corner opens and it is named.
    undo(&env);
    undo(&env);
    let low = -std::f64::consts::SQRT_2;
    wall_at(&env, [0.585_786_437_626_905, low], [-3.0, low]);
    assert_eq!(through(-1.0)["unjoined"].as_array().unwrap().len(), 1);
}

#[test]
fn a_typed_radius_goes_through_the_plan() {
    let env = Env::new();
    let arc = half_circle(&env);
    // A wall standing on the lowest point of the arc, one beside the arc that it will not
    // reach, and a door in the middle of the arc.
    let rider = wall_at(&env, [2.0, -2.0], [2.0, -5.0]);
    env.run(
        "archbuilder.door.place",
        json!({"wall": arc, "distance": std::f64::consts::PI, "width": 0.9}),
    )
    .unwrap();
    let made = env
        .run(
            "archbuilder.wall.set_arc",
            json!({"walls": [arc], "radius": 4.0}),
        )
        .unwrap()
        .value;
    let flat = wall(&env, arc);
    assert_eq!((flat.start, flat.end), ([0.0, 0.0], [4.0, 0.0]));
    // The arc is flatter: its lowest point is 4 - sqrt(12) below the chord. The rider follows
    // along its own line, and the door is in the middle still.
    let low = -(4.0 - 12.0_f64.sqrt());
    near(wall(&env, rider).start, [2.0, low]);
    assert!(made.get("unjoined").is_none(), "{made}");
    let door = hosted(&env.snapshot(), arc)[0].1.distance;
    assert!((door - flat.length() / 2.0).abs() < 1e-9);
    undo(&env);
    // A wall on the arc that the new arc does not meet: its corner opens and it is named.
    let low = -std::f64::consts::SQRT_2;
    let aside = wall_at(&env, [0.585_786_437_626_905, low], [-3.0, low]);
    let made = env
        .run(
            "archbuilder.wall.set_arc",
            json!({"walls": [arc], "radius": 4.0}),
        )
        .unwrap()
        .value;
    assert_eq!(made["unjoined"].as_array().unwrap().len(), 1, "{made}");
    assert_eq!(wall(&env, aside).start[1], low);
    undo(&env);
    // A radius so large that the wall would be straight is refused, not taken silently.
    let before = env.dump();
    assert_eq!(
        env.run(
            "archbuilder.wall.set_arc",
            json!({"walls": [arc], "radius": 1.0e12})
        )
        .unwrap_err()
        .code(),
        "ab.cmd.arc_radius"
    );
    assert_eq!(env.dump(), before);
}

/// The fixture of the order test: lines by a fixed index.
const ORDERED: [([f64; 2], [f64; 2]); 9] = [
    ([0.0, 0.0], [5.0, 0.0]),
    ([5.0, 0.0], [5.0, 4.0]),
    ([5.0, 4.0], [0.0, 4.0]),
    ([0.0, 4.0], [0.0, 0.0]),
    ([3.0, 0.0], [3.0, 4.0]),
    ([3.0, 2.0], [5.0, 2.0]),
    ([5.0, 0.0], [8.0, 3.0]),
    ([5.0, 0.0], [8.0, 0.0]),
    ([0.0, 0.0], [-2.0, -2.0]),
];

/// What a plan does to the walls of [`ORDERED`], by index: the new lines, or the reason.
fn outcome(env: &Env, ids: &[ObjectId], held: usize, gesture: Gesture, toggled: bool) -> String {
    match plan(env, &[ids[held]], gesture, toggled) {
        Ok(ghost) => {
            let mut lines: Vec<String> = ghost
                .changes
                .iter()
                .map(|c| {
                    let k = ids.iter().position(|id| *id == c.wall).unwrap();
                    format!("{k}: {:?} {:?}", c.new.start, c.new.end)
                })
                .collect();
            lines.sort();
            let mut corners: Vec<String> = ghost
                .corners
                .iter()
                .map(|c| format!("{} {:?}", c.opens, c.at))
                .collect();
            corners.sort();
            format!("{lines:?} {corners:?} {} {:?}", ghost.kept, ghost.offset)
        }
        Err(reason) => std::mem::discriminant(&reason).pipe_debug(),
    }
}

trait PipeDebug {
    fn pipe_debug(&self) -> String;
}

impl<T: std::fmt::Debug> PipeDebug for T {
    fn pipe_debug(&self) -> String {
        format!("{self:?}")
    }
}

#[test]
fn a_plan_does_not_depend_on_the_order_the_walls_were_made_in() {
    let build = |order: &[usize]| {
        let env = Env::new();
        let mut ids = vec![None; ORDERED.len()];
        for &k in order {
            ids[k] = Some(wall_at(&env, ORDERED[k].0, ORDERED[k].1));
        }
        let ids: Vec<ObjectId> = ids.into_iter().map(Option::unwrap).collect();
        (env, ids)
    };
    let (forward, a) = build(&[0, 1, 2, 3, 4, 5, 6, 7, 8]);
    let (backward, b) = build(&[8, 7, 6, 5, 4, 3, 2, 1, 0]);
    let (mixed, c) = build(&[6, 1, 8, 0, 5, 3, 7, 2, 4]);
    let mut random = Random(121);
    for round in 0..400 {
        let held = random.below(ORDERED.len() as u64);
        let toggled = random.below(2) == 1;
        let to = [random.coordinate(), random.coordinate()];
        let gesture = match random.below(3) {
            0 => Gesture::End {
                end: random.below(2),
                to,
            },
            1 => Gesture::Move(Xform::Translate(to)),
            _ => Gesture::Length {
                fixed: random.below(2),
                length: to[0].abs() + 0.25,
            },
        };
        let first = outcome(&forward, &a, held, gesture, toggled);
        assert_eq!(
            first,
            outcome(&backward, &b, held, gesture, toggled),
            "round {round}"
        );
        assert_eq!(
            first,
            outcome(&mixed, &c, held, gesture, toggled),
            "round {round}"
        );
    }
}

// The findings of the second review of the plan function follow.

/// Every order in which `n` walls can be made.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    orders(n - 1)
        .into_iter()
        .flat_map(|rest| {
            (0..=rest.len()).map(move |at| {
                let mut order = rest.clone();
                order.insert(at, n - 1);
                order
            })
        })
        .collect()
}

/// The walls of `lines`, made in `order`; the identifiers in the order of `lines`.
fn made_in(env: &Env, lines: &[([f64; 2], [f64; 2])], order: &[usize]) -> Vec<ObjectId> {
    let mut ids = vec![None; lines.len()];
    for &k in order {
        ids[k] = Some(wall_at(env, lines[k].0, lines[k].1));
    }
    ids.into_iter().map(Option::unwrap).collect()
}

#[test]
fn a_wall_that_leaves_a_corner_has_the_doors_it_left_behind_checked() {
    // B and X continue each other at (0, 0); C comes into the corner, so B stops at C's face
    // and its door 0.5 m from the corner still fits. When X leaves, B and C make a corner of
    // two and the door is in it.
    let scene = || {
        let env = Env::new();
        let b = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
        let x = wall_at(&env, [0.0, 0.0], [-5.0, 0.0]);
        env.run(
            "archbuilder.door.place",
            json!({"wall": b, "distance": 0.5, "width": 0.9}),
        )
        .unwrap();
        let c = wall_at(&env, [0.0, -20.0], [0.0, -16.0]);
        move_by(&env, c, [0.0, 20.0], false).unwrap();
        (env, x)
    };
    let (env, x) = scene();
    let before = env.dump();
    let code = |r: arc_base::Result<Json>| r.unwrap_err().code().to_owned();
    assert_eq!(
        code(move_by(&env, x, [0.0, 30.0], true)),
        "ab.model.insert_outside"
    );
    assert_eq!(
        code(move_end(&env, x, [-5.0, 30.0], false)),
        "ab.model.insert_outside"
    );
    let turned = env
        .run(
            "archbuilder.modify.rotate",
            json!({"objects": [x], "base": [-5.0, 0.0], "angle": "90 deg", "leave_neighbors": true}),
        )
        .map(|o| o.value);
    assert_eq!(code(turned), "ab.model.insert_outside");
    let deleted = env
        .run("archbuilder.wall.delete", json!({"walls": [x]}))
        .map(|o| o.value);
    // A deletion says that it is the cause.
    assert_eq!(code(deleted), "ab.cmd.delete_unfits");
    assert_eq!(env.dump(), before);
    // The plan says the same before the command.
    let ghost = plan(
        &env,
        &[x],
        Gesture::Move(Xform::Translate([0.0, 30.0])),
        true,
    );
    assert!(
        matches!(ghost, Err(Impossible::Cut { .. } | Impossible::Rule(_))),
        "{ghost:?}"
    );
}

#[test]
fn a_door_is_not_placed_in_the_foot_of_a_wall_that_meets_its_host_at_a_flat_angle() {
    let env = Env::new();
    let host = wall_at(&env, [0.0, 0.0], [12.0, 0.0]);
    // A stem from (6, 0), 5 m long, 12 degrees below the host, its line on its exterior face.
    let turn = 12.0_f64.to_radians();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [6.0, 0.0], "end": [6.0 + 5.0 * turn.cos(), -5.0 * turn.sin()],
               "thickness": 0.2, "location_line": "exterior"}),
    )
    .unwrap();
    let placed = env.run(
        "archbuilder.door.place",
        json!({"wall": host, "distance": 5.1, "width": 0.9}),
    );
    assert_eq!(placed.unwrap_err().code(), "ab.model.insert_meets_wall");
}

#[test]
fn a_held_curved_wall_says_where_the_corner_of_the_held_walls_goes() {
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    env.run(
        "archbuilder.wall.set_arc",
        json!({"walls": [b], "bulge": 0.5}),
    )
    .unwrap();
    let arc = wall(&env, b);
    let circle = arc.arc().unwrap();
    let (center, radius) = (circle.center, circle.radius);
    let made = env
        .run(
            "archbuilder.wall.move_end",
            json!({"wall": a, "end": "end", "to": [5.5, 0.7], "with": [b]}),
        )
        .unwrap()
        .value;
    // Both ends are at the point of B's circle nearest to the pointer, and nothing opened.
    let corner = wall(&env, a).end;
    near(corner, wall(&env, b).start);
    assert!((corner[0] - 5.596).abs() < 1e-3 && (corner[1] - 0.638).abs() < 1e-3);
    let on_circle = (corner[0] - center[0]).hypot(corner[1] - center[1]) - radius;
    assert!(on_circle.abs() < 1e-9);
    assert!(made.get("unjoined").is_none(), "{made}");
    assert_eq!(wall(&env, b).end, [5.0, 4.0]);
    undo(&env);
    // Two curved walls end on two circles: the corner cannot go with both.
    env.run(
        "archbuilder.wall.set_arc",
        json!({"walls": [a], "bulge": 0.2}),
    )
    .unwrap();
    let both = env.run(
        "archbuilder.wall.move_end",
        json!({"wall": a, "end": "end", "to": [5.5, 0.7], "with": [b]}),
    );
    assert_eq!(both.unwrap_err().code(), "ab.cmd.corner_apart");
}

#[test]
fn a_corner_taken_along_gives_the_same_walls_in_every_creation_order() {
    // A's end, with B and C at it, goes to (1.5, 0); D joins the far ends of B and C and
    // follows both, shorter and never turned.
    let lines = [
        ([-4.0, 0.0], [0.0, 0.0]),
        ([0.0, 0.0], [4.0, 2.0]),
        ([0.0, 0.0], [4.0, 3.0]),
        ([4.0, 2.0], [4.0, 3.0]),
    ];
    for order in orders(4) {
        let env = Env::new();
        let ids = made_in(&env, &lines, &order);
        let made = move_end(&env, ids[0], [1.5, 0.0], true).unwrap();
        near(wall(&env, ids[3]).start, [4.0, 1.25]);
        near(wall(&env, ids[3]).end, [4.0, 1.875]);
        near(wall(&env, ids[1]).end, [4.0, 1.25]);
        near(wall(&env, ids[2]).end, [4.0, 1.875]);
        assert!(made.get("unjoined").is_none(), "{order:?}: {made}");
    }
}

#[test]
fn a_wall_that_would_end_past_the_held_wall_keeps_its_end_and_its_corner_opens() {
    // A (8,4)-(8,5) with B and C at its start and D at its end, moved by (-1, 0): the corners
    // with C and D shorten A to (7,3.4)-(7,4.2), which B's line meets only past its end.
    let lines = [
        ([8.0, 4.0], [8.0, 5.0]),
        ([3.0, 8.0], [8.0, 4.0]),
        ([3.0, 1.0], [8.0, 4.0]),
        ([3.0, 1.0], [8.0, 5.0]),
    ];
    for order in orders(4) {
        let env = Env::new();
        let ids = made_in(&env, &lines, &order);
        let made = mv(&env, &[ids[0]], [-1.0, 0.0]).unwrap();
        near(wall(&env, ids[0]).start, [7.0, 3.4]);
        near(wall(&env, ids[0]).end, [7.0, 4.2]);
        assert_eq!(wall(&env, ids[1]), {
            undo(&env);
            wall(&env, ids[1])
        });
        let names: Vec<&str> = made["unjoined"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Json::as_str)
            .collect();
        assert_eq!(names.len(), 1, "{order:?}: {made}");
    }
}

#[test]
fn smaller_findings_of_the_second_review() {
    // Two held walls must not come to lie on each other: the corner of two halves dragged past
    // the far end of the second lays it on the first.
    let env = Env::new();
    let (first, second) = split_halves(&env);
    let folded = env.run(
        "archbuilder.wall.move_end",
        json!({"wall": first, "end": "end", "to": [12.0, 0.0], "with": [second]}),
    );
    assert_eq!(folded.unwrap_err().code(), "ab.cmd.would_overlap");
    // An arc end dragged to where it is changes nothing and is no undo step.
    let env = Env::new();
    let arc = half_circle(&env);
    let stem = wall_at(&env, wall(&env, arc).end, [9.0, 9.0]);
    let before = env.dump();
    let ghost = plan(
        &env,
        &[arc],
        Gesture::End {
            end: 1,
            to: wall(&env, arc).end,
        },
        false,
    )
    .unwrap();
    assert!(ghost.changes.is_empty());
    move_end(&env, arc, wall(&env, arc).end, false).unwrap();
    assert_eq!(env.dump(), before);
    // A bulge that takes the arc away from a wall standing on it names that wall.
    let made = env
        .run(
            "archbuilder.wall.set_arc",
            json!({"walls": [arc], "bulge": 0.3}),
        )
        .unwrap()
        .value;
    assert!(made.get("unjoined").is_none(), "its end stays: {made}");
    let rider = wall_at(&env, wall(&env, arc).middle(), [20.0, 20.0]);
    let made = env
        .run(
            "archbuilder.wall.set_arc",
            json!({"walls": [arc], "bulge": 0.6}),
        )
        .unwrap()
        .value;
    assert_eq!(made["unjoined"].as_array().unwrap().len(), 1, "{made}");
    let _ = (stem, rider);
}

#[test]
fn an_end_that_leaves_one_wall_for_another_opens_the_one_corner_and_closes_the_other() {
    // A's end at B's start; C lies 1 m further along A's line. A's end dragged onto C's start.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    let c = wall_at(&env, [6.0, 0.0], [6.0, -4.0]);
    let ghost = plan(
        &env,
        &[a],
        Gesture::End {
            end: 1,
            to: [6.0, 0.0],
        },
        false,
    )
    .unwrap();
    let opened: Vec<[ObjectId; 2]> = ghost
        .corners
        .iter()
        .filter(|k| k.opens)
        .map(|k| k.walls)
        .collect();
    let closed: Vec<[ObjectId; 2]> = ghost
        .corners
        .iter()
        .filter(|k| !k.opens)
        .map(|k| k.walls)
        .collect();
    // B's end now lies on A's body, so A and B still meet; A and C meet anew.
    assert!(
        opened.is_empty() || opened == [[a.min(b), a.max(b)]],
        "{opened:?}"
    );
    assert_eq!(closed, [[a.min(c), a.max(c)]]);
}

#[test]
fn the_open_corners_of_touched_walls_are_those_of_the_whole_search() {
    use archbuilder_model::join::{open_corners, open_corners_with};
    // Walls with ends a little apart, on each other and far from each other.
    let mut seed = 7_u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        f64::from(u32::try_from(seed >> 40).unwrap() % 41) * 0.25
    };
    let env = Env::new();
    let template = wall(&env, wall_at(&env, [0.0, 0.0], [1.0, 0.0]));
    let walls: Vec<Wall> = (0..120)
        .map(|_| {
            let start = [next(), next()];
            Wall {
                start,
                end: [start[0] + next() - 5.0, start[1] + next() - 5.0],
                ..template
            }
        })
        .collect();
    let all = open_corners(&walls);
    assert!(all.len() > 5, "{}", all.len());
    for of in [vec![], vec![3], vec![0, 17, 44, 119], (0..120).collect()] {
        let expected: Vec<(usize, usize)> = all
            .iter()
            .copied()
            .filter(|(i, j)| of.contains(i) || of.contains(j))
            .collect();
        assert_eq!(open_corners_with(&walls, &of), expected);
    }
}

// The fault found in the third review: a follower that would come out turned end for end stays,
// and the held wall must not have gone to a corner with it.

#[test]
fn a_held_wall_does_not_go_to_a_corner_with_a_neighbor_that_cannot_follow() {
    // A room with a chamfer: moving A up by 1.5 m would put B's start past its end.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [6.0, 1.0]);
    let c = wall_at(&env, [6.0, 1.0], [6.0, 5.0]);
    let d = wall_at(&env, [0.0, 5.0], [0.0, 0.0]);
    let (b0, c0) = (line(&env, b), line(&env, c));
    let moved = move_by(&env, a, [0.0, 1.5], false).unwrap();
    // A keeps its length, B and C stay, D follows at the other corner, and the corner with B
    // is said to have opened.
    near(line(&env, a).0, [0.0, 1.5]);
    near(line(&env, a).1, [5.0, 1.5]);
    assert_eq!(line(&env, b), b0);
    assert_eq!(line(&env, c), c0);
    near(line(&env, d).1, [0.0, 1.5]);
    assert_eq!(moved["unjoined"].as_array().unwrap().len(), 1, "{moved}");

    // Farther than the chamfer reaches: A was stretched to 8 m.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [6.0, 1.0]);
    let b0 = line(&env, b);
    move_by(&env, a, [0.0, 3.0], false).unwrap();
    near(line(&env, a).0, [0.0, 3.0]);
    near(line(&env, a).1, [5.0, 3.0]);
    assert_eq!(line(&env, b), b0);

    // A neighbor that leans back over A: A was shortened to 2 m.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    let b = wall_at(&env, [5.0, 0.0], [4.0, 1.0]);
    let d = wall_at(&env, [0.0, 0.0], [0.0, 9.0]);
    let b0 = line(&env, b);
    move_by(&env, a, [0.0, 3.0], false).unwrap();
    near(line(&env, a).0, [0.0, 3.0]);
    near(line(&env, a).1, [5.0, 3.0]);
    assert_eq!(line(&env, b), b0);
    near(line(&env, d).0, [0.0, 3.0]);
}

#[test]
fn a_corner_taken_along_does_not_stretch_a_wall_to_a_neighbor_that_cannot_follow() {
    let env = Env::new();
    let a = wall_at(&env, [-4.0, 0.0], [0.0, 0.0]);
    let b = wall_at(&env, [0.0, 0.0], [4.0, 0.1]);
    let c = wall_at(&env, [4.0, 0.1], [5.0, 1.0]);
    let c0 = line(&env, c);
    move_end(&env, a, [0.0, 1.5], true).unwrap();
    // B goes with the corner; C would be turned end for end and stays, so B is not stretched
    // along C's line.
    near(line(&env, a).1, [0.0, 1.5]);
    near(line(&env, b).0, [0.0, 1.5]);
    let end = line(&env, b).1;
    assert!(
        (end[0] - 3.96).abs() < 0.01 && (end[1] - 1.60).abs() < 0.01,
        "{end:?}"
    );
    assert_eq!(line(&env, c), c0);
}

#[test]
fn a_deletion_refused_for_a_door_in_another_wall_names_the_deletion_as_the_cause() {
    // Three walls at one point: while the third is there, the first ends square and its door
    // fits up to the end. Without the third the first makes a corner with the second, and the
    // door would no longer fit.
    let env = Env::new();
    let a = wall_at(&env, [0.0, 0.0], [5.0, 0.0]);
    wall_at(&env, [5.0, 0.0], [5.0, 4.0]);
    let y = wall_at(&env, [5.0, 0.0], [10.0, 0.0]);
    env.run(
        "archbuilder.door.place",
        json!({"wall": a, "distance": 4.45}),
    )
    .unwrap();
    let before = env.dump();
    let refused = env
        .run("archbuilder.wall.delete", json!({"walls": [y]}))
        .unwrap_err();
    // Still refused, and nothing changes; the text names the wall that was to be deleted, the
    // door and the wall of the door.
    assert_eq!(refused.code(), "ab.cmd.delete_unfits");
    let arg = |name: &str| format!("{:?}", refused.arguments().get(name));
    assert!(arg("deleted").contains("Wall 3"), "{}", arg("deleted"));
    assert!(arg("name").contains("Door 1") && arg("wall").contains("Wall 1"));
    assert_eq!(env.dump(), before);
}

// From the fourth check.

#[test]
fn held_walls_move_the_same_way_in_every_order_of_selection() {
    // K carries C, and H rests on C; K and H move together. H's foot must be looked at when C
    // has followed K, whichever of the two was selected first.
    for first_k in [true, false] {
        let env = Env::new();
        let k = wall_at(&env, [0.0, 0.0], [10.0, 0.0]);
        wall_at(&env, [5.0, 0.0], [9.0, 4.0]);
        let h = wall_at(&env, [5.5, 0.5], [5.5, 4.0]);
        let held = if first_k { [k, h] } else { [h, k] };
        env.run(
            "archbuilder.modify.move",
            json!({"objects": held, "displacement": [0.0, 1.0]}),
        )
        .unwrap();
        near(line(&env, h).0, [5.5, 1.5]);
        near(line(&env, h).1, [5.5, 5.0]);
        near(line(&env, k).0, [0.0, 1.0]);
    }
}

#[test]
fn a_chain_of_followers_that_cannot_follow_needs_as_many_rounds_as_it_is_long() {
    // A zigzag of ten held walls, each 4.243 m long, with a short wall from a point on one to
    // the end of the next. Moved together, each short wall would be turned end for end, and
    // each is found only when the one before it has been left out: a limit of eight rounds
    // left the ninth and tenth held walls 3.84 m long.
    let env = Env::new();
    let thin = |a: [f64; 2], b: [f64; 2]| -> ObjectId {
        env.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "thickness": 0.05}),
        )
        .unwrap()
        .value["wall"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    };
    let n = 10;
    let mut e = [0.0, 0.0];
    let mut held_lines = Vec::new();
    let mut followers = vec![(e, [e[0] - 0.2, e[1] + 0.4])];
    for k in 0..n {
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        held_lines.push(([e[0] - 3.0 * s, e[1] - 3.0], e));
        if k + 1 == n {
            break;
        }
        let f = [e[0] - 0.8 * s, e[1] - 0.8];
        let c = [f[0] + 0.2 * s, f[1] + 0.5];
        followers.push((f, c));
        e = c;
    }
    // The held walls first, then the followers.
    let held: Vec<ObjectId> = held_lines.iter().map(|(a, b)| thin(*a, *b)).collect();
    for (a, b) in followers {
        thin(a, b);
    }
    env.run(
        "archbuilder.modify.move",
        json!({"objects": held, "displacement": [0.0, 1.0]}),
    )
    .unwrap();
    for (k, id) in held.iter().enumerate() {
        let length = wall(&env, *id).length();
        assert!(
            (length - 18.0_f64.sqrt()).abs() < 1e-9,
            "held wall {k}: {length}"
        );
    }
}
