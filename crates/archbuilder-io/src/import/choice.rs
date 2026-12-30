//! What of an IFC file is taken and what it becomes: the storeys to take and a rule for a class,
//! and the query that tells what a file holds, so that they can be chosen.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, Result};
use arc_command::Context;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::map::{Kind, class_name, kind_of};
use super::read::Source;
use crate::error::codes;

/// What the products of a class become.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Becomes {
    /// Nothing: they are left out.
    Nothing,
    /// What the file says, kept as a shape with its data.
    AsIs,
    /// Walls, where the shape is one.
    Wall,
    /// Floors, where the shape is one.
    Floor,
    /// Ceilings, where the shape is one.
    Ceiling,
}

/// A rule: what the products of a class become.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// The class in any case, such as `IfcSlab`.
    #[schemars(length(min = 4, max = 100))]
    pub class: String,
    /// Only those of this predefined type, such as `LANDING`; all others of the class without it.
    /// A rule with one goes before a rule without one.
    #[serde(default)]
    pub predefined_type: Option<String>,
    /// What they become.
    pub becomes: Becomes,
}

/// The choices of an import.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    /// The `GlobalId`s of the storeys to take; all without it.
    pub storeys: Option<BTreeSet<String>>,
    rules: BTreeMap<(String, Option<String>), Becomes>,
}

impl Choice {
    /// The choices of the parameters of a command.
    #[must_use]
    pub fn new(storeys: Option<Vec<String>>, rules: &[Rule]) -> Self {
        let upper = |t: &str| t.trim().to_ascii_uppercase();
        Self {
            storeys: storeys.map(|s| s.into_iter().collect()),
            rules: rules
                .iter()
                .map(|r| {
                    let kind = r.predefined_type.as_deref().map(upper);
                    ((upper(&r.class), kind), r.becomes)
                })
                .collect(),
        }
    }

    /// Whether everything is taken as it usually is.
    #[must_use]
    pub fn is_usual(&self) -> bool {
        self.storeys.is_none() && self.rules.is_empty()
    }

    /// The rule for a product.
    pub(super) fn of(&self, class: &str, predefined: Option<&str>) -> Option<Becomes> {
        let class = class.to_ascii_uppercase();
        let own = predefined.map(str::to_ascii_uppercase);
        let general = (class.clone(), None);
        own.and_then(|p| self.rules.get(&(class, Some(p))))
            .or_else(|| self.rules.get(&general))
            .copied()
    }

    /// Whether the storey with this `GlobalId` is taken.
    pub(super) fn takes(&self, storey: &str) -> bool {
        self.storeys.as_ref().is_none_or(|s| s.contains(storey))
    }
}

/// Parameters of `archbuilder.file.ifc_contents`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContentsParams {
    /// The IFC file, inside the session's read roots.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
}

/// A storey of a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FileStorey {
    /// Its `GlobalId`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its height in meters.
    pub elevation: f64,
}

/// The products of a class and a predefined type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileClass {
    /// The class.
    pub class: String,
    /// The predefined type.
    pub predefined_type: Option<String>,
    /// How many there are.
    pub count: u64,
    /// Whether they can become walls, floors or ceilings: they are elements.
    pub element: bool,
}

/// What `archbuilder.file.ifc_contents` returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Contents {
    /// The path that was read.
    pub path: String,
    /// The schema of the file.
    pub schema: String,
    /// Its storeys, the lowest first.
    pub storeys: Vec<FileStorey>,
    /// Its products by class.
    pub classes: Vec<FileClass>,
}

fn contents(src: &Source, path: String) -> Contents {
    let objects = &src.views.import.objects;
    let mut storeys: Vec<FileStorey> = objects
        .iter()
        .filter(|o| o.type_name == "IFCBUILDINGSTOREY")
        .filter_map(|o| {
            let at = o.placement.as_ref().map(|p| p.world[11]);
            Some(FileStorey {
                id: o.global_id.clone()?,
                name: o.name.clone().unwrap_or_default(),
                elevation: o.elevation.or(at).unwrap_or(0.0),
            })
        })
        .collect();
    storeys.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
    let mut classes: BTreeMap<(String, Option<String>), (u64, bool)> = BTreeMap::new();
    for o in objects
        .iter()
        .filter(|o| o.kind == arc_io_ifc::ObjectKind::Product)
    {
        let kind = kind_of(&o.type_name);
        if matches!(kind, Kind::Structure | Kind::Opening) {
            continue;
        }
        let key = (
            class_name(src, &o.type_name),
            o.effective_predefined_type.clone(),
        );
        let element = !matches!(kind, Kind::Space | Kind::Grid);
        classes.entry(key).or_insert((0, element)).0 += 1;
    }
    Contents {
        path,
        schema: src.file.schema.identifier().to_owned(),
        storeys,
        classes: classes
            .into_iter()
            .map(|((class, predefined_type), (count, element))| FileClass {
                class,
                predefined_type,
                count,
                element,
            })
            .collect(),
    }
}

pub(super) fn contents_command(ctx: &mut Context<'_>, p: ContentsParams) -> Result<Contents> {
    let (_, bytes) = super::file_of(ctx, &p.path)?;
    let cancel = arc_base::Cancel::new();
    let source = super::read::open(&bytes, ctx.limits(), &cancel)
        .map_err(|e| Error::new(codes::IMPORT_UNREADABLE).with_source(e))?;
    Ok(contents(&source, p.path))
}
