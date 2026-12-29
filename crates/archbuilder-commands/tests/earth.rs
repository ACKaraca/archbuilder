//! Excavations with working space, banks and backfill, roads and the maps of the ground.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, ObjectId};
use archbuilder_model::drawing::view_drawing;
use archbuilder_model::types::{PAD, PLAN_VIEW, STOREY};
use archbuilder_model::{ground_map, spatial, topo};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json) -> ObjectId {
    value.as_str().unwrap().parse().unwrap()
}

/// 60 by 60 m of ground at `z(x)` over the corners.
fn terrain(env: &Env, west: f64, east: f64) -> ObjectId {
    let made = env
        .run(
            "archbuilder.terrain.create",
            json!({"points": [[-20, -20, west], [40, -20, east], [40, 40, east], [-20, 40, west]]}),
        )
        .unwrap();
    id(&made.value["element"])
}

/// The volume of the terrain over the height 0; its bottom is 3 m under its lowest point.
fn volume(env: &Env, terrain: ObjectId, lowest: f64) -> f64 {
    let s = env.snapshot();
    let solid = topo::solid(&s, &spatial::get(&s, terrain).unwrap()).unwrap();
    solid.volume() + 3600.0 * (lowest - 3.0)
}

fn number(value: &Json, key: &str) -> f64 {
    value[key].as_f64().unwrap()
}

#[test]
fn a_pit_has_working_space_and_banks_and_is_filled_up_again() {
    let env = Env::new();
    let none = env.run("archbuilder.site.excavate", json!({}));
    assert_eq!(none.unwrap_err().code(), "ab.cmd.nothing_sunk");
    // A raft 10 x 8 m, its underside 2 m under level ground.
    let ground = terrain(&env, 0.0, 0.0);
    let whole = volume(&env, ground, 0.0);
    env.run(
        "archbuilder.pad.create",
        json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "elevation": -2.0,
               "space": 1.0, "batter": 0.5}),
    )
    .unwrap();
    let report = env.run("archbuilder.site.earthwork", json!({})).unwrap();
    // By Steiner's formula: the area of an outline moved out by d is A + P d + pi d^2, with the
    // round corners as facets a little under it.
    let area = |d: f64| 80.0 + 36.0 * d + std::f64::consts::PI * d * d;
    let wanted = 2.0 * (area(1.0) + 4.0 * area(1.5) + area(2.0)) / 6.0;
    let cut = number(&report.value, "cut");
    assert!((cut - wanted).abs() < 0.01 * wanted, "{cut} {wanted}");
    assert!(number(&report.value, "fill").abs() < 1.0e-9);
    let less = whole - volume(&env, ground, -2.0);
    assert!((less - cut).abs() < 1.0e-6, "{less} {cut}");
}

#[test]
fn a_deep_pit_goes_down_in_steps_and_has_a_ramp() {
    let env = Env::new();
    terrain(&env, 0.0, 0.0);
    let pad = env
        .run(
            "archbuilder.pad.create",
            json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "elevation": -3.0}),
        )
        .unwrap()
        .value["element"]
        .clone();
    let set = |field: &str, value: Json| {
        let params = json!({"objects": [pad], "field": field, "value": value});
        env.run("archbuilder.property.set", params).unwrap();
    };
    let cut = || {
        let report = env.run("archbuilder.site.earthwork", json!({})).unwrap();
        number(&report.value, "cut")
    };
    // Upright steps of 1.5 m with a level meter between them; the corners are facets.
    set("bench_height", json!(1.5));
    set("bench_width", json!(1.0));
    let ring = 36.0 + std::f64::consts::PI;
    let wanted = 3.0 * 80.0 + 1.5 * ring;
    assert!((cut() - wanted).abs() < 0.5, "{} {wanted}", cut());
    // Without steps, a ramp 4 m wide at 20 percent is 15 m long.
    set("bench_height", json!(0.0));
    set("ramp_width", json!(4.0));
    set("ramp_grade", json!(0.2));
    assert!((cut() - 240.0 - 90.0).abs() < 1.0e-6, "{}", cut());
    // It comes down at the side that is asked for.
    set("ramp_side", json!(2));
    let s = env.snapshot();
    let at =
        |p| archbuilder_model::site_region::height(&archbuilder_model::site_region::ground(&s), p);
    assert!((at([17.51, 4.01]) + 1.5).abs() < 0.01);
    assert!(at([5.01, -7.51]).abs() < 1.0e-9);
}

