//! View graphics: category overrides, filters, view templates and object styles change what a
//! view draws, through the commands, and undo takes them back.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::{Cancel, Color, ObjectId};
use archbuilder_model::{drawing, spatial, types, view};
use serde_json::{Value as Json, json};

const RED: [u8; 4] = [255, 0, 0, 255];

struct Env(common::Env);

impl Env {
    fn undo(&self) {
        assert!(self.0.document.undo().wait().unwrap().value);
    }

    fn redo(&self) {
        assert!(self.0.document.redo().wait().unwrap().value);
    }

    fn view(&self) -> ObjectId {
        view::all(&self.0.snapshot())[0].id
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Json> {
        self.0.run(command, params).map(|o| o.value)
    }

    /// Whether the plan `view` draws a line or fill of `id` in red.
    fn red(&self, view: ObjectId, id: ObjectId) -> bool {
        let snapshot = self.0.snapshot();
        let object = spatial::get(&snapshot, view).unwrap();
        let built = archbuilder_model::plan::build(
            &snapshot,
            &object,
            &archbuilder_model::plan::Filter::default(),
            &Cancel::new(),
        )
        .unwrap();
        let red = Color::from_srgb8(RED);
        built.results().into_iter().any(|r| {
            r.list
                .primitives
                .iter()
                .zip(&r.links)
                .any(|(p, l)| l.source == id && format!("{p:?}").contains(&format!("{red:?}")))
        })
    }
}

fn walls(env: &Env) -> (ObjectId, ObjectId) {
    let storey = spatial::objects(&env.0.snapshot(), types::STOREY)[0].id;
    for (a, b) in [([0.0, 0.0], [4.0, 0.0]), ([0.0, 3.0], [4.0, 3.0])] {
        env.run(
            "archbuilder.wall.create",
            json!({"storey": storey.to_string(), "start": a, "end": b}),
        )
        .unwrap();
    }
    let walls = spatial::walls(&env.0.snapshot(), storey);
    (walls[0].id, walls[1].id)
}

#[test]
fn a_filter_colors_the_matching_walls_and_a_template_changes_its_views() {
    let env = Env(common::Env::new());
    let (first, second) = walls(&env);
    let view = env.view();
    let name = types::text(&spatial::get(&env.0.snapshot(), first).unwrap().values, 0)
        .unwrap()
        .to_owned();
    env.run(
        "archbuilder.view_filter.create",
        json!({"name": "F", "categories": ["wall"], "rule": format!("name == \"{name}\"")}),
    )
    .unwrap();
    env.run(
        "archbuilder.view.set_filter",
        json!({"view": view.to_string(), "filter": "F", "color": "#ff0000"}),
    )
    .unwrap();
    assert!(env.red(view, first) && !env.red(view, second));
    assert!(
        drawing::view_drawing(
            &env.0.snapshot(),
            &spatial::get(&env.0.snapshot(), view).unwrap(),
            &Cancel::new()
        )
        .is_some()
    );
    env.undo();
    assert!(!env.red(view, first));
    env.redo();

    // A rule that cannot be read is refused and changes nothing.
    let revision = env.0.snapshot().revision();
    assert!(
        env.run(
            "archbuilder.view_filter.create",
            json!({"name": "G", "categories": ["wall"], "rule": "name =="}),
        )
        .is_err()
    );
    assert!(
        env.run(
            "archbuilder.view.set_override",
            json!({"view": view.to_string(), "category": "wall", "color": "red"}),
        )
        .is_err()
    );
    assert_eq!(env.0.snapshot().revision(), revision);

    env.run(
        "archbuilder.view_template.create",
        json!({"name": "T", "view": view.to_string()}),
    )
    .unwrap();
    env.run(
        "archbuilder.view.duplicate",
        json!({"view": view.to_string(), "name": "Second"}),
    )
    .unwrap();
    let other = view::all(&env.0.snapshot())
        .iter()
        .find(|v| types::text(&v.values, 0) == Some("Second"))
        .unwrap()
        .id;
    env.run(
        "archbuilder.view_template.apply",
        json!({"views": [view.to_string(), other.to_string()], "template": "T"}),
    )
    .unwrap();
    // A change of the template changes both views.
    env.run(
        "archbuilder.view_template.set",
        json!({"template": "T", "scale": 50.0}),
    )
    .unwrap();
    for v in [view, other] {
        let snapshot = env.0.snapshot();
        let object = spatial::get(&snapshot, v).unwrap();
        let settings = view::settings_of(&snapshot, &object).unwrap();
        assert!((settings.scale - 50.0).abs() < 1e-9);
    }
    // What the template sets cannot be set on the view.
    let refused = env.run(
        "archbuilder.property.set",
        json!({"objects": [view.to_string()], "field": "scale", "value": 20.0}),
    );
    assert_eq!(refused.unwrap_err().code(), "ab.cmd.view_controlled");
    let refused = env.run(
        "archbuilder.view.set_override",
        json!({"view": view.to_string(), "category": "wall", "halftone": true}),
    );
    assert_eq!(refused.unwrap_err().code(), "ab.cmd.view_controlled");
    env.run(
        "archbuilder.view.set_filter",
        json!({"view": spatial::objects(&env.0.snapshot(), types::VIEW_TEMPLATE)[0].id.to_string(),
               "filter": "F", "remove": true}),
    )
    .unwrap();
    assert!(!env.red(other, first));
    env.run("archbuilder.view_template.delete", json!({"template": "T"}))
        .unwrap();
    // The freed views use their own filters again.
    assert!(env.red(view, first));
    env.run("archbuilder.view_filter.delete", json!({"filter": "F"}))
        .unwrap();
    assert!(!env.red(view, first));
}

#[test]
fn an_object_style_colors_a_category_in_every_view_and_an_override_hides_it() {
    let env = Env(common::Env::new());
    let (first, _) = walls(&env);
    let view = env.view();
    env.run(
        "archbuilder.object_style.set",
        json!({"category": "wall", "color": "#ff0000", "weight": 0.7}),
    )
    .unwrap();
    assert!(env.red(view, first));
    env.run(
        "archbuilder.view.set_override",
        json!({"view": view.to_string(), "category": "wall", "color": "#00ff00"}),
    )
    .unwrap();
    assert!(!env.red(view, first));
    env.undo();
    assert!(env.red(view, first));
    env.run("archbuilder.object_style.set", json!({"category": "wall"}))
        .unwrap();
    assert!(!env.red(view, first));
    assert!(spatial::objects(&env.0.snapshot(), types::OBJECT_STYLE).is_empty());
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one story of a view and its template"
)]
fn the_display_of_a_3d_view_is_one_step_and_a_template_sets_it() {
    use archbuilder_model::model_view::VisualStyle;
    use archbuilder_model::view_look::{self, Look};
    let env = Env(common::Env::new());
    env.run("archbuilder.view.create_3d", json!({"name": "A"}))
        .unwrap();
    env.run("archbuilder.view.create_3d", json!({"name": "B"}))
        .unwrap();
    let named = |name: &str| {
        spatial::objects(&env.0.snapshot(), types::MODEL_VIEW)
            .iter()
            .find(|v| types::text(&v.values, 0) == Some(name))
            .unwrap()
            .id
    };
    let (a, b) = (named("A"), named("B"));
    let shown = |id| view_look::of(&env.0.snapshot(), id).unwrap();
    // A view as every file before has it: no setting, and the look of today.
    let plain = (VisualStyle::Shaded, Look::default());
    assert_eq!(shown(a), plain);

    let before = env.0.snapshot().revision();
    env.run(
        "archbuilder.view.set_display",
        json!({"view": a.to_string(), "style": "consistent_colors", "edges": true,
               "smooth": false, "transparency": 40, "silhouettes": 0.5}),
    )
    .unwrap();
    let set = (
        VisualStyle::ConsistentColors,
        Look {
            edges: true,
            smooth: false,
            transparency: 40,
            silhouettes: Some(0.5),
            ..Look::default()
        },
    );
    assert_eq!(shown(a), set);
    assert_eq!(shown(b), plain);
    assert_ne!(env.0.snapshot().revision(), before);
    env.undo();
    assert_eq!(shown(a), plain, "one step takes all of it back");
    env.redo();

    // What is out of range changes nothing.
    for bad in [
        json!({"view": a.to_string(), "transparency": 101}),
        json!({"view": a.to_string(), "silhouettes": 0.01}),
        json!({"view": a.to_string(), "silhouettes": 9.0}),
    ] {
        assert!(env.run("archbuilder.view.set_display", bad).is_err());
    }
    assert_eq!(shown(a), set);

    // Back to the defaults, no setting is left in the record.
    env.run(
        "archbuilder.view.set_display",
        json!({"view": b.to_string(), "silhouettes": 1.0}),
    )
    .unwrap();
    env.run(
        "archbuilder.view.set_display",
        json!({"view": b.to_string(), "silhouettes": 0.0}),
    )
    .unwrap();
    let object = spatial::get(&env.0.snapshot(), b).unwrap();
    assert!(object.values[types::model_view::SETTINGS].is_none());

    // A template of the first view sets the second one's, which cannot set its own meanwhile.
    env.run(
        "archbuilder.view_template.create",
        json!({"name": "T", "view": a.to_string()}),
    )
    .unwrap();
    env.run(
        "archbuilder.view_template.apply",
        json!({"views": [b.to_string()], "template": "T"}),
    )
    .unwrap();
    assert_eq!(shown(b), set);
    let refused = env.run(
        "archbuilder.view.set_display",
        json!({"view": b.to_string(), "transparency": 0}),
    );
    assert_eq!(refused.unwrap_err().code(), "ab.cmd.view_controlled");
    // A template sets shadows, depth and light too.
    env.run(
        "archbuilder.view.set_display",
        json!({"view": spatial::objects(&env.0.snapshot(), types::VIEW_TEMPLATE)[0].id.to_string(),
               "shadows": true, "corners": true, "fade": 40, "fade_start": 10, "sunlight": true,
               "sky_strength": 70, "latitude": -33.9, "date": "2027-02-28", "time": "09:30"}),
    )
    .unwrap();
    let lit = shown(b).1;
    assert!(lit.shadows && lit.corners && lit.sunlight);
    let fade = lit.fade.unwrap();
    assert_eq!((fade.start, fade.end, fade.strength), (10, 100, 40));
    assert_eq!((lit.strengths.sun, lit.strengths.sky), (100, 70));
    assert_eq!((lit.sun.date, lit.sun.time), ((2027, 2, 28), (9, 30)));
    for bad in [
        json!({"fade": 50, "fade_start": 90, "fade_end": 10}),
        json!({"sun_strength": 201}),
        json!({"latitude": 91.0}),
        json!({"date": "2027-02-29"}),
    ] {
        let mut bad = bad;
        bad["view"] = a.to_string().into();
        assert!(env.run("archbuilder.view.set_display", bad).is_err());
    }
    assert_eq!(shown(a), set);

    // Changing the template changes its views; released, they show their own again.
    let template = spatial::objects(&env.0.snapshot(), types::VIEW_TEMPLATE)[0].id;
    env.run(
        "archbuilder.view.set_display",
        json!({"view": template.to_string(), "transparency": 10}),
    )
    .unwrap();
    assert_eq!(shown(b).1.transparency, 10);
    env.run(
        "archbuilder.view_template.set",
        json!({"template": "T", "release": ["display"]}),
    )
    .unwrap();
    assert_eq!(shown(b), plain);
}

