//! `archbuilder.run.draw_parts`: the shop drawings of ducts, pipes and trays. A sheet with the runs,
//! the marks of their parts and the parts list; sheets with the flat patterns of the ducts; and one
//! with the cut list of the pipes, trays and conduits. All of it is derived from the runs and
//! follows them.
//!
//! `archbuilder.run.draw_risers`: a sheet with the riser diagram of the pipes, ducts and panels.
//! `archbuilder.run.draw_isometric`: a sheet with the isometric of each system.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::Value;
use archbuilder_model::annotation::{
    Anchor, Annotation, Hold, Kind, Style, TagShape, blank_room, paper,
};
use archbuilder_model::fabrication::{self, Part, PartKind};
use archbuilder_model::run::Domain;
use archbuilder_model::schedule::Category as Listed;
use archbuilder_model::sheet_layout::{BLOCK_HEIGHT, BORDER};
use archbuilder_model::types::{self, ANNOTATION, PLAN_VIEW, RUN};
use archbuilder_model::view::PlanView;
use archbuilder_model::{defaults, phase, selection, sheet, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::model_view::free_name;
use crate::selection::{CreateSet, make};
use crate::set_drawings::{DrawSet, PAPER, TITLE, draw_with, list_sheet, parts_list, sheet_of};
use crate::sheet::{PlaceView, place_view};
use crate::structure::{create, ensure_valid, expect, language};

/// The identifier of the command that draws the parts of runs.
pub const RUN_DRAW_PARTS: &str = "archbuilder.run.draw_parts";

/// The identifier of the command that draws the riser diagram.
pub const RUN_DRAW_RISERS: &str = "archbuilder.run.draw_risers";

/// The identifier of the command that draws the isometrics of systems.
pub const RUN_DRAW_ISOMETRIC: &str = "archbuilder.run.draw_isometric";

/// The most isometrics made at once.
const MOST_ISOMETRICS: usize = 50;

/// The scales of the flat patterns, the largest that fits.
const SCALES: [f64; 6] = [5.0, 10.0, 20.0, 25.0, 50.0, 100.0];
/// The most sheets of flat patterns before a smaller scale is taken.
const FEW_SHEETS: usize = 4;

struct MessageId {
    message_id: &'static str,
}

/// Parameters of `archbuilder.run.draw_parts`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawParts {
    /// A selection set of runs; without it the selected runs become a new one, or every run when
    /// none is selected.
    #[serde(default)]
    pub set: Option<IdParam>,
}

/// Parameters of `archbuilder.run.draw_risers`: none.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawRisers {}

/// What `archbuilder.run.draw_risers` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RisersDrawn {
    /// The sheet.
    pub sheet: IdParam,
}

/// Parameters of `archbuilder.run.draw_isometric`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawIsometric {
    /// The systems; without them those of the selected runs, or every system with pipes when no
    /// run is selected.
    #[serde(default)]
    pub systems: Option<Vec<IdParam>>,
}

/// What `archbuilder.run.draw_isometric` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct IsometricsDrawn {
    /// The sheets, one for each system.
    pub sheets: Vec<IdParam>,
}

/// What `archbuilder.run.draw_parts` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PartsDrawn {
    /// The selection set of the runs.
    pub set: IdParam,
    /// The plan with the marks of the parts.
    pub plan: Option<IdParam>,
    /// The sheets: the runs, a long parts list, the flat patterns, the cut list.
    pub sheets: Vec<IdParam>,
    /// How many different parts there are.
    pub parts: usize,
    /// The marks of the duct elbows without a flat pattern: those of oval ducts.
    pub without_pattern: Vec<String>,
}

