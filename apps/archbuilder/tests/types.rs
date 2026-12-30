//! Types in the application, headless: a document saved before types opens, its walls, floors,
//! doors and windows get types matching their sizes (no undo step), and it saves and reopens with
//! them; create similar starts the wall tool with the type of the selected wall.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

use std::sync::Arc;

use arc_app::application::{AppConfig, Application};
use arc_app::recent::RecentFiles;
use arc_base::{IdGenerator, Limits, ObjectId};
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::package::LockOwner;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder::wall_tool::{Env, Tool};
use archbuilder_commands::element_type::needs_upgrade;
use archbuilder_model::element_type::{self as et, TypeKind};
use archbuilder_model::spatial;
use archbuilder_model::types::{DOOR, FLOOR, WALL, WINDOW};
use archbuilder_model::units::LengthUnit;
use serde_json::json;

/// One step of the wall tool with a runner of invocations.
type Step<'a> = dyn FnMut(
        &mut Tool,
        &Env<'_>,
        &mut dyn FnMut(Invocation) -> arc_base::Result<arc_command::Outcome>,
    ) -> arc_base::Result<()>
    + 'a;

fn app(dir: &std::path::Path) -> Application {
    let owner = LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "archbuilder tests".into(),
        time_unix_ms: 0,
    };
    let product = archbuilder::product(Arc::new(arc_command::FixedClock(0)), owner).unwrap();
    let mut next = 40;
    Application::new(
        product,
        AppConfig {
            data_dir: dir.to_path_buf(),
            limits: Limits::DEFAULT,
            id_generators: Box::new(move || {
                next += 1;
                IdGenerator::seeded(next)
            }),
            recent: RecentFiles::new(4),
        },
    )
}

fn type_names(snapshot: &Snapshot, key: &str, kind: TypeKind) -> Vec<String> {
    spatial::objects(snapshot, key)
        .iter()
        .map(|o| et::name(&et::type_of(snapshot, kind, &o.values).unwrap()).to_owned())
        .collect()
}

