//! Drawings laid under the plans: a DXF and a DWG file read, drawn on the plans they are for,
//! aligned by points, moved, reloaded in place, their layers hidden, and refused when unusable.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test code"
)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use arc_draft::display::Shape;
use arc_draft::image::ImageSource;
use archbuilder_model::plan::{self, Built, Filter};
use archbuilder_model::types::{PLAN_VIEW, STOREY};
use archbuilder_model::{spatial, underlay};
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

    fn corners(&self, id: ObjectId) -> Vec<[f64; 2]> {
        let s = self.document.snapshot();
        underlay::corners(&spatial::get(&s, id).unwrap().values)
    }

    fn plan(&self, view: usize) -> Arc<Built> {
        let s = self.document.snapshot();
        let view = spatial::objects(&s, PLAN_VIEW)[view].clone();
        plan::build(&s, &view, &Filter::default(), &Cancel::new()).unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A DXF file with the unit code `unit`, one line a pair of points and layer each, and a filled
/// triangle on the layer `FILL`.
fn dxf(unit: u8, lines: &[([f64; 2], [f64; 2], &str)], fill: bool) -> String {
    let mut out = format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n"
    );
    for (a, b, layer) in lines {
        write!(
            out,
            "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a[0], a[1], b[0], b[1]
        )
        .unwrap();
    }
    if fill {
        out +=
            "0\nSOLID\n8\nFILL\n10\n0\n20\n0\n11\n1000\n21\n0\n12\n0\n22\n1000\n13\n0\n23\n1000\n";
    }
    out + "0\nENDSEC\n0\nEOF\n"
}

fn id_of(value: &Json) -> ObjectId {
    value["underlay"].as_str().unwrap().parse().unwrap()
}

fn near(a: [f64; 2], b: [f64; 2]) {
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3, "{a:?} {b:?}");
}

const HOUSE: [([f64; 2], [f64; 2], &str); 2] = [
    ([0.0, 0.0], [8000.0, 0.0], "WALLS"),
    ([8000.0, 0.0], [8000.0, 5000.0], "AXES"),
];

#[test]
fn a_dxf_file_lies_under_the_plans_and_is_aligned_moved_and_reloaded() {
    let env = Env::new("underlay");
    let file = env.write("house.dxf", dxf(4, &HOUSE, true).as_bytes());
    let made = env
        .run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    let id = id_of(&made);
    assert_eq!(made["unit_guessed"], json!(false));
    assert_eq!(made["paths"], json!(3), "{made}");
    near(env.corners(id)[2], [8.0, 5.0]);

    // Every plan draws it, the triangle as a fill, and a click finds it.
    let built = env.plan(0);
    assert_eq!(built.primitives_of(id).len(), 3);
    let fills = built.sheets.list.primitives.iter();
    assert_eq!(
        fills
            .filter(|p| matches!(p.shape, Shape::Region(_)))
            .count(),
        1
    );
    assert_eq!(plan::hits(&built, [4.0, 0.01], 0.05).direct, vec![id]);
    let s = env.document.snapshot();
    let storey = spatial::objects(&s, STOREY)[0].id;
    let lines = underlay::segments_near(&s, storey, &[], ([4.0, 0.01], 0.05), 32);
    assert_eq!(lines, vec![[[0.0, 0.0], [8.0, 0.0]]]);
    drop(s);

    // Two of its points to two others: turned a quarter and half as large again.
    env.run(
        "archbuilder.underlay.align",
        json!({"points": [[0.0, 0.0], [8.0, 0.0], [1.0, 1.0], [1.0, 13.0]]}),
    )
    .unwrap();
    near(env.corners(id)[0], [1.0, 1.0]);
    near(env.corners(id)[1], [1.0, 13.0]);
    near(env.corners(id)[2], [-6.5, 13.0]);
    // A known length scales it about the first point.
    env.run(
        "archbuilder.underlay.align",
        json!({"points": [[1.0, 1.0], [1.0, 13.0]], "length": 8.0}),
    )
    .unwrap();
    near(env.corners(id)[1], [1.0, 9.0]);
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [id.to_string()], "displacement": [2.0, 0.0]}),
    )
    .unwrap();
    near(env.corners(id)[1], [3.0, 9.0]);

    // The same file changes nothing; a changed one is read and keeps its place.
    let same = env.run("archbuilder.underlay.reload", json!({})).unwrap();
    assert_eq!(same["changed"], json!(false));
    env.write("house.dxf", dxf(4, &HOUSE[..1], false).as_bytes());
    let again = env.run("archbuilder.underlay.reload", json!({})).unwrap();
    assert_eq!(
        (&again["changed"], &again["paths"]),
        (&json!(true), &json!(1))
    );
    near(env.corners(id)[1], [3.0, 9.0]);
}

