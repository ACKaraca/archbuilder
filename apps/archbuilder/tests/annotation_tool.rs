//! The annotation tools of a plan view, headless: hover targets, the anchors a click takes, the
//! command a placing click runs with its arguments, the tag and note tools, dragging, and an
//! annotation that follows a moved wall.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder::annotation_tool::{self, AnnotationTool, Mode};
use archbuilder::wall_tool::Env;
use archbuilder_model::annotation::{self as model, Kind, Role, Style};
use archbuilder_model::spatial;
use archbuilder_model::types::{ANNOTATION, DOOR, PLAN_VIEW, WALL};
use archbuilder_model::units::LengthUnit;
use serde_json::{Value, json};

struct Rig {
    document: Document,
    registry: arc_command::Registry,
    session: Session,
    tool: AnnotationTool,
    seed: u64,
    wall: ObjectId,
    door: ObjectId,
}

fn id(value: &Value, key: &str) -> ObjectId {
    value[key].as_str().unwrap().parse().unwrap()
}

impl Rig {
    /// A 10 m wall along x with a door at 2 m.
    fn new() -> Self {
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
        let mut session = Session::new(Surface::CommandLine, [Permission::Read, Permission::Edit]);
        session.units = vec![*LengthUnit::Meter.unit().unwrap()];
        let registry = archbuilder_commands::registry().unwrap();
        let call = |command: &str, params: Value| {
            Invoker::new(&registry)
                .invoke(
                    &document,
                    &session,
                    Invocation {
                        seed: 99,
                        ..Invocation::new(command, params)
                    },
                )
                .unwrap()
                .value
        };
        call("archbuilder.project.new", json!({}));
        let wall = id(
            &call(
                "archbuilder.wall.create",
                json!({"start": [0.0, 0.0], "end": [10.0, 0.0]}),
            ),
            "wall",
        );
        let door = id(
            &call(
                "archbuilder.door.place",
                json!({"wall": wall, "distance": 2.0}),
            ),
            "insert",
        );
        Self {
            document,
            registry,
            session,
            tool: AnnotationTool::new(),
            seed: 1,
            wall,
            door,
        }
    }

    fn invoke(&self, command: &str, params: Value) -> Value {
        Invoker::new(&self.registry)
            .invoke(
                &self.document,
                &self.session,
                Invocation {
                    seed: 99,
                    ..Invocation::new(command, params)
                },
            )
            .unwrap()
            .value
    }

    fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }

    fn view(&self) -> ObjectId {
        spatial::objects(&self.snapshot(), PLAN_VIEW)[0].id
    }

    fn with_tool<T>(
        &mut self,
        f: impl FnOnce(
            &mut AnnotationTool,
            &Env<'_>,
            &mut dyn FnMut(Invocation) -> arc_base::Result<arc_command::Outcome>,
        ) -> T,
    ) -> T {
        self.seed += 1;
        let invoker = Invoker::new(&self.registry);
        let env = Env {
            registry: &self.registry,
            document: &self.document,
            session: &self.session,
            selection: &[],
            seed: self.seed,
        };
        let (document, session) = (&self.document, &self.session);
        f(&mut self.tool, &env, &mut |inv| {
            invoker.invoke(document, session, inv)
        })
    }

    fn click(&mut self, at: [f64; 2]) -> Option<Value> {
        self.with_tool(|t, env, run| t.click(env, run, at, 0.15, Some(50.0)).unwrap())
    }

    fn annotations(&self) -> Vec<model::Entry> {
        model::of_view(&self.snapshot(), self.view())
    }
}

