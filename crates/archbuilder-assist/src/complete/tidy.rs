//! The drawing set put in order after a building has changed: what no longer fits its sheet is
//! laid out again (its place, then the scale, then the paper, then another sheet), sheets that
//! lost their drawings go, and the plans are numbered from the ground up.
//!
//! What fits stays where it is, also where a person put it.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::sheet::{self, Item, ItemKind, Sheet};
use archbuilder_model::sheet_layout::{self as layout, over_frame, overlap};
use archbuilder_model::{spatial, types};
use serde_json::json;

use crate::docs::{self, Paper};
use crate::geom::Mm;
use crate::steps::{Step, reference};

/// The scales a drawing is made at.
const SCALES: [f64; 5] = [50.0, 100.0, 200.0, 500.0, 1000.0];
/// The papers up to the usual largest one, A1, and the last one, A0, as indices of [`Paper::of`].
const USUAL: usize = 2;
const LARGEST: usize = 3;
/// The room around tables and between them, in millimeters.
const AROUND: f64 = 8.0;
/// The step in which a free place is looked for, in millimeters.
const GRID: f64 = 5.0;

/// A series of sheet numbers: `A-101` and `A-102` are of the series `("A-", 1)`.
pub type Series = (String, usize);

fn number_of(number: &str) -> Option<(Series, usize)> {
    let digits = number.len() - number.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (prefix, tail) = number.split_at(number.len() - digits);
    let n: usize = tail.parse().ok()?;
    Some(((prefix.to_owned(), n / 100), n))
}

struct View {
    viewport: ObjectId,
    view: ObjectId,
    at: [f64; 2],
    title: usize,
    /// Width and height in meters of the view, and its scale.
    size: [f64; 2],
    scale: f64,
    /// Millimetres its texts add to the width, at any scale.
    past: f64,
    plan: bool,
}

impl View {
    /// The size on paper when the scale is `steps` steps of the series smaller.
    fn paper_size(&self, steps: usize) -> ([f64; 2], f64) {
        let scale = SCALES
            .into_iter()
            .filter(|s| *s > self.scale + 0.5)
            .nth(steps.wrapping_sub(1))
            .filter(|_| steps > 0)
            .unwrap_or(self.scale);
        let [w, h] = self.size.map(|v| v * 1000.0 / scale);
        ([w + self.past, h], scale)
    }

    fn area(&self, at: [f64; 2]) -> [f64; 4] {
        layout::viewport_box(self.paper_size(0).0, at, self.title)
    }
}

struct Page {
    id: ObjectId,
    paper: Sheet,
    views: Vec<View>,
    items: Vec<(ObjectId, Item)>,
}

impl Page {
    fn has_table(&self) -> bool {
        self.items.iter().any(|(_, i)| {
            matches!(
                i.kind,
                ItemKind::Schedule | ItemKind::SingleLine | ItemKind::Risers | ItemKind::Programme
            )
        })
    }

    /// The title block and the items a drawing keeps clear of: a legend moves out of its way.
    fn fixed(&self, snapshot: &Snapshot) -> Vec<[f64; 4]> {
        std::iter::once(layout::title_area(snapshot, self.id, &self.paper))
            .chain(
                self.items
                    .iter()
                    .filter(|(_, i)| i.kind != ItemKind::Legend)
                    .map(|(_, i)| layout::item_box(snapshot, i)),
            )
            .collect()
    }

