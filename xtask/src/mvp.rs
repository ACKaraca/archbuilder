//! The MVP scenario: a small house drawn from an empty project to a published PDF set, driven only
//! through the command set of the headless CLI.
//!
//! The steps follow the path a person takes: a project from a template, two storeys, walls with
//! typed lengths, doors and windows, a floor and a roof, named rooms, a dimension chain, door tags
//! and a note in the ground plan, a door and a room schedule, a section, two sheets and a PDF.
//! The expected contents are in `fixtures/mvp/expected.json`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::fixture::{self, Cli, id};
use crate::workspace::Failure;

/// The name of the scenario's document and of its directory under `fixtures/`.
pub const MVP: &str = "mvp";
/// The name of the door schedule.
pub const DOOR_SCHEDULE: &str = "Door schedule";
/// The name of the room schedule.
pub const ROOM_SCHEDULE: &str = "Room schedule";

const EXTERIOR: &str = "Exterior masonry cavity";
const PARTITION: &str = "Interior partition 100";
const DOOR: &str = "Single 900 × 2100";
const WINDOW: &str = "Window 1200 × 1500";
/// The corners of the house, in meters, clockwise: the exterior face of a wall is on the left of
/// its baseline, so a clockwise shell has its exterior faces outside.
const CORNERS: [[f64; 2]; 4] = [[0.0, 0.0], [0.0, 6.0], [9.0, 6.0], [9.0, 0.0]];
/// How far the page content is searched for the plan, in millimeters (an A1 sheet's middle).
const PAGE_X: (f64, f64) = (100.0, 740.0);
const PAGE_Y: (f64, f64) = (100.0, 500.0);
const MM_PER_POINT: f64 = 25.4 / 72.0;

/// What a build leaves behind for the checks.
pub struct Built {
    /// The document.
    pub file: PathBuf,
    /// The PDF of the sheets.
    pub pdf: PathBuf,
    /// The answer of the publish command.
    pub published: Value,
}

/// The template the project starts from: a saved project in millimeters.
fn make_template(cli: &Cli, out: &Path) -> Result<PathBuf, Failure> {
    let template = out.join("mvp-template.archb");
    let _ = fs::remove_file(&template);
    cli.run(
        &template,
        "archbuilder.project.new",
        &json!({"name": "House template", "length_unit": "millimeter"}),
        true,
    )?;
    Ok(template)
}