#[test]
fn hover_names_the_wall_face_door_and_free_point_under_the_pointer() {
    let rig = Rig::new();
    let snapshot = rig.snapshot();
    let near =
        |at, mode| annotation_tool::hover(&snapshot, mode, at, 0.15, Some(50.0), &[]).unwrap();
    // The door wins over the wall it stands in.
    let hit = near([2.0, 0.0], Mode::Dimension);
    assert_eq!(
        (hit.element, hit.anchor.role),
        (Some(rig.door), Role::Insertion)
    );
    // On the wall near its start corner: that end, or a face corner of it.
    let hit = near([0.1, 0.05], Mode::Dimension);
    assert_eq!(hit.element, Some(rig.wall));
    assert!(matches!(
        hit.anchor.role,
        Role::Start | Role::FaceLeftStart | Role::FaceRightStart
    ));
    assert_eq!(hit.outline, vec![[0.0, 0.0], [10.0, 0.0]]);
    // The wall tool takes the wall, and so does the tag tool, which names any element.
    assert_eq!(
        near([6.0, 0.0], Mode::WallDimension).element,
        Some(rig.wall)
    );
    assert_eq!(near([6.0, 0.0], Mode::Tag).element, Some(rig.wall));
    // Nothing there: a free point of the dimension tool.
    let hit = near([5.0, 4.0], Mode::Dimension);
    assert_eq!((hit.element, hit.anchor.role), (None, Role::Free));
}

#[test]
fn the_dimension_tool_takes_two_anchors_and_a_third_click_places_the_line() {
    let mut rig = Rig::new();
    rig.tool.begin(Mode::Dimension, None);
    assert!(rig.click([2.0, 0.0]).is_none());
    assert!(rig.click([10.0, 0.0]).is_none());
    let taken = rig.tool.anchors().to_vec();
    assert_eq!(taken.len(), 2);
    assert_eq!(
        (taken[0].role, taken[0].object),
        (Role::Insertion, Some(rig.door))
    );
    assert_eq!(taken[1].object, Some(rig.wall));
    // The pointer sideways of the measured line: aligned, 1.5 m to the left (+y).
    let made = rig.click([6.0, 1.5]).unwrap();
    assert!(made.get("annotation").is_some());
    let entries = rig.annotations();
    assert_eq!(entries.len(), 1);
    let a = &entries[0].annotation;
    assert_eq!((a.kind, a.style), (Kind::Dimension, Style::Aligned));
    assert!((a.offset - 1.5).abs() < 1e-6, "{}", a.offset);
    assert_eq!(a.anchors.len(), 2);
    assert_eq!(a.anchors[0].object, Some(rig.door));
    assert!(rig.tool.anchors().is_empty());
    // Pulled out along the line: linear along the x axis... the pointer far to the side of a
    // skew pair gives a linear one.
    rig.tool.begin(Mode::Dimension, None);
    rig.click([1.0, 3.0]);
    rig.click([4.0, 5.0]);
    rig.click([9.0, 4.0]);
    let all = rig.annotations();
    let a = &all
        .iter()
        .find(|e| e.annotation.anchors.iter().all(|x| x.role == Role::Free))
        .unwrap()
        .annotation;
    assert_eq!(a.style, Style::Linear);
    assert!(a.anchors.iter().all(|x| x.role == Role::Free));
    // Escape takes back a pending anchor, then ends the tool.
    rig.click([2.0, 0.0]);
    assert!(!rig.tool.escape());
    assert!(rig.tool.anchors().is_empty() && rig.tool.escape() && rig.tool.mode().is_none());
}

