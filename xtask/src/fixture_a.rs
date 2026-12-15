//! Housing fixture A, built headlessly through the CLI's command surface.
//!
//! Two eight-storey blocks with a basement each stand on one site, 45 m apart. A block is a
//! corridor with apartments on both sides and a core zone at its west end with a stair and an
//! elevator. One apartment and one core wall set are model groups, placed on every storey through
//! the level mapping. Block A has a flat roof, block B a pitched one, and each has a curved wall.
//! The expected contents are in `fixtures/fixture-a/expected.json`; `cargo xtask fixture --name a`
//! builds, compares, saves, reopens and compares again. Recipe limits are listed in
//! `fixtures/README.md`.

use std::f64::consts::PI;
use std::path::Path;
use std::time::Instant;

use serde_json::{Value, json};

use crate::fixture::{Cli, differences, expectations, id};
use crate::workspace::Failure;

/// The name of this fixture, and of its directory under `fixtures/`.
pub const FIXTURE_A: &str = "fixture-a";

/// The exterior wall type.
const EXTERIOR: &str = "Exterior masonry cavity";
/// The interior wall type.
const PARTITION: &str = "Interior partition 100";
/// The door type.
const DOOR: &str = "Single 900 × 2100";
/// The window type.
const WINDOW: &str = "Window 1200 × 1500";

/// Apartments on each side of the corridor.
const UNITS_PER_SIDE: usize = 3;
/// The width of an apartment, in meters; neighbors share the party wall on the west side of each,
/// and the north side, turned half a circle, has it on the east side.
const PITCH: f64 = 8.0;
/// The depth of an apartment, in meters.
const UNIT_DEPTH: f64 = 5.5;
/// The width of the block, in meters.
const DEPTH: f64 = 14.0;
/// The west edge of the apartments, in meters.
const X0: f64 = 0.1;
/// The wall height of the repeated groups, in meters: a group member keeps one height on every
/// storey, so it is the least floor-to-floor height less the slab.
const GROUP_WALL_HEIGHT: f64 = 2.8;

/// One block of the site.
struct Block {
    /// The building name.
    name: &'static str,
    /// The plan offset of the block's local origin, in meters.
    origin: [f64; 2],
    /// The floor-to-floor heights of the ground storey up to the seventh, in meters.
    heights: [f64; 7],
    /// The basement's floor, below the ground storey, in meters.
    basement: f64,
    /// A pitched roof; else a flat one.
    pitched: bool,
    /// The letter in the group names.
    tag: &'static str,
}

const BLOCKS: [Block; 2] = [
    Block {
        name: "Block A",
        origin: [0.0, 0.0],
        heights: [4.2, 3.0, 3.1, 3.0, 2.9, 3.0, 3.1],
        basement: -3.5,
        pitched: false,
        tag: "A",
    },
    Block {
        name: "Block B",
        origin: [45.0, 6.0],
        heights: [3.8, 3.0, 3.0, 3.2, 3.0, 3.0, 3.1],
        basement: -3.2,
        pitched: true,
        tag: "B",
    },
];

/// A block-local point as a site point.
fn at(b: &Block, x: f64, y: f64) -> [f64; 2] {
    [b.origin[0] + x, b.origin[1] + y]
}

/// The outline of a storey, counter-clockwise, with the core zone's bump on the west side.
fn outline(b: &Block) -> Vec<[f64; 2]> {
    let east = X0 + PITCH * UNITS_PER_SIDE as f64;
    [
        (X0, 0.0),
        (east, 0.0),
        (east, DEPTH),
        (X0, DEPTH),
        (X0, 10.0),
        (-6.0, 10.0),
        (-6.0, 4.0),
        (X0, 4.0),
    ]
    .iter()
    .map(|(x, y)| at(b, *x, *y))
    .collect()
}

/// Runs a step that must succeed.
fn step(cli: &Cli, file: &Path, command: &str, params: &Value) -> Result<Value, Failure> {
    cli.run(file, command, params, false)
}

