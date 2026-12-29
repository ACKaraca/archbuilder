//! DXF publishing: a plan view in model space and a sheet in paper space are read back through
//! `arc-io-dxf` and measured; layers, Turkish text, the loss report and the command's record.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_io_dxf::{Drawing, EntityKind, ReadOptions, read};
use archbuilder_io::publish_dxf::{DxfOptions, Target, publish_dwg, publish_dxf};
use archbuilder_model::sheet;
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, PUBLICATION, SHEET, WALL};
use common::Env;
use serde_json::{Value as Json, json};

const SHEET_NAME: &str = "Zemin Kat Planı: ĞÜŞİÖ ğüşıöç";

/// A project with a 10 m wall, a door in it, a dimension and a note on its plan view, and a sheet
/// that shows the view.
fn plan_set() -> (Env, arc_base::ObjectId, arc_base::ObjectId) {
    let env = Env::new();
    let wall =
        env.wall(json!({"start": [0.0, 0.0], "end": [10.0, 0.0], "thickness": 0.2, "height": 3.0}));
    env.run(
        "archbuilder.door.place",
        json!({"wall": wall.to_string(), "distance": 3.0}),
    );
    let view = spatial::objects(&env.document.snapshot(), PLAN_VIEW)[0].id;
    env.run(
        "archbuilder.annotation.wall_dimension",
        json!({"view": view.to_string(), "wall": wall.to_string()}),
    );
    env.run(
        "archbuilder.annotation.text",
        json!({"view": view.to_string(), "text": "Salon: ĞÜŞİ", "at": [1.0, 2.0]}),
    );
    let made = env.run(
        "archbuilder.sheet.create",
        json!({"number": "A-101", "name": SHEET_NAME}),
    );
    let sheet_id: arc_base::ObjectId = made["sheet"].as_str().unwrap().parse().unwrap();
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet_id.to_string(), "view": view.to_string()}),
    );
    (env, view, sheet_id)
}

fn publish(env: &Env, target: Target) -> archbuilder_io::publish_dxf::PublishedDxf {
    publish_dxf(
        &env.document.snapshot(),
        &DxfOptions {
            target,
            language: "tr".into(),
            pictures: None,
        },
    )
    .unwrap()
}

fn back(bytes: &[u8]) -> Drawing {
    read(bytes, &mut ReadOptions::default()).unwrap().drawing
}

/// The x and y extents of the points of the entities on `layer`.
fn extent(d: &Drawing, layer: &str) -> ([f64; 2], [f64; 2]) {
    let (mut x, mut y) = ([f64::MAX, f64::MIN], [f64::MAX, f64::MIN]);
    let mut take = |p: [f64; 2]| {
        x = [x[0].min(p[0]), x[1].max(p[0])];
        y = [y[0].min(p[1]), y[1].max(p[1])];
    };
    for e in d.entities.iter().filter(|e| e.props.layer == layer) {
        match &e.kind {
            EntityKind::Line(l) => {
                take([l.start[0], l.start[1]]);
                take([l.end[0], l.end[1]]);
            }
            EntityKind::LwPolyline(p) => p.vertices.iter().for_each(|v| take(v.location)),
            _ => {}
        }
    }
    (x, y)
}

fn layers(d: &Drawing) -> Vec<String> {
    d.tables
        .layers
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .map(|e| e.name.clone())
        .collect()
}

