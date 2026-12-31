//! What an in-place editing session puts into the project: one element in one undo step, changed
//! again, copied, taken for a wall of a room or a mass, and made a family of its own.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_commands::in_place_session::begin;
use archbuilder_model::family::def::{Category, Definition, FormFrame, FormKind};
use archbuilder_model::family::eval::Outline;
use archbuilder_model::family::forming::{self, Dial, Drawing, Shape};
use archbuilder_model::family::loaded::{Component, families, place};
use archbuilder_model::mass::Mass;
use archbuilder_model::types::{COMPONENT, FAMILY, FLOOR, MASS, STOREY};
use archbuilder_model::{in_place, room, spatial};
use common::{Env, walls};
use serde_json::{Value, json};

fn rect(x: f64, y: f64, w: f64, h: f64) -> Outline {
    Outline {
        points: vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
        bulges: vec![0.0; 4],
        open: false,
    }
}

/// A definition of `category` with one block over `outline`.
fn block(category: Category, outline: Outline, height: f64) -> Definition {
    let mut def = archbuilder_model::family::fixtures::table();
    def.header.name = "Free".into();
    def.header.category = category;
    def.header.ifc_entity.clear();
    def.parameters.clear();
    def.planes.clear();
    def.profiles.clear();
    def.forms.clear();
    def.symbols.clear();
    def.tests.clear();
    def.types.truncate(1);
    def.types[0].values.clear();
    add(&mut def, outline, (0.0, height), FormKind::Solid);
    def
}

fn add(def: &mut Definition, outline: Outline, (start, end): (f64, f64), kind: FormKind) {
    let drawing = Drawing {
        frame: FormFrame::default(),
        loops: vec![outline],
    };
    let shape = Shape::Extrusion {
        start,
        end,
        taper: 1.0,
        twist: 0.0,
    };
    forming::add(def, &drawing, &shape, kind, "body").unwrap();
}

fn finish(env: &Env, def: &Definition, more: Value) -> arc_base::Result<Value> {
    let mut params = json!({"text": def.to_text().unwrap()});
    params
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    env.run("archbuilder.in_place.finish", params)
        .map(|o| o.value)
}

fn id(v: &Value) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn component(env: &Env, id: ObjectId) -> Component {
    Component::of(&spatial::get(&env.snapshot(), id).unwrap()).unwrap()
}

