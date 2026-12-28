//! Following a linked model: its grid lines, storeys and columns stand in this model as elements of
//! its own, and the link remembers which came from which. When the file is read again, every
//! difference between the two is an issue until it is taken over, taken back or accepted.
//!
//! The pairs are kept with the link ([`field::FOLLOWED`]): one line for each, the identifier here
//! and the key there. The key is the identifier of the element, or its `GlobalId` in an IFC file.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::id::Identifier;
use arc_base::math::{Point3, Transform3};
use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry};
use arc_doc::{FieldPath, Snapshot, Value};
use arc_io_ifc::write::global_id;
use archbuilder_commands::structure;
use archbuilder_model::datum::{Grid, path_value};
use archbuilder_model::profile::{Section, Shape, designation};
use archbuilder_model::structural::{self, Capital, Column, ColumnUsage, Justification};
use archbuilder_model::types::{
    self, COLUMN, FOREIGN_ELEMENT, GRID, LINK, SECTION_TYPE, STOREY, link as field,
};
use archbuilder_model::{defaults, foreign, link, names, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::import::data::FORMAT;
use crate::issue::{Msg, Tracked, track};

/// Follows the grid lines, storeys and columns of a linked model.
pub const FOLLOW: &str = "archbuilder.link.follow";
/// Takes over what changed in the linked model.
pub const TAKE_OVER: &str = "archbuilder.link.take_over";

/// Two places closer than this are the same, in meters: meshes are stored a little rounded.
const SAME: f64 = 0.002;
/// The most elements one link is followed in.
const MAX_PAIRS: usize = 3000;

type P = [f64; 2];
/// The followed elements of this model with their keys in the linked one.
type Pairs = Vec<(ObjectId, String)>;

/// Parameters of `archbuilder.link.follow`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    /// The link; the selected one, or the only one, when absent.
    #[serde(default)]
    pub link: Option<IdParam>,
    /// Where its file is now; the recorded place when absent.
    #[serde(default)]
    #[schemars(length(max = 4096))]
    pub path: Option<String>,
    /// What to follow: `grid`, `storey` and `column`; all three when absent.
    #[serde(default)]
    #[schemars(length(max = 3))]
    pub kinds: Option<Vec<String>>,
}

/// Parameters of `archbuilder.link.take_over`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeOver {
    /// The link; the selected one, or the only one, when absent.
    #[serde(default)]
    pub link: Option<IdParam>,
    /// Where its file is now; the recorded place when absent.
    #[serde(default)]
    #[schemars(length(max = 4096))]
    pub path: Option<String>,
    /// The followed elements of this model to change; the selected ones, else all of them and
    /// what is new in the link, when absent.
    #[serde(default)]
    #[schemars(length(max = 3000))]
    pub elements: Option<Vec<IdParam>>,
}

/// What the commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Followed {
    /// The link.
    pub link: IdParam,
    /// The elements that follow it now.
    pub followed: usize,
    /// The elements made here.
    pub created: Vec<IdParam>,
    /// The elements changed here.
    pub changed: Vec<IdParam>,
    /// The columns made with a plain section of the outer size, as the file does not say more.
    pub approximated: usize,
    /// The issues of what differs.
    pub differences: Tracked,
}

/// What is followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Storey,
    Grid,
    Column,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Storey, Self::Grid, Self::Column];

    fn key(self) -> &'static str {
        match self {
            Self::Storey => STOREY,
            Self::Grid => GRID,
            Self::Column => COLUMN,
        }
    }

    fn of_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|k| k.key().strip_prefix("archbuilder.") == Some(name))
    }
}

/// A column as both sides know it.
#[derive(Debug, Clone)]
struct Post {
    middle: P,
    z: (f64, f64),
    turn: f64,
    size: [f64; 2],
    round: bool,
    /// The section, when the file has it.
    section: Option<Section>,
}

#[derive(Debug, Clone)]
enum Form {
    Storey(f64),
    Grid(Grid),
    Column(Post),
}

/// One element that can be followed, in the coordinates of this model.
#[derive(Debug, Clone)]
struct Item {
    id: ObjectId,
    key: String,
    name: String,
    form: Form,
}