    /// The legends of the sheet and the viewport each belongs to.
    fn legends(&self) -> impl Iterator<Item = (ObjectId, Option<ObjectId>)> + '_ {
        self.items
            .iter()
            .filter(|(_, i)| i.kind == ItemKind::Legend)
            .map(|(id, i)| (*id, i.viewport))
    }

    /// Whether anything on the page prints over another thing or over the frame.
    fn faulty(&self, snapshot: &Snapshot) -> bool {
        let mut boxes = self.fixed(snapshot);
        boxes.extend(self.views.iter().map(|v| v.area(v.at)));
        boxes.extend(
            self.items
                .iter()
                .filter(|(_, i)| i.kind == ItemKind::Legend)
                .map(|(_, i)| layout::item_box(snapshot, i)),
        );
        boxes.iter().enumerate().any(|(i, a)| {
            (i > 0 && over_frame(*a, &self.paper)) || boxes.iter().take(i).any(|b| overlap(a, b))
        })
    }

    /// The paper as an index of [`Paper::of`]; `None` for a custom size or a small one.
    fn paper_index(&self) -> Option<usize> {
        (0..=LARGEST).find(|i| {
            let p = Paper::of(*i);
            Some(p.name) == Some(sheet::paper_name(self.paper.width, self.paper.height))
        })
    }
}

fn pages(snapshot: &Snapshot) -> Vec<Page> {
    let mut sizes: BTreeMap<ObjectId, Option<([f64; 2], f64, f64)>> = BTreeMap::new();
    let views: BTreeSet<ObjectId> = sheet::sheets(snapshot)
        .iter()
        .flat_map(|s| sheet::viewports(snapshot, s.id))
        .map(|p| p.viewport.view)
        .collect();
    let views: Vec<ObjectId> = views.into_iter().collect();
    archbuilder_model::drawing::prepare(snapshot, &views, &arc_base::Cancel::new());
    sheet::sheets(snapshot)
        .iter()
        .filter_map(|object| {
            let paper = Sheet::from_values(&object.values)?;
            let items: Vec<(ObjectId, Item)> = sheet::items(snapshot, object.id)
                .into_iter()
                .map(|(o, i)| (o.id, i))
                .collect();
            // The front sheet of a permit set stays as it was laid out.
            if items.iter().any(|(_, i)| i.kind == ItemKind::Figures) {
                return None;
            }
            let views = sheet::viewports(snapshot, object.id)
                .into_iter()
                .map(|p| {
                    let v = &p.viewport;
                    let drawn = *sizes
                        .entry(v.view)
                        .or_insert_with(|| layout::drawn(snapshot, v));
                    let (size, scale, past) = drawn.unwrap_or(([0.0; 2], 0.0, 0.0));
                    View {
                        viewport: p.object.id,
                        view: v.view,
                        at: [v.x, v.y],
                        title: layout::title_length(snapshot, v),
                        size,
                        scale,
                        past,
                        plan: spatial::type_of(snapshot, v.view).as_deref()
                            == Some(types::PLAN_VIEW),
                    }
                })
                .collect();
            Some(Page {
                id: object.id,
                paper,
                views,
                items,
            })
        })
        .collect()
}

/// The place nearest to where `view` is that keeps it in the frame and clear of `taken`.
fn nearest(page: &Page, view: &View, taken: &[[f64; 4]]) -> Option<[f64; 2]> {
    let [x0, y0, x1, y1] = layout::frame(page.paper.width, page.paper.height);
    let mut best: Option<(f64, [f64; 2])> = None;
    let mut x = x0;
    while x <= x1 {
        let mut y = y0;
        while y <= y1 {
            let away = (x - view.at[0]).hypot(y - view.at[1]);
            let area = view.area([x, y]);
            if best.is_none_or(|(d, _)| away < d)
                && !over_frame(area, &page.paper)
                && !taken.iter().any(|b| overlap(&area, b))
            {
                best = Some((away, [x, y]));
            }
            y += GRID;
        }
        x += GRID;
    }
    best.map(|b| b.1)
}

/// Moves what does not fit to a free place of its page and leaves the rest; `false` when there
/// is no such place for one of them.
fn nudge(out: &mut Vec<Step>, snapshot: &Snapshot, page: &Page) -> bool {
    // One drawing alone is put in the middle again instead.
    if page.views.len() < 2 {
        return false;
    }
    let mut taken = page.fixed(snapshot);
    let mut misfits = Vec::new();
    for view in &page.views {
        let area = view.area(view.at);
        if over_frame(area, &page.paper) || taken.iter().any(|b| overlap(&area, b)) {
            misfits.push(view);
        } else {
            taken.push(area);
        }
    }
    let mut moves = Vec::new();
    for view in misfits {
        let Some(at) = nearest(page, view, &taken) else {
            return false;
        };
        taken.push(view.area(at));
        moves.push(move_view(view.viewport, at));
    }
    out.append(&mut moves);
    true
}

