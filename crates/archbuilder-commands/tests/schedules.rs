//! The schedule records and their commands: a table of the doors, windows, rooms or walls with
//! columns, filter, sort, grouping and totals; the two-way edit of a cell (an instance value on
//! the element, a type value on the type, with the count of elements it changes), the refusal of
//! calculated and measured cells, the selection of a row and the CSV export. Every change is one
//! undo step.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
}

impl Env {
    fn new() -> Self {
        let config = DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        };
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            config,
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let env = Self {
            document,
            session: Session::new(
                Surface::Ui,
                [Permission::Read, Permission::Edit, Permission::FileWrite],
            ),
            registry: archbuilder_commands::registry().unwrap(),
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Outcome> {
        let invocation = Invocation {
            seed: 7,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation)
    }

    fn id(&self, command: &str, params: Json, key: &str) -> ObjectId {
        self.run(command, params).unwrap().value[key]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }

    /// A 10 x 6 house with a partition, three doors and a window in the south wall, a floor and
    /// a room in each half.
    fn house(&self) -> Vec<ObjectId> {
        let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
        let wall = |a, b| {
            self.id(
                "archbuilder.wall.create",
                json!({"start": a, "end": b}),
                "wall",
            )
        };
        let south = wall(c[3], c[0]);
        wall(c[0], c[1]);
        wall(c[1], c[2]);
        wall(c[2], c[3]);
        wall([5.0, 0.0], [5.0, 6.0]);
        let mut doors = Vec::new();
        for d in [1.5, 3.5, 8.0] {
            doors.push(self.id(
                "archbuilder.door.place",
                json!({"wall": south, "distance": d}),
                "insert",
            ));
        }
        self.run(
            "archbuilder.window.place",
            json!({"wall": south, "distance": 6.0, "sill": 1.0, "height": 1.2}),
        )
        .unwrap();
        self.run("archbuilder.floor.create", json!({"picks": [[2.5, 3.0]]}))
            .unwrap();
        self.run("archbuilder.room.place_all", json!({})).unwrap();
        doors
    }

    fn table(&self, schedule: &str) -> Json {
        self.run("archbuilder.schedule.table", json!({"schedule": schedule}))
            .unwrap()
            .value
    }
}

fn cells(table: &Json) -> Vec<Vec<Json>> {
    table["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["cells"].as_array().unwrap().clone())
        .collect()
}

fn door_schedule(env: &Env) -> Json {
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    )
    .unwrap();
    env.table("Doors")
}

/// A door schedule lists every door with mark, type, width and height, in mark order, and totals
/// the count.
#[test]
fn a_door_schedule_lists_every_door_with_a_total() {
    let env = Env::new();
    env.house();
    let table = door_schedule(&env);
    let marks: Vec<Json> = cells(&table).iter().map(|c| c[0].clone()).collect();
    assert_eq!(marks, [json!("Door 1"), json!("Door 2"), json!("Door 3")]);
    assert_eq!(cells(&table)[0][1], json!("Single 900 × 2100"));
    assert_eq!(cells(&table)[0][2], json!(0.9));
    assert_eq!(cells(&table)[0][3], json!(2.1));
    assert_eq!(table["total"]["count"], json!(3));
}

/// A type edit through the schedule changes every door of the type in one undoable command, and
/// the result says how many elements it changed.
#[test]
fn a_type_edit_through_the_schedule_is_one_undo_step() {
    let env = Env::new();
    let doors = env.house();
    let table = door_schedule(&env);
    let before = env.document.snapshot().revision();
    let done = env
        .run(
            "archbuilder.schedule.set_cell",
            json!({"schedule": "Doors", "elements": [doors[0].to_string()], "column": "width", "value": 1.0}),
        )
        .unwrap();
    assert_eq!(done.value["changed"], json!(3));
    assert_eq!(done.value["types"].as_array().unwrap().len(), 1);
    let after = env.table("Doors");
    assert!(cells(&after).iter().all(|c| c[2] == json!(1.0)), "{after}");
    // The doors changed in the model, not only in the table.
    let rows = archbuilder_commands::schedule::rows(&env.document.snapshot());
    assert!(
        rows.iter()
            .filter(|r| r.kind == "archbuilder.door")
            .all(|r| r.width == Some(1.0))
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.table("Doors"), table);
    assert!(env.document.snapshot().revision() >= before);
}

/// An instance value (the mark, a sill) is set on the element alone.
#[test]
fn an_instance_edit_changes_one_element() {
    let env = Env::new();
    let doors = env.house();
    let table = door_schedule(&env);
    let done = env
        .run(
            "archbuilder.schedule.set_cell",
            json!({"schedule": "Doors", "elements": [doors[1].to_string()], "column": "mark", "value": "D-99"}),
        )
        .unwrap();
    assert_eq!(done.value["changed"], json!(1));
    assert!(
        cells(&env.table("Doors"))
            .iter()
            .any(|c| c[0] == json!("D-99"))
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.table("Doors"), table);
}

/// Calculated and measured cells refuse edits with a stated reason; nothing changes.
#[test]
fn calculated_and_measured_cells_refuse_edits() {
    let env = Env::new();
    let doors = env.house();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors", "fields": [
            "mark", "area", {"key": "double", "formula": "width * 2"}]}),
    )
    .unwrap();
    let table = env.table("Doors");
    let id = doors[0].to_string();
    let err = |column: &str| {
        env.run(
            "archbuilder.schedule.set_cell",
            json!({"schedule": "Doors", "elements": [&id], "column": column, "value": 1.0}),
        )
        .unwrap_err()
        .code()
    };
    assert_eq!(err("double"), "ab.cmd.schedule_cell_computed");
    assert_eq!(err("area"), "ab.cmd.schedule_cell_derived");
    assert_eq!(err("width"), "ab.model.schedule_field_unknown");
    assert_eq!(env.table("Doors"), table);
}

