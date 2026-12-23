//! Edits and questions without a model: sentences in Turkish and English, the calls they become,
//! what they change in a generated house, an apartment block and a drawn building, and what is
//! asked back.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use arc_base::{Cancel, ObjectId};
use arc_command::Registry;
use arc_doc::Snapshot;
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::offline::{edit_without_model, what_can_be_asked};
use archbuilder_assist::agent::sentence::brief_from_text;
use archbuilder_assist::agent::{
    ApplyOptions, Conversation, Event, Outcome, Proposal, Reach, Task, apply, run_tools,
};
use archbuilder_model::insert::Insert;
use archbuilder_model::{room, spatial, types};
use serde_json::{Value, json};

mod common;

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| archbuilder_commands::registry().unwrap())
}

fn generated(text: &str, language: &str) -> Snapshot {
    let empty = Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap()));
    let brief = brief_from_text(text, language);
    from_brief(
        registry(),
        &empty,
        &brief,
        language,
        5,
        &Cancel::new(),
        None,
    )
    .unwrap()
    .preview
    .unwrap()
}

/// Two storeys: hall, toilet, living room, study and kitchen below, bedrooms above.
fn house() -> &'static Snapshot {
    static MODEL: OnceLock<Snapshot> = OnceLock::new();
    MODEL.get_or_init(|| generated("3 yatak odalı iki katlı ev", "tr"))
}

fn block() -> &'static Snapshot {
    static MODEL: OnceLock<Snapshot> = OnceLock::new();
    MODEL.get_or_init(|| generated("A 2 storey apartment building with 4 units", "en"))
}

/// A living room and a bedroom side by side, 4.5 m wide each, drawn wall by wall.
fn drawn() -> &'static Snapshot {
    static MODEL: OnceLock<Snapshot> = OnceLock::new();
    MODEL.get_or_init(|| common::drawn().document.snapshot())
}

/// A house drawn by hand, the same on every machine: living room, kitchen, hall and study below,
/// bedrooms, hall and bathroom above.
fn plain_house() -> &'static Snapshot {
    static MODEL: OnceLock<Snapshot> = OnceLock::new();
    MODEL.get_or_init(|| {
        let env = common::env();
        env.call("archbuilder.project.new", json!({}));
        let lines = [
            ([0.0, 0.0], [12.0, 0.0]),
            ([12.0, 0.0], [12.0, 8.0]),
            ([12.0, 8.0], [0.0, 8.0]),
            ([0.0, 8.0], [0.0, 0.0]),
            ([6.0, 0.0], [6.0, 8.0]),
            ([0.0, 4.4], [6.0, 4.4]),
            ([6.0, 4.0], [12.0, 4.0]),
        ];
        let walls: Vec<Value> = lines
            .iter()
            .map(|(a, b)| {
                let params = json!({ "start": a, "end": b, "thickness": 0.2, "height": 3.0 });
                env.call("archbuilder.wall.create", params)["wall"].clone()
            })
            .collect();
        for (kind, wall, distance, width) in [
            ("door", 0, 9.0, 1.0),
            ("window", 0, 1.5, 1.2),
            ("window", 0, 4.0, 1.5),
            ("window", 1, 6.0, 1.2),
            ("window", 2, 9.0, 1.2),
            ("door", 4, 2.0, 0.9),
            ("door", 5, 2.0, 0.8),
            ("door", 6, 2.0, 0.8),
        ] {
            let at = json!({ "wall": walls[wall], "distance": distance, "width": width });
            env.call(&format!("archbuilder.{kind}.place"), at);
        }
        for (name, point) in [
            ("Salon", [3.0, 2.0]),
            ("Mutfak", [3.0, 6.0]),
            ("Hol", [9.0, 2.0]),
            ("Çalışma odası", [9.0, 6.0]),
        ] {
            env.call(
                "archbuilder.room.place",
                json!({ "points": [point], "name": name }),
            );
        }
        env.call("archbuilder.floor.create", json!({ "walls": walls[..4] }));
        env.call(
            "archbuilder.roof.create",
            json!({
                "points": [[0.0, 0.0], [12.0, 0.0], [12.0, 8.0], [0.0, 8.0]],
                "slope": "30 deg", "overhang": 0.4, "base_offset": 3.0,
            }),
        );
        let snapshot = env.document.snapshot();
        let ground = spatial::children(
            &snapshot,
            types::ROOM,
            spatial::objects(&snapshot, types::STOREY)[0].id,
        );
        assert_eq!(ground.len(), 4);
        let storey = types::text(&spatial::objects(&snapshot, types::STOREY)[0].values, 0)
            .unwrap()
            .to_owned();
        let calls = [
            ("add_storey", json!({ "copy_of": storey, "name": "1. kat" })),
            (
                "change_room",
                json!({ "storey": "1. kat", "room": "201", "name": "Ebeveyn yatak odası" }),
            ),
            (
                "change_room",
                json!({ "storey": "1. kat", "room": "202", "name": "Yatak odası 2" }),
            ),
            (
                "change_room",
                json!({ "storey": "1. kat", "room": "204", "name": "Banyo" }),
            ),
        ]
        .map(|(name, input)| (name.to_owned(), input));
        let task = Task {
            text: "",
            snapshot: &snapshot,
            selection: &[],
            reach: Reach::default(),
            language: "tr",
            seed: 3,
            earlier: None,
        };
        let (answers, outcome) = run_tools(registry(), &task, &calls, &Cancel::new()).unwrap();
        assert!(answers.iter().all(Result::is_ok), "{answers:?}");
        outcome.preview.unwrap()
    })
}

/// A conversation on one document.
struct Talk {
    snapshot: &'static Snapshot,
    selection: Vec<ObjectId>,
    conversation: Conversation,
    proposal: Option<Proposal>,
    language: &'static str,
    calls: String,
}

impl Talk {
    fn new(snapshot: &'static Snapshot) -> Self {
        Self {
            snapshot,
            selection: Vec::new(),
            conversation: Conversation::default(),
            proposal: None,
            language: "tr",
            calls: String::new(),
        }
    }

    fn say(&mut self, text: &str) -> Option<Outcome> {
        let mut calls = String::new();
        let shown = self.snapshot;
        let mut on = |event: Event| {
            if let Event::Tool { name, input } = event {
                write!(calls, "{name}{}; ", written(shown, &input)).unwrap();
            }
        };
        let task = Task {
            text,
            snapshot: self.snapshot,
            selection: &self.selection,
            reach: Reach::default(),
            language: self.language,
            seed: 3,
            earlier: self.proposal.as_ref(),
        };
        let done = edit_without_model(
            registry(),
            &mut self.conversation,
            &task,
            &Cancel::new(),
            &mut on,
        )
        .unwrap();
        self.calls = calls.trim_end_matches("; ").to_owned();
        if let Some(outcome) = &done {
            self.proposal.clone_from(&outcome.proposal);
        }
        done
    }
}

/// The input of a call with names in place of identifiers.
fn written(snapshot: &Snapshot, input: &Value) -> String {
    match input {
        Value::Object(map) => {
            let all: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{k}: {}", written(snapshot, v)))
                .collect();
            format!(" {{{}}}", all.join(", "))
        }
        Value::Array(list) => {
            let all: Vec<String> = list.iter().map(|v| written(snapshot, v)).collect();
            format!("[{}]", all.join(", "))
        }
        Value::String(text) => {
            let object = text.parse().ok().and_then(|id| spatial::get(snapshot, id));
            object.map_or_else(
                || {
                    let new = text.parse::<ObjectId>().is_ok();
                    if new { "new".to_owned() } else { text.clone() }
                },
                |o| {
                    let name = types::text(&o.values, 0).unwrap_or("?").to_owned();
                    let number = (spatial::type_of(snapshot, o.id).as_deref() == Some(types::ROOM))
                        .then(|| types::text(&o.values, types::room::NUMBER))
                        .flatten();
                    number.map_or(name.clone(), |n| format!("{name} {n}"))
                },
            )
        }
        other => other.to_string(),
    }
}

