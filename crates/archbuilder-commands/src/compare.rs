//! Holding designs against each other.
//!
//! - `archbuilder.design_option.compare`: the figures of every design option, also as CSV.
//! - `archbuilder.mass.explore`: the best volumes for the site among many that are tried.
//! - `archbuilder.mass.add_variants`: makes such volumes, several as options of one set.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{
    CommandSpec, Context, IdParam, Invocation, Invoker, Permission, Registry, Session, Surface,
    UndoBehavior,
};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot, Value};
use archbuilder_model::compare::{Figures, figures};
use archbuilder_model::mass::Mass;
use archbuilder_model::massing::{self, Rules, Site, Variant, Weights};
use archbuilder_model::targets::Targets;
use archbuilder_model::types::{MASS, STOREY, design_option as field, option_set};
use archbuilder_model::{design_option, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::loads::quoted;
use crate::options::{self, SHOW};
use crate::structure::{create, ensure_valid};

/// The identifier of the comparison of the design options.
pub const OPTIONS_COMPARE: &str = "archbuilder.design_option.compare";
/// The identifier of the search for volumes.
pub const MASS_EXPLORE: &str = "archbuilder.mass.explore";
/// The identifier of the command that makes the volumes found.
pub const MASS_ADD_VARIANTS: &str = "archbuilder.mass.add_variants";

/// The most volumes a search gives and a command makes.
pub const MAX_VARIANTS: usize = 24;

/// One design option with its figures.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The option; `None` for a model without options.
    pub option: Option<ObjectId>,
    /// The names of its set and of itself.
    pub names: (String, String),
    /// Whether the model shows it now.
    pub shown: bool,
    /// Whether it is the primary one of its set.
    pub primary: bool,
    /// The figures of the model with it.
    pub figures: Figures,
}

/// The figures of the model with each of its options in turn, the other sets as they are shown;
/// of the model alone when it has no options. `None` when `go_on` ends the work.
///
/// # Errors
/// The errors of showing an option on a copy of the document.
pub fn rows(snapshot: &Snapshot, go_on: &dyn Fn() -> bool) -> Result<Option<Vec<Row>>> {
    let name =
        |values: &[Option<Value>], at| types::text(values, at).unwrap_or_default().to_owned();
    let mut registry = Registry::new();
    options::register(&mut registry)?;
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let mut out = Vec::new();
    for set in design_option::sets(snapshot) {
        let shown = design_option::shown(snapshot, &set);
        for option in design_option::of_set(snapshot, set.id) {
            if !go_on() {
                return Ok(None);
            }
            let is_shown = shown == Some(option.id);
            let figures = if is_shown {
                figures(snapshot)
            } else {
                let copy = Document::open(
                    snapshot.clone(),
                    Arc::new(Evaluators::new()),
                    DocumentConfig {
                        workers: 0,
                        ..DocumentConfig::default()
                    },
                )?;
                let params = serde_json::json!({"option": option.id.to_string()});
                Invoker::new(&registry).invoke(&copy, &session, Invocation::new(SHOW, params))?;
                figures(&copy.snapshot())
            };
            out.push(Row {
                option: Some(option.id),
                names: (
                    name(&set.values, option_set::NAME),
                    name(&option.values, field::NAME),
                ),
                shown: is_shown,
                primary: design_option::is_primary(&option),
                figures,
            });
        }
    }
    if out.is_empty() {
        out.push(Row {
            option: None,
            names: Default::default(),
            shown: true,
            primary: true,
            figures: figures(snapshot),
        });
    }
    Ok(Some(out))
}

/// The table as CSV; empty where a figure is not known.
#[must_use]
pub fn csv(rows: &[Row]) -> String {
    let mut out = String::from(
        "set,option,storeys,footprint_m2,area_m2,rooms_m2,cost,cost_per_m2,energy_kwh_m2,\
         carbon_kg,yearly_carbon_kg\n",
    );
    let cell = |v: Option<f64>| v.map(|v| format!("{v:.2}")).unwrap_or_default();
    for r in rows {
        let f = &r.figures;
        let cells = [
            cell(Some(f.footprint)),
            cell(Some(f.area)),
            cell(Some(f.net)),
            cell(f.cost),
            cell(f.cost.filter(|_| f.area > 0.0).map(|c| c / f.area)),
            cell(f.energy),
            cell(f.carbon),
            cell(f.yearly),
        ];
        out.push_str(&format!(
            "{},{},{},{}\n",
            quoted(&r.names.0),
            quoted(&r.names.1),
            f.storeys,
            cells.join(",")
        ));
    }
    out
}

