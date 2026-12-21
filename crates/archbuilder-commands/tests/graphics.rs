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
