//! Whole buildings: a brief becomes a plan, and the plan becomes calls on the working copy, so a
//! designed building is a proposal like any other change.

use std::collections::BTreeSet;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{Registry, Session};
use arc_doc::Snapshot;
use archbuilder_commands::element_type::standard_names;
use archbuilder_model::{spatial, types};
use serde::Serialize;
use serde_json::json;

use super::offline::differences;
use super::work::{Reach, Workspace, session};
use super::{Outcome, Trace, findings_of};
use crate::plan::{Finding, Metrics, Severity};
use crate::run::{RunOptions, Skipped};
use crate::steps::Step;
use crate::{Brief, FullBrief, Rules, Target, emit};

/// The building of a proposal.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Design {
    /// The brief it was made from.
    #[serde(skip)]
    pub asked: Brief,
    /// Its walls. The building itself can be part of the starting content of an empty project.
    #[serde(skip)]
    pub walls: BTreeSet<ObjectId>,
    /// The brief with nothing left open.
    pub brief: FullBrief,
    /// The figures.
    pub metrics: Metrics,
    /// The rooms by name, how many of each, and from what to what area in m².
    pub rooms: Vec<String>,
    /// What the checks of the plan found.
    pub findings: Vec<Finding>,
    /// Whether the document has a building, so that the new one stands beside it.
    pub beside: bool,
    /// The parts added to the bare building.
    pub parts: Vec<crate::complete::Done>,
    /// Drawings and equipment that could not be made.
    pub skipped: Vec<Skipped>,
}

/// Designs a building in `workspace`. On an error the workspace may hold a part of it. With
/// `strict` a building that does not fit its plot is refused.
pub(super) fn design(
    workspace: &mut Workspace,
    registry: &Registry,
    session: &Session,
    brief: &Brief,
    strict: bool,
    cancel: &Cancel,
    progress: Option<&dyn Fn(usize, usize)>,
) -> Result<Design> {
    let rules = Rules::named(brief.rules.as_deref().unwrap_or("default"))?;
    let plan = if strict {
        crate::plot::within(brief, &rules)?
    } else {
        crate::plan_with(brief, &rules)?
    };
    if let Some(broken) = plan.findings.iter().find(|f| f.severity == Severity::Error) {
        return Err(Error::new(crate::error::codes::PLAN_REFUSED)
            .with_detail("rule", broken.rule.clone())
            .with_detail("value", broken.value)
            .with_detail("limit", broken.limit));
    }
    let walls = |s: &Snapshot| -> BTreeSet<ObjectId> {
        let walls = spatial::objects(s, types::WALL);
        walls.iter().map(|w| w.id).collect()
    };
    let standing = walls(&workspace.snapshot());
    let target = Target::of(&workspace.snapshot());
    let mut steps = Vec::new();
    if matches!(target, Target::Untouched { .. }) {
        steps = in_language(&workspace.snapshot(), plan.brief.turkish);
    }
    steps.extend(emit::steps(&plan, &target));
    let options = RunOptions {
        cancel: cancel.clone(),
        progress,
        bound: target.bound(),
        finish: Some(plan.brief.finish(&rules)),
        ..RunOptions::new(plan.seed, "assist")
    };
    let reach = Reach {
        objects: usize::MAX,
        ..Reach::default()
    };
    let document = workspace.document();
    let report = crate::run::drive(registry, &document, &steps, &options, &mut |invocation| {
        workspace
            .run(registry, session, &reach, invocation)
            .map(|(value, ..)| value)
    })?;
    Ok(Design {
        asked: brief.clone(),
        walls: &walls(&workspace.snapshot()) - &standing,
        rooms: crate::check::rooms(&plan),
        brief: plan.brief,
        metrics: plan.metrics,
        findings: plan.findings,
        beside: matches!(target, Target::Existing { .. }),
        parts: report.parts,
        skipped: report.skipped,
    })
}

/// The types and materials of a new project that was begun in the other language get the names of
/// this one: schedules and legends show them.
fn in_language(snapshot: &Snapshot, turkish: bool) -> Vec<Step> {
    let [from, to] = if turkish { ["en", "tr"] } else { ["tr", "en"] }.map(standard_names);
    let kinds = [
        types::WALL_TYPE,
        types::FLOOR_TYPE,
        types::CEILING_TYPE,
        types::ROOF_TYPE,
        types::DOOR_TYPE,
        types::WINDOW_TYPE,
        types::MATERIAL,
    ];
    let objects = kinds.iter().flat_map(|k| spatial::objects(snapshot, k));
    objects
        .filter_map(|o| {
            let name = types::text(&o.values, 0)?;
            let at = from.iter().position(|f| f == name)?;
            let params = json!({"object": o.id.to_string(), "name": to.get(at)?});
            Some(Step::new("archbuilder.object.rename", params).optional())
        })
        .collect()
}

/// Adds the parts of `finish` to standing buildings. On an error the calls before it stay.
pub(super) fn finish(
    workspace: &mut Workspace,
    registry: &Registry,
    session: &Session,
    reach: &Reach,
    finish: crate::complete::Finish<'_>,
    cancel: &Cancel,
) -> Result<crate::run::RunReport> {
    let options = RunOptions {
        cancel: cancel.clone(),
        finish: Some(finish),
        ..RunOptions::new(workspace.snapshot().revision(), "assist")
    };
    let document = workspace.document();
    crate::run::drive(registry, &document, &[], &options, &mut |invocation| {
        workspace
            .run(registry, session, reach, invocation)
            .map(|(value, ..)| value)
    })
}

/// A building for `brief` as a proposal for the document of `snapshot`, without a model.
/// `progress` is told the number of steps done and of all steps.
///
/// # Errors
/// The errors of the plan and of its steps; `base.cancelled`.
pub fn from_brief(
    registry: &Registry,
    snapshot: &Snapshot,
    brief: &Brief,
    language: &str,
    seed: u64,
    cancel: &Cancel,
    progress: Option<&dyn Fn(usize, usize)>,
) -> Result<Outcome> {
    let brief = Brief {
        language: brief.language.clone().or_else(|| Some(language.to_owned())),
        ..brief.clone()
    };
    let language = brief.language.as_deref().unwrap_or(language);
    let mut workspace = Workspace::new(snapshot, seed)?;
    let session = session(language)?;
    let design = design(
        &mut workspace,
        registry,
        &session,
        &brief,
        false,
        cancel,
        progress,
    )?;
    Ok(Outcome {
        answer: differences(language == "tr", &design).join("\n"),
        assumptions: Vec::new(),
        citations: Vec::new(),
        proposal: workspace.proposal(language),
        findings: Some(findings_of(&workspace)),
        design: Some(design),
        preview: Some(workspace.snapshot()),
        undone: None,
        stopped: None,
        trace: Trace::default(),
    })
}