/// Parameters of `archbuilder.design_option.compare`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

/// One option of the comparison; areas in square meters.
#[derive(Debug, Serialize, JsonSchema)]
pub struct OptionFigures {
    /// The option; absent for a model without options.
    pub option: Option<IdParam>,
    /// The name of its set.
    pub set: String,
    /// Its name.
    pub name: String,
    /// Whether the model shows it now.
    pub shown: bool,
    /// The most storeys above the ground.
    pub storeys: usize,
    /// What the buildings stand on.
    pub footprint: f64,
    /// The area of all storeys.
    pub area: f64,
    /// The area of the rooms.
    pub rooms: f64,
    /// The sum of the bill.
    pub cost: Option<f64>,
    /// The energy of a year in kilowatt hours for each square meter.
    pub energy: Option<f64>,
    /// The carbon dioxide of the materials in kilograms.
    pub carbon: Option<f64>,
    /// The carbon dioxide of the energy of one year in kilograms.
    pub yearly_carbon: Option<f64>,
}

/// What `archbuilder.design_option.compare` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Comparison {
    /// The options, set by set.
    pub options: Vec<OptionFigures>,
    /// The table as CSV.
    pub csv: String,
}

fn compare(ctx: &mut Context<'_>, _: NoParams) -> Result<Comparison> {
    let rows = rows(ctx.snapshot(), &|| ctx.checkpoint().is_ok())?.unwrap_or_default();
    ctx.checkpoint()?;
    let csv = csv(&rows);
    Ok(Comparison {
        options: rows
            .into_iter()
            .map(|r| OptionFigures {
                option: r.option.map(IdParam),
                set: r.names.0,
                name: r.names.1,
                shown: r.shown,
                storeys: r.figures.storeys,
                footprint: r.figures.footprint,
                area: r.figures.area,
                rooms: r.figures.net,
                cost: r.figures.cost,
                energy: r.figures.energy,
                carbon: r.figures.carbon,
                yearly_carbon: r.figures.yearly,
            })
            .collect(),
        csv,
    })
}

/// Parameters of `archbuilder.mass.explore`; what is not given comes from the project targets.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Explore {
    /// The outline to stay inside, `[x, y]` in meters; else the largest closed property line with
    /// its setbacks.
    #[schemars(length(max = 1000))]
    pub outline: Option<Vec<[f64; 2]>>,
    /// The most storeys.
    pub storeys: Option<u32>,
    /// The height of a storey in meters; that of the building when absent.
    pub storey_height: Option<f64>,
    /// The largest footprint in square meters.
    pub footprint: Option<f64>,
    /// The largest floor area in square meters.
    pub floor_area: Option<f64>,
    /// The depth of a wing in meters; several are tried when absent.
    pub depth: Option<f64>,
    /// How much the floor area counts, 0 to 10.
    pub area_weight: Option<f64>,
    /// How much daylight counts, 0 to 10.
    pub daylight_weight: Option<f64>,
    /// How much a compact body counts, 0 to 10.
    pub compact_weight: Option<f64>,
    /// How much the winter sun counts, 0 to 10.
    pub sun_weight: Option<f64>,
    /// The most volumes to give, up to 24; 8 when absent.
    pub count: Option<usize>,
}

/// A volume to make.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VariantParams {
    /// Its name.
    #[schemars(length(max = 100))]
    pub name: String,
    /// The outline `[x, y]` in meters.
    #[schemars(length(min = 3, max = 1000))]
    pub points: Vec<[f64; 2]>,
    /// The closed court inside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 1000))]
    pub court: Option<Vec<[f64; 2]>>,
    /// The number of storeys.
    pub storeys: u32,
    /// The height in meters.
    pub height: f64,
}

/// A volume that was found.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Found {
    /// What `archbuilder.mass.add_variants` makes it from.
    pub variant: VariantParams,
    /// The footprint in square meters.
    pub footprint: f64,
    /// The floor area in square meters.
    pub area: f64,
    /// The part of the floors near a facade, 0 to 1.
    pub daylight: f64,
    /// Facade, roof and lowest floor for each square meter of floor.
    pub envelope: f64,
    /// The mean hours of sun on the facades on the shortest day.
    pub sun: f64,
    /// The value by the weights, 0 to 1.
    pub score: f64,
}

/// What `archbuilder.mass.explore` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Explored {
    /// How many volumes were tried.
    pub tried: usize,
    /// The best of them, the best first.
    pub variants: Vec<Found>,
}