/// Sentences and the calls they become in the drawn house.
const EDITS: &[(&str, &str)] = &[
    (
        "Kuzey cephesini 1 metre dışarı al",
        "extend_building {distance: 1.0, side: north}",
    ),
    (
        "güney cephesini 50 cm içeri çek",
        "extend_building {distance: -0.5, side: south}",
    ),
    (
        "move the north facade out by 1 m",
        "extend_building {distance: 1.0, side: north}",
    ),
    (
        "binayı doğuya 2 metre uzat",
        "extend_building {distance: 2.0, side: east}",
    ),
    (
        "mutfağı 1 m2 büyüt ve kuzey cephesini 1 metre dışarı al",
        "resize_room {add_area: 1.0, room: Mutfak 102}; extend_building {distance: 1.0, side: north}",
    ),
    (
        "Mutfak hariç bütün kapıları 90 cm yap",
        "edit_openings {action: change, kind: door, openings: [Door 1, Door 2, Door 4, Door 6, Door 7, Door 8], width: 0.9}",
    ),
    (
        "mutfak ve salon hariç bütün kapıları 90 cm yap",
        "edit_openings {action: change, kind: door, openings: [Door 1, Door 4, Door 6, Door 7, Door 8], width: 0.9}",
    ),
    (
        "zemin katta mutfak hariç bütün kapıları 90 cm yap",
        "edit_openings {action: change, kind: door, openings: [Door 1, Door 2, Door 4], width: 0.9}",
    ),
    (
        "Bütün kapıları 90 cm yap ama mutfak hariç",
        "edit_openings {action: change, kind: door, openings: [Door 1, Door 2, Door 4, Door 6, Door 7, Door 8], width: 0.9}",
    ),
    (
        "zemin kat hariç bütün pencereleri 1 m yap",
        "edit_openings {action: change, kind: window, openings: [Window 5, Window 6, Window 9, Window 7, Window 8], width: 1.0}",
    ),
    (
        "make all windows except the living room and the study 1 m wide",
        "edit_openings {action: change, kind: window, openings: [Window 4, Window 5, Window 6, Window 9, Window 7, Window 8], width: 1.0}",
    ),
    (
        "mutfak hariç dış duvarları Generic 200 yap",
        "change_walls {type: Generic 200, walls: [Wall 1, Wall 1, Wall 2, Wall 2, Wall 4, Wall 6]}",
    ),
    (
        "salon hariç zemin kattaki bütün odaları döşe",
        "furnish_rooms {clear: false, rooms: [Mutfak 102, Hol 103, Çalışma odası 104]}",
    ),
    ("merdiven ekle", "edit_stairs {action: add, kind: stair}"),
    (
        "add a staircase to the hall on the ground floor",
        "edit_stairs {action: add, building: Building, kind: stair, room: Hol 103}",
    ),
    ("asansör ekle", "edit_stairs {action: add, kind: elevator}"),
    (
        "merdiveni batıya taşı",
        "edit_stairs {action: move, kind: stair, side: west}",
    ),
    (
        "move the stairs 50 cm to the west",
        "edit_stairs {action: move, distance: 0.5, kind: stair, side: west}",
    ),
    (
        "asansörü salona getir",
        "edit_stairs {action: move, kind: elevator, room: Salon 101}",
    ),
    (
        "remove the elevator",
        "edit_stairs {action: remove, kind: elevator}",
    ),
    (
        "kapıları ve pencereleri 10 cm genişlet",
        "edit_openings {action: change, kind: door, openings: [Door 3, Door 4, Door 6, Door 8], width: 0.9}; edit_openings {action: change, kind: door, openings: [Door 2, Door 7], width: 1.0}; edit_openings {action: change, kind: door, openings: [Door 1], width: 1.1}; edit_openings {action: change, kind: window, openings: [Window 9], width: 1.1}; edit_openings {action: change, kind: window, openings: [Window 1, Window 3, Window 4, Window 5, Window 7, Window 8], width: 1.3}; edit_openings {action: change, kind: window, openings: [Window 2, Window 6], width: 1.6}",
    ),
    (
        "salonun ve mutfağın pencerelerini 20 cm genişlet",
        "edit_openings {action: change, kind: window, openings: [Window 1, Window 4], width: 1.4}; edit_openings {action: change, kind: window, openings: [Window 2], width: 1.7}",
    ),
    (
        "widen the windows of the kitchen and the study by 20 cm",
        "edit_openings {action: change, kind: window, openings: [Window 3, Window 4], width: 1.4}",
    ),
    (
        "salonu büyüt mutfağı küçült",
        "resize_room {add_area: 3.5, room: Salon 101}; resize_room {add_area: -2.5, room: Mutfak 102}",
    ),
    (
        "salonun duvarlarını Generic 200 yap",
        "change_walls {type: Generic 200, walls: [Wall 1, Wall 4, Wall 6, Wall 5]}",
    ),
    (
        "salonun güney duvarını Generic 200 yap",
        "change_walls {type: Generic 200, walls: [Wall 1]}",
    ),
    (
        "salonun pencerelerini 30 cm doğuya kaydır",
        "run_command {command: archbuilder.modify.move, params:  {displacement: [0.3, 0.0], objects: [Window 1, Window 2]}}",
    ),
    (
        "salona büyük bir pencere ekle",
        "edit_openings {action: add, kind: window, rooms: [Salon 101]}",
    ),
    (
        "move the door between the living room and the hall 20 cm north",
        "run_command {command: archbuilder.modify.move, params:  {displacement: [0.0, 0.2], objects: [Door 2]}}",
    ),
    (
        "salonu ikiye böl ve yeni odanın adını Kütüphane yap",
        "split_room {room: Salon 101}; change_room {name: Kütüphane, room: new}",
    ),
    (
        "mutfağı 1 m2 büyüt ve adını Salon yap",
        "resize_room {add_area: 1.0, room: Mutfak 102}; change_room {name: Salon, room: Mutfak 102}",
    ),
    (
        "merge the kitchen and the living room and call it Studio",
        "merge_rooms {room: Mutfak 102, with: Salon 101}; change_room {name: Studio, room: Mutfak 102}",
    ),
    (
        "mutfağı 3 metrekare büyüt",
        "resize_room {add_area: 3.0, room: Mutfak 102}",
    ),
    (
        "mutfagi 3 metrekare buyut",
        "resize_room {add_area: 3.0, room: Mutfak 102}",
    ),
    (
        "MUTFAĞI 3 M2 BÜYÜT",
        "resize_room {add_area: 3.0, room: Mutfak 102}",
    ),
    (
        "Lütfen mutfağı üç metrekare büyütür müsün?",
        "resize_room {add_area: 3.0, room: Mutfak 102}",
    ),
    (
        "mutfağı %20 büyüt",
        "resize_room {add_area: 3.944, room: Mutfak 102}",
    ),
    (
        "mutfağı yüzde yirmi küçült",
        "resize_room {add_area: -3.944, room: Mutfak 102}",
    ),
    (
        "salonu 25 metrekareye çıkar",
        "resize_room {area: 25.0, room: Salon 101}",
    ),
    (
        "Salonu 50 cm genişlet",
        "resize_room {room: Salon 101, width: 6.3}",
    ),
    (
        "salonun genişliğini 5,5 metre yap",
        "resize_room {room: Salon 101, width: 5.5}",
    ),
    (
        "mutfağın derinliğini 40 santim artır",
        "resize_room {depth: 3.8, room: Mutfak 102}",
    ),
    (
        "make the kitchen 3 square meters larger",
        "resize_room {add_area: 3.0, room: Mutfak 102}",
    ),
    (
        "reduce the living room by 2 m²",
        "resize_room {add_area: -2.0, room: Salon 101}",
    ),
    (
        "make the kitchen 5 m wide",
        "resize_room {room: Mutfak 102, width: 5.0}",
    ),
    (
        "increase the area of the study to 25 m2",
        "resize_room {area: 25.0, room: Çalışma odası 104}",
    ),
    (
        "make room 103 2 m² smaller",
        "resize_room {add_area: -2.0, room: Hol 103}",
    ),
    (
        "yatak odası 2 bir metrekare küçülsün",
        "resize_room {add_area: -1.0, room: Yatak odası 2 202}",
    ),
    ("salonu ikiye böl", "split_room {room: Salon 101}"),
    (
        "salondan 8 metrekarelik bir kiler ayır",
        "split_room {area: 8.0, name: Kiler, room: Salon 101, use: storage}",
    ),
    (
        "split the living room into two",
        "split_room {room: Salon 101}",
    ),
    (
        "mutfak ile salonu birleştir",
        "merge_rooms {room: Mutfak 102, with: Salon 101}",
    ),
    (
        "merge the kitchen with the living room",
        "merge_rooms {room: Mutfak 102, with: Salon 101}",
    ),
    (
        "zemin kattaki çalışma odasını yatak odasına çevir",
        "change_room {name: Yatak odası, room: Çalışma odası 104, use: bedroom}",
    ),
    (
        "banyoyu misafir odası yap",
        "change_room {name: Misafir odası, room: Banyo 204, use: guest_room}",
    ),
    (
        "çalışma odasını yemek odası yap",
        "change_room {name: Yemek odası, room: Çalışma odası 104, use: living}",
    ),
    (
        "turn the study into a bedroom",
        "change_room {name: Bedroom, room: Çalışma odası 104, use: bedroom}",
    ),
    (
        "Mutfağın adını \"Açık mutfak\" yap",
        "change_room {name: Açık mutfak, room: Mutfak 102}",
    ),
    (
        "rename the kitchen to Open kitchen",
        "change_room {name: Open kitchen, room: Mutfak 102}",
    ),
    (
        "mutfak ile hol arasına kapı ekle",
        "connect_rooms {kind: door, room: Mutfak 102, with: Hol 103}",
    ),
    (
        "mutfak ile hol arasina surgulu kapi ekle",
        "connect_rooms {kind: sliding_door, room: Mutfak 102, with: Hol 103}",
    ),
    (
        "put a double door between the kitchen and the living room",
        "connect_rooms {kind: double_door, room: Mutfak 102, with: Salon 101}",
    ),
    (
        "mutfaktan dışarıya kapı aç",
        "connect_rooms {kind: door, room: Mutfak 102, with: outside}",
    ),
    (
        "salonu döşe",
        "furnish_rooms {clear: false, rooms: [Salon 101]}",
    ),
    (
        "salona gardırop koy",
        "edit_furniture {action: add, piece: wardrobe, room: Salon 101}",
    ),
    (
        "salona iki sandalye ekle",
        "edit_furniture {action: add, piece: chair, room: Salon 101}; edit_furniture {action: add, piece: chair, room: Salon 101}",
    ),
    (
        "salonun batı duvarına kitaplık koy",
        "edit_furniture {action: add, piece: bookshelf, room: Salon 101, side: west}",
    ),
    (
        "çalışma odasına çalışma masası ve salona yatak ekle",
        "edit_furniture {action: add, piece: desk, room: Çalışma odası 104}; edit_furniture {action: add, piece: bed, room: Salon 101}",
    ),
    (
        "put a desk in the study and a sofa in the living room",
        "edit_furniture {action: add, piece: desk, room: Çalışma odası 104}; edit_furniture {action: add, piece: sofa, room: Salon 101}",
    ),
    (
        "clear the furniture of the living room",
        "furnish_rooms {clear: true, rooms: [Salon 101]}",
    ),
    (
        "mutfak ile salon arasındaki duvarı 30 cm salona doğru kaydır",
        "move_wall {between: [Mutfak 102, Salon 101], distance: 0.3, toward: Salon 101}",
    ),
    (
        "move the wall between the kitchen and the living room 30 cm north",
        "move_wall {between: [Mutfak 102, Salon 101], distance: 0.3, toward: north}",
    ),
    (
        "mutfak ile salon arasındaki duvarı sil",
        "merge_rooms {room: Mutfak 102, with: Salon 101}",
    ),
    (
        "salona güneyde bir pencere ekle",
        "edit_openings {action: add, kind: window, rooms: [Salon 101], side: south}",
    ),
    (
        "add 2 windows to the kitchen",
        "edit_openings {action: add, count: 2, kind: window, rooms: [Mutfak 102]}",
    ),
    (
        "salonun pencerelerini sil",
        "edit_openings {action: remove, kind: window, openings: [Window 1, Window 2]}",
    ),
    (
        "remove the windows on the south side",
        "edit_openings {action: remove, kind: window, openings: [Window 1, Window 2, Window 5, Window 6, Window 9]}",
    ),
    (
        "güney cephedeki pencereleri 1,8 m genişliğinde yap",
        "edit_openings {action: change, kind: window, openings: [Window 1, Window 2, Window 5, Window 6, Window 9], width: 1.8}",
    ),
    (
        "güney pencerelerini genişlet",
        "edit_openings {action: change, kind: window, openings: [Window 9], width: 1.3}; edit_openings {action: change, kind: window, openings: [Window 1, Window 5], width: 1.5}; edit_openings {action: change, kind: window, openings: [Window 2, Window 6], width: 1.8}",
    ),
    (
        "make all windows 1.4 m high",
        "edit_openings {action: change, height: 1.4, kind: window, openings: [Window 1, Window 2, Window 3, Window 4, Window 5, Window 6, Window 9, Window 7, Window 8]}",
    ),
    (
        "tüm pencereleri 20 cm genişlet",
        "edit_openings {action: change, kind: window, openings: [Window 9], width: 1.2}; edit_openings {action: change, kind: window, openings: [Window 1, Window 3, Window 4, Window 5, Window 7, Window 8], width: 1.4}; edit_openings {action: change, kind: window, openings: [Window 2, Window 6], width: 1.7}",
    ),
    (
        "butun kapilari 90 cm yap",
        "edit_openings {action: change, kind: door, openings: [Door 1, Door 3, Door 2, Door 4, Door 6, Door 7, Door 8], width: 0.9}",
    ),
    (
        "zemin kattaki kapıları 1 m yap",
        "edit_openings {action: change, kind: door, openings: [Door 1, Door 3, Door 2, Door 4], width: 1.0}",
    ),
    (
        "raise the sill of the living room windows by 10 cm",
        "edit_openings {action: change, kind: window, openings: [Window 1, Window 2], sill: 1.0}",
    ),
    (
        "salonun pencerelerinin denizliğini 40 cm yap",
        "edit_openings {action: change, kind: window, openings: [Window 1, Window 2], sill: 0.4}",
    ),
    (
        "En üst kat gibi bir kat ekle",
        "add_storey {copy_of: 1. kat}",
    ),
    (
        "zemin kat gibi iki kat daha ekle",
        "add_storey {copy_of: Ground Floor, count: 2}",
    ),
    (
        "add a storey like the top one",
        "add_storey {copy_of: 1. kat}",
    ),
    ("en üst katı kopyala", "add_storey {copy_of: 1. kat}"),
    ("zemin katı kopyala", "add_storey {copy_of: Ground Floor}"),
    ("copy the top floor", "add_storey {copy_of: 1. kat}"),
    ("üst katı sil", "remove_storey {storey: 1. kat}"),
    ("delete the top floor", "remove_storey {storey: 1. kat}"),
    (
        "zemin katın yüksekliğini 3,2 metre yap",
        "set_storey_height {height: 3.2, storey: Ground Floor}",
    ),
    (
        "raise the ground floor by 20 cm",
        "set_storey_height {height: 3.2, storey: Ground Floor}",
    ),
    ("çatıyı beşik çatı yap", "replace_roof {shape: gable}"),
    ("make the roof flat", "replace_roof {shape: flat}"),
    (
        "cati egimini 35 derece yap",
        "replace_roof {pitch: 35.0, shape: hip}",
    ),
    (
        "ebeveyn yatak odasına balkon ekle",
        "add_balcony {rooms: [Ebeveyn yatak odası 201]}",
    ),
    (
        "add a 3 m wide balcony to the master bedroom",
        "add_balcony {rooms: [Ebeveyn yatak odası 201], width: 3.0}",
    ),
    (
        "evi güneye 2 metre uzat",
        "extend_building {distance: 2.0, side: south}",
    ),
    (
        "extend the house 1 m to the east",
        "extend_building {distance: 1.0, side: east}",
    ),
    (
        "binayı doğudan 1 m kısalt",
        "extend_building {distance: -1.0, side: east}",
    ),
    (
        "projeyi tamamla",
        "complete_project {parts: [site, structure, services, drawings], rules: tr}",
    ),
    (
        "otopark ekle",
        "complete_project {parts: [site], rules: tr}",
    ),
    (
        "complete the drawings",
        "complete_project {parts: [drawings], rules: default}",
    ),
    (
        "taşıyıcı sistemi ve tesisatı ekle",
        "complete_project {parts: [structure, services], rules: tr}",
    ),
    (
        "mutfağı 1 m2 büyüt ve salonun pencerelerini sil, sonra çatıyı düz yap",
        "resize_room {add_area: 1.0, room: Mutfak 102}; edit_openings {action: remove, kind: window, openings: [Window 1, Window 2]}; replace_roof {shape: flat}",
    ),
    (
        "make the kitchen 1 m² larger, delete the windows of the study and then complete the drawings",
        "resize_room {add_area: 1.0, room: Mutfak 102}; edit_openings {action: remove, kind: window, openings: [Window 3]}; complete_project {parts: [drawings], rules: default}",
    ),
    (
        "dış duvarları Generic 200 yap",
        "change_walls {type: Generic 200, which: exterior}",
    ),
    (
        "make the interior walls Interior partition 100",
        "change_walls {type: Interior partition 100, which: interior}",
    ),
    (
        "Salon 101'in pencerelerine 10 cm denizlik ekle",
        "edit_openings {action: change, kind: window, openings: [Window 1, Window 2], sill: 1.0}",
    ),
    (
        "102 numaralı odayı 2 m2 büyüt",
        "resize_room {add_area: 2.0, room: Mutfak 102}",
    ),
    (
        "salonun doğu duvarını 30 cm dışarı it",
        "resize_room {distance: 0.3, room: Salon 101, side: east}",
    ),
    (
        "hol ile çalışma odası arasındaki kapıyı 1 m yap",
        "edit_openings {action: change, kind: door, openings: [Door 4], width: 1.0}",
    ),
    (
        "üst kattaki tüm odaları döşe",
        "furnish_rooms {clear: false, storey: 1. kat}",
    ),
    (
        "üst katı 3,4 metreye yükselt",
        "set_storey_height {height: 3.4, storey: 1. kat}",
    ),
    (
        "steepen the roof to 40 degrees",
        "replace_roof {pitch: 40.0, shape: hip}",
    ),
    (
        "binayı 4 katlı yap",
        "add_storey {copy_of: 1. kat, count: 2}",
    ),
    (
        "make a flat roof with a 60 cm overhang",
        "replace_roof {overhang: 0.6, shape: flat}",
    ),
    (
        "salona sabit pencere ekle",
        "edit_openings {action: add, kind: window, operation: fixed, rooms: [Salon 101]}",
    ),
    (
        "mutfağın penceresini sürgülü yap",
        "edit_openings {action: change, kind: window, openings: [Window 4], operation: sliding}",
    ),
    (
        "Çalışma Odası'nın alanını 2 metrekare azalt",
        "resize_room {add_area: -2.0, room: Çalışma odası 104}",
    ),
    // As a colleague writes them: long, polite, with a reason and with slips.
    (
        "Merhaba, mutfak biraz dar kalmış, acaba 2 metrekare kadar büyütebilir misin lütfen?",
        "resize_room {add_area: 2.0, room: Mutfak 102}",
    ),
    (
        "Müşteri kat yüksekliğini az bulmuş, zemin katı 3,30 m yapabilir miyiz?",
        "set_storey_height {height: 3.3, storey: Ground Floor}",
    ),
    (
        "Ebeveyn yatak odasına güneye bakan bir balkon ekleyebilir misin acaba, 3 metre genişliğinde olsun",
        "add_balcony {rooms: [Ebeveyn yatak odası 201], side: south, width: 3.0}",
    ),
    (
        "mutfağa bir pencere ekle, 90 cm genişliğinde olsun",
        "edit_openings {action: add, kind: window, rooms: [Mutfak 102], width: 0.9}",
    ),
    (
        "yatak odası 2'yi 1 metrekare küçültüp banyoya verelim",
        "resize_room {add_area: -1.0, room: Yatak odası 2 202}",
    ),
    (
        "büyük, sabit bir pencere ekle salona",
        "edit_openings {action: add, kind: window, operation: fixed, rooms: [Salon 101]}",
    ),
    (
        "mutfağı çalışma odası yap ve adını Ofis koy",
        "change_room {name: Çalışma odası, room: Mutfak 102, use: office}; change_room {name: Ofis, room: Mutfak 102}",
    ),
    ("salonu ortadan ikiye böl", "split_room {room: Salon 101}"),
    (
        "mutfagi 2 metrekare buyutebilirmisin",
        "resize_room {add_area: 2.0, room: Mutfak 102}",
    ),
    (
        "Lütfen salonun güney cephesindeki pencerelerini 20 cm genişletir misin, bir de denizliklerini 50 cm yap",
        "edit_openings {action: change, kind: window, openings: [Window 1], width: 1.4}; edit_openings {action: change, kind: window, openings: [Window 2], width: 1.7}; edit_openings {action: change, kind: window, openings: [Window 1, Window 2], sill: 0.5}",
    ),
    (
        "Rica etsem üst kattaki banyoyu yarım metre genişletebilir misiniz?",
        "resize_room {room: Banyo 204, width: 6.3}",
    ),
    (
        "Çalışma odasını misafir odasına çevirelim, adını da \"Konuk\" koyalım",
        "change_room {name: Misafir odası, room: Çalışma odası 104, use: guest_room}; change_room {name: Konuk, room: Çalışma odası 104}",
    ),
    (
        "bir de mutfakla salon arasındaki duvarı kaldırıp açık mutfak yapalım",
        "merge_rooms {room: Mutfak 102, with: Salon 101}; change_room {name: Açık mutfak, room: Mutfak 102, use: kitchen}",
    ),
    (
        "Evi güneye doğru 1,5 metre uzatsak nasıl olur?",
        "extend_building {distance: 1.5, side: south}",
    ),
    (
        "Zahmet olmazsa çatıyı kırma çatıdan beşik çatıya çevirip eğimini 35 dereceye getirir misin",
        "replace_roof {shape: gable}; replace_roof {pitch: 35.0, shape: gable}",
    ),
    (
        "Tüm iç kapıları 90 cm yapalım lütfen, dış kapı 110 cm olsun",
        "edit_openings {action: change, kind: door, openings: [Door 3, Door 2, Door 4, Door 6, Door 7, Door 8], width: 0.9}; edit_openings {action: change, kind: door, openings: [Door 1], width: 1.1}",
    ),
    (
        "salona doğudan bi pencere daha acalım, 150 cm genişliğinde",
        "edit_openings {action: add, kind: window, rooms: [Salon 101], side: east, width: 1.5}",
    ),
    (
        "Could you please make the kitchen about 2 square metres bigger and move the living room windows 30 cm to the east?",
        "resize_room {add_area: 2.0, room: Mutfak 102}; run_command {command: archbuilder.modify.move, params:  {displacement: [0.3, 0.0], objects: [Window 1, Window 2]}}",
    ),
    (
        "Hi, the client would like a door between the living room and the study, please",
        "connect_rooms {kind: door, room: Salon 101, with: Çalışma odası 104}",
    ),
    (
        "Would it be possible to add another storey like the top one, and then make the roof flat?",
        "add_storey {copy_of: 1. kat}; replace_roof {shape: flat}",
    ),
    (
        "I think the study is too small, please enlarge it by 1.5 m²",
        "resize_room {add_area: 1.5, room: Çalışma odası 104}",
    ),
    (
        "Please widen all the windows on the south facade by 20 cm, thanks",
        "edit_openings {action: change, kind: window, openings: [Window 9], width: 1.2}; edit_openings {action: change, kind: window, openings: [Window 1, Window 5], width: 1.4}; edit_openings {action: change, kind: window, openings: [Window 2, Window 6], width: 1.7}",
    ),
    (
        "Salonla mutfak arasına sürgülü bir kapı koyalım lütfen",
        "connect_rooms {kind: sliding_door, room: Salon 101, with: Mutfak 102}",
    ),
    (
        "Arkadaşlar üst kattaki tüm odaları tefriş edelim, sonra da çizimleri tamamlayalım",
        "furnish_rooms {clear: false, storey: 1. kat}; complete_project {parts: [drawings], rules: tr}",
    ),
    (
        "mutfaktaki pencereyi 1,8 m yapalim, denizligi de 1 metreye cikaralim",
        "edit_openings {action: change, kind: window, openings: [Window 4], width: 1.8}; edit_openings {action: change, kind: window, openings: [Window 4], sill: 1.0}",
    ),
    (
        "salonun alanini 28 metrekareye cikartirmisin",
        "resize_room {area: 28.0, room: Salon 101}",
    ),
    (
        "Otoparkı ve taşıyıcı sistemi de ekleyip projeyi tamamlar mısın?",
        "complete_project {parts: [site, structure], rules: tr}; complete_project {parts: [services, drawings], rules: tr}",
    ),
    (
        "add a balcony to the master bedroom and make it 3 m wide",
        "add_balcony {rooms: [Ebeveyn yatak odası 201], width: 3.0}",
    ),
    (
        "mutfağı yarım metre genişlet",
        "resize_room {room: Mutfak 102, width: 6.3}",
    ),
    (
        "widen the living room by half a meter",
        "resize_room {room: Salon 101, width: 6.3}",
    ),
    (
        "salonun batı duvarını yarım metre dışarı al",
        "resize_room {distance: 0.5, room: Salon 101, side: west}",
    ),
];