fn move_view(viewport: ObjectId, [x, y]: [f64; 2]) -> Step {
    Step::new(
        "archbuilder.sheet.set_view",
        json!({"viewport": viewport.to_string(), "x": x, "y": y}),
    )
    .optional()
}

/// The rows of the views of `page`, `steps` scales smaller, on sheets of `paper`: for each view
/// its sheet from 0 and its place.
fn rows(page: &Page, steps: usize, paper: Paper) -> Option<Vec<(usize, [f64; 2])>> {
    let sizes: Vec<[Mm; 2]> = page
        .views
        .iter()
        .map(|v| {
            let ([w, h], _) = v.paper_size(steps);
            let area = layout::viewport_box([w, h], [0.0, 0.0], v.title);
            #[expect(clippy::cast_possible_truncation, reason = "a size on paper")]
            let size = [
                (area[2] - area[0]).ceil() as Mm,
                h.ceil() as Mm + docs::TITLE,
            ];
            size
        })
        .collect();
    let places = docs::arrange(&sizes, paper)?;
    Some(
        places
            .into_iter()
            .zip(&page.views)
            .map(|((n, [left, top]), v)| {
                let ([w, h], _) = v.paper_size(steps);
                #[expect(clippy::cast_precision_loss, reason = "a place on paper")]
                let (left, top) = (left as f64, top as f64);
                (n, [left + w / 2.0, top - h / 2.0])
            })
            .collect(),
    )
}

/// The first way to lay out a page: how many scales smaller, and the paper. A plan keeps the
/// scale its dimensions were set out at, and a drawing is not made smaller than 1:100, while
/// paper up to the usual largest takes it; else the next scale comes first. Then more sheets,
/// and only for a drawing that fits no other way, the largest paper and scales beyond.
fn way(page: &Page) -> Option<(usize, usize)> {
    let from = page.paper_index()?;
    let one = |(steps, paper): (usize, usize)| {
        rows(page, steps, Paper::of(paper)).is_some_and(|r| r.iter().all(|(n, _)| *n == 0))
    };
    let papers = from..=USUAL.max(from);
    let paper_first = page
        .views
        .iter()
        .any(|v| v.plan || v.paper_size(1).1 > 100.5);
    let usual: Vec<(usize, usize)> = if paper_first {
        [0, 1]
            .into_iter()
            .flat_map(|s| papers.clone().map(move |p| (s, p)))
            .collect()
    } else {
        papers.flat_map(|p| [(0, p), (1, p)]).collect()
    };
    usual.into_iter().find(|w| one(*w)).or_else(|| {
        (0..SCALES.len())
            .flat_map(|s| (from..=LARGEST).map(move |p| (s, p)))
            .find(|&(s, p)| rows(page, s, Paper::of(p)).is_some())
    })
}

/// The north arrow and the scale bar where a sheet of this width has them.
fn symbols(out: &mut Vec<Step>, page: &Page, width: f64) {
    for (id, item) in &page.items {
        let x = match item.kind {
            ItemKind::NorthArrow => width - 215.0,
            ItemKind::ScaleBar => width - 310.0,
            _ => continue,
        };
        out.push(
            Step::new(
                "archbuilder.sheet.set_item",
                json!({"item": id.to_string(), "x": x, "y": 30.0}),
            )
            .optional(),
        );
    }
}

/// A legend for the drawing in `viewport` on `sheet`, in the free place beside it.
fn legend(sheet: &serde_json::Value, viewport: &serde_json::Value) -> Step {
    Step::new(
        "archbuilder.sheet.place_item",
        json!({"sheet": sheet, "kind": "legend", "viewport": viewport}),
    )
    .optional()
}