impl VariantParams {
    /// The parameters that make `v`, called `name`.
    #[must_use]
    pub fn of(v: &Variant, name: String) -> Self {
        Self {
            name,
            points: v.outline.clone(),
            court: v.court.clone(),
            storeys: v.storeys,
            height: v.height,
        }
    }
}

/// The elevation of the lowest storey above the ground of the first building.
#[must_use]
pub fn ground(snapshot: &Snapshot) -> Option<(ObjectId, f64)> {
    let building = spatial::buildings(snapshot).first()?.id;
    let storeys = spatial::storeys(snapshot, building);
    storeys
        .iter()
        .map(|s| (s.storey.id, s.elevation()))
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
}

/// The height of the storey at the ground, 3 m where nothing stands on it.
#[must_use]
pub fn storey_height(snapshot: &Snapshot) -> f64 {
    let above = spatial::buildings(snapshot).first().and_then(|b| {
        let (_, base) = ground(snapshot)?;
        spatial::storeys(snapshot, b.id)
            .iter()
            .map(|s| s.elevation() - base)
            .filter(|h| *h > 0.01)
            .min_by(f64::total_cmp)
    });
    above.filter(|h| (2.0..=10.0).contains(h)).unwrap_or(3.0)
}

fn explore(ctx: &mut Context<'_>, p: Explore) -> Result<Explored> {
    let snapshot = ctx.snapshot().clone();
    let base = ground(&snapshot).map_or(0.0, |g| g.1);
    let site = match p.outline {
        Some(outline) => {
            let sound = outline.len() >= 3
                && outline.len() <= 1000
                && outline.iter().flatten().all(|v| v.is_finite());
            if !sound {
                return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "outline"));
            }
            let plot = archbuilder_model::floor::signed_area(&outline).abs();
            Site::around(&snapshot, outline, plot, base)
        }
        None => Site::of(&snapshot, base)
            .ok_or_else(|| Error::new(codes::VALUE_INVALID).with_arg("field", "outline"))?,
    };
    let of = Rules::of(&Targets::of(&snapshot), site.plot);
    let rules = Rules {
        storeys: p.storeys.unwrap_or(of.storeys),
        storey_height: p.storey_height.unwrap_or_else(|| storey_height(&snapshot)),
        footprint: p.footprint.unwrap_or(of.footprint),
        floor: p.floor_area.unwrap_or(of.floor),
        depth: p.depth,
    };
    let usual = Weights::default();
    let weights = Weights {
        area: p.area_weight.unwrap_or(usual.area),
        daylight: p.daylight_weight.unwrap_or(usual.daylight),
        compact: p.compact_weight.unwrap_or(usual.compact),
        sun: p.sun_weight.unwrap_or(usual.sun),
    };
    let all = [weights.area, weights.daylight, weights.compact, weights.sun];
    if !rules.valid() || !all.iter().all(|w| (0.0..=10.0).contains(w)) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let count = p.count.unwrap_or(8).clamp(1, MAX_VARIANTS);
    let go_on = || ctx.checkpoint().is_ok();
    let place = massing::place(&snapshot);
    let found = massing::explore(&site, &rules, &weights, place, count, &go_on);
    ctx.checkpoint()?;
    let (variants, tried) = found.unwrap_or_default();
    Ok(Explored {
        tried,
        variants: variants
            .iter()
            .enumerate()
            .map(|(k, v)| Found {
                variant: VariantParams::of(v, format!("{} {}", v.form.name(), k + 1)),
                footprint: v.footprint,
                area: v.area,
                daylight: v.daylight,
                envelope: v.envelope,
                sun: v.sun,
                score: v.score,
            })
            .collect(),
    })
}

/// Parameters of `archbuilder.mass.add_variants`.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddVariants {
    /// The volumes; several become the options of a new set, one stands in the model as it is.
    #[schemars(length(min = 1, max = 24))]
    pub variants: Vec<VariantParams>,
    /// The storey they stand on; else the one at the ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storey: Option<IdParam>,
    /// The name of the new set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 100))]
    pub set_name: Option<String>,
}

/// What `archbuilder.mass.add_variants` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct VariantsAdded {
    /// The new set of options.
    pub set: Option<IdParam>,
    /// Its options, one for each volume.
    pub options: Vec<IdParam>,
    /// The new masses, the voids of the courts among them.
    pub masses: Vec<IdParam>,
    /// The storeys that were added so that every floor has one.
    pub storeys: usize,
}

