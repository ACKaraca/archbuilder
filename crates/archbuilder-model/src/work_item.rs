//! The bill of quantities: work items with a code, a description, a unit and a unit price. The
//! quantity of an item is measured in the model, as the sum of one column of a schedule over the
//! elements its filter lets through, times a factor; or it is typed by hand. The rows are those
//! of a schedule of the category [`Category::Bill`].

use std::collections::BTreeMap;

use arc_base::{Error, ObjectId, Result};
use arc_doc::{Bound, FieldDecl, Object, Snapshot, Value, ValueType};

use crate::error::codes;
use crate::expr::{DataType, Evaluated, Formula};
use crate::price_analysis::Analysis;
use crate::schedule::{self, Category, Cell, Measure};
use crate::types::{self, WORK_ITEM, work_item as at};
use crate::{sheet_layout, spatial};

/// The most work items of a bill.
pub const MAX_ITEMS: usize = 5000;
/// The range of a price, a factor and a typed quantity.
pub const AMOUNT_RANGE: (f64, f64) = (0.0, 1.0e12);

/// What a work item measures, with its names in English and Turkish.
pub const SOURCES: [(Category, &str, &str); 23] = [
    (Category::Materials, "Materials", "Malzemeler"),
    (Category::Walls, "Walls", "Duvarlar"),
    (Category::Floors, "Floors", "Döşemeler"),
    (Category::Roofs, "Roofs", "Çatılar"),
    (Category::Ceilings, "Ceilings", "Tavanlar"),
    (Category::Doors, "Doors", "Kapılar"),
    (Category::Windows, "Windows", "Pencereler"),
    (Category::Rooms, "Rooms", "Mahaller"),
    (Category::Stairs, "Stairs", "Merdivenler"),
    (Category::Ramps, "Ramps", "Rampalar"),
    (Category::Railings, "Railings", "Korkuluklar"),
    (Category::Components, "Components", "Bileşenler"),
    (Category::StructuralColumns, "Columns", "Kolonlar"),
    (Category::Framing, "Beams", "Kirişler"),
    (Category::Foundations, "Foundations", "Temeller"),
    (Category::Tiles, "Tiles", "Karolar"),
    (Category::MemberCuts, "Frame members", "Karkas elemanları"),
    (Category::Panels, "Panels of masses", "Kütle panelleri"),
    (
        Category::Formwork,
        "Formwork and scaffolds",
        "Kalıp ve iskele",
    ),
    (Category::Rebar, "Reinforcement", "Donatı"),
    (Category::Connections, "Connections", "Birleşimler"),
    (Category::Runs, "Ducts and pipes", "Kanal ve borular"),
    (Category::Circuits, "Circuits", "Devreler"),
];

/// A work item.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkItem {
    /// Its code in the price list.
    pub code: String,
    /// What is done.
    pub description: String,
    /// The unit it is paid by.
    pub unit: String,
    /// The price of one unit.
    pub price: f64,
    /// The part of the bill it is in.
    pub chapter: String,
    /// What is measured; `None` for a quantity typed by hand only.
    pub source: Option<Category>,
    /// The key of the column that is summed; [`schedule::COUNT`] counts.
    pub measure: String,
    /// The formula that chooses the elements; all of them without one.
    pub filter: Option<String>,
    /// What the sum is multiplied by, for waste or another unit.
    pub factor: f64,
    /// The quantity typed by hand, which takes the place of the measured one.
    pub quantity: Option<f64>,
    /// What its price is made of ([`crate::price_analysis`]).
    pub analysis: Option<Analysis>,
}

impl Default for WorkItem {
    fn default() -> Self {
        Self {
            code: String::new(),
            description: String::new(),
            unit: String::new(),
            price: 0.0,
            chapter: String::new(),
            source: None,
            measure: schedule::COUNT.to_owned(),
            filter: None,
            factor: 1.0,
            quantity: None,
            analysis: None,
        }
    }
}

/// The declaration of the record's fields.
#[must_use]
pub fn fields() -> Vec<FieldDecl> {
    let text = |name: &str, max: u64| {
        FieldDecl::new(name, ValueType::String)
            .optional()
            .with_bound(Bound::Length { max })
            .in_aspect("data")
    };
    let number = |name: &str| {
        FieldDecl::new(name, ValueType::F64)
            .optional()
            .with_bound(types::real(AMOUNT_RANGE))
            .in_aspect("data")
    };
    vec![
        types::name_field("identity"),
        text("description", 2048),
        text("unit", 32),
        number("price"),
        text("chapter", 256),
        text("source", 64),
        text("measure", 64),
        text("filter", schedule::MAX_FORMULA),
        number("factor"),
        number("quantity"),
        text("analysis", crate::price_analysis::MAX_BYTES),
    ]
}