#[test]
fn a_line_type_breaks_the_lines_of_its_category_only() {
    use arc_draft::display::Shape;
    let env = Env(common::Env::new());
    let (first, _) = walls(&env);
    let view = env.view();
    // How many pieces the lines of the wall are drawn in, and how many lines there are.
    let pieces = |category: &str, value: Json| {
        env.run(
            "archbuilder.view.set_setting",
            json!({"view": view.to_string(), "key": format!("line.{category}"), "value": value}),
        )
        .unwrap();
        let snapshot = env.0.snapshot();
        let object = spatial::get(&snapshot, view).unwrap();
        let drawn = drawing::view_drawing(&snapshot, &object, &Cancel::new()).unwrap();
        drawn
            .primitives
            .iter()
            .filter(|p| p.source == first)
            .map(|p| match &p.shape {
                Shape::Stroke { drawn: Some(d), .. } => d.len(),
                Shape::Stroke { .. } => 1,
                _ => 0,
            })
            .sum::<usize>()
    };
    let usual = pieces("wall", Json::Null);
    let dashed = pieces("wall", json!("dashed"));
    assert!(usual > 0 && dashed > usual + 10, "{usual} {dashed}");
    assert!(pieces("wall", json!("dotted")) > dashed);
    assert_eq!(pieces("wall", Json::Null), usual);
    assert_eq!(pieces("roof", json!("dashed")), usual);
}