impl Item {
    fn kind(&self) -> Kind {
        match self.form {
            Form::Storey(_) => Kind::Storey,
            Form::Grid(_) => Kind::Grid,
            Form::Column(_) => Kind::Column,
        }
    }

    /// Where it is.
    fn at(&self) -> [f64; 3] {
        match &self.form {
            Form::Storey(z) => [0.0, 0.0, *z],
            Form::Grid(g) => [g.start[0], g.start[1], 0.0],
            Form::Column(c) => [c.middle[0], c.middle[1], c.z.0],
        }
    }
}

fn distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The keys the objects of an imported file have in it.
fn file_keys(snapshot: &Snapshot) -> BTreeMap<ObjectId, String> {
    snapshot
        .foreign_rows()
        .filter(|row| {
            row.source_format == FORMAT && row.record_kind == arc_doc::source_map::RECORD_KIND
        })
        .filter_map(|row| {
            let raw: [u8; 16] = row.object.as_deref()?.try_into().ok()?;
            let id = ObjectId::from_u128(u128::from_be_bytes(raw));
            Some((id, row.source_id.as_deref()?.to_owned()))
        })
        .collect()
}

/// The box that fits the plan `points` best: its middle, turn and size, and whether what is in it
/// is round.
fn fit(points: Vec<P>) -> Option<(P, f64, [f64; 2], bool)> {
    let hull = structural::convex_hull(points);
    let mut best: Option<(f64, P, f64, [f64; 2])> = None;
    for k in 0..hull.len() {
        let (a, b) = (hull[k], hull[(k + 1) % hull.len()]);
        if distance(a, b) < SAME {
            continue;
        }
        let turn = (b[1] - a[1]).atan2(b[0] - a[0]);
        let (s, c) = turn.sin_cos();
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &hull {
            let q = [p[0] * c + p[1] * s, p[1] * c - p[0] * s];
            for i in 0..2 {
                low[i] = low[i].min(q[i]);
                high[i] = high[i].max(q[i]);
            }
        }
        let size = [high[0] - low[0], high[1] - low[1]];
        let m = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        let area = size[0] * size[1];
        // The first of equal boxes counts, so that rounding does not turn a square.
        if best.as_ref().is_none_or(|b| area < b.0 * 0.999) {
            best = Some((area, [m[0] * c - m[1] * s, m[0] * s + m[1] * c], turn, size));
        }
    }
    let (area, middle, turn, size) = best?;
    // A quarter turn is the same box with its sides swapped.
    let quarter = std::f64::consts::FRAC_PI_2;
    let quarters = (turn / quarter).round();
    let size = if quarters.rem_euclid(2.0) == 1.0 {
        [size[1], size[0]]
    } else {
        size
    };
    let round = hull.len() > 7 && archbuilder_model::topo::area(&hull).abs() < 0.9 * area;
    let turn = if round {
        0.0
    } else {
        turn - quarters * quarter
    };
    Some((middle, turn, size, round))
}

fn native_column(snapshot: &Snapshot, object: &arc_doc::Object) -> Option<Post> {
    let c = Column::from_values(&object.values)?;
    let section = structural::section(snapshot, c.section)?;
    Some(Post {
        middle: c.center(&section),
        z: c.span(snapshot, structural::level_of(snapshot, object)?)?,
        turn: c.rotation,
        size: [section.width, section.depth],
        round: section.shape == Shape::Round,
        section: Some(section),
    })
}

fn foreign_column(object: &arc_doc::Object) -> Option<Post> {
    use archbuilder_model::types::foreign_element as f;
    if !types::text(&object.values, f::CLASS)?.eq_ignore_ascii_case("IfcColumn") {
        return None;
    }
    let mesh = foreign::mesh(&object.values)?;
    let z = mesh
        .positions()
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |z, p| {
            (z.0.min(p.z), z.1.max(p.z))
        });
    let (middle, turn, size, round) = fit(mesh.positions().iter().map(|p| [p.x, p.y]).collect())?;
    (z.1 - z.0 > SAME).then_some(Post {
        middle,
        z,
        turn,
        size,
        round,
        section: None,
    })
}

