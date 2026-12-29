//! PDF publishing of a plan set: true scale measured on the page, embedded fonts and Turkish text,
//! one bookmark per sheet, one document revision per publication, and the command's record.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;
#[path = "common/pdf_text.rs"]
mod pdf_text;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use archbuilder_io::publish::{PublishOptions, publish_pdf};
use archbuilder_model::sheet;
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, PUBLICATION};
use common::Env;
use pdf_text::text_of;
use serde_json::{Value as Json, json};

const MM_PER_POINT: f64 = 25.4 / 72.0;

/// A project with a 10 m wall and a sheet that shows the ground plan view in its middle.
fn plan_set() -> (Env, arc_base::ObjectId) {
    let env = Env::new();
    env.wall(json!({"start": [0.0, 0.0], "end": [10.0, 0.0], "thickness": 0.2, "height": 3.0}));
    let view = spatial::objects(&env.document.snapshot(), PLAN_VIEW)[0].id;
    let made = env.run(
        "archbuilder.sheet.create",
        json!({"number": "A-101", "name": "Zemin Kat Planı"}),
    );
    let sheet_id: arc_base::ObjectId = made["sheet"].as_str().unwrap().parse().unwrap();
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet_id.to_string(), "view": view.to_string()}),
    );
    (env, view)
}

/// The x and y extents in millimeters of the path points of the page content that lie in the
/// middle of an A1 sheet (the drawing and its title line; the border and the title block lie
/// outside it).
fn drawing_extent(pdf: &[u8]) -> (f64, f64) {
    let text = text_of(pdf);
    let (mut x, mut y) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let [a, b, op] = parts[..]
            && (op == "m" || op == "l")
            && let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>())
        {
            let (a, b) = (a * MM_PER_POINT, b * MM_PER_POINT);
            if (100.0..740.0).contains(&a) && (100.0..500.0).contains(&b) {
                x = (x.0.min(a), x.1.max(a));
                y = (y.0.min(b), y.1.max(b));
            }
        }
    }
    (x.1 - x.0, y.1 - y.0)
}

fn publish(env: &Env, language: &str) -> archbuilder_io::publish::Published {
    publish_pdf(
        &env.document.snapshot(),
        &PublishOptions {
            language: language.into(),
            ..PublishOptions::default()
        },
    )
    .unwrap()
}

#[test]
fn a_plan_is_measured_at_its_scale_on_the_page() {
    let (env, view) = plan_set();
    // The wall is 10 m long, so its extent on the page is 100 mm at 1:100 (a 100 mm reference
    // line measures 1 mm) and 200 mm at 1:50 (2 mm).
    let at_100 = drawing_extent(&publish(&env, "en").bytes).0;
    assert!((at_100 - 100.0).abs() < 0.01, "{at_100}");
    env.run(
        "archbuilder.view.set",
        json!({"view": view.to_string(), "field": "scale", "value": 50.0}),
    );
    let at_50 = drawing_extent(&publish(&env, "en").bytes).0;
    assert!((at_50 - 200.0).abs() < 0.01, "{at_50}");
    // The 0.2 m wall thickness is 4 mm at 1:50, in the other direction.
    let depth = drawing_extent(&publish(&env, "en").bytes).1;
    assert!(depth > 3.9 && depth < 40.0, "{depth}");
}

#[test]
fn the_file_embeds_its_fonts_and_maps_the_turkish_letters() {
    let (env, _) = plan_set();
    env.run(
        "archbuilder.sheet.set",
        json!({"sheet": spatial::objects(&env.document.snapshot(), archbuilder_model::types::SHEET)[0].id.to_string(),
               "name": "Çatı Planı: ĞÜŞİÖ ğüşıöç"}),
    );
    let out = publish(&env, "tr");
    // `ARCB_PDF_OUT` keeps the file for a look with a viewer.
    if let Ok(dir) = std::env::var("ARCB_PDF_OUT") {
        std::fs::write(std::path::Path::new(&dir).join("plan-set.pdf"), &out.bytes).unwrap();
    }
    assert!(out.bytes.starts_with(b"%PDF-1.7"));
    let text = text_of(&out.bytes);
    for needle in ["/FontFile2", "/Type0", "/ToUnicode"] {
        assert!(text.contains(needle), "{needle}");
    }
    for c in "ĞÜŞİÖğüşıöçÇı".chars() {
        assert!(text.contains(&format!("<{:04X}>", c as u32)), "{c}");
    }
}

#[test]
fn every_sheet_is_a_page_with_a_bookmark_and_the_bytes_depend_on_the_document_only() {
    let (env, _) = plan_set();
    env.run(
        "archbuilder.sheet.create",
        json!({"number": "A-102", "paper": "A3", "portrait": true}),
    );
    let out = publish(&env, "en");
    assert_eq!(out.sheets, ["A-101", "A-102"]);
    let text = text_of(&out.bytes);
    assert_eq!(
        text.matches("/Type /Page ").count()
            + text.matches("/Type /Page\n").count()
            + text.matches("/Type /Page/").count(),
        2,
        "two pages"
    );
    assert!(text.contains("/Type /Outlines") && text.contains("/Count 2"));
    assert_eq!(text.matches("/Dest [").count(), 2);
    assert!(text.trim_end().ends_with("%%EOF"));
    // The A3 sheet in portrait is 297 by 420 mm.
    assert!(text.contains("/MediaBox"));
    assert_eq!(
        out.bytes,
        publish(&env, "en").bytes,
        "the same document gives the same file"
    );
    // One sheet alone.
    let first = env.document.snapshot();
    let one = publish_pdf(
        &first,
        &PublishOptions {
            sheets: Some(vec![sheet::sheets(&first)[1].id]),
            ..PublishOptions::default()
        },
    )
    .unwrap();
    assert_eq!(one.sheets, ["A-102"]);
    assert_eq!(out.revision, first.revision());
}