fn add_variants(ctx: &mut Context<'_>, p: AddVariants) -> Result<VariantsAdded> {
    let bad = |field: &str| Error::new(codes::VALUE_INVALID).with_arg("field", field);
    if p.variants.is_empty() || p.variants.len() > MAX_VARIANTS {
        return Err(bad("variants"));
    }
    let ground = match p.storey {
        Some(id) => id.0,
        None => ground(ctx.snapshot()).ok_or_else(|| bad("storey"))?.0,
    };
    let storey = spatial::get(ctx.snapshot(), ground)
        .filter(|_| spatial::type_of(ctx.snapshot(), ground).as_deref() == Some(STOREY))
        .ok_or_else(|| bad("storey"))?;
    let building = storey.header.owner.ok_or_else(|| bad("storey"))?;
    let base = spatial::storey_elevation(ctx.snapshot(), &storey);
    let mut out = VariantsAdded {
        set: None,
        options: Vec::new(),
        masses: Vec::new(),
        storeys: 0,
    };
    // Checked before the first is made: a storey is added for every floor.
    let sound = |v: &VariantParams| {
        let range = types::COORDINATE_RANGE.1;
        (1..=100).contains(&v.storeys)
            && (2.0..=10.0).contains(&(v.height / f64::from(v.storeys)))
            && [Some(&v.points), v.court.as_ref()]
                .into_iter()
                .flatten()
                .all(|r| r.len() >= 3 && r.iter().flatten().all(|c| c.abs() <= range))
    };
    if !p.variants.iter().all(sound) {
        return Err(bad("variants"));
    }
    // Every floor of the highest one gets a storey: new ones go on top of those that are there.
    for v in &p.variants {
        let step = v.height / f64::from(v.storeys);
        let top = |ctx: &mut Context<'_>| -> Result<f64> {
            let storeys = spatial::storeys(ctx.txn()?.snapshot(), building);
            Ok(storeys.iter().map(|s| s.elevation()).fold(base, f64::max))
        };
        let mut at = top(ctx)? + step;
        while at < base + v.height - step / 2.0 {
            crate::scan_build::storey_at(ctx, building, at, &mut out.storeys)?;
            at += step;
        }
    }
    let several = p.variants.len() > 1;
    if several {
        out.set = options::create_set(ctx, options::CreateSet { name: p.set_name })?.set;
    }
    for (k, v) in p.variants.into_iter().enumerate() {
        ctx.checkpoint()?;
        let option = match out.set {
            None => None,
            Some(set) if k > 0 => {
                let name = Some(v.name.clone());
                options::create_option(
                    ctx,
                    options::CreateOption {
                        set,
                        name,
                        copy_of: None,
                    },
                )?
                .option
            }
            Some(set) => {
                let first = design_option::of_set(ctx.txn()?.snapshot(), set.0);
                let first = first.first().map(|o| IdParam(o.id));
                if let Some(target) = first {
                    options::rename(
                        ctx,
                        options::Rename {
                            target,
                            name: v.name.clone(),
                        },
                    )?;
                }
                first
            }
        };
        out.options.extend(option);
        let void = v.court.map(|court| Mass {
            void: true,
            ..Mass::straight(format!("{} court", v.name), court, v.height, 0.0)
        });
        let body = Mass::straight(v.name, v.points, v.height, 0.0);
        for record in [Some(body), void].into_iter().flatten() {
            let id = create(ctx, MASS, Some(ground), record.values())?;
            if let Some(option) = option {
                let option = Some(Value::Reference(option.0));
                options::write(ctx, id, design_option::FIELD, option)?;
            }
            out.masses.push(IdParam(id));
        }
    }
    ensure_valid(ctx)?;
    Ok(out)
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
    registry.register(
        CommandSpec::new(
            OPTIONS_COMPARE,
            Msg {
                message_id: "ab-cmd-option-compare-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-option-compare-description",
            }
            .message_id,
            compare,
        )
        .with_permissions([Permission::Read])
        .with_undo(UndoBehavior::NotUndoable),
    )?;
    registry.register(
        CommandSpec::new(
            MASS_EXPLORE,
            Msg {
                message_id: "ab-cmd-mass-explore-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-mass-explore-description",
            }
            .message_id,
            explore,
        )
        .with_permissions([Permission::Read])
        .with_undo(UndoBehavior::NotUndoable),
    )?;
    registry.register(CommandSpec::new(
        MASS_ADD_VARIANTS,
        Msg {
            message_id: "ab-cmd-mass-add-variants-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-mass-add-variants-description",
        }
        .message_id,
        add_variants,
    ))?;
    Ok(())
}