#[test]
fn plants_stand_on_the_ground_and_keep_off_the_road() {
    let env = Env::new();
    // 5 % along x.
    terrain(&env, 0.0, 3.0);
    let plant = |params: Json| env.run("archbuilder.site.plant", params);
    let row = plant(json!({"points": [[-10, 0], [30, 0]]})).unwrap().value;
    let row = row["elements"].as_array().unwrap().clone();
    assert_eq!(row.len(), 9);
    let s = env.snapshot();
    let last = spatial::get(&s, id(&row[8])).unwrap();
    let last = archbuilder_model::family::loaded::Component::of(&last).unwrap();
    // The middle of the plant is at the point, not a corner of its box.
    let o = archbuilder_model::family::loaded::outline(&s, &last);
    let middle = [0, 1].map(|k| f64::midpoint(o[0][k], o[2][k]));
    assert!((middle[0] - 30.0).hypot(middle[1]) < 0.02, "{middle:?}");
    assert!((last.offset - 2.5).abs() < 1.0e-6, "{}", last.offset);
    // An area is filled evenly: a plant for each 4 x 3.46 m.
    let area = json!({"points": [[-10, 10], [30, 10], [30, 30], [-10, 30]], "closed": true,
                      "spacing": 4});
    let count = |params: &Json| {
        let made = plant(params.clone()).unwrap().value["elements"].clone();
        env.document.undo().wait().unwrap();
        made.as_array().unwrap().len()
    };
    let all = count(&area);
    assert!((55..=62).contains(&all), "{all}");
    env.run(
        "archbuilder.road.create",
        json!({"points": [[10, 5], [10, 35]], "width": 8}),
    )
    .unwrap();
    let beside = count(&area);
    assert!(
        (beside as f64 - all as f64 * 0.8).abs() < 4.0,
        "{beside} {all}"
    );
    assert!(plant(json!({"points": [[0, 0], [30, 0]], "spacing": 0.01})).is_err());
}

#[test]
fn the_pit_of_a_basement_goes_around_its_walls() {
    let env = Env::new();
    let ground = terrain(&env, 0.0, 0.0);
    let whole = volume(&env, ground, 0.0);
    for (a, b) in [
        ([0, 0], [10, 0]),
        ([10, 0], [10, 8]),
        ([10, 8], [0, 8]),
        ([0, 8], [0, 0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "base_offset": -2.5, "height": 5.0}),
        )
        .unwrap();
    }
    let before = env.dump();
    let made = env
        .run("archbuilder.site.excavate", json!({"under": 0.0}))
        .unwrap()
        .value;
    assert_eq!(made["elements"].as_array().unwrap().len(), 1);
    let s = env.snapshot();
    let pad = topo::Pad::from_values(&spatial::get(&s, id(&made["elements"][0])).unwrap().values)
        .unwrap();
    assert!((pad.elevation + 2.5).abs() < 1.0e-9);
    // The building stands on all of it, not only on the strips of its walls.
    let inside = topo::area(&pad.boundary).abs();
    assert!((80.0..90.0).contains(&inside), "{inside}");
    // Around the building the ground is as it was; the pit counts whole.
    let less = whole - volume(&env, ground, -2.5);
    assert!((less - 2.5 * inside).abs() < 1.0e-6, "{less} {inside}");
    let (cut, back) = (number(&made, "cut"), number(&made, "back"));
    assert!((cut - back - 2.5 * inside).abs() < 1.0e-6, "{cut} {back}");
    assert!(back > 30.0);
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

#[test]
fn a_road_follows_the_ground_with_a_limited_slope() {
    let env = Env::new();
    // 20 % along x.
    let ground = terrain(&env, 0.0, 12.0);
    let road = env
        .run(
            "archbuilder.road.create",
            json!({"points": [[-15, 10], [35, 10]], "width": 5, "walk_width": 1.5, "grade": 10,
                   "material": "Asphalt"}),
        )
        .unwrap()
        .value;
    assert!((number(&road, "length") - 50.0).abs() < 1.0e-9);
    assert!(
        number(&road, "cut") > 10.0 && number(&road, "fill") > 10.0,
        "{road}"
    );
    let s = env.snapshot();
    let graded = topo::graded(&s, &spatial::get(&s, ground).unwrap()).unwrap();
    let on_axis = |x: f64| {
        let p = [x, 10.0];
        let piece = graded.pieces.iter().find(|g| topo::contains(&g.points, p));
        piece.unwrap().plane.z(p)
    };
    assert!((on_axis(30.01) - on_axis(-9.99) - 4.0).abs() < 0.05);
    // The faces cover the plan once.
    let area: f64 = graded.pieces.iter().map(|p| topo::area(&p.points)).sum();
    assert!((area - 3600.0).abs() < 1.0e-3, "{area}");
    for bad in [
        json!({"width": 0.1}),
        json!({"grade": 90}),
        json!({"radius": -1}),
    ] {
        let mut p = json!({"points": [[0, 0], [10, 0]]});
        p.as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert!(env.run("archbuilder.road.create", p).is_err());
    }
}

