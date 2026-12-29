//! A published plan, laid under an empty storey, becomes the building it was drawn from.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_precision_loss,
    reason = "test code"
)]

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
use archbuilder_model::types::{COMPONENT, DOOR, FLOOR, STAIR, WALL, WINDOW};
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
        storeys: true,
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

/// A drawing file written by hand: its blocks and its entities as group codes.
#[derive(Default)]
struct Dxf(String);

impl Dxf {
    fn put(&mut self, codes: &[(u32, &str)]) {
        for (code, value) in codes {
            self.0 += &format!("{code}\n{value}\n");
        }
    }

    fn line(&mut self, layer: &str, a: [f64; 2], b: [f64; 2]) {
        let v = [a[0], a[1], b[0], b[1]].map(|v| format!("{v:.6}"));
        self.put(&[(0, "LINE"), (8, layer)]);
        self.put(&[(10, &v[0]), (20, &v[1]), (30, "0.0")]);
        self.put(&[(11, &v[2]), (21, &v[3]), (31, "0.0")]);
    }

    fn arc(&mut self, layer: &str, at: [f64; 2], r: f64, from: f64, to: f64) {
        let v = [at[0], at[1], r, from, to].map(|v| format!("{v:.6}"));
        self.put(&[(0, "ARC"), (8, layer), (10, &v[0]), (20, &v[1])]);
        self.put(&[(30, "0.0"), (40, &v[2]), (50, &v[3]), (51, &v[4])]);
    }

    fn insert(&mut self, block: &str, at: [f64; 2], turn: f64) {
        let v = [at[0], at[1], turn].map(|v| format!("{v:.6}"));
        self.put(&[(0, "INSERT"), (8, "0"), (2, block)]);
        self.put(&[(10, &v[0]), (20, &v[1]), (30, "0.0"), (50, &v[2])]);
    }

    fn text(&mut self, at: [f64; 2], text: &str) {
        let v = at.map(|v| format!("{v:.6}"));
        self.put(&[(0, "TEXT"), (8, "YAZI"), (10, &v[0]), (20, &v[1])]);
        self.put(&[(30, "0.0"), (40, "0.2"), (1, text)]);
    }

    /// A house of 8 m by 6 m whose east side is a half circle, with a stair along the north wall,
    /// its corner at `o`.
    fn plan(&mut self, o: [f64; 2]) {
        let p = |x: f64, y: f64| [o[0] + x, o[1] + y];
        for (a, b) in [
            (p(8.0, 0.0), p(0.0, 0.0)),
            (p(0.0, 0.0), p(0.0, 6.0)),
            (p(0.0, 6.0), p(8.0, 6.0)),
            (p(8.0, 0.2), p(0.2, 0.2)),
            (p(0.2, 0.2), p(0.2, 5.8)),
            (p(0.2, 5.8), p(8.0, 5.8)),
        ] {
            self.line("DUVAR", a, b);
        }
        for r in [3.0, 2.8] {
            self.arc("DUVAR", p(8.0, 3.0), r, 270.0, 90.0);
        }
        for k in 0..17 {
            let x = 1.0 + 0.28 * f64::from(k);
            self.line("MERDIVEN", p(x, 4.7), p(x, 5.8));
        }
        self.line("MERDIVEN", p(0.9, 5.25), p(5.6, 5.25));
        self.line("MERDIVEN", p(5.6, 5.25), p(5.4, 5.15));
        self.line("MERDIVEN", p(5.6, 5.25), p(5.4, 5.35));
        self.insert("YATAK_CIFT", p(2.0, 0.2), 180.0);
    }

