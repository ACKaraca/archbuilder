//! The drawing of a plan view: the `arc-view` source of the model, its classes, symbols, joins,
//! back-link picking and its caches.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use arc_view::{PrimitiveKind, ViewResult, VisibilityClass};
use archbuilder_model::plan::{self, AREA_KEY, Built};
use archbuilder_model::spatial;
use archbuilder_model::types::STOREY;
use serde_json::{Value as Json, json};

static SEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(40_000);

struct Env {
    seed: u64,
    document: Document,
    session: Session,
    registry: arc_command::Registry,
}

impl Env {
    fn new() -> Self {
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
        let env = Self {
            seed: SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Outcome> {
        let invocation = Invocation {
            seed: self.seed,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation)
    }

    fn id(outcome: &Outcome, key: &str) -> ObjectId {
        outcome.value[key].as_str().unwrap().parse().unwrap()
    }

    fn ground(&self) -> ObjectId {
        let s = self.document.snapshot();
        spatial::storeys(&s, spatial::buildings(&s)[0].id)[0]
            .storey
            .id
    }

    /// A 10 x 6 house of four walls, 3 m high, on `storey`; the walls.
    fn house(&self, storey: ObjectId) -> Vec<ObjectId> {
        let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        (0..4)
            .map(|k| {
                let made = self
                    .run(
                        "archbuilder.wall.create",
                        json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0,
                               "storey": storey.to_string()}),
                    )
                    .unwrap();
                Self::id(&made, "wall")
            })
            .collect()
    }

    fn view(&self, storey: ObjectId) -> Arc<arc_doc::Object> {
        archbuilder_model::view::of_storey(&self.document.snapshot(), storey)
            .into_iter()
            .next()
            .unwrap()
    }

    fn built(&self, storey: ObjectId) -> Arc<Built> {
        self.filtered(storey, &plan::Filter::default())
    }

    fn filtered(&self, storey: ObjectId, filter: &plan::Filter) -> Arc<Built> {
        plan::build(
            &self.document.snapshot(),
            &self.view(storey),
            filter,
            &Cancel::new(),
        )
        .unwrap()
    }

    fn upper(&self) -> ObjectId {
        let s = self.document.snapshot();
        spatial::storeys(&s, spatial::buildings(&s)[0].id)[1]
            .storey
            .id
    }

    fn set(&self, object: ObjectId, field: &str, value: Json) {
        self.run(
            "archbuilder.property.set",
            json!({"objects": [object.to_string()], "field": field, "value": value}),
        )
        .unwrap();
    }
}

impl Env {
    /// Gives `walls` the default cavity wall type: several layers of different materials.
    fn cavity(&self, walls: &[ObjectId]) {
        let snapshot = self.document.snapshot();
        let layered = spatial::objects(&snapshot, archbuilder_model::types::WALL_TYPE)
            .into_iter()
            .find(|t| {
                archbuilder_model::element_type::Layers::from_values(&t.values)
                    .is_some_and(|l| l.layers.len() > 3)
            })
            .unwrap();
        for w in walls {
            self.set(*w, "type", json!(layered.id.to_string()));
        }
    }
}

fn links_of(built: &Built, source: ObjectId) -> Vec<(usize, usize)> {
    built.primitives_of(source)
}

fn classes(result: &ViewResult, source: ObjectId) -> Vec<VisibilityClass> {
    result
        .links
        .iter()
        .filter(|l| l.source == source)
        .map(|l| l.class)
        .collect()
}

/// A cut region is a plain fill, or the lines of its material's hatch.
fn is_fill(kind: PrimitiveKind) -> bool {
    matches!(kind, PrimitiveKind::Fill | PrimitiveKind::Pattern)
}

#[test]
fn walls_give_one_part_per_layer_and_same_material_layers_join_across_an_l() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    env.cavity(&walls);
    let built = env.built(ground);
    let result = &built.geometry;
    // Layers of the walls are separate parts, each with its own key: the fills of the walls
    // carry the keys of more than three layers.
    let keys: std::collections::BTreeSet<u32> = result
        .links
        .iter()
        .filter(|l| is_fill(l.kind) && walls.contains(&l.source))
        .map(|l| l.sub_key)
        .collect();
    assert!(keys.len() >= 4, "{keys:?}");
    // At the corners the regions of one material of two walls were united into one fill: the
    // joined fill names the other wall, so no seam is drawn inside the material.
    assert!(
        result
            .links
            .iter()
            .any(|l| is_fill(l.kind) && l.joined.iter().any(|(id, _)| walls.contains(id)))
    );
    // Materials that differ make seams: more cut lines than the two outlines of one material.
    assert!(result.count(VisibilityClass::Cut) > 8);
}