/// A wall of `kind` from `a` to `b` on `storey`; its identifier.
#[allow(clippy::too_many_arguments, reason = "the recipe's one wall call")]
fn wall(
    cli: &Cli,
    file: &Path,
    storey: &str,
    kind: &str,
    a: [f64; 2],
    b: [f64; 2],
    height: Option<f64>,
    extra: &Value,
) -> Result<String, Failure> {
    let mut params = json!({"start": a, "end": b, "storey": storey, "type": kind,
        "location_line": if kind == EXTERIOR { "exterior" } else { "center" }});
    if let Some(h) = height {
        params["height"] = json!(h);
    }
    if let Some(map) = extra.as_object() {
        for (k, v) in map {
            params[k] = v.clone();
        }
    }
    let answer = step(cli, file, "archbuilder.wall.create", &params)?;
    id(&answer, "wall", "archbuilder.wall.create")
}

/// A door or window of `command` in `wall` at `distance`.
fn insert(
    cli: &Cli,
    file: &Path,
    command: &str,
    wall: &str,
    distance: f64,
    kind: &str,
) -> Result<(), Failure> {
    step(
        cli,
        file,
        command,
        &json!({"wall": wall, "distance": distance, "type": kind}),
    )
    .map(|_| ())
}

/// Builds the storeys of `b`, the basement first; their identifiers bottom up.
fn storeys(
    cli: &Cli,
    file: &Path,
    b: &Block,
    first: &mut Option<(String, Vec<String>)>,
) -> Result<Vec<String>, Failure> {
    let mut elevations = vec![0.0];
    for h in b.heights {
        elevations.push(elevations.last().copied().unwrap_or(0.0) + h);
    }
    let mut ids: Vec<String> = Vec::new();
    let building;
    match first.take() {
        // The first block keeps the three storeys of the new project and renames and lifts them.
        Some((own, initial)) => {
            building = own;
            for (k, storey) in initial.iter().enumerate() {
                if k > 0 {
                    step(
                        cli,
                        file,
                        "archbuilder.storey.rename",
                        &json!({"storey": storey, "name": format!("Level {k}")}),
                    )?;
                    step(
                        cli,
                        file,
                        "archbuilder.level.set_elevation",
                        &json!({"level": storey, "elevation": elevations[k]}),
                    )?;
                }
                ids.push(storey.clone());
            }
        }
        None => {
            let added = step(
                cli,
                file,
                "archbuilder.building.add",
                &json!({"name": b.name}),
            )?;
            ids.push(id(&added, "storey", "archbuilder.building.add")?);
            building = id(&added, "building", "archbuilder.building.add")?;
        }
    }
    for (k, elevation) in elevations.iter().enumerate().skip(ids.len()) {
        let added = step(
            cli,
            file,
            "archbuilder.storey.add",
            &json!({"building": building, "name": format!("Level {k}"), "elevation": elevation}),
        )?;
        ids.push(id(&added, "storey", "archbuilder.storey.add")?);
    }
    let basement = step(
        cli,
        file,
        "archbuilder.storey.add",
        &json!({"building": building, "name": "Basement", "elevation": b.basement}),
    )?;
    ids.insert(0, id(&basement, "storey", "archbuilder.storey.add")?);
    Ok(ids)
}