#[test]
fn sentences_become_calls() {
    for (text, calls) in EDITS {
        let mut talk = Talk::new(plain_house());
        let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert_eq!(talk.calls, *calls, "{text}");
        assert!(!done.answer.is_empty(), "{text}");
        // One language only: no text of a tool is left as it was.
        let has = |words: &[&str]| words.iter().any(|w| done.answer.contains(w));
        assert!(
            !has(&[
                "kaydı",
                "artık",
                "Değiştirilen",
                "mobilya",
                "yapılamadı",
                "Eklen",
                "Yeni"
            ]) || !has(&[" the ", " moved ", " of ", " with ", "`"]),
            "{text}: {}",
            done.answer
        );
    }
}

#[test]
fn questions_are_answered_from_the_model() {
    for (text, said) in [
        ("kaç oda var?", "Mahal sayısı: 8."),
        (
            "how many windows are there on the ground floor?",
            "Windows: 4.",
        ),
        ("ust katta kac kapi var", "Kapı sayısı: 3."),
        ("salonda kaç pencere var", "Pencere sayısı: 2."),
        (
            "mutfak kaç metrekare",
            "Mutfak 102 (Ground Floor): 19,72 m²",
        ),
        (
            "how large are the bedrooms?",
            "Rooms: 2, together 44.08 m².",
        ),
        (
            "binanın toplam alanı ne kadar",
            "Mahal sayısı: 8, toplam 176,32 m².",
        ),
        ("zemin kat kaç m2", "Mahal sayısı: 4, toplam 88,16 m²."),
        (
            "20 metrekareden küçük odalar hangileri",
            "20 m² altındaki mahal sayısı: 2.",
        ),
        (
            "which rooms are larger than 22.1 m²?",
            "Rooms larger than 22.1 m²: 2.",
        ),
        ("en küçük oda hangisi", "Mutfak 102"),
        (
            "list the rooms of the top floor",
            "Banyo 204 (1. kat): 22.04 m²",
        ),
        (
            "Hangi odalar kuralların istediğinden küçük?",
            "altında kalan mahal yok",
        ),
        ("çatının eğimi kaç derece", "Çatı: kırma, 30°."),
        ("kaç kat var", "Kat sayısı: 2."),
        ("sorunları göster", "Modelde sorun bulunmadı."),
    ] {
        let mut talk = Talk::new(plain_house());
        let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert!(done.answer.contains(said), "{text}: {}", done.answer);
        assert!(done.proposal.is_none() && talk.calls.is_empty(), "{text}");
    }
    let done = Talk::new(block()).say("kaç daire var").unwrap();
    assert!(done.answer.contains("Daire sayısı: 4."), "{}", done.answer);
}