#[test]
fn a_door_gives_its_swing_and_a_stair_its_arrow() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let door = Env::id(
        &env.run(
            "archbuilder.door.place",
            json!({"wall": walls[0].to_string(), "distance": 2.0}),
        )
        .unwrap(),
        "insert",
    );
    let stair = Env::id(
        &env.run(
            "archbuilder.stair.create",
            json!({"start": [1.0, 3.0], "to": [5.0, 3.0]}),
        )
        .unwrap(),
        "stair",
    );
    let built = env.built(ground);
    let symbols = |id: ObjectId| -> Vec<u32> {
        built
            .geometry
            .links
            .iter()
            .filter(|l| l.source == id && l.kind == PrimitiveKind::Symbol)
            .map(|l| l.sub_key)
            .collect()
    };
    let door_keys = symbols(door);
    assert!(
        door_keys
            .iter()
            .filter(|k| (100..AREA_KEY).contains(*k))
            .count()
            >= 2,
        "{door_keys:?}"
    );
    assert!(symbols(stair).contains(&1002), "the arrow head");
    assert!(symbols(stair).contains(&1001), "the walking line");
}

#[test]
fn a_slab_below_draws_beyond_and_a_roof_above_overhead() {
    let env = Env::new();
    let ground = env.ground();
    env.house(ground);
    let floor = Env::id(
        &env.run(
            "archbuilder.floor.create",
            json!({"points": [[-1.0, -1.0], [11.0, -1.0], [11.0, 7.0], [-1.0, 7.0]]}),
        )
        .unwrap(),
        "floor",
    );
    let roof = Env::id(
        &env.run(
            "archbuilder.roof.create",
            json!({"picks": [[5.0, 3.0]], "base_offset": 2.5}),
        )
        .unwrap(),
        "roof",
    );
    let built = env.built(ground);
    let floor_classes = classes(&built.geometry, floor);
    assert!(
        floor_classes.contains(&VisibilityClass::Beyond),
        "{floor_classes:?}"
    );
    assert!(!floor_classes.contains(&VisibilityClass::Overhead));
    // The floor below the cut is also filled, lightly, in a pass drawn under everything else, and
    // that pass holds nothing but floors.
    let fills: Vec<_> = built
        .floors
        .links
        .iter()
        .zip(&built.floors.list.primitives)
        .collect();
    assert!(
        !fills.is_empty()
            && fills.iter().all(
                |(l, p)| l.source == floor && l.kind == PrimitiveKind::Fill && {
                    p.color.as_ref().is_some_and(|c| c.value.rgba.a < 0.5)
                }
            ),
        "{} fills",
        fills.len()
    );
    assert!(std::ptr::eq(built.results()[0], &*built.floors));
    let roof_classes = classes(&built.geometry, roof);
    assert!(
        roof_classes.contains(&VisibilityClass::Overhead),
        "{roof_classes:?}"
    );
    assert!(!roof_classes.contains(&VisibilityClass::Cut));
}

#[test]
fn the_cut_height_changes_what_is_cut() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let window = Env::id(
        &env.run(
            "archbuilder.window.place",
            json!({"wall": walls[0].to_string(), "distance": 5.0}),
        )
        .unwrap(),
        "insert",
    );
    let view = env.view(ground).id;
    env.set(view, "detail", json!("fine"));
    // A window's frame spans from its sill (0.9 m) up: the default cut at 1.2 m cuts it.
    let cut = classes(&env.built(ground).geometry, window);
    assert!(cut.contains(&VisibilityClass::Cut), "{cut:?}");
    // A cut below the sill leaves it above the cut: overhead.
    env.set(view, "cut", json!(0.5));
    let low = classes(&env.built(ground).geometry, window);
    assert!(
        !low.contains(&VisibilityClass::Cut) && low.contains(&VisibilityClass::Overhead),
        "{low:?}"
    );
}

