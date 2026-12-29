//! The detail layer of a plan view: dimensions and wall chains that follow the model, replacement
//! text, orphaning without rebinding, text notes, tags, the refusal of mixed targets and undo.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker};
use archbuilder_model::annotation::{self as model, Align, Kind, State};
use archbuilder_model::spatial;
use archbuilder_model::types::{ANNOTATION, DOOR, PLAN_VIEW, WALL, WINDOW};
use common::Env;
use serde_json::{Value as Json, json};

fn id(value: &Json, key: &str) -> ObjectId {
    value[key].as_str().unwrap().parse().unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

struct Plan {
    env: Env,
    view: ObjectId,
    wall: ObjectId,
    door: ObjectId,
    window: ObjectId,
    cross: ObjectId,
}

/// A 10 m wall along x with a door at 2 m and a window at 6 m, and a partition crossing it at 4 m.
fn plan() -> Plan {
    let env = Env::new();
    let wall = id(
        &env.run(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
        )
        .unwrap()
        .value,
        "wall",
    );
    let cross = id(
        &env.run(
            "archbuilder.wall.create",
            json!({"start": [4.0, 0.0], "end": [4.0, 5.0]}),
        )
        .unwrap()
        .value,
        "wall",
    );
    let door = id(
        &env.run(
            "archbuilder.door.place",
            json!({"wall": wall, "distance": 2.0}),
        )
        .unwrap()
        .value,
        "insert",
    );
    let window = id(
        &env.run(
            "archbuilder.window.place",
            json!({"wall": wall, "distance": 6.0}),
        )
        .unwrap()
        .value,
        "insert",
    );
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    Plan {
        env,
        view,
        wall,
        door,
        window,
        cross,
    }
}

impl Plan {
    fn entries(&self) -> Vec<model::Entry> {
        model::of_view(&self.env.snapshot(), self.view)
    }

    fn chain(&self) -> ObjectId {
        let made = self
            .env
            .run(
                "archbuilder.annotation.wall_dimension",
                json!({"view": self.view, "wall": self.wall}),
            )
            .unwrap()
            .value;
        id(&made, "annotation")
    }

    fn measured(&self, annotation: ObjectId) -> Vec<f64> {
        let snapshot = self.env.snapshot();
        let entry = model::of_view(&snapshot, self.view)
            .into_iter()
            .find(|e| e.id == annotation)
            .unwrap();
        model::measured(&snapshot, &entry.annotation)
    }

    fn undo(&self) {
        self.env.document.undo().wait().unwrap();
    }

    fn select_run(
        &self,
        command: &str,
        params: Json,
        selection: &[ObjectId],
    ) -> arc_base::Result<arc_command::Outcome> {
        let invocation = Invocation {
            seed: 7,
            selection: selection.to_vec(),
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.env.registry).invoke(&self.env.document, &self.env.session, invocation)
    }
}

#[test]
fn a_wall_chain_measures_the_wall_through_its_openings_and_crossing_walls() {
    let p = plan();
    let chain = p.chain();
    let entries = p.entries();
    assert_eq!(entries.len(), 1);
    // Start, door (2), partition (4), window (6), end (10): four segments.
    let segments = p.measured(chain);
    assert_eq!(segments.len(), 4);
    for (got, want) in segments.iter().zip([2.0, 2.0, 2.0, 4.0]) {
        assert!(close(*got, want), "{segments:?}");
    }
    let roles: Vec<_> = entries[0]
        .annotation
        .anchors
        .iter()
        .map(|a| a.role.name())
        .collect();
    assert_eq!(
        roles,
        ["start", "insertion", "crossing", "insertion", "end"]
    );
    assert_eq!(entries[0].state(&p.env.snapshot()), State::Resolved);
}

#[test]
fn the_chain_follows_the_wall_when_it_moves_and_the_value_changes() {
    let p = plan();
    let chain = p.chain();
    // Lengthen the wall at its end: the last segment changes, the others stay.
    p.env
        .run(
            "archbuilder.property.set",
            json!({"objects": [p.wall], "field": "end_x", "value": "12"}),
        )
        .unwrap();
    let segments = p.measured(chain);
    assert!(close(segments[3], 6.0), "{segments:?}");
    // Moving the door along its wall changes the two segments around it.
    p.env
        .run(
            "archbuilder.property.set",
            json!({"objects": [p.door], "field": "distance", "value": "1"}),
        )
        .unwrap();
    let segments = p.measured(chain);
    assert!(
        close(segments[0], 1.0) && close(segments[1], 3.0),
        "{segments:?}"
    );
    // The drawing shows the new values in the project's unit.
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    let texts: Vec<&str> = drawing.texts.iter().map(|t| t.text.as_str()).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("1.00") || t.starts_with("1 ")),
        "{texts:?}"
    );
    assert_eq!(drawing.texts.len(), 4);
    assert!(!drawing.strokes.is_empty() && drawing.texts.iter().all(|t| t.align == Align::Center));
}

