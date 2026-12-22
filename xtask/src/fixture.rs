//! The housing fixtures, built headlessly through the CLI's command surface.
//!
//! A fixture is a document produced by a recipe, never committed: `cargo xtask fixture` builds
//! housing fixture B from nothing by running one `run` invocation per command on the same package,
//! taking each identifier a later step needs from the answer of the step that made it. The command
//! set has no scripting form of its own yet (the typed client is a later capability), so the
//! recipe lives here and drives the CLI exactly as a script would.
//!
//! The expected contents of the document are in `fixtures/fixture-b/expected.json`; the task
//! compares the built document with them and names every difference.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};

use serde_json::{Value, json};

use crate::workspace::{self, Failure};

/// The name of the fixture this task builds, and of its directory under `fixtures/`.
pub const FIXTURE_B: &str = "fixture-b";

/// The exterior wall type of the duplex.
const EXTERIOR: &str = "Exterior masonry cavity";
/// The interior wall type of the duplex.
const PARTITION: &str = "Interior partition 100";
/// The door type placed in the duplex.
const DOOR: &str = "Single 900 × 2100";
/// The window type placed in the duplex.
const WINDOW: &str = "Window 1200 × 1500";
/// The outer corners of the duplex, in meters, counter-clockwise.
const CORNERS: [[f64; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 7.2], [0.0, 7.2]];

/// How close two lengths must be to count as the same, in meters and square meters.
const TOLERANCE: f64 = 1e-3;

/// The headless CLI the recipes and the scenarios drive, with the read and write roots of the run.
pub struct Cli {
    /// The program to run.
    binary: PathBuf,
    /// The workspace root, which every run may read.
    root: PathBuf,
    /// Where documents and reports of this run are written.
    out: PathBuf,
}

impl Cli {
    /// The CLI beside this task's own binary, or the one `ARCHBUILDER_CLI` names.
    ///
    /// # Errors
    ///
    /// The path of the expected binary when it is not there: it is a separate program, built with
    /// `cargo build -p archbuilder-cli`.
    pub fn locate(out: &Path) -> Result<Self, Failure> {
        let binary = match std::env::var_os("ARCHBUILDER_CLI") {
            Some(path) => PathBuf::from(path),
            None => {
                let exe =
                    std::env::current_exe().map_err(|e| format!("the path of this task: {e}"))?;
                let dir = exe
                    .parent()
                    .ok_or("the path of this task names no directory")?;
                dir.join(format!("archbuilder-cli{}", std::env::consts::EXE_SUFFIX))
            }
        };
        if !binary.is_file() {
            return Err(format!(
                "{} is not there: run `cargo build -p archbuilder-cli` first (or set ARCHBUILDER_CLI)",
                binary.display()
            ));
        }
        fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        Ok(Self {
            binary,
            root: workspace::root(),
            out: out.to_path_buf(),
        })
    }