fn volume(env: &Env, id: ObjectId) -> f64 {
    let made = place(&env.snapshot(), &component(env, id)).unwrap();
    made.solids.iter().map(|s| s.solid.volume()).sum()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

fn undo(env: &Env) {
    env.document.undo().wait().unwrap();
}

#[test]
fn a_session_ends_as_one_element_in_one_step_and_is_changed_again() {
    let env = Env::new();
    let before = env.dump();
    let mut def = block(Category::Furniture, rect(4.0, 2.0, 2.0, 1.0), 0.5);
    add(
        &mut def,
        rect(4.5, 2.25, 0.5, 0.5),
        (-1.0, 1.0),
        FormKind::Void,
    );
    // A session without a body left, of a category that stands in a wall, or of no text.
    let mut none = def.clone();
    forming::remove(&mut none, &[def.forms[0].key.clone()]).unwrap();
    let mut door = def.clone();
    door.header.category = Category::Door;
    for bad in [&none, &door] {
        assert!(finish(&env, bad, json!({})).is_err());
    }
    assert_eq!(env.dump(), before);

    let made = finish(&env, &def, json!({})).unwrap();
    let element = id(&made["element"]);
    assert!(near(made["volume"].as_f64().unwrap(), 0.875));
    assert!(near(volume(&env, element), 0.875));
    // It is taken at the middle of its body, which stays where it was drawn.
    let c = component(&env, element);
    assert_eq!(c.origin, [5.0, 2.5]);
    let after = env.dump();
    undo(&env);
    assert_eq!(env.dump(), before);
    env.document.redo().wait().unwrap();
    assert_eq!(env.dump(), after);

    // A copy shares the shape: both change, or only one that gets a family of its own.
    env.run(
        "archbuilder.modify.copy",
        json!({"objects": [element.to_string()], "displacement": [5.0, 0.0]}),
    )
    .unwrap();
    let copy = spatial::objects(&env.snapshot(), COMPONENT)
        .iter()
        .map(|o| o.id)
        .find(|c| *c != element)
        .unwrap();
    assert_eq!(in_place::copies_of(&env.snapshot(), &c), 1);
    let mut again = begin(&env.snapshot(), &component(&env, element)).unwrap();
    let solid = again.forms[0].key.clone();
    forming::turn(&mut again, &solid, Dial::End, 1.0).unwrap();
    let before = env.dump();
    let on = json!({"element": element.to_string()});
    assert_eq!(finish(&env, &again, on.clone()).unwrap()["changed"], 2);
    assert!(near(volume(&env, element), 1.75) && near(volume(&env, copy), 1.75));
    undo(&env);
    assert_eq!(env.dump(), before);
    let alone = json!({"element": element.to_string(), "alone": true});
    assert_eq!(finish(&env, &again, alone).unwrap()["changed"], 1);
    assert!(near(volume(&env, element), 1.75) && near(volume(&env, copy), 0.875));
    assert_eq!(families(&env.snapshot()).len(), 2);
}

#[test]
fn an_element_becomes_a_family_that_is_placed_again() {
    let env = Env::new();
    let def = block(Category::Casework, rect(0.0, 0.0, 1.0, 1.0), 1.0);
    let element = id(&finish(&env, &def, json!({})).unwrap()["element"]);
    let own = |env: &Env| {
        let family = families(&env.snapshot()).remove(0);
        in_place::is_own(&family.definition().unwrap())
    };
    assert!(own(&env));
    let made = env
        .run(
            "archbuilder.in_place.extract",
            json!({"element": element.to_string(), "name": "Block"}),
        )
        .unwrap()
        .value;
    assert!(!own(&env));
    assert_eq!(families(&env.snapshot())[0].name, "Block");
    env.run(
        "archbuilder.component.place",
        json!({"type": made["type"], "point": [9.0, 9.0]}),
    )
    .unwrap();
    assert_eq!(spatial::objects(&env.snapshot(), COMPONENT).len(), 2);
    let again = env.run(
        "archbuilder.in_place.extract",
        json!({"element": element.to_string()}),
    );
    assert!(again.is_err());
}

#[test]
fn a_free_wall_closes_a_room() {
    let env = Env::new();
    for (a, b) in [
        ([0.0, 3.0], [0.0, 0.0]),
        ([0.0, 0.0], [4.0, 0.0]),
        ([4.0, 0.0], [4.0, 3.0]),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "thickness": 0.2}),
        )
        .unwrap();
    }
    let placed = |env: &Env| {
        env.run("archbuilder.room.place", json!({"points": [[2.0, 1.5]]}))
            .unwrap();
        let storey = spatial::objects(&env.snapshot(), STOREY)[0].id;
        room::of_storey(&env.snapshot(), storey).remove(0).area()
    };
    // Three walls close nothing.
    let open = env.run("archbuilder.room.place", json!({"points": [[2.0, 1.5]]}));
    assert!(open.is_err());
    // The fourth side leans: at breast height its inner face is at y = 2.9.
    let mut def = block(Category::Wall, rect(-0.2, 2.9, 4.4, 0.3), 3.0);
    let made = id(&finish(&env, &def, json!({})).unwrap()["element"]);
    let area = placed(&env).unwrap();
    assert!((area - 3.8 * 2.8).abs() < 1.0e-3, "{area}");
    // The same body as furniture bounds nothing.
    def = begin(&env.snapshot(), &component(&env, made)).unwrap();
    def.header.category = Category::Furniture;
    finish(&env, &def, json!({"element": made.to_string()})).unwrap();
    let storey = spatial::objects(&env.snapshot(), STOREY)[0].id;
    assert_eq!(
        room::of_storey(&env.snapshot(), storey).remove(0).area(),
        None
    );
}

