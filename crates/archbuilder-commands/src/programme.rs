//! The construction programme ([`archbuilder_model::programme`]): `archbuilder.programme.set`
//! keeps it, `archbuilder.programme.draft` makes a first one from the model,
//! `archbuilder.programme.report` tells its days, `archbuilder.programme.draw` puts its bar chart
//! on a sheet and `archbuilder.programme.export` writes them to
//! a file.

use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::programme::{
    self, BUILT, CHART_WIDTH, MAX_BYTES, Programme, Task, holidays_of, text_of,
};
use archbuilder_model::sheet_layout::{BLOCK_HEIGHT, BORDER};
use archbuilder_model::{defaults, sheet, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::run::project;
use crate::set_drawings::sheet_of;
use crate::structure::{ensure_valid, language};

/// The identifier of the command that keeps the programme.
pub const PROGRAMME_SET: &str = "archbuilder.programme.set";
/// The identifier of the command that makes a first programme.
pub const PROGRAMME_DRAFT: &str = "archbuilder.programme.draft";
/// The identifier of the query of the programme's days.
pub const PROGRAMME_REPORT: &str = "archbuilder.programme.report";
/// The identifier of the command that writes the programme to a file.
pub const PROGRAMME_EXPORT: &str = "archbuilder.programme.export";

/// The identifier of the command that draws the bar chart on a sheet.
pub const PROGRAMME_DRAW: &str = "archbuilder.programme.draw";

/// A task.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskParam {
    /// Its number, which others name it by.
    pub id: u32,
    /// What is done.
    pub name: String,
    /// The working days it takes; 0 for a milestone.
    pub days: u32,
    /// The numbers of the tasks that are done before it starts.
    #[serde(default)]
    pub after: Vec<u32>,
    /// The day it does not start before, such as `2027-03-01`.
    #[serde(default)]
    pub not_before: String,
    /// The kinds of elements it builds, such as `wall` or `floor`.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// The storey of those elements; without one, those of every storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// Elements it builds whatever their kind and storey.
    #[serde(default)]
    pub elements: Vec<IdParam>,
    /// Whether it takes `elements` away instead of building them.
    #[serde(default)]
    pub removes: bool,
}

/// Parameters of `archbuilder.programme.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetProgramme {
    /// The first day, such as `2027-03-01`.
    pub start: String,
    /// Whether work is done on each day of the week from Monday on; every day but Sunday when
    /// absent.
    #[serde(default)]
    pub week: Option<[bool; 7]>,
    /// The holidays, each a day such as `2027-04-23` or a stretch such as `2027-05-15..2027-05-19`;
    /// those the programme has when absent.
    #[serde(default)]
    pub holidays: Option<Vec<String>>,
    /// The tasks; without any the project has no programme.
    pub tasks: Vec<TaskParam>,
}

/// Parameters of `archbuilder.programme.draft`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftProgramme {
    /// The first day, such as `2027-03-01`.
    pub start: String,
    /// Whether it takes the place of a programme the project has.
    #[serde(default)]
    pub replace: bool,
}

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoParams {}

/// Parameters of `archbuilder.programme.export`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportProgramme {
    /// The file (CSV).
    pub path: String,
}

/// A task with its days.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TaskReport {
    /// Its number.
    pub id: u32,
    /// What is done.
    pub name: String,
    /// The first day.
    pub start: String,
    /// The last day.
    pub finish: String,
    /// The working days it takes.
    pub days: u32,
    /// Whether the end of the work moves when it is late.
    pub critical: bool,
    /// The number of elements it builds.
    pub elements: usize,
    /// The numbers of the tasks it waits for.
    pub after: Vec<u32>,
}

/// The programme with its days.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProgrammeReport {
    /// The tasks.
    pub tasks: Vec<TaskReport>,
    /// The last day of the work.
    pub finish: Option<String>,
    /// The number of elements that no task builds.
    pub without_task: usize,
}