    /// The argument list of one `run` invocation on `file`.
    fn run_args(&self, file: &Path, command: &str, params: &Value, create: bool) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "run".into(),
            file.as_os_str().to_owned(),
            "--save".into(),
            "--allow-edit".into(),
            "--read-root".into(),
            self.root.clone().into_os_string(),
            "--write-root".into(),
            self.out.clone().into_os_string(),
        ];
        if create {
            args.push("--create".into());
        }
        args.extend(
            ["--command", command, "--params"]
                .iter()
                .map(OsString::from),
        );
        args.push(OsString::from(params.to_string()));
        args
    }

    /// Runs one command on `file` and gives the value it reports.
    ///
    /// # Errors
    ///
    /// The command's error code and message when it was refused.
    pub fn run(
        &self,
        file: &Path,
        command: &str,
        params: &Value,
        create: bool,
    ) -> Result<Value, Failure> {
        let output = self.execute(self.run_args(file, command, params, create))?;
        let answer = first_object(&output);
        if !output.status.success() {
            return Err(refusal(command, &answer));
        }
        Ok(answer.get("value").cloned().unwrap_or(Value::Null))
    }

    /// Starts one command on `file` without waiting for it, for a scenario that interrupts it.
    ///
    /// # Errors
    ///
    /// The failure of the process to start.
    pub fn spawn_run(&self, file: &Path, command: &str, params: &Value) -> Result<Child, Failure> {
        let args = self.run_args(file, command, params, false);
        Command::new(&self.binary)
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("{}: {e}", self.binary.display()))
    }

    /// The dump of `file` with the product's lists, as `inspect` reports it.
    ///
    /// # Errors
    ///
    /// The CLI's answer when the file does not open.
    pub fn inspect(&self, file: &Path) -> Result<Value, Failure> {
        let output = self.execute(vec![OsString::from("inspect"), file.as_os_str().to_owned()])?;
        let answer = first_object(&output);
        if !output.status.success() {
            return Err(refusal("inspect", &answer));
        }
        Ok(answer)
    }

    /// The dump of `file` as `inspect --check` reports it: the lists and the findings.
    ///
    /// # Errors
    ///
    /// The CLI's answer when the file does not open.
    pub fn inspect_checked(&self, file: &Path) -> Result<Value, Failure> {
        let output = self.execute(vec![
            OsString::from("inspect"),
            file.as_os_str().to_owned(),
            OsString::from("--check"),
        ])?;
        let answer = first_object(&output);
        if !output.status.success() {
            return Err(refusal("inspect", &answer));
        }
        Ok(answer)
    }

    /// Checks `file` as `validate` does; the findings when it does not pass.
    ///
    /// # Errors
    ///
    /// The CLI's answer when the file does not open, and the findings when it does not pass.
    pub fn validate(&self, file: &Path) -> Result<(), Failure> {
        let output = self.execute(vec![
            OsString::from("validate"),
            file.as_os_str().to_owned(),
        ])?;
        let answer = first_object(&output);
        if !output.status.success() {
            return Err(refusal("validate", &answer));
        }
        Ok(())
    }

    /// Writes `file` as an IFC4 file beside it and gives the loss report.
    ///
    /// # Errors
    ///
    /// The CLI's answer when the export fails.
    pub fn export_ifc(&self, file: &Path) -> Result<Value, Failure> {
        let path = file.with_extension("ifc");
        let output = self.execute(vec![
            OsString::from("export-ifc"),
            file.as_os_str().to_owned(),
            path.into_os_string(),
        ])?;
        let answer = first_object(&output);
        if !output.status.success() {
            return Err(refusal("export-ifc", &answer));
        }
        Ok(answer)
    }

    /// Imports the IFC file beside `file` into the new document `back`.
    ///
    /// # Errors
    ///
    /// The CLI's answer when the import fails.
    pub fn import_ifc(&self, file: &Path, back: &Path) -> Result<Value, Failure> {
        let output = self.execute(vec![
            OsString::from("import-ifc"),
            back.as_os_str().to_owned(),
            file.with_extension("ifc").into_os_string(),
        ])?;
        let answer = first_object(&output);
        if !output.status.success() {
            return Err(refusal("import-ifc", &answer));
        }
        Ok(answer)
    }

    /// The CSV of one saved schedule of `file`, as `archbuilder-cli schedule` prints it.
    ///
    /// # Errors
    ///
    /// The CLI's answer when the schedule is unknown or the file does not open.
    pub fn schedule_csv(&self, file: &Path, name: &str) -> Result<String, Failure> {
        let output = self.execute(vec![
            OsString::from("schedule"),
            file.as_os_str().to_owned(),
            OsString::from(name),
        ])?;
        if !output.status.success() {
            return Err(refusal("schedule", &first_object(&output)));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn execute(&self, args: Vec<OsString>) -> Result<Output, Failure> {
        Command::new(&self.binary)
            .args(&args)
            .output()
            .map_err(|e| format!("{}: {e}", self.binary.display()))
    }
}

/// The first line of the CLI's output that is a JSON object.
fn first_object(output: &Output) -> Value {
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('{')
                && let Ok(value) = serde_json::from_str(line)
            {
                return value;
            }
        }
    }
    Value::Null
}

