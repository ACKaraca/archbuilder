//! Runs a command list against a document as one undo step, or against a private copy.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{Invocation, Invoker, Registry, Session};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use serde::Serialize;
use serde_json::Value;

use crate::catalog::Catalog;
use crate::complete::{Done, Finish, Part, Scene, complete, drawings, site, structure, tidy};
use crate::error::codes;
use crate::steps::Step;

/// What is told of a step: its command and how long it took.
pub type Spent<'a> = &'a dyn Fn(&str, std::time::Duration);

/// How to run.
pub struct RunOptions<'a> {
    /// The seed of the new objects' identifiers.
    pub seed: u64,
    /// The name of the undo step.
    pub group: &'a str,
    /// Stops the run; the document goes back to where it was.
    pub cancel: Cancel,
    /// The revision the document must be at when the run starts.
    pub expected_revision: Option<u64>,
    /// Told the number of steps done and the number of all steps.
    pub progress: Option<&'a dyn Fn(usize, usize)>,
    /// Told the command of each step and how long it took.
    pub spent: Option<Spent<'a>>,
    /// Names that already stand for identifiers.
    pub bound: BTreeMap<String, String>,
    /// The parts of a complete project to add after the steps, in the same undo step.
    pub finish: Option<Finish<'a>>,
}

impl RunOptions<'_> {
    /// Options with a seed and the name of the undo step, and nothing else set.
    #[must_use]
    pub fn new(seed: u64, group: &str) -> RunOptions<'_> {
        RunOptions {
            seed,
            group,
            cancel: Cancel::new(),
            expected_revision: None,
            progress: None,
            spent: None,
            bound: BTreeMap::new(),
            finish: None,
        }
    }
}

/// A step that did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    /// The number of the step.
    pub step: usize,
    /// Its command.
    pub command: String,
    /// `missing` when the command does not exist here, else the error code.
    pub reason: String,
}

/// What a run did.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunReport {
    /// The number of steps that ran.
    pub steps: usize,
    /// The optional steps that did not.
    pub skipped: Vec<Skipped>,
    /// The identifiers by the names the steps gave them.
    #[serde(skip)]
    pub bound: BTreeMap<String, String>,
    /// The parts added after the steps.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Done>,
    /// The document's revision afterwards.
    pub revision: u64,
}

/// Runs `steps` in one undo step. When a step that is not optional fails, or on a cancel, the
/// document goes back to where it was.
///
/// # Errors
/// `ab.assist.step_failed` with the step, its command and the code of the refusal; the errors of
/// the document's undo group.
pub fn run(
    registry: &Registry,
    document: &Document,
    session: &Session,
    steps: &[Step],
    options: &RunOptions<'_>,
) -> Result<RunReport> {
    let mut invoke = |invocation| {
        Invoker::new(registry)
            .invoke(document, session, invocation)
            .map(|outcome| outcome.value)
    };
    let mut runner = Runner::new(registry, document, steps.len(), options, &mut invoke);
    let initial = steps.iter().take_while(|s| s.initial).count();
    let (first, rest) = steps.split_at(initial);
    for (index, step) in first.iter().enumerate() {
        runner.step(index, step, None)?;
    }
    document.begin_group(options.group).wait()?;
    let outcome = rest
        .iter()
        .enumerate()
        .try_for_each(|(i, step)| runner.step(initial + i, step, Some(options.group)))
        .and_then(|()| runner.finish(steps.len(), Some(options.group)));
    if let Err(error) = outcome {
        document.fail_group().wait()?;
        return Err(error);
    }
    document.end_group().wait()?;
    let mut report = runner.report;
    report.revision = document.snapshot().revision();
    Ok(report)
}

/// Runs `steps` through `invoke`, which runs each command on `document` and gives its result. It
/// makes no undo group, and after an error the steps before it stay.
pub(crate) fn drive(
    registry: &Registry,
    document: &Document,
    steps: &[Step],
    options: &RunOptions<'_>,
    invoke: &mut dyn FnMut(Invocation) -> Result<Value>,
) -> Result<RunReport> {
    let mut runner = Runner::new(registry, document, steps.len(), options, invoke);
    for (index, step) in steps.iter().enumerate() {
        runner.step(index, step, None)?;
    }
    runner.finish(steps.len(), None)?;
    Ok(runner.report)
}

/// Runs `steps` on a private copy of the document; the document itself is not touched.
///
/// # Errors
/// As [`run`], and the errors of opening the copy.
pub fn preview(
    registry: &Registry,
    document: &Document,
    session: &Session,
    steps: &[Step],
    options: &RunOptions<'_>,
) -> Result<(RunReport, Snapshot)> {
    let copy = private_copy(&document.snapshot())?;
    let report = run(registry, &copy, session, steps, options)?;
    Ok((report, copy.snapshot()))
}