pub(crate) fn keep(ctx: &mut Context<'_>, programme: &Programme) -> Result<ProgrammeReport> {
    let text = serde_json::to_string(programme)
        .ok()
        .filter(|t| t.len() as u64 <= MAX_BYTES)
        .ok_or_else(|| Error::new(PARAMS_INVALID))?;
    if !programme.sound() {
        return Err(Error::new(codes::PROGRAMME_UNSOUND));
    }
    let id = project(ctx.snapshot())?;
    let value = (!programme.tasks.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("programme"), value)?;
    ensure_valid(ctx)?;
    Ok(report_of(&ctx.txn()?.snapshot().clone()))
}

fn report_of(snapshot: &Snapshot) -> ProgrammeReport {
    let programme = programme::of(snapshot);
    let spans = programme.spans();
    let builds = programme.builds(snapshot);
    let mut counts = vec![0; programme.tasks.len()];
    for k in builds.values() {
        counts[*k] += 1;
    }
    let all: usize = BUILT
        .iter()
        .map(|k| spatial::objects(snapshot, k).len())
        .sum();
    ProgrammeReport {
        finish: spans
            .iter()
            .map(|s| s.end)
            .max()
            .map(|end| text_of(end - 1)),
        without_task: all.saturating_sub(builds.len()),
        tasks: programme
            .tasks
            .into_iter()
            .zip(spans)
            .zip(counts)
            .map(|((task, span), elements)| TaskReport {
                id: task.id,
                name: task.name,
                start: text_of(span.start),
                finish: text_of((span.end - 1).max(span.start)),
                days: task.days,
                critical: span.critical,
                elements,
                after: task.after,
            })
            .collect(),
    }
}

fn set(ctx: &mut Context<'_>, p: SetProgramme) -> Result<ProgrammeReport> {
    let snapshot = ctx.snapshot();
    let kind = |k: String| {
        BUILT
            .iter()
            .find(|b| **b == k || b.strip_prefix("archbuilder.") == Some(&k))
            .map(|b| (*b).to_owned())
            .ok_or_else(|| Error::new(PARAMS_INVALID))
    };
    let mut tasks = Vec::with_capacity(p.tasks.len().min(programme::MAX_TASKS));
    for t in p.tasks {
        tasks.push(Task {
            id: t.id,
            name: t.name.trim().to_owned(),
            days: t.days,
            after: t.after,
            not_before: t.not_before.trim().to_owned(),
            kinds: t.kinds.into_iter().map(kind).collect::<Result<_>>()?,
            // What is gone from the model is gone from its task.
            storey: t
                .storey
                .map(|s| s.0)
                .filter(|s| spatial::type_of(snapshot, *s).as_deref() == Some(types::STOREY)),
            elements: t
                .elements
                .iter()
                .map(|e| e.0)
                .filter(|e: &ObjectId| spatial::get(snapshot, *e).is_some())
                .collect(),
            removes: t.removes,
        });
    }
    let holidays = match p.holidays {
        Some(all) => {
            holidays_of(&all.join(",")).ok_or_else(|| Error::new(codes::PROGRAMME_UNSOUND))?
        }
        None => programme::of(ctx.snapshot()).holidays,
    };
    let programme = Programme {
        holidays,
        start: p.start.trim().to_owned(),
        week: p.week.unwrap_or(Programme::default().week),
        tasks,
    };
    keep(ctx, &programme)
}

fn draft(ctx: &mut Context<'_>, p: DraftProgramme) -> Result<ProgrammeReport> {
    if !p.replace && !programme::of(ctx.snapshot()).tasks.is_empty() {
        return Err(Error::new(codes::PROGRAMME_THERE));
    }
    let turkish = language(ctx).starts_with("tr");
    let mut made = programme::draft(ctx.snapshot(), p.start.trim(), turkish);
    if made.tasks.is_empty() {
        return Err(Error::new(codes::PROGRAMME_EMPTY));
    }
    made.holidays = programme::of(ctx.snapshot()).holidays;
    keep(ctx, &made)
}

/// What `archbuilder.programme.draw` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProgrammeDrawn {
    /// The new sheet.
    pub sheet: IdParam,
}

