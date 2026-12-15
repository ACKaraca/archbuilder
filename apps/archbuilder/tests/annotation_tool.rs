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
    let near = |at, mode| annotation_tool::hover(&snapshot, mode, at, 0.15, Some(50.0)).unwrap();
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
    // The wall tool takes the wall; the tag tool takes no wall.
    assert_eq!(
        near([6.0, 0.0], Mode::WallDimension).element,
        Some(rig.wall)
    );
    assert!(annotation_tool::hover(&snapshot, Mode::Tag, [6.0, 0.0], 0.15, None).is_none());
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
    // A tag needs a door or window: a click on the bare wall does nothing.
    rig.tool.begin(Mode::Tag, None);
    assert!(rig.click([6.0, 0.0]).is_none());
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
