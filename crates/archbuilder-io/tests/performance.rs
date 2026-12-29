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
    assert!(s.sun_on_wall(0, std::f64::consts::PI) > 2.0 * s.sun_on_wall(0, 0.0));
}

/// A weather file for Istanbul: every hour has the temperature and the sun of `hour`, by the
/// month and the hour of the day.
fn weather(hour: impl Fn(u32, u32) -> (f64, f64, f64)) -> String {
    let mut out = String::from("LOCATION,Istanbul,-,TUR,Test,170600,40.97,28.82,3.0,37.0\n");
    for k in 0..7 {
        out.push_str(&format!("HEADING {k}\n"));
    }
    for (month, days) in [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        .iter()
        .enumerate()
    {
        let month = u32::try_from(month).unwrap() + 1;
        for day in 1..=*days {
            for clock in 0..24 {
                let (t, sun, sky) = hour(month, clock);
                out.push_str(&format!(
                    "2005,{month},{day},{},0,?9,{t},5,60,101300,0,0,300,0,{sun},{sky},0,0,0,0\n",
                    clock + 1
                ));
            }
        }
    }
    out
}

/// Runs `command` with the path of a file that holds `text`, and `params`.
fn read_file(env: &Env, command: &str, text: &str, mut params: Json) -> arc_base::Result<Json> {
    let name = format!("ab-{command}-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let folder = folder.canonicalize().unwrap();
    let path = folder.join("file.txt");
    std::fs::write(&path, text).unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileRead],
    );
    session.roots = arc_command::Roots::new([&folder], [&folder]).unwrap();
    params["path"] = json!(path.to_str().unwrap());
    let done = Invoker::new(&env.registry)
        .invoke(&env.document, &session, Invocation::new(command, params))
        .map(|o| o.value);
    std::fs::remove_dir_all(&folder).unwrap();
    done
}

/// Keeps the weather of the text of a file with the project.
fn read_weather(env: &Env, text: &str) {
    read_file(env, "archbuilder.weather.import", text, json!({})).unwrap();
}

#[test]
fn hour_by_hour_a_steady_cold_costs_what_the_walls_lose_and_the_sun_warms() {
    use archbuilder_model::weather::Weather;

    let (env, walls) = Env::new();
    let error = env.try_run("archbuilder.analysis.hourly", json!({}));
    assert_eq!(error.unwrap_err().code(), "ab.io.no_weather");
    env.run("archbuilder.analysis.settings", json!({"in_use": 0.0}));
    read_weather(&env, &weather(|_, _| (0.0, 0.0, 0.0)));

    // The sun stands in the south at noon by the sun, 73 degrees high on the longest day.
    let kept = Weather::of(&env.document.snapshot()).unwrap();
    assert_eq!(kept.place, "Istanbul, TUR");
    // Noon by the sun is 13:05 by this clock: the hour from 12:30 to 13:30 is the nearest.
    let (height, azimuth) = kept.sun_at(171 * 24 + 12);
    assert!((height.to_degrees() - 72.4).abs() < 1.5, "{height}");
    assert!((azimuth.to_degrees() - 180.0).abs() < 30.0, "{azimuth}");
    let (morning, east) = kept.sun_at(171 * 24 + 7);
    assert!(morning > 0.0 && east.to_degrees() < 100.0);

    // No sun, no people: the heat is that of the steady loss, in every hour the same.
    let report = env.run("archbuilder.analysis.hourly", json!({}));
    let snapshot = env.document.snapshot();
    let settings = Settings::of(&snapshot);
    let design = archbuilder_model::loads::Design {
        window: settings.window_u,
        door: settings.door_u,
        roof: settings.roof_u,
        floor: settings.floor_u,
        ..Default::default()
    };
    let load = &archbuilder_model::loads::of(&snapshot, &design)[0];
    let edge = 2.0 * (5.0 + 4.0) * settings.bridge_edge;
    let steady = (load.conductance + edge + load.air) * 20.0;
    let peak = report["building"]["peak_heating"]["power"]
        .as_f64()
        .unwrap();
    assert!((peak - steady).abs() < steady * 0.05, "{peak} {steady}");
    let year = sum(&report["building"]["heating"]);
    assert!((year - peak * 8.76).abs() < year * 0.01, "{year} {peak}");
    assert!(sum(&report["building"]["cooling"]).abs() < 1.0e-9);
    assert_eq!(report["csv"].as_str().unwrap().lines().count(), 8761);

    // Blinds or a wall before the window keep the sun of summer days away.
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 2.6, "width": 3.0, "height": 1.5, "sill": 0.9}),
    );
    read_weather(
        &env,
        &weather(|month, clock| {
            let day = (8..18).contains(&clock);
            let warm = if (5..10).contains(&month) { 27.0 } else { 5.0 };
            (
                warm,
                if day { 600.0 } else { 0.0 },
                if day { 100.0 } else { 0.0 },
            )
        }),
    );
    let report = |env: &Env| {
        let r = env.run("archbuilder.analysis.hourly", json!({}));
        (
            sum(&r["building"]["cooling"]),
            r["rooms"][0]["shade"].as_f64().unwrap(),
        )
    };
    let (open, free) = report(&env);
    assert!(open > 100.0 && free < 0.05, "{open} {free}");
    env.run("archbuilder.analysis.settings", json!({"blinds": 0.8}));
    let (blinds, _) = report(&env);
    assert!(blinds < open * 0.95, "{blinds} {open}");
    env.run("archbuilder.analysis.settings", json!({"blinds": 0.0}));
    env.wall([-5.0, -2.0], [10.0, -2.0], &json!({"height": 8.0}));
    let (shaded, share) = report(&env);
    assert!(share > 0.4 && shaded < open * 0.8, "{shaded} {share}");

    env.run("archbuilder.weather.remove", json!({}));
    assert!(
        env.try_run("archbuilder.analysis.hourly", json!({}))
            .is_err()
    );
}