#[test]
fn a_dimension_between_two_anchors_is_aligned_or_linear() {
    let p = plan();
    let aligned = p
        .env
        .run(
            "archbuilder.annotation.dimension",
            json!({"view": p.view, "anchors": [
                {"role": "free", "at": [0.0, 3.0]}, {"role": "free", "at": [3.0, 7.0]}]}),
        )
        .unwrap()
        .value;
    assert!(close(p.measured(id(&aligned, "annotation"))[0], 5.0));
    let linear = p
        .env
        .run(
            "archbuilder.annotation.dimension",
            json!({"view": p.view, "style": "linear", "rotation": 0.0, "anchors": [
                {"role": "free", "at": [0.0, 3.0]}, {"role": "free", "at": [3.0, 7.0]}]}),
        )
        .unwrap()
        .value;
    assert!(close(p.measured(id(&linear, "annotation"))[0], 3.0));
    // Faces: the wall is 0.2 m thick, so its two faces at the start are 0.2 m apart.
    let faces = p
        .env
        .run(
            "archbuilder.annotation.dimension",
            json!({"view": p.view, "anchors": [
                {"role": "face_left_start", "object": p.wall},
                {"role": "face_right_start", "object": p.wall}]}),
        )
        .unwrap()
        .value;
    assert!(close(p.measured(id(&faces, "annotation"))[0], 0.2));
    // At a corner of two walls the faces meet: 5 m to the center line and half the other wall. A
    // partition's face ends at the face of the wall it stands on.
    let corner = id(
        &p.env
            .run(
                "archbuilder.wall.create",
                json!({"start": [10.0, 0.0], "end": [10.0, 5.0]}),
            )
            .unwrap()
            .value,
        "wall",
    );
    let snapshot = p.env.snapshot();
    let at = |role, wall| {
        let q = model::resolve(&snapshot, &model::Anchor::on(role, wall, [0.0; 2])).unwrap();
        q.map(|v| (v * 1.0e6).round() / 1.0e6)
    };
    assert_eq!(at(model::Role::FaceRightEnd, p.wall), [10.1, -0.1]);
    assert_eq!(at(model::Role::FaceRightStart, corner), [10.1, -0.1]);
    assert_eq!(at(model::Role::FaceLeftEnd, p.wall), [9.9, 0.1]);
    assert_eq!(at(model::Role::FaceLeftStart, corner), [9.9, 0.1]);
    assert_eq!(at(model::Role::FaceLeftStart, p.cross), [3.9, 0.1]);
    assert_eq!(at(model::Role::FaceRightStart, p.cross), [4.1, 0.1]);
    // The two ends of the same wall, and a crossing.
    let crossing = p
        .env
        .run(
            "archbuilder.annotation.dimension",
            json!({"view": p.view, "anchors": [
                {"role": "start", "object": p.wall},
                {"role": "crossing", "object": p.cross, "other": p.wall}]}),
        )
        .unwrap()
        .value;
    assert!(close(p.measured(id(&crossing, "annotation"))[0], 4.0));
    // A point that does not exist on the element is refused.
    assert!(
        p.env
            .run(
                "archbuilder.annotation.dimension",
                json!({"view": p.view, "anchors": [
                    {"role": "start", "object": p.door}, {"role": "end", "object": p.wall}]}),
            )
            .is_err()
    );
}