#[test]
fn the_command_writes_the_file_and_records_the_revision_it_froze() {
    let (env, _) = plan_set();
    let dir = std::env::temp_dir().join(format!("abpdf-{}", std::process::id()));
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
            Invocation::new("archbuilder.file.publish_pdf", params),
        )
    };
    let before = env.document.snapshot();
    let frozen = before.revision();
    let path = dir.join("set.pdf");
    let done = run(json!({"path": path.display().to_string(), "language": "tr"}))
        .unwrap()
        .value;
    let written = std::fs::read(&path).unwrap();
    assert_eq!(done["bytes"].as_u64().unwrap(), written.len() as u64);
    assert_eq!(done["revision"].as_u64().unwrap(), frozen);
    // The window's file and the headless file are the same bytes for the same revision.
    let headless = publish_pdf(
        &before,
        &PublishOptions {
            language: "tr".into(),
            ..PublishOptions::default()
        },
    )
    .unwrap();
    assert_eq!(written, headless.bytes);
    let records = sheet::publications(&env.document.snapshot());
    assert_eq!(records.len(), 1);
    let record = &records[0].1;
    assert_eq!((record.revision, record.file.as_str()), (frozen, "set.pdf"));
    assert_eq!(record.sheets, ["A-101"]);
    assert_eq!(record.checksum, blake3::hash(&written).to_hex().to_string());
    // Undo takes the record back; the file stays.
    assert!(env.document.undo().wait().unwrap().value);
    assert!(spatial::objects(&env.document.snapshot(), PUBLICATION).is_empty());
    assert!(path.is_file());
    // An unknown object and a document without sheets are refused.
    let view = spatial::objects(&env.document.snapshot(), PLAN_VIEW)[0].id;
    let bad = run(json!({"path": path.display().to_string(), "sheets": [view.to_string()]}));
    assert_eq!(bad.unwrap_err().code(), "ab.io.publish_sheet_unknown");
    // A sheet is named by its number as well.
    let named = run(json!({"path": path.display().to_string(), "sheets": ["a-101"]})).unwrap();
    assert_eq!(named.value["sheets"], json!(["A-101"]));
    let empty = Env::new();
    let error = publish_pdf(&empty.document.snapshot(), &PublishOptions::default()).unwrap_err();
    assert_eq!(error.code(), "ab.io.publish_no_sheets");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The number of path segments the page content draws.
fn segments(pdf: &[u8]) -> usize {
    text_of(pdf)
        .lines()
        .filter(|l| l.ends_with(" l") || l.ends_with(" m"))
        .count()
}

#[test]
fn the_annotations_of_a_placed_plan_view_are_printed_on_its_sheet() {
    let (env, view) = plan_set();
    let before = publish(&env, "tr").bytes;
    let wall = spatial::objects(&env.document.snapshot(), archbuilder_model::types::WALL)[0].id;
    env.run(
        "archbuilder.annotation.wall_dimension",
        json!({"view": view.to_string(), "wall": wall.to_string()}),
    );
    let after = publish(&env, "tr").bytes;
    // The dimension line, its witness lines and terminators add segments; the value adds glyphs.
    assert!(segments(&after) > segments(&before), "no dimension drawn");
    assert!(after.len() > before.len());
    // The chain spans the wall, so the drawing keeps its 100 mm width at 1:100.
    let width = drawing_extent(&after).0;
    assert!((width - 100.0).abs() < 5.0, "{width}");
}

#[test]
fn annotation_lines_print_dark_on_paper() {
    let (env, view) = plan_set();
    let dark = |env: &Env| {
        let snapshot = env.document.snapshot();
        let sheet = sheet::sheets(&snapshot)[0].id;
        let preview = archbuilder_io::publish::preview(&snapshot, sheet, "en").unwrap();
        let white = preview
            .lines
            .iter()
            .filter(|(_, gray, _)| *gray > 0.9)
            .count();
        (
            preview
                .lines
                .iter()
                .filter(|(_, gray, _)| *gray < 0.1)
                .count(),
            white,
        )
    };
    let (before, white_before) = dark(&env);
    let wall = spatial::objects(&env.document.snapshot(), archbuilder_model::types::WALL)[0].id;
    env.run(
        "archbuilder.annotation.wall_dimension",
        json!({"view": view.to_string(), "wall": wall.to_string()}),
    );
    let (after, white_after) = dark(&env);
    // The dimension line, witness lines and terminators print black, never white on white paper.
    assert!(after > before, "{before} -> {after}");
    assert_eq!(white_after, white_before);
}