#[test]
fn a_filter_of_rows_takes_what_its_groups_say_until_a_rule_replaces_it() {
    let env = Env(common::Env::new());
    let (first, second) = walls(&env);
    let view = env.view();
    let snapshot = env.0.snapshot();
    let wall = spatial::get(&snapshot, first).unwrap();
    let name = types::text(&wall.values, 0).unwrap();
    env.run(
        "archbuilder.view_filter.create",
        json!({"name": "F", "categories": ["wall", "rebar"], "conditions": {
            "conditions": [{"field": "height", "test": "more", "value": "1.5"}],
            "groups": [{"any": true, "conditions": [
                {"field": "name", "test": "is", "value": name.to_lowercase()},
                {"field": "name", "test": "contains", "value": "nothing like it"}
            ]}]
        }}),
    )
    .unwrap();
    env.run(
        "archbuilder.view.set_filter",
        json!({"view": view.to_string(), "filter": "F", "color": "#ff0000"}),
    )
    .unwrap();
    assert!(env.red(view, first) && !env.red(view, second));
    env.run(
        "archbuilder.view_filter.set",
        json!({"filter": "F", "rule": format!("name != \"{name}\"")}),
    )
    .unwrap();
    assert!(!env.red(view, first) && env.red(view, second));
    // Neither both nor a group with nothing in it.
    for bad in [
        json!({"rule": "true", "conditions": {"conditions": [{"field": "name", "test": "filled"}]}}),
        json!({"conditions": {"groups": []}}),
    ] {
        let mut params = json!({"filter": "F"});
        params
            .as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert!(env.run("archbuilder.view_filter.set", params).is_err());
    }
}