#[test]
fn a_map_of_the_ground_colors_the_plan() {
    let env = Env::new();
    terrain(&env, 0.0, 12.0);
    let s = env.snapshot();
    let storey = spatial::objects(&s, STOREY)[0].id;
    let view = spatial::children(&s, PLAN_VIEW, storey)
        .first()
        .map_or(storey, |v| v.id);
    let map = |params: Json| {
        let mut p = json!({"view": view.to_string()});
        p.as_object_mut()
            .unwrap()
            .extend(params.as_object().unwrap().clone());
        env.run("archbuilder.view.map_ground", p)
    };
    let slope = map(json!({})).unwrap().value;
    assert_eq!(slope["by"], "slope");
    assert_eq!(slope["legend"][0]["value"], "15 – 30 %");
    assert!((number(&slope["legend"][0], "area") - 3600.0).abs() < 1.0e-6);
    let made = id(&slope["view"]);
    let height = map(json!({"by": "height", "bands": [3, 6]})).unwrap().value;
    let areas: Vec<f64> = (0..3)
        .map(|k| number(&height["legend"][k], "area"))
        .collect();
    for (a, b) in areas.iter().zip([900.0, 900.0, 1800.0]) {
        assert!((a - b).abs() < 1.0e-6, "{areas:?}");
    }
    let s = env.snapshot();
    let object = spatial::get(&s, made).unwrap();
    let fills = ground_map::fills(&s, &object, ground_map::on_paper);
    assert!(fills.len() >= 3);
    let drawing = view_drawing(&s, &object, &Cancel::new()).unwrap();
    assert_eq!(drawing.primitives[..fills.len()], fills[..]);
    // Down to the west.
    let direction = map(json!({"by": "direction"})).unwrap().value;
    let named = direction["legend"][0]["value"].as_str().unwrap();
    assert!(named == "West" || named == "Batı", "{named}");
    assert_eq!(map(json!({})).unwrap().value["by"], "none");
    assert!(map(json!({"by": "wet"})).is_err());
    assert!(map(json!({"by": "slope", "bands": [6, 3]})).is_err());
    assert!(spatial::objects(&env.snapshot(), PAD).is_empty());
}

/// The height of the ground of the document at `p`.
fn height(env: &Env, p: [f64; 2]) -> f64 {
    use archbuilder_model::site_region;
    site_region::height(&site_region::ground(&env.snapshot()), p)
}

#[test]
fn a_road_runs_straight_between_its_heights_with_curves() {
    let env = Env::new();
    terrain(&env, 0.0, 0.0);
    let road = env
        .run(
            "archbuilder.road.create",
            json!({"points": [[-20, 0], [40, 0]], "width": 6, "curve_radius": 0}),
        )
        .unwrap()
        .value["element"]
        .clone();
    let level = |params: Json| env.run("archbuilder.road.level", params);
    let made = level(json!({"road": road, "at": [10, 0.5], "height": 1.5})).unwrap();
    assert_eq!(made.value["heights"], json!([[30.0, 1.5]]));
    // From the ground at one end to the height and down again.
    assert!((height(&env, [10.0, 0.0]) - 1.5).abs() < 0.01);
    assert!((height(&env, [-5.0, 0.0]) - 0.75).abs() < 0.01);
    assert!(number(&made.value, "fill") > 6.0 * 60.0 * 0.75);
    // 10 percent of change on 200 m: 20 m long, 0.25 m under the point where the slopes meet.
    level(json!({"road": road, "curve_radius": 200.0})).unwrap();
    assert!((height(&env, [10.0, 0.0]) - 1.25).abs() < 0.01);
    // A height next to another one takes its place; the end of the road takes one too.
    level(json!({"road": road, "at": [11, 0], "height": -1.0})).unwrap();
    let both = level(json!({"road": road, "at": [40, 0], "height": 0.5})).unwrap();
    assert_eq!(both.value["heights"].as_array().unwrap().len(), 2);
    assert!((height(&env, [39.99, 0.0]) - 0.5).abs() < 0.01);
    level(json!({"road": road, "remove": true})).unwrap();
    assert!(height(&env, [10.0, 0.0]).abs() < 1.0e-6);
    assert!(level(json!({"road": road, "at": [0, 0]})).is_err());
}