#[test]
fn layers_and_plans_of_an_underlay_are_chosen() {
    let env = Env::new("underlay-layers");
    let file = env.write("house.dxf", dxf(4, &HOUSE, false).as_bytes());
    let id = id_of(
        &env.run("archbuilder.underlay.add", json!({"path": file}))
            .unwrap(),
    );
    env.run("archbuilder.underlay.set", json!({"hidden": ["AXES"]}))
        .unwrap();
    assert_eq!(env.plan(0).primitives_of(id).len(), 1);
    let refused = env
        .run("archbuilder.underlay.set", json!({"hidden": ["NONE"]}))
        .unwrap_err();
    assert_eq!(refused.code(), "ab.io.underlay_invalid");
    env.run("archbuilder.underlay.set", json!({"hidden": []}))
        .unwrap();

    let s = env.document.snapshot();
    let views = spatial::objects(&s, PLAN_VIEW);
    let of = |k: usize| archbuilder_model::view::levels_of(&s, &views[k]).unwrap().0;
    let other = (1..views.len()).find(|k| of(*k) != of(0)).unwrap();
    env.run(
        "archbuilder.underlay.set",
        json!({"storey": of(0).to_string()}),
    )
    .unwrap();
    assert_eq!(env.plan(0).primitives_of(id).len(), 2);
    assert!(env.plan(other).primitives_of(id).is_empty());
    env.run("archbuilder.underlay.set", json!({"everywhere": true}))
        .unwrap();
    assert_eq!(env.plan(other).primitives_of(id).len(), 2);
}

#[test]
fn a_far_drawing_comes_to_the_origin_and_a_missing_unit_is_guessed() {
    let env = Env::new("underlay-far");
    let far = HOUSE.map(|(a, b, layer)| {
        let to = |p: [f64; 2]| [p[0] + 4.0e8, p[1] + 5.0e9];
        (to(a), to(b), layer)
    });
    let file = env.write("far.dxf", dxf(0, &far, false).as_bytes());
    let made = env
        .run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    assert_eq!(made["unit_guessed"], json!(true));
    let corners = env.corners(id_of(&made));
    assert!(corners.iter().flatten().all(|v| v.abs() < 20.0));
    near(
        [corners[2][0] - corners[0][0], corners[2][1] - corners[0][1]],
        [8.0, 5.0],
    );
    // A stated unit wins over the guess.
    let again = env
        .run("archbuilder.underlay.reload", json!({"unit": "centimeter"}))
        .unwrap();
    assert!((again["size"][0].as_f64().unwrap() - 80.0).abs() < 1e-2);
}

#[test]
fn a_dwg_file_is_read_and_a_file_that_is_no_drawing_is_refused() {
    let env = Env::new("underlay-dwg");
    let sample = arc_io_dwg::testing::sample_dwg_bytes().unwrap();
    let file = env.write("sample.dwg", &sample);
    let made = env
        .run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    // A line, and a circle in a block.
    assert_eq!(made["paths"], json!(2), "{made}");
    assert!(made["layers"].as_array().unwrap().contains(&json!("WALLS")));
    for (name, bytes, code) in [
        (
            "text.dxf",
            &b"not a drawing"[..],
            "ab.io.underlay_unreadable",
        ),
        ("cut.dwg", &sample[..200], "ab.io.underlay_unreadable"),
        (
            "empty.dxf",
            dxf(4, &[], false).as_bytes(),
            "ab.io.underlay_empty",
        ),
    ] {
        let path = env.write(name, bytes);
        let refused = env
            .run("archbuilder.underlay.add", json!({"path": path}))
            .unwrap_err();
        assert_eq!(refused.code(), code, "{name}: {refused:?}");
    }
    assert!(Path::new(&file).exists());
}

/// A view refuses a drawing with thousands of changes of style, which a file with mixed colors has.
#[test]
fn lines_of_one_color_are_drawn_together() {
    let env = Env::new("underlay-colors");
    let lines: Vec<_> = (0_u8..200)
        .map(|i| {
            let y = f64::from(i) * 50.0;
            // The color code follows the name of the layer.
            let layer = ["WALLS\n62\n1", "WALLS\n62\n5"][usize::from(i % 2)];
            ([0.0, y], [8000.0, y], layer)
        })
        .collect();
    let file = env.write("colors.dxf", dxf(4, &lines, false).as_bytes());
    env.run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    let built = env.plan(0);
    let drawn = &built.sheets.list.primitives;
    assert_eq!(drawn.len(), 200);
    let changes = drawn.windows(2).filter(|w| w[0].color != w[1].color);
    assert_eq!(changes.count(), 1);
}

