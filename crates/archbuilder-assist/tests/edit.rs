//! The tools that change a standing building, on a drawn building and on a generated house and
//! apartment block: what they build, that the model stays valid, that applying is one undo step,
//! and what they refuse.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::sentence::brief_from_text;
use archbuilder_assist::agent::{
    Agent, ApplyOptions, Budget, Conversation, Outcome, Proposal, Reach, Task, apply, run_tools,
};
use archbuilder_assist::provider::{Replay, Reply};
use archbuilder_model::insert::Insert;
use archbuilder_model::wall::Wall;
use archbuilder_model::{annotation, room, spatial, types};
use serde_json::{Value, json};

struct Model {
    document: Document,
    session: Session,
    registry: Registry,
}

fn content(snapshot: &Snapshot) -> Vec<(ObjectId, String)> {
    let mut all: Vec<_> = snapshot
        .iter()
        .map(|(_, o)| (o.id, format!("{:?} {:?}", o.header.owner, o.values)))
        .collect();
    all.sort();
    all
}

impl Model {
    fn of(snapshot: Snapshot) -> Self {
        let document = Document::open(
            snapshot,
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        archbuilder_commands::install(&document);
        Self {
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        }
    }

    fn empty() -> Self {
        Self::of(Snapshot::empty(Arc::new(
            archbuilder_commands::types().unwrap(),
        )))
    }

    /// An L-shaped house drawn by hand: its inner walls stand on no grid.
    fn drawn() -> Self {
        static DRAWN: OnceLock<Snapshot> = OnceLock::new();
        Self::of(DRAWN.get_or_init(|| draw(0.0)).clone())
    }

    fn generated(text: &str) -> Snapshot {
        let model = Self::empty();
        model.run("archbuilder.project.new", json!({}));
        let made = from_brief(
            &model.registry,
            &model.document.snapshot(),
            &brief_from_text(text, if text.is_ascii() { "en" } else { "tr" }),
            if text.is_ascii() { "en" } else { "tr" },
            5,
            &Cancel::new(),
            None,
        )
        .unwrap();
        made.preview.unwrap()
    }

    fn house() -> Self {
        static HOUSE: OnceLock<Snapshot> = OnceLock::new();
        Self::of(
            HOUSE
                .get_or_init(|| Self::generated("A two storey house with 3 bedrooms"))
                .clone(),
        )
    }

    fn apartments() -> Self {
        static BLOCK: OnceLock<Snapshot> = OnceLock::new();
        Self::of(
            BLOCK
                .get_or_init(|| Self::generated("A 2 storey apartment building with 4 units"))
                .clone(),
        )
    }

    fn run(&self, command: &str, params: Value) -> Value {
        let invocation = Invocation {
            seed: 7,
            ..Invocation::new(command, params.clone())
        };
        match Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation) {
            Ok(outcome) => outcome.value,
            Err(error) => panic!("{command} {params}: {error:?}"),
        }
    }

    fn ask(&self, calls: &[(&str, Value)]) -> (Vec<Result<Value, String>>, Outcome) {
        self.ask_about("", calls)
    }

    fn ask_about(
        &self,
        text: &str,
        calls: &[(&str, Value)],
    ) -> (Vec<Result<Value, String>>, Outcome) {
        let snapshot = self.document.snapshot();
        let task = Task {
            text,
            snapshot: &snapshot,
            selection: &[],
            reach: Reach::default(),
            language: "en",
            seed: 3,
            earlier: None,
        };
        let calls: Vec<(String, Value)> = calls
            .iter()
            .map(|(name, input)| ((*name).to_owned(), input.clone()))
            .collect();
        run_tools(&self.registry, &task, &calls, &Cancel::new()).unwrap()
    }

    /// Runs one tool, applies it, and checks what holds for every edit: no new errors, the
    /// document is the preview, and one undo step takes it back.
    fn edit(&self, tool: &str, input: Value) -> Value {
        let before = content(&self.document.snapshot());
        let (answers, outcome) = self.ask(&[(tool, input.clone())]);
        let answer = match &answers[0] {
            Ok(answer) => answer.clone(),
            Err(reason) => panic!("{tool} {input}: {reason}"),
        };
        assert_eq!(outcome.findings.unwrap()["new_errors"], 0, "{answer:#}");
        apply(
            &self.registry,
            &self.document,
            &self.session,
            outcome.proposal.as_ref().unwrap(),
            &ApplyOptions {
                group: "assist",
                only: None,
                review_set: None,
                cancel: Cancel::new(),
            },
        )
        .unwrap();
        let after = content(&self.document.snapshot());
        assert_eq!(after, content(outcome.preview.as_ref().unwrap()));
        assert!(self.document.undo().wait().unwrap().value);
        assert_eq!(content(&self.document.snapshot()), before);
        assert!(self.document.redo().wait().unwrap().value);
        assert_eq!(content(&self.document.snapshot()), after);
        answer
    }

    fn refused(&self, tool: &str, input: Value) -> String {
        let (answers, outcome) = self.ask(&[(tool, input)]);
        assert!(outcome.proposal.is_none(), "a refused edit leaves nothing");
        answers[0].clone().unwrap_err()
    }

    /// The area of the first room with that name or number.
    fn area(&self, wanted: &str) -> f64 {
        let snapshot = self.document.snapshot();
        spatial::objects(&snapshot, types::STOREY)
            .iter()
            .flat_map(|s| room::of_storey(&snapshot, s.id))
            .find(|r| r.room.name == wanted || r.room.number.as_deref() == Some(wanted))
            .unwrap_or_else(|| panic!("no room {wanted}"))
            .area()
            .unwrap_or(0.0)
    }

    fn count(&self, key: &str) -> usize {
        spatial::objects(&self.document.snapshot(), key).len()
    }
}

/// The names of the storeys from the lowest up.
fn storeys(m: &Model) -> Vec<String> {
    let snapshot = m.document.snapshot();
    let mut all: Vec<(f64, String)> = spatial::objects(&snapshot, types::STOREY)
        .iter()
        .map(|s| {
            let name = types::text(&s.values, 0).unwrap_or_default().to_owned();
            (spatial::storey_elevation(&snapshot, s), name)
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, name)| name).collect()
}

/// A drawn house of one storey, turned by some degrees.
fn draw(turn: f64) -> Snapshot {
    let (s, c) = turn.to_radians().sin_cos();
    let at = |[x, y]: [f64; 2]| [x * c - y * s, x * s + y * c];
    let m = Model::empty();
    m.run("archbuilder.project.new", json!({}));
    let wall = |start: [f64; 2], end: [f64; 2], thickness: f64| {
        let params = json!({
            "start": at(start), "end": at(end), "thickness": thickness, "height": 3.0,
        });
        m.run("archbuilder.wall.create", params)["wall"].clone()
    };
    let corners = [
        [0.0, 0.0],
        [12.0, 0.0],
        [12.0, 5.0],
        [7.0, 5.0],
        [7.0, 9.0],
        [0.0, 9.0],
    ];
    let outer: Vec<Value> = (0..6)
        .map(|i| wall(corners[i], corners[(i + 1) % 6], 0.3))
        .collect();
    let spine = wall([4.3, 0.0], [4.3, 9.0], 0.15);
    let bath = wall([4.3, 5.0], [7.0, 5.0], 0.15);
    wall([0.0, 3.6], [4.3, 3.6], 0.15);
    let bed = wall([8.5, 0.0], [8.5, 5.0], 0.15);
    for (kind, wall, distance, width) in [
        ("door", &outer[0], 5.5, 0.9),
        ("window", &outer[0], 2.0, 1.2),
        ("window", &outer[1], 2.5, 1.2),
        ("window", &outer[4], 2.0, 1.2),
        ("door", &spine, 2.0, 0.9),
        ("door", &spine, 4.4, 0.8),
        ("door", &bath, 1.2, 0.8),
        ("door", &bed, 2.0, 0.9),
    ] {
        m.run(
            &format!("archbuilder.{kind}.place"),
            json!({ "wall": wall, "distance": distance, "width": width }),
        );
    }
    for (name, point) in [
        ("Living room", [2.0, 1.5]),
        ("Kitchen", [2.0, 6.0]),
        ("Hall", [6.0, 2.0]),
        ("Bedroom", [10.0, 2.0]),
        ("Bathroom", [5.5, 7.0]),
    ] {
        m.run(
            "archbuilder.room.place",
            json!({ "points": [at(point)], "name": name }),
        );
    }
    let corners = corners.map(at);
    m.run("archbuilder.floor.create", json!({ "walls": outer }));
    m.run(
        "archbuilder.roof.create",
        json!({ "points": corners, "slope": "30 deg", "overhang": 0.4, "base_offset": 3.0 }),
    );
    m.document.snapshot()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.05, "{a} is not {b}");
}