fn texts(d: &Drawing) -> Vec<String> {
    d.entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) => Some(t.value.clone()),
            EntityKind::MText(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_plan_view_is_model_space_in_meters_with_layers_and_a_wall_of_ten_thousand_millimeters() {
    let (env, view, _) = plan_set();
    let out = publish(&env, Target::Plan(view));
    let d = back(&out.bytes);
    // Meters, model space: no entity is in paper space.
    let units = d.header_variable("$INSUNITS").unwrap();
    assert_eq!(units[0], arc_io_dxf::Group::int(70, 6));
    assert!(d.entities.iter().all(|e| !e.props.paper_space));
    assert_eq!(d.entities.len(), out.entities);
    let have = layers(&d);
    for layer in ["0", "A-WALL", "A-DOOR", "A-ANNO"] {
        assert!(have.iter().any(|l| l == layer), "{layer} in {have:?}");
    }
    // The wall's outline spans its 10 m length: 10 000 mm with the unit meters.
    let (x, y) = extent(&d, "A-WALL");
    assert!((x[1] - x[0] - 10.0).abs() < 1e-6, "{x:?}");
    assert!((y[1] - y[0] - 0.2).abs() < 1e-6, "{y:?}");
    // Every entity is on a layer of the table, and the door and the notes are on their own.
    for e in &d.entities {
        assert!(have.contains(&e.props.layer), "{}", e.props.layer);
    }
    let on = |layer: &str| d.entities.iter().filter(|e| e.props.layer == layer).count();
    assert!(on("A-WALL") > 0 && on("A-DOOR") > 0 && on("A-ANNO") > 0);
    // Turkish text survives, as a text entity that names the bundled font.
    assert!(
        texts(&d).iter().any(|t| t == "Salon: ĞÜŞİ"),
        "{:?}",
        texts(&d)
    );
    let style = d.entities.iter().find_map(|e| match &e.kind {
        EntityKind::Text(t) => t.style.clone(),
        _ => None,
    });
    assert_eq!(style.as_deref(), Some("Noto Sans"));
    let styles = d.tables.styles.as_ref().unwrap();
    assert!(
        styles
            .entries
            .iter()
            .any(|s| s.name == "Noto Sans" && s.data.font.ends_with(".ttf"))
    );
    // The wall's dimension chain is split by the door: 3 m and 7 m, as plain text.
    assert!(texts(&d).iter().any(|t| t == "7 m"), "{:?}", texts(&d));
    // The report names what the format does not carry.
    let reasons: Vec<&str> = out.report.items.iter().map(|i| i.reason.as_str()).collect();
    assert!(reasons.contains(&"ab.io.dxf.element_data"), "{reasons:?}");
    assert!(reasons.contains(&"ab.io.dxf.text_layout"), "{reasons:?}");
}

#[test]
fn a_sheet_is_paper_space_in_millimeters_at_true_scale() {
    let (env, _, sheet_id) = plan_set();
    let out = publish(&env, Target::Sheet(sheet_id));
    assert_eq!(out.sheets, ["A-101"]);
    let d = back(&out.bytes);
    assert!(d.entities.iter().all(|e| e.props.paper_space));
    // At 1:100 the 10 m wall spans 100 mm on the sheet.
    let (x, _) = extent(&d, "A-WALL");
    assert!((x[1] - x[0] - 100.0).abs() < 1e-6, "{x:?}");
    for layer in ["A-WALL", "A-DOOR", "A-ANNO", "A-TITLE"] {
        assert!(layers(&d).iter().any(|l| l == layer), "{layer}");
    }
    // The border is a 10 mm inset of the A1 sheet (841 by 594 mm).
    let (bx, by) = extent(&d, "A-TITLE");
    assert!(
        (bx[0] - 10.0).abs() < 1e-6 && (bx[1] - 831.0).abs() < 1e-6,
        "{bx:?}"
    );
    assert!(
        (by[0] - 10.0).abs() < 1e-6 && (by[1] - 584.0).abs() < 1e-6,
        "{by:?}"
    );
    // The sheet name and the dimension text survive in Turkish.
    let all = texts(&d);
    assert!(all.iter().any(|t| t == SHEET_NAME), "{all:?}");
    assert!(all.iter().any(|t| t == "Salon: ĞÜŞİ"));
    let reasons: Vec<&str> = out.report.items.iter().map(|i| i.reason.as_str()).collect();
    assert!(reasons.contains(&"ab.io.dxf.viewport_bound"), "{reasons:?}");
    // The same document gives the same file.
    assert_eq!(out.bytes, publish(&env, Target::Sheet(sheet_id)).bytes);
}

#[test]
fn the_command_writes_the_publication_and_refuses_a_bad_target() {
    let (env, view, sheet_id) = plan_set();
    let dir = std::env::temp_dir().join(format!("abdxf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [Permission::Read, Permission::Edit, Permission::FileWrite],
    );
    session.roots = arc_command::Roots::new([&dir], [&dir]).unwrap();
    let registry = {
        let mut registry = archbuilder_commands::registry().unwrap();
        archbuilder_io::register(&mut registry).unwrap();
        registry
    };
    let run = |params: Json| {
        Invoker::new(&registry).invoke(
            &env.document,
            &session,
            Invocation::new("archbuilder.file.publish_dxf", params),
        )
    };
    let before = env.document.snapshot();
    let path = dir.join("a-101.dxf");
    let done = run(json!({
        "path": path.display().to_string(),
        "sheet": sheet_id.to_string(),
        "language": "tr",
    }))
    .unwrap()
    .value;
    let written = std::fs::read(&path).unwrap();
    assert_eq!(done["bytes"].as_u64().unwrap(), written.len() as u64);
    let headless = publish_dxf(
        &before,
        &DxfOptions {
            target: Target::Sheet(sheet_id),
            language: "tr".into(),
            pictures: None,
        },
    )
    .unwrap();
    assert_eq!(written, headless.bytes);
    let records = sheet::publications(&env.document.snapshot());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].1.file, "a-101.dxf");
    assert_eq!(records[0].1.sheets, ["A-101"]);
    assert_eq!(records[0].1.revision, before.revision());
    // A plan view goes to model space.
    let model = dir.join("plan.dxf");
    run(json!({"path": model.display().to_string(), "view": view.to_string()})).unwrap();
    assert!(
        back(&std::fs::read(&model).unwrap())
            .entities
            .iter()
            .all(|e| !e.props.paper_space)
    );
    assert_eq!(
        spatial::objects(&env.document.snapshot(), PUBLICATION).len(),
        2
    );
    // Neither, both, or the wrong kind of object are refused.
    let p = path.display().to_string();
    assert_eq!(
        run(json!({"path": p})).unwrap_err().code(),
        "ab.io.publish_dxf_target"
    );
    let both = run(json!({"path": p, "sheet": sheet_id.to_string(), "view": view.to_string()}));
    assert_eq!(both.unwrap_err().code(), "ab.io.publish_dxf_target");
    let wall = spatial::objects(&env.document.snapshot(), WALL)[0].id;
    let bad = run(json!({"path": p, "view": wall.to_string()}));
    assert_eq!(bad.unwrap_err().code(), "ab.io.publish_view_unknown");
    let bad = run(json!({"path": p, "sheet": view.to_string()}));
    assert_eq!(bad.unwrap_err().code(), "ab.io.publish_sheet_unknown");
    assert_eq!(spatial::objects(&env.document.snapshot(), SHEET).len(), 1);
    // A sheet is named by its number, whatever the case, as a person types it.
    let by_number = dir.join("by-number.dxf");
    run(json!({"path": by_number.display().to_string(), "sheet": "a-101", "language": "tr"}))
        .unwrap();
    assert_eq!(std::fs::read(&by_number).unwrap(), written);
    let unknown = run(json!({"path": p, "sheet": "Z-9"}));
    assert_eq!(unknown.unwrap_err().code(), "ab.io.publish_sheet_unknown");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_schedule_on_a_sheet_is_written_as_text_entities() {
    let (env, _, sheet_id) = plan_set();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    );
    let schedule = archbuilder_model::schedule::all(&env.document.snapshot())
        .remove(0)
        .id;
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id.to_string(), "kind": "schedule",
               "schedule": schedule.to_string(), "x": 20.0, "y": 560.0}),
    );
    let d = back(&publish(&env, Target::Sheet(sheet_id)).bytes);
    let found = texts(&d);
    // The header is the Turkish column name; the total row counts the door.
    assert!(found.iter().any(|t| t == "İşaret"), "{found:?}");
    assert!(found.iter().any(|t| t == "Toplam (1)"), "{found:?}");
}