/// What can be followed in `snapshot`, storeys first; `ifc` when it was read from an IFC file.
fn items(snapshot: &Snapshot, ifc: bool) -> Vec<Item> {
    let keys = if ifc {
        file_keys(snapshot)
    } else {
        BTreeMap::new()
    };
    let item = |o: &arc_doc::Object, form: Form| {
        let name = types::text(&o.values, 0).unwrap_or_default().to_owned();
        let key = match (&form, ifc) {
            // A grid line has no identity of its own in the file but its label.
            (Form::Grid(_), true) => format!(
                "grid:{}",
                name.replace(char::is_whitespace, "_")
                    .chars()
                    .take(80)
                    .collect::<String>()
            ),
            (_, true) => keys
                .get(&o.id)
                .cloned()
                .unwrap_or_else(|| global_id(o.id.as_u128())),
            (_, false) => o.id.to_string(),
        };
        Item {
            id: o.id,
            key,
            name,
            form,
        }
    };
    let mut out: Vec<Item> = Vec::new();
    for o in spatial::objects(snapshot, STOREY) {
        out.push(item(
            &o,
            Form::Storey(spatial::storey_elevation(snapshot, &o)),
        ));
    }
    for o in spatial::objects(snapshot, GRID) {
        out.extend(Grid::from_values(&o.values).map(|g| item(&o, Form::Grid(g))));
    }
    for o in spatial::objects(snapshot, COLUMN) {
        out.extend(native_column(snapshot, &o).map(|c| item(&o, Form::Column(c))));
    }
    for o in spatial::objects(snapshot, FOREIGN_ELEMENT) {
        out.extend(foreign_column(&o).map(|c| item(&o, Form::Column(c))));
    }
    out
}

/// `item` of the linked file where the link places it.
fn placed(mut item: Item, at: &Transform3, turn: f64) -> Item {
    let plan = |p: P| {
        let q = at.transform_point(&Point3::new(p[0], p[1], 0.0));
        [q.x, q.y]
    };
    let up = at.transform_point(&Point3::origin()).z;
    match &mut item.form {
        Form::Storey(z) => *z += up,
        Form::Grid(g) => {
            g.start = plan(g.start);
            g.end = plan(g.end);
            for (p, _) in &mut g.via {
                *p = plan(*p);
            }
        }
        Form::Column(c) => {
            c.middle = plan(c.middle);
            c.z = (c.z.0 + up, c.z.1 + up);
            c.turn += turn;
        }
    }
    item
}

/// The linked model as this one sees it.
pub(crate) struct Source {
    items: Vec<Item>,
}

impl Source {
    /// Of the file content `snapshot`, placed by the link record `values`.
    pub(crate) fn of(snapshot: &Snapshot, ifc: bool, values: &[Option<Value>]) -> Self {
        let (at, turn) = (link::placement(values), link::rotation(values));
        Self {
            items: items(snapshot, ifc)
                .into_iter()
                .map(|i| placed(i, &at, turn))
                .collect(),
        }
    }
}

/// How far a straight line `other` leaves the line of `own`; of other grids, how far their
/// vertices are apart, and infinite when they have not as many.
fn grid_distance(own: &Grid, other: &Grid) -> f64 {
    let (a, b) = (own.points(), other.points());
    if let ([p, q], [r, s]) = (a.as_slice(), b.as_slice())
        && own.bulge.abs() < 1.0e-9
        && other.bulge.abs() < 1.0e-9
    {
        let length = distance(*p, *q);
        if length > SAME {
            let n = [(q[1] - p[1]) / length, (p[0] - q[0]) / length];
            let off = |v: &P| ((v[0] - p[0]) * n[0] + (v[1] - p[1]) * n[1]).abs();
            return off(r).max(off(s));
        }
    }
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    let apart = |b: &mut dyn Iterator<Item = &P>| {
        a.iter()
            .zip(b)
            .map(|(p, q)| distance(*p, *q))
            .fold(0.0, f64::max)
    };
    let bend = |sign: f64| {
        if (own.bulge - sign * other.bulge).abs() > 1.0e-4 {
            f64::INFINITY
        } else {
            0.0
        }
    };
    (apart(&mut b.iter()) + bend(1.0)).min(apart(&mut b.iter().rev()) + bend(-1.0))
}

