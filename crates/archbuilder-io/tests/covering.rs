//! The IFC export of painted regions: one `IfcCovering` for each region of a wall's side of
//! which something shows, related to its wall and its material, with the area the takeoff counts.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_io::{Export, ExportOptions, export_ifc};
use archbuilder_model::types::FACE_REGION;
use archbuilder_model::{face_region, spatial};
use common::Env;
use serde_json::json;

fn exported(env: &Env) -> (Export, String) {
    let export = export_ifc(&env.document.snapshot(), &ExportOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&export.bytes).into_owned();
    (export, text)
}

/// The records of `entity` in the file, one per line.
fn records<'a>(text: &'a str, entity: &str) -> Vec<&'a str> {
    let marker = format!("={entity}(");
    text.lines().filter(|l| l.contains(&marker)).collect()
}

/// The number of a record, as other records name it.
fn name_of(record: &str) -> &str {
    record.split('=').next().unwrap()
}

/// The `NetArea` quantities of the file, in its order.
fn net_areas(text: &str) -> Vec<f64> {
    text.lines()
        .filter_map(|l| l.split_once("'NetArea',$,$,"))
        .map(|(_, rest)| rest.split([',', ')']).next().unwrap().parse().unwrap())
        .collect()
}

/// What shows of each region of `wall` with a material, by the rule of the takeoff.
fn painted(env: &Env, wall: ObjectId) -> Vec<f64> {
    let s = env.document.snapshot();
    face_region::painted(&s, &spatial::get(&s, wall).unwrap())
        .iter()
        .filter(|p| !p.material.is_empty())
        .filter_map(|p| p.area)
        .filter(|area| *area > 0.0)
        .collect()
}

fn reasons(export: &Export, reason: &str) -> usize {
    export
        .report
        .items
        .iter()
        .filter(|i| i.reason == reason)
        .count()
}

fn band(env: &Env, wall: ObjectId, face: &str, (low, high): (f64, f64), material: &str) {
    env.run(
        "archbuilder.face.region",
        json!({
            "host": wall,
            "face": face,
            "outline": [[0.0, low], [5.0, low], [5.0, high], [0.0, high]],
            "material": material,
        }),
    );
}

#[test]
fn a_band_on_a_straight_wall_is_a_covering_of_the_area_a_window_leaves_of_it() {
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}));
    env.run(
        "archbuilder.window.place",
        json!({"wall": wall, "distance": 2.5, "width": 1.2, "height": 1.2, "sill": 0.9}),
    );
    // A band from 0.5 to 1.5 m on the exterior side: the window takes 1.2 by 0.6 m of it.
    band(&env, wall, "exterior", (0.5, 1.5), "Tile");
    let (export, text) = exported(&env);
    assert!(export.valid, "{:?}", export.report.items);
    let coverings = records(&text, "IFCCOVERING");
    assert_eq!(coverings.len(), 1);
    assert!(coverings[0].contains("'Tile'") && coverings[0].contains(".CLADDING."));
    // The area is the takeoff's: the band less the window.
    let areas = painted(&env, wall);
    assert!((areas[0] - (5.0 - 1.2 * 0.6)).abs() < 1.0e-9, "{areas:?}");
    assert_eq!(net_areas(&text).len(), 1);
    assert!((net_areas(&text)[0] - areas[0]).abs() < 1.0e-6);
    // The wall is covered by it, and its material is the region's.
    let covering = name_of(coverings[0]);
    let wall_record = name_of(records(&text, "IFCWALL")[0]);
    let covers = records(&text, "IFCRELCOVERSBLDGELEMENTS");
    assert_eq!(covers.len(), 1);
    assert!(
        covers[0].ends_with(&format!(",{wall_record},({covering}));")),
        "{}",
        covers[0]
    );
    let material = records(&text, "IFCMATERIAL")
        .into_iter()
        .find(|m| m.contains("'Tile'"))
        .map(name_of)
        .unwrap();
    assert!(
        records(&text, "IFCRELASSOCIATESMATERIAL")
            .iter()
            .any(|r| r.ends_with(&format!(",({covering}),{material});"))),
        "{text}"
    );
    // The covering is in the storey of the wall.
    let storey = records(&text, "IFCRELCONTAINEDINSPATIALSTRUCTURE");
    assert!(storey.iter().any(|r| {
        let listed = r.rsplit_once(",(").unwrap().1;
        listed.contains(&format!("{covering},")) || listed.contains(&format!("{covering})"))
    }));
    // The IFC4X3 file, whose schema tables every build has, passes the conformance rules of
    // the export's own check with the coverings and their relations in it.
    let options = ExportOptions {
        schema: arc_io_ifc::write::OutputSchema::Ifc4x3,
        ..ExportOptions::default()
    };
    let other = export_ifc(&env.document.snapshot(), &options).unwrap();
    assert!(other.valid, "{:?}", other.report.items);
    assert_eq!(
        records(
            &String::from_utf8_lossy(&other.bytes),
            "IFCRELCOVERSBLDGELEMENTS"
        )
        .len(),
        1
    );
    // The wall's own finish is not reduced, and the report says so; nothing was left out.
    assert_eq!(
        reasons(&export, "ab.io.ifc.face_region_finish_not_reduced"),
        1
    );
    assert_eq!(reasons(&export, "ab.io.ifc.face_region_not_written"), 0);
}

