//! The drawing set of a plan: dimensions, tags, sections, elevations, schedules and sheets.

use serde_json::{Value, json};

use crate::brief::RoofKind;
use crate::emit::{storey_name, wall_name};
use crate::geom::{Mm, Side, meters};
use crate::plan::{BuildingPlan, Plan, StoreyPlan};
use crate::steps::{Step, plan_view, reference};
use crate::walls::{self, WallClass, WallRun};

/// The drawing area of an A1 sheet, in millimetres of paper: left, bottom, right, top. The title
/// block is below it.
const AREA: [Mm; 4] = [25, 60, 816, 569];
/// The space between two drawings on a sheet.
const GAP: Mm = 12;
/// How far outside the building or its balconies the elevation marks stand on a plan, in
/// millimetres of paper, and the space for a mark and its reference.
const ELEVATION: Mm = 44;
const MARK: Mm = 12;
/// The space for the level marks beside a section or an elevation, in millimetres of paper, and
/// for what is under the lowest level.
const LEVELS: [Mm; 2] = [92, 8];
/// The space for the title under a drawing.
const TITLE: Mm = 18;
/// The scales drawings are made at.
const SCALES: [Mm; 5] = [50, 100, 200, 500, 1000];

/// A drawing to be put on a sheet: its view, its size in the model, and the space for what is
/// drawn around it in millimetres of paper.
struct Drawing {
    view: Value,
    width: Mm,
    height: Mm,
    around: [Mm; 2],
}

impl Drawing {
    /// The size on paper, without the title.
    fn on_paper(&self, scale: Mm) -> [Mm; 2] {
        [
            self.width / scale + self.around[0],
            self.height / scale + self.around[1],
        ]
    }
}

/// The steps that draw `plan`; they follow the steps that build it.
#[must_use]
pub fn steps(plan: &Plan) -> Vec<Step> {
    let mut out = Vec::new();
    for (b, building) in plan.buildings.iter().enumerate() {
        for (k, storey) in building.storeys.iter().enumerate() {
            dimensions(&mut out, b, k, storey, plan_scale(building));
        }
        views(&mut out, plan, b, building);
        sheets(&mut out, plan, b, building);
    }
    schedules(&mut out, plan);
    out
}

/// Two chains outside every side of the building: openings and walls, and the whole length.
fn dimensions(out: &mut Vec<Step>, b: usize, k: usize, storey: &StoreyPlan, scale: Mm) {
    for (w, run) in walls::walls(storey).iter().enumerate() {
        if run.class != WallClass::Exterior {
            continue;
        }
        let balcony = storey
            .balconies
            .iter()
            .filter(|c| c.side == outward(run))
            .map(|c| {
                if c.side.vertical() {
                    c.rect.width()
                } else {
                    c.rect.depth()
                }
            })
            .max()
            .unwrap_or(0);
        // 17 and 29 mm from the wall on paper.
        for (inner, at) in [(true, 17 * scale), (false, 29 * scale)] {
            out.push(
                Step::new(
                    "archbuilder.annotation.wall_dimension",
                    json!({
                        "view": reference(storey_name(b, k)),
                        "wall": reference(wall_name(b, k, w)),
                        "openings": inner,
                        "walls": inner,
                        "offset": meters(at + balcony),
                    }),
                )
                .optional(),
            );
        }
    }
}

/// The side an outer wall faces.
fn outward(run: &WallRun) -> Side {
    match (
        run.vertical(),
        run.end[0] + run.end[1] > run.start[0] + run.start[1],
    ) {
        (true, true) => Side::West,
        (true, false) => Side::East,
        (false, true) => Side::North,
        (false, false) => Side::South,
    }
}

fn height(building: &BuildingPlan) -> Mm {
    building.storeys.iter().map(|s| s.height).sum::<Mm>()
}