/// The turn from `a` to `b` in quarters and what is left of it, as boxes look the same after a
/// half turn.
fn turned(a: &Post, b: &Post) -> (bool, f64) {
    if a.round && b.round {
        return (false, 0.0);
    }
    let quarter = std::f64::consts::FRAC_PI_2;
    let quarters = ((b.turn - a.turn) / quarter).round();
    (
        quarters.rem_euclid(2.0) == 1.0,
        b.turn - a.turn - quarters * quarter,
    )
}

/// What the linked `there` has other than `here`: moved so far, of another size, named otherwise.
#[derive(Debug, Clone, Default, PartialEq)]
struct Change {
    moved: f64,
    size: Option<[f64; 2]>,
    name: Option<String>,
}

impl Change {
    fn between(here: &Item, there: &Item) -> Option<Self> {
        let mut out = Self::default();
        match (&here.form, &there.form) {
            (Form::Storey(a), Form::Storey(b)) => out.moved = (a - b).abs(),
            (Form::Grid(a), Form::Grid(b)) => out.moved = grid_distance(a, b),
            (Form::Column(a), Form::Column(b)) => {
                let (across, rest) = turned(a, b);
                let size = if across {
                    [b.size[1], b.size[0]]
                } else {
                    b.size
                };
                out.moved = distance(a.middle, b.middle)
                    .max((a.z.0 - b.z.0).abs())
                    .max((a.z.1 - b.z.1).abs())
                    // The way of a corner when the column turns in place.
                    .max(rest.abs() * a.size[0].hypot(a.size[1]) / 2.0);
                let differs = (0..2).any(|i| (a.size[i] - size[i]).abs() > SAME);
                out.size = differs.then_some(b.size);
            }
            _ => return None,
        }
        // The marks of columns are numbered in every model on its own.
        if here.kind() != Kind::Column && !names::same(&here.name, &there.name) {
            out.name = Some(there.name.clone());
        }
        if out.moved <= SAME {
            out.moved = 0.0;
        }
        (out != Self::default()).then_some(out)
    }

    fn say(&self, language: &str) -> String {
        defaults::link_change(language, self.moved, self.size, self.name.as_deref())
    }
}

/// The pairs of the link record `values` whose element here still stands.
fn pairs(snapshot: &Snapshot, values: &[Option<Value>]) -> Pairs {
    types::text(values, field::FOLLOWED)
        .unwrap_or_default()
        .lines()
        .take(MAX_PAIRS)
        .filter_map(|line| {
            let (id, key) = line.split_once(' ')?;
            Some((id.parse().ok()?, key.to_owned()))
        })
        .filter(|(id, _)| {
            spatial::type_of(snapshot, *id)
                .is_some_and(|key| Kind::ALL.iter().any(|k| k.key() == key))
        })
        .collect()
}

/// Whether elements follow the link record `values`.
#[must_use]
pub fn is_followed(values: &[Option<Value>]) -> bool {
    types::text(values, field::FOLLOWED).is_some_and(|t| !t.is_empty())
}

fn store(ctx: &mut Context<'_>, id: ObjectId, pairs: &[(ObjectId, String)]) -> Result<()> {
    let text: String = pairs
        .iter()
        .map(|(here, key)| format!("{here} {key}\n"))
        .collect();
    ctx.txn()?
        .modify(id, FieldPath::new("followed"), Some(Value::String(text)))
}

/// The items of this model by identifier.
fn own(ctx: &mut Context<'_>) -> Result<BTreeMap<ObjectId, Item>> {
    let snapshot = ctx.txn()?.snapshot().clone();
    Ok(items(&snapshot, false)
        .into_iter()
        .map(|i| (i.id, i))
        .collect())
}

