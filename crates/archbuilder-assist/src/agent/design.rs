//! Whole buildings: a brief becomes a plan, and the plan becomes calls on the working copy, so a
//! designed building is a proposal like any other change.

use std::collections::BTreeSet;

use arc_base::{Cancel, Error, ObjectId, Result};
use arc_command::{Registry, Session};
use arc_doc::Snapshot;
use archbuilder_commands::element_type::standard_names;
use archbuilder_model::{figures, schedule, sheet, spatial, types};
use serde::Serialize;
use serde_json::json;

use super::offline::differences;
use super::work::{Reach, Workspace, session};
use super::{Outcome, Proposal, Trace, findings_of};
use crate::plan::{Finding, Metrics, Severity};
use crate::run::{RunOptions, Skipped};
use crate::steps::{Step, reference};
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

/// The number of the sheet with the figures of the project.
const PERMIT_SHEET: &str = "A-000";

/// The set of sheets of a building permit as a proposal, without a model: the views, dimensions,
/// tags, schedules and sheets that are missing, and before them a sheet with the figures of the
/// project and the list of the sheets. What is there stays. `progress` is told the number of steps
/// done and of all steps.
///
/// # Errors
/// The errors of the steps; `base.cancelled`.
pub fn permit(
    registry: &Registry,
    snapshot: &Snapshot,
    language: &str,
    seed: u64,
    cancel: &Cancel,
    progress: Option<&dyn Fn(usize, usize)>,
) -> Result<Option<Proposal>> {
    let mut workspace = Workspace::new(snapshot, seed)?;
    let session = session(language)?;
    let buildings: Vec<ObjectId> = spatial::buildings(snapshot).iter().map(|b| b.id).collect();
    let reach = Reach {
        objects: usize::MAX,
        ..Reach::default()
    };
    let rules = Rules::named("default")?;
    let turkish = language.starts_with("tr");
    let parts = crate::complete::Finish {
        parts: &[crate::complete::Part::Drawings],
        rules: &rules,
        turkish,
        site: None,
        street: None,
        buildings: Some(&buildings),
    };
    let steps = |options: &RunOptions<'_>, steps: &[Step], workspace: &mut Workspace| {
        let document = workspace.document();
        crate::run::drive(registry, &document, steps, options, &mut |invocation| {
            workspace
                .run(registry, &session, &reach, invocation)
                .map(|(value, ..)| value)
        })
    };
    let options = RunOptions {
        cancel: cancel.clone(),
        progress,
        finish: Some(parts),
        ..RunOptions::new(snapshot.revision(), "permit")
    };
    steps(&options, &[], &mut workspace)?;
    let front = front_sheet(&workspace.snapshot(), turkish);
    let options = RunOptions {
        finish: None,
        ..options
    };
    steps(&options, &front, &mut workspace)?;
    Ok(workspace.proposal(language))
}

/// The sheet with the figures of the project and the list of its sheets; none when a sheet has
/// the figures already.
fn front_sheet(snapshot: &Snapshot, turkish: bool) -> Vec<Step> {
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let sheets = sheet::sheets(snapshot);
    if sheets.iter().any(|s| {
        sheet::items(snapshot, s.id)
            .iter()
            .any(|(_, i)| i.kind == sheet::ItemKind::Figures)
    }) {
        return Vec::new();
    }
    let taken: BTreeSet<String> = sheets
        .iter()
        .filter_map(|s| sheet::Sheet::from_values(&s.values))
        .map(|s| s.number)
        .collect();
    let number = std::iter::once(PERMIT_SHEET.to_owned())
        .chain((1..100).map(|n| format!("{PERMIT_SHEET}.{n}")))
        .find(|n| !taken.contains(n))
        .unwrap_or_default();
    let drawn = figures::table(snapshot, 0.0, if turkish { "tr" } else { "en" });
    // The smallest paper that takes the table inside its frame.
    let (paper, top) = [("A3", 297.0), ("A2", 420.0), ("A1", 594.0)]
        .into_iter()
        .find(|(_, height)| drawn.height + 40.0 <= *height)
        .unwrap_or(("A0", 841.0));
    let at = [20.0, top - 20.0];
    let place = |more: serde_json::Value| Step::new("archbuilder.sheet.place_item", more);
    let on = reference("permit.sheet");
    let mut out = vec![
        Step::new(
            "archbuilder.sheet.create",
            json!({
                "number": number,
                "name": t("Project data and areas", "Proje bilgileri ve alanlar"),
                "paper": paper,
            }),
        )
        .bind("permit.sheet", "sheet"),
        place(json!({"sheet": on, "kind": "figures", "x": at[0], "y": at[1]})),
    ];
    let lists = schedule::all(snapshot);
    let listed = lists
        .iter()
        .find(|s| s.category == schedule::Category::Sheets);
    let list = if let Some(list) = listed {
        json!(list.id.to_string())
    } else {
        out.push(
            Step::new(
                "archbuilder.schedule.create",
                json!({
                    "name": t("Sheet list", "Pafta listesi"),
                    "category": "sheets",
                    "sort": ["number"],
                }),
            )
            .bind("permit.list", "schedule"),
        );
        reference("permit.list")
    };
    let beside = at[0] + drawn.width + 15.0;
    out.push(
        place(json!({
            "sheet": on, "kind": "schedule", "schedule": list, "x": beside, "y": at[1],
        }))
        .optional(),
    );
    out
}
