//! A published plan, laid under an empty storey, becomes the building it was drawn from.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

#[path = "../../../crates/archbuilder-assist/tests/common/mod.rs"]
mod common;

use arc_base::{Cancel, ObjectId};
use arc_command::roots::Roots;
use arc_command::{Permission, Session, Surface};
use arc_doc::Snapshot;
use archbuilder_assist::Brief;
use archbuilder_assist::agent::Outcome;
use archbuilder_assist::agent::traced::{Tracing, from_underlay};
use archbuilder_io::publish_dxf::{DxfOptions, Target, publish_dxf};
use archbuilder_model::insert::Insert;
use archbuilder_model::recognize::Meaning;
use archbuilder_model::types::{DOOR, FLOOR, WALL, WINDOW};
use archbuilder_model::wall::Wall;
use archbuilder_model::{room, spatial, view};
use serde_json::json;

fn storey(snapshot: &Snapshot, k: usize) -> ObjectId {
    spatial::storeys(snapshot, spatial::buildings(snapshot)[0].id)[k]
        .storey
        .id
}

/// Lays `dxf` under the lowest storey of a new project and reads it.
fn traced(name: &str, dxf: &[u8], meanings: &[(&str, Meaning)]) -> arc_base::Result<Outcome> {
    let dir = std::env::temp_dir().join(format!("archbuilder-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("plan.dxf");
    std::fs::write(&path, dxf).unwrap();
    let mut env = common::env();
    archbuilder_io::register(&mut env.registry).unwrap();
    env.session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileRead],
    );
    env.session.roots = Roots::new([&dir], [&dir]).unwrap();
    env.call("archbuilder.project.new", json!({}));
    let laid = env.call(
        "archbuilder.underlay.add",
        json!({"path": path.to_str().unwrap()}),
    );
    std::fs::remove_dir_all(&dir).unwrap();
    let snapshot = env.document.snapshot();
    let ask = Tracing {
        underlay: laid["underlay"].as_str().unwrap().parse().unwrap(),
        storey: storey(&snapshot, 0),
        meanings: meanings
            .iter()
            .map(|(l, m)| ((*l).to_owned(), *m))
            .collect(),
    };
    let registry = archbuilder_commands::registry().unwrap();
    from_underlay(&registry, &snapshot, &ask, "en", 1, &Cancel::new(), None)
}

/// What stands on a storey, without what a plan does not show.
#[derive(Debug, PartialEq)]
struct Storey {
    /// The thicknesses in centimeters.
    walls: Vec<String>,
    /// The widths in centimeters, and where the leaf swings from and to.
    doors: Vec<String>,
    windows: Vec<String>,
    /// The names and numbers, and the areas in tenths of a square meter.
    rooms: Vec<String>,
}

impl Storey {
    fn of(snapshot: &Snapshot, storey: ObjectId) -> Self {
        let walls = spatial::children(snapshot, WALL, storey);
        let on = |kind| {
            let mut all: Vec<String> = spatial::objects(snapshot, kind)
                .iter()
                .filter_map(|o| {
                    let wall = walls.iter().find(|w| Some(w.id) == o.header.owner)?;
                    let wall = Wall::of(snapshot, wall)?;
                    let i = Insert::of(snapshot, o)?;
                    let length = wall.length();
                    let u = [0, 1].map(|k| (wall.end[k] - wall.start[k]) / length);
                    // Toward the middle of the wall's body, which its line need not be.
                    let body = wall.extent();
                    let off = (body.0 + body.1) / 2.0;
                    let at = |x: f64, y: f64| {
                        let p = [
                            wall.start[0] + u[0] * x - u[1] * y,
                            wall.start[1] + u[1] * x + u[0] * y,
                        ];
                        format!("{:.0},{:.0}", p[0] * 20.0, p[1] * 20.0)
                    };
                    let facing = i.facing == archbuilder_model::insert::Facing::Exterior;
                    let side = if facing { 1.0 } else { -1.0 };
                    let mut out = format!("{:.0} at {}", i.width * 100.0, at(i.distance, off));
                    if kind == DOOR && i.width < 1.2 {
                        let hinge = i.distance + i.hinge_direction() * i.width / 2.0;
                        let leaf = at(hinge, off + side * i.width);
                        out = format!("{out}, open at {leaf}");
                    }
                    Some(out)
                })
                .collect();
            all.sort();
            all
        };
        let mut thick: Vec<String> = walls
            .iter()
            .map(|w| format!("{:.0}", Wall::of(snapshot, w).unwrap().thickness * 100.0))
            .collect();
        thick.sort();
        let mut rooms: Vec<String> = room::of_storey(snapshot, storey)
            .iter()
            .map(|e| {
                let (name, number) = (&e.room.name, e.room.number.as_deref().unwrap_or(""));
                format!("{name:?} {number} {:.1}", e.area().unwrap_or(0.0))
            })
            .collect();
        rooms.sort();
        Self {
            walls: thick,
            doors: on(DOOR),
            windows: on(WINDOW),
            rooms,
        }
    }
}