/// Builds the scenario's document in `out` and publishes its sheets.
///
/// # Errors
///
/// The first step the document refuses.
#[allow(
    clippy::too_many_lines,
    reason = "the scenario: one step after another, in the order a person draws a house"
)]
pub fn build(cli: &Cli, out: &Path) -> Result<Built, Failure> {
    let template = make_template(cli, out)?;
    let file = out.join(format!("{MVP}.archb"));
    let pdf = out.join(format!("{MVP}.pdf"));
    let _ = fs::remove_file(&file);
    let _ = fs::remove_file(&pdf);

    // 1. A new project from the template; the template is only read.
    cli.run(
        &file,
        "archbuilder.file.new_from_template",
        &json!({"path": template.to_string_lossy()}),
        true,
    )?;
    let dump = cli.inspect(&file)?;
    let objects = |key: &str| -> Vec<String> {
        dump.get("objects")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter(|o| o.get("type_key").and_then(Value::as_str) == Some(key))
                    .filter_map(|o| o.get("id").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let storeys = objects("archbuilder.storey");
    let (Some(ground), Some(second), Some(third)) =
        (storeys.first(), storeys.get(1), storeys.get(2))
    else {
        return Err(format!(
            "new_from_template: expected three storeys, got {}",
            storeys.len()
        ));
    };
    let (ground, second, third) = (ground.clone(), second.clone(), third.clone());
    let building = objects("archbuilder.building")
        .first()
        .cloned()
        .ok_or("new_from_template: no building")?;
    let project = objects("archbuilder.project")
        .first()
        .cloned()
        .ok_or("new_from_template: no project")?;
    cli.run(
        &file,
        "archbuilder.object.rename",
        &json!({"object": project, "name": "Maple House"}),
        false,
    )?;

    // 2. Two storeys: the template's upper two are replaced by one at a typed elevation.
    for storey in [&second, &third] {
        cli.run(
            &file,
            "archbuilder.storey.delete",
            &json!({"storey": storey}),
            false,
        )?;
    }
    let first = cli.run(
        &file,
        "archbuilder.storey.add",
        &json!({"building": building, "name": "First Floor", "elevation": "3.2 m"}),
        false,
    )?;
    let first = id(&first, "storey", "archbuilder.storey.add")?;

    // 3. Exterior and interior walls; thickness and height are typed with their units.
    let shell = |cli: &Cli, storey: &str| -> Result<Vec<String>, Failure> {
        let mut walls = Vec::new();
        for k in 0..4 {
            let wall = cli.run(
                &file,
                "archbuilder.wall.create",
                &json!({"start": CORNERS[k], "end": CORNERS[(k + 1) % 4], "storey": storey,
                        "type": EXTERIOR, "location_line": "exterior",
                        "height": "3.2 m"}),
                false,
            )?;
            walls.push(id(&wall, "wall", "archbuilder.wall.create")?);
        }
        Ok(walls)
    };
    let partition = |cli: &Cli, storey: &str, from: [f64; 2], to: [f64; 2], thickness: &str| {
        let wall = cli.run(
            &file,
            "archbuilder.wall.create",
            &json!({"start": from, "end": to, "storey": storey, "type": PARTITION,
                    "thickness": thickness, "height": "3.2 m"}),
            false,
        )?;
        id(&wall, "wall", "archbuilder.wall.create")
    };
    let ground_shell = shell(cli, &ground)?;
    let hall = partition(cli, &ground, [4.5, 0.0], [4.5, 6.0], "100 mm")?;
    let split = partition(cli, &ground, [4.5, 3.0], [9.0, 3.0], "150 mm")?;
    let first_shell = shell(cli, &first)?;
    let upper = partition(cli, &first, [4.5, 0.0], [4.5, 6.0], "100 mm")?;

    // 4. Doors and windows by distance along their wall.
    let place = |cli: &Cli, command: &str, wall: &str, distance: f64, kind: &str| {
        cli.run(
            &file,
            command,
            &json!({"wall": wall, "distance": distance, "type": kind}),
            false,
        )
    };
    let mut doors = Vec::new();
    for (wall, distance) in [(&ground_shell[3], 2.0), (&hall, 1.5), (&split, 2.0)] {
        let door = place(cli, "archbuilder.door.place", wall, distance, DOOR)?;
        doors.push(id(&door, "insert", "archbuilder.door.place")?);
    }
    place(
        cli,
        "archbuilder.window.place",
        &ground_shell[3],
        6.5,
        WINDOW,
    )?;
    place(
        cli,
        "archbuilder.window.place",
        &ground_shell[1],
        2.0,
        WINDOW,
    )?;
    place(
        cli,
        "archbuilder.window.place",
        &ground_shell[1],
        6.5,
        WINDOW,
    )?;
    place(cli, "archbuilder.door.place", &upper, 3.0, DOOR)?;
    place(
        cli,
        "archbuilder.window.place",
        &first_shell[3],
        2.0,
        WINDOW,
    )?;
    place(
        cli,
        "archbuilder.window.place",
        &first_shell[3],
        6.5,
        WINDOW,
    )?;

    // 5. A floor on each storey and a roof on the shell of the upper one.
    for (storey, walls, name) in [
        (&ground, &ground_shell, "Ground slab"),
        (&first, &first_shell, "First slab"),
    ] {
        cli.run(
            &file,
            "archbuilder.floor.create",
            &json!({"storey": storey, "walls": walls, "name": name}),
            false,
        )?;
    }
    cli.run(
        &file,
        "archbuilder.roof.create",
        &json!({"storey": first, "walls": first_shell}),
        false,
    )?;

    // 6. Rooms with names, by a point inside the region their walls close.
    for (storey, number, name, at) in [
        (&ground, "G1", "Living room", [2.2, 3.0]),
        (&ground, "G2", "Kitchen", [6.7, 1.5]),
        (&ground, "G3", "Study", [6.7, 4.5]),
        (&first, "F1", "Bedroom 1", [2.2, 3.0]),
        (&first, "F2", "Bedroom 2", [6.7, 3.0]),
    ] {
        cli.run(
            &file,
            "archbuilder.room.place",
            &json!({"storey": storey, "points": [at], "number": number, "name": name}),
            false,
        )?;
    }

    // 7. The ground plan: a dimension chain along the south wall, door tags and a note.
    cli.run(
        &file,
        "archbuilder.annotation.wall_dimension",
        &json!({"view": ground, "wall": ground_shell[3], "offset": 1.0}),
        false,
    )?;
    for door in &doors {
        cli.run(
            &file,
            "archbuilder.annotation.tag",
            &json!({"view": ground, "element": door}),
            false,
        )?;
    }
    cli.run(
        &file,
        "archbuilder.annotation.text",
        &json!({"view": ground, "text": "Cavity masonry 365 mm, partitions 100 and 150 mm", "at": [0.0, 7.5]}),
        false,
    )?;

    // 8. A door schedule and a room schedule, with the columns the housing project reads.
    let door_schedule = cli.run(
        &file,
        "archbuilder.schedule.create",
        &json!({"name": DOOR_SCHEDULE, "category": "doors"}),
        false,
    )?;
    let door_schedule = id(&door_schedule, "schedule", "archbuilder.schedule.create")?;
    cli.run(
        &file,
        "archbuilder.schedule.create",
        &json!({"name": ROOM_SCHEDULE, "category": "rooms"}),
        false,
    )?;

    // 9. A section through the kitchen wall, looking north.
    let section = cli.run(
        &file,
        "archbuilder.view.create_section",
        &json!({"start": [-1.0, 1.5], "end": [10.0, 1.5], "name": "Section A"}),
        false,
    )?;
    let section = id(&section, "view", "archbuilder.view.create_section")?;

    // 10. Two sheets: the plans, then the section.
    let dump = cli.inspect(&file)?;
    let view_of = |storey: &str| -> Result<String, Failure> {
        dump.get("objects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|o| {
                o.get("type_key").and_then(Value::as_str) == Some("archbuilder.plan_view")
                    && o.get("owner").and_then(Value::as_str) == Some(storey)
            })
            .and_then(|o| o.get("id").and_then(Value::as_str).map(str::to_owned))
            .ok_or_else(|| format!("storey {storey} has no plan view"))
    };
    let (plan0, plan1) = (view_of(&ground)?, view_of(&first)?);
    let plans = cli.run(
        &file,
        "archbuilder.sheet.create",
        &json!({"number": "A-101", "name": "Plans"}),
        false,
    )?;
    let plans = id(&plans, "sheet", "archbuilder.sheet.create")?;
    let sections = cli.run(
        &file,
        "archbuilder.sheet.create",
        &json!({"number": "A-201", "name": "Section"}),
        false,
    )?;
    let sections = id(&sections, "sheet", "archbuilder.sheet.create")?;
    for (sheet, view, x, y) in [
        (&plans, plan0.as_str(), 250.0, 300.0),
        (&plans, plan1.as_str(), 550.0, 300.0),
        (&sections, section.as_str(), 400.0, 300.0),
    ] {
        cli.run(
            &file,
            "archbuilder.sheet.place_view",
            &json!({"sheet": sheet, "view": view, "x": x, "y": y}),
            false,
        )?;
    }

    // The door schedule on the plans sheet, top left inside the frame (an A1 sheet is 594 mm high).
    cli.run(
        &file,
        "archbuilder.sheet.place_item",
        &json!({"sheet": plans, "kind": "schedule", "schedule": door_schedule, "x": 20.0, "y": 570.0}),
        false,
    )?;

    // 11. Publish every sheet to one PDF.
    let published = cli.run(
        &file,
        "archbuilder.file.publish_pdf",
        &json!({"path": pdf.to_string_lossy(), "language": "en"}),
        false,
    )?;
    Ok(Built {
        file,
        pdf,
        published,
    })
}

/// The number of pages of a PDF this product wrote (a page object is `/Type /Page`, the tree is
/// `/Type /Pages`).
#[must_use]
pub fn pages(pdf: &[u8]) -> usize {
    let text = String::from_utf8_lossy(pdf);
    text.matches("/Type /Page").count() - text.matches("/Type /Pages").count()
}

/// The compressed streams of a PDF as text, one after the other; a stream that is not deflated is
/// left out.
#[must_use]
pub fn content(pdf: &[u8]) -> String {
    const START: &[u8] = b"\nstream\n";
    let mut text = String::new();
    let mut rest = pdf;
    while let Some(at) = rest.windows(START.len()).position(|w| w == START) {
        rest = &rest[at + START.len()..];
        if let Ok(data) = miniz_oxide::inflate::decompress_to_vec_zlib(rest) {
            text.push_str(&String::from_utf8_lossy(&data));
            text.push('\n');
        }
    }
    text
}

/// The lengths in millimeters of the horizontal runs of the page content that lies in the middle
/// of the sheet (the drawing; the border and the title block lie outside it): straight segments
/// on one line that touch end to end make one run, so a dimension chain is measured whole.
#[must_use]
pub fn horizontal_runs(text: &str) -> Vec<f64> {
    let mut previous: Option<(f64, f64)> = None;
    // The segments by their height in hundredths of a millimeter (positive, so the bits order).
    let mut rows: std::collections::BTreeMap<u64, Vec<(f64, f64)>> =
        std::collections::BTreeMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [a, b, op] = parts[..] else {
            continue;
        };
        let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) else {
            continue;
        };
        let at = (a * MM_PER_POINT, b * MM_PER_POINT);
        match op {
            "m" => previous = Some(at),
            "l" => {
                if let Some(from) = previous
                    && (from.1 - at.1).abs() < 1e-3
                    && (PAGE_X.0..PAGE_X.1).contains(&at.0)
                    && (PAGE_Y.0..PAGE_Y.1).contains(&at.1)
                {
                    rows.entry((at.1 * 100.0).round().to_bits())
                        .or_default()
                        .push((from.0.min(at.0), from.0.max(at.0)));
                }
                previous = Some(at);
            }
            _ => {}
        }
    }
    let mut runs = Vec::new();
    for mut segments in rows.into_values() {
        segments.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut run: Option<(f64, f64)> = None;
        for (start, end) in segments {
            run = match run {
                Some((from, to)) if start <= to + 1e-3 => Some((from, to.max(end))),
                Some((from, to)) => {
                    runs.push(to - from);
                    Some((start, end))
                }
                None => Some((start, end)),
            };
        }
        runs.extend(run.map(|(from, to)| to - from));
    }
    runs
}

