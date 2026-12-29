//! The drawing set of a plan: dimensions, tags, sections, elevations, schedules and sheets.

use archbuilder_model::annotation::DIMENSION_UNITS;
use serde_json::{Value, json};

use crate::brief::{RoofKind, Shape};
use crate::emit::{PARAPET, Target, roof_name, storey_name, wall_name};
use crate::geom::{Mm, Rect, Side, meters, millimetres};
use crate::plan::{BuildingPlan, Plan, StoreyPlan};
use crate::steps::{Step, plan_view, reference};
use crate::walls::{self, WallClass, WallRun};

/// The space between the edge of the paper and the drawings, and the height the title block takes
/// at the bottom, in millimetres.
const EDGE: Mm = 11;
const BLOCK: Mm = 50;
/// The papers by name with their width and height in millimetres.
const PAPERS: [(&str, Mm, Mm); 4] = [
    ("A3", 420, 297),
    ("A2", 594, 420),
    ("A1", 841, 594),
    ("A0", 1189, 841),
];
/// The scales of floor plans and the papers for them, the first that a plan fits is taken.
const SHEETS: [(Mm, usize); 9] = [
    (50, 1),
    (50, 2),
    (100, 1),
    (100, 2),
    (100, 3),
    (200, 2),
    (200, 3),
    (500, 2),
    (1000, 2),
];
/// The space between two drawings on a sheet.
const GAP: Mm = 12;
/// How far outside the building or its balconies the elevation marks stand on a plan, in
/// millimetres of paper, and the space for a mark and its reference.
const ELEVATION: Mm = 41;
/// How far outside the building the two chains of dimensions and the ends of the grid lines are,
/// in millimetres of paper.
pub(crate) const CHAINS: [Mm; 2] = [17, 23];
const GRID: Mm = 26;
/// How far the lines of the sections go past the building, in millimetres of paper.
const SECTION: Mm = 30;
const MARK: [Mm; 2] = [18, 8];
/// The space for the level marks beside a section or an elevation, in millimetres of paper, and
/// for what is under the lowest level.
pub(crate) const LEVELS: [Mm; 2] = [92, 8];
/// How far from a section or an elevation its two chains of heights are, inside the marks of the
/// levels, and how long the line of an elevation is past the building, in millimetres of paper.
const HEIGHTS: [Mm; 2] = [4, 9];
const PAST: Mm = 14;
/// Half the length of a dimension text, in millimetres of paper.
const FIGURE: Mm = 6;
/// The space for the title under a drawing.
pub(crate) const TITLE: Mm = 18;
/// The scales drawings are made at.
const SCALES: [Mm; 5] = [50, 100, 200, 500, 1000];

/// A paper by its name and size, and what of it is free for drawings.
#[derive(Clone, Copy)]
pub(crate) struct Paper {
    pub(crate) name: &'static str,
    pub(crate) width: Mm,
    height: Mm,
}

impl Paper {
    pub(crate) fn of(index: usize) -> Self {
        let (name, width, height) = PAPERS.get(index).copied().unwrap_or(("A1", 841, 594));
        Self {
            name,
            width,
            height,
        }
    }

    /// The width and height that drawings may take.
    fn free(self) -> [Mm; 2] {
        [self.width - 2 * EDGE, self.height - EDGE - BLOCK]
    }
}

/// A drawing to be put on a sheet: its view, its size in the model, and the space for what is
/// drawn around it in millimetres of paper.
pub(crate) struct Drawing {
    pub(crate) view: Value,
    pub(crate) width: Mm,
    pub(crate) height: Mm,
    pub(crate) around: [Mm; 2],
}

impl Drawing {
    /// The size on paper with the title.
    pub(crate) fn on_paper(&self, scale: Mm) -> [Mm; 2] {
        [
            self.width / scale + self.around[0],
            self.height / scale + self.around[1] + TITLE,
        ]
    }
}