/// The rooms of a model: name and number with the area.
fn rooms(snapshot: &Snapshot) -> BTreeMap<String, f64> {
    spatial::objects(snapshot, types::STOREY)
        .iter()
        .flat_map(|s| room::of_storey(snapshot, s.id))
        .map(|r| {
            let number = r.room.number.clone().unwrap_or_default();
            (format!("{} {number}", r.room.name), r.area().unwrap_or(0.0))
        })
        .collect()
}

fn count(snapshot: &Snapshot, key: &str) -> usize {
    spatial::objects(snapshot, key).len()
}

/// Says `text` and checks what holds for every edit: it is done, the model gets no new error,
/// and what is applied is what was shown.
fn edited(snapshot: &'static Snapshot, text: &str) -> Snapshot {
    let done = Talk::new(snapshot)
        .say(text)
        .unwrap_or_else(|| panic!("{text}: not read"));
    let proposal = done
        .proposal
        .unwrap_or_else(|| panic!("{text}: {}", done.answer));
    assert_eq!(done.findings.unwrap()["new_errors"], 0, "{text}");
    let env = common::open(snapshot.clone());
    let options = ApplyOptions {
        group: "assist",
        only: None,
        review_set: None,
        cancel: Cancel::new(),
    };
    apply(
        &env.registry,
        &env.document,
        &env.session,
        &proposal,
        &options,
    )
    .unwrap();
    let after = env.document.snapshot();
    let shown = done.preview.unwrap();
    assert_eq!(rooms(&after), rooms(&shown), "{text}");
    env.document.undo().wait().unwrap();
    assert_eq!(rooms(&env.document.snapshot()), rooms(snapshot), "{text}");
    after
}