#[test]
fn the_rooms_of_a_plan_are_text_entities_with_their_name_number_and_area() {
    let (env, view, sheet_id) = plan_set();
    env.two_rooms_walls();
    env.two_rooms_places();
    // The Turkish project language writes the area with a comma.
    let room_texts = |target| {
        let d = back(&publish(&env, target).bytes);
        let found: Vec<String> = texts(&d)
            .into_iter()
            .filter(|t| t.starts_with("Room  10"))
            .collect();
        // The rooms are on their own layer.
        let on_layer = d
            .entities
            .iter()
            .filter(|e| e.props.layer == "A-ROOM" && !matches!(e.kind, EntityKind::Line(_)))
            .count();
        (found, on_layer)
    };
    for target in [Target::Plan(view), Target::Sheet(sheet_id)] {
        let (found, on_layer) = room_texts(target);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found.iter().all(|t| t.ends_with("\\P27,84 m²")),
            "{found:?}"
        );
        assert!(on_layer >= 2);
    }
    // A label put beside its room has its leader in the file: one line more, on the layer of
    // the rooms, in a plan and on a sheet.
    let lines = |target| {
        back(&publish(&env, target).bytes)
            .entities
            .iter()
            .filter(|e| e.props.layer == "A-ROOM" && matches!(e.kind, EntityKind::Line(_)))
            .count()
    };
    let before = [Target::Plan(view), Target::Sheet(sheet_id)].map(lines);
    let room = spatial::objects(&env.document.snapshot(), archbuilder_model::types::ROOM)[0].id;
    env.run(
        "archbuilder.room.move_label",
        json!({"room": room.to_string(), "to": [-3.0, 3.0]}),
    );
    let after = [Target::Plan(view), Target::Sheet(sheet_id)].map(lines);
    assert_eq!(after, before.map(|n| n + 1));
}