/// A refusal of the CLI, worded with its error code.
fn refusal(command: &str, answer: &Value) -> Failure {
    let code = answer
        .pointer("/error/data/code")
        .and_then(Value::as_str)
        .unwrap_or("no error code");
    let detail = answer
        .pointer("/error/data/details")
        .filter(|d| !d.as_object().is_some_and(|o| o.is_empty()))
        .map(|d| format!(" {d}"))
        .unwrap_or_default();
    format!("{command}: {code}{detail}")
}

/// A document value of a step's answer, or a failure naming the step that lacked it.
pub(crate) fn id(answer: &Value, key: &str, command: &str) -> Result<String, Failure> {
    answer
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{command}: the answer has no `{key}`"))
}

/// The expected contents of a fixture, read from `fixtures/<fixture>/expected.json`.
///
/// # Errors
///
/// The file when it is missing or not JSON.
pub fn expectations(fixture: &str) -> Result<Value, Failure> {
    let path = workspace::root()
        .join("fixtures")
        .join(fixture)
        .join("expected.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Builds housing fixture B in `file`, a new package.
///
/// The recipe follows the fixture in `docs/product/workflows.md`: a two-storey duplex with a
/// stair, one curtain wall, mirrored doors and rooms on both storeys.
///
/// # Errors
///
/// The first step the document refuses.
#[allow(
    clippy::too_many_lines,
    reason = "the recipe of one fixture: one step after another, in the order a person builds it"
)]
pub fn build_b(cli: &Cli, file: &Path) -> Result<(), Failure> {
    let created = cli.run(
        file,
        "archbuilder.project.new",
        &json!({"name": "Duplex", "length_unit": "millimeter"}),
        true,
    )?;
    let storeys: Vec<&Value> = created
        .get("storeys")
        .and_then(Value::as_array)
        .map(|s| s.iter().collect())
        .unwrap_or_default();
    let (Some(ground), Some(first), Some(extra)) =
        (storeys.first(), storeys.get(1), storeys.get(2))
    else {
        return Err(format!(
            "archbuilder.project.new: expected three storeys, got {}",
            storeys.len()
        ));
    };
    let ground = ground.as_str().unwrap_or_default().to_owned();
    let first = first.as_str().unwrap_or_default().to_owned();
    let extra = extra.as_str().unwrap_or_default().to_owned();
    let building = id(&created, "building", "archbuilder.project.new")?;

    cli.run(
        file,
        "archbuilder.storey.rename",
        &json!({"storey": first, "name": "First Floor"}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.storey.delete",
        &json!({"storey": extra}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.building.rename",
        &json!({"building": building, "name": "Duplex House"}),
        false,
    )?;

    // The structural grid, labelled and pinned so that it cannot move by accident.
    let mut grids = Vec::new();
    for (label, line) in [
        ("A", [0.0, -1.0, 0.0, 8.2]),
        ("B", [5.0, -1.0, 5.0, 8.2]),
        ("C", [10.0, -1.0, 10.0, 8.2]),
        ("1", [-1.0, 0.0, 11.0, 0.0]),
        ("2", [-1.0, 7.2, 11.0, 7.2]),
    ] {
        let grid = cli.run(
            file,
            "archbuilder.grid.create",
            &json!({"start": [line[0], line[1]], "end": [line[2], line[3]], "label": label,
                    "building": building}),
            false,
        )?;
        grids.push(Value::String(id(&grid, "grid", "archbuilder.grid.create")?));
    }
    cli.run(
        file,
        "archbuilder.element.pin",
        &json!({"objects": grids}),
        false,
    )?;

    // One curtain wall type: vertical lines at most 1.25 m apart, one horizontal line at 3 m.
    let glazing = cli.run(
        file,
        "archbuilder.curtain.type",
        &json!({"name": "Duplex glazing", "panel": "glazed", "panel_thickness": "26 mm",
                "vertical": {"kind": "max_spacing", "value": 1.25},
                "horizontal": {"kind": "fixed_distance", "value": 3.0}}),
        false,
    )?;
    let glazing = id(&glazing, "type", "archbuilder.curtain.type")?;

    // Ground floor: a masonry shell, a partition between the two units, and a stub wall whose
    // door is mirrored across the duplex's long axis with it.
    let mut ground_shell = Vec::new();
    for k in 0..4 {
        let wall = cli.run(
            file,
            "archbuilder.wall.create",
            &json!({"start": CORNERS[k], "end": CORNERS[(k + 1) % 4], "storey": ground,
                    "type": EXTERIOR, "location_line": "exterior"}),
            false,
        )?;
        ground_shell.push(id(&wall, "wall", "archbuilder.wall.create")?);
    }
    let partition = cli.run(
        file,
        "archbuilder.wall.create",
        &json!({"start": [5.0, 0.0], "end": [5.0, 7.2], "storey": ground, "type": PARTITION}),
        false,
    )?;
    let partition = id(&partition, "wall", "archbuilder.wall.create")?;
    let stub = cli.run(
        file,
        "archbuilder.wall.create",
        &json!({"start": [7.0, 0.0], "end": [7.0, 2.6], "storey": ground, "type": PARTITION}),
        false,
    )?;
    let stub = id(&stub, "wall", "archbuilder.wall.create")?;

    cli.run(
        file,
        "archbuilder.door.place",
        &json!({"wall": ground_shell[0], "distance": 2.5, "type": DOOR}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.door.place",
        &json!({"wall": partition, "distance": 2.0, "type": DOOR}),
        false,
    )?;
    let stub_door = cli.run(
        file,
        "archbuilder.door.place",
        &json!({"wall": stub, "distance": 1.3, "type": DOOR}),
        false,
    )?;
    let stub_door = id(&stub_door, "insert", "archbuilder.door.place")?;
    cli.run(
        file,
        "archbuilder.window.place",
        &json!({"wall": ground_shell[0], "distance": 4.0, "type": WINDOW}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.window.place",
        &json!({"wall": ground_shell[2], "distance": 3.6, "type": WINDOW}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.modify.mirror",
        &json!({"axis": [[0.0, 3.6], [10.0, 3.6]], "objects": [stub, stub_door]}),
        false,
    )?;

    // Floors by picking the walls around them: one slab per storey.
    cli.run(
        file,
        "archbuilder.floor.create",
        &json!({"storey": ground, "walls": ground_shell, "name": "Ground floor slab"}),
        false,
    )?;

    // First floor: the south facade is the curtain wall, the rest is masonry.
    let curtain = cli.run(
        file,
        "archbuilder.curtain.wall",
        &json!({"start": CORNERS[0], "end": CORNERS[1], "storey": first, "type": glazing,
                "location_line": "exterior"}),
        false,
    )?;
    let mut first_shell = vec![id(&curtain, "wall", "archbuilder.curtain.wall")?];
    for k in 1..4 {
        let wall = cli.run(
            file,
            "archbuilder.wall.create",
            &json!({"start": CORNERS[k], "end": CORNERS[(k + 1) % 4], "storey": first,
                    "type": EXTERIOR, "location_line": "exterior"}),
            false,
        )?;
        first_shell.push(id(&wall, "wall", "archbuilder.wall.create")?);
    }
    let first_partition = cli.run(
        file,
        "archbuilder.wall.create",
        &json!({"start": [5.0, 0.0], "end": [5.0, 7.2], "storey": first, "type": PARTITION}),
        false,
    )?;
    let first_partition = id(&first_partition, "wall", "archbuilder.wall.create")?;
    cli.run(
        file,
        "archbuilder.door.place",
        &json!({"wall": first_partition, "distance": 3.6, "type": DOOR}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.window.place",
        &json!({"wall": first_shell[1], "distance": 3.6, "type": WINDOW}),
        false,
    )?;
    cli.run(
        file,
        "archbuilder.floor.create",
        &json!({"storey": first, "walls": first_shell, "name": "First floor slab"}),
        false,
    )?;

    // The stair owns the shaft opening it cuts in the floor above.
    cli.run(
        file,
        "archbuilder.stair.create",
        &json!({"start": [8.5, 0.8], "to": [8.5, 3.0], "storey": ground, "width": 1.0,
                "shape": "u_turn"}),
        false,
    )?;

    // One room per unit and storey, by a point inside the region its walls close.
    for (storey, number) in [
        (&ground, "101"),
        (&ground, "102"),
        (&first, "201"),
        (&first, "202"),
    ] {
        let x = if number.ends_with('1') { 2.5 } else { 7.5 };
        cli.run(
            file,
            "archbuilder.room.place",
            &json!({"storey": storey, "points": [[x, 3.6]], "number": number,
                    "name": format!("Room {number}")}),
            false,
        )?;
    }
    Ok(())
}

/// The differences between a document's dump and the expected contents, worded for the terminal.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "one comparison per expectation group of the expected file"
)]
pub fn differences(dump: &Value, expected: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(objects) = expected.get("objects").and_then(Value::as_object) {
        for (type_key, want) in objects {
            let found = dump
                .get("objects")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter(|o| o.get("type_key").and_then(Value::as_str) == Some(type_key))
                        .count()
                })
                .unwrap_or(0);
            if u64::try_from(found).ok() != want.as_u64() {
                problems.push(format!("{type_key}: {found} objects, expected {want}"));
            }
        }
    }
    if let Some(lists) = expected.get("lists").and_then(Value::as_object) {
        for (list, want) in lists {
            let found = dump.get(list).and_then(Value::as_array).map_or(0, Vec::len);
            if u64::try_from(found).ok() != want.as_u64() {
                problems.push(format!("{list}: {found} rows, expected {want}"));
            }
        }
    }
    if let Some(want) = expected.get("curtain_wall") {
        let walls: &[Value] = dump
            .get("curtain_walls")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let panels: usize = walls
            .iter()
            .map(|w| {
                w.get("panels")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len)
            })
            .sum();
        let mullions: usize = walls
            .iter()
            .map(|w| {
                w.get("mullions")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len)
            })
            .sum();
        compare(
            &mut problems,
            "curtain panels",
            panels as f64,
            &want["panels"],
        );
        compare(
            &mut problems,
            "curtain mullions",
            mullions as f64,
            &want["mullions"],
        );
    }
    if let Some(want) = expected.get("room_area") {
        let rooms: &[Value] = dump
            .get("rooms")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for room in rooms {
            let name = room.get("number").and_then(Value::as_str).unwrap_or("room");
            let area = room.get("area").and_then(Value::as_f64).unwrap_or(f64::NAN);
            compare(&mut problems, &format!("room {name} area"), area, want);
        }
    }
    if let Some(want) = expected.get("floors").and_then(Value::as_object) {
        let floors: &[Value] = dump
            .get("floors")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for name in want.keys() {
            let found = floors
                .iter()
                .find(|f| f.get("name").and_then(Value::as_str) == Some(name.as_str()))
                .and_then(|f| f.get("area"))
                .and_then(Value::as_f64);
            match found {
                Some(area) => compare(
                    &mut problems,
                    &format!("floor {name} area"),
                    area,
                    &want[name],
                ),
                None => problems.push(format!("floor {name}: not in the document")),
            }
        }
    }
    if let Some(want) = expected.get("stair") {
        let stair = dump
            .get("stairs")
            .and_then(Value::as_array)
            .and_then(|s| s.first());
        match stair {
            Some(stair) => {
                let risers = stair.get("risers").and_then(Value::as_u64).unwrap_or(0);
                if Some(risers) != want.get("risers").and_then(Value::as_u64) {
                    problems.push(format!(
                        "stair risers: {risers}, expected {}",
                        want["risers"]
                    ));
                }
                let ok = stair
                    .get("stride_ok")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if Some(ok) != want.get("stride_ok").and_then(Value::as_bool) {
                    problems.push(format!(
                        "stair stride: {ok}, expected {}",
                        want["stride_ok"]
                    ));
                }
            }
            None => problems.push("stair: not in the document".to_owned()),
        }
    }
    if let Some(want) = expected.get("findings") {
        let found = dump
            .get("findings")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if u64::try_from(found).ok() != want.as_u64() {
            problems.push(format!("findings: {found}, expected {want}"));
        }
    }
    problems
}