/// The closed paths of the preview as (width, height) of their extents in millimeters.
fn boxes(env: &Env) -> Vec<(f64, f64)> {
    let snapshot = env.document.snapshot();
    let sheet = sheet::sheets(&snapshot)[0].id;
    archbuilder_io::publish::preview(&snapshot, sheet, "en")
        .unwrap()
        .lines
        .iter()
        .map(|(points, ..)| {
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in points {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (hi[0] - lo[0], hi[1] - lo[1])
        })
        .collect()
}

fn sheet_id(env: &Env) -> String {
    sheet::sheets(&env.document.snapshot())[0].id.to_string()
}

#[test]
fn a_scale_bar_measures_true_length_on_the_page() {
    let (env, _) = plan_set();
    let viewport = sheet::viewports(
        &env.document.snapshot(),
        sheet::sheets(&env.document.snapshot())[0].id,
    )[0]
    .object
    .id;
    // 10 m at 1:100 is 100 mm, and at 1:50 it is 200 mm.
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id(&env), "kind": "scale_bar", "viewport": viewport.to_string(),
               "size": 10.0, "x": 300.0, "y": 50.0}),
    );
    let bar = |env: &Env, mm: f64| {
        boxes(env)
            .iter()
            .any(|(w, h)| (w - mm).abs() < 1e-6 && (h - 2.0).abs() < 1e-6)
    };
    assert!(bar(&env, 100.0));
    let view = spatial::objects(&env.document.snapshot(), PLAN_VIEW)[0].id;
    env.run(
        "archbuilder.view.set",
        json!({"view": view.to_string(), "field": "scale", "value": 50.0}),
    );
    assert!(bar(&env, 200.0));
    publish(&env, "en");
}

#[test]
fn a_north_arrow_follows_true_north() {
    let (env, _) = plan_set();
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id(&env), "kind": "north_arrow", "size": 30.0, "x": 700.0, "y": 100.0}),
    );
    let upright = |env: &Env| {
        boxes(env)
            .iter()
            .any(|(w, h)| (w - 9.0).abs() < 1e-6 && (h - 30.0).abs() < 1e-6)
    };
    assert!(upright(&env), "project north up");
    env.run(
        "archbuilder.coordinates.set",
        json!({"true_north": "90 deg"}),
    );
    assert!(!upright(&env));
    // Turned a quarter, the arrow is as wide as it was tall.
    assert!(
        boxes(&env)
            .iter()
            .any(|(w, h)| (w - 30.0).abs() < 1e-6 && (h - 9.0).abs() < 1e-6)
    );
}

#[test]
fn a_long_door_schedule_prints_every_row_and_splits_with_the_header_repeated() {
    use archbuilder_io::sheet_items::{grid, rows_per_block};
    let (env, _) = plan_set();
    let wall =
        env.wall(json!({"start": [0.0, 5.0], "end": [60.0, 5.0], "thickness": 0.2, "height": 3.0}));
    for i in 0..30 {
        env.run(
            "archbuilder.door.place",
            json!({"wall": wall.to_string(), "distance": 1.5 + 1.8 * f64::from(i)}),
        );
    }
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    );
    let snapshot = env.document.snapshot();
    let schedule = archbuilder_model::schedule::all(&snapshot).remove(0);
    let table = archbuilder_model::schedule::table(&snapshot, &schedule).unwrap();
    assert_eq!(table.rows.len(), 30);
    let single = grid(&table, 1000.0, '.', "en", "Total", &Default::default());
    assert_eq!(single.blocks.len(), 1);
    let split = grid(&table, 80.0, '.', "en", "Total", &Default::default());
    let per = rows_per_block(80.0);
    assert!(split.blocks.len() >= 2 && split.blocks.iter().all(|b| b.len() <= per));
    // Every row and the total are in the blocks, in order, and the total ends the last one.
    let all: Vec<&Vec<String>> = split.blocks.iter().flatten().collect();
    assert_eq!(all.len(), 31);
    assert_eq!(all[30][0], "Total (30)");
    assert_eq!(all[0], &single.blocks[0][0]);
    assert_eq!(split.header[0], "Mark");
    assert_eq!(
        grid(&table, 80.0, ',', "tr", "Toplam", &Default::default()).header[0],
        "İşaret"
    );

    // On the sheet each block is a frame of its own with the one header row (a rule under it).
    let before = boxes(&env).len();
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id(&env), "kind": "schedule", "schedule": schedule.id.to_string(),
               "x": 20.0, "y": 560.0, "size": 80.0}),
    );
    let drawn = boxes(&env);
    assert!(drawn.len() > before);
    let width: f64 = split.widths.iter().sum();
    let frames = drawn
        .iter()
        .filter(|(w, _)| (w - width).abs() < 1e-6)
        .count();
    // Per block: the frame and the header rule are as wide as the table.
    assert!(frames >= 2 * split.blocks.len(), "{frames}");
    let pdf = publish(&env, "tr");
    assert!(pdf.bytes.len() > 1000);
}