#[test]
fn a_crossing_has_its_heights_in_the_plan_and_in_the_section_of_the_road() {
    let env = Env::new();
    // 5 % along x.
    terrain(&env, 0.0, 3.0);
    let road = |points: Json| {
        let params = json!({"points": points, "width": 6, "curve_radius": 100});
        let made = env.run("archbuilder.road.create", params).unwrap();
        id(&made.value["element"])
    };
    let first = road(json!([[-15, 10], [35, 10]]));
    let second = road(json!([[10, 35], [10, -15]]));
    let s = env.snapshot();
    let crossings = archbuilder_model::road::crossings(&s);
    assert_eq!(crossings.len(), 1);
    assert_eq!(crossings[0].roads, [first, second]);
    assert_eq!(crossings[0].corners.len(), 4);
    let marked = env.run("archbuilder.road.mark_heights", json!({})).unwrap();
    // The ends of both, the middle and the four corners; not twice.
    assert_eq!(marked.value["annotations"].as_array().unwrap().len(), 9);
    let again = env.run("archbuilder.road.mark_heights", json!({})).unwrap();
    assert!(again.value["annotations"].as_array().unwrap().is_empty());
    let view = id(&marked.value["view"]);
    let drawn = archbuilder_model::annotation::drawing(&env.snapshot(), view, '.');
    assert!(
        drawn.texts.iter().any(|t| t.text.contains("1.50")),
        "{:?}",
        drawn.texts
    );
    // The section: 50 m on ground that rises by 2.5 m, crossed in the middle at 1.5 m.
    let s = env.snapshot();
    let profile = archbuilder_model::road_profile::profile(&s, first, 300.0).unwrap();
    assert!((profile.length - 50.0).abs() < 1.0e-9);
    let last = profile.line.last().unwrap();
    assert!((last.ground - 2.75).abs() < 1.0e-6 && (last.road - 2.75).abs() < 0.01);
    assert_eq!(profile.meetings.len(), 1);
    assert!((profile.meetings[0].at - 25.0).abs() < 0.1);
    assert!((profile.meetings[0].height - 1.5).abs() < 0.01);
    assert_eq!(profile.sections.first().unwrap().at, 0.0);
    // The second road lies level across a slope: as much cut as fill.
    let across = archbuilder_model::road_profile::profile(&s, second, 300.0).unwrap();
    let section = &across.sections[0];
    // Two wedges of 3 m by 0.15 m and their banks of 1 : 1.5.
    assert!(section.cut > 0.22 && section.cut < 0.3, "{section:?}");
    assert!((section.cut - section.fill).abs() < 0.03);
    let en = archbuilder_model::road_profile::drawing(&s, first, 0.0, "en");
    assert!(en.texts.iter().any(|t| t.2 == "0+050"));
    assert!(
        en.lines
            .iter()
            .flat_map(|l| &l.0)
            .all(|p| { p[0] >= -1.0e-6 && p[0] <= en.width && p[1] <= 0.0 && p[1] >= -en.height })
    );
}

#[test]
fn piles_and_anchors_hold_the_sides_of_a_pit_upright() {
    use archbuilder_model::foundation::Foundation;
    use archbuilder_model::structural::Beam;
    use archbuilder_model::types::{BEAM, FOUNDATION};
    let env = Env::new();
    terrain(&env, 0.0, 0.0);
    let none = env.run("archbuilder.site.shore", json!({}));
    assert_eq!(none.unwrap_err().code(), "ab.cmd.nothing_selected");
    env.run(
        "archbuilder.pad.create",
        json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "elevation": -5.0,
               "space": 0.4, "batter": 0.5}),
    )
    .unwrap();
    let made = env.run("archbuilder.site.shore", json!({})).unwrap().value;
    // The line of the piles is 0.7 m outside: 11.4 by 9.4 m, a pile at most every 0.8 m.
    assert_eq!(made["piles"], json!(2 * (15 + 12)));
    // Two rows, 1.5 and 4 m under the top, an anchor to every second pile.
    assert_eq!(made["anchors"], json!(2 * 27));
    let s = env.snapshot();
    let piles = spatial::objects(&s, FOUNDATION);
    let pile = Foundation::from_values(&piles[0].values).unwrap();
    assert!((pile.length - number(&made, "pile_length")).abs() < 1.0e-9);
    assert!(number(&made, "embed") > 0.5 && pile.length > 5.5);
    let beams = spatial::objects(&s, BEAM);
    assert_eq!(beams.len(), 4 + 54);
    let falls = beams
        .iter()
        .filter_map(|b| Beam::from_values(&b.values))
        .filter(|b| b.end_z < b.start_z)
        .count();
    assert_eq!(falls, 54);
    // Upright sides, and nothing of it is a part of the frame.
    let report = env.run("archbuilder.site.earthwork", json!({})).unwrap();
    let area = 80.0 + 36.0 * 0.4 + std::f64::consts::PI * 0.16;
    assert!((number(&report.value, "cut") - 5.0 * area).abs() < 0.2);
    // A shallow pit gets no anchors, a deeper foot.
    env.document.undo().wait().unwrap();
    let free = env
        .run("archbuilder.site.shore", json!({"anchor_rows": 0}))
        .unwrap()
        .value;
    assert!(number(&free, "embed") > number(&made, "embed"));
}
