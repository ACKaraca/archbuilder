//! The parts for the workshop and the factory: steel, precast panels and bent bars.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "test code")]

use std::sync::Arc;

use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::steel::{self, Face, Part, Stock};
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
    seed: u64,
}

impl Env {
    fn new(dir: &std::path::Path) -> Self {
        // Identifiers of its own for every model, as in the application.
        static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seed = SEED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
            [
                Permission::Read,
                Permission::Edit,
                Permission::FileRead,
                Permission::FileWrite,
            ],
        );
        session.roots = Roots::new([dir], [dir]).unwrap();
        let env = Self {
            document,
            session,
            registry,
            seed,
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Json> {
        let mut invocation = Invocation::new(command, params);
        invocation.seed = self.seed;
        Invoker::new(&self.registry)
            .invoke(&self.document, &self.session, invocation)
            .map(|o| o.value)
    }
}

fn length(part: &Part) -> f64 {
    (part.size()[0] * 1.0e4).round() / 1.0e4
}

#[test]
#[allow(clippy::cognitive_complexity, reason = "one case after the other")]
fn a_frame_gives_its_members_plates_and_holes() {
    let dir = std::env::temp_dir().join(format!("archbuilder-steel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let mut beams = Vec::new();
    // The beams meet the flanges of the columns.
    for y in [0.0, 5.0, 10.0] {
        for x in [0.0, 6.0] {
            let column =
                json!({"at": [x, y], "section": "HEB200", "height": 3.0, "rotation": "90 deg"});
            env.run("archbuilder.column.create", column).unwrap();
        }
        let beam = json!({"start": [0.0, y], "end": [6.0, y], "section": "IPE300"});
        let made = env.run("archbuilder.beam.create", beam).unwrap();
        beams.push(made["member"].clone());
    }
    for (command, hosts) in [("end_plate", &beams[..2]), ("angle_cleat", &beams[2..])] {
        let command = format!("archbuilder.connection.{command}");
        env.run(&command, json!({"hosts": hosts})).unwrap();
    }
    let found = steel::parts(&env.document.snapshot());
    let of = |letter: char| -> Vec<&Part> {
        let some = found.parts.iter().filter(|p| p.mark.starts_with(letter));
        some.collect()
    };
    let both = of('B');
    assert_eq!(both.len(), 2, "{both:?}");
    let (plain, plated) = (both[0], both[1]);
    let (plain, plated) = if plain.count == 1 {
        (plain, plated)
    } else {
        (plated, plain)
    };
    // The two beams with end plates of 10 mm at both ends are one part.
    assert_eq!((plain.count, plated.count), (1, 2));
    assert!((length(plain) - length(plated) - 0.02).abs() < 1e-6);
    assert!(plated.drills.is_empty());
    // Three bolts of 20 mm at each end through the web.
    assert_eq!(plain.drills.len(), 6, "{plain:?}");
    let web = |d: &steel::Drill| d.face == Face::Front && (d.diameter - 0.022).abs() < 1e-9;
    assert!(plain.drills.iter().all(web));
    let up: f64 = plain.drills.iter().map(|d| d.at[1]).sum::<f64>() / 6.0;
    assert!((up - 0.15).abs() < 1e-9, "{up}");
    // Four plates and four angles, each with the holes of its bolts.
    let plates = of('P');
    assert_eq!((plates.len(), plates[0].count), (1, 4), "{plates:?}");
    assert_eq!(plates[0].drills.len(), 6);
    let angles = of('L');
    assert_eq!(angles.iter().map(|a| a.count).sum::<usize>(), 4);
    for angle in &angles {
        assert_eq!(angle.drills.len(), 6, "{angle:?}");
        for d in &angle.drills {
            assert!((0.04..0.07).contains(&d.at[1]), "{angle:?}");
            assert!((0.0..length(angle)).contains(&d.at[0]), "{angle:?}");
        }
    }
    // The bolts of every beam go through the columns too.
    assert!(
        of('C').iter().all(|c| !c.drills.is_empty()),
        "{:?}",
        of('C')
    );
    assert!(found.skipped.is_empty());

    let file = dir.join("frame.zip");
    let made = env
        .run(
            "archbuilder.file.export_steel",
            json!({"path": file.to_str().unwrap()}),
        )
        .unwrap();
    assert_eq!(made["pieces"], 6 + 3 + 4 + 4);
    let bytes = std::fs::read(&file).unwrap();
    let options = arc_io_common::ReadOptions::default();
    let mut archive = arc_io_common::zip::ZipArchive::open(&bytes, &options).unwrap();
    let mut text = |name: String| {
        let at = archive.entries().iter().position(|e| e.name == name);
        String::from_utf8(archive.read_entry(at.unwrap()).unwrap()).unwrap()
    };
    let nc = text(format!("nc/{}.nc1", plain.mark));
    assert!(nc.starts_with("ST\r\n") && nc.ends_with("EN\r\n"), "{nc}");
    assert!(nc.contains("  IPE300\r\n  I\r\n"), "{nc}");
    assert_eq!(nc.matches("\r\n  v ").count(), 6, "{nc}");
    let plate = plates[0];
    let nc = text(format!("nc/{}.nc1", plate.mark));
    // Four corners and the first again.
    assert_eq!(nc.split("AK\r\n").nth(1).unwrap().lines().count(), 6);
    let dxf = text(format!("dxf/{}.dxf", plate.mark));
    let read = arc_io_dxf::read(dxf.as_bytes(), &mut arc_io_dxf::ReadOptions::default()).unwrap();
    assert_eq!(read.drawing.entities.len(), 7, "an outline and six holes");
    assert!(matches!(plate.stock, Stock::Plate { .. }));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn precast_panels_and_bent_bars_go_to_the_factory() {
    use archbuilder_model::precast;

    let dir = std::env::temp_dir().join(format!("archbuilder-precast-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let wall = |start: [f64; 2], end: [f64; 2]| {
        let params = json!({"start": start, "end": end, "height": 3.0});
        env.run("archbuilder.wall.create", params).unwrap()["wall"].clone()
    };
    let (long, side) = (wall([0.0, 0.0], [12.0, 0.0]), wall([0.0, 0.0], [0.0, 6.0]));
    let opening = json!({"wall": long, "distance": 4.0, "width": 1.0, "height": 1.2, "sill": 0.9});
    env.run("archbuilder.window.place", opening).unwrap();
    let slab =
        json!({"thickness": 0.2, "points": [[0.0, 20.0], [10.0, 20.0], [10.0, 26.0], [0.0, 26.0]]});
    let floor = env.run("archbuilder.floor.create", slab).unwrap()["floor"].clone();

    let rules = json!({"hosts": [long, side], "width": 5.0, "joint": 0.02});
    let made = env.run("archbuilder.precast.divide", rules).unwrap();
    assert_eq!(
        (&made["hosts"], &made["panels"]),
        (&json!(2), &json!(5)),
        "{made}"
    );
    let rules = json!({"hosts": [floor], "width": 1.2, "joint": 0.0});
    let made = env.run("archbuilder.precast.divide", rules).unwrap();
    assert_eq!(made["panels"], 9, "{made}");

    let snapshot = env.document.snapshot();
    let found = precast::of_project(&snapshot);
    let walls = || found.pieces.iter().filter(|p| p.mark.starts_with('W'));
    let holes: usize = walls().map(|p| p.panels[0].holes.len()).sum();
    assert_eq!(holes, 1, "the window lies in one panel");
    // Eight strips of 1.2 m and one of what is left of the 10 m, all over the 6 m.
    let strips: Vec<_> = found
        .pieces
        .iter()
        .filter(|p| p.mark.starts_with('S'))
        .map(|p| {
            (
                p.panels.len(),
                p.panels[0].size.map(|s| (s * 1000.0).round()),
            )
        })
        .collect();
    assert_eq!(strips, [(8, [6000.0, 1200.0]), (1, [6000.0, 400.0])]);
    for panel in found.pieces.iter().flat_map(|p| &p.panels) {
        assert!((panel.mass - 2400.0 * panel.area * panel.thickness).abs() < 1.0);
        assert!(
            panel
                .lifts
                .iter()
                .all(|p| p[0] > 0.0 && p[0] < panel.size[0])
        );
    }
    let file = dir.join("panels.zip");
    let params = json!({"path": file.to_str().unwrap()});
    let made = env.run("archbuilder.file.export_precast", params).unwrap();
    assert_eq!(made["panels"], 14, "{made}");
    let bytes = std::fs::read(&file).unwrap();
    let options = arc_io_common::ReadOptions::default();
    let mut archive = arc_io_common::zip::ZipArchive::open(&bytes, &options).unwrap();
    let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
    assert_eq!(names.len(), 1 + found.pieces.len() + 1, "{names:?}");
    for (k, name) in names.iter().enumerate().skip(1) {
        let dxf = archive.read_entry(k).unwrap();
        let mut options = arc_io_dxf::ReadOptions::default();
        let read = arc_io_dxf::read(&dxf, &mut options).unwrap();
        assert!(!read.drawing.entities.is_empty(), "{name}");
    }

    let column = json!({"at": [30.0, 0.0], "section": "30x50", "height": 3.0});
    let column = env.run("archbuilder.column.create", column).unwrap()["member"].clone();
    env.run("archbuilder.rebar.cage", json!({"hosts": [column]}))
        .unwrap();
    let file = dir.join("bars.abs");
    let params = json!({"path": file.to_str().unwrap()});
    let made = env.run("archbuilder.file.export_bvbs", params).unwrap();
    assert_eq!(made["skipped"], json!([]), "{made}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.lines().all(|l| l.starts_with("BF2D@Hjbars@r@i@p")),
        "{text}"
    );
    // A tie has five legs with four turns the same way.
    assert!(text.contains("@w90@l"), "{text}");

    // Without a width the walls are cast in place again.
    env.run("archbuilder.precast.divide", json!({"hosts": [long, side]}))
        .unwrap();
    let left = precast::of_project(&env.document.snapshot());
    assert!(left.pieces.iter().all(|p| p.mark.starts_with('S')));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn panels_of_timber_have_their_lamellas_and_say_when_they_are_too_weak() {
    use archbuilder_model::precast;

    let dir = std::env::temp_dir().join(format!("archbuilder-clt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env::new(&dir);
    let wall = |start: [f64; 2], end: [f64; 2]| {
        let params = json!({"start": start, "end": end, "height": 3.0});
        env.run("archbuilder.wall.create", params).unwrap()["wall"].clone()
    };
    let (_, side) = (wall([0.0, 0.0], [12.0, 0.0]), wall([0.0, 0.0], [0.0, 6.0]));
    let slab =
        json!({"thickness": 0.2, "points": [[0.0, 20.0], [10.0, 20.0], [10.0, 26.0], [0.0, 26.0]]});
    let floor = env.run("archbuilder.floor.create", slab).unwrap()["floor"].clone();
    let rules = json!({"hosts": [side, floor], "width": 3.0, "lamellas": [40, 20, 40, 20, 40]});
    env.run("archbuilder.precast.divide", rules).unwrap();
    let found = precast::of_project(&env.document.snapshot());
    let timber = |p: &&precast::Panel| !p.lamellas.is_none();
    let all: Vec<_> = found
        .pieces
        .iter()
        .flat_map(|p| &p.panels)
        .filter(timber)
        .collect();
    assert_eq!(all.len(), 2 + 4);
    for panel in all {
        assert!((panel.thickness - 0.16).abs() < 1e-9 && panel.mass > 0.0);
        assert!(!panel.too_large());
        let uses = panel.uses(6_000.0, 50_000.0);
        assert_eq!(uses.len(), if panel.wall { 1 } else { 4 }, "{uses:?}");
        // Under the load of an archive six meters are too much for it; three meters of wall are not.
        assert_eq!(uses[0].1 > 1.0, !panel.wall, "{uses:?}");
    }
    let wrong = json!({"hosts": [side], "width": 3.0, "lamellas": [40, 40]});
    assert!(env.run("archbuilder.precast.divide", wrong).is_err());
    std::fs::remove_dir_all(&dir).ok();
}