/// Records what differs between the followed elements and `source` as issues, and closes those of
/// differences that are gone.
pub(crate) fn compare(ctx: &mut Context<'_>, id: ObjectId, source: &Source) -> Result<Tracked> {
    let own = own(ctx)?;
    let snapshot = ctx.txn()?.snapshot().clone();
    let object = spatial::get(&snapshot, id).ok_or_else(|| Error::new(codes::LINK_NONE))?;
    let language = structure::language(ctx);
    let file = types::text(&object.values, field::NAME).unwrap_or_default();
    let pairs = pairs(&snapshot, &object.values);
    let there: BTreeMap<&str, &Item> = source.items.iter().map(|i| (i.key.as_str(), i)).collect();
    let mark = |key: &str| format!("link {id} {key}");
    let mut found = Vec::new();
    let mut kinds: BTreeSet<Kind> = BTreeSet::new();
    let mut known: BTreeSet<&str> = BTreeSet::new();
    for (here, key) in &pairs {
        let Some(item) = own.get(here) else { continue };
        kinds.insert(item.kind());
        known.insert(key);
        let note = match there.get(key.as_str()) {
            None => defaults::link_gone(&language).to_owned(),
            Some(other) => match Change::between(item, other) {
                Some(change) => change.say(&language),
                None => continue,
            },
        };
        found.push((
            mark(key),
            format!("{file}: {}", item.name),
            note,
            *here,
            item.at(),
        ));
    }
    for item in &source.items {
        if kinds.contains(&item.kind()) && !known.contains(item.key.as_str()) {
            let note = defaults::link_new(&language).to_owned();
            let title = format!("{file}: {}", item.name);
            found.push((mark(&item.key), title, note, id, item.at()));
        }
    }
    let prefix = format!("link {id} ");
    track(ctx, found, |source| source.starts_with(&prefix))
}

/// What the elements made or changed for a link add up to.
#[derive(Default)]
struct Work {
    pairs: Pairs,
    created: Vec<IdParam>,
    changed: Vec<IdParam>,
    approximated: usize,
}

/// The section type of this model for `post`, made when there is none of that shape.
fn section_for(ctx: &mut Context<'_>, post: &Post) -> Result<ObjectId> {
    let snapshot = ctx.txn()?.snapshot().clone();
    let mm = |v: f64| (v * 1000.0).round();
    let wanted = match &post.section {
        Some(section) => section.clone(),
        None => {
            let [w, d] = post.size.map(mm);
            let text = if post.round {
                format!("D{}", w.max(100.0))
            } else {
                format!("{}x{}", w.max(100.0), d.max(100.0))
            };
            let mut section =
                designation(&text).ok_or_else(|| Error::new(codes::LINK_UNREADABLE))?;
            section.width = post.size[0];
            section.depth = post.size[1];
            section.name = if post.round {
                format!("D{w}")
            } else {
                format!("{w}x{d}")
            };
            section
        }
    };
    let like = |s: &Section| {
        let near = |a: f64, b: f64| (a - b).abs() < SAME / 2.0;
        s.shape == wanted.shape
            && near(s.width, wanted.width)
            && near(s.depth, wanted.depth)
            && (post.section.is_none() || near(s.web, wanted.web) && near(s.flange, wanted.flange))
    };
    let all = spatial::objects(&snapshot, SECTION_TYPE);
    let found = all
        .iter()
        .find(|o| structural::section(&snapshot, o.id).is_some_and(|s| like(&s)));
    if let Some(o) = found {
        return Ok(o.id);
    }
    let taken = |name: &str| {
        all.iter()
            .any(|o| types::text(&o.values, 0).is_some_and(|n| names::same(n, name)))
    };
    let mut section = wanted;
    let base = section.name.clone();
    let mut n = 2;
    while taken(&section.name) {
        section.name = format!("{base} ({n})");
        n += 1;
    }
    let project = spatial::project(&snapshot).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    structure::create(ctx, SECTION_TYPE, Some(project.id), section.values())
}

/// The storey of `building` a body from the height `z` stands on: the highest one not above it,
/// else the lowest.
fn storey_at(snapshot: &Snapshot, building: ObjectId, z: f64) -> Option<(ObjectId, f64)> {
    let storeys = spatial::storeys(snapshot, building);
    storeys
        .iter()
        .rev()
        .find(|s| s.elevation() <= z + 0.05)
        .or(storeys.first())
        .map(|s| (s.storey.id, s.elevation()))
}