impl WorkItem {
    /// The work item of a record's values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Self {
        let text = |at| {
            types::text(values, at)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let number = |at: usize| match values.get(at) {
            Some(Some(Value::F64(v))) => Some(*v),
            _ => None,
        };
        Self {
            code: text(at::NAME),
            description: text(at::DESCRIPTION),
            unit: text(at::UNIT),
            price: number(at::PRICE).unwrap_or(0.0),
            chapter: text(at::CHAPTER),
            source: Category::of_name(&text(at::SOURCE)),
            measure: Some(text(at::MEASURE))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| schedule::COUNT.to_owned()),
            filter: Some(text(at::FILTER)).filter(|t| !t.is_empty()),
            factor: number(at::FACTOR).unwrap_or(1.0),
            quantity: number(at::QUANTITY),
            analysis: types::text(values, at::ANALYSIS).and_then(Analysis::read),
        }
    }

    /// The values of the item's record.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let text = |t: &str| (!t.is_empty()).then(|| Value::String(t.to_owned()));
        vec![
            Some(Value::String(self.code.clone())),
            text(&self.description),
            text(&self.unit),
            Some(Value::F64(self.price)),
            text(&self.chapter),
            self.source.map(|c| Value::String(c.name().to_owned())),
            text(&self.measure),
            self.filter.clone().map(Value::String),
            Some(Value::F64(self.factor)),
            self.quantity.map(Value::F64),
            self.analysis
                .as_ref()
                .and_then(Analysis::write)
                .map(Value::String),
        ]
    }

    /// What is wrong with the item: a source that is not measured, a column it does not have or
    /// a filter that cannot be read.
    #[must_use]
    pub fn problem(&self) -> Option<Error> {
        let unknown =
            |key: &str| Error::new(codes::SCHEDULE_FIELD_UNKNOWN).with_arg("field", key.to_owned());
        if let Some(source) = self.source {
            if !SOURCES.iter().any(|(c, ..)| *c == source) {
                return Some(unknown(source.name()));
            }
            let summed = schedule::column(source, &self.measure)
                .is_some_and(|c| !matches!(c.measure, Measure::Text | Measure::Bool));
            if !summed && self.measure != schedule::COUNT {
                return Some(unknown(&self.measure));
            }
        }
        self.filter
            .as_deref()
            .and_then(|f| Formula::new(f, None).err())
            .map(|e| e.with_arg("field", "filter"))
    }
}

/// The problem of the work item record `object`, for the model's commit validator.
#[must_use]
pub fn problem(object: &Object) -> Option<Error> {
    // A source that has no category is a word nobody can measure.
    match types::text(&object.values, at::SOURCE) {
        Some(name) if Category::of_name(name).is_none() => {
            Some(Error::new(codes::SCHEDULE_FIELD_UNKNOWN).with_arg("field", name.to_owned()))
        }
        _ => WorkItem::from_values(&object.values).problem(),
    }
}

/// A line of the bill.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The work item's record.
    pub id: ObjectId,
    /// The work item.
    pub item: WorkItem,
    /// Its quantity, typed or measured; `None` when it has no source or its filter reads a field
    /// that is not there.
    pub quantity: Option<f64>,
    /// The elements measured.
    pub elements: Vec<ObjectId>,
}

impl Line {
    /// The quantity times the price, to the cent.
    #[must_use]
    pub fn amount(&self) -> Option<f64> {
        self.quantity
            .map(|q| (q * self.item.price * 100.0).round() / 100.0)
    }
}

pub(crate) type Rows = Vec<(ObjectId, BTreeMap<&'static str, Cell>, Vec<ObjectId>)>;

/// A row an item measures: what it adds, its values and its elements.
pub(crate) type Chosen<'a> = (f64, &'a BTreeMap<&'static str, Cell>, &'a [ObjectId]);