#[test]
fn override_text_is_marked_and_never_changes_the_geometry() {
    let p = plan();
    let made = p
        .env
        .run(
            "archbuilder.annotation.dimension",
            json!({"view": p.view, "anchors": [
                {"role": "start", "object": p.wall}, {"role": "end", "object": p.wall}],
                "text": "EQ"}),
        )
        .unwrap()
        .value;
    let dimension = id(&made, "annotation");
    let elements = |p: &Plan| {
        let s = p.env.snapshot();
        [WALL, DOOR, WINDOW]
            .iter()
            .flat_map(|k| spatial::objects(&s, k))
            .map(|o| (o.id, o.values.clone()))
            .collect::<Vec<_>>()
    };
    let model_before = elements(&p);
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    let text = &drawing.texts[0];
    assert_eq!(text.text, "EQ");
    assert!(text.overridden);
    assert!(
        drawing
            .strokes
            .iter()
            .any(|s| s.part == arc_draft::annotation::Part::Frame),
        "an overridden value is framed"
    );
    // The measured value is still the geometry's.
    assert!(close(p.measured(dimension)[0], 10.0));
    // Removing the override shows the measured value again.
    p.env
        .run(
            "archbuilder.annotation.set",
            json!({"annotation": dimension, "text": ""}),
        )
        .unwrap();
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert!(!drawing.texts[0].overridden);
    assert!(
        drawing.texts[0].text.starts_with("10"),
        "{}",
        drawing.texts[0].text
    );
    // None of it touched a model element.
    assert_eq!(elements(&p), model_before);
}

#[test]
fn deleting_a_dimensioned_door_orphans_the_chain_and_undo_restores_it() {
    let p = plan();
    let chain = p.chain();
    let before = p.entries()[0].annotation.clone();
    p.env
        .run("archbuilder.object.delete", json!({}))
        .unwrap_err();
    p.select_run("archbuilder.object.delete", json!({}), &[p.door])
        .unwrap();
    let snapshot = p.env.snapshot();
    assert!(spatial::get(&snapshot, p.door).is_none());
    let entry = p.entries().remove(0);
    assert_eq!(entry.id, chain);
    assert_eq!(entry.state(&snapshot), State::Orphaned);
    // The anchor lost its element and was not rebound to the window or anything near it.
    let lost: Vec<_> = entry
        .annotation
        .anchors
        .iter()
        .filter(|a| a.object.is_none() && a.role != model::Role::Free)
        .collect();
    assert_eq!(lost.len(), 1);
    assert_eq!(entry.annotation.anchors.len(), before.anchors.len());
    assert!(
        entry
            .annotation
            .anchors
            .iter()
            .all(|a| a.object != Some(p.window) || a.role == model::Role::Insertion)
    );
    // It is listed in the warnings register, and its value is unavailable.
    let warnings = archbuilder_model::validate::register(&snapshot);
    let found: Vec<_> = warnings
        .iter()
        .filter(|w| w.error.code() == "ab.model.annotation_orphaned")
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].kind,
        archbuilder_model::validate::WarningKind::Annotation
    );
    assert_eq!(found[0].objects[0], chain);
    assert!(model::measured(&snapshot, &entry.annotation).is_empty());
    let drawing = model::drawing(&snapshot, p.view, '.');
    assert!(
        drawing
            .texts
            .iter()
            .any(|t| t.text == model::UNAVAILABLE && t.orphaned)
    );
    assert!(drawing.strokes.iter().all(|s| s.orphaned));
    // Undo restores the reference and the state.
    p.undo();
    let snapshot = p.env.snapshot();
    let entry = p.entries().remove(0);
    assert_eq!(entry.annotation, before);
    assert_eq!(entry.state(&snapshot), State::Resolved);
    assert!(
        archbuilder_model::validate::register(&snapshot)
            .iter()
            .all(|w| w.error.code() != "ab.model.annotation_orphaned")
    );
}

#[test]
fn reattaching_is_explicit_and_resolves_the_annotation_again() {
    let p = plan();
    let chain = p.chain();
    p.select_run("archbuilder.object.delete", json!({}), &[p.door])
        .unwrap();
    let index = p.entries()[0]
        .annotation
        .anchors
        .iter()
        .position(|a| a.object.is_none())
        .unwrap();
    // An anchor that names nothing is refused.
    assert!(
        p.env
            .run(
                "archbuilder.annotation.reattach",
                json!({"annotation": chain, "index": index, "anchor": {"role": "insertion"}}),
            )
            .is_err()
    );
    p.env
        .run(
            "archbuilder.annotation.reattach",
            json!({"annotation": chain, "index": index,
                   "anchor": {"role": "insertion", "object": p.window}}),
        )
        .unwrap();
    assert_eq!(p.entries()[0].state(&p.env.snapshot()), State::Resolved);
    p.undo();
    assert_eq!(p.entries()[0].state(&p.env.snapshot()), State::Orphaned);
}