/// A document of its own with the content of `snapshot`.
///
/// # Errors
/// The errors of opening a document.
pub fn private_copy(snapshot: &Snapshot) -> Result<Document> {
    let copy = Document::open(
        snapshot.clone(),
        Arc::new(Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )?;
    archbuilder_commands::install(&copy);
    Ok(copy)
}

struct Runner<'a> {
    registry: &'a Registry,
    document: &'a Document,
    invoke: &'a mut dyn FnMut(Invocation) -> Result<Value>,
    options: &'a RunOptions<'a>,
    total: usize,
    catalog: Option<Catalog>,
    /// Whether the plans of the services are drawn, which the legends beside them read.
    drawn: bool,
    report: RunReport,
}

impl<'a> Runner<'a> {
    fn new(
        registry: &'a Registry,
        document: &'a Document,
        total: usize,
        options: &'a RunOptions<'a>,
        invoke: &'a mut dyn FnMut(Invocation) -> Result<Value>,
    ) -> Self {
        Self {
            registry,
            document,
            invoke,
            options,
            total,
            catalog: None,
            drawn: false,
            report: RunReport {
                bound: with_today(&options.bound),
                ..RunReport::default()
            },
        }
    }

    /// Adds the parts of a complete project to the buildings that stand now. `index` is the number
    /// of the first step.
    fn finish(&mut self, mut index: usize, group: Option<&str>) -> Result<()> {
        let Some(finish) = self.options.finish else {
            return Ok(());
        };
        let made: Vec<ObjectId> = (0..)
            .map_while(|b| self.report.bound.get(&format!("b{b}"))?.parse().ok())
            .collect();
        for part in finish.parts {
            let snapshot = self.document.snapshot();
            let scene = Scene {
                snapshot: &snapshot,
                buildings: finish.buildings.unwrap_or(&made),
                rules: finish.rules,
                turkish: finish.turkish,
                site: finish.site,
                street: finish.street,
            };
            // The drawings of a new building have a site plan, also when nothing is built there.
            if *part == Part::Drawings
                && finish.buildings.is_none()
                && !finish.parts.contains(&Part::Site)
            {
                let steps = site::plot_line(&scene)?;
                index = self.more(index, &steps, group)?;
            }
            let snapshot = self.document.snapshot();
            let part_of = complete(
                *part,
                &Scene {
                    snapshot: &snapshot,
                    ..scene
                },
            )?;
            self.total += part_of.steps.len();
            for step in &part_of.steps {
                self.step(index, step, group)?;
                index += 1;
            }
            if *part == Part::Structure && !part_of.steps.is_empty() {
                let steps = structure::joins(&self.document.snapshot());
                index = self.more(index, &steps, group)?;
            }
            if *part == Part::Drawings {
                // Laid out and numbered from what the steps before have drawn.
                let steps = drawings::clear_tags(&self.document.snapshot());
                index = self.more(index, &steps, group)?;
                // A view laid out at another scale draws its texts and marks a little
                // differently than foreseen, so the layout is looked at once more.
                for _ in 0..2 {
                    let (steps, closed) = tidy::lay_out(&self.document.snapshot());
                    index = self.more(index, &steps, group)?;
                    let steps = tidy::number(&self.document.snapshot(), &closed);
                    index = self.more(index, &steps, group)?;
                }
            }
            self.report.parts.push(Done {
                part: *part,
                report: part_of.report,
                findings: part_of.findings,
            });
        }
        Ok(())
    }

    fn more(&mut self, mut index: usize, steps: &[Step], group: Option<&str>) -> Result<usize> {
        self.total += steps.len();
        for step in steps {
            self.step(index, step, group)?;
            index += 1;
        }
        Ok(index)
    }

