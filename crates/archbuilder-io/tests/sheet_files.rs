//! Views and files put on sheets: a copy for a view that is on one, a saved default 3D view,
//! browser groups, and pictures and CAD drawings that are cut, turned, drawn and published.

#![allow(clippy::unwrap_used, clippy::cast_precision_loss, reason = "test code")]

use std::path::PathBuf;
use std::sync::Arc;

use arc_base::{Limits, ObjectId};
use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_io::publish::{PublishOptions, preview, publish_pdf};
use archbuilder_model::types::{MODEL_VIEW, PLAN_VIEW};
use archbuilder_model::{plan, sheet, spatial};
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
    dir: PathBuf,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("archbuilder-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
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
        let mut registry = archbuilder_commands::registry().unwrap();
        archbuilder_io::register(&mut registry).unwrap();
        let mut session = Session::new(
            Surface::Ui,
            [Permission::Read, Permission::Edit, Permission::FileRead],
        );
        session.roots = Roots::new([&dir], [&dir]).unwrap();
        let env = Self {
            document,
            session,
            registry,
            dir,
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Json> {
        let invocation = Invocation::new(command, params);
        Invoker::new(&self.registry)
            .invoke(&self.document, &self.session, invocation)
            .map(|o| o.value)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }

    fn undo(&self) {
        self.document.undo().wait().unwrap();
    }

    fn sheet(&self) -> ObjectId {
        let made = self
            .run("archbuilder.sheet.create", json!({"number": "A-1"}))
            .unwrap();
        made["sheet"].as_str().unwrap().parse().unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_view_on_a_sheet_is_placed_again_as_a_copy_in_one_step() {
    let env = Env::new("sheet-copy");
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
    )
    .unwrap();
    let on = env.sheet().to_string();
    env.run("archbuilder.view.ensure_defaults", json!({}))
        .unwrap();
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    let place = |duplicate| {
        env.run(
            "archbuilder.sheet.place_view",
            json!({"sheet": on, "view": view.to_string(), "duplicate": duplicate}),
        )
    };
    let views = spatial::objects(&env.snapshot(), PLAN_VIEW).len();
    place(true).unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), PLAN_VIEW).len(), views);
    assert!(place(false).is_err());
    place(true).unwrap();
    let count = |s: &Snapshot| {
        let sheet = sheet::sheets(s)[0].id;
        (
            spatial::objects(s, PLAN_VIEW).len(),
            sheet::viewports(s, sheet).len(),
        )
    };
    assert_eq!(count(&env.snapshot()), (views + 1, 2));
    env.undo();
    assert_eq!(count(&env.snapshot()), (views, 1));

    // The default 3D view is saved and placed together; a saved one is copied with its camera.
    env.run(
        "archbuilder.sheet.place_3d_view",
        json!({"sheet": on, "view": {"eye": [8.0, -8.0, 6.0], "target": [0.0, 0.0, 0.0],
            "perspective": false, "style": "hidden_line"}}),
    )
    .unwrap();
    let made = spatial::objects(&env.snapshot(), MODEL_VIEW)[0].clone();
    env.run(
        "archbuilder.view.duplicate",
        json!({"view": made.id.to_string()}),
    )
    .unwrap();
    let models = spatial::objects(&env.snapshot(), MODEL_VIEW);
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].values[1..], models[1].values[1..]);
    env.undo();
    env.undo();
    assert!(spatial::objects(&env.snapshot(), MODEL_VIEW).is_empty());

    // Moving to a group is one step; without one the discipline of the view says.
    let group = |s: &Snapshot| plan::browser_group(s, view);
    assert_eq!(group(&env.snapshot()), "architecture");
    env.run(
        "archbuilder.view.set_group",
        json!({"views": [view.to_string()], "group": "Site works"}),
    )
    .unwrap();
    assert_eq!(group(&env.snapshot()), "Site works");
    env.undo();
    assert_eq!(group(&env.snapshot()), "architecture");
}