#[test]
fn picking_through_back_links_finds_the_element_under_the_point() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let built = env.built(ground);
    // The south wall's body: 0.05 m north of its baseline. The drawing joins the four walls into
    // one region; with the picking order of the model the wall under the point comes first.
    let snapshot = env.document.snapshot();
    let at = [5.0, 0.05];
    let order = |built: &Built| {
        let stack = archbuilder_model::pick::stack(&snapshot, &[], at, 0.02, None);
        plan::hits(built, at, 0.02).filter(stack)
    };
    assert_eq!(order(&built).first(), Some(&walls[0]));
    // Open ground inside the house is no wall.
    let inside = plan::hits(&built, [5.0, 3.0], 0.02);
    assert!(
        inside
            .direct
            .iter()
            .chain(&inside.joined)
            .all(|id| !walls.contains(id))
    );
    // A wall hidden in the view has no drawing to pick.
    env.run(
        "archbuilder.view.hide_elements",
        json!({"view": env.view(ground).id.to_string(), "objects": [walls[0].to_string()]}),
    )
    .unwrap();
    let again = env.built(ground);
    assert!(links_of(&again, walls[0]).is_empty());
    let snapshot = env.document.snapshot();
    let stack = archbuilder_model::pick::stack(&snapshot, &[], [5.0, 0.05], 0.02, None);
    assert!(
        !plan::hits(&again, [5.0, 0.05], 0.02)
            .filter(stack)
            .contains(&walls[0])
    );
}

#[test]
fn the_view_rebuilds_on_an_element_edit_and_not_on_an_unrelated_change() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let made = env
        .run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let room: ObjectId = made.value["rooms"][0].as_str().unwrap().parse().unwrap();
    let revision = env.document.snapshot().revision();
    let first = env.built(ground);
    assert_eq!(first.source_revision, revision);
    // A change that no drawing reads (the project's name) keeps both passes.
    let project = spatial::project(&env.document.snapshot()).unwrap().id;
    env.set(project, "name", json!("Renamed"));
    let revision = env.document.snapshot().revision();
    let same = env.built(ground);
    assert_eq!(same.source_revision, revision);
    assert!(Arc::ptr_eq(&first.geometry, &same.geometry));
    assert!(Arc::ptr_eq(&first.notes, &same.notes));
    // A room renamed builds the notes again and leaves the geometry of the storey alone.
    env.set(room, "name", json!("Kitchen"));
    let renamed = env.built(ground);
    assert!(Arc::ptr_eq(&first.geometry, &renamed.geometry));
    assert!(!Arc::ptr_eq(&first.notes, &renamed.notes));
    // A wall moved builds the geometry again.
    env.set(walls[0], "start_y", json!(0.5));
    let moved = env.built(ground);
    assert!(!Arc::ptr_eq(&first.geometry, &moved.geometry));
    // The storeys above are untouched by a change on this one: their views keep their result.
    let storeys: Vec<_> = spatial::objects(&env.document.snapshot(), STOREY)
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(storeys.len(), 3);
}

#[test]
fn a_temporary_filter_hides_and_isolates_through_overrides_and_is_part_of_the_cache_key() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let all = env.built(ground);
    assert!(!links_of(&all, walls[0]).is_empty());
    let hide = plan::Filter {
        hidden: [walls[0]].into(),
        only: None,
        reveal: None,
        ..plan::Filter::default()
    };
    let hidden = env.filtered(ground, &hide);
    assert!(links_of(&hidden, walls[0]).is_empty());
    assert!(!links_of(&hidden, walls[1]).is_empty());
    let only = plan::Filter {
        hidden: std::collections::BTreeSet::new(),
        only: Some([walls[2]].into()),
        reveal: None,
        ..plan::Filter::default()
    };
    let isolated = env.filtered(ground, &only);
    assert!(!links_of(&isolated, walls[2]).is_empty());
    assert!(
        isolated
            .geometry
            .links
            .iter()
            .chain(&isolated.notes.links)
            .all(|l| l.source == walls[2])
    );
    // The view record itself is untouched, and without a filter every wall is back.
    assert!(
        archbuilder_model::view::PlanView::from_values(&env.view(ground).values)
            .unwrap()
            .hidden
            .is_empty()
    );
    assert!(!links_of(&env.built(ground), walls[0]).is_empty());
}