/// Makes the element of this model for `item`.
fn make(
    ctx: &mut Context<'_>,
    building: ObjectId,
    item: &Item,
    approximated: &mut usize,
) -> Result<ObjectId> {
    match &item.form {
        Form::Storey(z) => {
            let snapshot = ctx.txn()?.snapshot().clone();
            let taken = |name: &str| {
                spatial::children(&snapshot, STOREY, building)
                    .iter()
                    .any(|o| types::text(&o.values, 0).is_some_and(|n| names::same(n, name)))
            };
            let mut name = item.name.clone();
            let mut n = 2;
            while name.is_empty() || taken(&name) {
                name = format!("{} {n}", item.name);
                n += 1;
            }
            Ok(structure::create_storey(ctx, building, &name, *z)?.0)
        }
        Form::Grid(g) => {
            let l = |v| Some(types::length(v));
            let values = vec![
                Some(Value::String(item.name.clone())),
                l(g.start[0]),
                l(g.start[1]),
                l(g.end[0]),
                l(g.end[1]),
                Some(Value::F64(g.bulge)),
                Some(Value::Bool(g.head_start)),
                Some(Value::Bool(g.head_end)),
                None,
                None,
                Some(Value::Bool(false)),
                path_value(&g.via),
            ];
            structure::create(ctx, GRID, Some(building), values)
        }
        Form::Column(post) => {
            if post.section.is_none() {
                *approximated += 1;
            }
            let section = section_for(ctx, post)?;
            let (storey, level) = storey_at(ctx.txn()?.snapshot(), building, post.z.0)
                .ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
            let column = Column {
                at: post.middle,
                rotation: post.turn,
                base_offset: post.z.0 - level,
                top_level: None,
                top_offset: 0.0,
                height: post.z.1 - post.z.0,
                section,
                justification: Justification::default(),
                usage: ColumnUsage::default(),
                top_host: None,
                lean: [0.0; 2],
                capital: Capital::default(),
            };
            structure::create(ctx, COLUMN, Some(storey), column.values(&item.name))
        }
    }
}

