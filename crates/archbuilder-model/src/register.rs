//! The measurement book: how the quantity of every work item comes out of the elements. Each entry
//! says where the element is, how many there are and the lengths that are multiplied; openings are
//! taken off a wall one by one. What joints, cuts and slopes make of an element beyond that stands
//! in an entry of its own, so the entries always add up to the quantity of the bill.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::insert;
use crate::quantity::{self, Quantities};
use crate::schedule::{self, Category, Cell, Measure};
use crate::types::{self, WALL};
use crate::work_item::{self, Line, WorkItem};
use crate::{names, programme, spatial};

/// The most entries of one work item.
pub const MAX_ENTRIES: usize = 20_000;
/// The least difference that gets an entry of its own.
const LEAST: f64 = 0.005;
/// How far the product of the lengths may be from the measured value to stand for it.
const NEAR: f64 = 0.5;

/// What an entry stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An element, or several alike.
    Element,
    /// A door, window or opening taken off the element before.
    Opening,
    /// What joints, cuts and slopes make of the element before.
    Shape,
}

/// An entry of the book.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What it stands for.
    pub kind: Kind,
    /// The elements.
    pub elements: Vec<ObjectId>,
    /// The storey; empty for what stands on none.
    pub storey: String,
    /// The name and the type.
    pub name: String,
    /// How many there are.
    pub count: f64,
    /// The lengths, areas or weights that are multiplied; none when the value is measured on the
    /// solid.
    pub sizes: Vec<f64>,
    /// What it adds, or takes off when negative.
    pub amount: f64,
}

/// The page of a work item.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The line of the bill.
    pub line: Line,
    /// Its entries; none for a quantity typed by hand.
    pub entries: Vec<Entry>,
}

impl Page {
    /// The sum of the entries, before the factor of the work item.
    #[must_use]
    pub fn sum(&self) -> f64 {
        self.entries.iter().map(|e| e.amount).sum()
    }
}

/// The pages of the bill of `snapshot`, by code.
#[must_use]
pub fn pages(snapshot: &Snapshot) -> Vec<Page> {
    let mut read: BTreeMap<&'static str, work_item::Rows> = BTreeMap::new();
    let materials: BTreeMap<String, schedule::Takeoff> = schedule::takeoff(snapshot)
        .into_iter()
        .map(|t| (names::fold(&t.material), t))
        .collect();
    work_item::lines(snapshot)
        .into_iter()
        .map(|line| {
            let source = line.item.source.filter(|_| line.item.quantity.is_none());
            let entries = source.map_or_else(Vec::new, |category| {
                let rows = read
                    .entry(category.name())
                    .or_insert_with(|| schedule::source_rows(snapshot, category, None, false));
                entries(snapshot, &line.item, category, rows, &materials)
            });
            Page { line, entries }
        })
        .collect()
}

fn entries(
    snapshot: &Snapshot,
    item: &WorkItem,
    category: Category,
    rows: &work_item::Rows,
    materials: &BTreeMap<String, schedule::Takeoff>,
) -> Vec<Entry> {
    let Ok(rows) = work_item::chosen(item, category, rows) else {
        return Vec::new();
    };
    let measure = schedule::column(category, &item.measure).map_or(Measure::Number, |c| c.measure);
    let mut storeys: Vec<(f64, String)> = spatial::objects(snapshot, types::STOREY)
        .iter()
        .map(|s| {
            let name = types::text(&s.values, 0).unwrap_or_default().to_owned();
            (spatial::storey_elevation(snapshot, s), name)
        })
        .collect();
    storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let storeys: Vec<String> = storeys.into_iter().map(|s| s.1).collect();
    let mut out = Vec::new();
    for (value, values, elements) in rows {
        let material = match values.get("material") {
            Some(Cell::Text(name)) if category == Category::Materials => {
                materials.get(&names::fold(name))
            }
            _ => None,
        };
        if let Some(material) = material {
            layers(snapshot, material, &item.measure, value, &mut out);
        } else if let [id] = elements
            && let Some(object) = spatial::get(snapshot, *id)
            && item.measure != schedule::COUNT
        {
            let q = quantity::of(snapshot, &object).unwrap_or_default();
            let place = place(snapshot, &object);
            worked(
                snapshot,
                &object,
                place,
                &q,
                (measure, value),
                &[],
                &mut out,
            );
        } else {
            alike(snapshot, elements, values, value, &mut out);
        }
        if out.len() >= MAX_ENTRIES {
            break;
        }
    }
    // From the lowest storey up; an opening and a shape stay behind their element.
    out.sort_by_key(|e| storeys.iter().position(|s| *s == e.storey));
    out
}

/// The storey and the name of an element, with its type.
fn place(snapshot: &Snapshot, object: &Object) -> (String, String) {
    let named = |id| {
        spatial::get(snapshot, id)
            .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
            .unwrap_or_default()
    };
    let storey = programme::storey_of(snapshot, object.id).map_or_else(String::new, named);
    let name = types::text(&object.values, 0).unwrap_or_default();
    let name = match crate::element_type::type_of_object(snapshot, object) {
        Some((_, t)) => {
            let kind = types::text(&t.values, 0).unwrap_or_default();
            match (name.is_empty(), kind.is_empty() || kind == name) {
                (true, _) => kind.to_owned(),
                (false, true) => name.to_owned(),
                (false, false) => format!("{name} · {kind}"),
            }
        }
        None => name.to_owned(),
    };
    (storey, name)
}