#[test]
fn a_document_from_before_types_opens_with_types_and_round_trips() {
    let dir = std::env::temp_dir().join(format!("archbuilder-types-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("pre-types.archb");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pre-types.archb"
        ),
        &old,
    )
    .unwrap();
    let mut first = app(&dir);
    let tab = first.open(&old).unwrap();
    let snapshot = first.tab(tab).unwrap().document().snapshot();
    // Four walls (0.2 and 0.25 m), a door, a window, a floor and a room, none with a type.
    assert_eq!(spatial::objects(&snapshot, WALL).len(), 4);
    assert!(needs_upgrade(&snapshot));
    assert!(spatial::objects(&snapshot, archbuilder_model::types::WALL_TYPE).is_empty());
    // What the controller does when it sees the document: one starting step, no undo step.
    let invocation = archbuilder::interaction::upgrade_invocation(&snapshot).unwrap();
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let done = first.invoke(tab, &session, invocation).unwrap();
    assert_eq!(done.value["instances"], 7);
    assert!(!first.undo(tab).unwrap(), "the types are no undo step");
    let snapshot = first.tab(tab).unwrap().document().snapshot();
    assert!(!needs_upgrade(&snapshot));
    let mut walls = type_names(&snapshot, WALL, TypeKind::Wall);
    walls.sort();
    assert_eq!(
        walls,
        ["Generic 200", "Generic 200", "Generic 250", "Generic 250"]
    );
    assert_eq!(
        type_names(&snapshot, FLOOR, TypeKind::Floor),
        ["Generic 200"]
    );
    assert_eq!(
        type_names(&snapshot, DOOR, TypeKind::Door),
        ["Single 900 × 2100"]
    );
    assert_eq!(
        type_names(&snapshot, WINDOW, TypeKind::Window),
        ["Window 1000 × 1200"]
    );
    // Saved and opened again: the same types, nothing left to upgrade.
    let new = dir.join("with-types.archb");
    first.save_as(tab, &new).unwrap();
    drop(first);
    let mut second = app(&dir);
    let tab = second.open(&new).unwrap();
    let reopened = second.tab(tab).unwrap().document().snapshot();
    assert!(archbuilder::interaction::upgrade_invocation(&reopened).is_none());
    assert_eq!(
        type_names(&reopened, WALL, TypeKind::Wall).len(),
        4,
        "every wall keeps its type"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn create_similar_draws_with_the_type_of_the_selected_wall() {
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
    let registry = archbuilder_commands::registry().unwrap();
    let mut session = Session::new(Surface::CommandLine, [Permission::Read, Permission::Edit]);
    session.units = vec![*LengthUnit::Meter.unit().unwrap()];
    let invoker = Invoker::new(&registry);
    let run = |command: &str, params: serde_json::Value| {
        invoker
            .invoke(
                &document,
                &session,
                Invocation {
                    seed: 3,
                    ..Invocation::new(command, params)
                },
            )
            .unwrap()
    };
    run("archbuilder.project.new", json!({}));
    let made = run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "type": "Interior partition 100"}),
    );
    let source: ObjectId = made.value["wall"].as_str().unwrap().parse().unwrap();
    // Create similar picks the source's type for the wall tool, then starts it.
    let snapshot = document.snapshot();
    let (kind, picked) = archbuilder::tool_type::shown(&snapshot, &[source]).unwrap();
    assert_eq!(kind, TypeKind::Wall);
    archbuilder::tool_type::choose(kind, picked.unwrap());
    let mut tool = Tool::new();
    let mut seed = 10;
    let mut step = |f: &mut Step<'_>| {
        seed += 1;
        let env = Env {
            registry: &registry,
            document: &document,
            session: &session,
            selection: &[],
            seed,
        };
        f(&mut tool, &env, &mut |inv| {
            invoker.invoke(&document, &session, inv)
        })
        .unwrap();
    };
    step(&mut |t, env, run| t.begin(env, run));
    step(&mut |t, env, run| t.text(env, run, "0,3"));
    step(&mut |t, env, run| t.text(env, run, "4,3"));
    let snapshot = document.snapshot();
    let mut names = type_names(&snapshot, WALL, TypeKind::Wall);
    names.dedup();
    assert_eq!(names, ["Interior partition 100"]);
    assert_eq!(spatial::objects(&snapshot, WALL).len(), 2);
}