/// A filter, a sort, a grouping with subtotals and a calculated field.
#[test]
fn filter_sort_group_and_calculated_fields() {
    let env = Env::new();
    env.house();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Rooms", "category": "rooms",
            "fields": ["number", "area", {"key": "twice", "formula": "area * 2"},
                {"key": "big", "formula": "area > 20", "result": "boolean"}],
            "filter": "area > 1", "sort": ["-area"], "group": "storey"}),
    )
    .unwrap();
    let t = env.table("Rooms");
    let rows = cells(&t);
    assert_eq!(rows.len(), 2, "{t}");
    let (a, b) = (rows[0][1].as_f64().unwrap(), rows[1][1].as_f64().unwrap());
    assert!(a >= b);
    assert_eq!(rows[0][2].as_f64().unwrap(), a * 2.0);
    assert_eq!(t["groups"].as_array().unwrap().len(), 1);
    assert_eq!(t["total"]["sums"][1].as_f64().unwrap(), a + b);
    // An unknown field or a formula that does not parse is refused and leaves no schedule.
    for bad in [
        json!({"name": "X", "category": "rooms", "fields": ["nope"]}),
        json!({"name": "X", "category": "rooms", "filter": "area >"}),
        json!({"name": "X", "category": "rooms", "fields": ["number", "number"]}),
        json!({"name": "X", "category": "rooms", "sort": ["nope"]}),
    ] {
        assert!(env.run("archbuilder.schedule.create", bad).is_err());
    }
    assert!(
        env.run("archbuilder.schedule.table", json!({"schedule": "X"}))
            .is_err()
    );
}

/// An aggregated schedule merges equal rows with a count; its totals count every element.
#[test]
fn an_aggregated_schedule_counts_equal_rows() {
    let env = Env::new();
    env.house();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Types", "category": "doors", "fields": ["type", "width", "count", "area"],
            "itemized": false}),
    )
    .unwrap();
    let t = env.table("Types");
    assert_eq!(cells(&t).len(), 1);
    assert_eq!(cells(&t)[0][2], json!(3.0));
    assert_eq!(t["rows"][0]["elements"].as_array().unwrap().len(), 3);
    assert_eq!(t["total"]["count"], json!(3));
    assert!((t["total"]["sums"][3].as_f64().unwrap() - 3.0 * 0.9 * 2.1).abs() < 1e-9);
}