#[test]
fn placement_follows_the_pointer() {
    let (style, _, offset) = annotation_tool::placement([0.0, 0.0], [4.0, 0.0], [2.0, 1.0]);
    assert_eq!(style, "aligned");
    assert!((offset - 1.0).abs() < 1e-9);
    let (style, rotation, offset) = annotation_tool::placement([0.0, 0.0], [4.0, 3.0], [9.0, 0.0]);
    assert_eq!(style, "linear");
    assert!((rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert!((offset - -9.0).abs() < 1e-9);
}

#[test]
fn the_wall_tag_and_note_tools_run_their_commands() {
    let mut rig = Rig::new();
    rig.tool.begin(Mode::WallDimension, None);
    rig.click([6.0, 0.0]).unwrap();
    assert!(
        rig.annotations()
            .iter()
            .all(|e| e.annotation.kind == Kind::Dimension)
    );
    assert!(!rig.annotations().is_empty());
    let before = rig.annotations().len();
    // A tag names the element under the click: the door wins over the wall it stands in.
    rig.tool.begin(Mode::Tag, None);
    rig.click([2.0, 0.0]).unwrap();
    let tag = rig
        .annotations()
        .into_iter()
        .find(|e| e.annotation.kind == Kind::Tag)
        .unwrap();
    assert_eq!(tag.annotation.anchors[0].object, Some(rig.door));
    // A note: click the point, then type; an empty text is refused and the point is kept.
    rig.tool.begin(Mode::Text, None);
    assert!(rig.click([3.0, 3.0]).is_none() && rig.tool.awaiting_text());
    let refused = rig.with_tool(|t, env, run| t.type_text(env, run, "  "));
    assert!(refused.is_err() && rig.tool.awaiting_text());
    rig.with_tool(|t, env, run| t.type_text(env, run, "Kitchen"))
        .unwrap()
        .unwrap();
    let note = rig
        .annotations()
        .into_iter()
        .find(|e| e.annotation.kind == Kind::Text)
        .unwrap();
    assert_eq!(note.annotation.position, Some([3.0, 3.0]));
    assert_eq!(rig.annotations().len(), before + 2);
    assert_eq!(
        spatial::objects(&rig.snapshot(), ANNOTATION).len(),
        before + 2
    );
}

#[test]
fn dragging_a_dimension_line_a_note_and_a_tag_sets_their_offset_and_position() {
    let mut rig = Rig::new();
    let dim = id(
        &rig.invoke(
            "archbuilder.annotation.dimension",
            json!({"anchors": [{"role": "free", "at": [0.0, 0.0]}, {"role": "free", "at": [4.0, 0.0]}], "offset": 1.0}),
        ),
        "annotation",
    );
    let note = id(
        &rig.invoke(
            "archbuilder.annotation.text",
            json!({"text": "n", "at": [1.0, 1.0]}),
        ),
        "annotation",
    );
    let snapshot = rig.snapshot();
    // The line is at y = 1: a point on it finds the dimension, a point on the text finds the note.
    assert_eq!(
        annotation_tool::annotation_at(&snapshot, rig.view(), [2.0, 1.0], 0.05),
        Some(dim)
    );
    assert_eq!(
        annotation_tool::annotation_at(&snapshot, rig.view(), [30.0, 30.0], 0.05),
        None
    );
    rig.with_tool(|_, env, run| annotation_tool::drag(env, run, dim, [2.0, 1.0], [5.0, 2.5]))
        .unwrap();
    rig.with_tool(|_, env, run| annotation_tool::drag(env, run, note, [1.0, 1.0], [2.0, 4.0]))
        .unwrap();
    let entries = rig.annotations();
    let get = |i| {
        entries
            .iter()
            .find(|e| e.id == i)
            .unwrap()
            .annotation
            .clone()
    };
    // Only the part of the move across the measured line changes the offset.
    assert!((get(dim).offset - 2.5).abs() < 1e-6);
    assert_eq!(get(note).position, Some([2.0, 4.0]));
}

#[test]
fn a_dimension_made_by_the_tool_stays_at_the_last_place_of_a_deleted_wall() {
    let mut rig = Rig::new();
    rig.tool.begin(Mode::WallDimension, None);
    rig.click([6.0, 0.0]).unwrap();
    rig.invoke(
        "archbuilder.modify.move",
        json!({"objects": [rig.wall], "displacement": [0.0, 3.0]}),
    );
    Invoker::new(&rig.registry)
        .invoke(
            &rig.document,
            &rig.session,
            Invocation {
                seed: 5,
                selection: vec![rig.wall],
                ..Invocation::new("archbuilder.object.delete", json!({}))
            },
        )
        .unwrap();
    let snapshot = rig.snapshot();
    assert!(spatial::objects(&snapshot, WALL).is_empty());
    let entry = &rig.annotations()[0];
    assert_eq!(entry.state(&snapshot), model::State::Orphaned);
    assert!(entry.annotation.anchors.iter().any(|a| a.at == [10.0, 3.0]));
    let _ = DOOR;
}

fn dimension_at(rig: &Rig, offset: f64) -> ObjectId {
    id(
        &rig.invoke(
            "archbuilder.annotation.dimension",
            json!({"anchors": [{"role": "free", "at": [0.0, 0.0]}, {"role": "free", "at": [4.0, 0.0]}],
                   "offset": offset}),
        ),
        "annotation",
    )
}

#[test]
fn picking_lists_the_annotation_under_the_pointer_before_the_wall_beneath_it() {
    use archbuilder::picker::{Picker, Probe};
    let rig = Rig::new();
    // The dimension line lies over the wall, from x = 0 to 4.
    let dim = dimension_at(&rig, 0.0);
    let snapshot = rig.snapshot();
    let view = rig.view();
    let pick = |at: [f64; 2]| {
        let mut picker = Picker::default();
        picker.set_annotation(annotation_tool::annotation_at(&snapshot, view, at, 0.05));
        picker
            .target(
                &snapshot,
                &Probe {
                    pixel: [0.0, 0.0],
                    at,
                    aperture: 0.05,
                    ray: None,
                    now: std::time::Instant::now(),
                    shown: &|_| true,
                },
            )
            .map(|t| t.id)
    };
    assert_eq!(pick([3.0, 0.0]), Some(dim));
    // Off the annotation the wall is picked again.
    assert_eq!(pick([7.0, 0.0]), Some(rig.wall));
    // A click selects it, and Delete removes it as an annotation.
    Invoker::new(&rig.registry)
        .invoke(
            &rig.document,
            &rig.session,
            Invocation {
                seed: 5,
                selection: vec![dim],
                ..Invocation::new("archbuilder.object.delete", json!({}))
            },
        )
        .unwrap();
    assert!(rig.annotations().is_empty());
    assert_eq!(spatial::objects(&rig.snapshot(), WALL).len(), 1);
}

#[test]
fn the_drag_preview_follows_the_pointer_and_the_release_runs_one_command() {
    use archbuilder_model::annotation::Align;
    let rig = Rig::new();
    let dim = dimension_at(&rig, 1.0);
    let note = id(
        &rig.invoke(
            "archbuilder.annotation.text",
            json!({"text": "n", "at": [1.0, 1.0]}),
        ),
        "annotation",
    );
    let snapshot = rig.snapshot();
    let moved = annotation_tool::dragged(&snapshot, dim, [2.0, 1.0], [2.0, 2.5]).unwrap();
    assert!((moved.offset - 2.5).abs() < 1e-9);
    // The preview drawing has the dimension line where the release would leave it.
    let preview = model::preview(&snapshot, rig.view(), '.', dim, moved);
    let ys: Vec<f64> = preview
        .strokes
        .iter()
        .flat_map(|s| archbuilder_model::plan::flatten(&s.curve))
        .map(|p| p[1])
        .collect();
    assert!(ys.iter().any(|y| (y - 2.5).abs() < 1e-6), "{ys:?}");
    assert!(preview.strokes.iter().all(|s| s.annotation == dim));
    let note_preview = annotation_tool::dragged(&snapshot, note, [1.0, 1.0], [3.0, 2.0]).unwrap();
    assert_eq!(note_preview.position, Some([3.0, 2.0]));
    let overlays = archbuilder::annotation_view::drag_overlays(
        &snapshot,
        rig.view(),
        dim,
        [2.0, 1.0],
        [2.0, 2.5],
        '.',
    );
    assert!(!overlays.is_empty());
    // Nothing was stored by previewing; the release is one command.
    assert!(
        (rig.annotations()
            .iter()
            .find(|e| e.id == dim)
            .unwrap()
            .annotation
            .offset
            - 1.0)
            .abs()
            < 1e-9
    );
    let mut ran = Vec::new();
    let invoker = Invoker::new(&rig.registry);
    let env = Env {
        registry: &rig.registry,
        document: &rig.document,
        session: &rig.session,
        selection: &[],
        seed: 7,
    };
    let (document, session) = (&rig.document, &rig.session);
    annotation_tool::drag(
        &env,
        &mut |inv| {
            ran.push(inv.command.clone());
            invoker.invoke(document, session, inv)
        },
        dim,
        [2.0, 1.0],
        [2.0, 2.5],
    )
    .unwrap();
    assert_eq!(ran, vec!["archbuilder.annotation.set".to_owned()]);
    let _ = Align::Center;
    assert!(
        (rig.annotations()
            .iter()
            .find(|e| e.id == dim)
            .unwrap()
            .annotation
            .offset
            - 2.5)
            .abs()
            < 1e-9
    );
}

#[test]
fn typed_points_place_a_dimension_and_a_note() {
    let mut rig = Rig::new();
    rig.tool.begin(Mode::Dimension, None);
    let type_line = |rig: &mut Rig, text: &str| {
        rig.with_tool(|t, env, run| t.type_line(env, run, text, Some([9.0, 9.0])))
    };
    assert!(type_line(&mut rig, "1,2").unwrap().is_none());
    // Relative to the point before it, then the line through a polar point from the second one.
    assert!(type_line(&mut rig, "@4<0degree").unwrap().is_none());
    assert_eq!(
        rig.tool.anchors().iter().map(|a| a.at).collect::<Vec<_>>(),
        vec![[1.0, 2.0], [5.0, 2.0]]
    );
    assert!(type_line(&mut rig, "nonsense").is_err());
    let made = type_line(&mut rig, "3,3.5").unwrap().unwrap();
    let dim = id(&made, "annotation");
    let a = rig
        .annotations()
        .into_iter()
        .find(|e| e.id == dim)
        .unwrap()
        .annotation;
    assert_eq!((a.kind, a.style), (Kind::Dimension, Style::Aligned));
    assert!((a.offset - 1.5).abs() < 1e-6, "{}", a.offset);
    assert_eq!(
        a.anchors.iter().map(|x| x.at).collect::<Vec<_>>(),
        vec![[1.0, 2.0], [5.0, 2.0]]
    );
    // The note tool takes the point, then the text.
    rig.tool.begin(Mode::Text, None);
    assert!(type_line(&mut rig, "3,4").unwrap().is_none() && rig.tool.awaiting_text());
    type_line(&mut rig, "Hall").unwrap().unwrap();
    let note = rig
        .annotations()
        .into_iter()
        .find(|e| e.annotation.kind == Kind::Text)
        .unwrap();
    assert_eq!(note.annotation.position, Some([3.0, 4.0]));
}

#[test]
fn the_grid_edits_of_an_annotation_are_annotation_set_calls() {
    use arc_ui::Intent;
    let rig = Rig::new();
    let dim = dimension_at(&rig, 1.0);
    let edit = |field: &str, value: Value| {
        Intent::new("archbuilder.property.set")
            .with("objects", json!([dim.to_string()]))
            .with("field", field)
            .with("value", value)
    };
    for (field, value) in [("style", json!(1)), ("override_text", json!("{} net"))] {
        let calls = archbuilder::properties::annotation_edits(&edit(field, value), &rig.snapshot());
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].command, "archbuilder.annotation.set");
        rig.invoke(&calls[0].command, Value::Object(calls[0].params.clone()));
    }
    let a = &rig.annotations()[0].annotation;
    assert_eq!(a.style, Style::Linear);
    assert_eq!(a.text.as_deref(), Some("{} net"));
    assert!(
        archbuilder::properties::annotation_edits(&edit("kind", json!(1)), &rig.snapshot())
            .is_empty()
    );
}