#[test]
fn a_storey_reads_as_rooms_neighbours_and_sides() {
    let m = Model::drawn();
    let (answers, outcome) = m.ask(&[("storey_plan", json!({}))]);
    assert!(outcome.proposal.is_none());
    let plan = answers[0].as_ref().unwrap();
    let hall = plan["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["room"] == "Hall 103")
        .unwrap();
    assert!(hall["west"].as_str().unwrap().contains("Kitchen"), "{hall}");
    assert!(hall["east"].as_str().unwrap().contains("Bedroom 104"));
    assert!(hall["south"].as_str().unwrap().contains("outside"));
    // An apartment storey says what it left out and stays readable.
    let block = Model::apartments();
    let (answers, _) = block.ask(&[("storey_plan", json!({ "storey": "Floor 1" }))]);
    let plan = answers[0].as_ref().unwrap();
    assert!(
        plan.to_string().len() < 16_000,
        "{}",
        plan.to_string().len()
    );
    assert!(plan["rooms"].as_array().unwrap().len() > 8);
}

#[test]
fn a_room_gets_the_asked_size_and_its_neighbours_the_rest() {
    let m = Model::drawn();
    let (kitchen, hall) = (m.area("Kitchen"), m.area("Hall"));
    let answer = m.edit("resize_room", json!({ "room": "Kitchen", "add_area": -3 }));
    near(m.area("Kitchen"), kitchen - 3.0);
    assert!(m.area("Hall") >= hall, "{answer:#}");
    m.edit("resize_room", json!({ "room": "Bathroom", "width": 2.0 }));
    near(m.area("Bathroom"), 2.0 * 3.775);
    m.edit(
        "resize_room",
        json!({ "room": "Bedroom", "side": "west", "distance": 0.5 }),
    );

    let m = Model::house();
    let living = m.area("Living room");
    m.edit(
        "resize_room",
        json!({ "room": "Living room", "add_area": -2 }),
    );
    near(m.area("Living room"), living - 2.0);
}

#[test]
fn rooms_are_split_merged_changed_and_joined() {
    let m = Model::drawn();
    let (hall, doors) = (m.area("Hall"), m.count(types::DOOR));
    m.edit(
        "split_room",
        json!({ "room": "Kitchen", "side": "west", "area": 6, "use": "storage", "name": "Pantry" }),
    );
    near(m.area("Pantry"), 6.0);
    // The new room has no other way in, so it gets a door.
    assert_eq!(m.count(types::DOOR), doors + 1);
    let (living, kitchen) = (m.area("Living room"), m.area("Kitchen"));
    m.edit(
        "merge_rooms",
        json!({ "room": "Living room", "with": "Kitchen" }),
    );
    assert!(m.area("Living room") > living + kitchen);
    m.edit("change_room", json!({ "room": "Bedroom", "use": "office" }));
    near(m.area("Office"), m.area("104"));
    m.edit(
        "connect_rooms",
        json!({ "room": "Office", "with": "outside", "kind": "sliding_door" }),
    );
    near(m.area("Hall"), hall);
}

#[test]
fn a_new_room_has_a_door_from_inside_and_a_small_neighbour_is_told() {
    let m = Model::house();
    let answer = m.edit(
        "split_room",
        json!({ "room": "Living room", "side": "north", "size": 3.5, "use": "office" }),
    );
    // The door to the terrace is no way into the house.
    let done = answer["done"].as_str().unwrap();
    assert!(done.contains("with a door"), "{done}");
    // Only a recess leaves the study a place for its door, and it gets too small.
    let answer = m.edit("resize_room", json!({ "room": "Kitchen", "add_area": 3 }));
    let small = answer["below_the_usual_minimum"].to_string();
    assert!(small.contains("Study"), "{answer:#}");
    // A whole wall moves where one can.
    let answer = m.edit("resize_room", json!({ "room": "Bedroom 3", "add_area": 1 }));
    let done = answer["done"].as_str().unwrap();
    assert!(!done.contains(" m of the "), "{done}");

    let m = Model::drawn();
    let doors = json!({ "action": "remove", "kind": "door", "rooms": ["Bedroom"] });
    let answer = m.edit("edit_openings", doors);
    assert_eq!(answer["rooms_without_a_door_now"], json!(["Bedroom 104"]));
}

#[test]
fn a_new_storey_counts_on_in_the_words_of_the_others() {
    let m = Model::of(Model::generated("İki katlı, 3 yatak odalı ev"));
    assert_eq!(storeys(&m)[..2], ["Zemin kat", "1. kat"]);
    m.edit("add_storey", json!({ "copy_of": "1. kat" }));
    assert_eq!(storeys(&m), ["Zemin kat", "1. kat", "2. kat", "Çatı"]);
}

#[test]
fn what_edits_make_is_in_the_floor_plan_and_furniture_not_in_the_structural_plan() {
    let m = Model::house();
    let old = m.document.snapshot();
    let of = |view: &arc_doc::Object, discipline: &str| {
        archbuilder_model::view_settings::of_view(&old, view.id, "discipline").as_deref()
            == Some(discipline)
    };
    m.edit("edit_stairs", json!({ "action": "move" }));
    m.edit("furnish_rooms", json!({ "rooms": ["Living room"] }));
    m.edit(
        "edit_openings",
        json!({ "action": "add", "kind": "window", "rooms": ["Living room"] }),
    );
    m.edit(
        "edit_openings",
        json!({ "action": "add", "kind": "door", "rooms": ["Living room"] }),
    );
    m.edit("split_room", json!({ "room": "Living room" }));
    let now = m.document.snapshot();
    let views = spatial::objects(&now, types::PLAN_VIEW);
    let drawn = |view: &Arc<arc_doc::Object>| {
        archbuilder_model::plan::build(&now, view, &Default::default(), &Cancel::new()).unwrap()
    };
    let storey_of = |object: &arc_doc::Object| {
        let mut owner = object.header.owner;
        while let Some(o) = owner.and_then(|id| spatial::get(&now, id)) {
            if spatial::type_of(&now, o.id).as_deref() == Some(types::STOREY) {
                return Some(o.id);
            }
            owner = o.header.owner;
        }
        None
    };
    let services: Vec<ObjectId> = ["Ground floor", "Floor 1"]
        .iter()
        .flat_map(|s| devices(&m, s))
        .map(|d| d.0)
        .collect();
    let device = |id: ObjectId| services.contains(&id);
    let whole = |v: &&Arc<arc_doc::Object>| {
        of(v, "architecture") && archbuilder_model::crop::parent(&now, v).is_none()
    };
    for view in views.iter().filter(whole) {
        let built = drawn(view);
        let tagged: Vec<ObjectId> = annotation::of_view(&now, view.id)
            .iter()
            .filter(|e| e.annotation.kind == annotation::Kind::Tag)
            .filter_map(|e| e.annotation.anchors[0].object)
            .collect();
        for key in [
            types::COMPONENT,
            types::WALL,
            types::DOOR,
            types::WINDOW,
            types::STAIR,
            types::ROOM,
        ] {
            let made: Vec<_> = spatial::objects(&now, key)
                .into_iter()
                .filter(|o| storey_of(o) == view.header.owner)
                .filter(|o| key == types::STAIR || spatial::get(&old, o.id).is_none())
                .collect();
            // Sockets, switches and lights are on the plans of the services.
            let made: Vec<_> = made.into_iter().filter(|o| !device(o.id)).collect();
            let ground = types::text(&view.values, 0) == Some("Ground floor");
            assert!(!ground || !made.is_empty(), "{key}");
            for new in made {
                assert!(!built.primitives_of(new.id).is_empty(), "{key}");
                if matches!(key, types::DOOR | types::WINDOW) {
                    assert!(tagged.contains(&new.id), "{key}");
                    let mark = types::text(&new.values, 0).unwrap();
                    assert!(mark.starts_with(['D', 'W']) && mark.len() == 4, "{mark}");
                }
            }
        }
    }
    let structural = views.iter().find(|v| of(v, "structure")).unwrap();
    let built = drawn(structural);
    let furniture = spatial::children(&now, types::COMPONENT, structural.header.owner.unwrap());
    assert!(
        furniture
            .iter()
            .all(|c| built.primitives_of(c.id).is_empty())
    );
}

/// The rooms of a storey by department: the name and the use of each.
fn dwellings_of(m: &Model, storey: &str) -> std::collections::BTreeMap<String, Vec<String>> {
    let snapshot = m.document.snapshot();
    let id = spatial::objects(&snapshot, types::STOREY)
        .into_iter()
        .find(|s| types::text(&s.values, 0) == Some(storey))
        .unwrap()
        .id;
    let mut out = std::collections::BTreeMap::<String, Vec<String>>::new();
    for entry in room::of_storey(&snapshot, id) {
        assert!(entry.area().is_some_and(|a| a > 0.5), "{}", entry.room.name);
        out.entry(entry.room.department.clone().unwrap_or_default())
            .or_default()
            .push(entry.room.name.clone());
    }
    out
}

#[test]
fn dwellings_of_the_ground_storey_become_shops() {
    for text in [
        "A 2 storey apartment building with 4 units",
        "A 4 storey apartment building with 8 units",
    ] {
        let m = Model::of(Model::generated(text));
        let walls = m.count(types::WALL);
        let before = dwellings_of(&m, "Ground floor");
        let answer = m.edit("convert_to_shops", json!({ "storey": "Ground floor" }));
        let after = dwellings_of(&m, "Ground floor");
        let made = answer["done"].as_array().unwrap().len();
        assert_eq!(
            made,
            before.keys().filter(|k| !k.is_empty()).count(),
            "{answer:#}"
        );
        for n in 1..=made {
            let shop = format!("Shop {n}");
            let mut rooms = after[&shop].clone();
            rooms.sort();
            assert_eq!(rooms, [shop.as_str(), "WC"], "{text}: {answer:#}");
        }
        assert_eq!(after[""], before[""], "the hall and the stair stay");
        assert!(answer["new_warnings"].is_null(), "{answer:#}");
        for key in [
            "rooms_without_a_door_now",
            "shops_without_an_entrance_from_outside_now",
        ] {
            assert!(answer[key].is_null(), "{answer:#}");
        }
        // A shop that is not on the street is named.
        let done: Vec<&str> = (answer["done"].as_array().unwrap().iter())
            .filter_map(|d| d.as_str())
            .collect();
        let also = answer["also"].to_string();
        let street = also
            .split("street side, ")
            .nth(1)
            .map(|t| t.split('"').next());
        for (n, text) in done.iter().enumerate() {
            let off = also.contains(&format!("Shop {} ", n + 1)) && also.contains("street side");
            let there =
                street.is_none_or(|s| text.contains(&format!("on the {} side", s.unwrap())));
            assert!(off != there, "{answer:#}");
        }
        assert!(m.count(types::WALL) < walls);
        assert!(m.count(types::DOOR) >= 2 * made);
    }
}

#[test]
fn one_dwelling_becomes_a_shop_and_the_others_stay() {
    let m = Model::apartments();
    let before = dwellings_of(&m, "Ground floor");
    let name = before.keys().find(|k| k.ends_with('1')).unwrap().clone();
    m.edit(
        "convert_to_shops",
        json!({ "dwellings": ["1"], "storey": "Ground floor" }),
    );
    let after = dwellings_of(&m, "Ground floor");
    assert!(after.contains_key("Shop 1") && !after.contains_key(&name));
    assert_eq!(after.len(), before.len());

    let above = m.refused("convert_to_shops", json!({ "storey": "Floor 1" }));
    assert!(
        above.contains("only a dwelling on the ground storey"),
        "{above}"
    );
    let none = m.refused("convert_to_shops", json!({ "dwellings": ["99"] }));
    assert!(none.contains("no dwelling 99"), "{none}");
}

#[test]
fn what_cannot_be_done_is_refused_with_the_reason() {
    let m = Model::drawn();
    for (tool, input, reason) in [
        (
            "resize_room",
            json!({ "room": "Kitchen", "area": 12, "width": 3 }),
            "give one of",
        ),
        (
            "resize_room",
            json!({ "room": "Sauna", "area": 3 }),
            "there is no room Sauna",
        ),
        (
            "resize_room",
            json!({ "room": "Kitchen", "side": "west", "distance": 1 }),
            "facade",
        ),
        (
            "resize_room",
            json!({ "room": "Kitchen", "area": 60 }),
            "cannot get",
        ),
        (
            "split_room",
            json!({ "room": "Bathroom", "size": 3.7, "side": "north" }),
            "narrower",
        ),
        (
            "merge_rooms",
            json!({ "room": "Living room", "with": "Bedroom" }),
            "wall",
        ),
        (
            "connect_rooms",
            json!({ "room": "Kitchen", "with": "Bedroom" }),
            "no wall in common",
        ),
    ] {
        let said = m.refused(tool, input.clone());
        assert!(said.contains(reason), "{tool} {input}: {said}");
    }
}

#[test]
fn rooms_are_furnished_and_cleared() {
    let m = Model::drawn();
    m.edit("furnish_rooms", json!({ "rooms": ["Bedroom", "Kitchen"] }));
    let pieces = m.count(types::COMPONENT);
    assert!(pieces > 3);
    m.edit(
        "furnish_rooms",
        json!({ "rooms": ["Bedroom"], "clear": true }),
    );
    assert!(m.count(types::COMPONENT) < pieces);
}

#[test]
fn one_piece_of_furniture_is_put_moved_and_taken_away() {
    let m = Model::drawn();
    let ask =
        |action: &str, piece: &str| json!({ "action": action, "piece": piece, "room": "Bedroom" });
    let furniture = |answer: &serde_json::Value| answer["furniture"].to_string();
    let answer = m.edit("edit_furniture", ask("add", "wardrobe"));
    assert!(furniture(&answer).contains("placed Wardrobe"), "{answer}");
    let one = m.count(types::COMPONENT);
    m.edit("edit_furniture", ask("add", "table"));
    assert_eq!(m.count(types::COMPONENT), one + 1);
    // The wall it stands at now differs from the best one on at least one of these.
    for side in ["north", "south"] {
        let mut input = ask("move", "wardrobe");
        input["side"] = json!(side);
        m.edit("edit_furniture", input);
        assert_eq!(m.count(types::COMPONENT), one + 1);
    }
    let answer = m.edit("edit_furniture", ask("remove", "Wardrobe"));
    assert!(
        furniture(&answer).contains("taken away Wardrobe"),
        "{answer}"
    );
    let said = m.refused("edit_furniture", ask("remove", "wardrobe"));
    assert!(said.contains("has no Wardrobe"), "{said}");
    let said = m.refused("edit_furniture", ask("add", "piano"));
    assert!(said.contains("bookshelf"), "{said}");
    let (answers, _) = m.ask(&vec![("edit_furniture", ask("add", "bed_double")); 12]);
    let said = answers.last().unwrap().clone().unwrap_err();
    assert!(said.contains("finds no place"), "{said}");
}

#[test]
fn walls_move_with_what_is_joined_to_them() {
    let m = Model::drawn();
    let (hall, bedroom) = (m.area("Hall"), m.area("Bedroom"));
    m.edit(
        "move_wall",
        json!({ "wall": "Wall 10", "distance": 0.5, "toward": "Hall" }),
    );
    near(m.area("Hall") + m.area("Bedroom"), hall + bedroom);
    assert!(m.area("Bedroom") > bedroom + 2.0);
    let kitchen = m.area("Kitchen");
    m.edit(
        "move_wall",
        json!({ "between": ["Kitchen", "Living room"], "distance": 0.3, "toward": "north" }),
    );
    near(m.area("Kitchen"), kitchen - 0.3 * 4.075);
    m.edit(
        "change_walls",
        json!({ "which": "interior", "type": "Generic 300" }),
    );
    assert!(m.area("Hall") < hall);
    let said = m.refused(
        "change_walls",
        json!({ "walls": ["Wall 2"], "delete": true }),
    );
    assert!(said.contains("Bedroom 104"), "{said}");
    let said = m.refused(
        "move_wall",
        json!({ "wall": "Wall 1", "distance": 1, "toward": "north" }),
    );
    assert!(said.contains("extend_building"), "{said}");
}

#[test]
fn a_deleted_window_takes_its_tag_and_its_place_in_a_chain_along() {
    let m = Model::drawn();
    let find = |key: &str, name: &str| {
        let snapshot = m.document.snapshot();
        let object = spatial::objects(&snapshot, key)
            .into_iter()
            .find(|o| types::text(&o.values, 0) == Some(name))
            .unwrap();
        object.id.to_string()
    };
    let (window, door) = (find(types::WINDOW, "Window 1"), find(types::DOOR, "Door 1"));
    let wall = find(types::WALL, "Wall 1");
    m.run(
        "archbuilder.annotation.wall_dimension",
        json!({ "wall": wall, "walls": false }),
    );
    m.run("archbuilder.annotation.tag", json!({ "element": window }));
    m.run("archbuilder.annotation.tag", json!({ "element": door }));
    m.edit(
        "run_command",
        json!({ "command": "archbuilder.object.delete", "selection": [window] }),
    );
    let snapshot = m.document.snapshot();
    assert!(annotation::orphans(&snapshot).is_empty());
    let mut anchors: Vec<usize> = spatial::objects(&snapshot, types::ANNOTATION)
        .iter()
        .map(|o| {
            annotation::Annotation::from_values(&o.values)
                .unwrap()
                .anchors
                .len()
        })
        .collect();
    anchors.sort_unstable();
    // The tag of the door, and the chain from one end over the door to the other.
    assert_eq!(anchors, [1, 3]);
    // What one tool did is taken back as one.
    let delete = json!({ "command": "archbuilder.object.delete", "selection": [door] });
    let (answers, outcome) = m.ask(&[("run_command", delete), ("take_back", json!({}))]);
    assert!(
        answers[1].is_ok() && outcome.proposal.is_none(),
        "{answers:?}"
    );
}

fn elevations(m: &Model) -> Vec<(String, f64)> {
    let snapshot = m.document.snapshot();
    let mut out: Vec<(String, f64)> = spatial::objects(&snapshot, types::STOREY)
        .iter()
        .map(|s| {
            let name = types::text(&s.values, 0).unwrap().to_owned();
            (name, spatial::storey_elevation(&snapshot, s))
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

#[test]
fn openings_change_where_they_fit() {
    let m = Model::house();
    let widths = |m: &Model| -> Vec<f64> {
        let snapshot = m.document.snapshot();
        spatial::objects(&snapshot, types::WINDOW)
            .iter()
            .map(|o| Insert::of(&snapshot, o).unwrap().width)
            .collect()
    };
    let before = widths(&m);
    let answer = m.edit(
        "edit_openings",
        json!({ "action": "change", "side": "south", "width": 1.8 }),
    );
    let changed = answer["openings"].as_array().unwrap().len();
    let wide = |list: &[f64]| list.iter().filter(|w| (**w - 1.8).abs() < 1e-6).count();
    assert_eq!(wide(&widths(&m)), wide(&before) + changed);
    // Not every room has a wall for a wider one, and the answer says so.
    let answer = m.edit(
        "edit_openings",
        json!({ "action": "change", "side": "south", "width": 2.6 }),
    );
    assert!(
        answer["left_out"][0].as_str().unwrap().contains("room for"),
        "{answer:#}"
    );

    let m = Model::drawn();
    m.edit(
        "edit_openings",
        json!({ "action": "add", "rooms": ["Bathroom"], "side": "east", "count": 2 }),
    );
    assert_eq!(m.count(types::WINDOW), 5);
    m.edit(
        "edit_openings",
        json!({ "action": "change", "storey": "Ground Floor", "sill": 1.0, "operation": "fixed" }),
    );
    let answer = m.edit(
        "edit_openings",
        json!({ "action": "remove", "kind": "door", "rooms": ["Bedroom"] }),
    );
    assert_eq!(answer["rooms_without_a_door_now"], json!(["Bedroom 104"]));
    for (input, reason) in [
        (json!({ "action": "change", "width": 1 }), "say which"),
        (
            json!({ "action": "change", "side": "west", "width": 1 }),
            "there is no window",
        ),
        (
            json!({ "action": "change", "openings": ["Window 1"], "height": 2.9 }),
            "3 m high",
        ),
        (
            json!({ "action": "add", "rooms": ["Hall"], "side": "east" }),
            "no outer wall",
        ),
    ] {
        let said = m.refused("edit_openings", input.clone());
        assert!(said.contains(reason), "{input}: {said}");
    }
}

#[test]
fn a_sill_stays_as_asked_when_the_type_changes_with_it() {
    let m = Model::house();
    let sills = |m: &Model| -> BTreeMap<ObjectId, (f64, f64)> {
        let snapshot = m.document.snapshot();
        spatial::objects(&snapshot, types::WINDOW)
            .iter()
            .map(|o| (o.id, Insert::of(&snapshot, o).unwrap()))
            .map(|(id, i)| (id, (i.sill, i.height)))
            .collect()
    };
    let answer = m.edit(
        "edit_openings",
        json!({ "action": "change", "side": "south", "sill": 0.3, "height": 2.1 }),
    );
    let now = sills(&m);
    let listed = answer["openings"].as_array().unwrap();
    assert!(!listed.is_empty());
    for one in listed {
        let id: ObjectId = one["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(now[&id], (0.3, 2.1), "{one}");
        near(one["sill"].as_f64().unwrap(), 0.3);
    }
    // Another width alone leaves every sill where it is.
    m.edit(
        "edit_openings",
        json!({ "action": "change", "side": "south", "width": 0.8 }),
    );
    assert_eq!(sills(&m), now);
}

#[test]
fn a_storey_is_copied_on_top_raised_and_removed() {
    let m = Model::apartments();
    let (rooms, stairs) = (m.count(types::ROOM), m.count(types::STAIR));
    m.edit("add_storey", json!({ "copy_of": "Floor 1" }));
    let names: Vec<String> = elevations(&m).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["Ground floor", "Floor 1", "Floor 2", "Roof"]);
    near(elevations(&m)[3].1, 9.0);
    assert_eq!(m.count(types::STAIR), stairs + 1);
    near(m.area("204"), m.area("304"));
    // Its dwellings count on.
    let homes = |storey: &str| -> Vec<String> {
        let all = dwellings_of(&m, storey).into_keys();
        all.filter(|k| !k.is_empty()).collect()
    };
    let new = homes("Floor 2");
    assert_eq!(new.len(), homes("Floor 1").len());
    assert_eq!(new[0], "Apartment 5", "{new:?}");
    for storey in ["Ground floor", "Floor 1"] {
        assert!(homes(storey).iter().all(|h| !new.contains(h)), "{new:?}");
    }

    m.edit(
        "set_storey_height",
        json!({ "storey": "Floor 1", "height": 3.5 }),
    );
    near(elevations(&m)[3].1, 9.5);
    let snapshot = m.document.snapshot();
    let first = spatial::objects(&snapshot, types::STOREY)
        .into_iter()
        .find(|s| types::text(&s.values, 0) == Some("Floor 1"))
        .unwrap();
    for wall in spatial::walls(&snapshot, first.id) {
        near(Wall::of(&snapshot, &wall).unwrap().height, 3.5);
    }

    m.edit("remove_storey", json!({ "storey": "Floor 1" }));
    near(elevations(&m)[2].1, 6.0);
    assert_eq!(m.count(types::ROOM), rooms);
    assert_eq!(m.count(types::STAIR), stairs);
    m.edit("remove_storey", json!({ "storey": "Floor 2" }));
    assert_eq!(m.count(types::STAIR), 0);
    let said = m.refused("remove_storey", json!({ "storey": "Ground floor" }));
    assert!(said.contains("lowest"), "{said}");
}

#[test]
fn columns_have_marks_of_their_storey_that_are_no_sheet_numbers() {
    let m = Model::of(Model::generated("İki katlı ofis binası"));
    let find = |kind: &str, field: &str, mark: &str| {
        let search = json!({
            "kind": kind,
            "where": [{ "field": field, "is": "equal", "value": mark }],
        });
        let (answers, _) = m.ask(&[("find_objects", search)]);
        answers[0].as_ref().unwrap()["count"].as_u64().unwrap()
    };
    assert_eq!(find("column", "name", "S101"), 1);
    assert_eq!(find("column", "name", "S-101"), 0);
    assert_eq!(find("sheet", "number", "S-101"), 1);
    assert_eq!(find("sheet", "number", "S101"), 0);

    m.edit("add_storey", json!({ "copy_of": "1. kat" }));
    assert_eq!(find("column", "name", "S201"), 1);
    assert_eq!(find("column", "name", "S301"), 1);
    assert_eq!(find("beam", "name", "KR301"), 1);
}

#[test]
fn a_drawn_house_gets_a_storey_under_its_roof() {
    let m = Model::drawn();
    m.edit("add_storey", json!({ "copy_of": "Ground Floor" }));
    let snapshot = m.document.snapshot();
    let roof = &spatial::objects(&snapshot, types::ROOF)[0];
    let on = spatial::get(&snapshot, roof.header.owner.unwrap()).unwrap();
    near(spatial::storey_elevation(&snapshot, &on), 3.0);
    // The entrance of the ground floor is a window upstairs.
    assert_eq!(
        (m.count(types::DOOR), m.count(types::WINDOW)),
        (5 + 4, 3 + 4)
    );
}

fn roofs(m: &Model) -> Vec<archbuilder_model::roof::Derived> {
    let snapshot = m.document.snapshot();
    spatial::objects(&snapshot, types::ROOF)
        .iter()
        .map(|r| archbuilder_model::roof::Derived::of(&snapshot, r).unwrap())
        .collect()
}

/// How far right and how high the farthest height mark or dimension of each section and elevation
/// is.
fn marked(m: &Model) -> Vec<[f64; 2]> {
    let snapshot = m.document.snapshot();
    spatial::objects(&snapshot, types::MODEL_VIEW)
        .iter()
        .map(|view| {
            spatial::children(&snapshot, types::ANNOTATION, view.id)
                .iter()
                .flat_map(|o| {
                    let found = annotation::Annotation::from_values(&o.values).unwrap();
                    annotation::points(&snapshot, &found)
                })
                .fold([0.0, 0.0], |a: [f64; 2], p| {
                    [a[0].max(p[0]), a[1].max(p[1])]
                })
        })
        .filter(|far| *far != [0.0, 0.0])
        .collect()
}

#[test]
fn heights_in_sections_and_elevations_follow_the_roof_and_the_facade() {
    let m = Model::house();
    let before = marked(&m);
    assert_eq!(before.len(), 6);
    m.edit("extend_building", json!({ "side": "west", "distance": 2 }));
    m.edit("extend_building", json!({ "side": "east", "distance": 1 }));
    let after = marked(&m);
    let mut wider: Vec<f64> = before
        .iter()
        .zip(&after)
        .map(|(a, b)| (b[0] - a[0]).round())
        .collect();
    wider.sort_by(f64::total_cmp);
    // One section and the elevations of two sides look at the longer way.
    assert_eq!(wider, [0.0, 0.0, 0.0, 3.0, 3.0, 3.0]);

    let note = |starts: &str| {
        let now = m.document.snapshot();
        let views = spatial::objects(&now, types::PLAN_VIEW);
        let all = views.iter().flat_map(|v| annotation::of_view(&now, v.id));
        let mut texts = all.filter_map(|e| e.annotation.text);
        texts.find(|t| t.starts_with(starts))
    };
    assert!(note("Roof slope 25°").is_some());
    m.edit("replace_roof", json!({ "shape": "flat" }));
    assert_eq!(note("Roof slope"), None);
    assert_eq!(
        note("Flat roof").as_deref(),
        Some("Flat roof, falls 1° to the edges\nRoof level +6.000\nTop of parapet +6.700")
    );
    let flat = marked(&m);
    m.edit("replace_roof", json!({ "shape": "hip", "pitch": 40 }));
    assert_eq!(
        note("Roof slope").as_deref(),
        Some("Roof slope 40° on all sides\nTop of slab +6.000")
    );
    let top = roofs(&m)[0].surface.top();
    for (hip, flat) in marked(&m).iter().zip(&flat) {
        near(hip[1], top);
        near(flat[1], 6.7);
    }
}

#[test]
fn heights_of_a_flat_roof_follow_the_storeys() {
    let m = Model::apartments();
    let tops = || -> Vec<f64> { marked(&m).iter().map(|far| far[1]).collect() };
    let before = tops();
    near(before[0], 6.7);
    m.edit("add_storey", json!({ "copy_of": "Floor 1", "count": 2 }));
    let higher: Vec<f64> = before.iter().map(|top| top + 6.0).collect();
    assert_eq!(tops(), higher);
    let height = json!({ "storey": "Floor 1", "height": 3.5 });
    m.edit("set_storey_height", height);
    m.edit("remove_storey", json!({ "storey": "Floor 3" }));
    assert_eq!(tops(), before.iter().map(|t| t + 3.5).collect::<Vec<_>>());
}

#[test]
fn the_roof_of_a_garage_stays_when_that_of_the_house_goes_up() {
    let text = "A single storey house with 3 bedrooms, 90 m2";
    let m = Model::of(Model::generated(text));
    m.edit("add_outbuilding", json!({ "kind": "garage" }));
    let roof = || {
        let roofs = beside(&m, "Garage", types::ROOF);
        assert_eq!(roofs.len(), 1);
        let now = m.document.snapshot();
        let object = spatial::get(&now, roofs[0]).unwrap();
        (roofs[0], object.header.owner, object.values.clone())
    };
    let was = roof();
    let ground = json!({ "storey": "Ground floor", "height": 3.4 });
    m.edit("set_storey_height", ground);
    m.edit("add_storey", json!({ "copy_of": "Ground floor" }));
    m.edit("remove_storey", json!({ "storey": "Floor 1" }));
    m.edit("replace_roof", json!({ "shape": "gable" }));
    assert_eq!(roof(), was);
}

#[test]
fn a_roof_gets_another_shape_with_its_walls() {
    let m = Model::house();
    let walls = m.count(types::WALL);
    m.edit("replace_roof", json!({ "shape": "gable", "pitch": 40 }));
    assert_eq!((roofs(&m).len(), m.count(types::WALL)), (1, walls + 2));
    let high = |m: &Model| roofs(m)[0].surface.top();
    let gable = high(&m);
    m.edit("replace_roof", json!({ "shape": "hip", "pitch": 20 }));
    assert_eq!(m.count(types::WALL), walls);
    assert!(high(&m) < gable - 1.0);
    // The gables and the high side.
    m.edit("replace_roof", json!({ "shape": "shed", "side": "north" }));
    assert_eq!(m.count(types::WALL), walls + 3);
    m.edit("replace_roof", json!({ "shape": "flat" }));
    assert_eq!(m.count(types::WALL), walls + 4);

    // The gables of an L are at the ends of its wings.
    let m = Model::drawn();
    let walls = m.count(types::WALL);
    m.edit("replace_roof", json!({ "shape": "gable" }));
    assert_eq!(m.count(types::WALL), walls + 2);
    let said = m.refused("replace_roof", json!({ "shape": "shed", "side": "west" }));
    assert!(said.contains("another side"), "{said}");
}

#[test]
fn a_balcony_comes_with_a_railing_and_a_door() {
    let m = Model::drawn();
    let (doors, windows) = (m.count(types::DOOR), m.count(types::WINDOW));
    m.edit(
        "add_balcony",
        json!({ "rooms": ["Living room"], "side": "south", "depth": 1.2 }),
    );
    assert_eq!((m.count(types::FLOOR), m.count(types::RAILING)), (2, 1));
    // The window became the door.
    assert_eq!(
        (m.count(types::DOOR), m.count(types::WINDOW)),
        (doors + 1, windows - 1)
    );
    let said = m.refused(
        "add_balcony",
        json!({ "rooms": ["Living room"], "side": "south" }),
    );
    assert!(said.contains("already in front"), "{said}");
    let said = m.refused("add_balcony", json!({ "rooms": ["Hall"], "side": "east" }));
    assert!(said.contains("no outer wall"), "{said}");
}

fn paved(snapshot: &Snapshot, floor: &arc_doc::Object) -> bool {
    use archbuilder_model::element_type::{self, TypeKind};
    element_type::type_of(snapshot, TypeKind::Floor, &floor.values)
        .is_some_and(|t| element_type::name(&t) == "Paving")
}

#[test]
fn a_building_gets_longer_and_shorter_on_a_side() {
    let floors = |m: &Model| -> Vec<f64> {
        let snapshot = m.document.snapshot();
        spatial::objects(&snapshot, types::FLOOR)
            .iter()
            // The paving of the site is not a slab of the building.
            .filter(|f| !paved(&snapshot, f))
            .map(|f| {
                archbuilder_model::floor::Derived::of(&snapshot, f)
                    .unwrap()
                    .area()
            })
            .collect()
    };
    for m in [Model::house(), Model::apartments(), Model::drawn()] {
        let (slabs, top) = (floors(&m), roofs(&m)[0].surface.top());
        let answer = m.edit(
            "extend_building",
            json!({ "side": "south", "distance": 1.0 }),
        );
        let gross = |k: &str| answer[k].as_f64().unwrap();
        let grown = gross("gross_area_after") - gross("gross_area_before");
        let rooms: f64 = answer["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["area_after"].as_f64().unwrap() - r["area_before"].as_f64().unwrap())
            .sum();
        assert!(rooms > grown * 0.85 && rooms < grown, "{answer:#}");
        // Each slab over the whole building grew; balconies kept their size.
        for (old, new) in slabs.iter().zip(floors(&m)) {
            assert!(new > old + 5.0 || ((new - old).abs() < 1e-6 && *old < 20.0));
        }
        assert!(roofs(&m)[0].surface.top() >= top - 1e-6);
        m.edit(
            "extend_building",
            json!({ "side": "south", "distance": -1.0 }),
        );
        for (old, new) in slabs.iter().zip(floors(&m)) {
            near(new, *old);
        }
    }
    let m = Model::house();
    let said = m.refused(
        "extend_building",
        json!({ "side": "north", "distance": -2 }),
    );
    assert!(said.contains("Stair 1 would be too small for it"), "{said}");
}

/// How far the runs and the walls of a document reach to a side of the compass.
fn reach(snapshot: &Snapshot, n: [f64; 2]) -> (f64, f64) {
    let far = |points: Vec<[f64; 2]>| {
        points
            .iter()
            .map(|p| p[0] * n[0] + p[1] * n[1])
            .fold(f64::MIN, f64::max)
    };
    let runs = spatial::objects(snapshot, types::RUN)
        .iter()
        .flat_map(|o| {
            archbuilder_model::run::Run::from_values(&o.values)
                .unwrap()
                .path
        })
        .map(|[x, y, _]| [x, y])
        .collect();
    let walls = spatial::objects(snapshot, types::WALL)
        .iter()
        .flat_map(|o| {
            let wall = Wall::from_values(&o.values).unwrap();
            [wall.start, wall.end]
        })
        .collect();
    (far(runs), far(walls))
}

#[test]
fn a_facade_goes_in_on_every_side_where_no_stair_is_behind_it() {
    let sides = [
        ("north", [0.0, 1.0]),
        ("south", [0.0, -1.0]),
        ("east", [1.0, 0.0]),
        ("west", [-1.0, 0.0]),
    ];
    for (text, least) in [
        ("A two storey house with 3 bedrooms", 9),
        ("A 2 storey apartment building with 4 units", 3),
    ] {
        let m = Model::of(Model::generated(text));
        let pieces = m.count(types::COMPONENT);
        let mut done = 0;
        for (side, n) in sides {
            let (runs, walls) = reach(&m.document.snapshot(), n);
            for by in [0.3, 0.5, 1.0] {
                let input = json!({ "side": side, "distance": -by });
                let (answers, outcome) = m.ask(&[("extend_building", input)]);
                match &answers[0] {
                    Ok(_) => {
                        done += 1;
                        assert_eq!(outcome.findings.unwrap()["new_errors"], 0);
                        let after = outcome.preview.unwrap();
                        assert!(spatial::objects(&after, types::COMPONENT).len() * 2 > pieces);
                        let (runs_now, walls_now) = reach(&after, n);
                        near(walls - walls_now, by);
                        // No pipe stays outside.
                        assert!(
                            runs_now - walls_now < runs - walls + 0.21,
                            "{text} {side} {by}: {runs_now} {walls_now}"
                        );
                    }
                    Err(why) => assert!(
                        why.contains("too small for it") || why.contains("m deep there"),
                        "{side} {by}: {why}"
                    ),
                }
            }
        }
        assert!(done >= least, "{text}: {done}");
    }
}

/// A building of one room with these corners.
fn one_room(corners: &[[f64; 2]]) -> Model {
    let m = Model::empty();
    m.run("archbuilder.project.new", json!({}));
    for (k, end) in corners.iter().enumerate() {
        let start = corners[(k + 1) % corners.len()];
        m.run(
            "archbuilder.wall.create",
            json!({ "start": start, "end": end }),
        );
    }
    let sum = corners
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let n = corners.len() as f64;
    let room = json!({ "points": [[sum[0] / n, sum[1] / n]], "name": "Hall", "number": "101" });
    m.run("archbuilder.room.place", room);
    m
}

#[test]
fn a_turned_building_moves_its_side_and_a_bent_facade_is_refused() {
    let (s, c) = 0.3_f64.sin_cos();
    let turned = |x: f64, y: f64| [x * c - y * s, x * s + y * c];
    let m = one_room(&[
        turned(0.0, 0.0),
        turned(8.0, 0.0),
        turned(8.0, 6.0),
        turned(0.0, 6.0),
    ]);
    let before = m.area("101");
    m.edit(
        "extend_building",
        json!({ "side": "south", "distance": 1.0 }),
    );
    let grown = m.area("101") - before;
    assert!(grown > 7.5 && grown < 8.0, "{grown}");

    let m = one_room(&[[0.0, 0.0], [6.0, 0.0], [9.0, 1.5], [9.0, 6.0], [0.0, 6.0]]);
    let said = m.refused("extend_building", json!({ "side": "south", "distance": 1 }));
    assert!(said.contains("at an angle"), "{said}");
}

#[test]
fn a_turned_building_is_edited_as_a_straight_one() {
    let edits = [
        ("resize_room", json!({ "room": "Kitchen", "width": 4.0 })),
        ("resize_room", json!({ "room": "Kitchen", "add_area": 2 })),
        (
            "resize_room",
            json!({ "room": "Bedroom", "side": "west", "distance": 0.3 }),
        ),
        (
            "split_room",
            json!({ "room": "Kitchen", "side": "west", "area": 6, "use": "storage" }),
        ),
        (
            "furnish_rooms",
            json!({ "rooms": ["Living room", "Bedroom", "Bathroom"] }),
        ),
        (
            "resize_room",
            json!({ "room": "Living room", "add_area": 1 }),
        ),
        (
            "connect_rooms",
            json!({ "room": "Kitchen", "with": "outside", "kind": "sliding_door" }),
        ),
        (
            "edit_openings",
            json!({ "action": "add", "side": "north", "kind": "window", "width": 1.3 }),
        ),
        (
            "add_balcony",
            json!({ "rooms": ["Living room"], "side": "west", "depth": 1.2 }),
        ),
        (
            "extend_building",
            json!({ "side": "south", "distance": 1.0 }),
        ),
        ("replace_roof", json!({ "shape": "gable", "side": "east" })),
        ("add_storey", json!({ "copy_of": "Ground floor" })),
        ("replace_roof", json!({ "shape": "hip" })),
        (
            "merge_rooms",
            json!({ "room": "Living room", "with": "Kitchen", "storey": "Ground floor" }),
        ),
    ];
    let result = |turn: f64| -> Vec<(String, String)> {
        let m = Model::of(draw(turn));
        for (tool, input) in &edits {
            m.edit(tool, input.clone());
        }
        let snapshot = m.document.snapshot();
        let mut out: Vec<(String, String)> = spatial::objects(&snapshot, types::STOREY)
            .iter()
            .flat_map(|s| room::of_storey(&snapshot, s.id))
            .map(|r| (r.room.name.clone(), format!("{:.1}", r.area().unwrap())))
            .collect();
        for key in [
            types::WALL,
            types::WINDOW,
            types::DOOR,
            types::COMPONENT,
            types::RAILING,
        ] {
            out.push((key.to_owned(), m.count(key).to_string()));
        }
        out
    };
    let straight = result(0.0);
    for turn in [30.0, 45.0, -20.0] {
        assert_eq!(result(turn), straight, "{turn}");
    }
}

/// One request of a conversation, with the open proposal of the one before.
fn say(
    m: &Model,
    conversation: &mut Conversation,
    earlier: Option<&Proposal>,
    text: &str,
    calls: &[(&str, Value)],
) -> Outcome {
    let provider = Replay::new(vec![
        Reply::call(calls),
        Reply::call(&[("finish", json!({ "summary": "Done." }))]),
    ]);
    let agent = Agent {
        provider: &provider,
        registry: &m.registry,
        budget: Budget::default(),
    };
    let snapshot = m.document.snapshot();
    let task = Task {
        text,
        snapshot: &snapshot,
        selection: &[],
        reach: Reach::default(),
        language: "en",
        seed: 40 + text.len() as u64,
        earlier,
    };
    agent
        .run(conversation, &task, &Cancel::new(), &mut |_| {})
        .unwrap()
}

#[test]
fn a_follow_up_goes_on_from_the_open_proposal() {
    let m = Model::drawn();
    let before = content(&m.document.snapshot());
    let mut talk = Conversation::default();
    let add = json!({ "action": "add", "rooms": ["Living room"], "side": "west", "width": 1.0 });
    let first = say(
        &m,
        &mut talk,
        None,
        "A window in the living room",
        &[("edit_openings", add)],
    );
    let first = first.proposal.unwrap();
    let made = |p: &Proposal| {
        let mut all = p.items.iter().flat_map(|i| &i.created);
        all.find(|t| t.kind == "window").unwrap().id
    };
    let window = made(&first);

    // "it" is the window of the proposal: it has the same identifier in the next run.
    let mut other = talk.clone();
    let wider = json!({ "action": "change", "openings": [window.to_string()], "width": 1.6 });
    let second = say(
        &m,
        &mut talk,
        Some(&first),
        "Make it wider",
        &[("edit_openings", wider)],
    );
    let second = second.proposal.unwrap();
    assert!(second.items.len() > first.items.len());
    assert_eq!(made(&second), window);
    let options = ApplyOptions {
        group: "assist",
        only: None,
        review_set: None,
        cancel: Cancel::new(),
    };
    apply(&m.registry, &m.document, &m.session, &second, &options).unwrap();
    let snapshot = m.document.snapshot();
    let made = spatial::get(&snapshot, window).unwrap();
    near(Insert::of(&snapshot, &made).unwrap().width, 1.6);
    assert!(m.document.undo().wait().unwrap().value);
    assert_eq!(content(&m.document.snapshot()), before);

    // Something else instead: the open proposal goes, all of it at once.
    let calls = [
        ("take_back", json!({})),
        ("change_room", json!({ "room": "Bedroom", "name": "Study" })),
    ];
    let instead = say(
        &m,
        &mut other,
        Some(&first),
        "No, rename the bedroom",
        &calls,
    );
    let instead = instead.proposal.unwrap();
    assert_eq!((instead.created, instead.changed), (0, 1));

    // A proposal the document has moved away from is left out, and the model is told.
    let west = made.header.owner.unwrap();
    m.run(
        "archbuilder.wall.delete",
        json!({ "walls": [west.to_string()] }),
    );
    let calls = [("change_room", json!({ "room": "Bedroom", "name": "Study" }))];
    let mut late = Conversation::default();
    let alone = say(&m, &mut late, Some(&first), "Rename the bedroom", &calls);
    assert_eq!(alone.proposal.unwrap().items.len(), 1);
}

/// Asks every room of `storey` with one of the names for more and for less, and gives how many
/// asked and what was refused.
fn sizes_of(m: &Model, storey: &str, names: &[&str]) -> (usize, Vec<String>) {
    let snapshot = m.document.snapshot();
    let storey_id = spatial::objects(&snapshot, types::STOREY)
        .iter()
        .find(|s| types::text(&s.values, 0) == Some(storey))
        .unwrap()
        .id;
    let (mut asked, mut refused) = (0, Vec::new());
    for entry in room::of_storey(&snapshot, storey_id) {
        let name = entry.room.name.to_lowercase();
        if !names.iter().any(|n| name.contains(n)) {
            continue;
        }
        for by in [1.0, 3.0, -1.0] {
            asked += 1;
            let input = json!({ "room": entry.id.to_string(), "add_area": by });
            let (answers, outcome) = m.ask(&[("resize_room", input)]);
            let what = format!("{} {:?} {by:+}", entry.room.name, entry.room.number);
            match &answers[0] {
                Ok(answer) => {
                    let after = outcome.preview.unwrap();
                    assert_eq!(outcome.findings.unwrap()["new_errors"], 0);
                    // What moved in several steps is told once.
                    let moved: Vec<&str> = answer["also"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|n| Some(n.as_str()?.split_once(" moved ")?.0))
                        .collect();
                    let once: std::collections::BTreeSet<&&str> = moved.iter().collect();
                    assert_eq!(once.len(), moved.len(), "{what}: {moved:?}");
                    let now = room::of_storey(&after, storey_id)
                        .into_iter()
                        .find(|r| r.id == entry.id)
                        .unwrap();
                    let got = now.area().unwrap() - entry.area().unwrap();
                    assert!((got - by).abs() < 0.06, "{what}: {got}");
                }
                Err(reason) => refused.push(format!("{what}: {reason}")),
            }
        }
    }
    (asked, refused)
}

const DWELLING: &[&str] = &["living", "kitchen", "bed", "bath"];

/// The wishes that people write most work. In a house two of 18 have no place between the stair,
/// the doors and the facade; those say what is in the way and which facade would give it.
fn most_rooms_get_their_size(text: &str, storeys: &[&str], names: &[&str]) {
    let m = Model::of(Model::generated(text));
    let (mut asked, mut refused) = (0, Vec::new());
    for storey in storeys {
        let (n, why) = sizes_of(&m, storey, names);
        asked += n;
        refused.extend(why);
    }
    for why in &refused {
        assert!(
            why.contains("extend_building") && why.contains("What fits is"),
            "{why}"
        );
    }
    assert!(asked >= 6 && refused.len() * 9 <= asked, "{refused:#?}");
}

#[test]
fn rooms_of_a_house_get_their_size() {
    let text = "A two storey house with 3 bedrooms";
    most_rooms_get_their_size(text, &["Ground floor", "Floor 1"], DWELLING);
}

#[test]
fn rooms_of_a_twin_house_get_their_size() {
    most_rooms_get_their_size("A twin house", &["Ground floor", "Floor 1"], DWELLING);
}

#[test]
fn rooms_of_an_apartment_block_get_their_size() {
    let text = "A 2 storey apartment building with 4 units";
    most_rooms_get_their_size(text, &["Floor 1"], DWELLING);
}

#[test]
fn rooms_of_an_office_in_the_form_of_an_l_get_their_size() {
    let text = "An L shaped office building with 2 storeys";
    most_rooms_get_their_size(text, &["Floor 1"], &["office", "wc", "meeting", "kitchen"]);
}

#[test]
fn a_stair_is_taken_out_and_put_in_again_with_its_railings() {
    let m = Model::house();
    let stairs = m.count(types::STAIR);
    m.edit("edit_stairs", json!({ "action": "remove" }));
    assert_eq!((m.count(types::STAIR), m.count(types::RAILING)), (0, 0));
    m.edit("edit_stairs", json!({ "action": "add" }));
    assert_eq!(m.count(types::STAIR), stairs);
    // Where nobody arrives, the hole in the upper floor has a railing.
    assert!(m.count(types::RAILING) > 0);
    let why = m.refused(
        "edit_stairs",
        json!({ "action": "add", "kind": "elevator" }),
    );
    assert!(why.contains("there is no place of 1.8 × 1.5 m"), "{why}");
}

#[test]
fn an_elevator_goes_back_into_its_shaft_and_an_office_gets_a_stair_behind_walls() {
    let m = Model::of(Model::generated(
        "An L shaped office building with 2 storeys",
    ));
    let rooms = m.count(types::ROOM);
    m.edit(
        "edit_stairs",
        json!({ "action": "remove", "kind": "elevator" }),
    );
    assert_eq!(m.count(types::ELEVATOR), 0);
    assert_eq!(
        m.count(types::ROOM),
        rooms + 2,
        "its shaft is a storage now"
    );
    let walls = m.count(types::WALL);
    m.edit(
        "edit_stairs",
        json!({ "action": "add", "kind": "elevator" }),
    );
    assert_eq!(
        (
            m.count(types::ELEVATOR),
            m.count(types::ROOM),
            m.count(types::WALL)
        ),
        (1, rooms, walls)
    );

    let (rooms, stairs) = (m.count(types::ROOM), m.count(types::STAIR));
    let answer = m.edit("edit_stairs", json!({ "action": "add" }));
    assert_eq!(m.count(types::STAIR), stairs + 1);
    assert_eq!(m.count(types::ROOM), rooms + 2);
    assert!(answer.get("rooms_without_a_door_now").is_none(), "{answer}");
    let why = m.refused("edit_stairs", json!({ "action": "remove" }));
    assert!(why.starts_with("say which stair"), "{why}");
}

#[test]
fn a_balcony_gets_another_size_and_goes_away() {
    let m = Model::house();
    let (floors, railings) = (m.count(types::FLOOR), m.count(types::RAILING));
    let windows = m.count(types::WINDOW);
    let room = json!(["Main bedroom"]);
    m.edit("add_balcony", json!({ "rooms": room }));
    let answer = m.edit(
        "change_balcony",
        json!({ "rooms": room, "width": 2.4, "depth": 2.0 }),
    );
    assert_eq!(answer["balconies"][0]["size"], json!("2.4 × 2 m"));
    assert_eq!(
        (m.count(types::FLOOR), m.count(types::RAILING)),
        (floors + 1, railings + 1)
    );
    m.edit("change_balcony", json!({ "rooms": room, "remove": true }));
    assert_eq!(
        (
            m.count(types::FLOOR),
            m.count(types::RAILING),
            m.count(types::WINDOW)
        ),
        (floors, railings, windows),
        "the door upstairs is a window again"
    );
    let why = m.refused("change_balcony", json!({ "rooms": room, "remove": true }));
    assert!(why.contains("has no balcony"), "{why}");
}

#[test]
fn a_roof_leaves_the_court_of_a_building_open() {
    let m = Model::of(Model::generated(
        "A courtyard office building with 2 storeys",
    ));
    for (shape, count) in [("hip", 2), ("flat", 4), ("shed", 4)] {
        let answer = m.edit("replace_roof", json!({ "shape": shape }));
        assert_eq!(answer["roofs"].as_array().unwrap().len(), count, "{answer}");
        assert_eq!(m.count(types::ROOF), count);
    }
    m.edit("remove_storey", json!({ "storey": "Floor 1" }));
    assert_eq!(m.count(types::ELEVATOR), 0, "it would lead nowhere");
}

/// `placed 2 × Chair, Table` counts 3.
fn told_pieces(answer: &Value, part: &str) -> usize {
    let lines = answer["furniture"].as_array().cloned().unwrap_or_default();
    lines
        .iter()
        .filter_map(|l| l.as_str()?.split_once(": "))
        .flat_map(|(_, l)| l.split("; ").filter_map(|l| l.strip_prefix(part)))
        .flat_map(|l| l.split(", "))
        .map(|n| {
            n.split_once(" × ")
                .map_or(1, |(n, _)| n.trim().parse().unwrap())
        })
        .sum()
}

#[test]
fn a_stair_changes_places_with_a_room_and_a_refusal_names_what_works() {
    let m = Model::house();
    let pieces = m.count(types::COMPONENT);
    let answer = m.edit("edit_stairs", json!({ "action": "move" }));
    assert!(
        answer["done"]
            .as_str()
            .unwrap()
            .contains("changed places with")
    );
    assert_eq!(
        m.count(types::COMPONENT) + told_pieces(&answer, "taken away "),
        pieces + told_pieces(&answer, "placed ")
    );
    let m = Model::house();
    let why = m.refused("edit_stairs", json!({ "action": "move", "side": "south" }));
    let room = why.split_once("without `side`: \"").unwrap().1;
    let room = room.split_once('"').unwrap().0;
    m.edit("edit_stairs", json!({ "action": "move", "room": room }));
    let why = m.refused(
        "edit_stairs",
        json!({ "action": "move", "side": "east", "distance": 3 }),
    );
    assert!(
        why.contains(" works") || why.contains("Without `distance`"),
        "{why}"
    );
}

#[test]
fn a_wall_between_dwellings_moves_only_when_the_call_says_so() {
    let m = Model::apartments();
    let homes = |answer: &Value| -> std::collections::BTreeSet<String> {
        let rooms = answer["rooms"].as_array().unwrap();
        rooms.iter().map(|r| r["dwelling"].to_string()).collect()
    };
    let storey = &storeys(&m)[0];
    let (plan, _) = m.ask(&[("storey_plan", json!({ "storey": storey }))]);
    let plan = plan[0].clone().unwrap();
    let mut crossed = 0;
    for room in plan["rooms"].as_array().unwrap() {
        let name = room["room"].as_str().unwrap();
        if !name.starts_with("Living") {
            continue;
        }
        for (key, value) in [("add_area", 2.0), ("add_area", -2.0), ("width", 4.0)] {
            let (answers, _) = m.ask(&[("resize_room", json!({ "room": name, key: value }))]);
            if let Ok(answer) = &answers[0] {
                assert_eq!(homes(answer).len(), 1, "{answer:#}");
            }
        }
        for side in ["north", "south", "east", "west"] {
            let mut input = json!({ "room": name, "side": side, "distance": 0.3 });
            let (answers, _) = m.ask(&[("resize_room", input.clone())]);
            if answers[0]
                .as_ref()
                .is_err_and(|why| why.contains("from_neighbor_dwelling"))
            {
                input["from_neighbor_dwelling"] = json!(true);
                let (answers, _) = m.ask(&[("resize_room", input)]);
                if let Ok(answer) = &answers[0] {
                    assert!(homes(answer).len() > 1, "{answer:#}");
                    crossed += 1;
                }
            }
        }
    }
    assert!(crossed > 0);
}

#[test]
fn furniture_without_space_gets_smaller_or_goes_and_is_told() {
    let m = Model::house();
    let pieces = m.count(types::COMPONENT);
    let answer = m.edit(
        "extend_building",
        json!({ "side": "east", "distance": -1.0 }),
    );
    assert_eq!(
        m.count(types::COMPONENT) + told_pieces(&answer, "taken away "),
        pieces + told_pieces(&answer, "placed ")
    );
    let snapshot = m.document.snapshot();
    let walls = spatial::objects(&snapshot, types::WALL);
    let east = walls.iter().filter_map(|w| Wall::from_values(&w.values));
    let east = east.map(|w| w.start[0].max(w.end[0])).fold(0.0, f64::max);
    for object in spatial::objects(&snapshot, types::COMPONENT) {
        let piece = archbuilder_model::family::loaded::Component::of(&object).unwrap();
        // The trees stand in front of the building.
        let outside = piece.origin[1] < 0.0;
        assert!(
            outside || !(east - 0.1..east + 0.4).contains(&piece.origin[0]),
            "{piece:?}"
        );
    }
}

#[test]
fn a_smaller_bedroom_keeps_its_furniture_and_new_windows_face_the_asked_side() {
    let m = Model::apartments();
    let storey = &storeys(&m)[0];
    let (plan, _) = m.ask(&[("storey_plan", json!({ "storey": storey }))]);
    let plan = plan[0].clone().unwrap();
    let rooms = plan["rooms"].as_array().unwrap();
    let bedroom = rooms
        .iter()
        .filter_map(|r| r["room"].as_str())
        .find(|r| r.starts_with("Main bedroom"))
        .unwrap();
    let pieces = m.count(types::COMPONENT);
    let answer = m.edit("resize_room", json!({ "room": bedroom, "add_area": -0.5 }));
    assert_eq!(m.count(types::COMPONENT), pieces, "{answer:#}");
    let answer = m.edit("edit_openings", json!({ "action": "add", "side": "west" }));
    let made = answer["openings"].as_array().unwrap();
    assert!(!made.is_empty() && made.iter().all(|o| o["side"] == "west"));
    assert_eq!(answer["sides"]["west"], made.len());
}

/// Whether the first floor plan and the site plan draw an object.
fn in_plan_and_site_plan(m: &Model, id: ObjectId) -> [bool; 2] {
    let now = m.document.snapshot();
    ["Ground floor", "Site plan"].map(|name| {
        let view = spatial::objects(&now, types::PLAN_VIEW)
            .into_iter()
            .find(|v| types::text(&v.values, 0) == Some(name))
            .unwrap();
        let built =
            archbuilder_model::plan::build(&now, &view, &Default::default(), &Cancel::new());
        !built.unwrap().primitives_of(id).is_empty()
    })
}

#[test]
fn what_stands_beside_a_house_is_added_drawn_changed_and_taken_away() {
    let m = Model::house();
    let parts = |name: &str| -> Vec<ObjectId> {
        let all = archbuilder_assist::outside::all(&m.document.snapshot());
        let one = all.into_iter().find(|o| o.name == name);
        one.map(|o| o.parts.into_iter().collect())
            .unwrap_or_default()
    };
    let of = |name: &str, key: &str| -> Vec<ObjectId> {
        let now = m.document.snapshot();
        let mut all = parts(name);
        all.retain(|p| spatial::type_of(&now, *p).as_deref() == Some(key));
        all
    };
    for (kind, name, key, shown) in [
        ("boundary_wall", "Boundary wall", types::WALL, [false, true]),
        ("garage", "Garage", types::WALL, [true, false]),
        ("veranda", "Veranda", types::COLUMN, [true, false]),
        ("pool", "Pool", types::FLOOR, [false, true]),
    ] {
        m.edit("add_outbuilding", json!({ "kind": kind }));
        let made = of(name, key);
        assert!(!made.is_empty(), "{kind}");
        assert_eq!(in_plan_and_site_plan(&m, made[0]), shown, "{kind}");
    }
    let roof = of("Garage", types::ROOF)[0];
    assert!(in_plan_and_site_plan(&m, roof)[1]);

    // Another size is the same garage; the others and the rooms of the house stay.
    let area = m.area("Kitchen");
    let doors = m.count(types::DOOR);
    let pool = parts("Pool");
    let answer = m.edit(
        "change_outbuilding",
        json!({ "outbuilding": "Garage", "length": 5.2 }),
    );
    assert!(answer["size"].as_str().unwrap().ends_with("× 5.2 m"));
    assert_eq!(m.count(types::DOOR), doors);
    near(m.area("Kitchen"), area);
    assert_eq!(parts("Pool"), pool);

    // The garage is not a room of the house for the edits of the building.
    let garage = of("Garage", types::WALL).len();
    m.edit(
        "extend_building",
        json!({ "side": "north", "distance": 0.3 }),
    );
    m.edit("add_storey", json!({ "copy_of": "Ground floor" }));
    assert_eq!(of("Garage", types::WALL).len(), garage);
    assert_eq!(m.count(types::ROOF), 3, "house, garage, veranda");

    for name in ["Garage", "Veranda", "Pool", "Boundary wall"] {
        let old = parts(name);
        m.edit(
            "change_outbuilding",
            json!({ "outbuilding": name, "remove": true }),
        );
        let now = m.document.snapshot();
        assert!(
            old.iter().all(|p| spatial::get(&now, *p).is_none()),
            "{name}"
        );
    }
    assert!(archbuilder_assist::outside::all(&m.document.snapshot()).is_empty());
}

#[test]
fn the_site_plan_shows_the_garage_of_every_house() {
    let m = Model::of(Model::generated("Two detached houses with 2 bedrooms"));
    let second = spatial::buildings(&m.document.snapshot())[1].id;
    let garage = json!({ "kind": "garage", "building": second.to_string() });
    m.edit("add_outbuilding", garage);
    let wall = beside(&m, "Garage", types::WALL)[0];
    let now = m.document.snapshot();
    let site = spatial::objects(&now, types::PLAN_VIEW)
        .into_iter()
        .find(|v| types::text(&v.values, 0) == Some("Site plan"))
        .and_then(|v| archbuilder_model::view::PlanView::from_values(&v.values))
        .unwrap();
    assert!(!site.hidden.contains(&wall));
}

#[test]
fn paving_and_parking_make_room_for_what_is_built() {
    let plan =
        Model::generated("A single storey house with 3 bedrooms, 120 m2, on a plot of 22 x 30 m");
    let paving = |m: &Model| -> Vec<f64> {
        let now = m.document.snapshot();
        let all = spatial::objects(&now, types::FLOOR).into_iter();
        all.filter(|f| paved(&now, f))
            .filter_map(|f| {
                let floor = archbuilder_model::floor::Floor::from_values(&f.values)?;
                Some(floor.boundary_in(&now)?.area())
            })
            .collect()
    };
    let notes = |m: &Model| -> Vec<String> {
        spatial::objects(&m.document.snapshot(), types::ANNOTATION)
            .iter()
            .filter_map(|a| archbuilder_model::annotation::Annotation::from_values(&a.values)?.text)
            .collect()
    };
    let m = Model::of(plan.clone());
    let before = paving(&m);
    assert_eq!(before.len(), 1);
    assert!(notes(&m).iter().any(|t| t == "PARKING"));
    let answer = m.edit(
        "add_outbuilding",
        json!({ "kind": "garage", "side": "east" }),
    );
    let told = answer.to_string();
    assert!(told.contains("the car goes into it"), "{told}");
    assert!(told.contains("taken away Parking bay"), "{told}");
    // The garage is the parking space of the house now, with a way of its own.
    let now = notes(&m);
    assert!(
        now.iter().any(|t| t.contains("Parking spaces: 1")),
        "{now:?}"
    );
    assert!(!now.iter().any(|t| t == "PARKING"), "{now:?}");
    let left = paving(&m);
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|a| *a < before[0] - 12.0), "{left:?}");

    // A terrace takes a part of the paving before the house, and the parking stays.
    let m = Model::of(plan);
    let answer = m.edit(
        "add_outbuilding",
        json!({ "kind": "terrace", "side": "south", "width": 4, "length": 3 }),
    );
    let told = answer["also"].to_string();
    assert!(told.contains("the paving is cut"), "{told}");
    // Of its 3 m two are on the lawn.
    near(paving(&m).iter().sum(), before[0] + 4.0 * 2.0);
    assert!(notes(&m).iter().any(|t| t == "PARKING"));
}

#[test]
fn a_garage_at_the_edge_of_the_plot_changes_within_its_place() {
    let m = Model::house();
    m.edit(
        "add_outbuilding",
        json!({ "kind": "garage", "side": "east" }),
    );
    let door = |m: &Model| -> Option<ObjectId> {
        let now = m.document.snapshot();
        let mut walls = beside(m, "Garage", types::WALL).into_iter();
        walls.find_map(|w| Some(spatial::children(&now, types::DOOR, w).first()?.id))
    };
    // The door for the car is deleted; the garage in its own size has it again.
    let gone = door(&m).unwrap();
    m.edit(
        "run_command",
        json!({ "command": "archbuilder.object.delete", "selection": [gone.to_string()] }),
    );
    assert_eq!(door(&m), None);
    let answer = m.edit("change_outbuilding", json!({ "height": 2.4 }));
    assert_eq!(answer["size"], "3 × 5.5 m");
    assert_eq!(answer["side"], "east");
    assert!(door(&m).is_some());
}

#[test]
fn a_second_wall_around_the_plot_is_not_built() {
    let m = Model::house();
    let north = json!({ "kind": "boundary_wall", "side": "north" });
    m.edit("add_outbuilding", north.clone());
    let why = m.refused("add_outbuilding", north);
    assert_eq!(why, "the wall around the plot stands already");
    // The other sides come to the one that stands.
    let all = json!({ "kind": "boundary_wall" });
    m.edit("add_outbuilding", all.clone());
    let why = m.refused("add_outbuilding", all);
    assert_eq!(why, "the wall around the plot stands already");
}

/// A bungalow with a storey put on it, and what the edit answered.
fn raised() -> (Model, Value) {
    static RAISED: OnceLock<(Snapshot, Value)> = OnceLock::new();
    let (snapshot, answer) = RAISED.get_or_init(|| {
        let m = Model::of(Model::generated(
            "A single storey house with 3 bedrooms, 90 m2",
        ));
        let answer = m.edit("add_storey", json!({ "copy_of": "Ground floor" }));
        (m.document.snapshot(), answer)
    });
    (Model::of(snapshot.clone()), answer.clone())
}

#[test]
fn a_storey_on_a_bungalow_comes_with_a_stair() {
    let (m, answer) = raised();
    assert_eq!(m.count(types::STAIR), 1);
    let told = answer.to_string();
    assert!(told.contains("the stair goes on up to Floor 1"), "{told}");
    assert!(!told.contains("no stair"), "{told}");
    // No space is large enough: a bedroom goes, on both storeys.
    assert!(told.contains("is now part of Hall 101"), "{told}");
    assert!(told.contains("is now part of Hall 201"), "{told}");
}

#[test]
fn outer_doors_that_become_windows_get_the_next_marks() {
    let (m, _) = raised();
    let now = m.document.snapshot();
    let windows = spatial::objects(&now, types::WINDOW);
    let marks: std::collections::BTreeSet<&str> = windows
        .iter()
        .map(|w| types::text(&w.values, 0).unwrap())
        .collect();
    assert_eq!(marks.len(), windows.len());
    let marked = |n: &&&str| n.len() == 4 && (n.starts_with("W1") || n.starts_with("W2"));
    assert_eq!(
        marks.iter().filter(marked).count(),
        marks.len(),
        "{marks:?}"
    );
}

#[test]
fn a_house_keeps_one_kitchen_and_one_living_room() {
    let (m, answer) = raised();
    let told = answer["notes"].to_string();
    assert!(told.contains("Kitchen 203 is now Study 203"), "{told}");
    let now = m.document.snapshot();
    let rooms: Vec<String> = spatial::objects(&now, types::ROOM)
        .iter()
        .filter_map(|r| types::text(&r.values, 0).map(str::to_owned))
        .collect();
    assert_eq!(rooms.iter().filter(|r| r.contains("Kitchen")).count(), 1);
    assert_eq!(rooms.iter().filter(|r| r.contains("Living")).count(), 1);
}

/// The parts of an outbuilding of a type.
fn beside(m: &Model, name: &str, key: &str) -> Vec<ObjectId> {
    let now = m.document.snapshot();
    let all = archbuilder_assist::outside::all(&now);
    let one = all.into_iter().find(|o| o.name == name);
    let parts = one.map(|o| o.parts).unwrap_or_default().into_iter();
    parts
        .filter(|p| spatial::type_of(&now, *p).as_deref() == Some(key))
        .collect()
}

#[test]
fn a_garage_has_a_way_into_the_house_and_the_wall_around_the_plot_has_gates() {
    let m = Model::house();
    let doors = m.count(types::DOOR);
    // The chains of the floor plan stay at the house.
    let farthest = || {
        let now = m.document.snapshot();
        spatial::objects(&now, types::PLAN_VIEW)
            .iter()
            .flat_map(|v| archbuilder_model::annotation::of_view(&now, v.id))
            .map(|e| e.annotation.offset.abs())
            .fold(0.0, f64::max)
    };
    let far = farthest();
    let answer = m.edit("add_outbuilding", json!({ "kind": "boundary_wall" }));
    assert!((farthest() - far).abs() < 1e-6, "{}", farthest());
    let gates = answer["gates"].as_array().map_or(0, Vec::len);
    // The drive is wider behind the street than at it; the path to the entrance is beside it.
    assert_eq!(gates, 2, "{answer:#}");
    assert_eq!(m.count(types::DOOR), doors + gates);

    // The type of a protected stair is taken where the document has it.
    let kind = spatial::objects(&m.document.snapshot(), types::DOOR_TYPE)[0].id;
    let fire = json!({ "type": kind.to_string(), "name": "Fire door 30 min" });
    let fire = m.run("archbuilder.type.duplicate", fire)["type"].clone();
    m.run(
        "archbuilder.type.set",
        json!({ "type": fire, "width": 1.0, "height": 2.1, "operation": "single_swing" }),
    );
    let yards = || {
        let now = m.document.snapshot();
        let view = spatial::objects(&now, types::PLAN_VIEW)
            .into_iter()
            .find(|v| types::text(&v.values, 0) == Some("Site plan"))
            .unwrap();
        archbuilder_model::annotation::of_view(&now, view.id)
            .into_iter()
            .filter(|e| e.annotation.kind == archbuilder_model::annotation::Kind::Dimension)
            .count()
    };
    let full = yards();
    let answer = m.edit("add_outbuilding", json!({ "kind": "garage" }));
    let told = answer["also"].to_string();
    assert!(told.contains(" into the garage"), "{told}");
    let host = |m: &Model, door: ObjectId| {
        let now = m.document.snapshot();
        spatial::get(&now, door).unwrap().header.owner.unwrap()
    };
    let walls = beside(&m, "Garage", types::WALL);
    let way = beside(&m, "Garage", types::DOOR);
    assert_eq!(way.len(), 1);
    assert!(!walls.contains(&host(&m, way[0])));
    let now = m.document.snapshot();
    let door = spatial::get(&now, way[0]).unwrap();
    let kind = archbuilder_model::element_type::type_id(
        archbuilder_model::element_type::TypeKind::Door,
        &door.values,
    );
    assert_eq!(json!(kind.map(|k| k.to_string())), fire);
    assert_eq!(m.count(types::DOOR), doors + gates + 2);

    // The garage ends at the plot line: the site plan has no distance to it there any more.
    assert_eq!(yards(), full - 1);

    // The kitchen keeps its furniture when the garage gets another size, and when it goes.
    assert!(beside(&m, "Garage", types::COMPONENT).is_empty());
    let pieces = m.count(types::COMPONENT);
    let longer = json!({ "outbuilding": "Garage", "length": 5.2 });
    m.edit("change_outbuilding", longer);
    assert_eq!(beside(&m, "Garage", types::DOOR).len(), 1);
    for name in ["Garage", "Boundary wall"] {
        let gone = json!({ "outbuilding": name, "remove": true });
        m.edit("change_outbuilding", gone);
    }
    assert_eq!(yards(), full);
    assert_eq!(m.count(types::COMPONENT), pieces);
    assert_eq!(m.count(types::DOOR), doors);
}

#[test]
fn a_terrace_and_a_pool_have_their_sizes_in_the_site_plan() {
    let m = Model::house();
    let lengths = || -> Vec<String> {
        let now = m.document.snapshot();
        let view = spatial::objects(&now, types::PLAN_VIEW)
            .into_iter()
            .find(|v| types::text(&v.values, 0) == Some("Site plan"))
            .unwrap();
        let mut out: Vec<String> = archbuilder_model::annotation::of_view(&now, view.id)
            .into_iter()
            .filter(|e| e.annotation.kind == archbuilder_model::annotation::Kind::Dimension)
            .map(|e| {
                let [a, b] = [0, 1].map(|k| e.annotation.anchors[k].at);
                format!("{:.3}", (a[0] - b[0]).hypot(a[1] - b[1]))
            })
            .collect();
        out.sort_unstable();
        out
    };
    let old = lengths();
    let terrace = json!({ "kind": "terrace", "side": "north", "width": 4.1, "length": 2.1 });
    m.edit("add_outbuilding", terrace);
    let pool = json!({ "kind": "pool", "width": 2.3, "length": 4.3 });
    m.edit("add_outbuilding", pool);
    let sizes = ["4.100", "2.100", "2.300", "4.300"];
    let count = |of: &str| lengths().iter().filter(|l| *l == of).count();
    assert_eq!(sizes.map(count), [1; 4], "{:?}", lengths());
    // They go along with the terrace.
    let out = json!({ "side": "north", "distance": 0.3 });
    m.edit("extend_building", out);
    assert_eq!(sizes.map(count), [1; 4], "{:?}", lengths());
    let back = json!({ "side": "north", "distance": -0.3 });
    m.edit("extend_building", back);
    for name in ["Terrace", "Pool"] {
        let gone = json!({ "outbuilding": name, "remove": true });
        m.edit("change_outbuilding", gone);
    }
    assert_eq!(lengths(), old);
}

#[test]
fn the_site_plan_names_what_stands_beside_the_house() {
    use archbuilder_model::annotation;
    let m = Model::house();
    let shown = || -> (Vec<String>, usize) {
        let now = m.document.snapshot();
        let view = spatial::objects(&now, types::PLAN_VIEW)
            .into_iter()
            .find(|v| types::text(&v.values, 0) == Some("Site plan"))
            .unwrap();
        let mut names: Vec<String> = annotation::of_view(&now, view.id)
            .into_iter()
            .filter_map(|e| e.annotation.text)
            .filter(|t| ["Pool", "Terrace", "Terrace 2"].contains(&t.as_str()))
            .collect();
        names.sort_unstable();
        let colored = archbuilder_model::graphics::read_elements(&view.values);
        let stands = |id| spatial::get(&now, id).is_some();
        (names, colored.iter().filter(|(e, _)| stands(*e)).count())
    };
    m.edit("add_outbuilding", json!({ "kind": "pool" }));
    let terrace = json!({ "kind": "terrace", "side": "north", "width": 4, "length": 2 });
    m.edit("add_outbuilding", terrace);
    assert_eq!(shown(), (vec!["Pool".to_owned(), "Terrace".to_owned()], 2));
    // A larger one keeps its name once, and one that goes takes it away.
    m.edit(
        "change_outbuilding",
        json!({ "outbuilding": "Terrace", "width": 4.6 }),
    );
    assert_eq!(shown(), (vec!["Pool".to_owned(), "Terrace".to_owned()], 2));
    m.edit(
        "change_outbuilding",
        json!({ "outbuilding": "Pool", "remove": true }),
    );
    assert_eq!(shown(), (vec!["Terrace".to_owned()], 1));
}

#[test]
fn a_garage_that_does_not_fit_is_refused_with_places_that_work() {
    let m = Model::house();
    let why = m.refused(
        "add_outbuilding",
        json!({ "kind": "garage", "width": 9, "length": 20 }),
    );
    let place = why.split("What fits: ").nth(1).unwrap();
    let mut input = json!({ "kind": "garage" });
    for part in place.split("; ").next().unwrap().split(", ") {
        let (key, value) = part.split_once(' ').unwrap();
        input[key] = value.parse().map_or(json!(value), |v: f64| json!(v));
    }
    m.edit("add_outbuilding", input);
}

#[test]
fn a_room_gets_a_little_more_inside_and_a_kept_neighbour_gives_nothing() {
    let m = Model::drawn();
    let (living, kitchen) = (m.area("Living room"), m.area("Kitchen"));
    let input = json!({ "room": "Living room", "keep": ["Kitchen"] });
    let answer = m.edit("resize_room", input);
    let more = m.area("Living room") / living - 1.0;
    assert!((0.03..0.17).contains(&more), "{more}: {answer:#}");
    near(m.area("Kitchen"), kitchen);
    let done = answer["done"].as_str().unwrap();
    assert!(done.starts_with("Hall 103 gave "), "{done}");

    let both = json!({ "room": "Living room", "add_area": 2, "keep": ["Kitchen", "Hall"] });
    let said = m.refused("resize_room", both);
    assert!(said.contains("keeps its size"), "{said}");
    let wall = |keep: Value| {
        json!({
            "between": ["Kitchen", "Living room"], "toward": "Kitchen", "distance": 0.3,
            "keep": keep,
        })
    };
    let said = m.refused("move_wall", wall(json!(["Kitchen"])));
    assert!(said.contains("keeps its size"), "{said}");
    let answer = m.edit("move_wall", wall(json!(["Living room"])));
    let done = answer["done"].as_str().unwrap();
    assert!(done.starts_with("Kitchen 102 gave "), "{done}");
}

#[test]
fn a_new_name_brings_the_furniture_of_its_use() {
    let m = Model::house();
    let name =
        |name: &str, keep: bool| json!({ "room": "Kitchen", "name": name, "keep_furniture": keep });
    let answer = m.edit("change_room", name("Treatment room", false));
    let told = answer["furniture"].to_string();
    for part in ["Washbasin", "Base cabinet", "Single bed"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert!(!told.contains("placed Bookshelf"), "{told}");
    let kept = json!({ "room": "Treatment room", "name": "Waiting area", "keep_furniture": true });
    assert!(m.edit("change_room", kept)["furniture"].is_null());
    // A store has no furniture of its own; the old one goes.
    let store = json!({ "room": "Waiting area", "name": "Storage" });
    let told = m.edit("change_room", store)["furniture"].to_string();
    assert!(
        told.contains("taken away") && !told.contains("placed"),
        "{told}"
    );
}

/// The figures of the first building.
fn facts(m: &Model) -> Value {
    m.ask(&[("model_overview", json!({}))]).0[0]
        .as_ref()
        .unwrap()["facts"][0]
        .clone()
}

#[test]
fn the_figures_are_those_of_the_model_before_and_after_an_edit() {
    let block = facts(&Model::apartments());
    let whole = &block["whole_building"];
    assert_eq!(whole["dwellings"], 4);
    assert_eq!(whole["rooms_by_kind"]["Kitchen"], 4);
    let storeys = block["by_storey"].as_array().unwrap();
    let sum: f64 = storeys
        .iter()
        .map(|s| s["gross_area_m2"].as_f64().unwrap())
        .sum();
    near(whole["gross_area_m2"].as_f64().unwrap(), sum);

    let m = Model::drawn();
    let now = facts(&m);
    assert_eq!(
        now["outer_size"],
        json!({ "east_west_m": 12.3, "north_south_m": 9.3 })
    );
    assert_eq!(now["entrance_side"], json!(["south"]));
    let rooms = now["by_storey"][0]["rooms"].to_string();
    let bedroom = format!("Bedroom 104: {:.2} m², windows east", m.area("Bedroom"));
    assert!(rooms.contains(&bedroom), "{rooms}");
    let net: f64 = ["Living room", "Kitchen", "Hall", "Bedroom", "Bathroom"]
        .iter()
        .map(|r| m.area(r))
        .sum();
    near(
        now["whole_building"]["net_area_of_rooms_m2"]
            .as_f64()
            .unwrap(),
        net,
    );
    let wider = json!({ "side": "south", "distance": 1 });
    let answer = m.edit("extend_building", wider);
    assert_eq!(answer["facts"][0], facts(&m));
    near(
        answer["facts"][0]["outer_size"]["north_south_m"]
            .as_f64()
            .unwrap(),
        10.3,
    );
}

#[test]
fn the_net_area_is_that_of_the_room_schedule() {
    let m = Model::drawn();
    let net = || facts(&m)["whole_building"]["net_area_of_rooms_m2"].as_f64();
    let whole = net().unwrap();
    m.run(
        "archbuilder.shaft.create",
        json!({
            "points": [[1.0, 6.0], [2.0, 6.0], [2.0, 7.0], [1.0, 7.0]],
            "base_offset": -0.5, "top_offset": 3.0,
        }),
    );
    let now = m.document.snapshot();
    let storey = spatial::objects(&now, types::STOREY)[0].id;
    let listed: f64 = room::of_storey(&now, storey)
        .iter()
        .filter_map(|r| room::net_area(&now, r))
        .sum();
    assert!((whole - listed - 1.0).abs() < 0.006, "{whole} {listed}");
    assert!((net().unwrap() - listed).abs() < 0.006);
}

#[test]
fn a_new_storey_says_how_one_gets_there() {
    let m = Model::house();
    let answer = m.edit("add_storey", json!({ "copy_of": "Floor 1" }));
    let told = answer["also"].to_string();
    assert!(
        told.contains("the stair goes on up to Floor 2: it starts on Floor 1 in "),
        "{told}"
    );
}

#[test]
fn an_extension_keeps_to_the_plot_and_says_what_is_left_of_the_setback() {
    let m = Model::house();
    let north = |distance: f64| json!({ "side": "north", "distance": distance });
    let said = m.refused("extend_building", north(40.0));
    assert!(said.contains("would leave the plot"), "{said}");
    let free: f64 = said
        .split("boundary ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let answer = m.edit("extend_building", north(free));
    let told = answer["also"].to_string();
    assert!(
        told.contains("the north side is now 0 m from the boundary"),
        "{told}"
    );
    assert!(
        answer["new_warnings"].to_string().contains("beyond_plot"),
        "{answer:#}"
    );
}

#[test]
fn a_wardrobe_in_front_of_a_door_is_refused_with_places_that_work() {
    let m = Model::drawn();
    let storey = spatial::objects(&m.document.snapshot(), types::STOREY)[0].id;
    let loaded = m.run(
        "archbuilder.family.load_library",
        json!({ "families": ["wardrobe"] }),
    );
    let place = |point: Value, rotation: Value| {
        json!({ "command": "archbuilder.component.place", "params": {
            "storey": storey.to_string(), "type": loaded["families"][0]["types"][0]["id"],
            "point": point, "rotation": rotation,
        } })
    };
    let at_door = place(json!([3.9, 2.0]), json!("90 deg"));
    let (answers, _) = m.ask_about("at 3.9, 2.0", &[("run_command", at_door.clone())]);
    let said = answers[0].as_ref().unwrap_err();
    assert!(said.contains("in front of the door"), "{said}");
    let works = said.split("What works there: point ").nth(1).unwrap();
    let (point, turn) = works.split_once(" with rotation \"").unwrap();
    let there = place(
        serde_json::from_str(point).unwrap(),
        json!(turn.split('"').next().unwrap()),
    );
    let calls = [("run_command", at_door), ("run_command", there)];
    let (answers, outcome) = m.ask_about("at 3.9, 2.0", &calls);
    assert!(answers[1].is_ok(), "{answers:#?}");
    assert_eq!(outcome.proposal.unwrap().items.len(), 1);
}

/// The devices of a storey by the English name of their family: where their middles are, and how
/// far that is from the nearest side of a room.
fn devices(m: &Model, storey: &str) -> Vec<(ObjectId, String, [f64; 2], f64)> {
    use archbuilder_model::family::library;
    use archbuilder_model::family::loaded::{self, Component};
    let s = m.document.snapshot();
    let storey = spatial::objects(&s, types::STOREY)
        .into_iter()
        .find(|o| types::text(&o.values, types::storey::NAME) == Some(storey))
        .unwrap()
        .id;
    let rooms = room::of_storey(&s, storey);
    let mut out = Vec::new();
    for c in spatial::children(&s, types::COMPONENT, storey) {
        let c = Component::of(&c).unwrap();
        let kind = loaded::family_types(&s)
            .into_iter()
            .find(|t| t.id == c.family_type)
            .unwrap();
        let family = loaded::Loaded::of(&spatial::get(&s, kind.family).unwrap()).unwrap();
        let Some((key, ..)) = library::FAMILIES
            .iter()
            .find(|f| f.1 == "services" && library::family_id(f.0) == family.family)
        else {
            continue;
        };
        let shape = loaded::outline(&s, &c);
        let middle = [0, 1].map(|i| {
            let all = shape.iter().map(|p| p[i]);
            (all.clone().fold(f64::MAX, f64::min) + all.fold(f64::MIN, f64::max)) / 2.0
        });
        let far = rooms
            .iter()
            .flat_map(|r| {
                let p = &r.footprint.polygon;
                p.iter().zip(p.iter().cycle().skip(1))
            })
            .map(|(a, b)| {
                let d = [b[0] - a[0], b[1] - a[1]];
                let t = ((middle[0] - a[0]) * d[0] + (middle[1] - a[1]) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]);
                let t = t.clamp(0.0, 1.0);
                (middle[0] - a[0] - d[0] * t).hypot(middle[1] - a[1] - d[1] * t)
            })
            .fold(f64::MAX, f64::min);
        out.push((c.id, (*key).to_owned(), middle, far));
    }
    out
}

/// Asserts that everything that hangs on walls does, that nothing electrical is off its circuit,
/// and that no more pipes end in the air than `open`.
fn all_hang(m: &Model, storey: &str, open: usize) {
    let s = m.document.snapshot();
    let fed: Vec<ObjectId> = archbuilder_model::circuit::all(&s)
        .into_iter()
        .flat_map(|c| c.loads)
        .collect();
    for (id, key, at, far) in devices(m, storey) {
        let most = match key.as_str() {
            "socket" | "light_switch" | "panel_board" => 0.1,
            "radiator" | "boiler" => 0.3,
            _ => f64::MAX,
        };
        assert!(far < most, "{key} at {at:?} is {far} m from a wall");
        if matches!(key.as_str(), "socket" | "light_switch" | "luminaire") {
            assert!(fed.contains(&id), "{key} at {at:?} is on no circuit");
        }
    }
    assert!(
        open_ends(m) <= open,
        "{} pipes end in the air",
        open_ends(m)
    );
}

fn open_ends(m: &Model) -> usize {
    use archbuilder_model::network::{Issue, Network};
    let found = Network::of(&m.document.snapshot()).check();
    found.iter().filter(|f| f.0 == Issue::OpenEnd).count()
}

#[test]
fn devices_follow_the_walls_that_go() {
    let m = Model::house();
    let open = open_ends(&m);
    all_hang(&m, "Ground floor", open);
    let answer = m.edit("merge_rooms", json!({ "room": "104", "with": "105" }));
    assert!(
        answer["also"].to_string().contains("hang on another wall"),
        "{answer:#}"
    );
    all_hang(&m, "Ground floor", open);
    // The boiler goes along with its pipes.
    let m = Model::apartments();
    let open = open_ends(&m);
    all_hang(&m, "Floor 1", open);
    for (room, more) in [("214", 4), ("215", 5)] {
        let m = Model::apartments();
        m.edit("resize_room", json!({ "room": room, "add_area": more }));
        all_hang(&m, "Floor 1", open);
    }
}

#[test]
fn a_new_room_gets_a_light_with_a_switch() {
    let m = Model::house();
    let lights = |m: &Model, key: &str| {
        devices(m, "Ground floor")
            .iter()
            .filter(|d| d.1 == key)
            .count()
    };
    let (lamps, switches) = (lights(&m, "luminaire"), lights(&m, "light_switch"));
    m.edit("split_room", json!({ "room": "105" }));
    assert_eq!(lights(&m, "luminaire"), lamps + 1);
    assert_eq!(lights(&m, "light_switch"), switches + 1);
    all_hang(&m, "Ground floor", usize::MAX);
}

#[test]
fn a_hall_keeps_a_way_and_a_narrower_one_is_told() {
    let m = Model::house();
    let answer = m.edit("resize_room", json!({ "room": "203", "add_area": 1.5 }));
    assert!(
        answer["also"].to_string().contains("Hall 201 is only"),
        "{answer:#}"
    );
    // Here the only place left for a door would be beside the steps of the stair.
    let m = Model::of(Model::generated("A bungalow with 3 bedrooms, 120 m2"));
    let why = m.refused("resize_room", json!({ "room": "206", "add_area": 4 }));
    assert!(why.contains("no way through"), "{why}");
}

#[test]
fn a_wardrobe_that_closes_a_hall_is_refused() {
    let m = Model::house();
    let s = m.document.snapshot();
    let storey = spatial::objects(&s, types::STOREY)[0].id;
    let loaded = m.run(
        "archbuilder.family.load_library",
        json!({ "families": ["wardrobe"] }),
    );
    let place = |point: Value, rotation: Value| {
        json!({ "command": "archbuilder.component.place", "params": {
            "storey": storey.to_string(), "type": loaded["families"][0]["types"][0]["id"],
            "point": point, "rotation": rotation,
        } })
    };
    // Between the wall of the toilet and the foot of the stair.
    let closing = place(json!([4.2, 2.4]), json!("0 deg"));
    let (answers, _) = m.ask_about("at 4.2, 2.4", &[("run_command", closing.clone())]);
    let said = answers[0].as_ref().unwrap_err();
    assert!(
        said.contains("m to pass in Hall 101; 0.9 m are needed"),
        "{said}"
    );
    let works = said.split("What works there: point ").nth(1).unwrap();
    let (point, turn) = works.split_once(" with rotation \"").unwrap();
    let there = place(
        serde_json::from_str(point).unwrap(),
        json!(turn.split('"').next().unwrap()),
    );
    let calls = [("run_command", closing), ("run_command", there)];
    let (answers, _) = m.ask_about("at 4.2, 2.4", &calls);
    assert!(answers[1].is_ok(), "{answers:#?}");
}

#[test]
fn the_way_to_a_side_door_goes_along_when_the_building_gets_longer() {
    let plan = Model::generated("A three storey office with 1200 m2");
    for (side, distance) in [("east", 1.0), ("west", 1.0), ("east", 3.0)] {
        let m = Model::of(plan.clone());
        let before_door = spatial::objects(&m.document.snapshot(), types::FLOOR)
            .iter()
            .filter(|f| !paved(&m.document.snapshot(), f))
            .filter_map(|f| {
                let floor = archbuilder_model::floor::Floor::from_values(&f.values)?;
                Some(floor.boundary_in(&m.document.snapshot())?.loops.concat())
            })
            .map(|l| {
                let of =
                    |k: usize, f: fn(f64, f64) -> f64, s: f64| l.iter().map(|p| p[k]).fold(s, f);
                let x = if side == "east" {
                    of(0, f64::max, f64::MIN) + distance + 0.5
                } else {
                    of(0, f64::min, f64::MAX) - distance - 0.5
                };
                let y = (of(1, f64::min, f64::MAX) + of(1, f64::max, f64::MIN)) / 2.0;
                [x, y]
            })
            .next()
            .unwrap();
        m.edit(
            "extend_building",
            json!({ "side": side, "distance": distance }),
        );
        if distance < 2.0 {
            let now = m.document.snapshot();
            let there = spatial::objects(&now, types::FLOOR).iter().any(|f| {
                let floor = archbuilder_model::floor::Floor::from_values(&f.values).unwrap();
                paved(&now, f) && floor.boundary_in(&now).unwrap().contains(before_door)
            });
            assert!(there, "no way to the door in the {side}");
        }
    }
}

#[test]
fn chains_of_a_facade_take_new_openings_in() {
    use archbuilder_model::annotation::Kind;
    let m = Model::house();
    let measured = |m: &Model| -> (BTreeSet<ObjectId>, usize) {
        let now = m.document.snapshot();
        let views = spatial::objects(&now, types::PLAN_VIEW);
        let all: Vec<_> = views
            .iter()
            .flat_map(|v| annotation::of_view(&now, v.id))
            .filter(|e| e.annotation.kind == Kind::Dimension)
            .collect();
        let objects = all.iter().flat_map(|e| &e.annotation.anchors);
        (objects.filter_map(|a| a.object).collect(), all.len())
    };
    let windows = |m: &Model| -> BTreeSet<ObjectId> {
        let all = spatial::objects(&m.document.snapshot(), types::WINDOW);
        all.iter().map(|o| o.id).collect()
    };
    let (old, (_, count)) = (windows(&m), measured(&m));
    m.edit(
        "edit_openings",
        json!({ "action": "add", "rooms": ["Living room"], "count": 1 }),
    );
    let (objects, now) = measured(&m);
    let new: Vec<ObjectId> = windows(&m).difference(&old).copied().collect();
    assert!(!new.is_empty() && new.iter().all(|w| objects.contains(w)));
    assert_eq!(now, count);
}

#[test]
fn chosen_rooms_are_furnished_without_a_model() {
    use archbuilder_assist::agent::furnishing::{LeftOut, choices, furnish, of_name};
    use archbuilder_assist::plan::Use;

    let m = Model::drawn();
    let snapshot = m.document.snapshot();
    let named = |name: &str| {
        let rooms = spatial::objects(&snapshot, types::ROOM);
        let text =
            |o: &arc_doc::Object| types::text(&o.values, types::room::NAME).map(str::to_owned);
        rooms
            .iter()
            .find(|o| text(o).as_deref() == Some(name))
            .unwrap()
            .id
    };
    let (bedroom, kitchen) = (named("Bedroom"), named("Kitchen"));
    let make = |rooms: &[(ObjectId, Option<Use>)]| {
        furnish(&m.registry, &snapshot, "en", 7, rooms, &Cancel::new()).unwrap()
    };
    // Another use than the name tells is taken.
    let (as_named, left) = make(&[(bedroom, of_name("Bedroom")), (kitchen, Some(Use::Kitchen))]);
    assert!(left.is_empty());
    let (as_office, _) = make(&[(bedroom, Some(Use::Office))]);
    let (as_named, as_office) = (as_named.unwrap(), as_office.unwrap());
    assert!(as_named.created > as_office.created && as_office.created > 0);
    // An empty room has nothing to take away.
    let (none, _) = make(&[(bedroom, None)]);
    assert!(none.is_none());
    let (_, left) = make(&[(kitchen, Some(Use::Stair))]);
    assert_eq!(left, [(kitchen, LeftOut::NoSpace)]);
    assert!(choices().contains(&Use::Classroom) && !choices().contains(&Use::Stair));
}