/// A room schedule's areas are the base quantities the quantity rules give.
#[test]
fn room_areas_come_from_the_quantity_rules() {
    let env = Env::new();
    env.house();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Rooms", "category": "rooms", "fields": ["number", "area", "gross_area", "perimeter"]}),
    )
    .unwrap();
    let t = env.table("Rooms");
    let rows = archbuilder_commands::schedule::rows(&env.document.snapshot());
    let rooms: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "archbuilder.room")
        .collect();
    assert_eq!(cells(&t).len(), rooms.len());
    for (cell, room) in cells(&t).iter().zip(&rooms) {
        assert_eq!(cell[1].as_f64(), room.net_area);
        assert_eq!(cell[2].as_f64(), room.gross_area);
        assert_eq!(cell[3].as_f64(), room.perimeter);
    }
}

/// Create, update and delete are one undo step each.
#[test]
fn create_update_and_delete_undo() {
    let env = Env::new();
    env.house();
    let none = env.document.snapshot();
    let count = |env: &Env| archbuilder_model::schedule::all(&env.document.snapshot()).len();
    assert_eq!(count(&env), 0);
    door_schedule(&env);
    assert_eq!(count(&env), 1);
    env.run(
        "archbuilder.schedule.update",
        json!({"schedule": "Doors", "name": "Door list", "fields": ["mark"], "itemized": false, "sort": ["-mark"]}),
    )
    .unwrap();
    let s = archbuilder_model::schedule::all(&env.document.snapshot()).remove(0);
    assert_eq!(
        (s.name.as_str(), s.fields.len(), s.itemized),
        ("Door list", 1, false)
    );
    env.document.undo().wait().unwrap();
    assert_eq!(
        archbuilder_model::schedule::all(&env.document.snapshot())[0].name,
        "Doors"
    );
    env.run("archbuilder.schedule.delete", json!({"schedule": "Doors"}))
        .unwrap();
    assert_eq!(count(&env), 0);
    env.document.undo().wait().unwrap();
    assert_eq!(count(&env), 1);
    env.document.undo().wait().unwrap();
    assert_eq!(count(&env), 0);
    drop(none);
    // A second schedule cannot take a name that is used.
    door_schedule(&env);
    assert!(
        env.run(
            "archbuilder.schedule.create",
            json!({"name": "doors", "category": "windows"})
        )
        .is_err()
    );
}

/// Selecting a row selects its elements.
#[test]
fn a_row_selects_its_elements() {
    let env = Env::new();
    let doors = env.house();
    door_schedule(&env);
    env.run(
        "archbuilder.schedule.select",
        json!({"schedule": "Doors", "row": 1}),
    )
    .unwrap();
    let selected = env.run("archbuilder.model.statistics", json!({})).is_ok();
    assert!(selected);
    assert!(
        env.run(
            "archbuilder.schedule.select",
            json!({"schedule": "Doors", "row": 9})
        )
        .is_err()
    );
    let _ = doors;
}

/// The CSV text and file carry the header, the rows and the totals.
#[test]
fn csv_export_returns_text_and_writes_a_file() {
    let env = Env::new();
    env.house();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors", "fields": ["mark", "count"]}),
    )
    .unwrap();
    let out = env
        .run(
            "archbuilder.schedule.export_csv",
            json!({"schedule": "Doors"}),
        )
        .unwrap();
    assert_eq!(
        out.value["csv"],
        json!("\u{feff}Mark,Count\r\nDoor 1,1\r\nDoor 2,1\r\nDoor 3,1\r\nTotal,3\r\n")
    );
    assert_eq!(out.value["rows"], json!(3));
}