fn near(a: f64, b: f64, text: &str) {
    assert!((a - b).abs() < 0.06, "{text}: {a} is not {b}");
}

/// The number of the first room with `name`, and its area.
fn first(snapshot: &Snapshot, name: &str) -> (String, f64) {
    rooms(snapshot)
        .into_iter()
        .find(|(k, _)| k.starts_with(name))
        .unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_generated_house_changes_as_asked() {
    let base = house();
    let (salon, area) = first(base, "Salon");
    for (text, by) in [
        ("salonu 1 m2 küçült", -1.0),
        ("make the living room 2 m² smaller", -2.0),
    ] {
        near(rooms(&edited(base, text))[&salon], area + by, text);
    }
    let after = edited(base, "Salondan bir kiler ayır");
    assert_eq!(rooms(&after).len(), rooms(base).len() + 1);
    assert!(rooms(&after).keys().any(|k| k.starts_with("Kiler")));

    let after = edited(
        base,
        "ebeveyn yatak odasının adını \"Büyük oda\" yap ve çatıyı düz yap",
    );
    assert!(rooms(&after).keys().any(|k| k.starts_with("Büyük oda")));

    let after = edited(base, "mutfağın pencerelerini sil");
    assert!(count(&after, types::WINDOW) < count(base, types::WINDOW));

    let storeys = count(base, types::STOREY);
    let after = edited(base, "en üst kat gibi bir kat ekle");
    assert_eq!(count(&after, types::STOREY), storeys + 1);
    assert_eq!(
        count(&edited(base, "üst katı sil"), types::STOREY),
        storeys - 1
    );

    let after = edited(base, "extend the house 1 m to the east");
    assert!(rooms(&after).values().sum::<f64>() > rooms(base).values().sum::<f64>() + 10.0);

    let after = edited(base, "Bütün kapıları 90 cm yap");
    // One whose wall is too short stays and is named in the answer.
    let doors = spatial::objects(&after, types::DOOR);
    let changed = doors
        .iter()
        .filter(|d| (Insert::of(&after, d).unwrap().width - 0.9).abs() < 1e-6)
        .count();
    assert!(changed + 1 >= doors.len(), "{changed}");
}

#[test]
fn an_apartment_block_changes_as_asked() {
    let base = block();
    let before = rooms(base);
    let kitchens: Vec<&String> = before.keys().filter(|k| k.starts_with("Kitchen")).collect();
    assert_eq!(kitchens.len(), 4);
    let after = rooms(&edited(base, "her dairenin mutfağını 1 m2 büyüt"));
    for kitchen in &kitchens {
        near(after[*kitchen], before[*kitchen] + 1.0, kitchen);
    }
    // One dwelling only.
    let after = rooms(&edited(base, "3 numaralı dairenin mutfağını 1 m2 büyüt"));
    let grown = kitchens
        .iter()
        .filter(|k| after[**k] > before[**k] + 0.5)
        .count();
    assert_eq!(grown, 1);

    let after = edited(base, "merge the kitchen and the living room of apartment 2");
    assert_eq!(rooms(&after).len(), before.len() - 1);

    let after = edited(base, "delete all furniture on the ground floor");
    assert!(count(&after, types::COMPONENT) < count(base, types::COMPONENT));

    let after = edited(base, "add a floor and make the roof flat");
    assert_eq!(count(&after, types::STOREY), count(base, types::STOREY) + 1);
}

#[test]
fn a_drawn_building_changes_as_asked() {
    let base = drawn();
    let before = rooms(base);
    let (living, bed) = (first(base, "Living").0, first(base, "Bedroom").0);
    let after = rooms(&edited(base, "yatak odasını 3 metrekare büyüt"));
    near(after[&bed], before[&bed] + 3.0, &bed);
    let after = rooms(&edited(base, "make the living room 1 m wider"));
    near(after[&living], before[&living] + 3.8, &living);
    let after = edited(base, "oturma odası ile yatak odası arasındaki duvarı sil");
    assert_eq!(rooms(&after).len(), 1);
    let after = rooms(&edited(base, "evi kuzeye 1 m uzat"));
    near(after[&bed], before[&bed] + 4.3, &bed);
    let after = edited(base, "projeyi tamamla");
    assert!(count(&after, types::SHEET) > 0);
}

#[test]
fn the_size_of_the_room_is_said_first_and_its_walls_last() {
    let (kitchen, area) = first(house(), "Mutfak");
    let done = Talk::new(house()).say("mutfağı 3 metrekare büyüt").unwrap();
    let lines: Vec<&str> = done.answer.lines().collect();
    assert!(
        lines[0].starts_with(&format!("{kitchen}: ")),
        "{}",
        done.answer
    );
    near(
        first(&done.preview.unwrap(), "Mutfak").1,
        area + 3.0,
        &kitchen,
    );
    assert!(lines.last().unwrap().contains("duvarı"), "{}", done.answer);
    assert!(
        !done.answer.contains("wall") && !done.answer.contains("moved"),
        "{}",
        done.answer
    );
}

#[test]
fn what_a_refusal_offers_is_done_when_the_person_agrees() {
    for (text, offered, reply, calls) in [
        (
            "salonun güney duvarını 1 m dışarı it",
            "güney cephesinin tamamı 1 m",
            "evet, öyle yap",
            "extend_building {building: Building, distance: 1.0, side: south}",
        ),
        (
            "move the south wall of the living room 50 cm outward",
            "the whole south facade moves out by 0.5 m",
            "do that",
            "extend_building {building: Building, distance: 0.5, side: south}",
        ),
        (
            "salonu 80 metrekare yap",
            "\"Öyle yap\" derseniz",
            "olur",
            "resize_room",
        ),
    ] {
        let mut talk = Talk::new(plain_house());
        let refused = talk.say(text).unwrap();
        assert!(refused.proposal.is_none(), "{text}: {}", refused.answer);
        assert!(
            refused.answer.contains(offered),
            "{text}: {}",
            refused.answer
        );
        assert!(!refused.answer.contains(['`', '_']), "{}", refused.answer);
        let done = talk
            .say(reply)
            .unwrap_or_else(|| panic!("{reply}: not read"));
        assert!(done.proposal.is_some(), "{reply}: {}", done.answer);
        assert!(talk.calls.starts_with(calls), "{reply}: {}", talk.calls);
        // It is taken once.
        assert!(talk.say(reply).is_none());
    }
    // An offer does not outlive another request.
    let mut talk = Talk::new(plain_house());
    talk.say("salonun güney duvarını 1 m dışarı it").unwrap();
    talk.say("çatıyı düz yap").unwrap();
    assert!(talk.say("öyle yap").is_none());
}

#[test]
fn a_text_about_something_else_gets_a_kind_answer() {
    for (text, language, said) in [
        ("bana bir şiir yaz", "en", "Yalnızca bu proje"),
        ("write me a poem", "en", "only help with this project"),
    ] {
        assert!(Talk::new(plain_house()).say(text).is_none(), "{text}");
        let told = what_can_be_asked(text, language);
        assert!(
            told.answer.contains(said) && told.proposal.is_none(),
            "{}",
            told.answer
        );
    }
}

/// The places of the numbers of the rooms a question lists.
fn listed(answer: &str) -> usize {
    answer.lines().filter(|l| l.starts_with("- ")).count()
}

#[test]
fn a_name_with_several_rooms_is_asked_and_a_short_reply_goes_on() {
    let first_kitchen = first(block(), "Kitchen").0;
    let number = first_kitchen.rsplit(' ').next().unwrap().to_owned();
    for (reply, calls) in [
        (number.as_str(), 1),
        ("ilki", 1),
        ("the second one", 1),
        ("2. daire", 1),
        ("hepsi", 4),
        ("all of them", 4),
    ] {
        let mut talk = Talk::new(block());
        let asked = talk.say("mutfağı 1 m2 büyüt").unwrap();
        assert!(
            asked.proposal.is_none() && talk.calls.is_empty(),
            "{}",
            asked.answer
        );
        assert_eq!(listed(&asked.answer), 4, "{}", asked.answer);
        assert!(asked.answer.contains(&first_kitchen));
        let done = talk
            .say(reply)
            .unwrap_or_else(|| panic!("{reply}: not read"));
        assert!(done.proposal.is_some(), "{reply}: {}", done.answer);
        assert_eq!(talk.calls.matches("resize_room").count(), calls, "{reply}");
        assert!(
            done.answer.contains("duvarı"),
            "in the language asked in: {}",
            done.answer
        );
    }
    // A reply that leaves two is asked again; one that fits none repeats the question.
    let mut talk = Talk::new(block());
    talk.say("make the kitchen 1 m² larger").unwrap();
    let asked = talk.say("ground floor").unwrap();
    assert_eq!(listed(&asked.answer), 2, "{}", asked.answer);
    assert_eq!(talk.say("999").unwrap().answer, asked.answer);
    assert!(talk.say("apartment 2").unwrap().proposal.is_some());
    // Another request is no reply, and "never mind" drops the question.
    talk.say("make the kitchen 1 m² larger").unwrap();
    assert!(
        talk.say("make the roof flat")
            .unwrap()
            .answer
            .contains("New roof")
    );
    talk.say("make the storage bigger and the bathroom 1 m² larger");
    let dropped = talk.say("vazgeç").unwrap();
    assert!(!dropped.answer.contains("- "), "{}", dropped.answer);
}

#[test]
fn what_is_missing_is_asked() {
    for (text, asked, reply, calls) in [
        (
            "evi 2 metre uzat",
            "Hangi yönde",
            "güneye",
            "extend_building {distance: 2.0, side: south}",
        ),
        (
            "extend the house to the east",
            "By how much",
            "1 m",
            "extend_building {distance: 1.0, side: east}",
        ),
        (
            "çalışma odasını sil",
            "hangi mahal ile birleşsin",
            "hol",
            "merge_rooms {room: Hol 103, with: Çalışma odası 104}",
        ),
        (
            "salona kapı ekle",
            "nereye açılsın",
            "mutfak",
            "connect_rooms {kind: door, room: Salon 101, with: Mutfak 102}",
        ),
        (
            "çatıyı değiştir",
            "Çatı nasıl olsun",
            "beşik",
            "replace_roof {shape: gable}",
        ),
        (
            "remove the window of the living room",
            "There are 2",
            "all",
            "edit_openings {action: remove, kind: window, openings: [Window 1, Window 2]}",
        ),
    ] {
        let mut talk = Talk::new(plain_house());
        let question = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert!(
            question.answer.contains(asked),
            "{text}: {}",
            question.answer
        );
        assert!(question.proposal.is_none());
        let done = talk
            .say(reply)
            .unwrap_or_else(|| panic!("{reply}: not read"));
        assert_eq!(talk.calls, calls, "{text}, {reply}: {}", done.answer);
    }
}

#[test]
fn what_is_not_understood_changes_nothing_or_is_named() {
    for (text, said) in [
        ("mutfağın tezgahını 20 cm genişlet", "tezgahını"),
        ("make the kitchen counter 20 cm wider", "counter"),
        ("tüm kırmızı pencereleri sil", "kırmızı"),
        ("küçük pencereleri sil", "koşul"),
        ("10 metrekareden küçük odaları sil", "koşul"),
        ("kırmızı kapılar hariç bütün kapıları 90 cm yap", "koşul"),
        ("mutfak hariç çatıyı düz yap", "koşul"),
        ("don't delete the kitchen", "condition"),
        ("5. katı sil", "Böyle bir kat yok"),
        (
            "mutfak ile yemek odasını birleştir",
            "\"yemek odasını\" yok",
        ),
        ("make the dining room 2 m² larger", "no \"dining room\""),
        ("hamamı 2 m2 büyüt", "hamamı"),
        ("dış kapıları sürgülü yap", ""),
        ("kolonları batıya taşı", "Kolonlar"),
        ("make the stairs 1 m wider", "Columns, the size of stairs"),
        ("Bu evi iki daireye çevir", "başka türde bir binaya"),
        ("turn the house into an office", "another kind"),
        ("evi ikiye böl", "salonu ikiye böl"),
        ("balkonu 2 m derin yap", "Böyle bir balkon yok"),
        ("asansörü kaldır", "binada asansör yok"),
    ] {
        let Some(done) = Talk::new(plain_house()).say(text) else {
            assert_eq!(said, "hamamı", "{text}");
            continue;
        };
        assert!(done.answer.contains(said), "{text}: {}", done.answer);
        assert!(
            said.is_empty() || done.proposal.is_none(),
            "{text}: {}",
            done.answer
        );
    }
    // A part of its own that was not understood changes no other room.
    let mut talk = Talk::new(plain_house());
    let done = talk
        .say("yatak odası 2'yi 1 metrekare küçültüp banyoya verelim")
        .unwrap();
    assert_eq!(
        talk.calls,
        "resize_room {add_area: -1.0, room: Yatak odası 2 202}"
    );
    assert!(done.answer.contains("banyoya verelim"), "{}", done.answer);
    // What was understood is still done.
    let done = Talk::new(plain_house())
        .say("çatıyı düz yap, sonra blorp")
        .unwrap();
    assert!(
        done.proposal.is_some() && done.answer.contains("blorp"),
        "{}",
        done.answer
    );
}

#[test]
fn refusals_are_told_in_the_language_of_the_person() {
    for (text, said) in [
        (
            "mutfak ile hol arasına kapı ekle",
            "ortak bir duvara sahip değil",
        ),
        ("salonu 80 metrekare yap", "Bu yapılamadı"),
        ("zemin katı sil", "en alt kat binayı taşır"),
        ("çatı eğimini 85 derece yap", "1 ile 75 derece"),
        ("salonun güney duvarını 1 m dışarı it", "binayı uzat"),
        ("zemin katın yüksekliğini 1 metre yap", "2,2 ile 12 m"),
        ("salonun pencerelerinin yüksekliğini 2,6 m yap", "sığmıyor"),
    ] {
        let done = Talk::new(plain_house()).say(text).unwrap();
        assert!(done.answer.contains(said), "{text}: {}", done.answer);
        for english in [" the ", " is ", " wall ", " would "] {
            assert!(!done.answer.contains(english), "{text}: {}", done.answer);
        }
        assert!(done.proposal.is_none(), "{text}");
    }
}

#[test]
fn a_follow_up_goes_on_from_the_open_proposal() {
    let mut talk = Talk::new(plain_house());
    talk.say("mutfağı 1 m2 büyüt").unwrap();
    talk.say("bir metrekare daha").unwrap();
    assert_eq!(talk.calls, "resize_room {add_area: 1.0, room: Mutfak 102}");
    let shown = talk.say("çatıyı düz yap").unwrap().preview.unwrap();
    let kitchen = first(plain_house(), "Mutfak").1;
    near(first(&shown, "Mutfak").1, kitchen + 2.0, "two steps");

    // One sentence after the other is taken back, then there is nothing left.
    let shown = talk.say("bunu geri al").unwrap().preview.unwrap();
    near(first(&shown, "Mutfak").1, kitchen + 2.0, "the roof only");
    let shown = talk.say("undo that").unwrap().preview.unwrap();
    near(first(&shown, "Mutfak").1, kitchen + 1.0, "one step");
    assert!(talk.say("geri al").unwrap().proposal.is_none());
    assert!(talk.say("geri al").unwrap().answer.contains("Ctrl+Z"));

    // A question keeps the proposal open.
    talk.say("make the roof flat").unwrap();
    assert!(talk.say("kaç oda var").unwrap().proposal.is_some());
}

#[test]
fn the_selection_is_what_this_means() {
    let base = plain_house();
    let id = |key: &str, k: usize| spatial::objects(base, key)[k].id;
    let kitchen = spatial::objects(base, types::ROOM)
        .into_iter()
        .find(|r| types::text(&r.values, 0) == Some("Mutfak"))
        .unwrap()
        .id;
    for (selected, text, calls) in [
        (
            kitchen,
            "bu odayı 1 m2 büyüt",
            "resize_room {add_area: 1.0, room: Mutfak 102}",
        ),
        (
            kitchen,
            "make this 1 m² larger",
            "resize_room {add_area: 1.0, room: Mutfak 102}",
        ),
        (id(types::WINDOW, 0), "seçili pencereyi sil", "remove"),
        (id(types::WINDOW, 0), "bunu sil", "remove"),
        (
            id(types::WINDOW, 0),
            "Seçimi 50 cm doğuya taşı",
            "displacement: [0.5, 0.0]",
        ),
        (
            id(types::WINDOW, 0),
            "Move the selection 50 cm east",
            "displacement: [0.5, 0.0]",
        ),
        (
            id(types::ROOF, 0),
            "Delete the selection",
            "archbuilder.object.delete",
        ),
    ] {
        let mut talk = Talk::new(base);
        talk.selection = vec![selected];
        let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert!(
            talk.calls.contains(calls),
            "{text}: {} {}",
            talk.calls,
            done.answer
        );
        assert!(done.proposal.is_some(), "{text}: {}", done.answer);
    }
    let mut talk = Talk::new(base);
    talk.selection = vec![kitchen];
    assert!(
        talk.say("Seçili olan ne?")
            .unwrap()
            .answer
            .contains("Mutfak 102")
    );
    // Nothing selected: it says so.
    assert!(
        Talk::new(base)
            .say("seçimi sil")
            .unwrap()
            .proposal
            .is_none()
    );
}

#[test]
fn a_new_building_and_small_talk_are_left_to_others() {
    for text in [
        "bir aile evi tasarla",
        "design a school with 12 classrooms",
        "4 katlı 16 daireli bir apartman yap",
        "build a two storey house with 3 bedrooms",
        "merhaba, nasılsın?",
        "what is the meaning of life",
        "mutfağa ada ekle",
        // The verb is misspelled: 2 m² is not taken as the new size.
        "salonu 2 metrekare kült",
        "",
        "?! ., ;",
    ] {
        assert!(Talk::new(plain_house()).say(text).is_none(), "{text}");
    }
    assert!(
        Talk::new(plain_house())
            .say(&"kat ekle ".repeat(400))
            .is_none()
    );
}

/// Words of the table in any order: whatever they are read as, it ends and nothing breaks.
#[test]
fn any_order_of_words_is_survived() {
    let words: Vec<&str> = EDITS.iter().flat_map(|(t, _)| t.split(' ')).collect();
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % below as u64).unwrap()
    };
    for round in 0..150 {
        let mut text: Vec<&str> = (0..=next(9)).map(|_| words[next(words.len())]).collect();
        if round % 5 == 0 {
            text.insert(0, ["\u{0}", "٣", "\"", "'", "1.2.3,4", "🏠", "ß²"][next(7)]);
        }
        let mut talk = Talk::new(drawn());
        for _ in 0..2 {
            if let Some(done) = talk.say(&text.join(" ")) {
                assert!(!done.answer.is_empty(), "{text:?}");
            }
        }
    }
}