#[test]
fn a_change_of_the_wrap_width_adds_to_each_note() {
    use arc_ui::Intent;
    let rig = Rig::new();
    for (at, wrap) in [(1.0, 1.5), (3.0, 2.0)] {
        rig.invoke(
            "archbuilder.annotation.text",
            json!({"at": [at, 2.0], "text": "note", "wrap": wrap}),
        );
    }
    let notes: Vec<String> = rig.annotations().iter().map(|e| e.id.to_string()).collect();
    let intent = Intent::new("archbuilder.property.set")
        .with("objects", json!(notes))
        .with("field", "wrap")
        .with("change", json!(0.25));
    for call in archbuilder::properties::annotation_edits(&intent, &rig.snapshot()) {
        rig.invoke(&call.command, Value::Object(call.params));
    }
    let mut wraps: Vec<f64> = rig
        .annotations()
        .iter()
        .filter_map(|e| e.annotation.wrap)
        .collect();
    wraps.sort_by(f64::total_cmp);
    assert_eq!(wraps, [1.75, 2.25]);
}

#[test]
fn in_a_section_the_tools_take_levels_tags_and_heights() {
    let mut rig = Rig::new();
    rig.invoke(
        "archbuilder.view.create_section",
        json!({"start": [0.0, -3.0], "end": [10.0, -3.0]}),
    );
    let view = spatial::objects(&rig.snapshot(), archbuilder_model::types::MODEL_VIEW)[0].id;
    let (low, high) = model::side_extent(&rig.snapshot(), view, rig.door).unwrap();
    let middle = f64::midpoint(low[0], high[0]);
    // The level to the head of the door, placed to the left: a height.
    rig.tool.begin(Mode::Dimension, Some(view));
    assert!(rig.click([0.5, low[1]]).is_none());
    assert!(rig.click([middle, high[1]]).is_none());
    assert!(rig.click([-1.0, 1.0]).is_some());
    rig.tool.begin(Mode::Tag, Some(view));
    assert!(rig.click([middle, 1.0]).is_some());
    rig.tool.begin(Mode::SpotElevation, Some(view));
    assert!(rig.click([middle, high[1]]).is_some());
    let entries = model::of_view(&rig.snapshot(), view);
    assert_eq!(entries.len(), 3);
    let height = entries
        .iter()
        .find(|e| e.annotation.kind == Kind::Dimension)
        .unwrap();
    let roles: Vec<Role> = height.annotation.anchors.iter().map(|a| a.role).collect();
    assert_eq!(roles, [Role::Level, Role::Head]);
    let measured = model::measured(&rig.snapshot(), &height.annotation);
    assert!((measured[0] - high[1]).abs() < 1e-6, "{measured:?}");
}