/// The rows of `category` that `item` measures.
pub(crate) fn chosen<'a>(
    item: &WorkItem,
    category: Category,
    rows: &'a Rows,
) -> Result<Vec<Chosen<'a>>> {
    let filter = item
        .filter
        .as_deref()
        .map(|f| Formula::new(f, None))
        .transpose()?;
    let measures: Vec<(&str, Measure)> = category
        .columns()
        .iter()
        .map(|c| (c.key, c.measure))
        .collect();
    let mut out: Vec<Chosen<'a>> = Vec::new();
    for (_, values, used) in rows {
        if let Some(filter) = &filter
            && !matches!(
                filter.evaluate(&schedule::lookup(values, &measures), DataType::Boolean)?,
                Evaluated::Bool(true)
            )
        {
            continue;
        }
        let value = match values.get(item.measure.as_str()) {
            Some(Cell::Number(v)) => *v,
            _ if item.measure == schedule::COUNT => 1.0,
            _ => 0.0,
        };
        out.push((value, values, used));
    }
    Ok(out)
}

fn measured(item: &WorkItem, category: Category, rows: &Rows) -> Result<(f64, Vec<ObjectId>)> {
    let rows = chosen(item, category, rows)?;
    let sum: f64 = rows.iter().map(|r| r.0).sum();
    let elements = rows.iter().flat_map(|r| r.2).copied().collect();
    Ok((sum * item.factor, elements))
}

/// The lines of the bill of `snapshot`, by code.
#[must_use]
pub fn lines(snapshot: &Snapshot) -> Vec<Line> {
    // Each category is read once, however many items measure it.
    let mut read: BTreeMap<(&'static str, bool), Rows> = BTreeMap::new();
    let mut out: Vec<Line> = spatial::objects(snapshot, WORK_ITEM)
        .iter()
        .take(MAX_ITEMS)
        .map(|object| {
            let item = WorkItem::from_values(&object.values);
            let found = item
                .source
                .filter(|_| item.problem().is_none())
                .and_then(|c| {
                    // An item measures what is demolished when its filter names the status.
                    let demolished = item
                        .filter
                        .as_deref()
                        .is_some_and(|f| f.contains(schedule::STATUS));
                    let rows = read
                        .entry((c.name(), demolished))
                        .or_insert_with(|| schedule::source_rows(snapshot, c, None, demolished));
                    measured(&item, c, rows).ok()
                });
            let (sum, elements) = found.map_or((None, Vec::new()), |(q, e)| (Some(q), e));
            Line {
                id: object.id,
                quantity: item.quantity.or(sum),
                item,
                elements,
            }
        })
        .collect();
    out.sort_by(|a, b| schedule::natural(&a.item.code, &b.item.code).then(a.id.cmp(&b.id)));
    out
}

/// The name of a source in `language`.
#[must_use]
pub fn source_name(source: Category, language: &str) -> String {
    let turkish = language.to_ascii_lowercase().starts_with("tr");
    SOURCES
        .iter()
        .find(|(c, ..)| *c == source)
        .map_or(source.name(), |(_, en, tr)| if turkish { *tr } else { *en })
        .to_owned()
}

/// The source that `text` names: its key, or its name in either language.
#[must_use]
pub fn source_of(text: &str) -> Option<Category> {
    let same = |name: &str| crate::names::same(name, text.trim());
    SOURCES
        .iter()
        .find(|(c, en, tr)| same(c.name()) || same(en) || same(tr))
        .map(|(c, ..)| *c)
}

/// The key of the column of `source` that `text` names: the key itself, or its name in either
/// language.
#[must_use]
pub fn measure_of(source: Category, text: &str) -> Option<&'static str> {
    let same = |name: &str| crate::names::same(name, text.trim());
    source
        .columns()
        .iter()
        .filter(|c| !matches!(c.measure, Measure::Text | Measure::Bool))
        .find(|c| {
            same(c.key)
                || same(&sheet_layout::header(c.key, "en"))
                || same(&sheet_layout::header(c.key, "tr"))
        })
        .map(|c| c.key)
        .or_else(|| {
            let count = ["count", "Count", "Adet"].into_iter().any(same);
            count.then_some(schedule::COUNT)
        })
}