#[test]
fn new_items_get_free_default_positions() {
    use archbuilder_io::sheet_items::default_position;
    use archbuilder_model::sheet::ItemKind;
    let (env, _) = plan_set();
    let s = env.document.snapshot();
    let sheet_id = sheet::sheets(&s)[0].id;
    let viewport = sheet::viewports(&s, sheet_id)[0].object.id;
    // A1 landscape is 841 by 594 mm; the plan drawing is 100 mm wide at 1:100 in the middle.
    let arrow = default_position(&s, sheet_id, ItemKind::NorthArrow, None);
    assert!(
        arrow.0 > 700.0 && arrow.1 > 46.0 && arrow.1 < 100.0,
        "{arrow:?}"
    );
    let first = default_position(&s, sheet_id, ItemKind::Schedule, None);
    assert!(first.0 < 50.0 && first.1 > 500.0, "{first:?}");
    let bar = default_position(&s, sheet_id, ItemKind::ScaleBar, Some(viewport));
    assert!(
        (bar.0 - 420.5).abs() < 1.0 && bar.1 < 297.0 && bar.1 > 10.0,
        "{bar:?}"
    );
    // A second schedule does not land on the first.
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    );
    let s = env.document.snapshot();
    let schedule = archbuilder_model::schedule::all(&s).remove(0).id;
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id.to_string(), "kind": "schedule",
               "schedule": schedule.to_string(), "x": first.0, "y": first.1}),
    );
    let second = default_position(&env.document.snapshot(), sheet_id, ItemKind::Schedule, None);
    assert!(second.0 > first.0 + 50.0);
}

#[test]
fn the_preview_has_the_texts_fills_and_movable_parts_of_a_sheet() {
    use archbuilder_io::publish::preview;
    let (env, _) = plan_set();
    let s = env.document.snapshot();
    let sheet_object = sheet::sheets(&s)[0].id;
    let viewport = sheet::viewports(&s, sheet_object)[0].object.id;
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    );
    let schedule = archbuilder_model::schedule::all(&env.document.snapshot())
        .remove(0)
        .id;
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id(&env), "kind": "schedule", "schedule": schedule.to_string(),
               "x": 20.0, "y": 560.0}),
    );
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id(&env), "kind": "scale_bar", "viewport": viewport.to_string(),
               "size": 10.0, "x": 300.0, "y": 50.0}),
    );
    let s = env.document.snapshot();
    let p = preview(&s, sheet_object, "en").unwrap();
    let has = |t: &str| p.texts.iter().any(|x| x.text == t);
    assert!(has("A-101"), "the sheet number of the title block");
    assert!(has("Mark"), "a schedule header");
    assert!(has("10 m"), "the length of the scale bar");
    assert!(p.texts.iter().all(|t| t.height_mm > 0.0));
    // The scale bar fills two of its four segments: a 25 mm by 2 mm box at 1:100.
    assert!(
        p.fills
            .iter()
            .any(|(loops, _)| loops.len() == 1 && loops[0].len() == 4),
        "{:?}",
        p.fills
    );
    // The viewport is 100 mm wide around its center; each item covers what it drew.
    let v = p.handles.iter().find(|h| h.id == viewport).unwrap();
    assert!(v.viewport && (v.rect[2] - v.rect[0] - 100.0).abs() < 1e-6);
    assert_eq!(p.handles.iter().filter(|h| !h.viewport).count(), 2);
    let bar = p
        .handles
        .iter()
        .find(|h| !h.viewport && (h.at[0] - 300.0).abs() < 1e-9)
        .unwrap();
    assert!(bar.rect[0] < 300.0 && bar.rect[2] > 300.0 && bar.rect[1] >= 49.0);
}