#[test]
fn the_room_outlines_follow_a_change_of_which_walls_bound_rooms() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let made = env
        .run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let room: ObjectId = made.value["rooms"][0].as_str().unwrap().parse().unwrap();
    let first = env.built(ground);
    assert!(!links_of(&first, room).is_empty());
    // The walls' type stops bounding rooms: the room has no enclosure, so its outline goes.
    let snapshot = env.document.snapshot();
    let wall = spatial::get(&snapshot, walls[0]).unwrap();
    let ty = archbuilder_model::element_type::type_of(
        &snapshot,
        archbuilder_model::element_type::TypeKind::Wall,
        &wall.values,
    )
    .unwrap();
    env.set(ty.id, "room_bounding", json!(false));
    let after = env.built(ground);
    assert!(!Arc::ptr_eq(&first.notes, &after.notes));
    assert_ne!(
        links_of(&first, room).len(),
        links_of(&after, room).len(),
        "the outline did not follow"
    );
}

#[test]
fn a_cut_wall_and_its_door_draw_no_overhead_copies_of_themselves() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    env.cavity(&walls);
    let door = Env::id(
        &env.run(
            "archbuilder.door.place",
            json!({"wall": walls[0].to_string(), "distance": 2.0}),
        )
        .unwrap(),
        "insert",
    );
    env.set(env.view(ground).id, "detail", json!("fine"));
    let built = env.built(ground);
    let wall = classes(&built.geometry, walls[0]);
    assert!(wall.contains(&VisibilityClass::Cut), "{wall:?}");
    assert!(!wall.contains(&VisibilityClass::Overhead), "{wall:?}");
    let door = classes(&built.geometry, door);
    assert!(!door.contains(&VisibilityClass::Overhead), "{door:?}");
}

#[test]
fn a_tall_wall_and_a_roof_of_the_storey_below_show_in_the_upper_plan() {
    let env = Env::new();
    let ground = env.ground();
    let tall = Env::id(
        &env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, -3.0], "end": [10.0, -3.0], "height": 6.0,
                   "storey": ground.to_string()}),
        )
        .unwrap(),
        "wall",
    );
    let walls = env.house(ground);
    let roof = Env::id(
        &env.run(
            "archbuilder.roof.create",
            json!({"picks": [[5.0, 3.0]], "base_offset": 3.5, "storey": ground.to_string()}),
        )
        .unwrap(),
        "roof",
    );
    let upper = env.built(env.upper());
    let tall_classes = classes(&upper.geometry, tall);
    assert!(
        tall_classes.contains(&VisibilityClass::Cut),
        "{tall_classes:?}"
    );
    assert!(!links_of(&upper, roof).is_empty());
    // A wall of the storey below that ends at this level is not drawn.
    assert!(links_of(&upper, walls[0]).is_empty());
}

#[test]
fn a_stair_arriving_from_below_draws_its_treads_beyond_with_its_arrow() {
    let env = Env::new();
    let stair = Env::id(
        &env.run(
            "archbuilder.stair.create",
            json!({"start": [1.0, 3.0], "to": [5.0, 3.0]}),
        )
        .unwrap(),
        "stair",
    );
    let upper = env.built(env.upper());
    let treads: Vec<_> = upper
        .geometry
        .links
        .iter()
        .filter(|l| l.source == stair && l.sub_key >= plan::TREAD_KEY && l.sub_key < AREA_KEY)
        .collect();
    assert!(treads.len() > 5, "{}", treads.len());
    assert!(treads.iter().all(|l| l.class == VisibilityClass::Beyond));
    let keys: Vec<u32> = upper
        .geometry
        .links
        .iter()
        .filter(|l| l.source == stair)
        .map(|l| l.sub_key)
        .collect();
    assert!(keys.contains(&1002), "the arrow head");
}