#[test]
fn a_picture_is_laid_out_aligned_cut_by_the_crop_and_refused_when_damaged() {
    let env = Env::new("underlay-picture");
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(40, 20, image::Rgb([200, 0, 0]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let file = env.write("scan.png", &png);
    let made = env
        .run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    let id = id_of(&made);
    assert_eq!(made["unit_guessed"], json!(true));
    near(env.corners(id)[2], [20.0, 10.0]);
    env.run(
        "archbuilder.underlay.align",
        json!({"points": [[0.0, 0.0], [20.0, 0.0]], "length": 8.0}),
    )
    .unwrap();

    let picture = |built: &Built| {
        let laid = underlay::laid_pictures(&built.sheets);
        let Some(Shape::Image(placed)) = laid.first().map(|p| &p.shape) else {
            panic!("no picture");
        };
        placed.clone()
    };
    let placed = picture(&env.plan(0));
    near([placed.width.x, placed.height.y], [8.0, 4.0]);
    let s = env.document.snapshot();
    let pixels = underlay::Pictures {
        snapshot: s.clone(),
        lines_only: false,
    }
    .image(&placed.path)
    .unwrap();
    assert_eq!((pixels.width(), pixels.height()), (40, 20));
    // A view cropped inside the picture still shows it, though no edge of it is left.
    let view = spatial::objects(&s, PLAN_VIEW)[0].id;
    env.run(
        "archbuilder.view.set_crop",
        json!({"view": view.to_string(), "from": [1.0, 1.0], "to": [3.0, 2.0]}),
    )
    .unwrap();
    let cut = picture(&env.plan(0)).boundary.bounding_box();
    near([cut.min().x, cut.min().y], [1.0, 1.0]);
    near([cut.max().x, cut.max().y], [3.0, 2.0]);

    let broken = env.write("broken.png", &png[..30]);
    let error = env
        .run("archbuilder.underlay.add", json!({"path": broken}))
        .unwrap_err();
    assert_eq!(error.code(), "ab.io.underlay_unreadable");
}

/// A PDF file with a page of 200 by 100 mm with a black square at its lower left, and an empty one.
fn pdf() -> String {
    let page = "/Type /Page /Parent 2 0 R /MediaBox [0 0 566.929 283.465]";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_owned(),
        format!("<< {page} /Contents 4 0 R >>"),
        "<< /Length 17 >>\nstream\n0 0 100 100 re f\n\nendstream".to_owned(),
        format!("<< {page} >>"),
    ];
    let mut out = "%PDF-1.4\n".to_owned();
    let mut at = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        at.push(out.len());
        write!(out, "{} 0 obj\n{object}\nendobj\n", n + 1).unwrap();
    }
    let table = out.len();
    out += "xref\n0 6\n0000000000 65535 f \n";
    for offset in at {
        writeln!(out, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer << /Size 6 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    )
    .unwrap();
    out
}

#[test]
fn a_page_of_a_pdf_file_is_drawn_and_another_page_is_chosen() {
    let env = Env::new("underlay-pdf");
    let file = env.write("plan.pdf", pdf().as_bytes());
    let made = env
        .run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    let id = id_of(&made);
    assert_eq!(made["pages"], json!(2));
    // At 1:100 a page of 200 by 100 mm is 20 by 10 m.
    near(env.corners(id)[2], [20.0, 10.0]);
    let pixel = |x: usize, y: usize| {
        let image = underlay::Pictures {
            snapshot: env.document.snapshot(),
            lines_only: false,
        }
        .image(&id.to_string())
        .unwrap();
        let at = (image.height() as usize - 1 - y) * image.width() as usize + x;
        image.rgba()[at * 4..][..4].to_vec()
    };
    assert_eq!(pixel(10, 10), [0, 0, 0, 255], "the square");
    assert_eq!(pixel(1000, 500), [255; 4], "the paper");
    env.run("archbuilder.underlay.reload", json!({"page": 2}))
        .unwrap();
    assert_eq!(pixel(10, 10), [255; 4], "the empty page");
    // The page is kept, and one the file does not have changes nothing.
    let same = env.run("archbuilder.underlay.reload", json!({})).unwrap();
    assert_eq!(same["changed"], json!(false));
    let error = env
        .run("archbuilder.underlay.reload", json!({"page": 3}))
        .unwrap_err();
    assert_eq!(error.code(), "ab.io.underlay_unreadable");
}

/// The page of `content` in a PDF file, 200 by 100 mm, with a font and a layer named `A-DUVAR`.
fn page_of(content: &str) -> String {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 566.929 283.465] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> /Properties << /L1 6 0 R >> >> >>"
            .to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Type /OCG /Name (A-DUVAR) >>".to_owned(),
    ];
    let mut out = "%PDF-1.5\n".to_owned();
    let mut at = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        at.push(out.len());
        write!(out, "{} 0 obj\n{object}\nendobj\n", n + 1).unwrap();
    }
    let table = out.len();
    out += "xref\n0 7\n0000000000 65535 f \n";
    for offset in at {
        writeln!(out, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer << /Size 7 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    )
    .unwrap();
    out
}