    fn step(&mut self, index: usize, step: &Step, group: Option<&str>) -> Result<()> {
        if self.options.cancel.is_cancelled() {
            return Err(failed(index, step, "cancelled"));
        }
        if self.registry.get(&step.command).is_none() {
            return self.skip(index, step, "missing");
        }
        let Some(params) = self.resolve(&step.params) else {
            return self.skip(index, step, "unresolved");
        };
        if step.command == "archbuilder.sheet.place_item" && !self.drawn {
            self.drawn = true;
            let snapshot = self.document.snapshot();
            let services: Vec<ObjectId> =
                archbuilder_model::spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)
                    .iter()
                    .map(|v| v.id)
                    .filter(|v| {
                        archbuilder_model::plan::discipline(&snapshot, *v)
                            .is_some_and(|d| d == "mechanical" || d == "electrical")
                    })
                    .collect();
            archbuilder_model::drawing::prepare(&snapshot, &services, &self.options.cancel);
        }
        let invocation = Invocation {
            seed: mix(self.options.seed, index),
            group: group.map(str::to_owned),
            cancel: self.options.cancel.clone(),
            expected_revision: self.options.expected_revision.filter(|_| index == 0),
            initial: step.initial,
            selection: step.selection.clone(),
            ..Invocation::new(step.command.clone(), params)
        };
        let clock = std::time::Instant::now();
        let result = (self.invoke)(invocation);
        if let Some(spent) = self.options.spent {
            spent(&step.command, clock.elapsed());
        }
        match result {
            Ok(value) => {
                for (name, pointer) in &step.bind {
                    if let Some(id) = value.pointer(pointer).and_then(Value::as_str) {
                        self.report.bound.insert(name.clone(), id.to_owned());
                    }
                }
                self.report.steps += 1;
                if let Some(progress) = self.options.progress {
                    progress(index + 1, self.total);
                }
                Ok(())
            }
            Err(error) if step.optional && !self.options.cancel.is_cancelled() => {
                self.skip(index, step, error.code())
            }
            Err(error) => Err(failed(index, step, error.code()).with_source(error)),
        }
    }

    fn skip(&mut self, index: usize, step: &Step, reason: &str) -> Result<()> {
        if !step.optional {
            return Err(failed(index, step, reason));
        }
        self.report.skipped.push(Skipped {
            step: index,
            command: step.command.clone(),
            reason: reason.to_owned(),
        });
        Ok(())
    }

    /// The parameters with every reference replaced; `None` when one stands for nothing.
    fn resolve(&mut self, value: &Value) -> Option<Value> {
        match value {
            Value::Object(map) => {
                if let (1, Some((key, Value::String(name)))) = (map.len(), map.iter().next()) {
                    match key.as_str() {
                        "$ref" => return self.report.bound.get(name).cloned().map(Value::String),
                        "$type" => return self.type_id(name),
                        "$plan_view" => return self.plan_view(name),
                        "$level" => return self.level(name),
                        _ => {}
                    }
                }
                map.iter()
                    .map(|(k, v)| Some((k.clone(), self.resolve(v)?)))
                    .collect::<Option<serde_json::Map<_, _>>>()
                    .map(Value::Object)
            }
            Value::Array(list) => list
                .iter()
                .map(|v| self.resolve(v))
                .collect::<Option<Vec<_>>>()
                .map(Value::Array),
            other => Some(other.clone()),
        }
    }

    fn type_id(&mut self, role: &str) -> Option<Value> {
        let document = self.document;
        let catalog = self
            .catalog
            .get_or_insert_with(|| Catalog::read(&document.snapshot()));
        catalog.get(role).map(|id| Value::String(id.to_string()))
    }

    fn level(&self, name: &str) -> Option<Value> {
        let storey = self.report.bound.get(name)?.parse().ok()?;
        let snapshot = self.document.snapshot();
        let storey = archbuilder_model::spatial::get(&snapshot, storey)?;
        archbuilder_model::spatial::level_of(&snapshot, &storey)
            .map(|level| Value::String(level.id.to_string()))
    }

    fn plan_view(&self, name: &str) -> Option<Value> {
        let storey = self.report.bound.get(name)?.parse().ok()?;
        archbuilder_model::view::of_storey(&self.document.snapshot(), storey)
            .first()
            .map(|v| Value::String(v.id.to_string()))
    }
}

fn failed(index: usize, step: &Step, reason: &str) -> Error {
    Error::new(codes::STEP_FAILED)
        .with_arg("command", step.command.clone())
        .with_arg("reason", reason.to_owned())
        .with_detail("step", i64::try_from(index).unwrap_or(i64::MAX))
        .with_detail("command", step.command.clone())
        .with_detail("reason", reason.to_owned())
        .with_detail("params", step.params.to_string())
}

/// A seed of its own for each step.
fn mix(seed: u64, index: usize) -> u64 {
    crate::geom::Rng::new(
        seed ^ (u64::try_from(index)
            .unwrap_or(0)
            .wrapping_mul(0x0001_0000_01b3)),
    )
    .next_u64()
}

/// The names known before the first step, with the day on which the building is made.
fn with_today(bound: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut bound = bound.clone();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
    let day = archbuilder_model::time::iso8601(now);
    bound
        .entry(crate::emit::TODAY.to_owned())
        .or_insert_with(|| day.chars().take(10).collect());
    bound
}