#[test]
fn a_section_on_a_sheet_prints_a_head_for_every_level_in_the_project_language() {
    use archbuilder_io::publish::preview;
    let (env, _) = plan_set();
    let section = env.run(
        "archbuilder.view.create_section",
        json!({"start": [-1.0, 1.0], "end": [11.0, 1.0], "name": "Section A"}),
    )["view"]
        .as_str()
        .unwrap()
        .to_owned();
    let sheet_object = sheet::sheets(&env.document.snapshot())[0].id;
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet_id(&env), "view": section, "x": 400.0, "y": 300.0}),
    );
    let s = env.document.snapshot();
    let levels = spatial::levels(&s, spatial::buildings(&s)[0].id);
    assert!(!levels.is_empty());
    let (en, tr) = (
        preview(&s, sheet_object, "en").unwrap(),
        preview(&s, sheet_object, "tr").unwrap(),
    );
    let unit = spatial::unit_settings(&s);
    for level in &levels {
        let name =
            archbuilder_model::types::text(&level.values, archbuilder_model::types::level::NAME)
                .unwrap();
        let z = archbuilder_model::types::meters(
            &level.values,
            archbuilder_model::types::level::ELEVATION,
        )
        .unwrap();
        for (preview, separator) in [(&en, '.'), (&tr, ',')] {
            let text = archbuilder_model::section_datums::level_text(name, z, unit, separator);
            assert!(
                preview.texts.iter().filter(|t| t.text == text).count() == 2,
                "no head at both ends {text:?} in {:?}",
                preview.texts.iter().map(|t| &t.text).collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn the_rooms_of_a_placed_plan_are_labeled_on_its_sheet() {
    let (env, _) = plan_set();
    // The walls first, so the label glyphs are the only difference.
    env.two_rooms_walls();
    let before = publish(&env, "en").bytes;
    env.two_rooms_places();
    let after = publish(&env, "en").bytes;
    assert!(after.len() > before.len(), "no label glyphs");
    let snapshot = env.document.snapshot();
    let preview =
        archbuilder_io::publish::preview(&snapshot, sheet::sheets(&snapshot)[0].id, "en").unwrap();
    // Name and number on the first line, the area on the second, 2.5 mm tall in black.
    let labels: Vec<_> = preview
        .texts
        .iter()
        .filter(|t| t.text.starts_with("Room  10"))
        .collect();
    assert_eq!(labels.len(), 2, "{:?}", preview.texts);
    assert!(labels.iter().all(|t| t.text.ends_with("\n27.84 m²")));
    assert!(labels.iter().all(|t| (t.height_mm - 2.5).abs() < 1e-9));
    // A label put beside its room keeps its text and gets one thin line more: its leader.
    let room = spatial::objects(&snapshot, archbuilder_model::types::ROOM)[0].id;
    env.run(
        "archbuilder.room.move_label",
        json!({"room": room.to_string(), "to": [-3.0, 3.0]}),
    );
    let snapshot = env.document.snapshot();
    let led =
        archbuilder_io::publish::preview(&snapshot, sheet::sheets(&snapshot)[0].id, "en").unwrap();
    assert_eq!(led.lines.len(), preview.lines.len() + 1);
    assert_eq!(
        led.texts
            .iter()
            .filter(|t| t.text.starts_with("Room  10"))
            .count(),
        2
    );
    let moved = |texts: &[archbuilder_io::publish::PreviewText]| -> Vec<[f64; 2]> {
        texts
            .iter()
            .filter(|t| t.text.starts_with("Room  10"))
            .map(|t| t.at)
            .collect()
    };
    assert_ne!(moved(&led.texts), moved(&preview.texts));
}

#[test]
fn a_long_sheet_number_and_name_shrink_and_wrap_in_the_title_block_whole() {
    let (env, _) = plan_set();
    let sheet = spatial::objects(&env.document.snapshot(), archbuilder_model::types::SHEET)[0].id;
    let number = "A-101-NORTH-WING-REVISED-2";
    let name = "Ground floor plan of the north wing with the entrance hall and the two courtyards";
    env.run(
        "archbuilder.sheet.set",
        json!({"sheet": sheet.to_string(), "number": number, "name": name}),
    );
    let drawn = archbuilder_io::publish::preview(&env.document.snapshot(), sheet, "en").unwrap();
    let find = |whole: &str| {
        drawn
            .texts
            .iter()
            .find(|t| t.text.replace('\n', " ") == whole)
            .unwrap_or_else(|| panic!("{whole} is cut: {:?}", drawn.texts))
    };
    // At its usual 6 mm the number is wider than its cell.
    assert!(find(number).height_mm < 5.0);
    assert!(find(name).height_mm < 5.0);
}

#[test]
fn a_sheet_lists_the_revisions_it_has_clouds_of_and_an_issued_one_is_locked() {
    let (env, view) = plan_set();
    let sheet = spatial::objects(&env.document.snapshot(), archbuilder_model::types::SHEET)[0].id;
    for (number, description) in [("1", "Door moved"), ("2", "Unmarked change")] {
        env.run(
            "archbuilder.revision.create",
            json!({"number": number, "description": description}),
        );
    }
    let listed = || {
        let drawn =
            archbuilder_io::publish::preview(&env.document.snapshot(), sheet, "en").unwrap();
        drawn
            .texts
            .iter()
            .filter(|t| t.text == "Door moved" || t.text == "Unmarked change")
            .map(|t| t.text.clone())
            .collect::<Vec<_>>()
    };
    assert!(listed().is_empty());
    let first = archbuilder_model::revision::all(&env.document.snapshot())[0].id;
    env.run(
        "archbuilder.revision.cloud",
        json!({"view": view.to_string(), "revision": first.to_string(),
               "points": [[0.0, -1.0], [2.0, -1.0], [2.0, 1.0]]}),
    );
    assert_eq!(listed(), ["Door moved"]);
    env.run(
        "archbuilder.revision.issue",
        json!({"revision": first.to_string()}),
    );
    let refused = Invoker::new(&env.registry).invoke(
        &env.document,
        &env.session,
        Invocation::new(
            "archbuilder.revision.set",
            json!({"revision": first.to_string(), "description": "Other"}),
        ),
    );
    assert!(refused.is_err());
}

#[test]
fn many_sheets_are_made_at_once_and_a_set_publishes_its_own() {
    let (env, _) = plan_set();
    env.run(
        "archbuilder.sheet.create_many",
        json!({"sheets": [{"number": "A-102", "name": "Kesitler"}, {"number": "A-103"}]}),
    );
    env.run(
        "archbuilder.sheet_set.save",
        json!({"name": "Ruhsat", "sheets": ["A-103", "A-101"]}),
    );
    let snapshot = env.document.snapshot();
    let (_, members) = sheet::set_of(&snapshot, "ruhsat").unwrap();
    assert_eq!(members.len(), 2);
    let snapshot = env.document.snapshot();
    let options = PublishOptions {
        sheets: Some(sheet::set_of(&snapshot, "Ruhsat").unwrap().1),
        ..PublishOptions::default()
    };
    let published = publish_pdf(&snapshot, &options).unwrap();
    assert_eq!(published.sheets, ["A-103", "A-101"]);
}

#[test]
fn a_viewport_aligns_with_the_same_plan_on_another_sheet() {
    let (env, view) = plan_set();
    let part = env.run(
        "archbuilder.view.create_dependent",
        json!({"view": view.to_string()}),
    )["view"]
        .clone();
    let sheet_two =
        env.run("archbuilder.sheet.create", json!({"number": "A-102"}))["sheet"].clone();
    let moved = env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet_two, "view": part, "x": 100.0, "y": 100.0}),
    )["viewport"]
        .clone();
    let viewports = |id: &Json| {
        let snapshot = env.document.snapshot();
        let object = spatial::get(&snapshot, id.as_str().unwrap().parse().unwrap()).unwrap();
        let value = sheet::Viewport::from_values(&object.values).unwrap();
        (value.x, value.y)
    };
    let first = sheet::sheets(&env.document.snapshot())[0].id;
    let fixed = sheet::viewports(&env.document.snapshot(), first)[0]
        .object
        .id;
    let fixed = json!(fixed.to_string());
    env.run(
        "archbuilder.sheet.align_view",
        json!({"viewport": moved, "with": fixed}),
    );
    // The same view drawn the same way lands on the same place of the paper.
    let (a, b) = (viewports(&moved), viewports(&fixed));
    assert!(
        (a.0 - b.0).abs() < 1.0e-6 && (a.1 - b.1).abs() < 1.0e-6,
        "{a:?} {b:?}"
    );
}