/// Builds one block on `file`.
#[allow(
    clippy::too_many_lines,
    reason = "the recipe of one block, in the order a person draws it"
)]
fn block(cli: &Cli, file: &Path, b: &Block, ids: &[String]) -> Result<(), Failure> {
    let (basement, ground) = (&ids[0], &ids[1]);
    let east = X0 + PITCH * UNITS_PER_SIDE as f64;
    let group = |what: &str| format!("{what} {}", b.tag);

    // The basement: a shell around the apartment block, open at the core zone, which is a group.
    for (from, to) in [
        ((east, 0.0), (X0, 0.0)),
        ((east, DEPTH), (east, 0.0)),
        ((X0, DEPTH), (east, DEPTH)),
        ((X0, 8.5), (X0, DEPTH)),
        ((X0, 0.0), (X0, 5.5)),
    ] {
        wall(
            cli,
            file,
            basement,
            EXTERIOR,
            at(b, from.0, from.1),
            at(b, to.0, to.1),
            Some(GROUP_WALL_HEIGHT),
            &json!({}),
        )?;
    }

    // The core zone's walls and the apartment, drawn once on the ground storey and made groups.
    let mut core = vec![
        wall(
            cli,
            file,
            ground,
            PARTITION,
            at(b, -6.0, 4.0),
            at(b, X0, 4.0),
            Some(GROUP_WALL_HEIGHT),
            &json!({}),
        )?,
        wall(
            cli,
            file,
            ground,
            PARTITION,
            at(b, X0, 10.0),
            at(b, -6.0, 10.0),
            Some(GROUP_WALL_HEIGHT),
            &json!({}),
        )?,
        wall(
            cli,
            file,
            ground,
            PARTITION,
            at(b, -6.0, 10.0),
            at(b, -6.0, 4.0),
            Some(GROUP_WALL_HEIGHT),
            &json!({}),
        )?,
    ];
    let lobby = wall(
        cli,
        file,
        ground,
        PARTITION,
        at(b, X0, 5.5),
        at(b, X0, 8.5),
        Some(GROUP_WALL_HEIGHT),
        &json!({}),
    )?;
    insert(cli, file, "archbuilder.door.place", &lobby, 1.5, DOOR)?;
    core.push(lobby);
    let made = step(
        cli,
        file,
        "archbuilder.group.create",
        &json!({"name": group("Core"), "ids": core, "origin": at(b, X0, 5.5)}),
    )?;
    id(&made, "group", "archbuilder.group.create")?;
    step(
        cli,
        file,
        "archbuilder.wall.delete",
        &json!({"walls": core}),
    )?;

    let (x, y) = (X0, 0.0);
    let corridor = wall(
        cli,
        file,
        ground,
        PARTITION,
        at(b, x, y + UNIT_DEPTH),
        at(b, x + PITCH, y + UNIT_DEPTH),
        Some(GROUP_WALL_HEIGHT),
        &json!({}),
    )?;
    insert(cli, file, "archbuilder.door.place", &corridor, 1.0, DOOR)?;
    let facade = wall(
        cli,
        file,
        ground,
        EXTERIOR,
        at(b, x + PITCH, y),
        at(b, x, y),
        Some(GROUP_WALL_HEIGHT),
        &json!({}),
    )?;
    insert(cli, file, "archbuilder.window.place", &facade, 1.7, WINDOW)?;
    insert(cli, file, "archbuilder.window.place", &facade, 5.1, WINDOW)?;
    let party_west = wall(
        cli,
        file,
        ground,
        PARTITION,
        at(b, x, y),
        at(b, x, y + UNIT_DEPTH),
        Some(GROUP_WALL_HEIGHT),
        &json!({}),
    )?;
    let unit = [corridor, facade, party_west];
    step(
        cli,
        file,
        "archbuilder.group.create",
        &json!({"name": group("Apartment"), "ids": unit, "origin": at(b, X0, 0.0)}),
    )?;
    step(
        cli,
        file,
        "archbuilder.wall.delete",
        &json!({"walls": unit}),
    )?;

    // The core group, the apartments (south side as drawn, north side turned half a circle) and
    // the open ends on every storey from the ground up, then floors.
    for (k, storey) in ids.iter().enumerate() {
        step(
            cli,
            file,
            "archbuilder.group.place",
            &json!({"group": group("Core"), "storey": storey, "origin": at(b, X0, 5.5)}),
        )?;
        if k > 0 {
            for n in 0..UNITS_PER_SIDE {
                let x = X0 + PITCH * n as f64;
                step(
                    cli,
                    file,
                    "archbuilder.group.place",
                    &json!({"group": group("Apartment"), "storey": storey, "origin": at(b, x, 0.0)}),
                )?;
                step(
                    cli,
                    file,
                    "archbuilder.group.place",
                    &json!({"group": group("Apartment"), "storey": storey,
                            "origin": at(b, x + PITCH, DEPTH), "rotation": PI}),
                )?;
            }
            // The ends the apartments leave open: the south apartment's east, the corridor's east
            // and the north apartment's west.
            for (from, to, at_window) in [
                ((east, 5.5), (east, 0.0), 2.0),
                ((east, 8.5), (east, 5.5), 1.5),
                ((X0, 8.5), (X0, DEPTH), 3.8),
            ] {
                let end = wall(
                    cli,
                    file,
                    storey,
                    EXTERIOR,
                    at(b, from.0, from.1),
                    at(b, to.0, to.1),
                    None,
                    &json!({}),
                )?;
                insert(
                    cli,
                    file,
                    "archbuilder.window.place",
                    &end,
                    at_window,
                    WINDOW,
                )?;
            }
        }
        step(
            cli,
            file,
            "archbuilder.floor.create",
            &json!({"storey": storey, "points": outline(b),
                    "name": format!("{} slab {k}", b.name)}),
        )?;
    }

    // The cores: a U stair per storey but the top one, and one elevator from the basement up.
    for storey in &ids[..ids.len() - 1] {
        step(
            cli,
            file,
            "archbuilder.stair.create",
            &json!({"start": at(b, -5.5, 4.6), "to": at(b, -5.5, 8.0), "storey": storey,
                    "width": 1.0, "shape": "u_turn"}),
        )?;
    }
    step(
        cli,
        file,
        "archbuilder.elevator.create",
        &json!({"storey": basement, "center": at(b, -1.4, 7.0), "to": at(b, X0, 7.0)}),
    )?;

    // A curved lobby screen in the corridor of the ground storey.
    wall(
        cli,
        file,
        ground,
        PARTITION,
        at(b, 10.0, 6.3),
        at(b, 14.0, 6.3),
        Some(GROUP_WALL_HEIGHT),
        &json!({"bulge": 0.3}),
    )?;

    // The roof of the top storey: flat on one block, pitched on the other.
    let top = &ids[ids.len() - 1];
    let slope = if b.pitched { "30 deg" } else { "1 deg" };
    step(
        cli,
        file,
        "archbuilder.roof.create",
        &json!({"storey": top, "points": outline(b), "slope": slope, "overhang": 0.4,
                "base_offset": 3.0, "name": format!("{} roof", b.name)}),
    )?;
    Ok(())
}