#[test]
fn the_annotations_of_a_section_are_written_alone_and_on_its_sheet() {
    let (env, _, sheet_id) = plan_set();
    env.run(
        "archbuilder.view.create_section",
        json!({"start": [0.0, -3.0], "end": [10.0, -3.0]}),
    );
    let section = spatial::objects(
        &env.document.snapshot(),
        archbuilder_model::types::MODEL_VIEW,
    )[0]
    .id;
    env.run(
        "archbuilder.annotation.text",
        json!({"view": section.to_string(), "text": "Saçak", "at": [1.0, 4.0]}),
    );
    env.run(
        "archbuilder.annotation.dimension",
        json!({"view": section.to_string(), "anchors": [
            {"role": "free", "at": [2.0, 0.0]}, {"role": "free", "at": [2.0, 2.75]}]}),
    );
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet_id.to_string(), "view": section.to_string()}),
    );
    for target in [Target::Plan(section), Target::Sheet(sheet_id)] {
        let found = texts(&back(&publish(&env, target).bytes));
        assert!(found.iter().any(|t| t.contains("Saçak")), "{found:?}");
        assert!(found.iter().any(|t| t.contains("2,75")), "{found:?}");
    }
}

#[test]
fn a_dwg_holds_what_the_dxf_does() {
    let (env, view, sheet_id) = plan_set();
    for target in [Target::Sheet(sheet_id), Target::Plan(view)] {
        let dxf = publish(&env, target.clone());
        let dwg = publish_dwg(
            &env.document.snapshot(),
            &DxfOptions {
                target,
                language: "tr".into(),
                pictures: None,
            },
        )
        .unwrap();
        let text = back(&dxf.bytes);
        let mut options = ReadOptions::default();
        let binary = arc_io_dwg::read(&dwg.bytes, &mut options).unwrap().drawing;
        assert_eq!(binary.entities.len(), text.entities.len());
        let notes = |d: &Drawing| {
            let mut notes: Vec<String> = d
                .entities
                .iter()
                .filter_map(|e| match &e.kind {
                    EntityKind::Text(t) => Some(t.value.clone()),
                    EntityKind::MText(t) => Some(t.text.clone()),
                    _ => None,
                })
                .collect();
            notes.sort();
            notes
        };
        assert_eq!(notes(&binary), notes(&text));
        for layer in ["A-WALL", "A-DOOR"] {
            let (a, b) = (extent(&binary, layer), extent(&text, layer));
            for (p, q) in [(a.0, b.0), (a.1, b.1)] {
                assert!((p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6);
            }
        }
        // The report names nothing that the DXF does not lose too.
        let kinds = |p: &archbuilder_io::publish_dxf::PublishedDxf| {
            p.report
                .items
                .iter()
                .map(|i| format!("{i:?}"))
                .collect::<Vec<_>>()
        };
        let known = kinds(&dxf);
        for item in kinds(&dwg) {
            assert!(known.contains(&item), "{item}");
        }
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "one set of files from end to end")]
fn all_sheets_go_into_one_drawing_with_layers_of_ones_own_and_pictures_beside_it() {
    let (env, _, first) = plan_set();
    let made = env.run(
        "archbuilder.sheet.create",
        json!({"number": "A-102", "name": "Boş/Yedek"}),
    );
    let second: arc_base::ObjectId = made["sheet"].as_str().unwrap().parse().unwrap();
    env.run(
        "archbuilder.title_block.save",
        json!({"name": "Büro", "place": "corner", "rows": "{sheet_number}"}),
    );
    let dir = std::env::temp_dir().join(format!("abdxf-set-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = Session::new(
        Surface::Ui,
        [
            Permission::Read,
            Permission::Edit,
            Permission::FileRead,
            Permission::FileWrite,
        ],
    );
    session.roots = arc_command::Roots::new([&dir], [&dir]).unwrap();
    let mut registry = archbuilder_commands::registry().unwrap();
    archbuilder_io::register(&mut registry).unwrap();
    let run = |command: &str, params: Json| {
        Invoker::new(&registry)
            .invoke(&env.document, &session, Invocation::new(command, params))
            .map(|done| done.value)
    };
    let logo = dir.join("logo.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 0, 0, 255]))
        .save(&logo)
        .unwrap();
    run(
        "archbuilder.title_block.set_logo",
        json!({"title_block": "büro", "path": logo}),
    )
    .unwrap();
    run(
        "archbuilder.sheet.set_title_block",
        json!({"title_block": "Büro"}),
    )
    .unwrap();
    let set = |params: Json| run("archbuilder.cad_layers.set", params);
    set(json!({"part": "wall", "layer": "Duvarlar", "color": 1})).unwrap();
    assert!(set(json!({"part": "wall", "layer": "a|b"})).is_err());
    assert!(set(json!({"part": "sofa", "layer": "x"})).is_err());

    let publish = |command: &str, file: &str| {
        run(command, json!({"set": "", "path": dir.join(file)})).unwrap()
    };
    let done = publish("archbuilder.file.publish_dxf", "Villa.dxf");
    assert_eq!(done["sheets"], json!(["A-101", "A-102"]));
    assert_eq!(done["pictures"], json!(["Villa-1.png"]));
    let picture = image::open(dir.join("Villa-1.png")).unwrap().to_rgba8();
    assert_eq!(picture.dimensions(), (40, 20));
    assert_eq!(picture.get_pixel(5, 5).0, [200, 0, 0, 255]);
    let dwg = publish("archbuilder.file.publish_dwg", "Villa.dwg");
    // Each writer tells of its own losses beside those of the drawing.
    assert!(dwg["losses"].as_u64() <= done["losses"].as_u64());

    let text = back(&std::fs::read(dir.join("Villa.dxf")).unwrap());
    let bytes = std::fs::read(dir.join("Villa.dwg")).unwrap();
    let binary = arc_io_dwg::read(&bytes, &mut ReadOptions::default())
        .unwrap()
        .drawing;
    for d in [text, binary] {
        let names = layers(&d);
        assert!(names.contains(&"Duvarlar".to_owned()), "{names:?}");
        assert!(!names.contains(&"A-WALL".to_owned()));
        let layouts: Vec<String> = d
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                arc_io_dxf::ObjectKind::Layout(l) => Some(l.name.clone()),
                _ => None,
            })
            .collect();
        for name in [
            "Model",
            "A-101 Zemin Kat Planı- ĞÜŞİÖ ğüşıöç",
            "A-102 Boş-Yedek",
        ] {
            assert!(layouts.iter().any(|l| l == name), "{layouts:?}");
        }
        // The first sheet with its plan, the second in a block of its own; the logo on both.
        let other = d
            .blocks
            .iter()
            .find(|b| matches!(&b.begin.kind, EntityKind::Block(b) if b.name.eq_ignore_ascii_case("*Paper_Space0")))
            .unwrap();
        assert!(d.entities.iter().any(|e| e.props.layer == "Duvarlar"));
        assert!(!other.entities.is_empty());
        for on in [&d.entities, &other.entities] {
            let images = on.iter().filter_map(|e| match &e.kind {
                EntityKind::Image(i) => Some(i.size),
                _ => None,
            });
            assert_eq!(images.collect::<Vec<_>>(), [[40.0, 20.0]]);
        }
        assert!(format!("{:?}", d.objects).contains("Villa-1.png"));
    }
    set(json!({})).unwrap();
    let again = publish_dxf(
        &env.document.snapshot(),
        &DxfOptions {
            target: Target::Sheets(vec![first, second]),
            language: "tr".into(),
            pictures: None,
        },
    )
    .unwrap();
    assert!(again.pictures.is_empty());
    assert!(layers(&back(&again.bytes)).contains(&"A-WALL".to_owned()));
    std::fs::remove_dir_all(&dir).unwrap();
}
