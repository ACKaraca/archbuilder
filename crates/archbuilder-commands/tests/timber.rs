//! Frames of roofs and walls: where their members lie, that they do not run through each other,
//! and the cut list.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::framing::{self, Piece, Role};
use archbuilder_model::schedule::{Category, Schedule, table};
use archbuilder_model::{roof, spatial, structural, timber, types};
use common::Env;
use serde_json::{Value, json};

/// A member as a box: its middle, its axes and half its sizes.
struct Block {
    at: arc_base::math::Point3,
    axes: [arc_base::math::Vector3; 3],
    half: [f64; 3],
}

fn block(s: &Snapshot, p: &Piece) -> Block {
    let body = framing::piece_body(s, p).unwrap();
    let section = structural::section(s, p.section).unwrap();
    let (a, b, u) = body.frame;
    let w = (b - a) / (b - a).norm();
    Block {
        at: a + (b - a) / 2.0,
        axes: [w, u, w.cross(&u)],
        half: [
            (b - a).norm() / 2.0,
            section.width / 2.0,
            section.depth / 2.0,
        ],
    }
}

/// How deep two boxes lie in each other, by the axes that may separate them.
fn depth(a: &Block, b: &Block) -> f64 {
    let d = b.at - a.at;
    let mut axes: Vec<_> = a.axes.iter().chain(&b.axes).copied().collect();
    for x in &a.axes {
        for y in &b.axes {
            let c = x.cross(y);
            if c.norm() > 1.0e-6 {
                axes.push(c / c.norm());
            }
        }
    }
    let reach = |k: &Block, n: &arc_base::math::Vector3| {
        (0..3)
            .map(|i| k.half[i] * k.axes[i].dot(n).abs())
            .sum::<f64>()
    };
    axes.iter()
        .map(|n| reach(a, n) + reach(b, n) - d.dot(n).abs())
        .fold(f64::MAX, f64::min)
}

fn collide(s: &Snapshot, pieces: &[Piece]) {
    let blocks: Vec<Block> = pieces.iter().map(|p| block(s, p)).collect();
    for i in 0..blocks.len() {
        for k in i + 1..blocks.len() {
            let deep = depth(&blocks[i], &blocks[k]);
            assert!(
                deep < 0.003,
                "{deep:.3} m: {:?} and {:?}",
                pieces[i],
                pieces[k]
            );
        }
    }
}

fn pieces(s: &Snapshot, id: ObjectId) -> Vec<Piece> {
    framing::pieces(s, &spatial::get(s, id).unwrap())
}

fn count(pieces: &[Piece], role: Role) -> usize {
    pieces.iter().filter(|p| p.role == role).count()
}

struct House {
    env: Env,
    walls: Vec<Value>,
    roof: Value,
}

/// Four walls of 10 by 6 m under a gable roof of 30°.
fn house() -> House {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    let walls: Vec<Value> = (0..4)
        .map(|k| {
            run(
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
            )["wall"]
                .clone()
        })
        .collect();
    let roof = run(
        "archbuilder.roof.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "gables": [1, 3],
               "slope": "30 deg", "overhang": 0.5, "base_offset": 3.0}),
    )["roof"]
        .clone();
    House { env, walls, roof }
}

fn id(v: &Value) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

#[test]
fn a_roof_gets_rafters_under_it_and_around_its_opening() {
    let h = house();
    let run = |id: &str, p: Value| h.env.run(id, p).unwrap().value;
    let set = |p: Value| {
        let mut p = p;
        p["hosts"] = json!([h.roof]);
        id(&run("archbuilder.frame.set", p)["frames"][0])
    };
    let frame = set(json!({}));
    let s = h.env.snapshot();
    let made = pieces(&s, frame);
    // 11 m along the eaves at no more than 0.6 m: 20 pairs, and one ridge beam.
    assert_eq!(count(&made, Role::Rafter), 40);
    assert_eq!(count(&made, Role::Ridge), 1);
    collide(&s, &made);
    let surface = roof::Derived::of(&s, &spatial::get(&s, id(&h.roof)).unwrap())
        .unwrap()
        .surface;
    for p in made.iter().filter(|p| p.role == Role::Rafter) {
        for end in [p.from, p.to] {
            let under = surface.eave_at([end.x, end.y]).unwrap() - end.z;
            let half = 0.075 / 30.0_f64.to_radians().cos();
            assert!((under - half).abs() < 1.0e-6, "{under} is not {half}");
        }
    }

    // Purlins with posts, around an opening in one slope.
    run(
        "archbuilder.vertical_opening.create",
        json!({"host": h.roof, "points": [[4.0, 1.0], [5.2, 1.0], [5.2, 2.0], [4.0, 2.0]]}),
    );
    assert_eq!(set(json!({"purlins": 2.0, "posts": 2.5})), frame);
    let s = h.env.snapshot();
    let made = pieces(&s, frame);
    collide(&s, &made);
    assert_eq!(count(&made, Role::Header), 2);
    assert!(count(&made, Role::Rafter) > 40);
    // Rows over both walls and one between each and the ridge, one of them cut by the opening.
    assert_eq!(count(&made, Role::Purlin), 5);
    let posts: Vec<&Piece> = made.iter().filter(|p| p.role == Role::Post).collect();
    assert!(posts.iter().all(|p| (p.from.z - 3.0).abs() < 1.0e-6));
    assert!(posts.len() >= 15, "{}", posts.len());

    // One undo takes the change of the rules back, and the roof takes its frame with it.
    h.env.document.undo().wait().unwrap();
    assert_eq!(count(&pieces(&h.env.snapshot(), frame), Role::Purlin), 0);
    run(
        "archbuilder.frame.set",
        json!({"hosts": [h.roof], "remove": true}),
    );
    assert!(spatial::get(&h.env.snapshot(), frame).is_none());
    set(json!({}));
    let invocation = arc_command::Invocation {
        selection: vec![id(&h.roof)],
        ..arc_command::Invocation::new("archbuilder.object.delete", json!({}))
    };
    arc_command::Invoker::new(&h.env.registry)
        .invoke(&h.env.document, &h.env.session, invocation)
        .unwrap();
    assert!(spatial::objects(&h.env.snapshot(), types::BEAM_SYSTEM).is_empty());
}