#[test]
fn what_is_said_twice_is_done_once() {
    let mut talk = Talk::new(plain_house());
    let done = talk
        .say("Yatak odalarını listele, kaç metrekareler?")
        .unwrap();
    assert_eq!(
        done.answer.matches("Banyo").count() + done.answer.matches("Yatak odası 2 202").count(),
        1,
        "{}",
        done.answer
    );
    let done = talk
        .say("Projeyi tamamla: taşıyıcı ve tesisat ekle")
        .unwrap();
    assert!(!done.answer.is_empty());
    assert_eq!(
        talk.calls,
        "complete_project {parts: [structure, services], rules: tr}"
    );
}

#[test]
fn stairs_are_described_moved_and_removed() {
    for (text, said) in [
        (
            "Merdiven nerede ve kaç basamak?",
            "Zemin kat → 1. kat, Hol 101 içinde, binanın",
        ),
        (
            "where are the stairs and how many steps do they have?",
            " steps, riser ",
        ),
        ("merdiven kaç basamak", " basamak, rıht "),
        ("asansör nerede", "Binada asansör yok."),
        ("kaç merdiven var", "Merdiven sayısı: 1."),
    ] {
        let done = Talk::new(house()).say(text).unwrap();
        assert!(done.answer.contains(said), "{text}: {}", done.answer);
        assert_eq!(done.answer.lines().count(), 1, "{text}: {}", done.answer);
    }
    // Here the stair only says where: the hall it stands in, or its own room.
    for text in [
        "merdiven boşluğuna pencere ekle",
        "merdiven holüne pencere ekle",
        "merdiven dairesine pencere ekle",
        "merdivene pencere ekle",
        "add a window to the stairwell",
    ] {
        for (model, call) in [
            (
                house(),
                "edit_openings {action: add, kind: window, rooms: [Hol 101]}",
            ),
            (
                block(),
                "edit_openings {action: add, kind: window, rooms: [Stair hall 101]}",
            ),
        ] {
            let mut talk = Talk::new(model);
            let mut done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
            if talk.calls.is_empty() {
                done = talk.say("101").unwrap();
            }
            assert_eq!(talk.calls, call, "{text}: {}", done.answer);
        }
    }
    let without = edited(house(), "merdiveni kaldır");
    assert_eq!(count(&without, types::STAIR), 0);

    // An office with two stairs: which one is asked, and a short reply is enough.
    static OFFICE: OnceLock<Snapshot> = OnceLock::new();
    let office =
        OFFICE.get_or_init(|| generated("An L shaped office building with 2 storeys", "en"));
    let done = Talk::new(office).say("asansör nerede").unwrap();
    assert!(done.answer.contains("2 durak, kabin"), "{}", done.answer);
    for (reply, gone) in [
        ("2", "Stair 2"),
        ("Stair 1", "Stair 1"),
        ("ikincisi", "Stair 2"),
    ] {
        let mut talk = Talk::new(office);
        let asked = talk.say("merdiveni sil").unwrap();
        assert!(
            asked.answer.contains("Stair 1, Stair 2"),
            "{}",
            asked.answer
        );
        let done = talk
            .say(reply)
            .unwrap_or_else(|| panic!("{reply}: not read"));
        assert!(
            done.answer.contains(&format!("{gone} bütün")),
            "{}",
            done.answer
        );
    }
}