/// The differences between the built document and `fixtures/mvp/expected.json`.
///
/// # Errors
///
/// The failure of a read that the comparison needs.
pub fn check(cli: &Cli, built: &Built, notes: &mut Vec<String>) -> Result<Vec<String>, Failure> {
    let expected = fixture::expectations(MVP)?;
    let dump = cli.inspect(&built.file)?;
    let mut problems = fixture::differences(&dump, &expected);
    if let Some(want) = expected.get("rooms").and_then(Value::as_object) {
        let rooms = dump.get("rooms").and_then(Value::as_array);
        for (number, area) in want {
            let found = rooms
                .into_iter()
                .flatten()
                .find(|r| r.get("number").and_then(Value::as_str) == Some(number))
                .and_then(|r| r.get("area").and_then(Value::as_f64));
            match (found, area.as_f64()) {
                (Some(found), Some(want)) if (found - want).abs() <= 1e-3 => {}
                (found, _) => {
                    problems.push(format!("room {number}: {found:?} m², expected {area}"))
                }
            }
        }
    }
    for (name, rows) in expected
        .get("schedules")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let csv = cli.schedule_csv(&built.file, name)?;
        // The rows below the header, without the totals line.
        let found = csv
            .lines()
            .skip(1)
            .filter(|line| !line.starts_with("Total,"))
            .count();
        if Some(found as u64) != rows.as_u64() {
            problems.push(format!("{name}: {found} rows, expected {rows}"));
        }
    }
    let pdf = fs::read(&built.pdf).map_err(|e| format!("{}: {e}", built.pdf.display()))?;
    let (pages, runs) = (pages(&pdf), horizontal_runs(&content(&pdf)));
    if let Some(want) = expected.pointer("/pdf/pages").and_then(Value::as_u64)
        && pages as u64 != want
    {
        problems.push(format!("pdf pages: {pages}, expected {want}"));
    }
    if let Some(want) = expected.pointer("/pdf/sheets").and_then(Value::as_u64)
        && built
            .published
            .get("sheets")
            .and_then(Value::as_array)
            .map_or(0, Vec::len) as u64
            != want
    {
        problems.push(format!("published sheets differ from the expected {want}"));
    }
    // At 1:100 the 9.0 m long south facade and its dimension chain measure 90 mm on the page.
    for want in expected
        .pointer("/pdf/runs_mm")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
    {
        if !runs.iter().any(|run| (run - want).abs() <= 0.02) {
            problems.push(format!("pdf: no straight run of {want} mm on the pages"));
        }
    }
    notes.push(format!("{} bytes, {pages} pages", pdf.len()));
    Ok(problems)
}

/// Reopens a copy of the document in a second process and lists what differs from the saved one.
///
/// # Errors
///
/// The failure of the copy or of a read.
pub fn reopened(cli: &Cli, built: &Built, out: &Path) -> Result<Vec<String>, Failure> {
    let copy = out.join(format!("{MVP}-copy.archb"));
    fs::copy(&built.file, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    let (saved, again) = (cli.inspect(&built.file)?, cli.inspect(&copy)?);
    let mut problems = Vec::new();
    for key in [
        "walls", "doors", "windows", "floors", "rooms", "stairs", "objects", "schedule",
    ] {
        if saved.get(key) != again.get(key) {
            problems.push(format!("{key} differ after reopening"));
        }
    }
    for name in [DOOR_SCHEDULE, ROOM_SCHEDULE] {
        if cli.schedule_csv(&built.file, name)? != cli.schedule_csv(&copy, name)? {
            problems.push(format!("{name} differs after reopening"));
        }
    }
    cli.validate(&copy)?;
    let _ = fs::remove_file(&copy);
    Ok(problems)
}