fn plan_of(brief: &str) -> (Storey, String) {
    let brief: Brief = serde_json::from_str(brief).unwrap();
    let env = common::built(&brief);
    let source = env.document.snapshot();
    let ground = storey(&source, 0);
    let options = DxfOptions {
        target: Target::Plan(view::of_storey(&source, ground)[0].id),
        language: "en".into(),
        pictures: None,
    };
    let dxf = publish_dxf(&source, &options).unwrap();
    let text = String::from_utf8(dxf.bytes).unwrap();
    (Storey::of(&source, ground), text)
}

#[test]
fn the_plan_of_a_house_becomes_its_walls_openings_and_rooms() {
    let (want, dxf) = plan_of(r#"{"building_type":"house","storeys":2,"bedrooms":3}"#);
    assert!(want.walls.len() > 6 && want.doors.len() > 4 && want.rooms.len() > 3);
    let outcome = traced("traced", dxf.as_bytes(), &[]).unwrap();
    let after = outcome.preview.as_ref().unwrap();
    assert_eq!(
        Storey::of(after, storey(after, 0)),
        want,
        "{}",
        outcome.answer
    );
    assert_eq!(spatial::objects(after, FLOOR).len(), 1);
    assert!(outcome.proposal.is_some());

    // The same lines on layers without a meaning.
    let mut plain = dxf;
    for (k, layer) in ["A-WALL", "A-DOOR", "A-WINDOW", "A-ROOM", "A-ANNO"]
        .iter()
        .enumerate()
    {
        plain = plain.replace(layer, &format!("L{k}"));
    }
    let outcome = traced("traced-plain", plain.as_bytes(), &[]).unwrap();
    let after = outcome.preview.as_ref().unwrap();
    let got = Storey::of(after, storey(after, 0));
    assert_eq!((&got.walls, &got.rooms), (&want.walls, &want.rooms));
    // A sliding door without a layer of its own looks like a window.
    assert_eq!(
        got.doors.len() + got.windows.len(),
        want.doors.len() + want.windows.len(),
    );
    assert!(outcome.answer.contains("L0"), "{}", outcome.answer);
    let chosen = [
        ("L0", Meaning::Wall),
        ("L1", Meaning::Door),
        ("L2", Meaning::Window),
        ("L3", Meaning::Name),
    ];
    let outcome = traced("traced-chosen", plain.as_bytes(), &chosen).unwrap();
    let after = outcome.preview.as_ref().unwrap();
    assert_eq!(Storey::of(after, storey(after, 0)), want);
}

/// The corridors of a school run past gaps and corners that must keep its rooms apart.
#[test]
fn the_rooms_of_a_school_stay_apart() {
    let (want, dxf) = plan_of(r#"{"building_type":"school","storeys":2,"seed":1}"#);
    let outcome = traced("traced-school", dxf.as_bytes(), &[]).unwrap();
    let after = outcome.preview.as_ref().unwrap();
    let got = Storey::of(after, storey(after, 0));
    let doors = |s: &Storey| -> Vec<String> {
        let width = |d: &String| d.split(" at ").next().map(str::to_owned);
        s.doors.iter().filter_map(width).collect()
    };
    assert_eq!((&got.walls, doors(&got)), (&want.walls, doors(&want)));
    // A plan writes no name in a room that has no space for it.
    let area = |r: &String| r.rsplit(' ').next().map(str::to_owned);
    let mut areas: Vec<_> = got.rooms.iter().map(area).collect();
    for room in &want.rooms {
        let at = areas.iter().position(|a| *a == area(room));
        areas.swap_remove(at.unwrap_or_else(|| panic!("{room}: {:?}", got.rooms)));
    }
}