/// The steps that draw `plan`; they follow the steps that built it.
#[must_use]
pub fn steps(plan: &Plan, built: &[Step], target: &Target) -> Vec<Step> {
    // The buildings before the first of the plan; more than one have their name on the drawings.
    let (before, scheduled) = match target {
        Target::Existing {
            buildings,
            schedules,
            ..
        } => (*buildings, *schedules),
        _ => (0, false),
    };
    let set = (before + plan.buildings.len() > 1).then_some(before);
    let mut out = Vec::new();
    // Of many buildings of two kinds in turn, the first of each kind is drawn.
    let drawn = if plan.buildings.len() > 2 {
        2
    } else {
        usize::MAX
    };
    for (b, building) in plan.buildings.iter().enumerate().take(drawn) {
        for (k, storey) in building.storeys.iter().enumerate() {
            dimensions(&mut out, b, k, storey, plan_scale(building));
        }
        views(&mut out, plan, b, (building, built), set.is_some());
        // The names of the levels are longer where they have the building's before them.
        let longer = match target {
            Target::Existing { .. } => building.name.chars().count() + 5,
            _ => 0,
        };
        let marks = LEVELS[0] + 3 * Mm::try_from(longer).unwrap_or(0);
        sheets(&mut out, plan, b, (building, built), (set, marks));
    }
    // Schedules that are there list the new buildings too.
    if !scheduled {
        let text = |en, tr| plan.brief.text(en, tr);
        if set.is_some() {
            for (b, building) in plan.buildings.iter().enumerate().take(drawn) {
                let of = Some((before + b + 1, building.name.as_str()));
                out.push(schedule_step(text, of, |_| true));
            }
        } else {
            out.push(schedule_step(text, None, |_| true));
        }
    }
    plain_dimensions(&mut out);
    out
}