#[test]
fn two_clicked_walls_make_an_angle_and_a_clicked_curved_wall_a_radius() {
    let mut rig = Rig::new();
    rig.invoke(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [0.0, 5.0]}),
    );
    rig.invoke(
        "archbuilder.wall.create_arc",
        json!({"start": [24.0, 0.0], "end": [20.0, 0.0], "through": [22.0, 2.0]}),
    );
    rig.tool.begin(Mode::AngleDimension, None);
    assert!(rig.click([6.0, 0.0]).is_none());
    assert!(rig.click([0.0, 3.0]).is_none());
    assert!(rig.click([2.0, 2.0]).is_some());
    rig.tool.begin(Mode::RadiusDimension, None);
    // A straight wall is not taken.
    assert!(rig.click([6.0, 0.0]).is_none());
    assert!(rig.tool.anchors().is_empty());
    assert!(rig.click([22.0, 2.0]).is_none());
    assert!(rig.click([22.0, 3.0]).is_some());
    let styles: Vec<model::Style> = rig
        .annotations()
        .iter()
        .map(|e| e.annotation.style)
        .collect();
    assert_eq!(styles.len(), 2);
    assert!(styles.contains(&model::Style::Angular) && styles.contains(&model::Style::Radial));
}

#[test]
fn running_dimensions_take_objects_until_a_click_beside_them_places_the_line() {
    let mut rig = Rig::new();
    for (mode, style, texts) in [
        (
            Mode::ChainDimension,
            Style::Linear,
            ["2.00", "8.00"].as_slice(),
        ),
        (Mode::BaselineDimension, Style::Baseline, &["8.00", "10.00"]),
        (
            Mode::OrdinateDimension,
            Style::Ordinate,
            &["0.00", "8.00", "10.00"],
        ),
    ] {
        rig.tool.begin(mode, None);
        // The far end, the near end and the door between them.
        for at in [[10.0, 0.0], [0.0, 0.0], [2.0, 0.0]] {
            assert!(rig.click(at).is_none());
        }
        // The same point again adds nothing.
        assert!(rig.click([2.0, 0.0]).is_none());
        assert_eq!(rig.tool.anchors().len(), 3);
        // Far to the side of the middle, and still above the row: measured along the wall.
        let annotation = id(&rig.click([1.0, 3.0]).unwrap(), "annotation");
        assert!(rig.tool.anchors().is_empty());
        let a = rig.annotations();
        let a = &a.iter().find(|e| e.id == annotation).unwrap().annotation;
        assert_eq!(a.style, style);
        rig.invoke(
            "archbuilder.annotation.dimension_style",
            json!({"decimals": 2, "units": false, "terminator": "arrow", "text_height": 5.0}),
        );
        let drawing = model::drawing(&rig.snapshot(), rig.view(), '.');
        let mut shown: Vec<_> = drawing
            .texts
            .iter()
            .filter(|t| t.annotation == annotation)
            .collect();
        shown.sort_by(|a, b| a.text.len().cmp(&b.text.len()).then(a.text.cmp(&b.text)));
        let read: Vec<&str> = shown.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(read, texts);
        // 5 mm at 1:100 or the scale of the view.
        let snapshot = rig.snapshot();
        let view = spatial::get(&snapshot, rig.view()).unwrap();
        let scale = archbuilder_model::view::settings_of(&snapshot, &view)
            .unwrap()
            .scale;
        assert!((shown[0].height - scale * 0.005).abs() < 1e-9);
        // The line lies above the wall, where the click was.
        assert!(shown.iter().all(|t| t.at[1] > 2.5), "{shown:?}");
    }
}