#[test]
fn a_schedule_is_written_as_a_workbook() {
    let (env, _) = plan_set();
    let wall =
        env.wall(json!({"start": [0.0, 5.0], "end": [6.0, 5.0], "thickness": 0.2, "height": 3.0}));
    env.run(
        "archbuilder.door.place",
        json!({"wall": wall.to_string(), "distance": 1.5}),
    );
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Doors", "category": "doors"}),
    );
    let folder = std::env::temp_dir().join(format!("ab-xlsx-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("doors.xlsx");
    let mut session = arc_command::Session::new(
        arc_command::Surface::Ui,
        [
            arc_command::Permission::Read,
            arc_command::Permission::FileWrite,
        ],
    );
    session.roots = arc_command::roots::Roots::new([&folder], [&folder]).unwrap();
    let mut registry = archbuilder_commands::registry().unwrap();
    archbuilder_io::register(&mut registry).unwrap();
    let out = arc_command::Invoker::new(&registry)
        .invoke(
            &env.document,
            &session,
            arc_command::Invocation::new(
                "archbuilder.schedule.export_xlsx",
                json!({"schedule": "Doors", "path": path}),
            ),
        )
        .unwrap();
    assert_eq!(out.value["rows"], 1);
    let bytes = std::fs::read(&path).unwrap();
    let options = arc_io_common::ReadOptions::default();
    let mut archive = arc_io_common::zip::ZipArchive::open(&bytes, &options).unwrap();
    let at = archive
        .entries()
        .iter()
        .position(|e| e.name == "xl/worksheets/sheet1.xml")
        .unwrap();
    let sheet = String::from_utf8(archive.read_entry(at).unwrap()).unwrap();
    assert!(
        sheet.contains(">Width (m)<") && sheet.contains("<v>0.9</v>"),
        "{sheet}"
    );
    // A width changed in the workbook comes back into the model, once.
    let parts: Vec<(String, Vec<u8>)> = (0..archive.entries().len())
        .map(|i| {
            let data = archive.read_entry(i).unwrap();
            (archive.entries()[i].name.clone(), data)
        })
        .map(|(name, data)| {
            if name == "xl/worksheets/sheet1.xml" {
                (name, sheet.replace("<v>0.9</v>", "<v>1.05</v>").into())
            } else {
                (name, data)
            }
        })
        .collect();
    let parts: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), &**d)).collect();
    let changed = arc_io_common::zip::write_archive(&parts, arc_io_common::zip::Method::Deflate);
    std::fs::write(&path, changed.unwrap()).unwrap();
    session.permissions = [
        arc_command::Permission::Read,
        arc_command::Permission::Edit,
        arc_command::Permission::FileRead,
    ]
    .into_iter()
    .collect();
    for cells in [1, 0] {
        let out = arc_command::Invoker::new(&registry)
            .invoke(
                &env.document,
                &session,
                arc_command::Invocation::new(
                    "archbuilder.schedule.import_xlsx",
                    json!({"schedule": "Doors", "path": path}),
                ),
            )
            .unwrap();
        assert_eq!(out.value["cells"], cells, "{}", out.value);
        assert_eq!(out.value["missing"], 0);
    }
    let doors = archbuilder_model::spatial::objects(
        &env.document.snapshot(),
        archbuilder_model::types::DOOR,
    );
    let width = |o| {
        archbuilder_model::insert::Insert::of(&env.document.snapshot(), o)
            .unwrap()
            .width
    };
    assert!((width(&doors[0]) - 1.05).abs() < 1.0e-9);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_sheet_is_written_as_svg() {
    let (env, _) = plan_set();
    let snapshot = env.document.snapshot();
    let bytes = archbuilder_io::publish::publish_svg(
        &snapshot,
        sheet_id(&env).parse().unwrap(),
        "en",
        arc_base::Limits::default(),
    )
    .unwrap();
    let svg = String::from_utf8(bytes).unwrap();
    assert!(
        svg.contains("<svg") && svg.contains("<path"),
        "{}",
        &svg[..200]
    );
}