    fn file(self) -> String {
        let mut out = Self::default();
        out.put(&[
            (0, "SECTION"),
            (2, "HEADER"),
            (9, "$ACADVER"),
            (1, "AC1009"),
        ]);
        out.put(&[(9, "$INSUNITS"), (70, "6"), (0, "ENDSEC")]);
        out.put(&[(0, "SECTION"), (2, "BLOCKS"), (0, "BLOCK"), (8, "0")]);
        out.put(&[(2, "YATAK_CIFT"), (70, "0"), (10, "0.0"), (20, "0.0")]);
        // Its back is at the insertion point, up the block.
        let c = [[-0.8, 0.0], [0.8, 0.0], [0.8, -2.0], [-0.8, -2.0]];
        for k in 0..4 {
            out.line("0", c[k], c[(k + 1) % 4]);
        }
        out.put(&[(0, "ENDBLK"), (8, "0"), (0, "ENDSEC")]);
        out.put(&[(0, "SECTION"), (2, "ENTITIES")]);
        out.0 += &self.0;
        out.put(&[(0, "ENDSEC"), (0, "EOF")]);
        out.0
    }
}

/// Three plans beside each other become three storeys over each other.
#[test]
fn the_plans_of_a_drawing_become_storeys() {
    let mut dxf = Dxf::default();
    for (k, (title, level)) in [
        ("BODRUM KAT PLANI", "-2.80"),
        ("ZEMIN KAT PLANI", "+0.00"),
        ("1. KAT PLANI", "+3.20"),
    ]
    .into_iter()
    .enumerate()
    {
        let at = [100.0 + 25.0 * k as f64, 50.0];
        dxf.plan(at);
        dxf.text([at[0] + 2.0, at[1] - 2.0], title);
        dxf.text([at[0] + 6.0, at[1] + 2.0], level);
    }
    let outcome = traced("traced-storeys", dxf.file().as_bytes(), &[]).unwrap();
    let after = outcome.preview.as_ref().unwrap();
    let all = spatial::storeys(after, spatial::buildings(after)[0].id);
    let heights: Vec<f64> = all.iter().take(3).map(|s| s.elevation()).collect();
    assert_eq!(heights, [-2.8, 0.0, 3.2], "{}", outcome.answer);
    for s in all.iter().take(3) {
        let walls = spatial::children(after, WALL, s.storey.id);
        let walls: Vec<Wall> = walls.iter().filter_map(|w| Wall::of(after, w)).collect();
        assert_eq!(walls.len(), 5, "{}", outcome.answer);
        assert_eq!(walls.iter().filter(|w| w.bulge != 0.0).count(), 2);
        // All stand over the ground floor, where that is drawn.
        let west = walls.iter().map(|w| w.start[0].min(w.end[0]));
        assert!((west.fold(f64::INFINITY, f64::min) - 125.1).abs() < 0.11);
        assert_eq!(spatial::children(after, COMPONENT, s.storey.id).len(), 1);
        assert_eq!(room::of_storey(after, s.storey.id).len(), 1);
    }
    // No stair goes up from the highest plan.
    assert_eq!(
        spatial::objects(after, STAIR).len(),
        2,
        "{}",
        outcome.answer
    );
    assert_eq!(spatial::objects(after, FLOOR).len(), 3);
}

/// A plan of several storeys becomes a typical storey and the ones that follow it.
#[test]
fn a_plan_of_several_storeys_becomes_all_of_them() {
    let mut dxf = Dxf::default();
    for (k, title) in ["ZEMIN KAT PLANI", "1-3. KAT PLANI"]
        .into_iter()
        .enumerate()
    {
        let at = [100.0 + 25.0 * k as f64, 50.0];
        dxf.plan(at);
        dxf.text([at[0] + 2.0, at[1] - 2.0], title);
    }
    let outcome = traced("traced-typical", dxf.file().as_bytes(), &[]).unwrap();
    let after = outcome.preview.as_ref().unwrap();
    let all = spatial::storeys(after, spatial::buildings(after)[0].id);
    assert!(all.len() >= 4, "{}", outcome.answer);
    let first = all[1].storey.id;
    for (k, s) in all.iter().take(4).enumerate() {
        let of = archbuilder_model::types::storey::typical_of(&s.storey.values);
        assert_eq!(of, (k > 1).then_some(first));
        assert_eq!(spatial::children(after, WALL, s.storey.id).len(), 5);
        assert_eq!(spatial::children(after, FLOOR, s.storey.id).len(), 1);
        assert_eq!(room::of_storey(after, s.storey.id).len(), 1);
    }
}