#[test]
fn a_room_behind_glass_is_too_warm_and_its_south_side_gets_the_sun() {
    let (env, walls) = Env::new();
    let comfort = "archbuilder.analysis.comfort";
    assert_eq!(
        env.try_run(comfort, json!({})).unwrap_err().code(),
        "ab.io.no_weather"
    );
    assert_eq!(
        env.try_run("archbuilder.analysis.wind", json!({}))
            .unwrap_err()
            .code(),
        "ab.io.no_wind"
    );
    let sunny = weather(|month, clock| {
        let day = (8..18).contains(&clock);
        let warm = if (5..10).contains(&month) { 26.0 } else { 5.0 };
        let sun = if day { 600.0 } else { 0.0 };
        (warm, sun, if day { 100.0 } else { 0.0 })
    });
    // The wind comes from the south-west.
    read_weather(&env, &sunny.replace(",0,0,0,0\n", ",0,0,0,0,225,5\n"));
    let room = |env: &Env| env.run(comfort, json!({}))["rooms"][0].clone();
    let closed = room(&env);
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 2.6, "width": 3.0, "height": 1.5, "sill": 0.9}),
    );
    let of = |r: &Json, key: &str| r[key].as_f64().unwrap();
    env.run("archbuilder.analysis.settings", json!({"open_air": 0.0}));
    let shut = room(&env);
    assert!(
        of(&shut, "excess") > of(&closed, "excess") * 1.2,
        "{shut} {closed}"
    );
    env.run("archbuilder.analysis.settings", json!({"open_air": 6.0}));
    let aired = room(&env);
    assert!(of(&aired, "excess") < of(&shut, "excess") * 0.7);
    assert!((5.0..=12.0).contains(&of(&aired["warmest_at"], "month")));
    assert!((0.0..=1.0).contains(&of(&aired, "comfortable")));

    let wind = env.run("archbuilder.analysis.wind", json!({}));
    assert_eq!(wind["hours"][10][2], json!(8760));
    assert_eq!(wind["most"][2], json!(225.0));
    assert_eq!(wind["humidity"][0].as_f64().unwrap(), 60.0);

    let sun =
        |env: &Env, month: u32| env.run("archbuilder.analysis.facade_sun", json!({"month": month}));
    let march = sun(&env, 3);
    assert!(of(&march["rooms"][0], "hours") > 9.0, "{march}");
    assert!(march["sides"][2].as_f64() > march["sides"][1].as_f64());
    assert!(march["sides"][0].as_f64().unwrap() < 0.5);
    env.wall([-5.0, -2.0], [10.0, -2.0], &json!({"height": 8.0}));
    let shaded = sun(&env, 12);
    assert_eq!(shaded["rooms"][0]["enough"], json!(false), "{shaded}");
    assert!(
        env.try_run("archbuilder.analysis.facade_sun", json!({"month": 13}))
            .is_err()
    );
}