/// Changes the element `here` of this model into what the link has.
fn change(ctx: &mut Context<'_>, here: &Item, there: &Item) -> Result<()> {
    let snapshot = ctx.txn()?.snapshot().clone();
    let object = spatial::get(&snapshot, here.id).ok_or_else(|| Error::new(codes::LINK_NONE))?;
    let mut set = |id: ObjectId, name: &str, value: Option<Value>| -> Result<()> {
        ctx.txn()?.modify(id, FieldPath::new(name), value)
    };
    let name = Some(Value::String(there.name.clone()));
    let l = |v| Some(types::length(v));
    match (&here.form, &there.form) {
        (Form::Storey(a), Form::Storey(b)) => {
            let level = spatial::level_of(&snapshot, &object);
            if let Some(level) = level {
                if (a - b).abs() > SAME {
                    set(level.id, "elevation", l(*b))?;
                }
                if !there.name.is_empty() {
                    set(level.id, "name", name.clone())?;
                }
            }
            if !there.name.is_empty() {
                set(here.id, "name", name)?;
            }
        }
        (Form::Grid(a), Form::Grid(b)) => {
            set(here.id, "name", name)?;
            if grid_distance(a, b) <= SAME {
                return Ok(());
            }
            // A straight line keeps how far it is drawn here.
            let (start, end) = match (a.points().as_slice(), b.points().as_slice()) {
                ([p, q], [r, s]) if a.bulge == 0.0 && b.bulge == 0.0 && distance(*r, *s) > SAME => {
                    let n = distance(*r, *s);
                    let u = [(s[0] - r[0]) / n, (s[1] - r[1]) / n];
                    let onto = |v: &P| {
                        let t = (v[0] - r[0]) * u[0] + (v[1] - r[1]) * u[1];
                        [r[0] + u[0] * t, r[1] + u[1] * t]
                    };
                    let (p, q) = (onto(p), onto(q));
                    if distance(p, q) > distance(*r, *s) / 2.0 {
                        (p, q)
                    } else {
                        (b.start, b.end)
                    }
                }
                _ => (b.start, b.end),
            };
            set(here.id, "start_x", l(start[0]))?;
            set(here.id, "start_y", l(start[1]))?;
            set(here.id, "end_x", l(end[0]))?;
            set(here.id, "end_y", l(end[1]))?;
            set(here.id, "bulge", Some(Value::F64(b.bulge)))?;
            set(here.id, "path", path_value(&b.via))?;
        }
        (Form::Column(a), Form::Column(b)) => {
            let Some(c) = Column::from_values(&object.values) else {
                return Ok(());
            };
            let resized = Change::between(here, there).is_some_and(|c| c.size.is_some());
            let (_, rest) = turned(a, b);
            // A new section stands as it does there; the old one turns the short way.
            let turn = if resized { b.turn } else { c.rotation + rest };
            set(here.id, "x", l(c.at[0] + b.middle[0] - a.middle[0]))?;
            set(here.id, "y", l(c.at[1] + b.middle[1] - a.middle[1]))?;
            set(here.id, "rotation", Some(types::angle(turn)))?;
            set(here.id, "base_offset", l(c.base_offset + b.z.0 - a.z.0))?;
            if (a.z.1 - b.z.1).abs() > SAME || (a.z.0 - b.z.0).abs() > SAME {
                if c.top_level.is_some() && c.top_host.is_none() {
                    set(here.id, "top_offset", l(c.top_offset + b.z.1 - a.z.1))?;
                } else {
                    set(here.id, "top_host", None)?;
                    set(here.id, "height", l(b.z.1 - b.z.0))?;
                }
            }
            if resized {
                let section = section_for(ctx, b)?;
                ctx.txn()?.modify(
                    here.id,
                    FieldPath::new("section"),
                    Some(Value::Reference(section)),
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The element of this model that stands for `item` already, among `free`.
fn standing(
    own: &BTreeMap<ObjectId, Item>,
    free: &BTreeSet<ObjectId>,
    item: &Item,
) -> Option<ObjectId> {
    let alike = || {
        free.iter()
            .filter_map(|id| own.get(id))
            .filter(|o| o.kind() == item.kind())
    };
    let near = alike().find(|o| match (&o.form, &item.form) {
        (Form::Storey(a), Form::Storey(b)) => (a - b).abs() <= SAME,
        (Form::Grid(a), Form::Grid(b)) => grid_distance(a, b) <= SAME,
        (Form::Column(a), Form::Column(b)) => {
            distance(a.middle, b.middle) < 0.05 && a.z.0.max(b.z.0) + SAME < a.z.1.min(b.z.1)
        }
        _ => false,
    });
    near.or_else(|| {
        // A line or storey of the same name is the same one somewhere else.
        (item.kind() != Kind::Column && !item.name.is_empty())
            .then(|| alike().find(|o| names::same(&o.name, &item.name)))
            .flatten()
    })
    .map(|o| o.id)
}

/// Pairs or makes the elements of `source` of `kinds` that are not followed yet.
fn add(
    ctx: &mut Context<'_>,
    building: ObjectId,
    source: &Source,
    kinds: &BTreeSet<Kind>,
    work: &mut Work,
) -> Result<()> {
    let own = own(ctx)?;
    let known: BTreeSet<String> = work.pairs.iter().map(|(_, k)| k.clone()).collect();
    let paired: BTreeSet<ObjectId> = work.pairs.iter().map(|(id, _)| *id).collect();
    let mut free: BTreeSet<ObjectId> = own
        .keys()
        .copied()
        .filter(|k| !paired.contains(k))
        .collect();
    let mut missing = Vec::new();
    for item in &source.items {
        if !kinds.contains(&item.kind()) || known.contains(&item.key) {
            continue;
        }
        if work.pairs.len() + missing.len() >= MAX_PAIRS {
            return Err(Error::new(codes::FOLLOW_TOO_MANY).with_arg("count", MAX_PAIRS.to_string()));
        }
        match standing(&own, &free, item) {
            Some(id) => {
                free.remove(&id);
                work.pairs.push((id, item.key.clone()));
            }
            None => missing.push(item),
        }
    }
    for item in missing {
        ctx.checkpoint()?;
        let id = make(ctx, building, item, &mut work.approximated)?;
        work.pairs.push((id, item.key.clone()));
        work.created.push(IdParam(id));
    }
    Ok(())
}

/// The link the command is about, with its content.
fn opened(
    ctx: &Context<'_>,
    given: Option<IdParam>,
    path: Option<String>,
) -> Result<(ObjectId, Source, Pairs)> {
    ctx.checkpoint()?;
    let object = crate::link::named(ctx.snapshot(), LINK, ctx.selection(), given.map(|i| i.0))
        .filter(|o| !link::is_scan(&o.values))
        .ok_or_else(|| Error::new(codes::LINK_NONE))?;
    let path = path.unwrap_or_else(|| {
        types::text(&object.values, field::PATH)
            .unwrap_or_default()
            .to_owned()
    });
    let (snapshot, ifc) =
        crate::link::content(ctx, &path)?.ok_or_else(|| Error::new(codes::LINK_NONE))?;
    Ok((
        object.id,
        Source::of(&snapshot, ifc, &object.values),
        pairs(ctx.snapshot(), &object.values),
    ))
}

fn finish(ctx: &mut Context<'_>, link: ObjectId, source: &Source, work: Work) -> Result<Followed> {
    store(ctx, link, &work.pairs)?;
    structure::ensure_valid(ctx)?;
    let differences = compare(ctx, link, source)?;
    Ok(Followed {
        link: IdParam(link),
        followed: work.pairs.len(),
        created: work.created,
        changed: work.changed,
        approximated: work.approximated,
        differences,
    })
}

fn follow(ctx: &mut Context<'_>, p: Follow) -> Result<Followed> {
    let kinds: BTreeSet<Kind> = match p.kinds {
        None => Kind::ALL.into(),
        Some(names) => names
            .iter()
            .map(|n| {
                Kind::of_name(n)
                    .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))
            })
            .collect::<Result<_>>()?,
    };
    let (id, source, pairs) = opened(ctx, p.link, p.path)?;
    if !source.items.iter().any(|i| kinds.contains(&i.kind())) {
        return Err(Error::new(codes::FOLLOW_NOTHING));
    }
    let building = structure::building_for(ctx, None)?;
    let mut work = Work {
        pairs,
        ..Work::default()
    };
    add(ctx, building, &source, &kinds, &mut work)?;
    finish(ctx, id, &source, work)
}

fn take_over(ctx: &mut Context<'_>, p: TakeOver) -> Result<Followed> {
    let (id, source, pairs) = opened(ctx, p.link, p.path)?;
    if pairs.is_empty() {
        return Err(Error::new(codes::FOLLOW_NONE));
    }
    let given: Option<BTreeSet<ObjectId>> = match p.elements {
        Some(list) => Some(list.into_iter().map(|i| i.0).collect()),
        None => Some(ctx.selection().iter().copied().collect::<BTreeSet<_>>())
            .filter(|s| pairs.iter().any(|(id, _)| s.contains(id))),
    };
    let there: BTreeMap<&str, &Item> = source.items.iter().map(|i| (i.key.as_str(), i)).collect();
    let mut work = Work {
        pairs: pairs.clone(),
        ..Work::default()
    };
    // Storeys first: columns stand on them.
    for step in Kind::ALL {
        let own = own(ctx)?;
        for (here, key) in &pairs {
            if given.as_ref().is_some_and(|g| !g.contains(here)) {
                continue;
            }
            if let (Some(a), Some(b)) = (own.get(here), there.get(key.as_str()))
                && a.kind() == step
                && Change::between(a, b).is_some()
            {
                ctx.checkpoint()?;
                change(ctx, a, b)?;
                work.changed.push(IdParam(*here));
            }
        }
    }
    if given.is_none() {
        let building = structure::building_for(ctx, None)?;
        let own = own(ctx)?;
        let kinds = pairs
            .iter()
            .filter_map(|(id, _)| own.get(id).map(Item::kind))
            .collect();
        add(ctx, building, &source, &kinds, &mut work)?;
    }
    finish(ctx, id, &source, work)
}

/// Registers the commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let permissions = [Permission::Read, Permission::Edit, Permission::FileRead];
    registry.register(
        CommandSpec::new(
            FOLLOW,
            Msg {
                message_id: "ab-cmd-link-follow-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-link-follow-description",
            }
            .message_id,
            follow,
        )
        .with_permissions(permissions),
    )?;
    registry.register(
        CommandSpec::new(
            TAKE_OVER,
            Msg {
                message_id: "ab-cmd-link-take-over-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-link-take-over-description",
            }
            .message_id,
            take_over,
        )
        .with_permissions(permissions),
    )
}