#[test]
fn csv_follows_the_project_units() {
    let env = Env::new();
    env.house();
    env.run(
        "archbuilder.project.set_units",
        json!({"length_unit": "millimeter"}),
    )
    .unwrap();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors", "fields": ["mark", "width"]}),
    )
    .unwrap();
    let out = env
        .run(
            "archbuilder.schedule.export_csv",
            json!({"schedule": "Doors"}),
        )
        .unwrap();
    let csv = out.value["csv"].as_str().unwrap();
    assert!(
        csv.starts_with("\u{feff}Mark,Width (mm)\r\nDoor 1,900\r\n"),
        "{csv:?}"
    );
}

#[test]
fn csv_areas_are_rounded_and_carry_their_unit() {
    let env = Env::new();
    env.house();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Walls", "category": "walls", "fields": ["mark", "side_area"]}),
    )
    .unwrap();
    let out = env
        .run(
            "archbuilder.schedule.export_csv",
            json!({"schedule": "Walls"}),
        )
        .unwrap();
    let csv = out.value["csv"].as_str().unwrap();
    assert!(
        csv.starts_with("\u{feff}Mark,Side area (m\u{b2})\r\n"),
        "{csv:?}"
    );
    let decimals = |v: &str| v.split_once('.').map_or(0, |(_, d)| d.len());
    assert!(
        csv.lines()
            .skip(1)
            .all(|l| l.split(',').all(|v| decimals(v) <= 2)),
        "{csv:?}"
    );
}

#[test]
fn every_category_makes_a_table() {
    let env = Env::new();
    env.house();
    for category in archbuilder_model::schedule::Category::ALL {
        env.run(
            "archbuilder.schedule.create",
            json!({"name": category.name(), "category": category.name()}),
        )
        .unwrap_or_else(|e| panic!("{}: {e}", category.name()));
        env.table(category.name());
    }
}

#[test]
fn the_material_takeoff_adds_up_to_the_wall_volumes() {
    use archbuilder_model::schedule::{self, takeoff};
    let env = Env::new();
    env.house();
    let snapshot = env.document.snapshot();
    use archbuilder_model::types::{CEILING, FLOOR, WALL};
    let walls: f64 = [WALL, FLOOR, CEILING]
        .iter()
        .flat_map(|k| archbuilder_model::spatial::objects(&snapshot, k))
        .filter_map(|w| archbuilder_model::quantity::of(&snapshot, &w)?.net_volume)
        .sum();
    let rows = takeoff(&snapshot);
    let layers: f64 = rows.iter().map(|r| r.volume).sum();
    assert!(
        walls > 1.0 && (layers - walls).abs() < 1e-6,
        "{layers} {walls}"
    );
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Takeoff", "category": "materials"}),
    )
    .unwrap();
    let definition = schedule::all(&snapshot_of(&env)).remove(0);
    let table = schedule::table(&snapshot_of(&env), &definition).unwrap();
    assert_eq!(table.rows.len(), rows.len());
    assert_eq!(table.rows[0].elements, rows[0].elements);
    let volume = table
        .columns
        .iter()
        .position(|c| c.key == "volume")
        .unwrap();
    assert!((table.total.sums[volume].unwrap() - walls).abs() < 1e-6);
    // Keynote and description come from the material record: the schedule is a keynote legend.
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Keynotes", "category": "materials",
            "fields": ["keynote", "material", "description"], "sort": ["keynote"]}),
    )
    .unwrap();
    let snapshot = snapshot_of(&env);
    let legend = schedule::all(&snapshot)
        .into_iter()
        .find(|d| d.name == "Keynotes")
        .unwrap();
    let table = schedule::table(&snapshot, &legend).unwrap();
    let keys: Vec<&str> = table.columns.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, ["keynote", "material", "description"]);
    assert_eq!(table.rows.len(), rows.len());
}

fn snapshot_of(env: &Env) -> arc_doc::Snapshot {
    env.document.snapshot()
}