fn views(out: &mut Vec<Step>, plan: &Plan, b: usize, building: &BuildingPlan) {
    let f = building.footprint;
    let [ox, oy] = building.origin;
    let at = |x: Mm, y: Mm| json!([meters(x + ox), meters(y + oy)]);
    let id = reference(format!("b{b}"));
    // One section along the flights of the stair, one across the rooms.
    let middle = [f.x0 + f.width() / 2, f.y0 + f.depth() / 2];
    let x = building
        .stairs
        .first()
        .map_or(middle[0] + 700, |s| s.start[0]);
    let y = f.y0 + f.depth() / 4;
    let many = plan.buildings.len() > 1;
    for (letter, start, end) in [
        ("A", at(x, f.y0 - 1000), at(x, f.y1 + 1000)),
        ("B", at(f.x0 - 1000, y), at(f.x1 + 1000, y)),
    ] {
        let word = plan.brief.text("Section", "Kesit");
        let name = if many {
            format!("{} - {word} {letter}-{letter}", building.name)
        } else {
            format!("{word} {letter}-{letter}")
        };
        out.push(
            Step::new(
                "archbuilder.view.create_section",
                json!({"start": start, "end": end, "name": name, "building": id}),
            )
            .bind(format!("b{b}.section.{letter}"), "view"),
        );
    }
    let mut elevations = Step::new(
        "archbuilder.view.create_elevations",
        json!({ "building": id }),
    );
    for i in 0..4 {
        elevations = elevations.bind(format!("b{b}.elevation.{i}"), &format!("views/{i}"));
    }
    out.push(elevations);
    // Close to the building, past the dimensions.
    let away = ELEVATION * plan_scale(building) + projection(building);
    let (west, east) = (f.x0 - 1000 + ox, f.x1 + 1000 + ox);
    let (south, north) = (f.y0 - 1000 + oy, f.y1 + 1000 + oy);
    let (left, right) = (f.x0 - away + ox, f.x1 + away + ox);
    let (below, above) = (f.y0 - away + oy, f.y1 + away + oy);
    for (i, start, end) in [
        (0, [east, above], [west, above]),
        (1, [right, south], [right, north]),
        (2, [west, below], [east, below]),
        (3, [left, north], [left, south]),
    ] {
        for (field, value) in ["start_x", "start_y", "end_x", "end_y"]
            .into_iter()
            .zip(start.into_iter().chain(end))
        {
            out.push(
                Step::new(
                    "archbuilder.view.set",
                    json!({
                        "view": reference(format!("b{b}.elevation.{i}")),
                        "field": field,
                        "value": meters(value),
                    }),
                )
                .optional(),
            );
        }
    }
    if b == 0 {
        let size = meters(f.width().max(f.depth()).max(height(building)));
        let (cx, cy) = (meters(middle[0] + ox), meters(middle[1] + oy));
        let half = meters(height(building)) / 2.0;
        out.push(
            Step::new(
                "archbuilder.view.create_3d",
                json!({
                    "name": plan.brief.text("Perspective", "Perspektif"),
                    "eye": [cx - 1.1 * size, cy - 1.5 * size, half + 0.8 * size],
                    "target": [cx, cy, half],
                }),
            )
            .optional(),
        );
    }
}

/// How far balconies stand out.
fn projection(building: &BuildingPlan) -> Mm {
    building
        .storeys
        .iter()
        .flat_map(|s| &s.balconies)
        .map(|c| c.rect.width().min(c.rect.depth()))
        .max()
        .unwrap_or(0)
}

/// The size of a floor plan in the model with the elevation marks around it, at a scale.
fn plan_size(building: &BuildingPlan, scale: Mm) -> [Mm; 2] {
    let f = building.footprint;
    let around = 2 * (projection(building) + (ELEVATION + MARK) * scale);
    [f.width() + around, f.depth() + around]
}

/// The scale of the floor plans of a building: the largest at which one fits on a sheet.
#[must_use]
pub fn plan_scale(building: &BuildingPlan) -> Mm {
    let [left, bottom, right, top] = AREA;
    SCALES
        .into_iter()
        .find(|scale| {
            let [width, height] = plan_size(building, *scale);
            width / scale <= right - left && height / scale + TITLE <= top - bottom
        })
        .unwrap_or(1000)
}

/// The largest scale at which all drawings fit on one sheet.
fn scale_for(drawings: &[Drawing]) -> Mm {
    let [_, bottom, _, top] = AREA;
    SCALES
        .into_iter()
        .find(|scale| {
            let mut slots = Slots::default();
            drawings.iter().all(|d| {
                slots
                    .next(d, *scale)
                    .is_some_and(|(sheet, _, _)| sheet == 1)
            }) && drawings
                .iter()
                .all(|d| d.on_paper(*scale)[1] + TITLE <= top - bottom)
        })
        .unwrap_or(1000)
}

/// Where drawings go on sheets, in rows from the top left.
#[derive(Default)]
struct Slots {
    sheet: usize,
    x: Mm,
    y: Mm,
    row: Mm,
}

impl Slots {
    /// The number of the sheet and the middle of the next drawing on it; `None` when the drawing
    /// is wider than a sheet.
    fn next(&mut self, d: &Drawing, scale: Mm) -> Option<(usize, Mm, Mm)> {
        let [left, bottom, right, top] = AREA;
        let [w, h] = d.on_paper(scale);
        let h = h + TITLE;
        if self.sheet > 0 && self.x + w > right {
            (self.x, self.y) = (left, self.y - self.row - GAP);
            self.row = 0;
        }
        if self.sheet == 0 || self.y - h < bottom {
            *self = Self {
                sheet: self.sheet + 1,
                x: left,
                y: top,
                row: 0,
            };
        }
        let middle = (self.x + w / 2, self.y - (h - TITLE) / 2);
        self.x += w + GAP;
        self.row = self.row.max(h);
        (w <= right - left).then_some((self.sheet, middle.0, middle.1))
    }
}