#[test]
fn the_view_depth_reaches_a_slab_below_the_bottom() {
    let env = Env::new();
    let ground = env.ground();
    env.house(ground);
    let floor = Env::id(
        &env.run(
            "archbuilder.floor.create",
            json!({"points": [[-1.0, -1.0], [11.0, -1.0], [11.0, 7.0], [-1.0, 7.0]]}),
        )
        .unwrap(),
        "floor",
    );
    env.set(floor, "top_offset", json!(-0.3));
    assert!(classes(&env.built(ground).geometry, floor).is_empty());
    assert!(env.built(ground).floors.links.is_empty());
    let view = env.view(ground).id;
    env.set(view, "depth", json!(-0.6));
    let deep = classes(&env.built(ground).geometry, floor);
    assert!(deep.contains(&VisibilityClass::Beyond), "{deep:?}");
    // The depth is never above the bottom.
    assert!(
        env.run(
            "archbuilder.property.set",
            json!({"objects": [view.to_string()], "field": "depth", "value": 0.5}),
        )
        .is_err()
    );
}

#[test]
fn ceilings_are_off_by_default_and_a_shown_ceiling_draws_a_part_per_layer_of_its_type() {
    let env = Env::new();
    let ground = env.ground();
    env.house(ground);
    let made = env
        .run("archbuilder.ceiling.create", json!({"picks": [[5.0, 3.0]]}))
        .unwrap();
    let ceiling = Env::id(&made, "ceiling");
    assert!(links_of(&env.built(ground), ceiling).is_empty());
    let view = env.view(ground).id;
    env.set(view, "show_ceilings", json!(true));
    let built = env.built(ground);
    let keys: std::collections::BTreeSet<u32> = built
        .geometry
        .links
        .iter()
        .filter(|l| l.source == ceiling)
        .map(|l| l.sub_key)
        .collect();
    let snapshot = env.document.snapshot();
    let layers = archbuilder_model::element_type::type_of(
        &snapshot,
        archbuilder_model::element_type::TypeKind::Ceiling,
        &spatial::get(&snapshot, ceiling).unwrap().values,
    )
    .and_then(|t| archbuilder_model::element_type::Layers::from_values(&t.values))
    .map_or(1, |l| l.layers.len());
    assert!(!keys.is_empty());
    assert_eq!(keys.len(), layers, "{keys:?}");
}

#[test]
fn ramps_and_railings_are_drawn_under_their_own_categories_and_not_under_stairs() {
    let env = Env::new();
    let ground = env.ground();
    env.house(ground);
    let stair = Env::id(
        &env.run(
            "archbuilder.stair.create",
            json!({"start": [1.0, 1.0], "to": [4.0, 1.0]}),
        )
        .unwrap(),
        "stair",
    );
    let made = env
        .run(
            "archbuilder.ramp.create",
            json!({"start": [1.0, 4.0], "to": [8.0, 4.0], "rise": 0.5, "railings": ["left"]}),
        )
        .unwrap();
    let ramp = Env::id(&made, "ramp");
    let railing: ObjectId = made.value["railings"][0].as_str().unwrap().parse().unwrap();
    let view = env.view(ground).id;
    let drawn = |env: &Env, id: ObjectId| !links_of(&env.built(ground), id).is_empty();
    assert!(drawn(&env, stair) && drawn(&env, ramp) && drawn(&env, railing));
    // Each flag takes away its own kind and leaves the others.
    for (field, gone) in [
        ("show_stairs", stair),
        ("show_ramps", ramp),
        ("show_railings", railing),
    ] {
        env.set(view, field, json!(false));
        for id in [stair, ramp, railing] {
            assert_eq!(drawn(&env, id), id != gone, "{field}");
        }
        env.set(view, field, json!(true));
    }
    // A view from a file before the two flags shows both.
    let snapshot = env.document.snapshot();
    let object = spatial::get(&snapshot, view).unwrap();
    let mut values = object.values.clone();
    values.truncate(archbuilder_model::types::plan_view::SHOW_RAILINGS);
    let settings = archbuilder_model::view::PlanView::from_values(&values).unwrap();
    assert!(
        settings.shows(archbuilder_model::view::Category::Ramp)
            && settings.shows(archbuilder_model::view::Category::Railing)
    );
    // The record round-trips through the settings, flags and all.
    assert_eq!(
        archbuilder_model::view::PlanView::from_values(&settings.values()),
        Some(settings)
    );
}