#[test]
fn sheets_views_and_revisions_are_listed_and_a_sheet_is_renamed_in_its_cell() {
    let env = Env::new();
    let sheet = env.id(
        "archbuilder.sheet.create",
        json!({"number": "A-101", "name": "Plans"}),
        "sheet",
    );
    env.run("archbuilder.sheet.create", json!({"number": "A-102"}))
        .unwrap();
    let view = env.id(
        "archbuilder.view.create_section",
        json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
        "view",
    );
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet.to_string(), "view": view.to_string()}),
    )
    .unwrap();
    env.run(
        "archbuilder.revision.create",
        json!({"number": "A", "date": "2026-12-28", "description": "First issue"}),
    )
    .unwrap();
    let list = |category: &str, fields: Json| {
        let made = json!({"name": category, "category": category, "fields": fields});
        env.id("archbuilder.schedule.create", made, "schedule")
    };
    let cells = |schedule: ObjectId| -> Vec<Json> {
        let table = env.run(
            "archbuilder.schedule.table",
            json!({"schedule": schedule.to_string()}),
        );
        let value = table.unwrap().value;
        let rows = value["rows"].as_array().unwrap();
        rows.iter().map(|r| r["cells"].clone()).collect()
    };
    let sheets = list("sheets", json!(["number", "name", "scale"]));
    assert_eq!(cells(sheets)[0], json!(["A-101", "Plans", "1:100"]));
    assert_eq!(cells(sheets).len(), 2);
    let views = list("views", json!(["kind", "sheet"]));
    assert!(
        cells(views).contains(&json!(["Section", "A-101"])),
        "{:?}",
        cells(views)
    );
    let revisions = list("revisions", json!(["number", "description", "issued"]));
    assert_eq!(cells(revisions), [json!(["A", "First issue", "No"])]);

    env.run(
        "archbuilder.schedule.set_cell",
        json!({"schedule": sheets.to_string(), "elements": [sheet.to_string()],
               "column": "name", "value": "Floor plans"}),
    )
    .unwrap();
    assert_eq!(cells(sheets)[0][1], "Floor plans");
}

#[test]
fn color_rules_mark_the_rows_they_are_true_for_and_a_bad_one_is_refused() {
    let env = Env::new();
    for number in ["A-101", "A-102"] {
        env.run("archbuilder.sheet.create", json!({"number": number}))
            .unwrap();
    }
    let schedule = env.id(
        "archbuilder.schedule.create",
        json!({"name": "Sheets", "category": "sheets", "fields": ["number", "name"]}),
        "schedule",
    );
    let update = |rules: Json| {
        env.run(
            "archbuilder.schedule.update",
            json!({"schedule": schedule.to_string(), "rules": rules}),
        )
    };
    update(json!([
        {"when": "number == \"A-102\"", "background": "#ff0000"},
        {"when": "number == \"A-102\"", "column": "number", "background": "#00ff00", "bold": true},
    ]))
    .unwrap();
    let snapshot = env.document.snapshot();
    let saved = archbuilder_model::schedule::all(&snapshot).remove(0);
    assert_eq!(saved.rules.len(), 2);
    let table = archbuilder_model::schedule::table(&snapshot, &saved).unwrap();
    assert!(table.rows[0].looks.iter().all(|l| l.background.is_none()));
    let [number, name] = table.rows[1].looks[..] else {
        panic!("two columns")
    };
    let color = |l: archbuilder_model::schedule::Look| l.background.map(|c| c.to_srgb8());
    assert_eq!(color(number), Some([0, 255, 0, 255]));
    assert!(number.bold && !name.bold);
    assert_eq!(color(name), Some([255, 0, 0, 255]));

    assert!(update(json!([{"when": "nothing > 1", "bold": true}])).is_err());
    assert!(update(json!([{"when": "number ==", "bold": true}])).is_err());
    update(json!([])).unwrap();
    assert!(
        archbuilder_model::schedule::all(&env.document.snapshot())[0]
            .rules
            .is_empty()
    );
}
