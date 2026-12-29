//! The tool for single lines on a section, without a window: hide, restore, a part, bad words.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder::line_tool::{Drawn, LineTool};
use archbuilder_model::linework::{self, Line};
use archbuilder_model::spatial;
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

    fn lines(&self, view: ObjectId) -> Vec<Line> {
        let s = self.document.snapshot();
        linework::of_view(&s, &spatial::get(&s, view).unwrap())
    }

    /// Clicks on the drawing of `view` as it is now, and runs what comes back.
    fn click(&self, tool: &mut LineTool, view: ObjectId, at: [f64; 2]) -> bool {
        let drawn = Drawn::of(&self.document.snapshot(), view, false);
        assert!(drawn.is_some());
        let reply = tool.click(drawn.as_ref(), at, 0.05, &|_| true);
        let runs = reply.run.is_some();
        if let Some(invocation) = reply.run {
            self.run(invocation);
        }
        runs
    }
}

#[test]
fn a_line_of_a_section_is_hidden_restored_and_changed_in_part() {
    let rig = Rig::new();
    rig.run(Invocation::new(
        "archbuilder.wall.create",
        json!({"start": [0.0, 5.0], "end": [6.0, 5.0], "thickness": 0.2, "height": 3.0}),
    ));
    let made = rig.run(Invocation::new(
        "archbuilder.view.create_section",
        json!({"start": [-1.0, 0.0], "end": [7.0, 0.0], "depth": 10.0}),
    ));
    let view: ObjectId = made["view"].as_str().unwrap().parse().unwrap();
    // The upper edge of the wall, wherever the section counts its width from.
    let top = {
        let s = rig.document.snapshot();
        let object = spatial::get(&s, view).unwrap();
        let cancel = arc_base::Cancel::new();
        let built =
            archbuilder_model::plan::build_vertical(&s, &object, &Default::default(), &cancel)
                .unwrap();
        (0..90)
            .map(|i| [f64::from(i) * 0.1 - 1.0, 3.0])
            .filter(|at| linework::pick(&[&built], *at, 0.02, &|_| true).is_some())
            .collect::<Vec<_>>()
    };
    assert!(top.len() > 50, "{top:?}");
    let middle = top[top.len() / 2];

    let mut tool = LineTool::new();
    assert!(!rig.click(&mut tool, view, [middle[0], 20.0]));
    assert!(rig.click(&mut tool, view, middle));
    assert!(rig.lines(view).iter().any(|l| l.look.hidden));

    assert!(tool.text("nonsense").notice.is_some());
    tool.text("restore");
    assert!(rig.click(&mut tool, view, middle));
    assert_eq!(rig.lines(view), []);

    tool.text("0,7");
    tool.text("part");
    assert!(!rig.click(&mut tool, view, middle));
    assert!(tool.in_parts());
    assert!(!rig.click(&mut tool, view, [middle[0] - 1.0, 3.0]));
    assert!(rig.click(&mut tool, view, [middle[0] + 1.0, 3.0]));
    assert!(!tool.in_parts());
    let lines = rig.lines(view);
    let part = lines.first().unwrap();
    assert_eq!(part.look.weight, Some(0.7));
    let length = (part.to[0] - part.from[0]).hypot(part.to[1] - part.from[1]);
    assert!((length - 2.0).abs() < 1.0e-6, "{length}");
}
