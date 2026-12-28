//! The yearly figures: the energy of a room, the carbon of its materials and the daylight its
//! windows give, with what stands in the way.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::performance::Settings;
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    registry: Registry,
}

impl Env {
    /// A room of 5 by 4 meters inside, 3 high.
    fn new() -> (Self, Vec<Json>) {
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let mut registry = archbuilder_commands::registry().unwrap();
        archbuilder_io::command::register(&mut registry).unwrap();
        let env = Self { document, registry };
        env.run("archbuilder.project.new", json!({}));
        let c = [[0.0, 0.0], [5.2, 0.0], [5.2, 4.2], [0.0, 4.2]];
        let walls = (0..4)
            .map(|k| env.wall(c[k], c[(k + 1) % 4], &json!({})))
            .collect();
        env.run("archbuilder.room.place", json!({"points": [[2.5, 2.0]]}));
        (env, walls)
    }

    fn try_run(&self, command: &str, params: Json) -> arc_base::Result<Json> {
        let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
        Invoker::new(&self.registry)
            .invoke(&self.document, &session, Invocation::new(command, params))
            .map(|o| o.value)
    }

    fn run(&self, command: &str, params: Json) -> Json {
        self.try_run(command, params)
            .unwrap_or_else(|e| panic!("{command}: {e:?}"))
    }

    fn wall(&self, start: [f64; 2], end: [f64; 2], more: &Json) -> Json {
        let mut params = json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0});
        for (key, value) in more.as_object().unwrap() {
            params[key] = value.clone();
        }
        if more.get("type").is_some() {
            params.as_object_mut().unwrap().remove("thickness");
        }
        self.run("archbuilder.wall.create", params)["wall"].clone()
    }

    fn daylight(&self) -> f64 {
        let report = self.run("archbuilder.analysis.daylight", json!({}));
        report["rooms"][0]["average"].as_f64().unwrap()
    }

    fn energy(&self) -> Json {
        self.run("archbuilder.analysis.energy", json!({}))
    }
}

fn sum(months: &Json) -> f64 {
    months
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .sum()
}

#[test]
fn a_window_lights_a_room_and_a_neighbor_takes_light_away() {
    let (env, walls) = Env::new();
    assert!(env.daylight().abs() < 1e-9, "no window, no light");
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 2.6, "width": 2.0, "height": 1.5, "sill": 0.9}),
    );
    let settings = Settings::default();
    let snapshot = env.document.snapshot();
    let rooms = archbuilder_io::daylight::daylight(&snapshot, &settings, &|| true).unwrap();
    let points = &rooms[0].points;
    let near = |y: f64| {
        points
            .iter()
            .filter(|p| (p.0[1] - y).abs() < 0.3 && (p.0[0] - 2.6).abs() < 0.3)
            .map(|p| p.1)
            .fold(0.0, f64::max)
    };
    assert!(near(0.8) > 4.0 * near(3.7), "{} {}", near(0.8), near(3.7));
    let open = env.daylight();
    // 3 square meters of glass for 20 of floor: between one and five percent by any rule.
    assert!((1.0..5.0).contains(&open), "{open}");
    // Work that is called off gives no room.
    let none = archbuilder_io::daylight::daylight(&snapshot, &settings, &|| false).unwrap();
    assert!(none.is_empty());
    env.wall([-10.0, -3.0], [15.0, -3.0], &json!({"height": 9.0}));
    let hemmed = env.daylight();
    assert!(hemmed < 0.7 * open, "{hemmed} {open}");
}

#[test]
fn the_glass_of_a_curtain_wall_counts_as_windows() {
    let (env, walls) = Env::new();
    let plain = env.energy();
    let ty = env.run(
        "archbuilder.curtain.type",
        json!({"name": "CW", "vertical": {"kind": "fixed_distance", "value": 1.0},
               "horizontal": {"kind": "fixed_number", "value": 1}}),
    )["type"]
        .clone();
    env.run("archbuilder.wall.delete", json!({"walls": [walls[0]]}));
    env.wall([0.0, 0.0], [5.2, 0.0], &json!({"type": ty}));
    let glass = env.energy();
    assert!(sum(&glass["cooling"]) > 2.0 * sum(&plain["cooling"]));
    assert!(env.daylight() > 4.0);
}

#[test]
fn the_year_follows_the_climate_and_the_settings_are_kept_and_undone() {
    let (env, _) = Env::new();
    let mild = env.energy();
    let (heating, cooling) = (
        mild["heating"].as_array().unwrap(),
        mild["cooling"].as_array().unwrap(),
    );
    assert!(heating[0].as_f64() > heating[4].as_f64());
    assert!(cooling[6].as_f64() > cooling[0].as_f64());
    assert!(mild["carbon"].as_f64().unwrap() > 0.0);
    env.run(
        "archbuilder.analysis.settings",
        json!({"january": -8.0, "july": 18.0, "latitude": 55.0}),
    );
    let cold = env.energy();
    assert!(sum(&cold["heating"]) > 1.5 * sum(&mild["heating"]));
    assert!(sum(&cold["cooling"]) < sum(&mild["cooling"]));
    assert!(
        env.try_run("archbuilder.analysis.settings", json!({"glass": 2.0}))
            .is_err()
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.energy(), mild);
}

#[test]
fn carbon_is_mass_times_the_factor_of_the_material() {
    let (env, walls) = Env::new();
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 2.6, "width": 2.0, "height": 1.5, "sill": 0.9}),
    );
    let report = env.run("archbuilder.analysis.carbon", json!({}));
    let rows = report["materials"].as_array().unwrap();
    let window = rows
        .iter()
        .find(|r| r["material"] == "archbuilder.window")
        .unwrap();
    assert!(
        (window["carbon"].as_f64().unwrap() - 180.0).abs() < 1e-6,
        "{report}"
    );
    let total: f64 = rows.iter().map(|r| r["carbon"].as_f64().unwrap()).sum();
    assert!((report["embodied"].as_f64().unwrap() - total).abs() < 1e-6);
}

/// The sun on walls against the open year sums of the same latitude: a south wall gets more in
/// winter than a north wall. An even sky gives a north wall a little more than the real one.
#[test]
fn the_sun_on_a_wall_is_of_the_right_size() {
    let s = Settings::default();
    let year = |azimuth: f64| (0..12).map(|m| s.sun_on_wall(m, azimuth)).sum::<f64>();
    let (north, south, east) = (
        year(0.0),
        year(std::f64::consts::PI),
        year(std::f64::consts::FRAC_PI_2),
    );
    assert!((900.0..1250.0).contains(&south), "{south}");
    assert!((350.0..700.0).contains(&north), "{north}");
    assert!((700.0..1000.0).contains(&east), "{east}");
    assert!(s.sun_on_wall(0, std::f64::consts::PI) > 2.5 * s.sun_on_wall(0, 0.0));
}