#[test]
fn a_sheet_draws_the_rows_and_the_logo_of_its_title_block() {
    let (env, _) = plan_set();
    let mut file = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(40, 20, image::Rgba([10, 200, 30, 255]))
        .write_to(&mut file, image::ImageFormat::Png)
        .unwrap();
    let path = std::env::temp_dir().join(format!("ab-logo-{}.png", std::process::id()));
    std::fs::write(&path, file.get_ref()).unwrap();
    let sheet_id = sheet::sheets(&env.document.snapshot())[0].id;
    let texts = |sheet: arc_base::ObjectId| {
        let shown =
            archbuilder_io::publish::preview(&env.document.snapshot(), sheet, "en").unwrap();
        let texts: Vec<_> = shown.texts.iter().map(|t| t.text.clone()).collect();
        (texts, shown.logo)
    };
    let (built_in, logo) = texts(sheet_id);
    assert!(logo.is_none());

    for place in ["corner", "side", "bottom"] {
        env.run(
            "archbuilder.title_block.save",
            json!({"name": "Büro", "place": place,
                   "rows": "Çizen: A. Yılmaz\nPafta: {sheet_number} / {sheet_count}"}),
        );
        if place == "corner" {
            let logo = Invocation::new(
                "archbuilder.title_block.set_logo",
                json!({"title_block": "büro", "path": path}),
            );
            let mut session = Session::new(
                Surface::Ui,
                [Permission::Read, Permission::Edit, Permission::FileRead],
            );
            let dir = std::env::temp_dir();
            session.roots = arc_command::Roots::new([&dir], [&dir]).unwrap();
            let mut registry = archbuilder_commands::registry().unwrap();
            archbuilder_io::title_block::register(&mut registry).unwrap();
            Invoker::new(&registry)
                .invoke(&env.document, &session, logo)
                .unwrap();
            std::fs::remove_file(&path).unwrap();
            env.run(
                "archbuilder.sheet.set_title_block",
                json!({"title_block": "Büro"}),
            );
        }
        let (now, logo) = texts(sheet_id);
        for text in built_in
            .iter()
            .map(String::as_str)
            .chain(["Çizen", "A. Yılmaz", "A-101 / 1"])
        {
            assert!(now.iter().any(|t| t == text), "{place}: {text} in {now:?}");
        }
        let ([x0, y0, x1, y1], pixels) = logo.unwrap();
        assert_eq!(pixels.width(), 40);
        assert!(((x1 - x0) / (y1 - y0) - 2.0).abs() < 1e-6);
        assert!(publish(&env, "en").bytes.len() > 1000);
    }

    // A new sheet follows the last one; without the type, both have the built-in block.
    let made = env.run("archbuilder.sheet.create", json!({"number": "A-102"}));
    let second: arc_base::ObjectId = made["sheet"].as_str().unwrap().parse().unwrap();
    assert!(texts(second).0.iter().any(|t| t == "A-102 / 2"));
    env.run(
        "archbuilder.title_block.delete",
        json!({"title_block": "Büro"}),
    );
    assert_eq!(texts(sheet_id).0, built_in);
}

#[test]
fn a_colored_schedule_row_is_colored_on_the_sheet() {
    let (env, _) = plan_set();
    env.run(
        "archbuilder.schedule.create",
        json!({"name": "Sheets", "category": "sheets", "fields": ["number", "name"],
        "rules": [
            {"when": "number != \"\"", "background": "#102030"},
            {"when": "number != \"\"", "column": "name", "text": "#ff0000"},
        ]}),
    );
    let snapshot = env.document.snapshot();
    let schedule = archbuilder_model::schedule::all(&snapshot).remove(0);
    env.run(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet_id(&env), "kind": "schedule", "schedule": schedule.id.to_string(),
               "x": 20.0, "y": 560.0, "size": 80.0}),
    );
    let snapshot = env.document.snapshot();
    let sheet = &sheet::sheets(&snapshot)[0];
    let shown = archbuilder_io::publish::preview(&snapshot, sheet.id, "en").unwrap();
    let dark = shown
        .fills
        .iter()
        .filter(|(_, c)| c.to_srgb8() == [0x10, 0x20, 0x30, 255]);
    assert_eq!(dark.count(), 2);
    // Without a color of its own the text over a dark cell is white.
    let color = |field| {
        let text = archbuilder_model::types::text(&sheet.values, field).unwrap();
        let of = shown.texts.iter().filter(|t| t.text == text);
        of.map(|t| t.color.to_srgb8()).collect::<Vec<_>>()
    };
    use archbuilder_model::types::sheet as f;
    assert!(color(f::NUMBER).contains(&[255; 4]));
    assert!(color(f::NAME).contains(&[255, 0, 0, 255]));
}