fn remove_item(item: ObjectId) -> Step {
    Step::new(
        "archbuilder.sheet.remove_item",
        json!({"item": item.to_string()}),
    )
    .optional()
}

/// A sheet number of the series that is free.
fn free_number(taken: &mut BTreeSet<String>, after: &str) -> String {
    let Some(((prefix, _), n)) = number_of(after) else {
        let mut name = format!("{after}-2");
        while !taken.insert(name.clone()) {
            name.push('+');
        }
        return name;
    };
    let mut n = n + 1;
    while !taken.insert(format!("{prefix}{n}")) {
        n += 1;
    }
    format!("{prefix}{n}")
}

fn new_sheet(out: &mut Vec<Step>, number: &str, name: &str, paper: &str) -> serde_json::Value {
    let bound = format!("tidy.{number}");
    out.push(
        Step::new(
            "archbuilder.sheet.create",
            json!({"number": number, "name": name, "paper": paper}),
        )
        .bind(&*bound, "sheet")
        .optional(),
    );
    reference(bound)
}

/// Lays the views of `page` out in the way found for its group.
fn relayout(
    out: &mut Vec<Step>,
    page: &Page,
    (steps, paper): (usize, usize),
    taken: &mut BTreeSet<String>,
) {
    let paper = Paper::of(paper);
    let Some(places) = rows(page, steps, paper) else {
        return;
    };
    if page
        .paper_index()
        .is_some_and(|i| Paper::of(i).name != paper.name)
    {
        out.push(
            Step::new(
                "archbuilder.sheet.set",
                json!({"sheet": page.id.to_string(), "paper": paper.name}),
            )
            .optional(),
        );
        #[expect(clippy::cast_precision_loss, reason = "a paper width")]
        symbols(out, page, paper.width as f64);
    }
    // A legend goes again where the drawings leave room, on every sheet they are spread over.
    let legends = page.legends().next().is_some();
    out.extend(page.legends().map(|(id, _)| remove_item(id)));
    let mut first: BTreeMap<usize, (serde_json::Value, serde_json::Value)> = BTreeMap::new();
    let mut more: BTreeMap<usize, serde_json::Value> = BTreeMap::new();
    for (view, (n, at)) in page.views.iter().zip(places) {
        let (_, scale) = view.paper_size(steps);
        if (scale - view.scale).abs() > 0.5 {
            out.push(
                Step::new(
                    "archbuilder.view.set",
                    json!({"view": view.view.to_string(), "field": "scale", "value": scale}),
                )
                .optional(),
            );
        }
        if n == 0 {
            out.push(move_view(view.viewport, at));
            first
                .entry(0)
                .or_insert_with(|| (json!(page.id.to_string()), json!(view.viewport.to_string())));
            continue;
        }
        let other = more.entry(n).or_insert_with(|| {
            let number = free_number(taken, &page.paper.number);
            new_sheet(out, &number, &page.paper.name, paper.name)
        });
        out.push(
            Step::new(
                "archbuilder.sheet.remove_view",
                json!({"viewport": view.viewport.to_string()}),
            )
            .optional(),
        );
        let mut place = Step::new(
            "archbuilder.sheet.place_view",
            json!({"sheet": other, "view": view.view.to_string(), "x": at[0], "y": at[1]}),
        )
        .optional();
        if legends && !first.contains_key(&n) {
            let bound = format!("viewport.moved.{}", view.viewport);
            first.insert(n, (other.clone(), reference(&bound)));
            place = place.bind(bound, "viewport");
        }
        out.push(place);
    }
    if legends {
        out.extend(
            first
                .values()
                .map(|(sheet, viewport)| legend(sheet, viewport)),
        );
    }
}