/// The document as a file gives it back.
fn reopened(env: &Env) -> Vec<String> {
    use arc_doc::package::{LockOwner, Metadata, Mode, Package};
    let file = std::env::temp_dir().join(format!("in-place-{}.archb", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let owner = LockOwner {
        user: "test".into(),
        host: "test".into(),
        application: "in-place tests".into(),
        time_unix_ms: 0,
    };
    let mut package = Package::create(&file, &Metadata::default(), &owner).unwrap();
    package
        .save_document(&env.document, &[], None, &mut |_| Ok(()))
        .unwrap();
    drop(package);
    let read = Package::open(&file, Mode::ReadOnly, &arc_base::Limits::DEFAULT)
        .unwrap()
        .open_document(
            std::sync::Arc::new(archbuilder_commands::types().unwrap()),
            std::sync::Arc::new(arc_doc::graph::Evaluators::new()),
            &arc_doc::LoadOptions::default(),
            arc_doc::DocumentConfig::default(),
        )
        .unwrap();
    let _ = std::fs::remove_file(&file);
    let mut out: Vec<String> = read
        .snapshot()
        .iter()
        .map(|(_, o)| format!("{} {:?} {:?}", o.id, o.header.owner, o.values))
        .collect();
    out.sort();
    out
}

#[test]
fn a_file_gives_every_kind_of_form_back() {
    let env = Env::new();
    let mut def = block(Category::Roof, rect(0.0, 0.0, 6.0, 4.0), 1.0);
    let frame = forming::rotation([1.0, 0.0, 0.0], [1.0, 2.0, 0.5], 0.7);
    let path = Outline {
        points: vec![[0.0, 0.0], [3.0, 0.0], [5.0, 2.0]],
        bulges: vec![0.0, 0.2, 0.0],
        open: true,
    };
    let shapes = [
        (
            rect(0.0, 0.0, 1.0, 1.0),
            Shape::Blend {
                top: rect(0.2, 0.2, 0.5, 0.5),
                start: 0.5,
                end: 2.0,
                twist: 0.4,
            },
        ),
        (
            rect(1.0, 0.0, 1.0, 1.0),
            Shape::Revolve {
                axis: [[0.0, 0.0], [0.0, 1.0]],
                from: 0.2,
                angle: 2.0,
            },
        ),
        (
            path,
            Shape::Sweep {
                section: vec![rect(-0.1, 0.0, 0.2, 0.2), rect(-0.05, 0.05, 0.1, 0.1)],
                end: None,
                rise: 1.0,
            },
        ),
    ];
    for (outline, shape) in shapes {
        let drawing = Drawing {
            frame,
            loops: vec![outline],
        };
        forming::add(&mut def, &drawing, &shape, FormKind::Solid, "body").unwrap();
    }
    let keys: Vec<String> = def.forms.iter().map(|f| f.key.clone()).collect();
    forming::join(&mut def, &keys[1..3], true).unwrap();
    finish(&env, &def, json!({})).unwrap();
    def.header.category = Category::Mass;
    finish(&env, &def, json!({})).unwrap();
    assert_eq!(reopened(&env).join("\n"), env.dump());
}

#[test]
fn a_mass_modeled_in_place_moves_and_is_built_on() {
    let env = Env::new();
    // A block of 10 x 8 m with a courtyard, 3 m high.
    let mut def = block(Category::Mass, rect(0.0, 0.0, 10.0, 8.0), 3.0);
    add(
        &mut def,
        rect(4.0, 3.0, 2.0, 2.0),
        (-1.0, 9.0),
        FormKind::Void,
    );
    let made = finish(&env, &def, json!({})).unwrap();
    assert!(made.get("family").is_none());
    assert_eq!(spatial::objects(&env.snapshot(), FAMILY).len(), 0);
    let mass = id(&made["element"]);
    let read = |env: &Env| {
        let object = spatial::get(&env.snapshot(), mass).unwrap();
        let volume = archbuilder_model::mass::volume(&env.snapshot(), &object).unwrap();
        (Mass::from_values(&object.values).unwrap(), volume)
    };
    assert!((read(&env).1 - 76.0 * 3.0).abs() < 1.0e-6);
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [mass.to_string()], "displacement": [5.0, 1.0]}),
    )
    .unwrap();
    let (moved, volume) = read(&env);
    assert!((volume - 228.0).abs() < 1.0e-6);
    assert!(moved.section(1.0).unwrap().iter().all(|p| p[0] > 4.999));
    env.run(
        "archbuilder.mass.build",
        json!({"mass": mass.to_string(), "parts": ["walls", "floors"]}),
    )
    .unwrap();
    assert_eq!(walls(&env).len(), 8);
    let floors = spatial::objects(&env.snapshot(), FLOOR);
    assert_eq!(floors.len(), 1);
    // Changed again it keeps its place.
    let mut again = Definition::from_text(&read(&env).0.body.unwrap()).unwrap();
    let solid = again.forms[0].key.clone();
    forming::turn(&mut again, &solid, Dial::End, 6.0).unwrap();
    finish(&env, &again, json!({"element": mass.to_string()})).unwrap();
    assert!((read(&env).1 - 456.0).abs() < 1.0e-6);
    assert_eq!(spatial::objects(&env.snapshot(), MASS).len(), 1);
    // It does not become another kind of record.
    again.header.category = Category::Furniture;
    assert!(finish(&env, &again, json!({"element": mass.to_string()})).is_err());
}

#[test]
fn a_ring_of_wall_bounds_its_room_by_the_inside() {
    let env = Env::new();
    let mut def = block(Category::Wall, rect(0.0, 0.0, 4.0, 3.0), 3.0);
    add(
        &mut def,
        rect(0.2, 0.2, 3.6, 2.6),
        (-1.0, 9.0),
        FormKind::Void,
    );
    finish(&env, &def, json!({})).unwrap();
    env.run("archbuilder.room.place", json!({"points": [[2.0, 1.5]]}))
        .unwrap();
    let storey = spatial::objects(&env.snapshot(), STOREY)[0].id;
    let area = room::of_storey(&env.snapshot(), storey).remove(0).area();
    assert!((area.unwrap() - 3.6 * 2.6).abs() < 1.0e-3, "{area:?}");
}

#[test]
fn a_side_of_a_mass_modeled_in_place_is_built_from_its_slice() {
    let env = Env::new();
    // A low box with a diamond on top: the outline around both has more corners than the slice.
    let mut def = block(Category::Mass, rect(0.0, 0.0, 10.0, 8.0), 3.0);
    let diamond = Outline {
        points: vec![[5.0, -2.0], [12.0, 4.0], [5.0, 10.0], [-2.0, 4.0]],
        bulges: vec![0.0; 4],
        open: false,
    };
    add(&mut def, diamond, (3.0, 6.0), FormKind::Solid);
    let mass = id(&finish(&env, &def, json!({})).unwrap()["element"]);
    for at in [
        [5.0, -2.0],
        [12.0, 4.0],
        [5.0, 10.0],
        [-2.0, 4.0],
        [5.0, 0.0],
    ] {
        // Refused or built, and no panic.
        let _ = env.run(
            "archbuilder.mass.wall",
            json!({"at": at, "mass": mass.to_string()}),
        );
    }
}