#[test]
fn a_balcony_is_resized_and_removed() {
    let mut talk = Talk::new(plain_house());
    for (text, call) in [
        (
            "ebeveyn yatak odasına balkon ekle",
            "add_balcony {rooms: [Ebeveyn yatak odası 201]}",
        ),
        (
            "balkonu 2 m derin yap",
            "change_balcony {depth: 2.0, rooms: [Ebeveyn yatak odası 201]}",
        ),
        (
            "onu 50 cm daralt",
            "change_balcony {rooms: [Ebeveyn yatak odası 201], width: 2.5}",
        ),
        (
            "make the balcony 50 cm deeper",
            "change_balcony {depth: 2.5, rooms: [Ebeveyn yatak odası 201]}",
        ),
        (
            "balkonu kaldır",
            "change_balcony {remove: true, rooms: [Ebeveyn yatak odası 201]}",
        ),
    ] {
        let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert_eq!(talk.calls, call, "{text}: {}", done.answer);
        assert!(done.proposal.is_some(), "{text}: {}", done.answer);
    }
}

#[test]
fn whole_flats_and_storeys_keep_their_use_and_the_answer_says_what_can_be_done() {
    for (text, said) in [
        ("zemin katı ofise çevir", "Bir dairenin ya da katın"),
        ("daire 1'i ofis yap", "Bir dairenin ya da katın"),
        (
            "turn the flats on the ground floor into offices",
            "Whole flats or storeys",
        ),
    ] {
        let done = Talk::new(block())
            .say(text)
            .unwrap_or_else(|| panic!("{text}: not read"));
        assert!(done.answer.starts_with(said), "{text}: {}", done.answer);
        assert!(done.proposal.is_none(), "{text}");
    }
    // A room of a flat still gets another use.
    let mut talk = Talk::new(block());
    talk.say("daire 1'in mutfağını ofis yap").unwrap();
    assert!(talk.calls.starts_with("change_room"), "{}", talk.calls);
}

#[test]
fn flats_on_the_ground_storey_become_shops_by_a_sentence() {
    for (text, call, said) in [
        (
            "Zemin kattaki daireleri dükkan yap",
            "storey: Ground floor",
            "Shop 2 114",
        ),
        (
            "zemin katı dükkana çevir",
            "storey: Ground floor",
            "Shop 2 114",
        ),
        ("daire 1'i dükkan yap", "dwellings: [1]", "Shop 1 106"),
        (
            "1 numaralı daireyi mağaza yap",
            "dwellings: [1]",
            "Shop 1 106",
        ),
        (
            "daireleri dükkana dönüştür",
            "storey: Ground floor",
            "Yalnız zemin kattaki",
        ),
        (
            "turn the flats on the ground floor into shops",
            "storey: Ground floor",
            "2 is now",
        ),
        ("turn flat 1 into a shop", "dwellings: [1]", "is now"),
    ] {
        let mut talk = Talk::new(block());
        let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert!(
            talk.calls.starts_with("convert_to_shops"),
            "{text}: {}",
            talk.calls
        );
        assert!(talk.calls.contains(call), "{text}: {}", talk.calls);
        let all = format!("{} {}", done.answer, done.assumptions.join(" "));
        assert!(all.contains(said), "{text}: {all}");
        assert!(done.proposal.is_some(), "{text}: {}", done.answer);
    }
    // A shop is not counted as a dwelling.
    let mut talk = Talk::new(block());
    talk.say("daire 1'i dükkan yap").unwrap();
    let said = talk.say("kaç daire var").unwrap().answer;
    assert!(said.contains("Daire sayısı: 3."), "{said}");
    assert!(said.contains("Dükkan sayısı: 1."), "{said}");
    let done = Talk::new(block())
        .say("birinci kattaki daireleri dükkan yap")
        .unwrap();
    assert!(
        done.answer.contains("yalnız zemin kattaki"),
        "{}",
        done.answer
    );
    assert!(done.proposal.is_none());
}

#[test]
fn a_command_that_fails_is_told_without_its_code() {
    // The ducts of this house cannot follow today; the answer stays Turkish either way.
    let done = Talk::new(house())
        .say("güney cephesini 50 cm içeri çek")
        .unwrap();
    assert!(!done.answer.contains("[ab."), "{}", done.answer);
    assert!(!done.answer.contains(" the "), "{}", done.answer);
}

#[test]
fn each_storey_answers_for_itself_and_what_was_done_comes_first() {
    let done = Talk::new(house())
        .say("kuzey cephesine 40 cm genişliğinde bir pencere ekle")
        .expect("read");
    let first = done.answer.split("\n\n").next().unwrap_or_default();
    assert!(first.contains("kat: Eklendi"), "{}", done.answer);
    let refused = done.answer.find("yapılamadı").unwrap_or(usize::MAX);
    assert!(
        done.answer.rfind("Eklendi").is_some_and(|at| at < refused),
        "{}",
        done.answer
    );
}