/// Every view that gets dimensions writes them without their unit, which its sheet names.
pub(crate) fn plain_dimensions(out: &mut Vec<Step>) {
    let mut views: Vec<Value> = Vec::new();
    for step in out.iter().filter(|s| s.command.ends_with("dimension")) {
        if let Some(view) = step.params.get("view")
            && !views.contains(view)
        {
            views.push(view.clone());
        }
    }
    out.extend(views.into_iter().map(|view| {
        Step::new(
            "archbuilder.view.set_setting",
            json!({"view": view, "key": DIMENSION_UNITS, "value": "hidden"}),
        )
        .optional()
    }));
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
        let [near, far] = CHAINS;
        for (inner, at) in [(true, near * scale), (false, far * scale)] {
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

fn views(
    out: &mut Vec<Step>,
    plan: &Plan,
    b: usize,
    (building, built): (&BuildingPlan, &[Step]),
    many: bool,
) {
    let f = building.footprint;
    let at = |x: Mm, y: Mm| json!(building.place([x, y]));
    let id = reference(format!("b{b}"));
    let middle = [f.x0 + f.width() / 2, f.y0 + f.depth() / 2];
    let [x, y] = cuts(building, b, built);
    let past = SECTION * plan_scale(building) + projection(building);
    for (letter, start, end) in [
        ("A", at(x, f.y0 - past), at(x, f.y1 + past)),
        ("B", at(f.x0 - past, y), at(f.x1 + past, y)),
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
    let past = |side| PAST * 100 + overhang(building, side, |_| true);
    close_elevations(
        out,
        &std::array::from_fn(|i| reference(format!("b{b}.elevation.{i}"))),
        [f.x0, f.y0, f.x1, f.y1],
        [Side::West, Side::East, Side::South, Side::North].map(past),
        ELEVATION * plan_scale(building) + projection(building),
        |p| building.place(p),
    );
    if b == 0 {
        let size = meters(f.width().max(f.depth()).max(height(building)));
        let [cx, cy] = building.place(middle);
        let half = meters(height(building)) / 2.0;
        let word = plan.brief.text("Perspective", "Perspektif");
        // One view shows all the buildings of a plan.
        let name = if many && plan.buildings.len() == 1 {
            format!("{} - {word}", building.name)
        } else {
            word.to_owned()
        };
        out.push(
            Step::new(
                "archbuilder.view.create_3d",
                json!({
                    "name": name,
                    "eye": [cx - 1.1 * size, cy - 1.5 * size, half + 0.8 * size],
                    "target": [cx, cy, half],
                }),
            )
            .optional(),
        );
    }
}

/// Where the sections cut: one along a flight of the stair, one across the rooms, both clear of
/// the texts of the dimensions and not along a wall. `built` places the windows and doors.
#[must_use]
pub fn cuts(building: &BuildingPlan, b: usize, built: &[Step]) -> [Mm; 2] {
    let f = building.footprint;
    let (x, reach) = building
        .stairs
        .first()
        .map_or((f.x0 + f.width() / 2 + 700, 600), |s| {
            (s.start[0], s.width / 2 - 80)
        });
    // Across the rooms of the wing in the south.
    let deep = if building.shape == Shape::Bar {
        f.depth()
    } else {
        f.depth().min(15_000)
    };
    [
        clear_cut(building, b, built, true, (x, reach)),
        clear_cut(building, b, built, false, (f.y0 + deep / 4, deep / 7)),
    ]
}

/// The place nearest to `at`, at most `reach` from it, where a vertical or a horizontal section
/// line meets no text of the dimensions and lies in no wall; `at` when there is none.
fn clear_cut(
    building: &BuildingPlan,
    b: usize,
    built: &[Step],
    vertical: bool,
    (at, reach): (Mm, Mm),
) -> Mm {
    let half = FIGURE * plan_scale(building);
    let along = |p: [Mm; 2]| if vertical { p[0] } else { p[1] };
    // The middle of what is kept clear, and how far to both sides.
    let mut taken: Vec<(Mm, Mm)> = Vec::new();
    for (k, storey) in building.storeys.iter().enumerate() {
        let runs = walls::walls(storey);
        for (w, run) in runs.iter().enumerate() {
            if run.vertical() == vertical {
                taken.push((along(run.start), 250));
                continue;
            }
            if run.class != WallClass::Exterior {
                continue;
            }
            let (from, to) = (along(run.start), along(run.end));
            let name = reference(wall_name(b, k, w));
            let mut marks: Vec<Mm> = built
                .iter()
                .filter(|s| s.params.get("wall") == Some(&name))
                .filter_map(|s| s.params.get("distance")?.as_f64())
                .map(|d| from + (to - from).signum() * millimetres(d))
                .collect();
            marks.extend([from, to]);
            let fixed = |p: [Mm; 2]| if vertical { p[1] } else { p[0] };
            for other in runs.iter().filter(|o| o.vertical() == vertical) {
                let near = |p: [Mm; 2]| (fixed(p) - fixed(run.start)).abs() <= walls::EXTERIOR;
                if near(other.start) || near(other.end) {
                    marks.push(along(other.start));
                }
            }
            marks.sort_unstable();
            marks.dedup();
            taken.push((Mm::midpoint(from, to), half));
            let pairs = marks.windows(2);
            taken.extend(pairs.filter_map(|p| Some((Mm::midpoint(*p.first()?, *p.get(1)?), half))));
        }
    }
    (0..=reach / 50)
        .flat_map(|i| [at + i * 50, at - i * 50])
        .find(|x| taken.iter().all(|(m, half)| (x - m).abs() >= *half))
        .unwrap_or(at)
}

/// Moves the four elevations (north, east, south, west) close to the building, past its
/// dimensions: `past` is how far each line goes beyond the west, east, south and north ends, and
/// `away` how far it stands from the face it looks at.
pub(crate) fn close_elevations(
    out: &mut Vec<Step>,
    views: &[Value; 4],
    [x0, y0, x1, y1]: [Mm; 4],
    [w, e, s, n]: [Mm; 4],
    away: Mm,
    place: impl Fn([Mm; 2]) -> [f64; 2],
) {
    let (west, east) = (x0 - w, x1 + e);
    let (south, north) = (y0 - s, y1 + n);
    let lines = [
        ([east, y1 + away], [west, y1 + away]),
        ([x1 + away, south], [x1 + away, north]),
        ([west, y0 - away], [east, y0 - away]),
        ([x0 - away, north], [x0 - away, south]),
    ];
    for (view, (start, end)) in views.iter().zip(lines) {
        for (field, value) in ["start_x", "start_y", "end_x", "end_y"]
            .into_iter()
            .zip(place(start).into_iter().chain(place(end)))
        {
            out.push(
                Step::new(
                    "archbuilder.view.set",
                    json!({"view": view, "field": field, "value": value}),
                )
                .optional(),
            );
        }
    }
}

/// How far the roof reaches past the walls, when nothing tells it.
pub(crate) const EAVE: Mm = 500;

pub(crate) const PAST_DIMENSIONS: [Mm; 2] = [ELEVATION, PAST];

/// How far the eaves and the balconies that are `seen` stand out of a side of the building.
fn overhang(building: &BuildingPlan, side: Side, seen: impl Fn(&Rect) -> bool) -> Mm {
    let balconies = building.storeys.iter().flat_map(|s| &s.balconies);
    let deepest = balconies
        .filter(|c| c.side == side && seen(&c.rect))
        .map(|c| {
            if side.vertical() {
                c.rect.width()
            } else {
                c.rect.depth()
            }
        })
        .max();
    let eave = match building.roof {
        RoofKind::Pitched | RoofKind::Gable => 500,
        RoofKind::Flat => 0,
    };
    deepest.unwrap_or(0).max(eave)
}

/// The sides of the building at the left and the right of each elevation.
const ENDS: [[Side; 2]; 4] = [
    [Side::East, Side::West],
    [Side::South, Side::North],
    [Side::West, Side::East],
    [Side::North, Side::South],
];

/// The heights on a section or an elevation, whose left and right ends are the sides `ends` of
/// the building with what stands out of them, `start` from the start of the view: the storeys, the whole, and marks for the
/// ground and the top.
fn heights(
    out: &mut Vec<Step>,
    b: usize,
    building: &BuildingPlan,
    view: &Value,
    (start, ends, scale): (Mm, [(Side, Mm); 2], Mm),
) {
    let f = building.footprint;
    let [(left, before), (_, after)] = ends;
    let length = if left.vertical() {
        f.width()
    } else {
        f.depth()
    };
    let (near, far) = (start, start + length);
    let top = building.storeys.len();
    let level = |k: usize| {
        json!({
            "role": "level",
            "object": crate::steps::level_of(storey_name(b, k)),
            "at": [meters(near), 0.0],
        })
    };
    // The top of the roof, or of the low wall around a flat one.
    let highest = |x: Mm| match building.roof {
        RoofKind::Pitched | RoofKind::Gable => json!({
            "role": "head",
            "object": reference(roof_name(b)),
            "at": [meters(x), 0.0],
        }),
        RoofKind::Flat => json!({
            "role": "free",
            "at": [meters(x), meters(height(building) + PARAPET)],
        }),
    };
    let [inner, outer] = HEIGHTS;
    let storeys: Vec<Value> = (0..=top).map(level).collect();
    for (anchors, at) in [(storeys, inner), (vec![level(0), highest(near)], outer)] {
        out.push(
            Step::new(
                "archbuilder.annotation.dimension",
                json!({
                    "view": view,
                    "style": "linear",
                    "rotation": std::f64::consts::FRAC_PI_2,
                    "anchors": anchors,
                    "offset": meters(before + at * scale),
                }),
            )
            .optional(),
        );
    }
    let beside = far + after + scale;
    let peak = match building.roof {
        RoofKind::Pitched | RoofKind::Gable => near + length / 2,
        RoofKind::Flat => beside,
    };
    let ground = json!({"role": "free", "at": [meters(beside), 0.0]});
    let mut points = vec![ground, highest(peak)];
    if building.roof.sloped() {
        points.push(json!({
            "role": "sill",
            "object": reference(roof_name(b)),
            "at": [meters(beside), 0.0],
        }));
    }
    for point in points {
        out.push(
            Step::new(
                "archbuilder.annotation.spot_elevation",
                json!({"view": view, "point": point}),
            )
            .optional(),
        );
    }
}

/// The heights on the sections and the elevations of a building, each group with its scale.
fn all_heights(
    out: &mut Vec<Step>,
    b: usize,
    (building, built): (&BuildingPlan, &[Step]),
    (sections, cut): (&[Drawing], Mm),
    (elevations, seen): (&[Drawing], Mm),
) {
    let past = SECTION * plan_scale(building) + projection(building);
    // Section A looks west, section B north; what is behind the cut is not drawn.
    let [x, y] = cuts(building, b, built);
    let ends = [
        [Side::South, Side::North].map(|side| (side, overhang(building, side, |r| r.x0 < x))),
        [Side::West, Side::East].map(|side| (side, overhang(building, side, |r| r.y1 > y))),
    ];
    for (drawing, ends) in sections.iter().zip(ends) {
        heights(out, b, building, &drawing.view, (past, ends, cut));
    }
    for (drawing, sides) in elevations.iter().zip(ENDS) {
        let ends = sides.map(|side| (side, overhang(building, side, |_| true)));
        let start = PAST * 100 + ends[0].1;
        heights(out, b, building, &drawing.view, (start, ends, seen));
    }
}

/// How many sheets of the `paper` the drawings take at `scale`.
fn sheets_of(drawings: &[Drawing], scale: Mm, paper: Paper) -> usize {
    let sizes: Vec<_> = drawings.iter().map(|d| d.on_paper(scale)).collect();
    arrange(&sizes, paper)
        .and_then(|places| places.last().map(|(n, _)| n + 1))
        .unwrap_or(0)
}

/// What the note on the plan of a roof says of its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoofNote {
    Flat,
    Gables,
    GablesAtNeighbors,
    AllSides,
    OneSide,
}

impl RoofNote {
    /// What the lines of the note start with, in English and in Turkish.
    pub(crate) const STARTS: [[&'static str; 5]; 2] = [
        [
            "Roof slope ",
            "Flat roof, falls ",
            "Top of slab ",
            "Roof level ",
            "Top of parapet ",
        ],
        [
            "Çatı eğimi ",
            "Teras çatı, kenarlara ",
            "Döşeme üst kotu ",
            "Çatı kotu ",
            "Parapet üst kotu ",
        ],
    ];

    /// The note: the shape with its pitch in degrees, and the heights of a roof on `level`.
    pub(crate) fn text(self, turkish: bool, pitch: f64, level: f64) -> String {
        let point = |text: String| {
            if turkish {
                text.replace('.', ",")
            } else {
                text
            }
        };
        let p = point(pitch.to_string());
        let shape = match (self, turkish) {
            (Self::Flat, false) => format!("Flat roof, falls {p}° to the edges"),
            (Self::Flat, true) => format!("Teras çatı, kenarlara {p}° eğimli"),
            (Self::Gables, false) => format!("Roof slope {p}°, gables at the ends"),
            (Self::Gables, true) => format!("Çatı eğimi {p}°, uçlarda kalkan duvar"),
            (Self::GablesAtNeighbors, false) => {
                format!("Roof slope {p}°, gable walls at the neighbors")
            }
            (Self::GablesAtNeighbors, true) => {
                format!("Çatı eğimi {p}°, komşu sınırında kalkan duvar")
            }
            (Self::AllSides, false) => format!("Roof slope {p}° on all sides"),
            (Self::AllSides, true) => format!("Çatı eğimi dört yönde {p}°"),
            (Self::OneSide, false) => format!("Roof slope {p}° to one side"),
            (Self::OneSide, true) => format!("Çatı eğimi tek yönde {p}°"),
        };
        let [.., slab, roof, parapet] = Self::STARTS[usize::from(turkish)];
        let height = |label: &str, z: f64| format!("\n{label}{}", point(format!("{z:+.3}")));
        match self {
            Self::Flat => shape + &height(roof, level) + &height(parapet, level + meters(PARAPET)),
            _ => shape + &height(slab, level),
        }
    }
}

/// The size of the roof, its slope and its height on the plan of the roof.
fn roof_plan(out: &mut Vec<Step>, plan: &Plan, b: usize, building: &BuildingPlan) {
    let f = building.footprint;
    let at = |x: Mm, y: Mm| building.place([x, y]);
    let scale = plan_scale(building);
    let view = plan_view(storey_name(b, building.storeys.len()));
    let [near, _] = CHAINS;
    let offset = meters(near * scale + projection(building));
    let corner = at(f.x0, f.y0);
    for (end, offset) in [(at(f.x1, f.y0), -offset), (at(f.x0, f.y1), offset)] {
        out.push(
            Step::new(
                "archbuilder.annotation.dimension",
                json!({
                    "view": view,
                    "anchors": [{"role": "free", "at": corner}, {"role": "free", "at": end}],
                    "offset": offset,
                }),
            )
            .optional(),
        );
    }
    let slope = match building.roof {
        RoofKind::Gable => RoofNote::Gables,
        RoofKind::Pitched if plan.brief.borders() > 0 => RoofNote::GablesAtNeighbors,
        RoofKind::Pitched => RoofNote::AllSides,
        RoofKind::Flat => RoofNote::Flat,
    };
    let pitch = if slope == RoofNote::Flat { 1.0 } else { 25.0 };
    let text = slope.text(plan.brief.turkish, pitch, meters(height(building)));
    out.push(
        Step::new(
            "archbuilder.annotation.text",
            json!({
                "view": view,
                "text": text,
                "at": at(f.x0 + f.width() * 9 / 25, f.y0 + f.depth() / 6),
            }),
        )
        .optional(),
    );
}

/// How far the grid lines go past the building.
#[must_use]
pub fn grid_reach(building: &BuildingPlan) -> Mm {
    GRID * plan_scale(building) + projection(building)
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
pub(crate) fn plan_size([width, depth]: [Mm; 2], projection: Mm, scale: Mm) -> [Mm; 2] {
    let around = |mark| 2 * (projection + (ELEVATION + mark) * scale);
    let [beside, below] = MARK;
    [width + around(beside), depth + around(below)]
}

/// The scale of the floor plans of a building and the paper of its sheets: the smallest paper a
/// plan fits at the largest scale.
pub(crate) fn sheet_of(footprint: [Mm; 2], projection: Mm) -> (Mm, Paper) {
    let (scale, paper) = SHEETS
        .into_iter()
        .find(|(scale, paper)| {
            let [width, height] = plan_size(footprint, projection, *scale);
            let [free, tall] = Paper::of(*paper).free();
            width / scale <= free && height / scale + TITLE <= tall
        })
        .unwrap_or((1000, 2));
    (scale, Paper::of(paper))
}

/// The scale of the floor plans of a building.
#[must_use]
pub fn plan_scale(building: &BuildingPlan) -> Mm {
    building_sheet(building).0
}

fn building_sheet(building: &BuildingPlan) -> (Mm, Paper) {
    // A turned building takes more of the paper.
    let around = crate::emit::site_rect(building);
    sheet_of([around.width(), around.depth()], projection(building))
}

/// The largest scale at which there are two drawings or more on a sheet.
pub(crate) fn scale_for(drawings: &[Drawing], paper: Paper) -> Mm {
    SCALES
        .into_iter()
        .find(|scale| {
            let sizes: Vec<_> = drawings.iter().map(|d| d.on_paper(*scale)).collect();
            arrange(&sizes, paper).is_some_and(|places| {
                places.last().map_or(0, |(sheet, _)| *sheet) < drawings.len().div_ceil(2)
            })
        })
        .unwrap_or(1000)
}

/// Puts drawings of these sizes on sheets in rows from the top, each row in the middle of the
/// sheet and the rows of a sheet in the middle of its height: the sheet, counted from zero, and
/// the left and top of each; `None` when one is larger than a sheet.
pub(crate) fn arrange(sizes: &[[Mm; 2]], paper: Paper) -> Option<Vec<(usize, [Mm; 2])>> {
    let [free, tall] = paper.free();
    // The rows as sheet, top, first and one past the last drawing, width and height.
    let mut rows: Vec<(usize, Mm, usize, usize, Mm, Mm)> = Vec::new();
    for (i, [w, h]) in sizes.iter().copied().enumerate() {
        if w > free || h > tall {
            return None;
        }
        let used = |rows: &[(usize, Mm, usize, usize, Mm, Mm)], sheet| {
            let on = rows.iter().filter(|r| r.0 == sheet);
            on.map(|r| r.1 + r.5 + GAP).max().unwrap_or(0)
        };
        if let Some(row) = rows.last_mut()
            && row.4 + GAP + w <= free
            && row.1 + h.max(row.5) <= tall
        {
            row.3 = i + 1;
            row.4 += GAP + w;
            row.5 = row.5.max(h);
            continue;
        }
        let sheet = rows.last().map_or(0, |r| r.0);
        let top = used(&rows, sheet);
        rows.push(if top + h > tall {
            (sheet + 1, 0, i, i + 1, w, h)
        } else {
            (sheet, top, i, i + 1, w, h)
        });
    }
    let mut out = Vec::with_capacity(sizes.len());
    for (sheet, top, first, end, width, _) in &rows {
        let on = rows.iter().filter(|r| r.0 == *sheet);
        let height = on.map(|r| r.1 + r.5).max().unwrap_or(0);
        let mut x = EDGE + (free - width) / 2;
        let y = paper.height - EDGE - (tall - height) / 2 - top;
        for [w, _] in sizes.get(*first..*end)? {
            out.push((*sheet, [x, y]));
            x += w + GAP;
        }
    }
    Some(out)
}

fn sheets(
    out: &mut Vec<Step>,
    plan: &Plan,
    b: usize,
    (building, built): (&BuildingPlan, &[Step]),
    (set, marks): (Option<usize>, Mm),
) {
    let f = building.footprint;
    // The roof rises 25 degrees from the longer sides; a flat one ends in a low wall.
    let rise = match building.roof {
        RoofKind::Pitched | RoofKind::Gable => f.width().min(f.depth()) / 4 + 700,
        RoofKind::Flat => 1000,
    };
    let tall = height(building) + rise + 500;
    let (plan_scale, paper) = building_sheet(building);
    let around = crate::emit::site_rect(building);
    let around = [around.width(), around.depth()];
    let [width, depth] = plan_size(around, projection(building), plan_scale);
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
            around: [marks, LEVELS[1]],
        })
        .collect();
    // South and north show the length, east and west the depth.
    let elevations: Vec<Drawing> = ENDS
        .iter()
        .enumerate()
        .map(|(i, ends)| Drawing {
            view: reference(format!("b{b}.elevation.{i}")),
            width: ends
                .iter()
                .map(|side| PAST * 100 + overhang(building, *side, |_| true))
                .sum::<Mm>()
                + if i % 2 == 0 { f.width() } else { f.depth() },
            height: tall,
            around: [marks, LEVELS[1]],
        })
        .collect();
    let prefix = set.map_or_else(|| "A-".to_owned(), |before| format!("A{}-", before + b + 1));
    let t = |en, tr| plan.brief.text(en, tr);
    let alike = plan.buildings.len().saturating_sub(b).div_ceil(2);
    let named = |name: &str| {
        if plan.buildings.len() > 2 {
            let letter = char::from(b'A' + u8::from(b > 0));
            format!("{} {letter} (×{alike}) - {name}", t("Type", "Tip"))
        } else if set.is_some() {
            format!("{} - {name}", building.name)
        } else {
            name.to_owned()
        }
    };
    if building.roof.sloped() {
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
    let (cut, seen) = (scale_for(&sections, paper), scale_for(&elevations, paper));
    all_heights(
        out,
        b,
        (building, built),
        (&sections, cut),
        (&elevations, seen),
    );
    roof_plan(out, plan, b, building);
    // The roof has a sheet of its own unless it fits beside a storey.
    let mut plans = plans;
    let all = sheets_of(&plans, plan_scale, paper);
    let mut roof = plans.split_off(building.storeys.len());
    let below = sheets_of(&plans, plan_scale, paper);
    if below == all {
        plans.append(&mut roof);
    }
    for (first, name, scale, drawings) in [
        (101, t("Floor plans", "Kat planları"), plan_scale, plans),
        (101 + below, t("Roof plan", "Çatı planı"), plan_scale, roof),
        (201, t("Sections", "Kesitler"), cut, sections),
        (301, t("Elevations", "Görünüşler"), seen, elevations),
    ] {
        // The smallest paper that takes no more sheets than the paper of the plans.
        let sizes: Vec<_> = drawings.iter().map(|d| d.on_paper(scale)).collect();
        let count = |paper| Some(arrange(&sizes, paper)?.last().map_or(0, |(n, _)| *n));
        let paper = (0..PAPERS.len())
            .map(Paper::of)
            .take_while(|p| p.width < paper.width)
            .find(|p| count(*p).is_some_and(|n| Some(n) <= count(paper)))
            .unwrap_or(paper);
        place(out, &prefix, (first, scale, paper), &named(name), &drawings);
    }
}

/// Puts drawings of one scale on as few sheets as they need, numbered from `first`.
pub(crate) fn place(
    out: &mut Vec<Step>,
    prefix: &str,
    (first, scale, paper): (usize, Mm, Paper),
    name: &str,
    drawings: &[Drawing],
) {
    let sizes: Vec<_> = drawings.iter().map(|d| d.on_paper(scale)).collect();
    // Nothing is larger than a sheet at the scale that was chosen for it.
    let places = arrange(&sizes, paper).unwrap_or_default();
    let mut made = None;
    for ((d, [w, h]), (n, [left, top])) in drawings.iter().zip(sizes).zip(places) {
        let (x, y) = (left + w / 2, top - (h - TITLE) / 2);
        let number = format!("{prefix}{}", first + n);
        let new = made != Some(n);
        if new {
            made = Some(n);
            out.push(
                Step::new(
                    "archbuilder.sheet.create",
                    json!({"number": number, "name": name, "paper": paper.name}),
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
                json!({"sheet": sheet, "kind": "north_arrow", "x": paper.width - 215, "y": 30}),
                json!({"sheet": sheet, "kind": "scale_bar", "x": paper.width - 310, "y": 30, "viewport": viewport}),
            ] {
                out.push(Step::new("archbuilder.sheet.place_item", item).optional());
            }
        }
    }
}

/// The step that lists rooms, doors and windows on sheets: of `building` alone, or of all.
pub(crate) fn schedule_step(
    text: impl Fn(&'static str, &'static str) -> &'static str,
    building: Option<(usize, &str)>,
    wanted: impl Fn(&str) -> bool,
) -> Step {
    let lists = [
        ("rooms", text("Room schedule", "Mahal listesi")),
        ("doors", text("Door schedule", "Kapı listesi")),
        ("windows", text("Window schedule", "Pencere listesi")),
    ];
    let name = text("Schedules", "Listeler");
    let lists: Vec<_> = lists
        .iter()
        .filter(|(category, _)| wanted(category))
        .map(|(category, title)| match building {
            Some((_, building)) => json!({
                "category": category,
                "name": format!("{title} - {building}"),
                "building": building,
            }),
            None => json!({"category": category, "name": title}),
        })
        .collect();
    let (prefix, sheet_name) = match building {
        Some((n, building)) => (format!("A{n}-"), format!("{building} - {name}")),
        None => ("A-".to_owned(), name.to_owned()),
    };
    Step::new(
        "archbuilder.schedule.place_all",
        json!({"lists": lists, "sheet_name": sheet_name, "prefix": prefix, "first": 601}),
    )
}