#[test]
fn a_file_whose_walls_disagree_with_their_type_is_resynchronized_on_open() {
    let dir = std::env::temp_dir().join(format!("archbuilder-resync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut first = app(&dir);
    let tab = first.new_document().unwrap();
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let made = first
        .invoke(
            tab,
            &session,
            Invocation::new(
                "archbuilder.wall.create",
                json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
            ),
        )
        .unwrap();
    let wall: ObjectId = made.value["wall"].as_str().unwrap().parse().unwrap();
    // A hand-edited file: the wall's thickness no longer is its type's.
    first
        .tab(tab)
        .unwrap()
        .document()
        .submit(move |txn: &mut arc_doc::Txn| {
            txn.modify(
                wall,
                arc_doc::FieldPath::new("thickness"),
                Some(archbuilder_model::types::length(0.5)),
            )
        })
        .wait()
        .unwrap();
    let crafted = dir.join("crafted.archb");
    first.save_as(tab, &crafted).unwrap();
    drop(first);
    let mut second = app(&dir);
    let tab = second.open(&crafted).unwrap();
    let snapshot = second.tab(tab).unwrap().document().snapshot();
    let invocation = archbuilder::interaction::upgrade_invocation(&snapshot).unwrap();
    second.invoke(tab, &session, invocation).unwrap();
    let snapshot = second.tab(tab).unwrap().document().snapshot();
    let thickness =
        archbuilder_model::wall::Wall::from_values(&spatial::get(&snapshot, wall).unwrap().values)
            .unwrap()
            .thickness;
    assert!((thickness - 0.2).abs() < 1e-9, "{thickness}");
    // Later edits are accepted.
    second
        .invoke(
            tab,
            &session,
            Invocation::new(
                "archbuilder.property.set",
                json!({"objects": [wall.to_string()], "field": "height", "value": 2.5}),
            ),
        )
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_document_from_before_the_pinned_flag_opens_unpinned_and_can_be_pinned() {
    let dir = std::env::temp_dir().join(format!("archbuilder-pins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("pre-types.archb");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pre-types.archb"
        ),
        &old,
    )
    .unwrap();
    let mut app = app(&dir);
    let tab = app.open(&old).unwrap();
    let snapshot = app.tab(tab).unwrap().document().snapshot();
    let walls = spatial::objects(&snapshot, WALL);
    assert_eq!(walls.len(), 4);
    assert!(
        walls
            .iter()
            .all(|w| !archbuilder_model::types::is_pinned(WALL, &w.values))
    );
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    app.invoke(
        tab,
        &session,
        Invocation::new(
            archbuilder_commands::edit::ELEMENT_PIN,
            json!({"objects": [walls[0].id.to_string()]}),
        ),
    )
    .unwrap();
    let snapshot = app.tab(tab).unwrap().document().snapshot();
    let wall = spatial::get(&snapshot, walls[0].id).unwrap();
    assert!(archbuilder_model::types::is_pinned(WALL, &wall.values));
}

#[test]
fn a_document_from_before_joins_and_cuts_opens_unchanged_and_takes_them() {
    use archbuilder_model::types::{BODY_CUT, BODY_JOIN};
    let dir = std::env::temp_dir().join(format!("archbuilder-bodies-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("pre-types.archb");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pre-types.archb"
        ),
        &old,
    )
    .unwrap();
    let mut app = app(&dir);
    let tab = app.open(&old).unwrap();
    let snapshot = app.tab(tab).unwrap().document().snapshot();
    // The file knows no joins and no cuts: it opens with its walls as they were, whole.
    let walls = spatial::objects(&snapshot, WALL);
    assert_eq!(walls.len(), 4);
    assert!(spatial::objects(&snapshot, BODY_JOIN).is_empty());
    assert!(spatial::objects(&snapshot, BODY_CUT).is_empty());
    assert!(spatial::objects(&snapshot, archbuilder_model::types::FACE_REGION).is_empty());
    let whole: Vec<f64> = walls
        .iter()
        .map(|w| archbuilder_model::cleanup::wall_net_volume(&snapshot, w).unwrap())
        .collect();
    // A column in the first wall, joined: the record is saved and read again.
    let wall = archbuilder_model::wall::Wall::from_values(&walls[0].values).unwrap();
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let column = app
        .invoke(
            tab,
            &session,
            Invocation::new(
                "archbuilder.column.create",
                json!({"at": wall.middle(), "section": "40x40", "height": wall.height}),
            ),
        )
        .unwrap()
        .value["member"]
        .as_str()
        .unwrap()
        .to_owned();
    app.invoke(
        tab,
        &session,
        Invocation::new(
            "archbuilder.body.join",
            json!({"first": walls[0].id.to_string(), "second": column}),
        ),
    )
    .unwrap();
    let new = dir.join("with-join.archb");
    app.save_as(tab, &new).unwrap();
    drop(app);
    let mut second = self::app(&dir);
    let tab = second.open(&new).unwrap();
    let reopened = second.tab(tab).unwrap().document().snapshot();
    assert_eq!(spatial::objects(&reopened, BODY_JOIN).len(), 1);
    let joined = spatial::get(&reopened, walls[0].id).unwrap();
    let net = archbuilder_model::cleanup::wall_net_volume(&reopened, &joined).unwrap();
    assert!(net < whole[0] - 0.01, "{net} of {}", whole[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_document_from_before_the_label_place_opens_with_the_automatic_place_and_keeps_a_new_one() {
    use archbuilder_model::types::ROOM;
    let dir = std::env::temp_dir().join(format!("archbuilder-labels-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("pre-types.archb");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pre-types.archb"
        ),
        &old,
    )
    .unwrap();
    let mut first = app(&dir);
    let tab = first.open(&old).unwrap();
    let snapshot = first.tab(tab).unwrap().document().snapshot();
    // The file knows no place of a label: its room opens as it was, the label at its point.
    let rooms = spatial::objects(&snapshot, ROOM);
    assert_eq!(rooms.len(), 1);
    let room = archbuilder_model::room::Room::from_values(&rooms[0].values).unwrap();
    assert_eq!(room.label, None);
    // A place inside the room, a little off its point.
    let to = [room.point[0] + 0.25, room.point[1] - 0.25];
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    first
        .invoke(
            tab,
            &session,
            Invocation::new(
                archbuilder_commands::room::ROOM_MOVE_LABEL,
                json!({"room": rooms[0].id.to_string(), "to": to}),
            ),
        )
        .unwrap();
    // Saved and opened again, the label is where it was put and the room where it was.
    let new = dir.join("with-label.archb");
    first.save_as(tab, &new).unwrap();
    drop(first);
    let mut second = app(&dir);
    let tab = second.open(&new).unwrap();
    let reopened = second.tab(tab).unwrap().document().snapshot();
    let again = spatial::objects(&reopened, ROOM);
    let kept = archbuilder_model::room::Room::from_values(&again[0].values).unwrap();
    assert_eq!(kept.label, Some(to));
    assert_eq!(kept.point, room.point);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_data_of_a_type_is_added_to_an_old_document_in_one_step_and_reaches_ifc() {
    let dir = std::env::temp_dir().join(format!("archbuilder-type-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("pre-types.archb");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pre-types.archb"
        ),
        &old,
    )
    .unwrap();
    let mut first = app(&dir);
    let tab = first.open(&old).unwrap();
    // The controller's one starting step gives an old document its types.
    let opened = first.tab(tab).unwrap().document().snapshot();
    let upgrade = archbuilder::interaction::upgrade_invocation(&opened).unwrap();
    let starting = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    first.invoke(tab, &starting, upgrade).unwrap();
    let snapshot = first.tab(tab).unwrap().document().snapshot();
    let kind = TypeKind::Wall;
    let id = et::of_kind(&snapshot, kind)[0].id;
    let data = |snapshot: &Snapshot, name: &str| {
        et::data(snapshot, &spatial::get(snapshot, id).unwrap(), name)
    };
    assert_eq!(data(&snapshot, "manufacturer"), "");
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let set = |first: &mut Application, data: serde_json::Value| {
        first.invoke(
            tab,
            &session,
            Invocation::new(
                archbuilder_commands::element_type::TYPE_SET,
                json!({"type": id.to_string(), "data": data}),
            ),
        )
    };
    set(
        &mut first,
        json!({"manufacturer": "Kiln Works", "type_mark": "W1", "fire_rating": "90", "cost": "12,5"}),
    )
    .unwrap();
    assert!(set(&mut first, json!({"fire_rating": "long"})).is_err());
    let after = first.tab(tab).unwrap().document().snapshot();
    assert_eq!(data(&after, "fire_rating"), "90");
    assert_eq!(data(&after, "cost"), "12.5");

    let exported =
        archbuilder_io::export_ifc(&after, &archbuilder_io::ExportOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&exported.bytes);
    for part in ["Pset_ManufacturerTypeInformation", "Kiln Works", "'W1'"] {
        assert!(text.contains(part), "{part}");
    }

    // One undo takes the four values back.
    first.undo(tab).unwrap();
    let back = first.tab(tab).unwrap().document().snapshot();
    assert_eq!(data(&back, "manufacturer"), "");
    assert_eq!(data(&back, "cost"), "");
    let _ = std::fs::remove_dir_all(&dir);
}