/// The sheets of drawings, series by series: one series keeps one scale.
fn drawings(
    out: &mut Vec<Step>,
    snapshot: &Snapshot,
    pages: &[&Page],
    taken: &mut BTreeSet<String>,
) {
    let mut series: BTreeMap<Series, Vec<&Page>> = BTreeMap::new();
    for page in pages {
        let key =
            number_of(&page.paper.number).map_or_else(|| (page.paper.number.clone(), 0), |n| n.0);
        series.entry(key).or_default().push(page);
    }
    for group in series.values() {
        let mut again = BTreeSet::new();
        let (mut smaller, mut larger) = (0, 0);
        for page in group.iter().filter(|p| p.faulty(snapshot)) {
            if nudge(out, snapshot, page) {
                for (id, viewport) in page.legends() {
                    out.push(remove_item(id));
                    if let Some(viewport) = viewport {
                        let sheet = json!(page.id.to_string());
                        out.push(legend(&sheet, &json!(viewport.to_string())));
                    }
                }
                continue;
            }
            if let Some((steps, paper)) = way(page) {
                (smaller, larger) = (smaller.max(steps), larger.max(paper));
                again.insert(page.id);
            }
        }
        if again.is_empty() {
            continue;
        }
        // One series has one scale and one paper: a sheet that fits is laid out again only when
        // its series takes other ones.
        for page in group {
            let Some(own) = page.paper_index() else {
                continue;
            };
            if again.contains(&page.id) || smaller > 0 || own < larger {
                relayout(out, page, (smaller, own.max(larger)), taken);
            }
        }
    }
}

type Table<'a> = (&'a Page, ObjectId, Item);

/// A paper for tables: its name and size, the room in its frame, and how wide each table is in
/// columns as tall as that room.
struct ForTables {
    name: &'static str,
    size: [f64; 2],
    room: [f64; 2],
    widths: Vec<f64>,
}