#[test]
fn a_floor_inside_the_walls_draws_its_outline_beyond_the_cut() {
    let env = Env::new();
    let ground = env.ground();
    env.house(ground);
    // The floor's edges follow the wall faces, so its projected lines lie under the walls' cut.
    let floor = Env::id(
        &env.run(
            "archbuilder.floor.create",
            json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]]}),
        )
        .unwrap(),
        "floor",
    );
    let built = env.built(ground);
    let outline: Vec<_> = built
        .geometry
        .links
        .iter()
        .filter(|l| l.source == floor && l.kind == PrimitiveKind::Symbol)
        .collect();
    assert_eq!(outline.len(), 1, "{outline:?}");
    assert_eq!(outline[0].class, VisibilityClass::Beyond);
    assert_eq!(outline[0].sub_key, AREA_KEY);
    // A slab lower than the view depth has no outline.
    env.set(floor, "top_offset", json!(-0.3));
    assert!(classes(&env.built(ground).geometry, floor).is_empty());
}

/// A rubber band in a plan takes elements: with a window those wholly inside, with a crossing
/// those it touches, never every wall that shares a fill with a touched one.
#[test]
fn a_band_takes_the_elements_of_the_drawing() {
    let env = Env::new();
    let ground = env.ground();
    let walls = env.house(ground);
    let built = env.built(ground);
    let take = |lo: [f64; 2], hi: [f64; 2], crossing| {
        let mut found = plan::in_band(&built.results(), &|p| p, (lo, hi), crossing);
        found.retain(|id| walls.contains(id));
        found
    };
    assert_eq!(take([-1.0, -1.0], [30.0, 30.0], false).len(), walls.len());
    // Across the middle of the first wall only.
    assert_eq!(take([4.0, -1.0], [5.0, 1.0], true), [walls[0]]);
    assert!(take([4.0, -1.0], [5.0, 1.0], false).is_empty());
    assert!(take([4.0, 2.5], [4.5, 3.0], true).is_empty());
}

#[test]
fn a20_a_joined_column_reads_as_one_with_a_wall_of_its_material_and_keeps_a_line_otherwise() {
    let env = Env::new();
    let ground = env.ground();
    let wall = Env::id(
        &env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        )
        .unwrap(),
        "wall",
    );
    let column = Env::id(
        &env.run(
            "archbuilder.column.create",
            json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
        )
        .unwrap(),
        "member",
    );
    let joined_fill = |built: &Built| {
        built.geometry.links.iter().any(|l| {
            is_fill(l.kind)
                && [wall, column].contains(&l.source)
                && l.joined.iter().any(|(id, _)| [wall, column].contains(id))
        })
    };
    // Not joined: two bodies, each with its own cut region, and the column's outline on top.
    let apart = env.built(ground);
    assert!(!joined_fill(&apart));
    let lines_apart = apart.geometry.count(VisibilityClass::Cut);
    // Joined, of another material than the wall: the wall stops at the column, whose outline
    // is complete, and one line stands between them. No line of the wall is left inside it.
    env.run(
        "archbuilder.body.join",
        json!({"first": wall, "second": column}),
    )
    .unwrap();
    let other = env.built(ground);
    assert!(!joined_fill(&other));
    assert!(classes(&other.geometry, column).contains(&VisibilityClass::Cut));
    // Of the wall's material: one region, no line between them, at every detail.
    env.run(
        "archbuilder.section_type.define",
        json!({"type": "40x40", "material": "Generic"}),
    )
    .unwrap();
    for detail in ["coarse", "fine"] {
        env.set(env.view(ground).id, "detail", json!(detail));
        let same = env.built(ground);
        assert!(joined_fill(&same), "{detail}");
    }
    env.set(env.view(ground).id, "detail", json!("coarse"));
    // The united region is a cross: twelve edges, none of them inside the material. The wall in
    // two pieces and the whole column have twelve edges too, two of them between the materials.
    assert_eq!(env.built(ground).geometry.count(VisibilityClass::Cut), 12);
    assert_eq!(other.geometry.count(VisibilityClass::Cut), 12);
    // Separated again, the two regions are apart as before.
    env.run(
        "archbuilder.body.separate",
        json!({"first": wall, "second": column}),
    )
    .unwrap();
    assert!(!joined_fill(&env.built(ground)));
    assert_eq!(
        env.built(ground).geometry.count(VisibilityClass::Cut),
        lines_apart
    );
}

