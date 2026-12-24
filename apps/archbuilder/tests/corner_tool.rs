//! The corner tool without a window: pick, next and previous, the ghost, apply and cancel (A22
//! of `docs/product/editing-behavior.md`).

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder::corner_tool::CornerTool;
use archbuilder_model::corner::Kind;
use archbuilder_model::spatial;
use archbuilder_model::wall::Wall;
use serde_json::{Value as Json, json};

struct Rig {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
}

impl Rig {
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
        let rig = Self {
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        rig.run(Invocation::new("archbuilder.project.new", json!({})));
        rig
    }

    fn run(&self, invocation: Invocation) -> Json {
        Invoker::new(&self.registry)
            .invoke(&self.document, &self.session, invocation)
            .unwrap()
            .value
    }

    fn wall(&self, a: [f64; 2], b: [f64; 2]) -> ObjectId {
        self.run(Invocation::new(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "thickness": 0.2}),
        ))["wall"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }

    fn footprint(&self, id: ObjectId) -> [[f64; 2]; 4] {
        let s = self.document.snapshot();
        archbuilder_model::join::footprint_of(&s, &spatial::get(&s, id).unwrap()).unwrap()
    }
}

/// Three walls meeting at (0, 0), and their storey.
fn node(rig: &Rig) -> ([ObjectId; 3], ObjectId) {
    let walls = [
        rig.wall([0.0, 0.0], [5.0, 0.0]),
        rig.wall([0.0, 0.0], [-3.0, 4.0]),
        rig.wall([0.0, 0.0], [-3.0, -4.0]),
    ];
    let snapshot = rig.document.snapshot();
    let storey = spatial::get(&snapshot, walls[0])
        .unwrap()
        .header
        .owner
        .unwrap();
    (walls, storey)
}

#[test]
fn a22_the_tool_ghosts_the_present_arrangement_and_steps_round_the_list() {
    let rig = Rig::new();
    let (_, storey) = node(&rig);
    let snapshot = rig.document.snapshot();
    let mut tool = CornerTool::new();
    // A click away from any corner picks nothing.
    assert!(!tool.pick(&snapshot, storey, [2.5, 1.0], 0.3, &|_| true));
    assert!(!tool.running());
    // A click on the node: the arrangement the corner has is ghosted first.
    assert!(tool.pick(&snapshot, storey, [0.1, 0.0], 0.3, &|_| true));
    assert_eq!(tool.at(), Some([0.0, 0.0]));
    let first = tool.shown().unwrap();
    assert!(first.present && first.index == 0 && first.kind == Kind::Joined);
    let (ends, ghost) = tool.ghost().unwrap();
    assert_eq!(ends.len(), 3);
    for (end, feet) in ends.iter().zip(ghost) {
        assert_eq!(feet[0], rig.footprint(end.wall));
    }
    // Next walks the list without repeats and returns to the first; previous goes back.
    let mut seen = Vec::new();
    for _ in 0..first.count {
        tool.next();
        seen.push(tool.shown().unwrap().index);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), first.count);
    assert_eq!(tool.shown().unwrap().index, 0);
    tool.previous();
    assert_eq!(tool.shown().unwrap().index, first.count - 1);
    tool.next();
    // Applying the present arrangement changes nothing: no invocation, no undo step.
    assert!(tool.apply().is_none());
    assert!(!tool.running());
    // Cancelling a pick changes nothing either.
    assert!(tool.pick(&snapshot, storey, [0.0, 0.0], 0.3, &|_| true));
    tool.next();
    tool.cancel();
    assert!(!tool.running() && tool.ghost().is_none());
}

#[test]
fn a22_applying_leaves_the_walls_as_the_ghost_showed_them_for_this_node_only() {
    let rig = Rig::new();
    let (walls, storey) = node(&rig);
    let snapshot = rig.document.snapshot();
    let read = |snapshot: &Snapshot, id: ObjectId| {
        Wall::from_values(&spatial::get(snapshot, id).unwrap().values).unwrap()
    };
    let before: Vec<[[f64; 2]; 4]> = walls.iter().map(|w| rig.footprint(*w)).collect();
    let far: Vec<Wall> = walls.iter().map(|w| read(&snapshot, *w)).collect();
    let mut tool = CornerTool::new();
    assert!(tool.pick(&snapshot, storey, [0.0, 0.0], 0.3, &|_| true));
    tool.next();
    let ghost: Vec<[[f64; 2]; 4]> = tool.ghost().unwrap().1.iter().map(|f| f[0]).collect();
    assert_ne!(ghost, before);
    let invocation = tool.apply().unwrap();
    assert_eq!(invocation.command, "archbuilder.wall.corner");
    rig.run(invocation);
    let now: Vec<[[f64; 2]; 4]> = walls.iter().map(|w| rig.footprint(*w)).collect();
    assert_eq!(now, ghost);
    // Stored for this node only: the far ends keep their place and their join style.
    let after = rig.document.snapshot();
    for (wall, was) in walls.iter().zip(&far) {
        let wall = read(&after, *wall);
        assert_eq!(wall.end_join, was.end_join);
        assert_eq!((wall.start, wall.end), (was.start, was.end));
    }
    // One undo step restores the corner, and the tool shows it as the present one again.
    assert!(rig.document.undo().wait().unwrap().value);
    let restored: Vec<[[f64; 2]; 4]> = walls.iter().map(|w| rig.footprint(*w)).collect();
    assert_eq!(restored, before);
    assert!(tool.pick(&rig.document.snapshot(), storey, [0.0, 0.0], 0.3, &|_| true));
    assert!(tool.shown().unwrap().present);
}