#[test]
fn a_batch_that_mixes_annotations_and_model_elements_is_rejected() {
    let p = plan();
    let chain = p.chain();
    let error = p
        .select_run("archbuilder.object.delete", json!({}), &[chain, p.door])
        .unwrap_err();
    assert_eq!(error.code(), "ab.cmd.annotation_mixed");
    let error = p
        .env
        .run(
            "archbuilder.property.set",
            json!({"objects": [chain, p.wall], "field": "name", "value": "X"}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.cmd.annotation_mixed");
    let error = p
        .env
        .run(
            "archbuilder.modify.move",
            json!({"objects": [chain, p.wall], "displacement": [1.0, 0.0]}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.cmd.annotation_mixed");
    // Nothing changed: the door, the wall and the annotation are all there.
    let s = p.env.snapshot();
    assert!(spatial::get(&s, p.door).is_some() && spatial::get(&s, chain).is_some());
    // Annotations alone delete as annotations, the model untouched.
    p.select_run("archbuilder.object.delete", json!({}), &[chain])
        .unwrap();
    let s = p.env.snapshot();
    assert!(spatial::get(&s, chain).is_none());
    assert!(spatial::get(&s, p.door).is_some());
    p.undo();
    assert!(spatial::get(&p.env.snapshot(), chain).is_some());
}

#[test]
#[allow(clippy::too_many_lines, reason = "one story from text to tag")]
fn text_notes_wrap_and_lead_to_an_element_and_tags_read_the_live_mark() {
    let p = plan();
    let note = p
        .env
        .run(
            "archbuilder.annotation.text",
            json!({"view": p.view, "text": "verify the sill height on site before ordering",
                   "at": [1.0, 4.0], "wrap": 2.0,
                   "leader_to": {"role": "insertion", "object": p.window}}),
        )
        .unwrap()
        .value;
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    let text = &drawing.texts[0];
    assert!(text.text.lines().count() > 1, "wrapped: {:?}", text.text);
    assert!(
        text.text
            .lines()
            .all(|l| l.len() as f64 * 0.6 * text.height <= 2.0 + 1e-9)
    );
    assert_eq!(text.align, Align::TopLeft);
    assert!(!drawing.strokes.is_empty(), "the leader and its arrowhead");
    assert!(!drawing.fills.is_empty() || !drawing.strokes.is_empty());
    assert!(
        p.env
            .run(
                "archbuilder.annotation.text",
                json!({"view": p.view, "text": "  ", "at": [0.0, 0.0]})
            )
            .is_err()
    );
    // Tags: one per door and window, reading the element's current name.
    let tagged = p
        .env
        .run("archbuilder.annotation.tag_all", json!({"view": p.view}))
        .unwrap()
        .value;
    assert_eq!(tagged["annotations"].as_array().unwrap().len(), 2);
    assert_eq!(
        p.env
            .run("archbuilder.annotation.tag_all", json!({"view": p.view}))
            .unwrap()
            .value["annotations"]
            .as_array()
            .unwrap()
            .len(),
        0,
        "nothing is tagged twice"
    );
    p.env
        .run(
            "archbuilder.property.set",
            json!({"objects": [p.door], "field": "name", "value": "D-07"}),
        )
        .unwrap();
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert!(
        drawing.texts.iter().any(|t| t.text.starts_with("D-07")),
        "{:?}",
        drawing.texts
    );
    // A tag that shows only the mark.
    p.env
        .run(
            "archbuilder.annotation.tag",
            json!({"view": p.view, "element": p.door, "mark_only": true}),
        )
        .unwrap();
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert_eq!(drawing.texts.iter().filter(|t| t.text == "D-07").count(), 1);
    p.undo();
    // A wall takes a tag too, from a template; a view is not an element.
    assert!(
        p.env
            .run(
                "archbuilder.annotation.tag",
                json!({"view": p.view, "element": p.view})
            )
            .is_err()
    );
    p.env
        .run(
            "archbuilder.annotation.tag",
            json!({"view": p.view, "element": p.wall, "template": "{material} {height}"}),
        )
        .unwrap();
    let drawing = model::drawing(&p.env.snapshot(), p.view, ',');
    assert!(
        drawing
            .texts
            .iter()
            .any(|t| t.text == "Generic 3" && !t.orphaned),
        "{:?}",
        drawing.texts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    p.undo();
    let kinds: Vec<Kind> = p.entries().iter().map(|e| e.annotation.kind).collect();
    assert_eq!(kinds.iter().filter(|k| **k == Kind::Tag).count(), 2);
    assert_eq!(kinds.iter().filter(|k| **k == Kind::Text).count(), 1);
    // Deleting the tagged window orphans its tag; the tag then reads as unavailable.
    p.select_run("archbuilder.object.delete", json!({}), &[p.window])
        .unwrap();
    let orphans = model::orphans(&p.env.snapshot());
    assert!(orphans.len() >= 2, "the tag and the note's leader");
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert!(drawing.texts.iter().any(|t| t.text == model::UNAVAILABLE));
    let _ = note;
}

#[test]
fn every_command_is_one_undo_step() {
    let p = plan();
    let count = |p: &Plan| spatial::objects(&p.env.snapshot(), ANNOTATION).len();
    let chain = p.chain();
    assert_eq!(count(&p), 1);
    p.env
        .run(
            "archbuilder.annotation.set",
            json!({"annotation": chain, "offset": -2.0}),
        )
        .unwrap();
    assert!(close(p.entries()[0].annotation.offset, -2.0));
    p.undo();
    assert!(close(p.entries()[0].annotation.offset, 1.0));
    p.undo();
    assert_eq!(count(&p), 0);
    // Dimension, text, tag and tag_all, and delete.
    let tag = p
        .env
        .run(
            "archbuilder.annotation.tag",
            json!({"view": p.view, "element": p.door}),
        )
        .unwrap();
    assert_eq!(count(&p), 1);
    p.undo();
    assert_eq!(count(&p), 0);
    p.env
        .run("archbuilder.annotation.tag_all", json!({"view": p.view}))
        .unwrap();
    assert_eq!(count(&p), 2);
    p.undo();
    assert_eq!(count(&p), 0);
    let _ = tag;
    let made = p
        .env
        .run(
            "archbuilder.annotation.text",
            json!({"view": p.view, "text": "note", "at": [0.0, 1.0]}),
        )
        .unwrap();
    let note = id(&made.value, "annotation");
    p.env
        .run(
            "archbuilder.annotation.delete",
            json!({"annotations": [note]}),
        )
        .unwrap();
    assert_eq!(count(&p), 0);
    p.undo();
    assert_eq!(count(&p), 1);
    p.undo();
    assert_eq!(count(&p), 0);
}

#[test]
fn deleting_a_view_deletes_its_annotations_and_undo_restores_them() {
    let p = plan();
    let copy = id(
        &p.env
            .run("archbuilder.view.duplicate", json!({"view": p.view}))
            .unwrap()
            .value,
        "view",
    );
    p.env
        .run(
            "archbuilder.annotation.wall_dimension",
            json!({"view": copy, "wall": p.wall}),
        )
        .unwrap();
    assert_eq!(spatial::objects(&p.env.snapshot(), ANNOTATION).len(), 1);
    assert!(p.entries().is_empty(), "the other view has its own layer");
    p.env
        .run("archbuilder.view.delete", json!({"view": copy}))
        .unwrap();
    assert!(spatial::objects(&p.env.snapshot(), ANNOTATION).is_empty());
    p.undo();
    assert_eq!(spatial::objects(&p.env.snapshot(), ANNOTATION).len(), 1);
}

#[test]
fn the_drawing_is_display_primitives_and_commands_annotate_the_view_the_application_shows() {
    let p = plan();
    p.chain();
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    let primitives = model::primitives(&drawing);
    assert_eq!(
        primitives.len(),
        drawing.strokes.len() + drawing.fills.len()
    );
    assert!(
        primitives
            .iter()
            .all(|x| x.source == drawing.strokes[0].annotation)
    );
    // Without a view the command takes the one the session says is shown.
    let copy = id(
        &p.env
            .run("archbuilder.view.duplicate", json!({"view": p.view}))
            .unwrap()
            .value,
        "view",
    );
    p.env
        .session
        .set_setting(
            archbuilder_commands::annotation::VIEW_SETTING,
            json!(copy.to_string()),
        )
        .unwrap();
    p.env
        .run(
            "archbuilder.annotation.text",
            json!({"text": "here", "at": [0.0, 0.0]}),
        )
        .unwrap();
    // The copy holds the chain it was duplicated with and the note.
    assert_eq!(model::of_view(&p.env.snapshot(), copy).len(), 2);
    assert_eq!(p.entries().len(), 1, "the first view kept only its chain");
}

#[test]
fn a_moved_wall_then_deleted_leaves_its_dimension_orphaned_at_its_last_position() {
    let p = plan();
    let made = p
        .env
        .run(
            "archbuilder.annotation.dimension",
            json!({"view": p.view, "anchors": [
                {"role": "start", "object": p.cross}, {"role": "end", "object": p.cross}]}),
        )
        .unwrap()
        .value;
    let dimension = id(&made, "annotation");
    p.env
        .run(
            "archbuilder.modify.move",
            json!({"objects": [p.cross], "displacement": [2.0, 0.0]}),
        )
        .unwrap();
    let at = |p: &Plan| {
        let e = p.entries().into_iter().find(|e| e.id == dimension).unwrap();
        e.annotation
            .anchors
            .iter()
            .map(|a| a.at)
            .collect::<Vec<_>>()
    };
    assert_eq!(at(&p), vec![[6.0, 0.0], [6.0, 5.0]]);
    p.select_run("archbuilder.object.delete", json!({}), &[p.cross])
        .unwrap();
    let entry = p.entries().into_iter().find(|e| e.id == dimension).unwrap();
    assert_eq!(entry.state(&p.env.snapshot()), State::Orphaned);
    assert_eq!(at(&p), vec![[6.0, 0.0], [6.0, 5.0]]);
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert!(drawing.strokes.iter().all(|s| s.orphaned));
}

#[test]
fn a_duplicated_plan_view_has_its_own_copies_of_the_annotations() {
    let p = plan();
    let chain = p.chain();
    let made = p
        .env
        .run("archbuilder.view.duplicate", json!({"view": p.view}))
        .unwrap()
        .value;
    let copy = id(&made, "view");
    let snapshot = p.env.snapshot();
    let copies = model::of_view(&snapshot, copy);
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0].id, chain);
    assert_eq!(copies[0].annotation, p.entries()[0].annotation);
    // Editing one leaves the other.
    p.env
        .run(
            "archbuilder.annotation.set",
            json!({"annotation": copies[0].id, "offset": 3.0}),
        )
        .unwrap();
    let snapshot = p.env.snapshot();
    assert!(close(
        model::of_view(&snapshot, copy)[0].annotation.offset,
        3.0
    ));
    assert!(close(p.entries()[0].annotation.offset, 1.0));
    // One undo step removes the copy and its annotations.
    p.undo();
    p.undo();
    assert!(spatial::get(&p.env.snapshot(), copy).is_none());
}

#[test]
fn angle_radius_diameter_and_arc_length_are_measured_from_their_anchors() {
    let env = Env::new();
    env.run(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [6.0, 0.0]}),
    )
    .unwrap();
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    let at = |p: [f64; 2]| json!({"role": "free", "at": p});
    let (o, x, y) = (at([0.0, 0.0]), at([2.0, 0.0]), at([0.0, 2.0]));
    for (style, anchors, expected) in [
        ("angular", vec![&o, &x, &y], std::f64::consts::FRAC_PI_2),
        ("radial", vec![&o, &x], 2.0),
        ("diameter", vec![&o, &x], 4.0),
        ("arc_length", vec![&o, &x, &y], std::f64::consts::PI),
    ] {
        let made = env
            .run(
                "archbuilder.annotation.dimension",
                json!({"view": view.to_string(), "anchors": anchors, "style": style}),
            )
            .unwrap();
        let dimension = id(&made.value, "annotation");
        let snapshot = env.snapshot();
        let entry = model::of_view(&snapshot, view)
            .into_iter()
            .find(|e| e.id == dimension)
            .unwrap();
        let values = model::measured(&snapshot, &entry.annotation);
        assert!((values[0] - expected).abs() < 1.0e-9, "{style}: {values:?}");
        let drawing = model::drawing(&snapshot, view, ',');
        assert!(
            drawing.texts.iter().any(|t| t.annotation == dimension),
            "{style}"
        );
    }
    // A radius takes exactly a center and a point.
    assert!(
        env.run(
            "archbuilder.annotation.dimension",
            json!({"view": view.to_string(), "anchors": [o, x, y], "style": "radial"}),
        )
        .is_err()
    );
}

#[test]
fn words_are_replaced_in_the_text_notes_in_any_letter_case() {
    let p = plan();
    p.env
        .run(
            "archbuilder.annotation.text",
            json!({"view": p.view, "at": [1.0, 3.0], "text": "Verify SILL height, sill on site"}),
        )
        .unwrap();
    let done = p
        .env
        .run(
            "archbuilder.annotation.replace_text",
            json!({"find": "sill", "replace": "head"}),
        )
        .unwrap();
    assert_eq!(done.value["notes"], 1);
    assert_eq!(done.value["places"], 2);
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert!(
        drawing
            .texts
            .iter()
            .any(|t| t.text.replace('\n', " ") == "Verify head height, head on site")
    );
    p.undo();
    let drawing = model::drawing(&p.env.snapshot(), p.view, '.');
    assert!(drawing.texts.iter().any(|t| t.text.contains("SILL")));
}

#[test]
fn a_spot_elevation_in_a_plan_reads_the_floor_under_it_or_else_the_storey() {
    let env = Env::new();
    let c = [[0.0, 0.0], [0.0, 4.0], [6.0, 4.0], [6.0, 0.0]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4]}),
        )
        .unwrap();
    }
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    env.run("archbuilder.floor.create", json!({"picks": [[3.0, 2.0]]}))
        .unwrap();
    for at in [[3.0, 2.0], [20.0, 20.0]] {
        env.run(
            "archbuilder.annotation.spot_elevation",
            json!({"view": view.to_string(), "point": {"role": "free", "at": at}}),
        )
        .unwrap();
    }
    let drawing = model::drawing(&env.snapshot(), view, ',');
    let texts: Vec<&str> = drawing.texts.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts.iter().all(|t| t.starts_with('\u{b1}')), "{texts:?}");
}