/// A row that is counted, or measured over several elements: those of the same storey and name
/// are one entry.
fn alike(
    snapshot: &Snapshot,
    elements: &[ObjectId],
    values: &BTreeMap<&'static str, Cell>,
    value: f64,
    out: &mut Vec<Entry>,
) {
    let text = |key: &str| match values.get(key) {
        Some(Cell::Text(t)) if !t.is_empty() => Some(t.clone()),
        _ => None,
    };
    let object = elements.first().and_then(|id| spatial::get(snapshot, *id));
    let (storey, name) = object.map_or_else(Default::default, |o| place(snapshot, &o));
    let kind = ["type", "description", "size", "section", "mark"]
        .into_iter()
        .find_map(text)
        .unwrap_or(name);
    let whole = (value - value.round()).abs() < 1e-9 && value > 0.0;
    let same = out.iter_mut().rev().find(|e| {
        whole
            && e.kind == Kind::Element
            && e.sizes.is_empty()
            && e.storey == storey
            && e.name == kind
    });
    if let Some(entry) = same {
        entry.count += value;
        entry.amount += value;
        entry.elements.extend(elements);
        return;
    }
    out.push(Entry {
        kind: Kind::Element,
        elements: elements.to_vec(),
        storey,
        name: kind,
        count: if whole { value } else { 1.0 },
        sizes: Vec::new(),
        amount: value,
    });
}

/// The entries of a material: the layers of every element it is in.
fn layers(
    snapshot: &Snapshot,
    material: &schedule::Takeoff,
    measure: &str,
    value: f64,
    out: &mut Vec<Entry>,
) {
    let at = usize::from(measure != "area");
    let whole = [material.area, material.volume][at];
    // The weight or the price of a cubic meter, for what is not the volume itself.
    let per = if whole.abs() > 1e-9 {
        value / whole
    } else {
        0.0
    };
    for (id, share) in &material.shares {
        let Some(object) = spatial::get(snapshot, *id) else {
            continue;
        };
        if share[at].abs() < 1e-9 {
            continue;
        }
        let q = quantity::of(snapshot, &object).unwrap_or_default();
        let place = place(snapshot, &object);
        // A volume is the face times the thickness of the layer.
        let mut by = Vec::new();
        if at == 1 && share[0] > 1e-9 {
            by.push(share[1] / share[0]);
        }
        if (per - 1.0).abs() > 1e-9 {
            by.push(per);
        }
        let asked = if at == 1 && by.is_empty() {
            (Measure::Volume, share[at] * per)
        } else {
            (Measure::Area, share[at] * per)
        };
        worked(snapshot, &object, place, &q, asked, &by, out);
    }
}

/// The entries of one element whose measured value is `value`. The value is an area times all of
/// `by`.
#[allow(
    clippy::too_many_lines,
    reason = "the element, its openings and what is left share the sizes"
)]
fn worked(
    snapshot: &Snapshot,
    object: &Object,
    (storey, name): (String, String),
    q: &Quantities,
    (measure, value): (Measure, f64),
    by: &[f64],
    out: &mut Vec<Entry>,
) {
    let wall = spatial::type_of(snapshot, object.id).as_deref() == Some(WALL);
    let known = |sizes: &[Option<f64>]| -> Option<Vec<f64>> {
        let mut sizes: Vec<f64> = sizes.iter().copied().collect::<Option<_>>()?;
        sizes.extend(by);
        sizes.iter().all(|v| *v > 0.0).then_some(sizes)
    };
    let plan = q.net_area.or(q.gross_area);
    let candidates = match measure {
        Measure::Length => vec![known(&[q.length])],
        Measure::Area if wall => vec![known(&[q.length, q.height]), known(&[q.length, q.width])],
        Measure::Area => vec![
            known(&[q.length, q.width]),
            known(&[q.width, q.height]),
            known(&[plan]),
        ],
        Measure::Volume => vec![
            known(&[q.length, q.width, q.height]),
            known(&[plan, q.width]),
            known(&[plan, q.height]),
        ],
        _ => Vec::new(),
    };
    let off = |sizes: &[f64]| (sizes.iter().product::<f64>() - value).abs();
    let sizes = candidates
        .into_iter()
        .flatten()
        .filter(|s| off(s) <= NEAR * value.abs().max(LEAST) || wall)
        .min_by(|a, b| off(a).total_cmp(&off(b)));
    let entry = |kind, name: String, count, sizes: Vec<f64>, amount| Entry {
        kind,
        elements: vec![object.id],
        storey: storey.clone(),
        name,
        count,
        sizes,
        amount,
    };
    let Some(sizes) = sizes else {
        out.push(entry(Kind::Element, name, 1.0, Vec::new(), value));
        return;
    };
    let gross: f64 = sizes.iter().product();
    let mut left = value - gross;
    out.push(entry(Kind::Element, name.clone(), 1.0, sizes, gross));
    if wall && matches!(measure, Measure::Area | Measure::Volume) {
        let through = (measure == Measure::Volume).then_some(q.width).flatten();
        let mut openings: Vec<Entry> = Vec::new();
        for item in insert::openings_of(snapshot, object.id) {
            let mut sizes = vec![item.width];
            sizes.extend(through);
            sizes.push(item.height);
            sizes.extend(by);
            let amount = -sizes.iter().product::<f64>();
            let alike = openings.iter_mut().find(|e| e.sizes == sizes);
            if let Some(alike) = alike {
                alike.count += 1.0;
                alike.amount += amount;
            } else {
                openings.push(entry(Kind::Opening, name.clone(), 1.0, sizes, amount));
            }
        }
        // The gross measure of a wall has its openings in.
        let all: f64 = openings.iter().map(|e| e.amount).sum();
        if (left - all).abs() < left.abs() {
            left -= all;
            out.append(&mut openings);
        }
    }
    if left.abs() >= LEAST {
        out.push(entry(Kind::Shape, name, 1.0, Vec::new(), left));
    } else if let Some(last) = out.last_mut() {
        // What is below the last digit goes with the entry before.
        last.amount += left;
    }
}
