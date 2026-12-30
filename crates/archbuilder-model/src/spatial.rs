//! Reading the spatial structure from a snapshot: the project, the children of an object and
//! the storeys of a building with their levels.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::made::{Listed, Made, once};
use crate::types::{self, BUILDING, GROUP, LEVEL, OPTION, PROJECT, SITE, STOREY, WALL};
use crate::units::LengthUnit;

/// A storey with its level, when the reference resolves.
#[derive(Debug, Clone)]
pub struct StoreyLevel {
    /// The storey.
    pub storey: Arc<Object>,
    /// The storey's level.
    pub level: Option<Arc<Object>>,
}

impl StoreyLevel {
    /// The elevation of the storey's level in meters; zero without a level.
    #[must_use]
    pub fn elevation(&self) -> f64 {
        self.level
            .as_ref()
            .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
            .unwrap_or(0.0)
    }
}

/// The type key of the object `id`, when it is live.
#[must_use]
pub fn type_of(snapshot: &Snapshot, id: ObjectId) -> Option<String> {
    let handle = snapshot.resolve(id).ok()?;
    Some(snapshot.type_key(handle)?.as_str().to_owned())
}

/// The live object `id`.
#[must_use]
pub fn get(snapshot: &Snapshot, id: ObjectId) -> Option<Arc<Object>> {
    let handle = snapshot.resolve(id).ok()?;
    snapshot.get(handle).ok().cloned()
}

/// The objects of type `key`, in identifier order, the members of model group definitions
/// excepted: those are read with [`objects_raw`] by the group code only.
#[must_use]
pub fn objects(snapshot: &Snapshot, key: &str) -> Vec<Arc<Object>> {
    shown(snapshot, &listed(snapshot, key)).to_vec()
}

/// Those of `listed` that are in no group definition and in no option the model does not show.
fn shown<'a>(snapshot: &Snapshot, listed: &'a Listed) -> &'a [Arc<Object>] {
    let shown = listed.shown.get_or_init(|| {
        any(snapshot, OPTION).then(|| {
            let visible = crate::design_option::visible(snapshot);
            let mut shown = outside(snapshot, listed).to_vec();
            shown.retain(|o| !crate::design_option::hidden(snapshot, o, &visible));
            shown
        })
    });
    match shown {
        Some(shown) => shown,
        None => outside(snapshot, listed),
    }
}

/// The objects of type `key`, listed once for a snapshot: the checks of one commit ask for the
/// same types many times.
fn listed(snapshot: &Snapshot, key: &str) -> Arc<Listed> {
    let made = Made::of(snapshot);
    once(&made.lists, key.to_owned(), || {
        Arc::new(Listed {
            all: collect(snapshot, key),
            ..Listed::default()
        })
    })
}

fn any(snapshot: &Snapshot, key: &str) -> bool {
    snapshot
        .iter_type(key)
        .is_ok_and(|mut found| found.next().is_some())
}

/// Those of `listed` that are not members of a group definition.
fn outside<'a>(snapshot: &Snapshot, listed: &'a Listed) -> &'a [Arc<Object>] {
    let outside = listed.outside.get_or_init(|| {
        any(snapshot, GROUP).then(|| {
            let mut outside = listed.all.clone();
            outside.retain(|o| !in_definition(snapshot, o));
            outside
        })
    });
    outside.as_ref().unwrap_or(&listed.all)
}

/// The objects of type `key` in identifier order, including the members of group definitions.
#[must_use]
pub fn objects_raw(snapshot: &Snapshot, key: &str) -> Vec<Arc<Object>> {
    listed(snapshot, key).all.clone()
}

fn collect(snapshot: &Snapshot, key: &str) -> Vec<Arc<Object>> {
    let mut found: Vec<Arc<Object>> = snapshot
        .iter_type(key)
        .map(|it| it.map(|(_, o)| Arc::clone(o)).collect())
        .unwrap_or_default();
    found.sort_by_key(|o| o.id);
    found
}

/// Whether `object` is a member of a group definition: owned by one, or by an object that is
/// (a door in a wall of a definition). A definition's members are not part of the building.
fn in_definition(snapshot: &Snapshot, object: &Object) -> bool {
    let mut owner = object.header.owner;
    for _ in 0..4 {
        let Some(id) = owner else {
            return false;
        };
        if type_of(snapshot, id).as_deref() == Some(GROUP) {
            return true;
        }
        owner = get(snapshot, id).and_then(|o| o.header.owner);
    }
    false
}

/// The objects of type `key` contained in `owner`, in identifier order.
#[must_use]
pub fn children(snapshot: &Snapshot, key: &str, owner: ObjectId) -> Vec<Arc<Object>> {
    let listed = listed(snapshot, key);
    let outside = shown(snapshot, &listed);
    let owned = listed.owned.get_or_init(|| {
        let mut owned: HashMap<ObjectId, Vec<usize>> = HashMap::new();
        for (at, object) in outside.iter().enumerate() {
            if let Some(owner) = object.header.owner {
                owned.entry(owner).or_default().push(at);
            }
        }
        owned
    });
    let places = owned.get(&owner).into_iter().flatten();
    places
        .filter_map(|at| outside.get(*at).map(Arc::clone))
        .collect()
}

/// The project: the first by identifier when a damaged document holds several.
#[must_use]
pub fn project(snapshot: &Snapshot) -> Option<Arc<Object>> {
    objects(snapshot, PROJECT).into_iter().next()
}