#[test]
fn a_request_goes_on_from_the_one_before() {
    // The calls of a conversation, each sentence on what the one before left.
    let talks: &[&[(&str, &str)]] = &[
        &[
            ("Mutfağı 1 metrekare büyüt", "resize_room"),
            (
                "Biraz daha büyüt",
                "resize_room {add_area: 3.0, room: Mutfak 102}",
            ),
            (
                "Bir pencere daha ekle",
                "edit_openings {action: add, kind: window, rooms: [Mutfak 102]}",
            ),
            ("biraz küçült", "edit_openings {action: change"),
            ("onu sil", "edit_openings {action: remove, kind: window"),
        ],
        &[
            ("Mutfağa bir pencere ekle", "edit_openings {action: add"),
            (
                "aynısını salona da yap",
                "edit_openings {action: add, kind: window, rooms: [Salon 101]}",
            ),
            // The new window, not the others of the room.
            (
                "onu 20 cm daralt",
                "edit_openings {action: change, kind: window",
            ),
        ],
        &[
            ("Mutfağa bir pencere ekle", "edit_openings {action: add"),
            ("onu 10 cm daralt", "edit_openings {action: change"),
            // The size of the request before does not make a change of it.
            ("onu sil", "edit_openings {action: remove, kind: window"),
        ],
        &[
            ("make the kitchen 1 m² bigger", "resize_room"),
            (
                "a bit bigger still",
                "resize_room {add_area: 1.0, room: Mutfak 102}",
            ),
            (
                "add another window",
                "edit_openings {action: add, kind: window, rooms: [Mutfak 102]}",
            ),
            (
                "do the same for the living room",
                "edit_openings {action: add, kind: window, rooms: [Salon 101]}",
            ),
        ],
    ];
    for sentences in talks {
        let mut talk = Talk::new(plain_house());
        for (text, call) in *sentences {
            let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
            assert!(
                talk.calls.starts_with(call),
                "{text}: {}\n{}",
                talk.calls,
                done.answer
            );
        }
    }
    // Nothing before: what is meant is asked, and no room gets another name.
    for text in ["aynısını salona da yap", "do the same"] {
        let mut talk = Talk::new(plain_house());
        let done = talk.say(text).unwrap();
        assert!(done.proposal.is_none(), "{text}: {}", done.answer);
        assert_eq!(talk.calls, "", "{text}");
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "one row per sentence")]
fn what_stands_beside_the_house_is_read() {
    // Every sentence on the generated house with what the ones before it built.
    let talks: &[(&str, &[(&str, &str)])] = &[
        (
            "tr",
            &[
                (
                    "Evin doğusuna bir garaj ekle",
                    "add_outbuilding {kind: garage, side: east}",
                ),
                (
                    "Salonun önüne 3 metre derinliğinde teras yap",
                    "add_outbuilding {kind: terrace, length: 3.0, room: ",
                ),
                (
                    "terası 1 metre genişlet",
                    "change_outbuilding {outbuilding: Teras, width: ",
                ),
                (
                    "garajı batıya taşı",
                    "change_outbuilding {outbuilding: Garaj, side: west}",
                ),
                (
                    "arsanın etrafına 1,5 metre yüksekliğinde duvar ör",
                    "add_outbuilding {height: 1.5, kind: boundary_wall}",
                ),
                (
                    "sınır duvarını sil",
                    "change_outbuilding {outbuilding: Sınır duvarı, remove: true}",
                ),
                (
                    "arsanın çevresine bahçe duvarı yap",
                    "add_outbuilding {kind: boundary_wall}",
                ),
            ],
        ),
        (
            "en",
            &[
                (
                    "add a pool 3 m away from the house",
                    "add_outbuilding {distance: 3.0, kind: pool}",
                ),
                (
                    "remove the pool",
                    "change_outbuilding {outbuilding: Pool, remove: true}",
                ),
                (
                    "build a 5 x 2.5 m veranda in front of the living room",
                    "add_outbuilding {kind: veranda, length: 2.5, room: ",
                ),
            ],
        ),
    ];
    for (language, sentences) in talks {
        let text = if *language == "tr" {
            "iki katlı 3 yatak odalı ev"
        } else {
            "A two storey house with 3 bedrooms"
        };
        let house = Box::leak(Box::new(generated(text, language)));
        let mut talk = Talk::new(house);
        for (text, call) in *sentences {
            let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
            assert!(
                talk.calls.starts_with(call),
                "{text}: {}\n{}",
                talk.calls,
                done.answer
            );
        }
        // What does not fit is refused with the sizes that do, the largest first.
        if *language == "tr" {
            let done = talk.say("arka bahçeye 8x4 metre havuz ekle").unwrap();
            assert!(
                done.answer.contains(" × 8;") || done.proposal.is_some(),
                "{}",
                done.answer
            );
        }
        // The street side is before the house, the garden across from it.
        let side = |talk: &mut Talk, text: &str| {
            talk.say(text).unwrap();
            let (_, side) = talk.calls.split_once("side: ").expect(text);
            side.split(['}', ',']).next().unwrap_or_default().to_owned()
        };
        let (front, back) = if *language == "tr" {
            (
                "ön bahçeye 8x4 metre havuz ekle",
                "arka bahçeye 8x4 metre havuz ekle",
            )
        } else {
            (
                "add an 8 x 4 m pool to the front garden",
                "add an 8 x 4 m pool behind the house",
            )
        };
        let (front, back) = (side(&mut talk, front), side(&mut talk, back));
        assert!(talk.calls.contains("length: 8.0") && talk.calls.contains("width: 4.0"));
        let across = [
            ("north", "south"),
            ("south", "north"),
            ("east", "west"),
            ("west", "east"),
        ];
        assert!(
            across.contains(&(front.as_str(), back.as_str())),
            "{front} {back}"
        );
    }
}

#[test]
fn the_front_garden_is_where_the_street_is() {
    for (text, side) in [
        ("iki katlı ev, yol kuzeyde", "north"),
        ("iki katlı ev, yol doğuda", "east"),
    ] {
        let house = Box::leak(Box::new(generated(text, "tr")));
        let mut talk = Talk::new(house);
        talk.say("ön bahçeye bahçe duvarı ör").unwrap();
        let wanted = format!("side: {side}");
        assert!(talk.calls.contains(&wanted), "{text}: {}", talk.calls);
    }
}

#[test]
fn a_door_leads_from_the_garage_into_the_house() {
    let house = Box::leak(Box::new(generated("iki katlı 3 yatak odalı ev", "tr")));
    let way = " ile garaj arasında geçiş sağlıyor";
    let (mut with, mut without) = (0, 0);
    for side in ["batısına", "doğusuna"] {
        let mut talk = Talk::new(house);
        let built = talk.say(&format!("Evin {side} bir garaj ekle")).unwrap();
        assert!(built.proposal.is_some(), "{}", built.answer);
        let asked = talk.say("Garajdan eve kapı aç").unwrap().answer;
        let Some(line) = built.answer.lines().find(|l| l.contains(way)) else {
            without += 1;
            assert!(asked.contains("Bu kapıya yer yok"), "{asked}");
            continue;
        };
        with += 1;
        assert!(asked.contains("zaten"), "{asked}");
        let door = line.trim_start_matches("- ").split(',').next().unwrap();
        talk.say(&format!("{door} kapısını sil")).unwrap();
        let again = talk.say("add a door from the garage to the house").unwrap();
        assert!(talk.calls.contains("change_outbuilding"), "{}", talk.calls);
        assert!(again.answer.contains("into the garage"), "{}", again.answer);
    }
    assert_eq!((with, without), (1, 1));
}

#[test]
fn a_storey_on_top_leaves_no_word_unread() {
    for (text, not) in [
        ("Üste bir kat daha ekle", "Anlaşılmayan"),
        ("en üste bir kat ekle", "Anlaşılmayan"),
        ("add another floor on top", "Not understood"),
    ] {
        let mut talk = Talk::new(plain_house());
        let done = talk.say(text).unwrap();
        assert!(
            talk.calls.starts_with("add_storey"),
            "{text}: {}",
            talk.calls
        );
        assert!(!done.answer.contains(not), "{text}: {}", done.answer);
    }
}

#[test]
fn a_size_nobody_gave_harms_no_other_room() {
    let house = Box::leak(Box::new(generated("iki katlı 3 yatak odalı ev", "tr")));
    let mut talk = Talk::new(house);
    for text in ["mutfağı büyüt", "biraz daha büyüt", "biraz daha büyüt"] {
        let done = talk.say(text).unwrap();
        if talk.calls.is_empty() {
            assert!(done.answer.contains("zarar verir"), "{}", done.answer);
            assert!(done.answer.contains("Öyle yap"), "{}", done.answer);
            return;
        }
        assert!(!done.answer.contains("en az"), "{text}: {}", done.answer);
    }
    panic!("the kitchen grew without an end");
}

#[test]
fn small_talk_is_no_part_that_was_not_understood() {
    let mut talk = Talk::new(plain_house());
    for text in [
        "Peki mutfak şimdi kaç metrekare oldu?",
        "tamam teşekkürler, artık kaç metrekare",
    ] {
        let done = talk.say(text).unwrap_or_else(|| panic!("{text}: not read"));
        assert!(done.answer.contains("m²"), "{text}: {}", done.answer);
        assert!(!done.answer.contains("Anlaşılmayan"), "{}", done.answer);
        assert!(done.assumptions.is_empty(), "{:?}", done.assumptions);
    }
}

#[test]
fn rooms_of_a_clinic_are_named_as_people_say_them() {
    let clinic = Box::leak(Box::new(generated("iki katlı sağlık ocağı", "tr")));
    let done = Talk::new(clinic)
        .say("Zemin kattaki bekleme salonuna bir pencere daha ekle")
        .unwrap();
    assert!(done.proposal.is_some(), "{}", done.answer);
    // The second part counts on.
    let done = Talk::new(clinic)
        .say("Muayene odası 1'i ikiye böl")
        .unwrap();
    let new = done.answer.split("yeni mahal ").nth(1).unwrap_or_default();
    assert!(new.starts_with("Muayene odası "), "{}", done.answer);
    assert!(!new.starts_with("Muayene odası 1 "), "{}", done.answer);
    let done = Talk::new(clinic).say("Binayı doğuya 3 metre uzat").unwrap();
    assert!(!done.answer.contains(" the "), "{}", done.answer);
}

#[test]
fn one_flat_of_several_is_asked_and_rooms_without_windows_are_named() {
    let block = Box::leak(Box::new(generated("3 katlı apartman, 6 daire", "tr")));
    let mut talk = Talk::new(block);
    let asked = talk.say("Zemin kattaki daireyi dükkana çevir").unwrap();
    assert!(
        asked.proposal.is_none() && asked.answer.contains("Daire 1, Daire 2"),
        "{}",
        asked.answer
    );
    let done = talk.say("Daire 2").unwrap();
    assert!(
        done.proposal.is_some() && !done.answer.contains("Daire 1 artık"),
        "{}",
        done.answer
    );

    let said = Talk::new(block)
        .say("Hangi odaların penceresi yok?")
        .unwrap()
        .answer;
    assert!(
        said.contains("Penceresi olmayan mahal") && said.contains("Hol"),
        "{said}"
    );
    assert!(!said.contains("Salon"), "{said}");
}