#[test]
fn the_painted_side_of_a_curved_wall_is_one_covering_of_all_its_facets() {
    let env = Env::new();
    let wall = env.wall(
        json!({"start": [5.0, 0.0], "end": [0.0, 5.0], "bulge": 0.414_213_562_373_095, "thickness": 0.2, "height": 3.0}),
    );
    env.run(
        "archbuilder.face.paint",
        json!({"host": wall, "face": "interior", "material": "Plaster"}),
    );
    let (export, text) = exported(&env);
    assert!(export.valid, "{:?}", export.report.items);
    assert_eq!(records(&text, "IFCCOVERING").len(), 1);
    assert_eq!(records(&text, "IFCRELCOVERSBLDGELEMENTS").len(), 1);
    let areas = painted(&env, wall);
    assert_eq!(areas.len(), 1);
    assert!((net_areas(&text)[0] - areas[0]).abs() < 1.0e-6);
    // A quarter circle of radius 5 and 3 m high, counted along its baseline as the takeoff does.
    assert!(
        (areas[0] - std::f64::consts::FRAC_PI_2 * 5.0 * 3.0).abs() < 1.0e-6,
        "{areas:?}"
    );
    // The body has the faces of more than one facet.
    assert!(records(&text, "IFCFACE").len() > 12);
}

#[test]
fn a_region_that_is_hidden_or_has_no_material_is_not_written_and_not_reported() {
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}));
    // A band, then a later one over all of it; and a region without a material on the other
    // side, which only divides the face.
    band(&env, wall, "exterior", (0.5, 1.5), "Tile");
    band(&env, wall, "exterior", (0.0, 2.0), "Paint");
    env.run(
        "archbuilder.face.split",
        json!({"host": wall, "face": "interior", "height": 1.2}),
    );
    assert!(spatial::objects(&env.document.snapshot(), FACE_REGION).len() >= 3);
    let (export, text) = exported(&env);
    assert!(export.valid, "{:?}", export.report.items);
    let coverings = records(&text, "IFCCOVERING");
    assert_eq!(coverings.len(), 1);
    assert!(coverings[0].contains("'Paint'"));
    assert!(!text.contains("'Tile'"));
    assert_eq!(reasons(&export, "ab.io.ifc.face_region_not_written"), 0);
}

#[test]
fn the_coverings_have_the_same_identifiers_in_every_export() {
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}));
    band(&env, wall, "exterior", (0.5, 1.5), "Tile");
    band(&env, wall, "interior", (0.0, 1.0), "Paint");
    let of = |text: &str| -> Vec<String> {
        [
            "IFCCOVERING",
            "IFCRELCOVERSBLDGELEMENTS",
            "IFCRELASSOCIATESMATERIAL",
        ]
        .iter()
        .flat_map(|entity| records(text, entity))
        .map(|record| record.split('\'').nth(1).unwrap().to_owned())
        .collect()
    };
    let first = of(&exported(&env).1);
    // Two coverings, one relation to the wall, a material for each covering.
    assert!(first.len() >= 5, "{first:?}");
    // Another element in between changes the numbers of the records, not the identifiers.
    env.wall(json!({"start": [0.0, 4.0], "end": [5.0, 4.0], "thickness": 0.2, "height": 3.0}));
    let second = of(&exported(&env).1);
    assert!(
        first.iter().all(|id| second.contains(id)),
        "{first:?} {second:?}"
    );
    // The identifier of a covering is made from its region's.
    let s = env.document.snapshot();
    for region in spatial::objects(&s, FACE_REGION) {
        use arc_base::id::Identifier as _;
        assert!(first.contains(&arc_io_ifc::write::global_id(region.id.as_u128())));
    }
}