/// A sheet with the bar chart, wide enough for the paper that takes all tasks.
fn draw(ctx: &mut Context<'_>, _: NoParams) -> Result<ProgrammeDrawn> {
    let height = programme::chart(ctx.snapshot(), 0.0).height;
    if height <= 0.0 {
        return Err(Error::new(codes::PROGRAMME_EMPTY));
    }
    let [largest, ..] = sheet::PAPERS;
    let edge = 2.0 * BORDER + 10.0;
    let paper = sheet::PAPERS
        .iter()
        .rev()
        .filter(|p| p.1 >= CHART_WIDTH + edge)
        .find(|p| height + edge + BLOCK_HEIGHT <= p.2)
        .unwrap_or(&largest);
    let tongue = language(ctx);
    let sheet = sheet_of(ctx, &tongue, defaults::programme(&tongue), paper.0)?;
    let item = crate::sheet::PlaceItem {
        sheet: IdParam(sheet),
        kind: "programme".to_owned(),
        schedule: None,
        road: None,
        system: None,
        viewport: None,
        x: Some(BORDER + 5.0),
        y: Some(f64::from(u16::MAX)),
        size: Some(paper.1 - edge),
    };
    crate::sheet::place_item(ctx, item)?;
    ensure_valid(ctx)?;
    Ok(ProgrammeDrawn {
        sheet: IdParam(sheet),
    })
}

/// A cell of the file: a text that would be read as a formula is kept a text.
#[must_use]
pub fn cell(text: &str) -> String {
    let safe = if text.starts_with(['=', '+', '-', '@']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

fn export(ctx: &mut Context<'_>, p: ExportProgramme) -> Result<ProgrammeReport> {
    let report = report_of(ctx.snapshot());
    if report.tasks.is_empty() {
        return Err(Error::new(codes::PROGRAMME_EMPTY));
    }
    let turkish = language(ctx).starts_with("tr");
    let head = if turkish {
        "No;İş;Başlangıç;Bitiş;İş günü;Öncekiler;Kritik;Öğe"
    } else {
        "No;Task;Start;Finish;Working days;After;Critical;Elements"
    };
    let mut text = format!("\u{feff}{head}\r\n");
    for t in &report.tasks {
        let after: Vec<String> = t.after.iter().map(ToString::to_string).collect();
        let critical = match (t.critical, turkish) {
            (false, _) => "",
            (true, true) => "Evet",
            (true, false) => "Yes",
        };
        text.push_str(&format!(
            "{};{};{};{};{};{};{critical};{}\r\n",
            t.id,
            cell(&t.name),
            t.start,
            t.finish,
            t.days,
            cell(&after.join(", ")),
            t.elements,
        ));
    }
    crate::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
    Ok(report)
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-programme-set-label",
    };
    let description = Msg {
        message_id: "ab-cmd-programme-set-description",
    };
    registry.register(CommandSpec::new(
        PROGRAMME_SET,
        label.message_id,
        description.message_id,
        set,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-programme-draft-label",
    };
    let description = Msg {
        message_id: "ab-cmd-programme-draft-description",
    };
    registry.register(CommandSpec::new(
        PROGRAMME_DRAFT,
        label.message_id,
        description.message_id,
        draft,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-programme-report-label",
    };
    let description = Msg {
        message_id: "ab-cmd-programme-report-description",
    };
    registry.register(
        CommandSpec::new(
            PROGRAMME_REPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, _: NoParams| Ok(report_of(ctx.snapshot())),
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )?;
    let label = Msg {
        message_id: "ab-cmd-programme-draw-label",
    };
    let description = Msg {
        message_id: "ab-cmd-programme-draw-description",
    };
    registry.register(CommandSpec::new(
        PROGRAMME_DRAW,
        label.message_id,
        description.message_id,
        draw,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-programme-export-label",
    };
    let description = Msg {
        message_id: "ab-cmd-programme-export-description",
    };
    registry.register(
        CommandSpec::new(
            PROGRAMME_EXPORT,
            label.message_id,
            description.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