#[test]
fn the_grid_edits_of_a_dimension_style_are_one_command_per_view() {
    let rig = Rig::new();
    let edit = |field: &str, value: Value| {
        let intent = arc_ui::Intent::new("archbuilder.property.set")
            .with("objects", json!([rig.view().to_string()]))
            .with("field", field)
            .with("value", value);
        let edits = archbuilder::properties::dimension_edits(&intent)?;
        assert_eq!(edits.len(), 1);
        rig.invoke(&edits[0].command, Value::Object(edits[0].params.clone()));
        Some(model::DimensionStyle::of(&rig.snapshot(), rig.view()))
    };
    assert_eq!(
        edit(model::DIMENSION_TERMINATOR, json!(3))
            .unwrap()
            .terminator,
        3
    );
    assert_eq!(
        edit(model::DIMENSION_DECIMALS, json!(4)).unwrap().decimals,
        Some(3)
    );
    assert_eq!(
        edit(model::DIMENSION_DECIMALS, json!(0)).unwrap().decimals,
        None
    );
    assert!(edit(model::DIMENSION_UNITS, json!(false)).unwrap().plain);
    let style = edit(model::DIMENSION_TEXT, json!(3.5)).unwrap();
    assert!((style.text_height - 3.5).abs() < 1e-12);
    assert!(edit("name", json!("x")).is_none());
}