/// Points of paper per meter at 1:100.
const PAPER: f64 = 72.0 / 2.54;

/// A room of 6 by 4 m inside walls of 20 cm, with a door of 90 cm in the lower wall, a window of
/// 1.2 m in the upper one and the word `SALON`.
fn room(wall: &str) -> String {
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        let [x, y, w, h] = [x, y, w, h].map(|v| v * PAPER);
        format!("{x:.4} {y:.4} {w:.4} {h:.4} re {wall}\n")
    };
    let line = |a: [f64; 2], b: [f64; 2]| {
        let [a, b] = [a, b].map(|p| p.map(|v| v * PAPER));
        format!("{:.4} {:.4} m {:.4} {:.4} l S\n", a[0], a[1], b[0], b[1])
    };
    let mut out = "/OC /L1 BDC\n0.5 w\n".to_owned();
    for (x, y, w, h) in [
        (2.0, 2.0, 2.0, 0.2),
        (4.9, 2.0, 3.5, 0.2),
        (2.0, 6.2, 2.6, 0.2),
        (5.8, 6.2, 2.6, 0.2),
        (2.0, 2.2, 0.2, 4.0),
        (8.2, 2.2, 0.2, 4.0),
    ] {
        out += &rect(x, y, w, h);
    }
    out += "EMC\n0.4 w\n";
    for y in [6.2, 6.3, 6.4] {
        out += &line([4.6, y], [5.8, y]);
    }
    // The leaf stands open into the room, its arc drawn in the same go.
    let k = 0.9 * 0.5523;
    let p = |x: f64, y: f64| format!("{:.4} {:.4} ", x * PAPER, y * PAPER);
    out += &p(4.0, 2.2);
    out += "m ";
    out += &p(4.0, 3.1);
    out += "l ";
    out += &p(4.0 + k, 3.1);
    out += &p(4.9, 2.2 + k);
    out += &p(4.9, 2.2);
    out += "c S\n";
    out += &format!("BT /F1 8 Tf {}Td [(SA) -20 (LON)] TJ ET\n", p(5.0, 4.5));
    out
}

/// What is recognized in the underlay `id`.
fn recognized(env: &Env, id: ObjectId) -> archbuilder_model::recognize::Found {
    let object = spatial::get(&env.document.snapshot(), id).unwrap();
    let found = archbuilder_model::recognize::of_underlay(&object.values, &Default::default());
    found.unwrap()
}

/// The walls, doors and windows of [`room`] are there with their sizes.
fn is_room(found: &archbuilder_model::recognize::Found, near: f64) {
    use archbuilder_model::recognize::Kind;
    assert_eq!(found.walls.len(), 4, "{:?}", found.walls);
    for wall in &found.walls {
        assert!((wall.thickness - 0.2).abs() < near, "{wall:?}");
    }
    let of = |kind: Kind| -> Vec<f64> {
        let all = found.openings.iter().filter(|o| o.kind == kind);
        all.map(|o| o.width).collect()
    };
    let (doors, windows) = (of(Kind::Door), of(Kind::Window));
    assert_eq!((doors.len(), windows.len()), (1, 1), "{:?}", found.openings);
    assert!((doors[0] - 0.9).abs() < near && (windows[0] - 1.2).abs() < near);
}