/// Builds fixture A in `file`, a new package.
///
/// # Errors
///
/// The first step the document refuses.
pub fn build(cli: &Cli, file: &Path) -> Result<(), Failure> {
    let created = cli.run(
        file,
        "archbuilder.project.new",
        &json!({"name": "Housing block", "length_unit": "millimeter"}),
        true,
    )?;
    let initial: Vec<String> = created
        .get("storeys")
        .and_then(Value::as_array)
        .map(|s| {
            s.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if initial.len() != 3 {
        return Err(format!(
            "archbuilder.project.new: expected three storeys, got {}",
            initial.len()
        ));
    }
    let building = id(&created, "building", "archbuilder.project.new")?;
    step(
        cli,
        file,
        "archbuilder.building.rename",
        &json!({"building": building, "name": BLOCKS[0].name}),
    )?;
    let mut first = Some((building, initial));
    for b in &BLOCKS {
        let started = Instant::now();
        let ids = storeys(cli, file, b, &mut first)?;
        block(cli, file, b, &ids)?;
        println!(
            "  {} built in {:.0} s",
            b.name,
            started.elapsed().as_secs_f64()
        );
    }
    Ok(())
}

/// The objects of `dump` of `type_key`.
fn objects<'a>(dump: &'a Value, type_key: &'a str) -> impl Iterator<Item = &'a Value> {
    dump.get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(move |o| o.get("type_key").and_then(Value::as_str) == Some(type_key))
}

/// The text of `value` at `key`.
fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .pointer(&format!("/values/{key}"))
        .and_then(Value::as_str)
}

/// What `differences` does not read: the storeys of each building with their lowest and highest
/// elevation, the instances of each group definition, and the curved walls.
fn structure_differences(dump: &Value, expected: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let id_of = |o: &Value| o.get("id").and_then(Value::as_str).map(str::to_owned);
    let elevations: std::collections::HashMap<String, f64> = objects(dump, "archbuilder.level")
        .filter_map(|l| Some((id_of(l)?, l.pointer("/values/elevation")?.as_f64()?)))
        .collect();
    for (name, want) in expected
        .get("buildings")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let Some(building) = objects(dump, "archbuilder.building")
            .find(|b| text(b, "name") == Some(name))
            .and_then(id_of)
        else {
            problems.push(format!("building {name}: not in the document"));
            continue;
        };
        let levels: Vec<f64> = objects(dump, "archbuilder.storey")
            .filter(|s| s.get("owner").and_then(Value::as_str) == Some(&building))
            .filter_map(|s| elevations.get(text(s, "level")?).copied())
            .collect();
        let low = levels.iter().copied().fold(f64::INFINITY, f64::min);
        let high = levels.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        for (what, got, key) in [
            ("storeys", levels.len() as f64, "storeys"),
            ("lowest level", low, "lowest"),
            ("highest level", high, "highest"),
        ] {
            let wanted = want.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
            if (got - wanted).abs() > 1e-3 {
                problems.push(format!("building {name}: {what} {got}, expected {wanted}"));
            }
        }
    }
    for (name, want) in expected
        .get("groups")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let definition = objects(dump, "archbuilder.group")
            .find(|g| text(g, "name") == Some(name))
            .and_then(id_of);
        let found = objects(dump, "archbuilder.group_instance")
            .filter(|i| text(i, "definition").map(str::to_owned) == definition)
            .count();
        if Some(found as u64) != want.as_u64() {
            problems.push(format!("group {name}: {found} instances, expected {want}"));
        }
    }
    if let Some(want) = expected.get("curved_walls").and_then(Value::as_u64) {
        let curved = objects(dump, "archbuilder.wall")
            .filter(|w| {
                w.pointer("/values/bulge")
                    .and_then(Value::as_f64)
                    .is_some_and(|b| b != 0.0)
                    && w.get("owner").and_then(Value::as_str).is_some_and(|o| {
                        objects(dump, "archbuilder.storey")
                            .any(|s| s.get("id").and_then(Value::as_str) == Some(o))
                    })
            })
            .count();
        if curved as u64 != want {
            problems.push(format!("curved walls: {curved}, expected {want}"));
        }
    }
    problems
}