/// The smallest paper from `from` up to A0 that takes the widest of `tables`.
fn paper_for(snapshot: &Snapshot, tables: &[Table<'_>], from: usize) -> ForTables {
    let measured = |paper: usize| {
        let p = Paper::of(paper);
        let (width, height) = sheet::paper(p.name).unwrap_or((841.0, 594.0));
        let room = [
            width - 2.0 * (layout::BORDER + AROUND),
            height - 2.0 * (layout::BORDER + AROUND) - layout::BLOCK_HEIGHT,
        ];
        let widths = tables
            .iter()
            .map(|(_, _, item)| {
                let item = Item {
                    size: room[1],
                    ..item.clone()
                };
                let [x0, _, x1, _] = layout::extent(snapshot, &item);
                x1 - x0
            })
            .collect();
        ForTables {
            name: p.name,
            size: [width, height],
            room,
            widths,
        }
    };
    (from..=LARGEST)
        .map(measured)
        .find(|m| m.widths.iter().all(|w| *w <= m.room[0]))
        .unwrap_or_else(|| measured(LARGEST))
}

/// Puts a table at `(x, y)` with columns `size` tall, on its own sheet or on `other`.
fn move_table(
    out: &mut Vec<Step>,
    (id, item): (ObjectId, &Item),
    other: Option<serde_json::Value>,
    (x, y): (f64, f64),
    size: f64,
) {
    let Some(sheet) = other else {
        out.push(
            Step::new(
                "archbuilder.sheet.set_item",
                json!({"item": id.to_string(), "x": x, "y": y, "size": size}),
            )
            .optional(),
        );
        return;
    };
    let Some(schedule) = item.schedule else {
        return;
    };
    out.push(
        Step::new(
            "archbuilder.sheet.remove_item",
            json!({"item": id.to_string()}),
        )
        .optional(),
    );
    out.push(
        Step::new(
            "archbuilder.sheet.place_item",
            json!({
                "sheet": sheet, "kind": "schedule", "schedule": schedule.to_string(),
                "x": x, "y": y, "size": size,
            }),
        )
        .optional(),
    );
}

/// The sheets of tables of one name: from the left, in columns as tall as the paper takes, and on
/// further sheets when one is full.
///
/// shortcut: a table wider than an A0 sheet runs off it; split it by storey when one does.
fn tables(out: &mut Vec<Step>, snapshot: &Snapshot, pages: &[&Page], taken: &mut BTreeSet<String>) {
    let tables: Vec<Table<'_>> = pages
        .iter()
        .flat_map(|p| {
            p.items
                .iter()
                .filter(|(_, i)| i.kind == ItemKind::Schedule)
                .map(move |(id, i)| (*p, *id, i.clone()))
        })
        .collect();
    let (Some(first), Some(last)) = (pages.first(), pages.last()) else {
        return;
    };
    let fit = paper_for(snapshot, &tables, first.paper_index().unwrap_or(0));
    let mut sheets: Vec<(Option<&Page>, serde_json::Value)> = pages
        .iter()
        .map(|p| (Some(*p), json!(p.id.to_string())))
        .collect();
    let (mut at, mut used) = (0, 0.0);
    let mut kept = BTreeSet::new();
    for ((page, id, item), wide) in tables.iter().zip(&fit.widths) {
        if used > 0.0 && used + wide > fit.room[0] {
            (at, used) = (at + 1, 0.0);
        }
        if at >= sheets.len() {
            let number = free_number(taken, &last.paper.number);
            let made = new_sheet(out, &number, &last.paper.name, fit.name);
            sheets.push((None, made));
        }
        let Some((on, target)) = sheets.get(at) else {
            return;
        };
        let place = (
            layout::BORDER + AROUND + used,
            fit.size[1] - layout::BORDER - AROUND,
        );
        used += wide + AROUND;
        kept.insert(at);
        let other = (!on.is_some_and(|p| p.id == page.id)).then(|| target.clone());
        move_table(out, (*id, item), other, place, fit.room[1]);
    }
    for (i, page) in pages.iter().enumerate() {
        #[expect(clippy::float_cmp, reason = "the sizes of the papers as stored")]
        let other = [page.paper.width, page.paper.height] != fit.size;
        if !kept.contains(&i) && page.views.is_empty() {
            out.push(delete(page.id));
        } else if other {
            out.push(
                Step::new(
                    "archbuilder.sheet.set",
                    json!({"sheet": page.id.to_string(), "paper": fit.name}),
                )
                .optional(),
            );
        }
    }
}

fn delete(sheet: ObjectId) -> Step {
    Step::new(
        "archbuilder.sheet.delete",
        json!({"sheet": sheet.to_string()}),
    )
    .optional()
}

/// The commands that lay out again what does not fit, and the series that lose a sheet.
#[must_use]
pub fn lay_out(snapshot: &Snapshot) -> (Vec<Step>, BTreeSet<Series>) {
    let mut out = Vec::new();
    let mut closed = BTreeSet::new();
    let mut pages = pages(snapshot);
    let mut taken: BTreeSet<String> = pages.iter().map(|p| p.paper.number.clone()).collect();
    // Views that draw nothing leave their sheet, and sheets that lost all their drawings go.
    for page in &mut pages {
        page.views.retain(|v| {
            let drawn = v.scale > 0.0;
            if !drawn {
                out.push(
                    Step::new(
                        "archbuilder.sheet.remove_view",
                        json!({"viewport": v.viewport.to_string()}),
                    )
                    .optional(),
                );
            }
            drawn
        });
    }
    pages.retain(|p| {
        // A sheet with the symbols of a plan and no plan is what is left of one.
        let left = p.views.is_empty() && !p.has_table() && !p.items.is_empty();
        if left {
            out.push(delete(p.id));
            closed.extend(number_of(&p.paper.number).map(|n| n.0));
        }
        !left
    });
    let of_drawings: Vec<&Page> = pages.iter().filter(|p| !p.views.is_empty()).collect();
    drawings(&mut out, snapshot, &of_drawings, &mut taken);
    let mut lists: BTreeMap<(Series, &str), Vec<&Page>> = BTreeMap::new();
    for page in pages.iter().filter(|p| p.views.is_empty() && p.has_table()) {
        if let Some((series, _)) = number_of(&page.paper.number) {
            lists
                .entry((series, page.paper.name.as_str()))
                .or_default()
                .push(page);
        }
    }
    for group in lists.values() {
        if group.iter().any(|p| p.faulty(snapshot)) {
            tables(&mut out, snapshot, group, &mut taken);
        }
    }
    (out, closed)
}

/// Where a sheet of plans goes in its series: by building, the roof last, from the ground up.
fn place_of(snapshot: &Snapshot, sheet: ObjectId) -> Option<(String, bool, i64)> {
    sheet::viewports(snapshot, sheet)
        .iter()
        .filter_map(|p| {
            let view = spatial::get(snapshot, p.viewport.view)?;
            if spatial::type_of(snapshot, view.id).as_deref() != Some(types::PLAN_VIEW) {
                return None;
            }
            let storey = spatial::get(snapshot, view.header.owner?)?;
            let building = spatial::get(snapshot, storey.header.owner?)?;
            let roof = spatial::walls(snapshot, storey.id).is_empty();
            #[expect(
                clippy::cast_possible_truncation,
                reason = "an elevation in millimeters"
            )]
            let elevation = (spatial::storey_elevation(snapshot, &storey) * 1000.0) as i64;
            let name = types::text(&building.values, 0)
                .unwrap_or_default()
                .to_owned();
            Some((name, roof, elevation))
        })
        .min()
}

