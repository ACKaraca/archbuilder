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
fn the_cost_of_a_plan_on_a_storey_of_840_walls() {
    // A 20 by 20 grid of rooms in pieces of one meter. Run in release:
    // `cargo test --release -p archbuilder-commands --test meet -- --ignored --nocapture`.
    let env = Env::new();
    let mut first = None;
    for i in 0..=20 {
        for k in 0..20 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            let id = wall_at(&env, [a, c], [b, c]);
            wall_at(&env, [c, a], [c, b]);
            first.get_or_insert(id);
        }
    }
    let held = [first.unwrap()];
    let started = std::time::Instant::now();
    for round in 0..50 {
        let to = [1.0, 0.01 * f64::from(round) + 0.1];
        let end = Gesture::End { end: 1, to };
        let _ = plan(&env, &held, end, round % 2 == 0);
        let drag = Gesture::Move(Xform::Translate([0.0, -0.01 * f64::from(round) - 0.1]));
        let _ = plan(&env, &held, drag, false);
    }
    println!("one plan: {:?}", started.elapsed() / 100);
}