#[test]
fn the_lines_and_texts_of_a_pdf_page_are_read_and_make_walls() {
    let env = Env::new("underlay-trace-pdf");
    let file = env.write("plan.pdf", page_of(&room("S")).as_bytes());
    let made = env
        .run("archbuilder.underlay.add", json!({"path": file}))
        .unwrap();
    let traced = env.run("archbuilder.underlay.trace", json!({})).unwrap();
    assert_ne!(id_of(&traced), id_of(&made));
    let layers = traced["layers"].as_array().unwrap();
    assert!(layers.contains(&json!("A-DUVAR")), "{layers:?}");
    let id = id_of(&traced);
    near(env.corners(id)[2], [20.0, 10.0]);
    let found = recognized(&env, id);
    is_room(&found, 0.005);
    let names: Vec<&str> = found.names.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert_eq!(names[0].to_uppercase(), "SALON");

    // Read again it keeps its size, and what has lines already is not read twice.
    let again = env
        .run(
            "archbuilder.underlay.reload",
            json!({"underlay": id.to_string()}),
        )
        .unwrap();
    assert_eq!(again["changed"], json!(false));
    let same = env
        .run(
            "archbuilder.underlay.trace",
            json!({"underlay": id.to_string()}),
        )
        .unwrap();
    assert_eq!((id_of(&same), &same["changed"]), (id, &json!(false)));
}

#[test]
fn the_pixels_of_a_picture_are_read_and_make_walls() {
    let env = Env::new("underlay-trace-picture");
    let page = archbuilder_io::pdf_page::print_page(page_of(&room("f")).into_bytes(), 1).unwrap();
    for (name, turn) in [("plan.png", 0.0_f32), ("askew.png", 0.02)] {
        let picture = image::load_from_memory(&page.png).unwrap().into_luma8();
        let (w, h) = picture.dimensions();
        // A scan: gray at one side and not quite straight.
        let scan = image::GrayImage::from_fn(w, h, |x, y| {
            let (s, c) = turn.sin_cos();
            let (dx, dy) = (x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0);
            let from = (
                dx * c - dy * s + w as f32 / 2.0,
                dx * s + dy * c + h as f32 / 2.0,
            );
            let old = if from.0 >= 0.0 && from.1 >= 0.0 {
                picture.get_pixel_checked(from.0.round() as u32, from.1.round() as u32)
            } else {
                None
            };
            let old = old.map_or(255.0, |p| f32::from(p.0[0]));
            image::Luma([(old * (1.0 - 0.3 * x as f32 / w as f32)) as u8])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        scan.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let file = env.write(name, png.get_ref());
        let made = env
            .run(
                "archbuilder.underlay.add",
                json!({"path": file, "width": 20.0}),
            )
            .unwrap();
        // The picture is in the project: its file is not needed.
        std::fs::remove_file(&file).unwrap();
        let ask = json!({"underlay": made["underlay"]});
        let traced = env.run("archbuilder.underlay.trace", ask).unwrap();
        is_room(&recognized(&env, id_of(&traced)), 0.03);
    }
}

#[test]
fn a_material_takes_a_picture_as_its_texture_and_keeps_it() {
    use archbuilder_model::texture::covering;

    let env = Env::new("picture");
    let brick = json!({"name": "Facing", "texture": "brick", "texture_size": 2.0});
    let made = env.run("archbuilder.material.create", brick).unwrap();
    let id: ObjectId = made["material"].as_str().unwrap().parse().unwrap();
    let of = |env: &Env| covering(&env.document.snapshot(), id).unwrap();
    // One repeat is 2 m wide; the same pixels serve every element.
    let first = of(&env);
    assert!((first.place[0][0] - 0.5).abs() < 1e-6);
    assert!(Arc::ptr_eq(&first.pixels, &of(&env).pixels));

    let mut file = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 2, image::Rgba([10, 200, 30, 255]))
        .write_to(&mut file, image::ImageFormat::Png)
        .unwrap();
    let path = env.write("wall.png", file.get_ref());
    let set = |path: &str| {
        let params = json!({"material": "Facing", "path": path});
        env.run("archbuilder.material.set_picture", params)
    };
    set(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let picture = of(&env);
    assert_eq!((picture.pixels.width(), picture.pixels.height()), (4, 2));
    // 2 m wide, so 1 m high.
    assert!((picture.place[1][1] + 1.0).abs() < 1e-6);
    // Another change of the material leaves the picture.
    let turn = json!({"material": "Facing", "texture_angle": 90.0});
    env.run("archbuilder.material.set", turn).unwrap();
    assert_eq!(of(&env).pixels.width(), 4);
    let text = env.write("text.png", b"no picture");
    assert_eq!(set(&text).unwrap_err().code(), "ab.io.picture_unreadable");
}