/// The commands that number the sheets of plans from the ground up, and close the gaps of the
/// series in `closed`. The numbers of other series stay.
#[must_use]
pub fn number(snapshot: &Snapshot, closed: &BTreeSet<Series>) -> Vec<Step> {
    let mut series: BTreeMap<Series, Vec<(usize, ObjectId)>> = BTreeMap::new();
    for object in sheet::sheets(snapshot) {
        if let Some((key, n)) =
            Sheet::from_values(&object.values).and_then(|s| number_of(&s.number))
        {
            series.entry(key).or_default().push((n, object.id));
        }
    }
    let mut changes = Vec::new();
    for (key, mut sheets) in series {
        sheets.sort_unstable();
        let places: Option<Vec<_>> = sheets.iter().map(|s| place_of(snapshot, s.1)).collect();
        let sorted = places.as_ref().is_none_or(|p| p.is_sorted());
        if sorted && !closed.contains(&key) {
            continue;
        }
        let Some(&(first, _)) = sheets.first() else {
            continue;
        };
        // A series that loses its first sheet starts where it did.
        let first = if key.1 > 0 { key.1 * 100 + 1 } else { first };
        let mut order: Vec<usize> = (0..sheets.len()).collect();
        if let Some(places) = places {
            order.sort_by(|a, b| places.get(*a).cmp(&places.get(*b)));
        }
        for (new, at) in order.into_iter().enumerate() {
            if let Some(&(old, id)) = sheets.get(at)
                && old != first + new
            {
                changes.push((id, format!("{}{}", key.0, first + new)));
            }
        }
    }
    let set = |id: ObjectId, number: String| {
        Step::new(
            "archbuilder.sheet.set",
            json!({"sheet": id.to_string(), "number": number}),
        )
        .optional()
    };
    // By way of numbers nobody has, as two sheets may trade theirs.
    let aside = changes
        .iter()
        .enumerate()
        .map(|(i, (id, _))| set(*id, format!("~{i}")));
    let there = changes.iter().map(|(id, n)| set(*id, n.clone()));
    aside.chain(there).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_numbers_read_as_series_and_places() {
        assert_eq!(number_of("A-101"), Some((("A-".to_owned(), 1), 101)));
        assert_eq!(number_of("E2-102"), Some((("E2-".to_owned(), 1), 102)));
        assert_eq!(number_of("A-1"), Some((("A-".to_owned(), 0), 1)));
        assert_eq!(number_of("Kapak"), None);
        let mut taken = BTreeSet::from(["A-601".to_owned(), "A-602".to_owned()]);
        assert_eq!(free_number(&mut taken, "A-601"), "A-603");
    }
}