#[test]
fn walls_take_angle_radius_diameter_and_arc_length_dimensions() {
    let env = Env::new();
    let wall = |params: serde_json::Value, command: &str| {
        id(&env.run(command, params).unwrap().value, "wall")
    };
    let along_x = wall(
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
        "archbuilder.wall.create",
    );
    let along_y = wall(
        json!({"start": [0.0, 0.0], "end": [0.0, 3.0]}),
        "archbuilder.wall.create",
    );
    // Half a circle of radius 2 about (12, 0).
    let arc = wall(
        json!({"start": [14.0, 0.0], "end": [10.0, 0.0], "through": [12.0, 2.0]}),
        "archbuilder.wall.create_arc",
    );
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    for (command, params, expected) in [
        (
            "angle_dimension",
            json!({"walls": [along_x.to_string(), along_y.to_string()], "at": [1.0, 1.0]}),
            std::f64::consts::FRAC_PI_2,
        ),
        (
            "radius_dimension",
            json!({"wall": arc.to_string(), "at": [12.0, 3.0]}),
            2.0,
        ),
        (
            "diameter_dimension",
            json!({"wall": arc.to_string(), "at": [13.0, 2.0]}),
            4.0,
        ),
        (
            "arc_length_dimension",
            json!({"wall": arc.to_string(), "at": [12.0, 3.0]}),
            2.0 * std::f64::consts::PI,
        ),
    ] {
        let made = env
            .run(&format!("archbuilder.annotation.{command}"), params)
            .unwrap();
        let dimension = id(&made.value, "annotation");
        let snapshot = env.snapshot();
        let entry = model::of_view(&snapshot, view)
            .into_iter()
            .find(|e| e.id == dimension)
            .unwrap();
        let values = model::measured(&snapshot, &entry.annotation);
        assert!(
            (values[0] - expected).abs() < 1.0e-6,
            "{command}: {values:?}"
        );
    }
    // A straight wall has no radius.
    assert!(
        env.run(
            "archbuilder.annotation.radius_dimension",
            json!({"wall": along_x.to_string(), "at": [1.0, 1.0]}),
        )
        .is_err()
    );
}