fn draw(ctx: &mut Context<'_>, p: DrawParts) -> Result<PartsDrawn> {
    let tongue = language(ctx);
    let set = match p.set {
        Some(set) => expect(ctx.snapshot(), set.0, types::SELECTION_SET)?.id,
        None => {
            let runs = runs_of(ctx);
            if runs.is_empty() {
                return Err(Error::new(codes::NO_RUNS));
            }
            let used = selection::all(ctx.snapshot());
            let name = free_name(&used, 1, |n| defaults::fabrication(&tongue, n));
            let made = CreateSet {
                name,
                objects: Some(runs.into_iter().map(IdParam).collect()),
            };
            make(ctx, made)?.set.0
        }
    };
    let parts = fabrication::parts(ctx.snapshot(), Some(set));
    if parts.is_empty() {
        return Err(Error::new(codes::NO_RUNS));
    }
    let object = expect(ctx.snapshot(), set, types::SELECTION_SET)?;
    let name = types::text(&object.values, 0)
        .unwrap_or_default()
        .to_owned();
    let request = DrawSet {
        set: Some(IdParam(set)),
        name: None,
    };
    let drawn = draw_with(ctx, request, Listed::RunParts)?;
    let plan = drawn.views.first().map(|v| v.0);
    if let Some(plan) = plan {
        annotate(ctx, plan, set, (0, 1.0))?;
    }
    let mut sheets = vec![drawn.sheet];
    sheets.extend(drawn.list_sheet);
    sheets.extend(patterns(ctx, set, &name, &parts)?.into_iter().map(IdParam));
    if !fabrication::bars(&parts).is_empty() {
        let schedule = parts_list(ctx, set, &name, Listed::CutList)?;
        sheets.push(IdParam(list_sheet(ctx, schedule, &name)?));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(sheets.iter().take(1).map(|s| s.0).collect());
    Ok(PartsDrawn {
        set: IdParam(set),
        plan: plan.map(IdParam),
        sheets,
        without_pattern: parts
            .iter()
            .filter(|p| {
                p.domain == Domain::Duct
                    && matches!(p.kind, PartKind::Elbow { radius, .. } if radius > 0.0)
                    && fabrication::blanks(p).is_empty()
            })
            .map(|p| p.mark.clone())
            .collect(),
        parts: parts.len(),
    })
}

/// The selected runs, or every run when none is selected; demolished ones are left out.
fn runs_of(ctx: &Context<'_>) -> Vec<ObjectId> {
    let snapshot = ctx.snapshot();
    let mut runs: Vec<ObjectId> = ctx
        .selection()
        .iter()
        .copied()
        .filter(|id| spatial::type_of(snapshot, *id).as_deref() == Some(RUN))
        .collect();
    if runs.is_empty() {
        runs = spatial::objects(snapshot, RUN)
            .iter()
            .map(|o| o.id)
            .collect();
    }
    runs.retain(|id| !phase::is_demolished(snapshot, *id));
    runs
}

/// The annotation in `view` that draws the parts of `set`: the page `page` of its flat patterns,
/// `width` meters wide.
fn annotate(
    ctx: &mut Context<'_>,
    view: ObjectId,
    set: ObjectId,
    (page, width): (u32, f64),
) -> Result<()> {
    let a = Annotation {
        kind: Kind::Fabrication,
        anchors: vec![Anchor::free([0.0, 0.0])],
        style: Style::Aligned,
        rotation: 0.0,
        offset: f64::from(page),
        text: Some(set.to_string()),
        wrap: Some(width),
        position: None,
        leader: false,
        shape: TagShape::Box,
        hold: Hold::Free,
        held: Vec::new(),
    };
    create(ctx, ANNOTATION, Some(view), a.values()).map(|_| ())
}

/// The sheets with the flat patterns of the ducts among `parts`.
fn patterns(
    ctx: &mut Context<'_>,
    set: ObjectId,
    name: &str,
    parts: &[Part],
) -> Result<Vec<ObjectId>> {
    let (paper_width, paper_height) =
        sheet::paper(PAPER).ok_or_else(|| Error::new(codes::SHEET_SIZE_INVALID))?;
    let room = paper_width - 2.0 * BORDER - TITLE;
    let largest = parts
        .iter()
        .flat_map(fabrication::blanks)
        .map(|b| b.size())
        .fold((0.0, 0.0), |(w, h), s| (f64::max(w, s.0), f64::max(h, s.1)));
    let laid = |scale: f64| {
        let (gap, label) = blank_room(paper::TEXT * scale / 1000.0);
        let width = room * scale / 1000.0;
        let fits = largest.0 + gap <= width && largest.1 + 2.0 * gap <= width * fabrication::PAGE;
        (
            width,
            fits,
            fabrication::pages(parts, width, (gap, label)).len(),
        )
    };
    let scale = SCALES
        .into_iter()
        .find(|s| {
            let (_, fits, pages) = laid(*s);
            fits && pages <= FEW_SHEETS
        })
        .unwrap_or(100.0);
    let (width, _, pages) = laid(scale);
    let tongue = language(ctx);
    let storey = spatial::lowest_storey(ctx.snapshot())
        .map(|s| s.id)
        .ok_or_else(|| Error::new(codes::NO_BUILDING))?;
    let mut sheets = Vec::new();
    for page in (0_u32..).take(pages) {
        let used = spatial::children(ctx.snapshot(), PLAN_VIEW, storey);
        let title = free_name(&used, 1, |n| {
            defaults::assembly_view(&tongue, name, "blanks", n)
        });
        let mut values = PlanView::new(&title).values();
        values.resize(values.len().max(types::plan_view::DRAFTING + 1), None);
        for (at, value) in [
            (types::plan_view::SCALE, Value::F64(scale)),
            (types::plan_view::DRAFTING, Value::Bool(true)),
        ] {
            if let Some(slot) = values.get_mut(at) {
                *slot = Some(value);
            }
        }
        let view = create(ctx, PLAN_VIEW, Some(storey), values)?;
        annotate(ctx, view, set, (page, width))?;
        let sheet = sheet_of(ctx, &tongue, name, PAPER)?;
        let at = PlaceView {
            sheet: IdParam(sheet),
            view: IdParam(view),
            x: Some(paper_width / 2.0),
            y: Some(f64::midpoint(BORDER + BLOCK_HEIGHT, paper_height - BORDER) + TITLE / 4.0),
            title: None,
            duplicate: false,
        };
        place_view(ctx, at)?;
        sheets.push(sheet);
    }
    Ok(sheets)
}

/// A sheet, as large as it takes, with the riser diagram.
fn draw_risers(ctx: &mut Context<'_>, _: DrawRisers) -> Result<RisersDrawn> {
    let diagram = archbuilder_model::riser::diagram(ctx.snapshot());
    if diagram.lines.is_empty() {
        return Err(Error::new(codes::NO_RISERS));
    }
    let [largest, .., smallest, _] = sheet::PAPERS;
    let edge = 2.0 * BORDER + 10.0;
    let paper = sheet::PAPERS
        .iter()
        .rev()
        .filter(|p| p.1 >= smallest.1)
        .find(|p| diagram.width + edge <= p.1 && diagram.height + edge + BLOCK_HEIGHT <= p.2)
        .unwrap_or(&largest);
    let tongue = language(ctx);
    let sheet = sheet_of(ctx, &tongue, defaults::risers(&tongue), paper.0)?;
    place_diagram(ctx, sheet, "risers", None)?;
    ensure_valid(ctx)?;
    Ok(RisersDrawn {
        sheet: IdParam(sheet),
    })
}

/// Places a diagram at the top left of `sheet`.
fn place_diagram(
    ctx: &mut Context<'_>,
    sheet: ObjectId,
    kind: &str,
    system: Option<ObjectId>,
) -> Result<()> {
    let item = crate::sheet::PlaceItem {
        sheet: IdParam(sheet),
        kind: kind.to_owned(),
        schedule: None,
        road: None,
        system: system.map(IdParam),
        viewport: None,
        x: Some(BORDER + 5.0),
        y: Some(f64::from(u16::MAX)),
        size: None,
    };
    // What lies above the frame is moved down to its top edge.
    crate::sheet::place_item(ctx, item).map(|_| ())
}

/// A sheet with the isometric of each system.
fn draw_isometric(ctx: &mut Context<'_>, p: DrawIsometric) -> Result<IsometricsDrawn> {
    let chosen: Vec<ObjectId> = ctx.selection().to_vec();
    let all = archbuilder_model::run::all(ctx.snapshot());
    let mut systems: Vec<(String, ObjectId)> = all
        .iter()
        .filter(|d| match &p.systems {
            Some(list) => (d.system.as_ref()).is_some_and(|s| list.iter().any(|i| i.0 == s.id)),
            None if chosen.is_empty() => d.run.domain == Domain::Pipe,
            None => chosen.contains(&d.id),
        })
        .filter_map(|d| d.system.as_ref().map(|s| (s.name.clone(), s.id)))
        .collect();
    systems.sort();
    systems.dedup();
    if systems.is_empty() {
        return Err(Error::new(codes::NO_RUNS));
    }
    let tongue = language(ctx);
    let mut sheets = Vec::new();
    for (name, system) in systems.into_iter().take(MOST_ISOMETRICS) {
        ctx.checkpoint()?;
        let sheet = sheet_of(ctx, &tongue, &defaults::isometric(&tongue, &name), PAPER)?;
        place_diagram(ctx, sheet, "isometric", Some(system))?;
        sheets.push(IdParam(sheet));
    }
    ensure_valid(ctx)?;
    Ok(IsometricsDrawn { sheets })
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        RUN_DRAW_PARTS,
        MessageId {
            message_id: "ab-cmd-run-draw-parts-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-run-draw-parts-description",
        }
        .message_id,
        draw,
    ))?;
    registry.register(CommandSpec::new(
        RUN_DRAW_RISERS,
        MessageId {
            message_id: "ab-cmd-run-draw-risers-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-run-draw-risers-description",
        }
        .message_id,
        draw_risers,
    ))?;
    registry.register(CommandSpec::new(
        RUN_DRAW_ISOMETRIC,
        MessageId {
            message_id: "ab-cmd-run-draw-isometric-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-run-draw-isometric-description",
        }
        .message_id,
        draw_isometric,
    ))
}
