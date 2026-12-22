//! The drawing set stays complete and orderly when a building is edited: nothing on a sheet
//! prints over anything else or over the frame, no sheet and no view is empty, every storey has
//! its plan, and nothing is left to add or to lay out.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Object, Snapshot};
use archbuilder_assist::Rules;
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::sentence::brief_from_text;
use archbuilder_assist::agent::{Reach, Task, run_tools};
use archbuilder_assist::complete::{Part, Scene, complete, tidy};
use archbuilder_model::annotation::{self, Role};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::insert;
use archbuilder_model::model_view::ModelView;
use archbuilder_model::view::PlanView;
use archbuilder_model::view_settings;
use archbuilder_model::wall::Wall;
use archbuilder_model::{circuit, plan, sheet, sheet_layout, spatial, types, view};
use serde_json::{Value, json};

fn generated(registry: &Registry, text: &str) -> Snapshot {
    let document = Document::open(
        Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    Invoker::new(registry)
        .invoke(
            &document,
            &session,
            Invocation::new("archbuilder.project.new", json!({})),
        )
        .unwrap();
    from_brief(
        registry,
        &document.snapshot(),
        &brief_from_text(text, "tr"),
        "tr",
        5,
        &Cancel::new(),
        None,
    )
    .unwrap()
    .preview
    .unwrap()
}

/// What an edit through the tools leaves.
fn edited(registry: &Registry, snapshot: &Snapshot, tool: &str, input: Value) -> Snapshot {
    let task = Task {
        text: "",
        snapshot,
        selection: &[],
        reach: Reach::default(),
        language: "tr",
        seed: 3,
        earlier: None,
    };
    let calls = [(tool.to_owned(), input)];
    let (answers, outcome) = run_tools(registry, &task, &calls, &Cancel::new()).unwrap();
    if let Err(reason) = &answers[0] {
        panic!("{tool}: {reason}");
    }
    outcome.preview.unwrap()
}

fn in_order(snapshot: &Snapshot, when: &str) {
    assert_eq!(
        sheet_layout::faults(snapshot),
        Vec::<String>::new(),
        "{when}"
    );
    // Of buildings alike one is drawn, so a storey is looked for by its name.
    let storeys = spatial::objects(snapshot, types::STOREY);
    let name = |s: &arc_doc::Object| types::text(&s.values, 0).unwrap_or_default().to_owned();
    let drawn: Vec<String> = storeys
        .iter()
        .filter(|s| {
            view::of_storey(snapshot, s.id)
                .iter()
                .any(|v| sheet::viewport_of_view(snapshot, v.id).is_some())
        })
        .map(|s| name(s))
        .collect();
    for storey in &storeys {
        if !spatial::walls(snapshot, storey.id).is_empty() {
            let name = name(storey);
            assert!(
                drawn.contains(&name),
                "{when}: {name} has no plan on a sheet"
            );
        }
    }
    let rules = Rules::named("default").unwrap();
    let again = complete(
        Part::Drawings,
        &Scene {
            snapshot,
            buildings: &[],
            rules: &rules,
            turkish: true,
            site: None,
            street: None,
        },
    )
    .unwrap();
    let missing: Vec<&str> = again
        .steps
        .iter()
        .map(|s| s.command.as_str())
        .filter(|c| {
            [".create", "place_view", "create_callout", "view.rename"]
                .iter()
                .any(|w| c.contains(w))
        })
        .collect();
    assert_eq!(missing, Vec::<&str>::new(), "{when}");
    assert_eq!(tidy::lay_out(snapshot).0, Vec::new(), "{when}");
}

/// Every storey with devices on circuits is on a sheet of the electrical plans: its own, or that
/// of a storey with the same walls.
fn wired(snapshot: &Snapshot, when: &str) {
    let walls = |storey| {
        let mut found: Vec<String> = spatial::walls(snapshot, storey)
            .iter()
            .filter_map(|o| Wall::of(snapshot, o))
            .map(|w| format!("{:.2?}", w.plain_footprint()))
            .collect();
        found.sort();
        found
    };
    let shown: Vec<_> = view::all(snapshot)
        .iter()
        .filter(|v| {
            view_settings::of_view(snapshot, v.id, plan::DISCIPLINE_VIEW).as_deref()
                == Some("electrical")
                && sheet::viewport_of_view(snapshot, v.id).is_some()
        })
        .filter_map(|v| v.header.owner)
        .map(walls)
        .collect();
    for load in circuit::all(snapshot).iter().flat_map(|c| &c.loads) {
        let Some(storey) = spatial::get(snapshot, *load).and_then(|o| o.header.owner) else {
            continue;
        };
        assert!(
            shown.contains(&walls(storey)),
            "{when}: a storey with devices has no electrical plan on a sheet"
        );
    }
}

/// The devices on circuits.
fn circuited(snapshot: &Snapshot) -> usize {
    circuit::all(snapshot).iter().map(|c| c.loads.len()).sum()
}

/// The name of the highest storey with walls of the first building, and the building.
fn top(snapshot: &Snapshot) -> (String, String) {
    let building = spatial::buildings(snapshot).remove(0);
    let storey = spatial::storeys(snapshot, building.id)
        .into_iter()
        .rfind(|s| !spatial::walls(snapshot, s.storey.id).is_empty())
        .unwrap()
        .storey;
    (storey.id.to_string(), building.id.to_string())
}

fn stays_in_order(text: &str) {
    let registry = archbuilder_commands::registry().unwrap();
    let mut now = generated(&registry, text);
    in_order(&now, "as generated");
    let (highest, building) = top(&now);
    let wired_there = circuit::all(&now)
        .iter()
        .flat_map(|c| &c.loads)
        .filter_map(|l| spatial::get(&now, *l))
        .any(|o| o.header.owner.is_some_and(|s| s.to_string() == highest));
    let before = circuited(&now);
    now = edited(&registry, &now, "add_storey", json!({"copy_of": highest}));
    in_order(&now, "after add_storey");
    assert!(!wired_there || circuited(&now) > before, "no new circuits");
    wired(&now, "after add_storey");
    now = edited(
        &registry,
        &now,
        "extend_building",
        json!({"side": "east", "distance": 6.0, "building": building}),
    );
    in_order(&now, "after extend_building");
    wired(&now, "after extend_building");
    let (highest, _) = top(&now);
    now = edited(&registry, &now, "remove_storey", json!({"storey": highest}));
    in_order(&now, "after remove_storey");
    wired(&now, "after remove_storey");
}

#[test]
fn the_drawings_of_a_house_stay_in_order_through_edits() {
    stays_in_order("Bahçeli iki katlı 3 yatak odalı ev");
}

#[test]
fn the_drawings_of_an_apartment_block_stay_in_order_through_edits() {
    stays_in_order("2 katlı 4 daireli apartman");
}

/// The plans of the services leave the garage and its door out; the ground floor plan shows them.
fn garage_on_its_own_plan(now: &Snapshot, storey: ObjectId, views: &[Arc<Object>]) {
    let mut garage: Vec<_> = spatial::walls(now, storey)
        .iter()
        .filter(|o| Wall::of(now, o).is_some_and(|w| w.thickness < 0.3 && w.start[0] > 9.0))
        .map(|o| o.id)
        .collect();
    let doors: Vec<_> = garage
        .iter()
        .flat_map(|id| insert::hosted(now, *id))
        .map(|(o, _)| o.id)
        .collect();
    assert!(!doors.is_empty());
    garage.extend(doors);
    for v in views {
        let hidden = PlanView::from_values(&v.values).unwrap().hidden;
        let services = view_settings::of_view(now, v.id, plan::DISCIPLINE_VIEW)
            .is_some_and(|d| ["structure", "mechanical", "electrical"].contains(&d.as_str()));
        assert!(
            garage.iter().all(|w| hidden.contains(w) == services),
            "{:?}",
            types::text(&v.values, 0)
        );
    }
}

#[test]
fn no_outer_chain_or_mark_lies_over_a_garage_beside_the_house() {
    let registry = archbuilder_commands::registry().unwrap();
    let now = generated(&registry, "Bahçeli iki katlı 3 yatak odalı ev");
    let input = json!({"kind": "garage", "side": "east"});
    let now = edited(&registry, &now, "add_outbuilding", input);
    let building = spatial::buildings(&now).remove(0);
    let storey = spatial::storeys(&now, building.id).remove(0).storey.id;
    let walls: Vec<Wall> = spatial::walls(&now, storey)
        .iter()
        .filter_map(|o| Wall::of(&now, o))
        .collect();
    let boxes: Vec<[f64; 4]> = walls
        .iter()
        .map(|w| {
            let points = w.plain_footprint();
            points.iter().fold(
                [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                |[a, b, c, d], p| [a.min(p[0]), b.min(p[1]), c.max(p[0]), d.max(p[1])],
            )
        })
        .collect();
    let east = boxes.iter().map(|b| b[2]).fold(f64::MIN, f64::max);
    let views = view::of_storey(&now, storey);
    let mut farthest = f64::MIN;
    let mut chains = 0;
    for entry in views.iter().flat_map(|v| annotation::of_view(&now, v.id)) {
        let a = &entry.annotation;
        let Some(anchor) = a.anchors.first().filter(|p| p.role == Role::Start) else {
            continue;
        };
        let Some(wall) = anchor
            .object
            .and_then(|id| Wall::of(&now, spatial::get(&now, id)?.as_ref()))
        else {
            continue;
        };
        // The garage measures itself on its own, thinner walls.
        if wall.thickness < 0.3 {
            continue;
        }
        let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
        let length = d[0].hypot(d[1]);
        let out = [-d[1] / length * a.offset, d[0] / length * a.offset];
        let ends = [wall.start, wall.end].map(|p| [p[0] + out[0], p[1] + out[1]]);
        let line = [
            ends[0][0].min(ends[1][0]),
            ends[0][1].min(ends[1][1]),
            ends[0][0].max(ends[1][0]),
            ends[0][1].max(ends[1][1]),
        ];
        chains += 1;
        for b in &boxes {
            assert!(
                line[2] <= b[0] + 0.01
                    || line[0] >= b[2] - 0.01
                    || line[3] <= b[1] + 0.01
                    || line[1] >= b[3] - 0.01,
                "a chain at {line:?} runs over a wall at {b:?}"
            );
        }
        if out[0] > 0.0 {
            farthest = farthest.max(line[2]);
        }
    }
    assert!(chains >= 8 && farthest > east, "{chains} {farthest} {east}");
    garage_on_its_own_plan(&now, storey, &views);
    // The grid heads, section ends and the elevation's mark on that side stand past the chains.
    let datums = [types::GRID, types::MODEL_VIEW]
        .iter()
        .flat_map(|k| spatial::children(&now, k, building.id));
    for object in datums {
        let line = ModelView::from_values(&object.values)
            .and_then(|v| v.line)
            .or_else(|| {
                archbuilder_model::datum::Grid::from_values(&object.values)
                    .map(|g| (g.start, g.end))
            });
        let Some((a, b)) = line else {
            continue;
        };
        for x in [a[0], b[0]] {
            assert!(
                x <= east || x > farthest,
                "a head or mark at {x} within the chains, which end at {farthest}"
            );
        }
    }
}

#[test]
fn a_storey_copied_from_the_ground_floor_takes_no_trees_or_cars_along() {
    let registry = archbuilder_commands::registry().unwrap();
    let now = generated(&registry, "Bahçeli tek katlı 3 yatak odalı ev");
    let ground = spatial::storeys(&now, spatial::buildings(&now)[0].id)
        .remove(0)
        .storey
        .id;
    let input = json!({"copy_of": ground.to_string()});
    let now = edited(&registry, &now, "add_storey", input);
    let building = spatial::buildings(&now).remove(0);
    let above = spatial::storeys(&now, building.id).remove(1).storey.id;
    let corners: Vec<[f64; 2]> = spatial::walls(&now, above)
        .iter()
        .filter_map(|o| Wall::of(&now, o))
        .flat_map(|w| w.plain_footprint())
        .collect();
    let within = |p: [f64; 2]| {
        [0, 1]
            .iter()
            .all(|&i| corners.iter().any(|c| c[i] <= p[i]) && corners.iter().any(|c| c[i] >= p[i]))
    };
    let components = spatial::children(&now, types::COMPONENT, above);
    assert!(!components.is_empty());
    for c in components.iter().filter_map(|o| Component::of(o)) {
        assert!(within(c.origin), "{:?} stands outside the walls", c.origin);
    }
    in_order(&now, "a storey on a bungalow");
    wired(&now, "a storey on a bungalow");
}