#[test]
fn walls_get_studs_around_their_openings_and_meet_at_corners() {
    let h = house();
    let run = |id: &str, p: Value| h.env.run(id, p).unwrap().value;
    run(
        "archbuilder.door.place",
        json!({"wall": h.walls[1], "distance": 3.0, "width": 1.0, "height": 2.1}),
    );
    run(
        "archbuilder.window.place",
        json!({"wall": h.walls[1], "distance": 7.0, "width": 1.6, "height": 1.2, "sill": 0.9}),
    );
    run(
        "archbuilder.wall.attach_top",
        json!({"walls": h.walls, "target": h.roof}),
    );
    let frames = run(
        "archbuilder.frame.set",
        json!({"hosts": h.walls, "noggings": 1.3}),
    )["frames"]
        .clone();
    let s = h.env.snapshot();
    let of = |k: usize| pieces(&s, id(&frames[k]));
    let all: Vec<Piece> = (0..4).flat_map(of).collect();
    collide(&s, &all);
    let front = of(1);
    assert_eq!(count(&front, Role::Header), 2);
    // Two plates on top, the floor plate in two parts beside the door and one under the window.
    assert_eq!(count(&front, Role::Plate), 5);
    // A gable end: its plates follow both slopes and its studs grow toward the middle.
    let gable = of(0);
    assert_eq!(count(&gable, Role::Plate), 5);
    let highest = gable
        .iter()
        .filter(|p| p.role == Role::Stud)
        .map(|p| p.to.z)
        .fold(0.0, f64::max);
    assert!(highest > 4.4 && highest < 4.8, "{highest}");

    let t = table(&s, &Schedule::new("T", Category::MemberCuts)).unwrap();
    assert!(t.rows.len() > 8);
    let total: usize = timber::cuts(&s).iter().map(|c| c.count).sum();
    assert_eq!(total, all.len());
}

#[test]
fn floors_lie_on_slab_units_sheets_or_joists() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let floor = run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]], "thickness": 0.1}),
    )["floor"]
        .clone();
    let set = |p: Value| {
        let mut p = p;
        p["hosts"] = json!([floor]);
        let frame = id(&run("archbuilder.frame.set", p)["frames"][0]);
        let s = env.snapshot();
        let object = spatial::get(&s, frame).unwrap();
        (framing::pieces(&s, &object), timber::fill(&s, &object), s)
    };
    // Eight units of 1.2 m the short way, and the 0.4 m left over filled with concrete.
    let (units, fill, s) = set(json!({"tight": true}));
    assert_eq!(units.len(), 8);
    assert!(units.iter().all(|p| p.role == Role::Plank));
    assert!(units.iter().all(|p| (p.from.z + 0.2).abs() < 1.0e-9));
    assert!((fill.unwrap() - 0.4 * 6.0 * 0.2).abs() < 1.0e-6);
    collide(&s, &units);
    // A unit is lighter than a full one by its holes.
    let unit = framing::piece_body(&s, &units[0]).unwrap();
    assert!(unit.volume > 0.4 * 6.0 * 1.2 * 0.2 && unit.volume < 0.8 * 6.0 * 1.2 * 0.2);

    // Eleven sheets of 0.915 m lap to cover 10 m, each cut in two.
    let (sheets, _, s) = set(json!({"tight": true, "section": "TR55x915x0.8x183", "longest": 4.0}));
    assert_eq!(sheets.len(), 22);
    let mass = framing::piece_body(&s, &sheets[0]).unwrap().mass() / (3.0 * 0.915);
    assert!((6.0..9.0).contains(&mass), "{mass} kg/m²");

    let (joists, fill, _) = set(json!({"spacing": 0.4}));
    assert!(joists.len() == 26 && fill.is_none());
    assert!(
        joists
            .iter()
            .all(|p| p.role == Role::Joist && (p.from.z + 0.1).abs() < 1.0e-9)
    );
}