/// The language the project is drawn in, `en` or `tr`, as its storeys are named; `None` when their
/// names tell neither.
#[must_use]
pub fn language(snapshot: &Snapshot) -> Option<&'static str> {
    let (mut english, mut turkish) = (0, 0);
    for storey in objects(snapshot, STOREY) {
        let name = types::text(&storey.values, 0).unwrap_or_default();
        for word in name.to_lowercase().split(|c: char| !c.is_alphabetic()) {
            match word {
                "floor" | "ground" | "storey" | "level" | "basement" | "roof" => english += 1,
                "kat" | "katı" | "zemin" | "bodrum" | "çatı" => turkish += 1,
                _ => {}
            }
        }
    }
    match english.cmp(&turkish) {
        std::cmp::Ordering::Greater => Some("en"),
        std::cmp::Ordering::Less => Some("tr"),
        std::cmp::Ordering::Equal => None,
    }
}

/// The first site of the project.
#[must_use]
pub fn site(snapshot: &Snapshot) -> Option<Arc<Object>> {
    objects(snapshot, SITE).into_iter().next()
}

/// The buildings of the document, in identifier order.
#[must_use]
pub fn buildings(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    objects(snapshot, BUILDING)
}

/// The level a storey refers to.
#[must_use]
pub fn level_of(snapshot: &Snapshot, storey: &Object) -> Option<Arc<Object>> {
    match storey.values.get(types::storey::LEVEL)? {
        Some(Value::Reference(id)) => get(snapshot, *id),
        _ => None,
    }
}

/// The storeys of `building` with their levels, from the lowest level up (equal elevations by
/// name, then identifier).
#[must_use]
pub fn storeys(snapshot: &Snapshot, building: ObjectId) -> Vec<StoreyLevel> {
    let mut found: Vec<StoreyLevel> = children(snapshot, STOREY, building)
        .into_iter()
        .map(|storey| StoreyLevel {
            level: level_of(snapshot, &storey),
            storey,
        })
        .collect();
    found.sort_by(|a, b| {
        a.elevation()
            .partial_cmp(&b.elevation())
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                types::text(&a.storey.values, types::storey::NAME)
                    .cmp(&types::text(&b.storey.values, types::storey::NAME))
            })
            .then_with(|| a.storey.id.cmp(&b.storey.id))
    });
    found
}

/// The levels of `building` (storey levels and others), from the lowest up.
#[must_use]
pub fn levels(snapshot: &Snapshot, building: ObjectId) -> Vec<Arc<Object>> {
    let mut found = children(snapshot, LEVEL, building);
    found.sort_by(|a, b| {
        let at = |o: &Object| types::meters(&o.values, types::level::ELEVATION).unwrap_or(0.0);
        at(a).partial_cmp(&at(b)).unwrap_or(Ordering::Equal)
    });
    found
}

/// The walls standing on `storey`, in identifier order.
#[must_use]
pub fn walls(snapshot: &Snapshot, storey: ObjectId) -> Vec<Arc<Object>> {
    children(snapshot, WALL, storey)
}

/// The elevation of the level of `storey` in meters; zero without a level.
#[must_use]
pub fn storey_elevation(snapshot: &Snapshot, storey: &Object) -> f64 {
    level_of(snapshot, storey)
        .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
        .unwrap_or(0.0)
}

/// The default height of a wall on `storey`: the distance from its level to the next higher
/// level of a storey of the same building, else [`crate::defaults::STOREY_HEIGHT`].
#[must_use]
pub fn default_wall_height(snapshot: &Snapshot, storey: &Object) -> f64 {
    let own = storey_elevation(snapshot, storey);
    storey
        .header
        .owner
        .into_iter()
        .flat_map(|building| storeys(snapshot, building))
        .map(|s| s.elevation())
        .find(|e| *e > own + types::HEIGHT_RANGE.0)
        .map_or(crate::defaults::STOREY_HEIGHT, |next| next - own)
}

/// The level of the next higher storey of the building of `storey` (the lowest one above its
/// level by more than the least wall height); `None` for the highest storey.
#[must_use]
pub fn level_above(snapshot: &Snapshot, storey: &Object) -> Option<Arc<Object>> {
    let own = storey_elevation(snapshot, storey);
    storeys(snapshot, storey.header.owner?)
        .into_iter()
        .find(|s| s.elevation() > own + types::HEIGHT_RANGE.0)
        .and_then(|s| s.level)
}

/// The lowest storey of the first building.
#[must_use]
pub fn lowest_storey(snapshot: &Snapshot) -> Option<Arc<Object>> {
    let building = buildings(snapshot).into_iter().next()?;
    storeys(snapshot, building.id)
        .into_iter()
        .next()
        .map(|s| s.storey)
}

/// The display units of the project (AB-DATUM-004); the defaults without a project.
#[must_use]
pub fn unit_settings(snapshot: &Snapshot) -> crate::units::UnitSettings {
    project(snapshot).map_or_else(Default::default, |p| {
        crate::units::UnitSettings::of(&p.values)
    })
}

/// The length unit of the project; meters without one.
#[must_use]
pub fn length_unit(snapshot: &Snapshot) -> LengthUnit {
    project(snapshot)
        .and_then(|p| match p.values.get(types::project::LENGTH_UNIT)? {
            Some(Value::Enum(code)) => Some(LengthUnit::from_code(*code)),
            _ => None,
        })
        .unwrap_or_default()
}