/// The cells of a line in the columns of the bill.
pub(crate) fn cells(line: &Line, language: &str) -> BTreeMap<&'static str, Cell> {
    let text = |t: &str| {
        if t.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(t.to_owned())
        }
    };
    let number = |v: Option<f64>| v.map_or(Cell::Empty, Cell::Number);
    let item = &line.item;
    BTreeMap::from([
        ("code", text(&item.code)),
        ("description", text(&item.description)),
        ("unit", text(&item.unit)),
        (
            "quantity",
            number(line.quantity.map(|q| (q * 1000.0).round() / 1000.0)),
        ),
        ("unit_price", Cell::Number(item.price)),
        ("amount", number(line.amount())),
        ("chapter", text(&item.chapter)),
        (
            "source",
            item.source
                .map_or(Cell::Empty, |c| Cell::Text(source_name(c, language))),
        ),
        (
            "measure",
            if item.source.is_some() {
                Cell::Text(sheet_layout::header(&item.measure, language))
            } else {
                Cell::Empty
            },
        ),
        ("filter", text(item.filter.as_deref().unwrap_or_default())),
        ("factor", Cell::Number(item.factor)),
    ])
}

/// Items for what the model holds: its structure by volume and mass, its materials by volume or
/// area, its doors, windows and components by type, its railings and runs by length. The codes
/// and the prices are for the person to fill in; a material brings its own price.
#[must_use]
pub fn starter(snapshot: &Snapshot, language: &str) -> Vec<WorkItem> {
    let turkish = language.to_ascii_lowercase().starts_with("tr");
    let say = |en: &str, tr: &str| if turkish { tr } else { en }.to_owned();
    let (structure, finishes) = (
        say("Structure", "Taşıyıcı sistem"),
        say("Construction", "Yapı işleri"),
    );
    let (joinery, services) = (
        say("Doors, windows and equipment", "Doğrama ve donatım"),
        say("Services", "Tesisat"),
    );
    let mut out: Vec<WorkItem> = Vec::new();
    let mut add = |chapter: &str, description: String, unit: &str, source, measure: &str| {
        out.push(WorkItem {
            description,
            unit: unit.to_owned(),
            chapter: chapter.to_owned(),
            source: Some(source),
            measure: measure.to_owned(),
            ..WorkItem::default()
        });
        out.len() - 1
    };
    let holds = |c: Category| !spatial::objects(snapshot, c.element_key()).is_empty();
    for (source, measure, unit) in [
        (Category::Foundations, "volume", "m³"),
        (Category::StructuralColumns, "volume", "m³"),
        (Category::Framing, "volume", "m³"),
        (Category::Rebar, "mass", "kg"),
    ] {
        if holds(source) {
            let name = source_name(source, language);
            add(&structure, name, unit, source, measure);
        }
    }
    let quoted = |t: &str| t.replace(['\\', '"'], "");
    let mut chosen: Vec<(usize, String, f64)> = Vec::new();
    for t in schedule::takeoff(snapshot) {
        // What is poured is paid by its volume, what is laid by its area.
        let poured = matches!(t.record.class, crate::material::Class::Concrete);
        let (measure, unit) = if poured {
            ("volume", "m³")
        } else {
            ("area", "m²")
        };
        let k = add(
            &finishes,
            t.material.clone(),
            unit,
            Category::Materials,
            measure,
        );
        let price = if poured { t.record.unit_cost } else { 0.0 };
        chosen.push((k, format!("material == \"{}\"", quoted(&t.material)), price));
    }
    for source in [Category::Doors, Category::Windows, Category::Components] {
        let mut types: Vec<String> = schedule::source_rows(snapshot, source, None, false)
            .into_iter()
            .filter_map(|(_, values, _)| match values.get("type") {
                Some(Cell::Text(t)) => Some(t.clone()),
                _ => None,
            })
            .collect();
        types.sort();
        types.dedup();
        for name in types.into_iter().take(200) {
            let unit = say("pcs", "adet");
            let k = add(&joinery, name.clone(), &unit, source, schedule::COUNT);
            chosen.push((k, format!("type == \"{}\"", quoted(&name)), 0.0));
        }
    }
    for (source, chapter) in [(Category::Railings, &joinery), (Category::Runs, &services)] {
        if holds(source) {
            add(
                chapter,
                source_name(source, language),
                "m",
                source,
                "length",
            );
        }
    }
    for (k, filter, price) in chosen {
        if let Some(item) = out.get_mut(k) {
            (item.filter, item.price) = (Some(filter), price);
        }
    }
    for (item, n) in out.iter_mut().zip(1..) {
        item.code = format!("{}-{n:03}", say("W", "P"));
    }
    out
}