/// Adds a difference between a measured and an expected number, within [`TOLERANCE`].
fn compare(problems: &mut Vec<String>, what: &str, measured: f64, want: &Value) {
    let Some(want) = want.as_f64() else {
        problems.push(format!("{what}: the expectation is not a number"));
        return;
    };
    if !(measured - want).abs().le(&TOLERANCE) {
        problems.push(format!("{what}: {measured}, expected {want}"));
    }
}

/// The `--out` directory and `--ifc` flag of the tasks that use them.
///
/// # Errors
///
/// The argument list when a flag has no value.
pub fn options(args: &[String]) -> Result<(PathBuf, bool, Vec<String>), Failure> {
    let mut out = workspace::root().join("target").join("fixtures");
    let mut positional = Vec::new();
    let mut ifc = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => {
                let value = rest.next().ok_or("--out needs a directory")?;
                out = PathBuf::from(value);
            }
            "--ifc" => ifc = true,
            other => positional.push(other.to_owned()),
        }
    }
    Ok((out, ifc, positional))
}

/// The fixture `--name` names (`b` when absent) and the arguments without it.
fn fixture_name(args: &[String]) -> Result<(String, Vec<String>), Failure> {
    let mut name = "b".to_owned();
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--name" {
            name = it.next().ok_or("--name needs `a` or `b`")?.to_lowercase();
        } else {
            rest.push(arg.clone());
        }
    }
    if name != "a" && name != "b" {
        return Err(format!("unknown fixture `{name}`: use a or b"));
    }
    Ok((name, rest))
}

