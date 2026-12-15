//! PDF publishing of a plan set: true scale measured on the page, embedded fonts and Turkish text,
//! one bookmark per sheet, one document revision per publication, and the command's record.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use archbuilder_io::publish::{PublishOptions, publish_pdf};
use archbuilder_model::sheet;
use archbuilder_model::spatial;
use archbuilder_model::types::{PLAN_VIEW, PUBLICATION};
use common::Env;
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
    let text = String::from_utf8_lossy(pdf);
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
    let text = String::from_utf8_lossy(&out.bytes);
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
    let text = String::from_utf8_lossy(&out.bytes);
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
    let empty = Env::new();
    let error = publish_pdf(&empty.document.snapshot(), &PublishOptions::default()).unwrap_err();
    assert_eq!(error.code(), "ab.io.publish_no_sheets");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The number of path segments the page content draws.
fn segments(pdf: &[u8]) -> usize {
    String::from_utf8_lossy(pdf)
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