#[test]
fn the_paint_of_a_wall_that_is_written_as_a_curtain_wall_is_named_in_the_loss_report() {
    let env = Env::new();
    let curtain = env.run(
        "archbuilder.curtain.type",
        json!({"name": "CW", "vertical": {"kind": "fixed_distance", "value": 1.0},
               "horizontal": {"kind": "fixed_number", "value": 1}}),
    )["type"]
        .as_str()
        .unwrap()
        .to_owned();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "type": curtain, "height": 3.0}));
    env.run(
        "archbuilder.face.paint",
        json!({"host": wall, "face": "exterior", "material": "Tile"}),
    );
    let (export, text) = exported(&env);
    assert_eq!(records(&text, "IFCCURTAINWALL").len(), 1);
    // No covering is written for it, and the report says so with the wall.
    assert!(records(&text, "IFCCOVERING").is_empty());
    let items: Vec<_> = export
        .report
        .items
        .iter()
        .filter(|i| i.reason == "ab.io.ifc.face_region_not_written")
        .collect();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].object_id.as_deref(),
        Some(wall.to_string().as_str())
    );
    assert_eq!(
        reasons(&export, "ab.io.ifc.face_region_finish_not_reduced"),
        0
    );
}

#[test]
fn paint_that_is_not_written_is_named_with_its_wall() {
    let not_written = |env: &Env, wall: ObjectId| -> Option<i64> {
        let (export, text) = exported(env);
        assert!(records(&text, "IFCCOVERING").is_empty());
        let items: Vec<_> = export
            .report
            .items
            .iter()
            .filter(|i| i.reason == "ab.io.ifc.face_region_not_written")
            .collect();
        assert!(items.len() <= 1);
        let item = items.first()?;
        assert_eq!(item.object_id.as_deref(), Some(wall.to_string().as_str()));
        match item.arguments.get("count") {
            Some(arc_io_common::loss::Argument::Int(n)) => Some(*n),
            _ => None,
        }
    };
    // The top and an end of a wall: no area is derived for them, and nothing is written.
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}));
    assert_eq!(not_written(&env, wall), None);
    for face in ["top", "start"] {
        env.run(
            "archbuilder.face.paint",
            json!({"host": wall, "face": face, "material": "Tile"}),
        );
    }
    assert_eq!(not_written(&env, wall), Some(2));
    // A leaning wall: the solid of its paint stands on the upright face.
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}));
    env.run(
        "archbuilder.wall.set_lean",
        json!({"walls": [wall], "degrees": 10.0}),
    );
    env.run(
        "archbuilder.face.paint",
        json!({"host": wall, "face": "exterior", "material": "Tile"}),
    );
    assert_eq!(not_written(&env, wall), Some(1));
}

#[test]
fn the_paint_of_a_wall_with_a_profile_is_the_face_its_profile_leaves() {
    // A gable 6 m long, 2 m at the eaves and 3 m at the ridge, with a hole of 1 by 1 m.
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "thickness": 0.2, "height": 3.0}));
    env.run(
        "archbuilder.wall.set_profile",
        json!({"wall": wall, "loops": [
            [[0.0, 0.0], [6.0, 0.0], [6.0, 2.0], [3.0, 3.0], [0.0, 2.0]],
            [[1.0, 0.5], [2.0, 0.5], [2.0, 1.5], [1.0, 1.5]]]}),
    );
    env.run(
        "archbuilder.face.paint",
        json!({"host": wall, "face": "exterior", "material": "Tile"}),
    );
    let (export, text) = exported(&env);
    assert!(export.valid, "{:?}", export.report.items);
    assert_eq!(records(&text, "IFCCOVERING").len(), 1);
    let areas = painted(&env, wall);
    assert!(
        (areas[0] - (6.0 * 2.0 + 3.0 - 1.0)).abs() < 1.0e-9,
        "{areas:?}"
    );
    assert!((net_areas(&text)[0] - 14.0).abs() < 1.0e-6);
}

#[test]
fn a_covering_has_the_phase_of_its_wall() {
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}));
    band(&env, wall, "exterior", (0.5, 1.5), "Tile");
    env.run("archbuilder.phase.create", json!({}));
    env.run("archbuilder.element.demolish", json!({"elements": [wall]}));
    let (_, text) = exported(&env);
    assert_eq!(records(&text, "IFCCOVERING").len(), 1);
    // The wall and its covering are demolished.
    let demolished = text
        .lines()
        .filter(|l| l.contains("IFCPROPERTYENUMERATEDVALUE('Status'") && l.contains("'DEMOLISH'"))
        .count();
    assert_eq!(demolished, 2, "{text}");
}