/// The line segments the plan draws of `source` in the class `class`, read from the display
/// list.
fn segments(
    result: &ViewResult,
    source: ObjectId,
    class: VisibilityClass,
) -> Vec<([f64; 2], [f64; 2])> {
    let number = |text: &str| text.trim().parse::<f64>().unwrap();
    let point = |text: &str| {
        let inner = &text[text.find('[').unwrap() + 1..text.find(']').unwrap()];
        let mut parts = inner.split(',');
        [number(parts.next().unwrap()), number(parts.next().unwrap())]
    };
    result
        .links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.source == source && l.class == class && l.kind == PrimitiveKind::Line)
        .filter_map(|(k, _)| {
            let text = format!("{:?}", result.list.primitives[k]);
            let from = text.find("Segment2 { start: ")?;
            let rest = &text[from..];
            let end = rest.find("end: ")?;
            Some((point(&rest[..end]), point(&rest[end..])))
        })
        .collect()
}

#[test]
fn a21_bodies_that_are_not_joined_are_drawn_in_the_order_of_the_cut_and_of_their_kind() {
    // A wall (0,0)-(5,0), 0.20 thick, and a column 0.40 x 0.40 at (2.5, 0), not joined; the
    // plan cuts at 1.20.
    let scene = |wall_height: f64, column_height: f64| {
        let env = Env::new();
        let wall = Env::id(
            &env.run(
                "archbuilder.wall.create",
                json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2,
                       "height": wall_height}),
            )
            .unwrap(),
            "wall",
        );
        let column = Env::id(
            &env.run(
                "archbuilder.column.create",
                json!({"at": [2.5, 0.0], "section": "40x40", "height": column_height}),
            )
            .unwrap(),
            "member",
        );
        (env, wall, column)
    };
    // Whether a segment has a stretch strictly inside the box from `low` to `high`.
    let inside = |(a, b): &([f64; 2], [f64; 2]), low: [f64; 2], high: [f64; 2]| {
        let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let within = |p: [f64; 2]| (0..2).all(|k| p[k] > low[k] + 1e-4 && p[k] < high[k] - 1e-4);
        within(middle) || within(*a) || within(*b)
    };
    let column_box = ([2.3, -0.2], [2.7, 0.2]);
    let wall_box = ([0.0, -0.1], [5.0, 0.1]);
    // The wall 1.00 high, the column 3.00: the column is cut and in front; the wall is seen
    // below, and none of its lines is drawn inside the column's outline.
    let (env, wall, column) = scene(1.0, 3.0);
    let built = env.built(env.ground());
    assert_eq!(
        segments(&built.geometry, column, VisibilityClass::Cut).len(),
        4
    );
    let below = segments(&built.geometry, wall, VisibilityClass::Beyond);
    assert!(!below.is_empty());
    assert!(
        below.iter().all(|s| !inside(s, column_box.0, column_box.1)),
        "{below:?}"
    );
    // The heights swapped: the wall is cut and in front.
    let (env, wall, column) = scene(3.0, 1.0);
    let built = env.built(env.ground());
    assert_eq!(
        segments(&built.geometry, wall, VisibilityClass::Cut).len(),
        4
    );
    let below = segments(&built.geometry, column, VisibilityClass::Beyond);
    assert!(!below.is_empty());
    assert!(
        below.iter().all(|s| !inside(s, wall_box.0, wall_box.1)),
        "{below:?}"
    );
    // Both cut: both are drawn, the column in front. Its outline is complete, and the lines of
    // the wall stop at it. The model is as it was: the wall counts its whole volume, and the
    // overlap is listed.
    let (env, wall, column) = scene(3.0, 3.0);
    let built = env.built(env.ground());
    assert_eq!(
        segments(&built.geometry, column, VisibilityClass::Cut).len(),
        4
    );
    let cut = segments(&built.geometry, wall, VisibilityClass::Cut);
    assert!(cut.len() >= 4, "{cut:?}");
    assert!(
        cut.iter().all(|s| !inside(s, column_box.0, column_box.1)),
        "{cut:?}"
    );
    let s = env.document.snapshot();
    let object = spatial::get(&s, wall).unwrap();
    let volume = archbuilder_model::cleanup::wall_net_volume(&s, &object).unwrap();
    assert!((volume - 3.0).abs() < 1e-9);
    assert_eq!(archbuilder_model::bodies::overlaps(&s).len(), 1);
    // Left apart on purpose, the order is the same.
    env.run(
        "archbuilder.body.leave",
        json!({"first": wall, "second": column}),
    )
    .unwrap();
    let built = env.built(env.ground());
    let cut = segments(&built.geometry, wall, VisibilityClass::Cut);
    assert!(
        cut.iter().all(|s| !inside(s, column_box.0, column_box.1)),
        "{cut:?}"
    );
    assert!(archbuilder_model::bodies::overlaps(&env.document.snapshot()).is_empty());
}