fn sheets(out: &mut Vec<Step>, plan: &Plan, b: usize, building: &BuildingPlan) {
    let f = building.footprint;
    // The roof rises 25 degrees from the longer sides; a flat one ends in a low wall.
    let rise = match building.roof {
        RoofKind::Pitched => f.width().min(f.depth()) / 4 + 700,
        RoofKind::Flat => 1000,
    };
    let tall = height(building) + rise + 500;
    let plan_scale = plan_scale(building);
    let [width, depth] = plan_size(building, plan_scale);
    // The storeys and the roof.
    let plans: Vec<Drawing> = (0..=building.storeys.len())
        .map(|k| Drawing {
            view: plan_view(storey_name(b, k)),
            width,
            height: depth,
            around: [0, 0],
        })
        .collect();
    let sections: Vec<Drawing> = ["A", "B"]
        .into_iter()
        .zip([f.depth(), f.width()])
        .map(|(letter, width)| Drawing {
            view: reference(format!("b{b}.section.{letter}")),
            width: width + 2000,
            height: tall,
            around: LEVELS,
        })
        .collect();
    // South and north show the length, east and west the depth.
    let elevations: Vec<Drawing> = (0..4)
        .map(|i| Drawing {
            view: reference(format!("b{b}.elevation.{i}")),
            width: 2000 + if i % 2 == 0 { f.width() } else { f.depth() },
            height: tall,
            around: LEVELS,
        })
        .collect();
    let prefix = if plan.buildings.len() > 1 {
        format!("A{}-", b + 1)
    } else {
        "A-".to_owned()
    };
    let t = |en, tr| plan.brief.text(en, tr);
    let named = |name: &str| {
        if plan.buildings.len() > 1 {
            format!("{} - {name}", building.name)
        } else {
            name.to_owned()
        }
    };
    if building.roof == RoofKind::Pitched {
        // The roof from above, not cut.
        let view = plan_view(storey_name(b, building.storeys.len()));
        for (field, value) in [("top", 1000.0), ("cut", 100.0)] {
            out.push(
                Step::new(
                    "archbuilder.view.set",
                    json!({"view": view, "field": field, "value": value}),
                )
                .optional(),
            );
        }
    }
    let (cut, seen) = (scale_for(&sections), scale_for(&elevations));
    for (first, name, scale, drawings) in [
        (101, t("Floor plans", "Kat planları"), plan_scale, plans),
        (201, t("Sections", "Kesitler"), cut, sections),
        (301, t("Elevations", "Görünüşler"), seen, elevations),
    ] {
        place(out, &prefix, (first, scale), &named(name), &drawings);
    }
}

/// Puts drawings of one scale on as few sheets as they need, numbered from `first`.
fn place(
    out: &mut Vec<Step>,
    prefix: &str,
    (first, scale): (usize, Mm),
    name: &str,
    drawings: &[Drawing],
) {
    let mut slots = Slots::default();
    let mut made = 0;
    for d in drawings {
        let Some((n, x, y)) = slots.next(d, scale) else {
            continue;
        };
        let number = format!("{prefix}{}", first + n - 1);
        let new = n > made;
        if new {
            made = n;
            out.push(
                Step::new(
                    "archbuilder.sheet.create",
                    json!({"number": number, "name": name, "paper": "A1"}),
                )
                .bind(format!("sheet.{number}"), "sheet"),
            );
        }
        if scale != 100 {
            out.push(
                Step::new(
                    "archbuilder.view.set",
                    json!({"view": d.view, "field": "scale", "value": scale}),
                )
                .optional(),
            );
        }
        out.push(
            Step::new(
                "archbuilder.sheet.place_view",
                json!({
                    "sheet": reference(format!("sheet.{number}")),
                    "view": d.view,
                    "x": x,
                    "y": y,
                }),
            )
            .bind(format!("viewport.{number}"), "viewport"),
        );
        if new && first < 200 {
            let sheet = reference(format!("sheet.{number}"));
            let viewport = reference(format!("viewport.{number}"));
            for item in [
                json!({"sheet": sheet, "kind": "north_arrow", "x": 600, "y": 32}),
                json!({"sheet": sheet, "kind": "scale_bar", "x": 480, "y": 32, "viewport": viewport}),
            ] {
                out.push(Step::new("archbuilder.sheet.place_item", item).optional());
            }
        }
    }
}

fn schedules(out: &mut Vec<Step>, plan: &Plan) {
    let t = |en, tr| plan.brief.text(en, tr);
    for (i, (category, name)) in [
        ("rooms", t("Room schedule", "Mahal listesi")),
        ("doors", t("Door schedule", "Kapı listesi")),
        ("windows", t("Window schedule", "Pencere listesi")),
    ]
    .into_iter()
    .enumerate()
    {
        let sheet = format!("A-60{}", i + 1);
        out.push(
            Step::new(
                "archbuilder.schedule.create",
                json!({"name": name, "category": category}),
            )
            .bind(format!("schedule.{category}"), "schedule"),
        );
        out.push(
            Step::new(
                "archbuilder.sheet.create",
                json!({"number": sheet, "name": name, "paper": "A1"}),
            )
            .bind(format!("sheet.{sheet}"), "sheet"),
        );
        out.push(
            Step::new(
                "archbuilder.sheet.place_item",
                json!({
                    "sheet": reference(format!("sheet.{sheet}")),
                    "kind": "schedule",
                    "schedule": reference(format!("schedule.{category}")),
                    "x": AREA[0],
                    "y": AREA[3],
                }),
            )
            .optional(),
        );
    }
}