#[test]
fn a_template_is_tried_without_taking_the_place_of_the_views_own() {
    let env = Env(common::Env::new());
    let (first, _) = walls(&env);
    let view = env.view();
    let template = env
        .run(
            "archbuilder.view_template.create",
            json!({"name": "T", "view": view.to_string()}),
        )
        .unwrap()["template"]
        .as_str()
        .unwrap()
        .to_owned();
    env.run(
        "archbuilder.view.set_override",
        json!({"view": template, "category": "wall", "color": "#ff0000"}),
    )
    .unwrap();
    let tried = |value: Json| {
        env.run(
            "archbuilder.view.set_setting",
            json!({"view": view.to_string(), "key": "temp.template", "value": value}),
        )
        .unwrap();
    };
    assert!(!env.red(view, first));
    tried(json!(template));
    assert!(env.red(view, first));
    tried(Json::Null);
    assert!(!env.red(view, first));
    // A template that is given for good ends the try.
    tried(json!(template));
    env.run(
        "archbuilder.view_template.apply",
        json!({"views": [view.to_string()]}),
    )
    .unwrap();
    assert!(!env.red(view, first));
}

#[test]
fn a_line_picked_in_the_plan_is_hidden_in_that_view_only_and_comes_back() {
    use archbuilder_model::linework;
    let env = Env(common::Env::new());
    let (_, first) = walls(&env);
    let view = env.view();
    let pick = || {
        let snapshot = env.0.snapshot();
        let object = spatial::get(&snapshot, view).unwrap();
        let built = archbuilder_model::plan::build(
            &snapshot,
            &object,
            &archbuilder_model::plan::Filter::default(),
            &Cancel::new(),
        )
        .unwrap();
        let results: Vec<_> = built.results().into_iter().collect();
        linework::pick(&results, [1.0, -0.1], 0.06, &|id| id == first)
    };
    let hit = pick().unwrap();
    assert_eq!(hit.elements, [first]);
    let long = (hit.ends[1][0] - hit.ends[0][0]).abs();
    assert!(long > 3.0, "{hit:?}");
    // Half of it is hidden: what is left is as much shorter.
    let stretch = json!([{
        "element": first.to_string(), "from": [0.5, hit.ends[0][1]], "to": [2.5, hit.ends[0][1]],
    }]);
    let set = |more: Json| {
        let mut params = json!({"view": view.to_string(), "lines": stretch});
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        env.run("archbuilder.view.set_lines", params)
    };
    set(json!({"hidden": true})).unwrap();
    assert!(pick().is_none());
    set(json!({"color": "#ff0000", "weight": 0.7, "line_type": "dashed"})).unwrap();
    assert!(pick().is_some() && env.red(view, first));
    set(json!({})).unwrap();
    assert!(!env.red(view, first));
    assert!(((pick().unwrap().ends[1][0] - pick().unwrap().ends[0][0]).abs() - long).abs() < 1e-9);
    assert!(set(json!({"weight": 9.0})).is_err());
    // An element that is gone takes its stretches with it when the list is written next.
    env.undo();
    env.run(
        "archbuilder.view.set_lines",
        json!({"view": view.to_string()}),
    )
    .unwrap();
    assert!(!env.red(view, first));
}

#[test]
fn the_realistic_style_starts_with_shadows_and_corners_and_takes_an_exposure() {
    use archbuilder_model::model_view::VisualStyle;
    use archbuilder_model::view_look;
    let env = Env(common::Env::new());
    env.run("archbuilder.view.create_3d", json!({"name": "A"}))
        .unwrap();
    let view = spatial::objects(&env.0.snapshot(), types::MODEL_VIEW)[0].id;
    let set = |mut params: serde_json::Value| {
        params["view"] = json!(view.to_string());
        env.run("archbuilder.view.set_display", params)
    };
    let shown = || view_look::of(&env.0.snapshot(), view).unwrap();
    set(json!({"style": "realistic"})).unwrap();
    let (style, look) = shown();
    assert_eq!(style, VisualStyle::Realistic);
    assert!(look.shadows && look.corners && look.exposure.is_none());
    set(json!({"shadows": false, "exposure": 150})).unwrap();
    let look = shown().1;
    assert!(!look.shadows && look.corners && look.exposure == Some(150));
    assert!(set(json!({"exposure": 5})).is_err());
    set(json!({"exposure": 0})).unwrap();
    assert_eq!(shown().1.exposure, None);
}