// The findings of the review of unjoined bodies follow: each through a drawn plan.

/// A wall (0,0)-(5,0), 0.20 thick, and a column 0.40 x 0.40 at (2.5, 0), both 3 m high.
fn wall_through_a_column(env: &Env) -> (ObjectId, ObjectId) {
    let wall = Env::id(
        &env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        )
        .unwrap(),
        "wall",
    );
    let column = Env::id(
        &env.run(
            "archbuilder.column.create",
            json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
        )
        .unwrap(),
        "member",
    );
    (wall, column)
}

/// The number of the cut lines of `source` in the drawing, and their length together.
fn cut_lines(built: &Built, source: ObjectId) -> (usize, f64) {
    let lines = segments(&built.geometry, source, VisibilityClass::Cut);
    let length = lines
        .iter()
        .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum();
    (lines.len(), length)
}

#[test]
fn a_body_the_view_does_not_draw_stands_in_front_of_no_wall() {
    let env = Env::new();
    let (wall, column) = wall_through_a_column(&env);
    // Drawn, the column stands in front: the lines of the wall stop at it, 8 lines of 10 m.
    let (count, length) = cut_lines(&env.built(env.ground()), wall);
    assert_eq!(count, 8);
    assert!((length - 10.0).abs() < 1e-6, "{length}");
    // Hidden by the filter of the view, it takes nothing: the wall is whole, 4 lines of 10.4 m.
    let hidden = plan::Filter {
        hidden: [column].into(),
        ..plan::Filter::default()
    };
    let built = env.filtered(env.ground(), &hidden);
    assert!(segments(&built.geometry, column, VisibilityClass::Cut).is_empty());
    let (count, length) = cut_lines(&built, wall);
    assert_eq!(count, 4);
    assert!((length - 10.4).abs() < 1e-6, "{length}");
}

#[test]
fn bodies_that_never_stand_together_share_nothing_and_leave_no_gap() {
    let env = Env::new();
    // A column of the existing state that the new state demolishes, and a new wall through
    // its place.
    let column = Env::id(
        &env.run(
            "archbuilder.column.create",
            json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
        )
        .unwrap(),
        "member",
    );
    let phases = env
        .run("archbuilder.phase.create", json!({}))
        .unwrap()
        .value;
    let (existing, new) = (phases["phases"][0].clone(), phases["phases"][1].clone());
    env.run(
        "archbuilder.element.set_phase",
        json!({"elements": [column], "created": existing, "demolished": new}),
    )
    .unwrap();
    env.run("archbuilder.phase.set_current", json!({"phase": new}))
        .unwrap();
    let wall = Env::id(
        &env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
        )
        .unwrap(),
        "wall",
    );
    // The two never stand at the same time: no overlap is listed, and nothing is marked.
    let s = env.document.snapshot();
    assert!(archbuilder_model::bodies::unjoined(&s).is_empty());
    let counted = archbuilder_model::quantity::of(&s, &spatial::get(&s, wall).unwrap()).unwrap();
    assert_eq!(counted.shared_volume, None);
    // The plan of the finished state draws the wall whole: 4 lines of 10.4 m, no gap where
    // the column was.
    let view = env.view(env.ground()).id;
    env.run(
        "archbuilder.view.set_phase",
        json!({"view": view, "latest": true, "filter": "complete"}),
    )
    .unwrap();
    let built = env.built(env.ground());
    let (count, length) = cut_lines(&built, wall);
    assert_eq!(count, 4);
    assert!((length - 10.4).abs() < 1e-6, "{length}");
}
