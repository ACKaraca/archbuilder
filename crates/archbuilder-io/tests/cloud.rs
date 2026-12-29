//! Scan files: every format gives the same points, a link keeps their place and bounds only, and a
//! damaged file is refused.

#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::many_single_char_names,
    reason = "test code"
)]

use std::fs::File;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::roots::Roots;
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_io::cloud::{self, Cloud};
use archbuilder_model::types::{STOREY, WALL};
use archbuilder_model::{link, spatial};
use serde_json::{Value as Json, json};

const EAST: f64 = 500_123.0;
const NORTH: f64 = 4_200_456.0;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("archbuilder-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A room of 6 by 4 by 3 m in map coordinates: 1200 points, red.
fn room() -> Vec<[f64; 3]> {
    (0..1200)
        .map(|i| {
            let (u, v) = (f64::from(i % 40) / 39.0, f64::from(i / 40) / 29.0);
            let (x, y) = match i % 4 {
                0 => (u * 6.0, 0.0),
                1 => (u * 6.0, 4.0),
                2 => (0.0, u * 4.0),
                _ => (6.0, u * 4.0),
            };
            [EAST + x, NORTH + y, 850.0 + v * 3.0]
        })
        .collect()
}

/// A LAS 1.2 file of format 2; packed when `laz`.
fn las(points: &[[f64; 3]], laz: bool) -> Vec<u8> {
    let offset = [500_000.0, 4_200_000.0, 0.0];
    let mut records = Vec::new();
    for p in points {
        for (v, o) in p.iter().zip(offset) {
            records.extend((((v - o) * 1000.0).round() as i32).to_le_bytes());
        }
        records.extend([0_u8; 8]);
        for c in [0xff00_u16, 0, 0] {
            records.extend(c.to_le_bytes());
        }
    }
    let vlr = laz::LazVlrBuilder::default()
        .with_point_format(2, 0)
        .unwrap()
        .build();
    let mut packing = Vec::new();
    vlr.write_to(&mut packing).unwrap();
    let data = 227 + if laz { 54 + packing.len() } else { 0 };
    let mut h = vec![0_u8; 227];
    let mut put = |at: usize, bytes: &[u8]| h[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"LASF");
    put(24, &[1, 2]);
    put(94, &227_u16.to_le_bytes());
    put(96, &(data as u32).to_le_bytes());
    put(100, &u32::from(laz).to_le_bytes());
    put(104, &[if laz { 0x82 } else { 2 }]);
    put(105, &26_u16.to_le_bytes());
    put(107, &(points.len() as u32).to_le_bytes());
    for i in 0..3 {
        put(131 + i * 8, &0.001_f64.to_le_bytes());
        put(155 + i * 8, &offset[i].to_le_bytes());
        let of = |f: fn(f64, f64) -> f64| points.iter().map(|p| p[i]).reduce(f).unwrap();
        put(179 + i * 16, &of(f64::max).to_le_bytes());
        put(187 + i * 16, &of(f64::min).to_le_bytes());
    }
    let mut out = Cursor::new(h);
    out.set_position(227);
    if laz {
        let mut v = vec![0_u8; 54];
        v[2..16].copy_from_slice(b"laszip encoded");
        v[18..20].copy_from_slice(&22204_u16.to_le_bytes());
        v[20..22].copy_from_slice(&(packing.len() as u16).to_le_bytes());
        out.write_all(&v).unwrap();
        out.write_all(&packing).unwrap();
        laz::compress_buffer(&mut out, &records, vlr).unwrap();
    } else {
        out.write_all(&records).unwrap();
    }
    out.into_inner()
}

/// An E57 file whose scan stands at its place by its pose, turned a quarter.
fn e57(points: &[[f64; 3]]) -> Vec<u8> {
    use e57::{Quaternion, Record, RecordValue, Transform, Translation};
    let mut out = Cursor::new(Vec::new());
    let mut writer = e57::E57Writer::new(&mut out, "file").unwrap();
    let prototype = vec![
        Record::CARTESIAN_X_F64,
        Record::CARTESIAN_Y_F64,
        Record::CARTESIAN_Z_F64,
        Record::COLOR_RED_U8,
        Record::COLOR_GREEN_U8,
        Record::COLOR_BLUE_U8,
    ];
    let mut scan = writer.add_pointcloud("scan", prototype).unwrap();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    scan.set_transform(Some(Transform {
        rotation: Quaternion {
            w: half,
            x: 0.0,
            y: 0.0,
            z: half,
        },
        translation: Translation {
            x: EAST,
            y: NORTH,
            z: 850.0,
        },
    }));
    for p in points {
        // A quarter turn takes (y, -x) to (x, y).
        let (x, y) = (p[0] - EAST, p[1] - NORTH);
        scan.add_point(vec![
            RecordValue::Double(y),
            RecordValue::Double(-x),
            RecordValue::Double(p[2] - 850.0),
            RecordValue::Integer(255),
            RecordValue::Integer(0),
            RecordValue::Integer(0),
        ])
        .unwrap();
    }
    scan.finalize().unwrap();
    writer.finalize().unwrap();
    drop(writer);
    out.into_inner()
}

fn ply(points: &[[f64; 3]], format: &str) -> Vec<u8> {
    let mut out = format!(
        "ply\nformat {format} 1.0\ncomment x\nelement vertex {}\nproperty double x\nproperty double y\nproperty double z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 0\nproperty list uchar int vertex_indices\nend_header\n",
        points.len()
    )
    .into_bytes();
    for p in points {
        match format {
            "ascii" => writeln!(out, "{} {} {} 255 0 0", p[0], p[1], p[2]).unwrap(),
            _ => {
                for v in p {
                    if format == "binary_big_endian" {
                        out.extend(v.to_be_bytes());
                    } else {
                        out.extend(v.to_le_bytes());
                    }
                }
                out.extend([255, 0, 0]);
            }
        }
    }
    out
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn read(path: &Path, most: usize) -> arc_base::Result<Cloud> {
    let extension = path.extension().unwrap().to_str().unwrap();
    cloud::read(
        File::open(path).unwrap(),
        extension,
        None,
        most,
        &mut || Ok(()),
    )
}

fn text(points: &[[f64; 3]], intensity: &str, between: &str) -> Vec<u8> {
    let mut out = format!("{}\n", points.len());
    for p in points {
        let place = p.map(|v| v.to_string()).join(between);
        out += &format!("{place}{between}{intensity}255{between}0{between}0\n");
    }
    out.into_bytes()
}

#[test]
fn every_format_gives_the_same_points() {
    let dir = folder("cloud-formats");
    let points = room();
    for (name, bytes) in [
        ("a.las", las(&points, false)),
        ("a.laz", las(&points, true)),
        ("a.e57", e57(&points)),
        ("a.ply", ply(&points, "ascii")),
        ("b.ply", ply(&points, "binary_little_endian")),
        ("c.ply", ply(&points, "binary_big_endian")),
        ("a.pts", text(&points, "-120 ", " ")),
        ("a.csv", text(&points, "", ";")),
    ] {
        let path = write(&dir, name, &bytes);
        let cloud = read(&path, cloud::MAX_POINTS).unwrap();
        assert_eq!(cloud.points.len(), points.len(), "{name}");
        assert_eq!(cloud.extent.count, points.len() as u64, "{name}");
        assert_eq!(cloud.extent.shift, [500_000.0, 4_200_000.0], "{name}");
        for (p, q) in cloud.points.iter().zip(&points) {
            let q = [q[0] - 500_000.0, q[1] - 4_200_000.0, q[2]];
            assert!(
                p.iter()
                    .zip(q)
                    .all(|(p, q)| (f64::from(*p) - q).abs() < 2e-3),
                "{name}: {p:?} {q:?}"
            );
        }
        assert!(
            cloud
                .colors
                .iter()
                .all(|c| *c == [255, 0, 0] || *c == [254, 0, 0]),
            "{name}"
        );
        // The header, where one states the bounds, says what the points say.
        let extension = path.extension().unwrap().to_str().unwrap();
        if let Some(extent) = cloud::header(File::open(&path).unwrap(), extension).unwrap() {
            for i in 0..3 {
                assert!((extent.low[i] - cloud.extent.low[i]).abs() < 2e-3, "{name}");
                assert!(
                    (extent.high[i] - cloud.extent.high[i]).abs() < 2e-3,
                    "{name}"
                );
            }
            assert_eq!(extent.shift, cloud.extent.shift, "{name}");
        } else {
            assert!(!name.ends_with("las") && !name.ends_with("laz"));
        }
    }
    let thin = read(&dir.join("a.las"), 100).unwrap();
    assert!((50..100).contains(&thin.points.len()));
    assert_eq!(thin.extent.count, 1200);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_damaged_file_is_refused_or_read_as_far_as_it_goes() {
    let dir = folder("cloud-damaged");
    let points = room();
    let whole = [
        ("las", las(&points, false)),
        ("laz", las(&points, true)),
        ("e57", e57(&points)),
        ("ply", ply(&points, "binary_little_endian")),
    ];
    for (extension, bytes) in &whole {
        for cut in [0, 3, 60, 230, bytes.len() / 2] {
            let path = write(&dir, &format!("cut.{extension}"), &bytes[..cut]);
            if let Ok(cloud) = read(&path, 1000) {
                assert!(cloud.extent.count < 1200, "{extension} at {cut}");
            }
        }
        // Every byte of the first ones turned over in its turn: any answer but a crash.
        for at in (0..bytes.len().min(400)).step_by(3) {
            let mut bent = bytes.clone();
            bent[at] ^= 0xff;
            let path = write(&dir, &format!("bent.{extension}"), &bent);
            let _ = read(&path, 1000);
            let _ = cloud::header(File::open(&path).unwrap(), extension);
        }
    }
    let path = write(&dir, "empty.xyz", b"x y z\nno points here\n");
    assert_eq!(read(&path, 10).unwrap_err().code(), "ab.io.scan_empty");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A new project in memory whose session may read and write in `dir`.
fn project(dir: &Path) -> (Document, Registry, Session) {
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
    session.roots = Roots::new([dir], [dir]).unwrap();
    Invoker::new(&registry)
        .invoke(
            &document,
            &session,
            Invocation::new("archbuilder.project.new", json!({})),
        )
        .unwrap();
    (document, registry, session)
}

#[test]
fn a_linked_scan_keeps_its_place_and_bounds_only() {
    let dir = folder("cloud-link");
    let points = room();
    let one = write(&dir, "one.las", &las(&points, false));
    let far: Vec<[f64; 3]> = points.iter().map(|p| [p[0] + 1000.0, p[1], p[2]]).collect();
    let two = write(&dir, "two.xyz", &text(&far, "", " "));

    let (document, registry, session) = project(&dir);
    let run = |command: &str, params: Json| {
        Invoker::new(&registry)
            .invoke(&document, &session, Invocation::new(command, params))
            .map(|o| o.value)
    };
    let add = |path: &Path| {
        let made = run("archbuilder.link.add", json!({"path": path})).unwrap();
        assert_eq!(made["points"], json!(1200));
        made["link"].as_str().unwrap().parse::<ObjectId>().unwrap()
    };
    let bounds = |id: ObjectId| {
        let s = document.snapshot();
        link::bounds(&spatial::get(&s, id).unwrap().values).unwrap()
    };
    // The first scan stands with its middle on the origin, the next one beside it as in the map.
    let first = add(&one);
    let (low, high) = bounds(first);
    for (v, wanted) in low
        .into_iter()
        .chain(high)
        .zip([-3.0, -2.0, 0.0, 3.0, 2.0, 3.0])
    {
        assert!((v - wanted).abs() < 0.02, "{low:?} {high:?}");
    }
    let second = add(&two);
    assert!((bounds(second).0[0] - 997.0).abs() < 0.02);
    assert!((bounds(second).0[2]).abs() < 0.02);
    assert!(archbuilder_io::link::was_read(one.to_str().unwrap()));

    let s = document.snapshot();
    let record = spatial::get(&s, first).unwrap();
    assert!(link::is_scan(&record.values));
    assert_eq!(
        link::scan_shift(&record.values),
        Some([500_000.0, 4_200_000.0])
    );
    // The frame is no body of the mesh export.
    let mesh = dir.join("none.obj");
    assert!(run("archbuilder.file.export_mesh", json!({"path": mesh})).is_err());

    let again = run(
        "archbuilder.link.reload",
        json!({"link": first.to_string()}),
    )
    .unwrap();
    assert_eq!(again["changed"], json!(false));
    std::fs::write(&one, las(&points[..800], false)).unwrap();
    let again = run(
        "archbuilder.link.reload",
        json!({"link": first.to_string()}),
    )
    .unwrap();
    assert_eq!(again["changed"], json!(true));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_building_is_made_from_what_a_scan_shows_of_it() {
    let dir = folder("cloud-building");
    // One room of 6 x 4 m inside, scanned from the inside, with its floor at 4 m.
    let mut points = Vec::new();
    let mut face = |u: usize, v: usize, at: &dyn Fn(f64, f64) -> [f64; 3]| {
        for i in 0..=u * 20 {
            for j in 0..=v * 20 {
                points.push(at(i as f64 * 0.05, j as f64 * 0.05));
            }
        }
    };
    for side in [0.0, 6.0] {
        face(4, 3, &|a, b| [side, a, 4.0 + b]);
    }
    for side in [0.0, 4.0] {
        face(6, 3, &|a, b| [a, side, 4.0 + b]);
    }
    for level in [4.0, 7.0] {
        face(6, 4, &|a, b| [a, b, level]);
    }
    let path = write(&dir, "room.ply", &ply(&points, "binary_little_endian"));
    let (document, registry, session) = project(&dir);
    let run = |command: &str, params: Json| {
        Invoker::new(&registry)
            .invoke(&document, &session, Invocation::new(command, params))
            .map(|o| o.value)
    };
    run("archbuilder.link.add", json!({"path": path})).unwrap();
    let found = run("archbuilder.scan.find", json!({})).unwrap();
    assert_eq!(found["storeys"].as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found["assumed"], json!(4));
    let before = spatial::objects(&document.snapshot(), STOREY).len();
    let made = run("archbuilder.scan.build", found["build"].clone()).unwrap();
    assert_eq!(made["elements"].as_array().unwrap().len(), 5, "{found}");
    let snapshot = document.snapshot();
    let added = made["storeys"].as_u64().unwrap();
    assert_eq!(
        spatial::objects(&snapshot, STOREY).len() as u64,
        before as u64 + added
    );
    // The walls close a room of the size inside.
    let storey = spatial::objects(&snapshot, WALL)[0].header.owner.unwrap();
    run(
        "archbuilder.room.place",
        json!({"points": [[3.0, 2.0]], "storey": storey.to_string()}),
    )
    .unwrap();
    let rooms = archbuilder_model::room::of_storey(&document.snapshot(), storey);
    let area = rooms[0].area().unwrap();
    assert!((area - 24.0).abs() < 0.3, "{area}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_terrain_is_made_from_a_linked_scan() {
    let dir = folder("cloud-terrain");
    // 40 x 30 m rising 5 % along x with a house on it.
    let mut points = Vec::new();
    for i in 0..80 {
        for j in 0..60 {
            let (x, y) = (f64::from(i) * 0.5, f64::from(j) * 0.5);
            let house = (10.0..20.0).contains(&x) && (10.0..18.0).contains(&y);
            points.push([x, y, if house { 7.0 } else { 0.05 * x }]);
        }
    }
    let path = write(&dir, "site.ply", &ply(&points, "binary_little_endian"));
    let (document, registry, session) = project(&dir);
    let run = |command: &str, params: Json| {
        Invoker::new(&registry)
            .invoke(&document, &session, Invocation::new(command, params))
            .map(|o| o.value)
    };
    assert_eq!(
        run("archbuilder.terrain.from_scan", json!({}))
            .unwrap_err()
            .code(),
        "ab.io.link_none"
    );
    run(
        "archbuilder.link.add",
        json!({"path": path, "position": [5, 0, 0]}),
    )
    .unwrap();
    let made = run("archbuilder.terrain.from_scan", json!({"spacing": 1.0})).unwrap();
    assert!(made["left_out"].as_u64().unwrap() > 50, "{made}");
    let s = document.snapshot();
    let terrain = spatial::objects(&s, archbuilder_model::types::TERRAIN);
    let terrain = archbuilder_model::topo::Terrain::from_values(&terrain[0].values).unwrap();
    assert!(terrain.points.len() > 900);
    for p in &terrain.points {
        assert!((p[2] - 0.05 * (p[0] - 5.0)).abs() < 0.03, "{p:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