/// The task body of `cargo xtask fixture --name a`: build, compare, reopen and compare again.
///
/// # Errors
///
/// The first refused step, a difference from the expectations, or a document that does not
/// reopen unchanged.
pub fn task(cli: &Cli, out: &Path) -> Result<(), Failure> {
    let file = out.join(format!("{FIXTURE_A}.archb"));
    let _ = std::fs::remove_file(&file);
    let started = Instant::now();
    build(cli, &file)?;
    let built = started.elapsed().as_secs_f64();
    let dump = cli.inspect_checked(&file)?;
    let expected = expectations(FIXTURE_A)?;
    let mut problems = differences(&dump, &expected);
    problems.extend(structure_differences(&dump, &expected));
    let checked = expected.as_object().map_or(0, |o| o.len());
    crate::report("fixture-a", checked, "expectation groups hold", problems)?;
    // A second process reads the saved file: the same objects, and it validates.
    let again = cli.inspect_checked(&file)?;
    if dump != again {
        return Err("fixture-a: the reopened document differs from the saved one".to_owned());
    }
    cli.validate(&file)?;
    let bytes = std::fs::metadata(&file).map_or(0, |m| m.len());
    let count = |key: &str| dump.get(key).and_then(Value::as_array).map_or(0, Vec::len);
    println!(
        "fixture-a: {} ({} objects, {} walls, {} doors, {} windows, {bytes} bytes, built in {built:.0} s, reopened and validated)",
        file.display(),
        count("objects"),
        count("walls"),
        count("doors"),
        count("windows")
    );
    Ok(())
}