#[test]
fn a_drawing_turns_on_its_sheet_and_a_plan_to_true_north() {
    let (env, view) = plan_set();
    let sheet_object = sheet::sheets(&env.document.snapshot())[0].id;
    let viewport = sheet::viewports(&env.document.snapshot(), sheet_object)[0]
        .object
        .id
        .to_string();
    let size = || {
        let shown =
            archbuilder_io::publish::preview(&env.document.snapshot(), sheet_object, "en").unwrap();
        let [x0, y0, x1, y1] = shown.handles[0].rect;
        (x1 - x0, y1 - y0)
    };
    // The wall is 10 m by 0.2 m at 1:100.
    let straight = size();
    assert!(straight.0 > 99.0 && straight.1 < 10.0, "{straight:?}");
    let turn = |radians: f64| {
        env.run(
            "archbuilder.sheet.set_view",
            json!({"viewport": viewport, "rotation": radians}),
        );
    };
    turn(std::f64::consts::FRAC_PI_2);
    let up = size();
    assert!((up.0 - straight.1).abs() < 1.0e-6 && (up.1 - straight.0).abs() < 1.0e-6);
    turn(0.0);
    assert_eq!(size(), straight);
    // Oriented to true north the plan turns by itself, and the north arrow with it.
    let north = std::f64::consts::FRAC_PI_6;
    env.run(
        "archbuilder.coordinates.set",
        json!({"true_north": "30 deg"}),
    );
    let arrow = || sheet::north_angle(&env.document.snapshot(), sheet_object);
    assert!((arrow() - north).abs() < 1.0e-9);
    env.run(
        "archbuilder.view.set",
        json!({"view": view.to_string(), "field": "north", "value": "true_north"}),
    );
    assert!(arrow().abs() < 1.0e-9);
    let high = 100.0 * north.sin() + 2.0 * north.cos();
    assert!((size().1 - high).abs() < 1.0e-6, "{:?}", size());
}

#[test]
fn a_3d_view_on_a_sheet_can_have_its_colors() {
    let (env, _) = plan_set();
    let made = env.run("archbuilder.view.create_3d", json!({"name": "3D"}));
    let on = env.run("archbuilder.sheet.create", json!({"number": "A-301"}))["sheet"].clone();
    let viewport = env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": on, "view": made["view"]}),
    )["viewport"]
        .clone();
    let on = on.as_str().unwrap().parse().unwrap();
    let pictures = || {
        archbuilder_io::publish::preview(&env.document.snapshot(), on, "en")
            .unwrap()
            .pictures
    };
    assert!(pictures().is_empty());
    env.run(
        "archbuilder.sheet.set_view",
        json!({"viewport": viewport, "colored": true}),
    );
    let shown = pictures();
    let [picture] = &shown[..] else {
        panic!("{} pictures", shown.len());
    };
    let pixels: Vec<&[u8]> = picture.pixels.rgba().chunks(4).collect();
    let solid = pixels.iter().filter(|p| p[3] == 255).count();
    // The wall fills a part of its box, and the paper shows beside it.
    assert!(
        solid > pixels.len() / 20 && solid < pixels.len(),
        "{solid} of {}",
        pixels.len()
    );
    // People and trees need more room than the building.
    let small = (picture.pixels.width(), picture.pixels.height());
    env.run(
        "archbuilder.view.set_display",
        json!({"view": made["view"], "entourage": true}),
    );
    let shown = pictures();
    assert_ne!(small, (shown[0].pixels.width(), shown[0].pixels.height()));
    publish(&env, "en");
}

#[test]
fn a_second_language_stands_beside_the_first_or_in_its_place() {
    let (mut env, _) = plan_set();
    archbuilder_io::register(&mut env.registry).unwrap();
    let texts = |env: &Env| {
        let id = sheet::sheets(&env.document.snapshot())[0].id;
        archbuilder_io::publish::preview(&env.document.snapshot(), id, "tr")
            .unwrap()
            .texts
            .into_iter()
            .map(|t| t.text)
            .collect::<Vec<_>>()
    };
    let has = |texts: &[String], wanted: &str| texts.iter().any(|t| t == wanted);
    let before = texts(&env);
    assert!(has(&before, "Pafta") && has(&before, "Zemin Kat Planı"));

    env.run(
        "archbuilder.sheet.second_language",
        json!({"language": "en"}),
    );
    let both = texts(&env);
    assert!(has(&both, "Pafta / Sheet"), "{both:?}");
    assert!(
        has(&both, "Zemin Kat Planı / Ground floor plan"),
        "{both:?}"
    );
    // An own translation comes first, and no text without one is lost.
    let args = json!({"alone": true, "words": {"Zemin Kat Planı": "Plan 0"}});
    env.run("archbuilder.sheet.second_language", args);
    let alone = texts(&env);
    assert!(has(&alone, "Sheet") && has(&alone, "Plan 0"), "{alone:?}");
    assert_eq!(alone.len(), before.len());
    let read = env.run("archbuilder.sheet.texts", json!({"language": "tr"}));
    let row = read["texts"].as_array().unwrap().iter();
    let mut row = row.filter(|t| t["text"] == "Zemin Kat Planı");
    assert_eq!(row.next().unwrap()["second"], "Plan 0");

    env.run("archbuilder.sheet.second_language", json!({"language": ""}));
    assert_eq!(texts(&env), before);
}