/// The task `cargo xtask fixture`: builds the fixture and checks it against its expectations.
///
/// # Errors
///
/// The first refused step, and every difference when `--check` finds one.
pub fn task(args: &[String]) -> Result<(), Failure> {
    let (name, args) = fixture_name(args)?;
    let (out, ifc, named) = options(&args)?;
    if let Some(name) = named.first() {
        return Err(format!(
            "`{name}`: usage: cargo xtask fixture [--name a|b] [--out <dir>] [--ifc]"
        ));
    }
    let cli = Cli::locate(&out)?;
    if name == "a" {
        return crate::fixture_a::task(&cli, &out);
    }
    let file = out.join(format!("{FIXTURE_B}.archb"));
    let _ = fs::remove_file(&file);
    build_b(&cli, &file)?;
    let dump = cli.inspect(&file)?;
    let expected = expectations(FIXTURE_B)?;
    let problems = differences(&dump, &expected);
    let checked = expected.as_object().map_or(0, |o| o.len());
    crate::report("fixture", checked, "expectation groups hold", problems)?;
    if ifc {
        let report = cli.export_ifc(&file)?;
        let number = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0);
        let losses = report
            .get("items")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        println!("ifc: {}", file.with_extension("ifc").display());
        println!(
            "  {} elements, {} bytes, {losses} loss entries",
            number("elements"),
            number("bytes")
        );
    }
    println!("fixture-b: {}", file.display());
    Ok(())
}