#[test]
fn a_picture_and_a_drawing_are_cut_turned_drawn_and_published() {
    let env = Env::new("sheet-files");
    let on = env.sheet();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(40, 20, image::Rgb([200, 0, 0]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let file = env.write("photo.png", &png.into_inner());
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nA\n10\n0\n20\n0\n11\n10\n21\n10\n\
        0\nENDSEC\n0\nEOF\n";
    let drawing = env.write("detail.dxf", dxf.as_bytes());
    let import = |path: &str| {
        let made = env
            .run(
                "archbuilder.sheet.import",
                json!({"sheet": on.to_string(), "path": path, "width": 100.0, "x": 300.0, "y": 300.0}),
            )
            .unwrap();
        made["item"].as_str().unwrap().to_owned()
    };
    let (picture, lines) = (import(&file), import(&drawing));
    let set = |item: &str, mut with: Json| {
        with["item"] = json!(item);
        env.run("archbuilder.sheet.set_item", with).unwrap();
    };
    set(&picture, json!({"crop": [0.5, 0.0, 0.0, 0.0]}));
    set(&lines, json!({"crop": [0.0, 0.0, 0.5, 0.0]}));
    let shown = preview(&env.snapshot(), on, "en").unwrap();
    assert_eq!(shown.pictures.len(), 1);
    let [first, .., last] = shown.pictures[0].shares;
    assert!((first[0] - 0.5).abs() < 1.0e-6 && last[0] - 0.5 < 1.0e-6);
    // The half of the diagonal of the 100 mm square that is left of the middle.
    let rect = |id: &str| {
        shown
            .handles
            .iter()
            .find(|h| h.id.to_string() == id)
            .unwrap()
            .rect
    };
    let close = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0e-3);
    assert!(
        close(rect(&lines), [250.0, 250.0, 300.0, 300.0]),
        "{:?}",
        rect(&lines)
    );
    assert!(
        close(rect(&picture), [300.0, 275.0, 350.0, 325.0]),
        "{:?}",
        rect(&picture)
    );
    set(
        &picture,
        json!({"rotation": std::f64::consts::FRAC_PI_2, "front": false}),
    );
    let turned = preview(&env.snapshot(), on, "en").unwrap();
    let after = turned.handles.iter().find(|h| h.id.to_string() == picture);
    assert!(close(after.unwrap().rect, [275.0, 300.0, 325.0, 350.0]));
    env.undo();
    env.run("archbuilder.sheet.reload_item", json!({"item": picture}))
        .unwrap();
    let published = publish_pdf(
        &env.snapshot(),
        &PublishOptions {
            limits: Limits::DEFAULT,
            ..PublishOptions::default()
        },
    )
    .unwrap();
    assert_eq!(published.sheets, ["A-1"]);
    assert!(
        env.run(
            "archbuilder.sheet.import",
            json!({"sheet": on.to_string(), "path": env.write("bad.png", b"\x89PNG junk")}),
        )
        .is_err()
    );
}

#[test]
fn a_file_under_the_views_comes_back_in_front_and_crops_that_hide_all_leave_the_sheet() {
    let env = Env::new("sheet-order");
    let on = env.sheet();
    // A picture of two by two pixels.
    let png: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 2,
        0, 0, 0, 253, 212, 154, 115, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 104, 112, 80, 0,
        34, 6, 8, 5, 0, 26, 14, 3, 129, 156, 14, 57, 199, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
        130,
    ];
    let path = env.write("p.png", png);
    let made = env
        .run(
            "archbuilder.sheet.import",
            json!({"sheet": on.to_string(), "path": path}),
        )
        .unwrap();
    let item: ObjectId = made["item"].as_str().unwrap().parse().unwrap();
    let front = |value: bool| {
        env.run(
            "archbuilder.sheet.set_item",
            json!({"item": item.to_string(), "front": value}),
        )
        .unwrap();
    };
    let under = || {
        let shown = preview(&env.snapshot(), on, "en").unwrap();
        let handle = shown.handles.iter().find(|h| h.id == item).unwrap();
        (handle.under, shown.pictures[0].front)
    };
    assert_eq!(under(), (false, true));
    front(false);
    front(false);
    assert_eq!(under(), (true, false));
    front(true);
    assert_eq!(under(), (false, true));

    // A damaged file: the crops add up to the whole width.
    env.document
        .submit(move |txn| {
            for name in ["crop_left", "crop_right"] {
                let half = Some(arc_doc::Value::F64(0.5));
                txn.modify(item, arc_doc::FieldPath::new(name), half)?;
            }
            Ok(())
        })
        .wait()
        .unwrap();
    assert!(preview(&env.snapshot(), on, "en").is_ok());
}