#[test]
fn a_lamp_shines_and_dazzles_by_the_file_of_its_maker() {
    let (env, _) = Env::new();
    let loaded = env.run(
        "archbuilder.family.load_library",
        json!({"families": ["luminaire"]}),
    );
    let lamp = env.run(
        "archbuilder.component.place",
        json!({"type": loaded["families"][0]["types"][0]["id"], "point": [2.6, 2.1], "offset": 2.6}),
    )["component"]
        .clone();
    let light = |env: &Env| {
        let r = env.run("archbuilder.light.report", json!({}))["rooms"][0].clone();
        (r["average"].as_f64().unwrap(), r["glare"].as_f64())
    };
    let (own, _) = light(&env);
    assert!(own > 10.0);

    // 9000 lm, all of it within 60 degrees of straight down; the steps of the kept grid blur
    // so sharp an edge by a few percent.
    let file = "IESNA:LM-63-2002\n[LUMCAT] Deep\nTILT=NONE\n1 -1 1 4 1 1 2 0.6 0.6 0\n1 1 80\n\
                0 60 61 90\n0\n2864.8 2864.8 0 0\n";
    let read = |text: &str| {
        let params = json!({"objects": [lamp]});
        read_file(&env, "archbuilder.light.read_file", text, params)
    };
    assert_eq!(read("nothing").unwrap_err().code(), "ab.io.light_file");
    let kept = read(file).unwrap();
    assert_eq!(kept["name"], "Deep");
    assert!(
        (kept["flux"].as_f64().unwrap() - 9000.0).abs() < 400.0,
        "{kept}"
    );
    let (deep, _) = light(&env);
    assert!(deep > own * 1.5, "{deep} {own}");
    read(&file.replace("0 60 61 90", "0 20 21 90")).unwrap();
    let (_, calm) = light(&env);

    // The same light spread to the sides dazzles far more.
    let wide = file.replace("0 60 61 90", "0 80 85 90");
    read(&wide).unwrap();
    let (_, bright) = light(&env);
    assert!(
        bright.unwrap() > calm.unwrap_or(0.0) + 1.0,
        "{bright:?} {calm:?}"
    );

    env.run("archbuilder.light.clear_file", json!({"objects": [lamp]}));
    assert!((light(&env).0 - own).abs() < 1.0e-9);
}

#[test]
fn solar_panels_lie_on_the_sunny_slope_and_lose_what_stands_around() {
    let env = Env::new().0;
    // Eaves to the south and the north, 10 by 8 m in plan.
    let roof = env.run(
        "archbuilder.roof.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "gables": [1, 3],
               "slope": "30 deg", "overhang": 0.0, "base_offset": 3.0}),
    )["roof"]
        .clone();
    let placed = env.run("archbuilder.solar.place", json!({"hosts": [roof]}));
    let count = placed["panels"].as_array().unwrap().len();
    let power = placed["power"].as_f64().unwrap();
    // 9.4 by 4 m of slope takes 16 upright or 15 lying panels of 0.44 kW.
    assert_eq!(count, 16, "{placed}");
    assert!((power - 16.0 * 0.44).abs() < 1.0e-9);
    let report = env.run("archbuilder.solar.report", json!({}));
    let fields = report["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 1, "{report}");
    let number = |v: &Json| v.as_f64().unwrap();
    assert!((number(&fields[0]["azimuth"]) - 180.0).abs() < 0.01);
    assert!((number(&fields[0]["tilt"]) - 30.0).abs() < 0.01);
    assert!(number(&fields[0]["shade"]) < 0.5, "{report}");
    let made = number(&report["made"]);
    // 1100 to 1500 kWh a year for each kilowatt at this place.
    assert!((1100.0..1500.0).contains(&(made / power)), "{made}");
    assert!(number(&report["used"]) > 0.0 && number(&report["carbon"]) > 0.0);

    // A tower to the south takes some of it.
    env.run(
        "archbuilder.mass.create",
        json!({"points": [[0.0, -8.0], [10.0, -8.0], [10.0, -4.0], [0.0, -4.0]], "height": 15.0}),
    );
    let shaded = env.run("archbuilder.solar.report", json!({}));
    assert!(number(&shaded["fields"][0]["shade"]) > 10.0, "{shaded}");
    assert!(number(&shaded["made"]) < 0.9 * made);

    // Again lays them anew, not on top; the north slope only when it is asked for.
    let less = env.run(
        "archbuilder.solar.place",
        json!({"hosts": [roof], "least": 0, "orientation": "lying"}),
    );
    let less = less["panels"].as_array().unwrap().len();
    let report = env.run("archbuilder.solar.report", json!({}));
    let fields = report["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 2);
    let all: usize = fields
        .iter()
        .map(|f| f["panels"].as_array().unwrap().len())
        .sum();
    assert_eq!(all, less);
    env.run(
        "archbuilder.solar.place",
        json!({"hosts": [roof], "remove": true}),
    );
    let none = env.run("archbuilder.solar.report", json!({}));
    assert!(none["fields"].as_array().unwrap().is_empty());
}

#[test]
fn rows_on_a_flat_roof_keep_out_of_each_others_shade() {
    let env = Env::new().0;
    let slab = env.run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [12.0, 0.0], [12.0, 10.0], [0.0, 10.0]], "offset": 3.2}),
    )["floor"]
        .clone();
    let lay = |more: Json| {
        let mut p = json!({"hosts": [slab], "tilt": "20 deg", "orientation": "lying"});
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        let n = env.run("archbuilder.solar.place", p)["panels"]
            .as_array()
            .unwrap()
            .len();
        let report = env.run("archbuilder.solar.report", json!({}));
        (n, report["fields"][0]["shade"].as_f64().unwrap())
    };
    let (apart, little) = lay(json!({}));
    let (close, much) = lay(json!({"rows": 0.02}));
    assert!(close > apart, "{close} {apart}");
    assert!(little < 5.0 && much > little + 1.0, "{little} {much}");
    // No more than asked for.
    assert_eq!(lay(json!({"most": 2.0})).0, 4);
}
