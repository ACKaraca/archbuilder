//! A plan as a list of document commands.

use std::collections::BTreeMap;

use archbuilder_model::family::library;
use serde_json::{Map, Value, json};

use crate::brief::RoofKind;
use crate::furniture;
use crate::geom::{Mm, Rect, Side, meters, mm, square_meters};
use crate::names;
use crate::plan::{Balcony, BuildingPlan, Cell, Door, DoorKind, Plan, StoreyPlan, Use, bounds};
use crate::steps::{Step, level_of, plan_view, reference, type_of};
use crate::walls::{self, At, WallClass, WallRun};

/// The height of doors.
const DOOR_HEIGHT: Mm = 2100;
/// The type of the doors that withstand fire.
const FIRE_DOOR: &str = "door.fire";
/// The floor above and the lintel over a window.
const LINTEL: Mm = 300;
/// The width of the pier of a shop front under a wall of the storey above.
const PIER: Mm = 800;
/// The most between two lines of piers.
const PIERS: Mm = 7500;
/// The height of the walls around a flat roof, from its underside.
pub const PARAPET: Mm = 700;

/// The document the steps are for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// An empty document: the project is made first.
    NewProject,
    /// A new project without any element: its building and storeys are used.
    Untouched {
        /// The building.
        building: String,
        /// Its storeys from the ground up.
        storeys: Vec<String>,
    },
    /// A project with content: buildings are added.
    Existing {
        /// How many buildings it has.
        buildings: usize,
        /// Where the first new building stands, beside what is there.
        origin: [Mm; 2],
        /// Whether it has schedules.
        schedules: bool,
        /// The names of its storeys in small letters.
        storeys: Vec<String>,
    },
}

impl Target {
    /// What `snapshot` is.
    #[must_use]
    pub fn of(snapshot: &arc_doc::Snapshot) -> Self {
        use archbuilder_model::{spatial, types};
        if spatial::project(snapshot).is_none() {
            return Self::NewProject;
        }
        let buildings = spatial::buildings(snapshot);
        let empty = [
            types::WALL,
            types::FLOOR,
            types::ROOF,
            types::STAIR,
            types::ROOM,
        ]
        .iter()
        .all(|key| spatial::objects(snapshot, key).is_empty());
        match buildings.as_slice() {
            [building] if empty => Self::Untouched {
                building: building.id.to_string(),
                storeys: spatial::storeys(snapshot, building.id)
                    .iter()
                    .map(|s| s.storey.id.to_string())
                    .collect(),
            },
            _ => Self::Existing {
                buildings: buildings.len(),
                origin: beside(snapshot),
                schedules: !archbuilder_model::schedule::all(snapshot).is_empty(),
                storeys: buildings
                    .iter()
                    .flat_map(|b| spatial::storeys(snapshot, b.id))
                    .filter_map(|s| {
                        let name = types::text(&s.storey.values, types::storey::NAME)?;
                        Some(name.to_lowercase())
                    })
                    .collect(),
            },
        }
    }

    /// The names the runner must know before the first step.
    #[must_use]
    pub fn bound(&self) -> BTreeMap<String, String> {
        let mut bound = BTreeMap::new();
        if let Self::Untouched { building, storeys } = self {
            bound.insert("b0".to_owned(), building.clone());
            for (i, storey) in storeys.iter().enumerate() {
                bound.insert(storey_name(0, i), storey.clone());
            }
        }
        bound
    }
}

/// A point ten metres east of all walls and slabs, in line with the southernmost.
fn beside(snapshot: &arc_doc::Snapshot) -> [Mm; 2] {
    use archbuilder_model::{floor::Floor, spatial, types, wall::Wall};
    let (mut east, mut south) = (f64::NEG_INFINITY, f64::INFINITY);
    let walls = spatial::objects(snapshot, types::WALL);
    let walls = walls.iter().filter_map(|w| Wall::of(snapshot, w));
    let floors = spatial::objects(snapshot, types::FLOOR);
    let floors = floors
        .iter()
        .filter_map(|f| Floor::from_values(&f.values)?.boundary_in(snapshot));
    let corners = walls
        .flat_map(|w| w.plain_footprint())
        .chain(floors.flat_map(|b| b.loops.into_iter().flatten()));
    for corner in corners {
        (east, south) = (east.max(corner[0]), south.min(corner[1]));
    }
    if east.is_finite() && south.is_finite() {
        [mm(east) + 10_000, mm(south)]
    } else {
        [0, 0]
    }
}

/// The name steps give storey `k` of building `b`.
#[must_use]
pub fn storey_name(b: usize, k: usize) -> String {
    format!("b{b}.s{k}")
}

/// The name of the roof of a building.
#[must_use]
pub fn roof_name(b: usize) -> String {
    format!("b{b}.roof")
}

/// The name steps give wall `w` of a storey.
#[must_use]
pub fn wall_name(b: usize, k: usize, w: usize) -> String {
    format!("b{b}.s{k}.w{w}")
}

/// All steps that make `plan`, its drawings included.
#[must_use]
pub fn steps(plan: &Plan, target: &Target) -> Vec<Step> {
    let mut plan = plan.clone();
    let mut before = 0;
    if let Target::Existing {
        buildings, origin, ..
    } = target
    {
        before = *buildings;
        for (b, building) in plan.buildings.iter_mut().enumerate() {
            building.name = names::numbered(&building.name, before + b + 1);
            building.origin = [
                building.origin[0] + origin[0],
                building.origin[1] + origin[1],
            ];
        }
    }
    // Room 101 of one building is not room 101 of another.
    if before + plan.buildings.len() > 1 {
        for (b, building) in plan.buildings.iter_mut().enumerate() {
            let letter = letter(before + b);
            let cells = building.storeys.iter_mut().flat_map(|s| &mut s.cells);
            for cell in cells.filter(|c| !c.number.is_empty()) {
                cell.number.insert_str(0, &letter);
            }
        }
    }
    all(&plan, target)
}

/// The letter of building `index`: A to Z, then A1- to Z1- and so on.
fn letter(index: usize) -> String {
    let letter = char::from(b'A' + u8::try_from(index % 26).unwrap_or(0));
    match index / 26 {
        0 => letter.to_string(),
        round => format!("{letter}{round}-"),
    }
}

fn all(plan: &Plan, target: &Target) -> Vec<Step> {
    let mut out = Vec::new();
    let mut tags = Vec::new();
    let existing = match target {
        Target::NewProject => {
            let mut step = Step::new("archbuilder.project.new", json!({"name": plan.brief.name}))
                .bind("b0", "building");
            for i in 0..3 {
                step = step.bind(storey_name(0, i), &format!("storeys/{i}"));
            }
            step.initial = true;
            out.push(step);
            3
        }
        Target::Untouched { storeys, .. } => storeys.len(),
        Target::Existing { .. } => 0,
    };
    if !matches!(target, Target::Existing { .. }) {
        out.push(
            Step::new(
                "archbuilder.project.set_info",
                json!({"name": plan.brief.name, "issue_date": reference(TODAY)}),
            )
            .optional(),
        );
    }
    if plan.brief.furnished {
        out.push(families());
    }
    let mut doors = plan
        .buildings
        .iter()
        .flat_map(|b| &b.storeys)
        .flat_map(|s| &s.doors);
    if doors.any(|d| d.kind == DoorKind::Fire) {
        out.extend(fire_door(plan));
    }
    for (b, building) in plan.buildings.iter().enumerate() {
        let existing = if b == 0 { existing } else { 0 };
        let taken = match target {
            Target::Existing { storeys, .. } => storeys,
            _ => &Vec::new(),
        };
        Emitter {
            tags: &mut tags,
            plan,
            taken,
            building,
            b,
            out: &mut out,
            solid: Solid::default(),
        }
        .building(existing);
    }
    if let (Some(plot), Some(building), false) = (
        plan.plot,
        plan.buildings.first(),
        matches!(target, Target::Existing { .. }),
    ) {
        let corner = |x: Mm, y: Mm| building.place([x, y]);
        let points = [
            corner(plot.x0, plot.y0),
            corner(plot.x1, plot.y0),
            corner(plot.x1, plot.y1),
            corner(plot.x0, plot.y1),
        ];
        let line = Step::new(
            "archbuilder.property_line.create",
            json!({"points": points}),
        );
        out.push(line.optional());
    }
    out.extend(tags);
    let drawings = crate::docs::steps(plan, &out, target);
    out.extend(drawings);
    out
}

/// Stretches along a wall.
type Spans = Vec<(Mm, Mm)>;

/// The name of the day of the run, which the runner knows.
pub const TODAY: &str = "today";

/// Loads the furniture and keeps the first type of each family.
fn families() -> Step {
    let load = Step::new(
        "archbuilder.family.load_library",
        json!({ "families": furniture::FAMILIES }),
    );
    // The result lists the families in the order of the library.
    library::FAMILIES
        .iter()
        .filter(|f| furniture::FAMILIES.contains(&f.0))
        .enumerate()
        .fold(load, |step, (i, family)| {
            step.bind(family_name(family.0), &format!("families/{i}/types/0/id"))
        })
}

/// The type of the doors of protected stairs. Its frame is wider than that of the other types, so
/// no other door of its size gets it.
fn fire_door(plan: &Plan) -> [Step; 2] {
    let minutes = plan.fire_door_minutes;
    let name = plan.brief.text("Fire door", "Yangın kapısı");
    let unit = plan.brief.text("min", "dk");
    [
        Step::new(
            "archbuilder.type.duplicate",
            json!({"type": type_of("door.single"), "name": format!("{name} {minutes:.0} {unit}")}),
        )
        .bind(FIRE_DOOR, "type"),
        Step::new(
            "archbuilder.type.set",
            json!({
                "type": reference(FIRE_DOOR),
                "width": meters(crate::core::FIRE_DOOR),
                "height": meters(DOOR_HEIGHT),
                "frame_width": 0.06,
                "operation": "single_swing",
            }),
        ),
    ]
}

fn family_name(key: &str) -> String {
    format!("family.{key}")
}

struct Emitter<'a> {
    /// The tags of doors and windows, drawn after everything is built.
    tags: &'a mut Vec<Step>,
    plan: &'a Plan,
    /// The storey names of the project in small letters.
    taken: &'a [String],
    building: &'a BuildingPlan,
    b: usize,
    out: &'a mut Vec<Step>,
    solid: Solid,
}

/// Where the facades of the usual storey are closed, so that the openings of the other storeys
/// line up with it and the columns find a pier on all of them: whether the facade runs along y,
/// where it is, and the interval along it.
#[derive(Default)]
struct Solid {
    /// The storey itself.
    storey: usize,
    /// Everything between its openings.
    all: Vec<(bool, Mm, (Mm, Mm))>,
    /// The piers at its cross walls.
    piers: Vec<(bool, Mm, (Mm, Mm))>,
}

/// The walls of a storey and what is already taken on each of them.
struct Facades {
    runs: Vec<WallRun>,
    taken: Vec<Vec<(Mm, Mm)>>,
    doors: usize,
    windows: usize,
    /// Where room labels and marks stand.
    labels: Vec<Rect>,
}

impl Emitter<'_> {
    fn point(&self, p: [Mm; 2]) -> Value {
        json!(self.building.place(p))
    }

    fn points(&self, points: &[[Mm; 2]]) -> Value {
        points.iter().map(|p| self.point(*p)).collect()
    }

    fn storey(&self, k: usize) -> Value {
        reference(storey_name(self.b, k))
    }

    fn push(&mut self, command: &str, params: Value) {
        self.out.push(Step::new(command, params));
    }

    fn building(&mut self, existing: usize) {
        self.levels(existing);
        self.grids();
        self.settle();
        let storeys: Vec<Facades> = self
            .building
            .storeys
            .iter()
            .enumerate()
            .map(|(k, s)| self.walls(k, s))
            .collect();
        for (k, (storey, facades)) in self.building.storeys.iter().zip(storeys).enumerate() {
            self.openings(k, storey, facades);
        }
        for (k, storey) in self.building.storeys.iter().enumerate() {
            self.slab(k, storey, "floor.slab");
            for (i, balcony) in storey.balconies.iter().enumerate() {
                self.balcony(k, i, balcony);
            }
        }
        self.circulation();
        self.roof();
        for (k, storey) in self.building.storeys.iter().enumerate() {
            self.rooms(k, storey);
        }
        if self.plan.brief.furnished {
            for (k, storey) in self.building.storeys.iter().enumerate() {
                self.furniture(k, storey);
            }
        }
    }

    /// A floor over the whole storey, open at the court.
    fn slab(&mut self, k: usize, storey: &StoreyPlan, role: &str) {
        let loops = storey.outlines();
        let Some((outer, courts)) = loops.split_first() else {
            return;
        };
        let mut params = json!({
            "storey": self.storey(k),
            "points": self.points(outer),
            "type": type_of(role),
        });
        if let (false, Some(map)) = (courts.is_empty(), params.as_object_mut()) {
            let holes: Vec<Value> = courts.iter().map(|c| self.points(c)).collect();
            map.insert("holes".into(), json!(holes));
        }
        self.push("archbuilder.floor.create", params);
    }

    fn levels(&mut self, existing: usize) {
        let b = self.b;
        let id = reference(format!("b{b}"));
        let name = self.building.name.clone();
        let mut existing = existing;
        if existing == 0 {
            let step = Step::new(
                "archbuilder.building.add",
                json!({"name": name, "elevation": 0.0}),
            )
            .bind(format!("b{b}"), "building")
            .bind(storey_name(b, 0), "storey");
            self.out.push(step);
            existing = 1;
        } else {
            self.push(
                "archbuilder.building.rename",
                json!({"building": id, "name": name}),
            );
        }
        // The last level is the roof's.
        let levels = self.levels_of_plan();
        let count = levels.len();
        for k in (count..existing).rev() {
            self.push(
                "archbuilder.storey.delete",
                json!({"storey": self.storey(k)}),
            );
        }
        // Levels move from the top when they move up, so that none passes another.
        let kept: Vec<usize> = (0..count.min(existing)).collect();
        for &k in &kept {
            let Some((name, _)) = levels.get(k) else {
                continue;
            };
            self.push(
                "archbuilder.storey.rename",
                json!({"storey": self.storey(k), "name": name}),
            );
            self.out.push(
                Step::new(
                    "archbuilder.view.rename",
                    json!({"view": plan_view(storey_name(b, k)), "name": name}),
                )
                .optional(),
            );
        }
        let up = self
            .building
            .storeys
            .first()
            .is_some_and(|s| s.height >= 3000);
        let order: Vec<usize> = if up {
            kept.iter().rev().copied().collect()
        } else {
            kept
        };
        for k in order.into_iter().filter(|k| *k > 0) {
            if let Some((_, elevation)) = levels.get(k) {
                self.push(
                    "archbuilder.level.set_elevation",
                    json!({"level": self.storey(k), "elevation": meters(*elevation)}),
                );
            }
        }
        for (k, (name, elevation)) in levels.iter().enumerate().skip(existing) {
            let step = Step::new(
                "archbuilder.storey.add",
                json!({"building": id, "name": name, "elevation": meters(*elevation)}),
            )
            .bind(storey_name(b, k), "storey");
            self.out.push(step);
        }
    }

    /// The names and elevations of the storeys and of the roof.
    fn levels_of_plan(&self) -> Vec<(String, Mm)> {
        let mut levels: Vec<(String, Mm)> = self
            .building
            .storeys
            .iter()
            .map(|s| (s.name.clone(), s.elevation))
            .collect();
        let top = self.building.storeys.last();
        let top = top.map_or(0, |s| s.elevation + s.height);
        levels.push((names::roof(&self.plan.brief).to_owned(), top));
        // A name that the project has gets the building's name before it.
        for (name, _) in &mut levels {
            let plain = name.clone();
            let mut n = 1;
            while self.taken.contains(&name.to_lowercase()) {
                *name = if n == 1 {
                    format!("{} - {plain}", self.building.name)
                } else {
                    format!("{} {n} - {plain}", self.building.name)
                };
                n += 1;
            }
        }
        levels
    }

    fn grids(&mut self) {
        // The heads stand outside the dimensions.
        let past = crate::docs::grid_reach(self.building);
        let f = self.building.footprint;
        let id = reference(format!("b{}", self.b));
        let x = self.building.grid_x.iter().enumerate().map(|(i, &x)| {
            let label = (i + 1).to_string();
            (label, [x, f.y0 - past], [x, f.y1 + past])
        });
        let y = self.building.grid_y.iter().enumerate().map(|(i, &y)| {
            let letter = u8::try_from(i % 26).map_or('A', |i| char::from(b'A' + i));
            (letter.to_string(), [f.x0 - past, y], [f.x1 + past, y])
        });
        let lines: Vec<_> = x.chain(y).collect();
        for (label, start, end) in lines {
            self.push(
                "archbuilder.grid.create",
                json!({
                    "start": self.point(start),
                    "end": self.point(end),
                    "label": label,
                    "building": id,
                }),
            );
        }
    }

    fn walls(&mut self, k: usize, storey: &StoreyPlan) -> Facades {
        let runs = walls::walls(storey);
        for (w, run) in runs.iter().enumerate() {
            let (role, line) = match run.class {
                WallClass::Exterior => ("wall.exterior", "exterior"),
                WallClass::Party => ("wall.party", "center"),
                WallClass::Partition => ("wall.partition", "center"),
            };
            let params = json!({
                "start": self.point(run.start),
                "end": self.point(run.end),
                "storey": self.storey(k),
                "type": type_of(role),
                "location_line": line,
            });
            self.out.push(
                Step::new("archbuilder.wall.create", params).bind(wall_name(self.b, k, w), "wall"),
            );
        }
        let taken = vec![Vec::new(); runs.len()];
        Facades {
            runs,
            taken,
            doors: 0,
            windows: 0,
            labels: self.obstacles(k, storey),
        }
    }

    fn openings(&mut self, k: usize, storey: &StoreyPlan, mut f: Facades) -> Facades {
        let out = furniture::outward(storey);
        for (i, door) in storey.doors.iter().enumerate() {
            self.door(k, storey, &mut f, (door, out.contains(&i)));
        }
        for balcony in &storey.balconies {
            let door = walls::balcony_door(balcony);
            self.door(k, storey, &mut f, (&door, false));
        }
        for cell in &storey.cells {
            for side in Side::ALL {
                if self.building.blind.contains(&side) {
                    continue;
                }
                for part in walls::facade(storey, cell, side) {
                    self.windows(k, storey, &mut f, cell, side, part);
                }
            }
        }
        f
    }

    fn door(&mut self, k: usize, storey: &StoreyPlan, f: &mut Facades, (door, out): (&Door, bool)) {
        let Some((side, fixed, lo, hi)) = walls::door_edge(storey, door) else {
            return;
        };
        // Into the room, unless it has no place for the leaf; from outside, into the building, but a
        // wide exit opens the way people leave. The side on the left of the wall's direction is its
        // exterior.
        let inward = if (door.to.is_some() || door.kind == DoorKind::Double) && !out {
            side
        } else {
            side.opposite()
        };
        let command = if door.kind == DoorKind::Opening {
            "archbuilder.opening.place"
        } else {
            "archbuilder.door.place"
        };
        let edge = (side, fixed, lo, hi);
        let Some((wall, at, width)) = self.seat(k, (&f.runs, &f.taken), edge, door) else {
            return;
        };
        let Some(run) = f.runs.get(wall).copied() else {
            return;
        };
        let mut params = json!({
            "wall": reference(wall_name(self.b, k, wall)),
            "distance": meters(run.distance(at)),
            "width": meters(width),
            "height": meters(DOOR_HEIGHT),
        });
        if let Some(map) = params.as_object_mut() {
            door_leaf(map, &run, door.kind, inward, at, (lo, hi));
            if door.kind == DoorKind::Fire {
                // The type has the size; another size would give another type.
                map.retain(|key, _| !matches!(key.as_str(), "width" | "height" | "operation"));
                map.insert("type".into(), reference(FIRE_DOOR));
            }
        }
        let step = Step::new(command, params);
        if door.kind == DoorKind::Opening {
            self.out.push(step);
        } else {
            f.doors += 1;
            let letter = self.plan.brief.text("D", "K");
            let mark = format!("{letter}{}{:02}", k + 1, f.doors);
            let outer = door.to.is_none();
            let beside = if outer { side } else { side.opposite() };
            let place = (on(side, fixed, at), beside, outer);
            self.marked(k, &mut f.labels, step, &mark, place);
        }
        if let Some(t) = f.taken.get_mut(wall) {
            t.push((at - width / 2, at + width / 2));
        }
    }

    /// Settles where the facades are closed, from the storey in the middle, which is like most
    /// others.
    fn settle(&mut self) {
        let k = self.building.storeys.len() / 2;
        self.solid.storey = k;
        let Some(storey) = self.building.storeys.get(k).filter(|_| k > 0) else {
            return;
        };
        // Drawn twice for its openings only: as it likes, and with the piers for the columns.
        let (out, tags) = (self.out.len(), self.tags.len());
        let first = self.drawn(k, storey, (out, tags));
        self.solid.piers = piers(&first);
        let facades = self.drawn(k, storey, (out, tags));
        for (run, taken) in facades.runs.iter().zip(&facades.taken) {
            let (fixed, lo, hi) = run.span();
            let mut taken = taken.clone();
            taken.sort_unstable();
            self.solid.all.extend(
                walls::subtract((lo, hi), &taken)
                    .into_iter()
                    .filter(|(a, b)| b - a > 2 * walls::BETWEEN)
                    // What is placed beside keeps this much more.
                    .map(|(a, b)| (a + walls::BETWEEN, b - walls::BETWEEN))
                    .map(|part| (run.vertical(), fixed, part)),
            );
        }
    }

    /// The walls and openings of a storey, without their steps.
    fn drawn(&mut self, k: usize, storey: &StoreyPlan, (out, tags): (usize, usize)) -> Facades {
        let facades = self.walls(k, storey);
        let facades = self.openings(k, storey, facades);
        self.out.truncate(out);
        self.tags.truncate(tags);
        facades
    }

    /// What an opening on a facade line of storey `k` keeps clear of, the best choice first; the
    /// last one leaves room for the narrow side of a column only.
    fn closed(&self, k: usize, side: Side, fixed: Mm) -> [Vec<(Mm, Mm)>; 3] {
        let here = |list: &[(bool, Mm, (Mm, Mm))]| -> Vec<(Mm, Mm)> {
            list.iter()
                .filter(|p| p.0 == side.vertical() && p.1 == fixed)
                .map(|p| p.2)
                .collect()
        };
        let piers = here(&self.solid.piers);
        let narrow = piers.iter().map(|(a, b)| (a + PIER / 4, b - PIER / 4));
        let narrow = narrow.collect();
        let all = if k == self.solid.storey {
            piers.clone()
        } else {
            here(&self.solid.all)
        };
        [all, piers, narrow]
    }

    /// The wall, the middle and the width of a door, clear of what stands in the facade.
    fn seat(
        &self,
        k: usize,
        (runs, taken): (&[WallRun], &[Spans]),
        edge: (Side, Mm, Mm, Mm),
        door: &Door,
    ) -> Option<(usize, Mm, Mm)> {
        let closed = if door.to.is_none() {
            self.closed(k, edge.0, edge.1)
        } else {
            Default::default()
        };
        // A narrower door that lines up is worse than one of the size that is wanted.
        let seat = |least: Mm| {
            let closed = [&closed[0][..], &closed[1], &closed[2], &[]];
            closed.into_iter().find_map(|closed| {
                let taken: Vec<_> = taken.iter().map(|t| [&t[..], closed].concat()).collect();
                walls::seat(runs, &taken, edge, door).filter(|s| s.2 >= least)
            })
        };
        seat(door.width).or_else(|| seat(0))
    }

    /// The furniture of a storey, clear of the outer doors where the structure leaves them.
    fn pieces(&self, k: usize, storey: &StoreyPlan) -> Vec<furniture::Piece> {
        let runs = walls::walls(storey);
        let mut taken = vec![Vec::new(); runs.len()];
        let mut gates = Vec::new();
        let balconies: Vec<_> = storey.balconies.iter().map(walls::balcony_door).collect();
        let doors = storey.doors.iter().chain(&balconies);
        for door in doors.filter(|d| d.to.is_none()) {
            let Some(edge) = walls::door_edge(storey, door) else {
                continue;
            };
            let Some((wall, at, width)) = self.seat(k, (&runs, &taken), edge, door) else {
                continue;
            };
            if let Some(t) = taken.get_mut(wall) {
                t.push((at - width / 2, at + width / 2));
            }
            gates.push(furniture::gate(edge.0, edge.1, (at, width)));
        }
        furniture::pieces_clear(storey, &gates)
    }

    /// Adds a door or window at `point` with a mark, and the tag that shows it on the side
    /// `beside`, away from other labels. The middle of an `outer` opening has a dimension's line.
    fn marked(
        &mut self,
        k: usize,
        labels: &mut Vec<Rect>,
        mut step: Step,
        mark: &str,
        (point, beside, outer): ([Mm; 2], Side, bool),
    ) {
        if let Some(map) = step.params.as_object_mut() {
            map.insert("name".into(), json!(mark));
        }
        let name = format!("b{}.s{k}.{mark}", self.b);
        self.out.push(step.bind(name.clone(), "insert"));
        // In millimetres of paper times the scale: a mark of four signs is 7.5 by 3.
        let scale = crate::docs::plan_scale(self.building);
        let (away, along) = if beside.vertical() { (9, 4) } else { (7, 6) };
        let mut places = vec![(away, along), (away, -along), (away + 5, 0)];
        if !outer {
            places.insert(0, (away, 0));
            places.extend([(away + 5, along), (away + 5, -along), (away + 10, 0)]);
            places.extend([(away, 2 * along), (away, -2 * along), (away + 10, along)]);
        }
        let offset = |(away, along): (Mm, Mm)| match beside {
            Side::West => [-away * scale, along * scale],
            Side::East => [away * scale, along * scale],
            Side::South => [along * scale, -away * scale],
            Side::North => [along * scale, away * scale],
        };
        let space =
            |[dx, dy]: [Mm; 2]| around([point[0] + dx, point[1] + dy], [8 * scale, 7 * scale / 2]);
        let free = |o: &[Mm; 2]| labels.iter().all(|l| !l.overlaps(&space(*o)));
        let first = offset((away, if outer { along } else { 0 }));
        let chosen = places.into_iter().map(offset).find(free).unwrap_or(first);
        labels.push(space(chosen));
        let [cos, sin] = self.building.direction();
        let [dx, dy] = chosen.map(meters);
        self.tags.push(
            Step::new(
                "archbuilder.annotation.tag",
                json!({
                    "view": self.storey(k),
                    "element": reference(name),
                    "offset": [dx * cos - dy * sin, dx * sin + dy * cos],
                    "mark_only": true,
                }),
            )
            .optional(),
        );
    }

    /// What a mark on the plan keeps clear of: the labels of the rooms, the inner walls and the
    /// leaves of the doors.
    fn obstacles(&self, k: usize, storey: &StoreyPlan) -> Vec<Rect> {
        let mut out: Vec<Rect> = self.labels(k, storey).into_values().collect();
        for run in walls::walls(storey) {
            let half = match run.class {
                WallClass::Exterior => continue,
                WallClass::Party => walls::PARTY / 2,
                WallClass::Partition => walls::PARTITION / 2,
            };
            let [a, b] = [run.start, run.end];
            out.push(Rect::new(
                a[0].min(b[0]) - half,
                a[1].min(b[1]) - half,
                a[0].max(b[0]) + half,
                a[1].max(b[1]) + half,
            ));
        }
        out.extend(leaves(storey));
        out
    }

    /// The space the labels of the rooms take on the plan, by room: near the middle of the room,
    /// clear of the furniture, the doors, the flights of the stairs and the section lines.
    fn labels(&self, k: usize, storey: &StoreyPlan) -> BTreeMap<u32, Rect> {
        let scale = crate::docs::plan_scale(self.building);
        let mut taken = leaves(storey);
        if self.plan.brief.furnished {
            taken.extend(self.pieces(k, storey).iter().map(|p| p.rect));
        }
        for stair in self.building.stairs.iter().filter(|s| s.storey == k) {
            let long = (stair.risers / 2) * stair.tread;
            let toward = |axis: usize| (stair.to[axis] - stair.start[axis]).signum() * long;
            let [x, y] = stair.start;
            // Both flights, whichever side the second one is on.
            let wide = stair.width * 2 + 200;
            let (dx, dy) = (toward(0), toward(1));
            let (ax, ay) = if dx == 0 { (wide, 0) } else { (0, wide) };
            taken.push(Rect::new(x - ax, y - ay, x + dx + ax, y + dy + ay));
        }
        let [x, y] = crate::docs::cuts(self.building, self.b, self.out);
        let f = self.building.footprint;
        taken.push(Rect::new(x - scale, f.y0, x + scale, f.y1));
        taken.push(Rect::new(f.x0, y - scale, f.x1, y + scale));

        let mut out = BTreeMap::new();
        for cell in &storey.cells {
            if matches!(cell.use_, Use::Elevator | Use::AirShaft) || out.contains_key(&cell.room) {
                continue;
            }
            let largest = storey
                .cells
                .iter()
                .filter(|c| c.room == cell.room && c.use_ != Use::Stair)
                .max_by_key(|c| c.rect.area())
                .unwrap_or(cell);
            let room = walls::clear_rect(storey, largest);
            out.insert(cell.room, label(cell, &room, &taken, scale));
        }
        out
    }

    fn windows(
        &mut self,
        k: usize,
        storey: &StoreyPlan,
        f: &mut Facades,
        cell: &Cell,
        side: Side,
        (lo, hi): (Mm, Mm),
    ) {
        let clear = walls::clear_rect(storey, cell);
        let (_, clear_lo, clear_hi) = clear.side(side);
        let (lo, hi) = (lo.max(clear_lo), hi.min(clear_hi));
        let (fixed, _, _) = cell.rect.side(side);
        let front = storey.shop_front(cell, side);
        let mut door = false;
        let spec = if front {
            door = f.taken.iter().zip(&f.runs).any(|(taken, run)| {
                run.vertical() == side.vertical()
                    && run.span().0 == fixed
                    && taken.iter().any(|(a, b)| *a < hi && *b > lo)
            });
            shop_window(storey.height, hi - lo, door)
        } else {
            window_spec(cell, storey.height, side, hi - lo)
        };
        let Some(spec) = spec else {
            return;
        };
        let (height, sill) = (spec.height, spec.sill);
        let natural: Vec<(Mm, Mm)> = (0..spec.count)
            // Beside a shop door: in the widest part that is left.
            .map(|i| if door { (0, 1) } else { (i, spec.count) })
            .map(|(i, n)| (lo + (hi - lo) * i / n, lo + (hi - lo) * (i + 1) / n))
            .collect();
        let at = |(from, to): (Mm, Mm)| {
            if door {
                At::Middle
            } else {
                At::Near((from + to) / 2)
            }
        };
        let place = |f: &Facades, wall: usize, part: (Mm, Mm), width: Mm, closed: &[(Mm, Mm)]| {
            let taken = f.taken.get(wall).map_or(&[][..], Vec::as_slice);
            walls::place(
                &f.runs,
                wall,
                part,
                width,
                at(part),
                &[taken, closed].concat(),
            )
        };
        let on_line = |f: &Facades, (a, b)| walls::on_line(&f.runs, side.vertical(), fixed, a, b);
        // In line with the windows of the usual storey, or else between its piers, and there a
        // little narrower if need be. Beside its entrance a shop window is as wide as there is room.
        let [all, piers, narrow] = self.closed(k, side, fixed);
        let lined = !front
            && natural.iter().all(|p| {
                let mut walls = on_line(f, *p).into_iter();
                walls.any(|w| place(f, w, *p, spec.width, &all).is_some())
            });
        let (parts, closed) = if lined {
            (natural, all)
        } else if front {
            (natural, piers)
        } else {
            (between((lo, hi), &piers, spec.count, spec.width), piers)
        };
        let widths: Vec<Mm> = if front {
            let less = SHOP_WINDOWS.into_iter().filter(|w| *w <= spec.width);
            less.chain([900]).collect()
        } else {
            [6, 5, 4].map(|n| spec.width * n / 600 * 100).to_vec()
        };
        for part in parts {
            for wall in on_line(f, part) {
                // The glass of a shop door is light enough without a window before a column.
                let choices = [&closed[..], &narrow, &[]];
                let mut choices = choices.into_iter().take(if door { 2 } else { 3 });
                let seat = choices.find_map(|closed| {
                    let mut widths = widths.iter();
                    widths.find_map(|w| Some((*w, place(f, wall, part, *w, closed)?)))
                });
                let Some((width, at)) = seat else {
                    continue;
                };
                let Some(run) = f.runs.get(wall).copied() else {
                    continue;
                };
                let step = Step::new(
                    "archbuilder.window.place",
                    json!({
                        "wall": reference(wall_name(self.b, k, wall)),
                        "distance": meters(run.distance(at)),
                        "width": meters(width),
                        "height": meters(height),
                        "sill": meters(sill),
                        "operation": spec.operation,
                    }),
                );
                f.windows += 1;
                let letter = self.plan.brief.text("W", "P");
                let mark = format!("{letter}{}{:02}", k + 1, f.windows);
                let point = on(side, fixed, at);
                self.marked(k, &mut f.labels, step, &mark, (point, side, true));
                if let Some(t) = f.taken.get_mut(wall) {
                    t.push((at - width / 2, at + width / 2));
                }
                break;
            }
        }
    }

    fn balcony(&mut self, k: usize, i: usize, balcony: &Balcony) {
        let r = balcony.rect;
        self.push(
            "archbuilder.floor.create",
            json!({
                "storey": self.storey(k),
                "points": self.points(&[[r.x0, r.y0], [r.x1, r.y0], [r.x1, r.y1], [r.x0, r.y1]]),
                "type": type_of("floor.plain"),
                "name": self.plan.brief.text("Balcony", "Balkon").to_owned() + &format!(" {k}.{}", i + 1),
            }),
        );
        // The rail stands inside the edge, on the three sides away from the facade.
        let e = 60;
        let (x0, y0, x1, y1) = (r.x0 + e, r.y0 + e, r.x1 - e, r.y1 - e);
        let path = match balcony.side {
            Side::South => [[r.x0 + e, r.y1], [x0, y0], [x1, y0], [r.x1 - e, r.y1]],
            Side::North => [[x0, r.y0], [x0, y1], [x1, y1], [x1, r.y0]],
            Side::West => [[r.x1, y0], [x0, y0], [x0, y1], [r.x1, y1]],
            Side::East => [[r.x0, y0], [x1, y0], [x1, y1], [r.x0, y1]],
        };
        self.railing(k, &path);
    }

    /// A railing on the project's guard rail type, which the first one makes.
    fn railing(&mut self, k: usize, path: &[[Mm; 2]]) {
        const TYPE: &str = "railing.guard";
        let defined = self
            .out
            .iter()
            .any(|s| s.bind.iter().any(|(name, _)| name == TYPE));
        if !defined {
            self.out.push(
                Step::new(
                    "archbuilder.railing_type.define",
                    json!({
                        "name": self.plan.brief.text("Guard rail 1100", "Korkuluk 1100"),
                        "height": 1.1,
                    }),
                )
                .bind(TYPE, "type"),
            );
        }
        self.push(
            "archbuilder.railing.create",
            json!({
                "storey": self.storey(k),
                "points": self.points(path),
                "railing_type": reference(TYPE),
            }),
        );
    }

    fn circulation(&mut self) {
        let last = self.building.storeys.len().saturating_sub(1);
        for stair in &self.building.stairs {
            let Some(storey) = self.building.storeys.get(stair.storey) else {
                continue;
            };
            // Rounded up to a tenth of a millimetre, so that the count stays the planned one.
            let riser = (storey.height * 10 + stair.risers - 1) / stair.risers.max(1);
            self.push(
                "archbuilder.stair.create",
                json!({
                    "storey": self.storey(stair.storey),
                    "start": self.point(stair.start),
                    "to": self.point(stair.to),
                    "shape": "u_turn",
                    "turn": if stair.turn_left { "left" } else { "right" },
                    "width": meters(stair.width),
                    "tread": meters(stair.tread),
                    "max_riser": meters(riser) / 10.0,
                }),
            );
            if stair.storey + 1 == last {
                // The hole above the first flight of the last stair stays open.
                let ahead = [0, 1].map(|i| (stair.to[i] - stair.start[i]).signum());
                // Across the flight, toward the second one.
                let across = if stair.turn_left {
                    [-ahead[1], ahead[0]]
                } else {
                    [ahead[1], -ahead[0]]
                };
                let half = stair.width / 2 + 50;
                let at = |way: Mm| {
                    [0, 1].map(|i| stair.start[i] - 40 * ahead[i] + way * half * across[i])
                };
                self.railing(last, &[at(-1), at(1)]);
            }
        }
        for elevator in &self.building.elevators {
            self.push(
                "archbuilder.elevator.create",
                json!({
                    "storey": self.storey(0),
                    "center": self.point(elevator.center),
                    "to": self.point(elevator.to),
                    "car_width": meters(elevator.car[0]),
                    "car_depth": meters(elevator.car[1]),
                    "door_width": meters(elevator.door),
                    "top_level": level_of(storey_name(self.b, last)),
                }),
            );
        }
        if last > 0 {
            for r in &self.building.shafts {
                self.push(
                    "archbuilder.shaft.create",
                    json!({
                        "storey": self.storey(0),
                        "points": self.points(&[[r.x0, r.y0], [r.x1, r.y0], [r.x1, r.y1], [r.x0, r.y1]]),
                        "top_level": level_of(storey_name(self.b, last)),
                    }),
                );
            }
        }
    }

    fn roof(&mut self) {
        let Some(top) = self.building.storeys.last() else {
            return;
        };
        let k = self.building.storeys.len();
        if self.building.roof.sloped() {
            // A slab over the last storey, and the roof on it.
            self.slab(k, top, "floor.plain");
            let outline = top.outline();
            for (i, (points, seams)) in match self.building.court {
                Some(court) => halves(self.building.footprint, court),
                None => vec![(outline.clone(), Vec::new())],
            }
            .iter()
            .enumerate()
            {
                // Nothing reaches over the border: the wall there goes up to the roof.
                let borders = self.borders(points);
                let ends = if !borders.is_empty() {
                    borders.clone()
                } else if self.building.roof == RoofKind::Gable && seams.is_empty() {
                    wing_ends(points)
                } else {
                    Vec::new()
                };
                let gables: Vec<usize> = seams.iter().chain(&ends).copied().collect();
                let flush: Vec<usize> = seams.iter().chain(&borders).copied().collect();
                self.roof_over(k, i, points, (&gables, &flush), RoofKind::Pitched);
                for end in ends {
                    self.gable(k, i, points, end);
                }
            }
            return;
        }
        // Low walls around the roof, clockwise so that their outer face is outside, and the
        // roof between them with the least slope the model has.
        for outline in top.outlines() {
            for (i, end) in outline.iter().enumerate() {
                let Some(start) = outline.get((i + 1) % outline.len()) else {
                    continue;
                };
                self.push(
                    "archbuilder.wall.create",
                    json!({
                        "start": self.point(*start),
                        "end": self.point(*end),
                        "storey": self.storey(k),
                        "type": type_of("wall.exterior"),
                        "location_line": "exterior",
                        "height": meters(PARAPET),
                    }),
                );
            }
        }
        for (i, (points, gables)) in falls(&top.outlines(), walls::EXTERIOR).iter().enumerate() {
            self.roof_over(k, i, points, (gables, &[]), RoofKind::Flat);
        }
    }

    /// The edges of an outline at the sides where a neighbour's building stands.
    fn borders(&self, points: &[[Mm; 2]]) -> Vec<usize> {
        let f = self.building.footprint;
        let at = |p: [Mm; 2]| {
            self.building.blind.iter().any(|side| match side {
                Side::West => p[0] == f.x0,
                Side::East => p[0] == f.x1,
                Side::South => p[1] == f.y0,
                Side::North => p[1] == f.y1,
            })
        };
        let next = points.iter().cycle().skip(1);
        let edges = points.iter().zip(next).enumerate();
        edges
            .filter(|(_, (a, b))| at(**a) && at(**b) && a[0] == b[0])
            .map(|(i, _)| i)
            .collect()
    }

    /// Takes the wall of the top storey at the end of a wing up to the roof.
    fn gable(&mut self, k: usize, i: usize, points: &[[Mm; 2]], edge: usize) {
        let ends = points.get(edge).zip(points.get((edge + 1) % points.len()));
        let below = k.checked_sub(1);
        let storey = below.and_then(|k| self.building.storeys.get(k));
        let (Some((a, b)), Some(below), Some(storey)) = (ends, below, storey) else {
            return;
        };
        let on = |p: [Mm; 2]| (0..2).all(|x| p[x] >= a[x].min(b[x]) && p[x] <= a[x].max(b[x]));
        let walls: Vec<_> = walls::walls(storey)
            .iter()
            .enumerate()
            .filter(|(_, r)| r.class == WallClass::Exterior && on(r.start) && on(r.end))
            .map(|(w, _)| reference(wall_name(self.b, below, w)))
            .collect();
        self.push(
            "archbuilder.wall.attach_top",
            json!({"walls": walls, "target": reference(self.roof_ref(i))}),
        );
    }

    /// The name of the roof `i` of the building.
    fn roof_ref(&self, i: usize) -> String {
        match i {
            0 => roof_name(self.b),
            _ => format!("{}.{i}", roof_name(self.b)),
        }
    }

    /// A roof over `points`; the edges `gables` have no slope, and at `seams` it meets another
    /// one.
    fn roof_over(
        &mut self,
        k: usize,
        i: usize,
        points: &[[Mm; 2]],
        (gables, seams): (&[usize], &[usize]),
        kind: RoofKind,
    ) {
        let (slope, overhang, role) = match kind {
            RoofKind::Pitched | RoofKind::Gable => ("25 deg", 0.5, "roof.pitched"),
            RoofKind::Flat => ("1 deg", 0.0, "roof.flat"),
        };
        let name = self.roof_ref(i);
        let mut params = json!({
            "storey": self.storey(k),
            "points": self.points(points),
            "slope": slope,
            "overhang": overhang,
            "base_offset": 0.0,
            "type": type_of(role),
        });
        if let (false, Some(map)) = (gables.is_empty(), params.as_object_mut()) {
            map.insert("gables".into(), json!(gables));
        }
        let step = Step::new("archbuilder.roof.create", params);
        self.out.push(step.bind(name.clone(), "roof"));
        if !seams.is_empty() {
            self.push(
                "archbuilder.roof.set_edge",
                json!({"roof": reference(name), "edges": seams, "overhang": 0.0}),
            );
        }
    }

    fn furniture(&mut self, k: usize, storey: &StoreyPlan) {
        let turn = f64::from(self.building.turn).to_radians();
        for piece in self.pieces(k, storey) {
            let quarter = std::f64::consts::FRAC_PI_2;
            self.push(
                "archbuilder.component.place",
                json!({
                    "storey": self.storey(k),
                    "type": reference(family_name(piece.family)),
                    "point": self.point(piece.at),
                    "rotation": f64::from(piece.turns) * quarter + turn,
                }),
            );
        }
    }

    fn rooms(&mut self, k: usize, storey: &StoreyPlan) {
        let labels = self.labels(k, storey);
        let mut done: Vec<u32> = Vec::new();
        for cell in &storey.cells {
            if done.contains(&cell.room) || matches!(cell.use_, Use::Elevator | Use::AirShaft) {
                continue;
            }
            done.push(cell.room);
            let at = labels
                .get(&cell.room)
                .map_or(cell.rect.center(), Rect::center);
            let mut params = json!({
                "storey": self.storey(k),
                "points": [self.point(at)],
                "name": cell.name,
                "number": cell.number,
            });
            if let (Some(unit), true, Some(map)) =
                (cell.unit, self.plan.brief.units > 1, params.as_object_mut())
            {
                let mut cells = storey.cells.iter();
                let shop = cells.find(|c| c.unit == Some(unit) && c.use_ == Use::Shop);
                let label = self.plan.brief.text("Apartment", "Daire");
                let label = shop.map_or_else(
                    || names::numbered(label, unit as usize + 1),
                    |shop| shop.name.clone(),
                );
                map.insert("department".into(), json!(label));
            }
            self.push("archbuilder.room.place", params);
        }
    }
}

/// A point at `at` along the side `side` of a cell, which lies at `fixed`.
fn on(side: Side, fixed: Mm, at: Mm) -> [Mm; 2] {
    if side.vertical() {
        [fixed, at]
    } else {
        [at, fixed]
    }
}

/// A rectangle of the size `size` around `center`.
fn around(center: [Mm; 2], size: [Mm; 2]) -> Rect {
    Rect::new(
        center[0] - size[0] / 2,
        center[1] - size[1] / 2,
        center[0] + size[0] / 2,
        center[1] + size[1] / 2,
    )
}

/// The size of a room on paper in square millimetres below which its area is left out, like
/// [`archbuilder_model::room_labels::SMALL`].
const SMALL: Mm = 500;

/// Where the label of a room goes in `room`: the clear place nearest to the middle, or the one
/// that covers least.
fn label(cell: &Cell, room: &Rect, taken: &[Rect], scale: Mm) -> Rect {
    let wide = |chars: usize| Mm::try_from(chars).unwrap_or(20) * 3 * scale / 2;
    let (name, number) = (cell.name.chars().count(), cell.number.chars().count());
    let mut size = [wide((name + number + 2).max(8)), 8 * scale];
    if room.area() / (scale * scale) < SMALL {
        let word = cell.name.split_whitespace().map(|w| w.chars().count());
        let longest = word.max().unwrap_or(0).max(number + 1);
        size = [wide(longest).min(room.width()), 8 * scale];
    } else if size[0] > room.width() {
        // The number is on a line of its own, and in a very narrow room it is alone.
        let longest = name.max(number).max(8);
        size = [wide(longest).min(room.width()), 11 * scale];
    }
    let near: Vec<&Rect> = taken.iter().filter(|t| t.overlaps(room)).collect();
    let covered = |r: &Rect| -> Mm {
        let part = |t: &&Rect| {
            let x = r.x1.min(t.x1) - r.x0.max(t.x0);
            let y = r.y1.min(t.y1) - r.y0.max(t.y0);
            x.max(0) * y.max(0)
        };
        near.iter().map(part).sum()
    };
    let [cx, cy] = room.center();
    let spare = [
        (room.width() - size[0]).max(0) / 2,
        (room.depth() - size[1]).max(0) / 2,
    ];
    let steps = |spare: Mm| (-10..=10).map(move |i| spare * i / 10);
    let mut best = around([cx, cy], size);
    let mut least = (covered(&best), 0);
    for dx in steps(spare[0]) {
        for dy in steps(spare[1]) {
            let place = around([cx + dx, cy + dy], size);
            let cost = (covered(&place), dx.abs() + dy.abs());
            if cost < least {
                (best, least) = (place, cost);
            }
        }
    }
    best
}

/// The rectangles the leaves of the inner doors move in.
fn leaves(storey: &StoreyPlan) -> Vec<Rect> {
    let mut out = Vec::new();
    let outward = furniture::outward(storey);
    for (i, door) in storey.doors.iter().enumerate() {
        let swings = matches!(
            door.kind,
            DoorKind::Single | DoorKind::Fire | DoorKind::Double
        );
        if door.to.is_none() || !swings {
            continue;
        }
        let Some((side, fixed, lo, hi)) = walls::door_edge(storey, door) else {
            continue;
        };
        let Some((_, at, width)) =
            walls::seat(&walls::walls(storey), &[], (side, fixed, lo, hi), door)
        else {
            continue;
        };
        let leaf = if door.kind == DoorKind::Double {
            width / 2
        } else {
            width
        };
        let middle = on(side, fixed, at);
        let size = if side.vertical() {
            [leaf, width]
        } else {
            [width, leaf]
        };
        let into = if outward.contains(&i) {
            side.opposite()
        } else {
            side
        };
        let toward = match into {
            Side::West => [-leaf / 2, 0],
            Side::East => [leaf / 2, 0],
            Side::South => [0, -leaf / 2],
            Side::North => [0, leaf / 2],
        };
        out.push(around([middle[0] + toward[0], middle[1] + toward[1]], size));
    }
    out
}

/// How a door's leaf opens: into `inward`, with the hinge at the nearer corner.
fn door_leaf(
    map: &mut Map<String, Value>,
    run: &WallRun,
    kind: DoorKind,
    inward: Side,
    at: Mm,
    (lo, hi): (Mm, Mm),
) {
    let operation = match kind {
        DoorKind::Opening => return,
        DoorKind::Single | DoorKind::Fire => "single_swing",
        DoorKind::Double => "double_swing",
        DoorKind::Sliding => "sliding",
    };
    map.insert("operation".into(), json!(operation));
    if kind == DoorKind::Sliding {
        return;
    }
    let forward = if run.vertical() {
        run.end[1] > run.start[1]
    } else {
        run.end[0] > run.start[0]
    };
    let left = match (run.vertical(), forward) {
        (true, true) => Side::West,
        (true, false) => Side::East,
        (false, true) => Side::North,
        (false, false) => Side::South,
    };
    map.insert("flip_facing".into(), json!(left != inward));
    let near_low = at - lo < hi - at;
    map.insert("flip_hand".into(), json!(near_low != forward));
}

/// The windows of one stretch of facade.
struct WindowSpec {
    count: Mm,
    width: Mm,
    height: Mm,
    sill: Mm,
    operation: &'static str,
}

/// The widths of shop windows.
const SHOP_WINDOWS: [Mm; 7] = [3000, 2700, 2400, 2100, 1800, 1500, 1200];

/// The windows of a shop toward the street, from a low sill to under the ceiling: between the
/// doors where there is a `door`, else as wide as can be.
fn shop_window(storey: Mm, length: Mm, door: bool) -> Option<WindowSpec> {
    let sill = 300;
    let count = ((length + 1600) / 3300).max(1 + Mm::from(door));
    let most = if door {
        length - 2200
    } else {
        length / count - 200
    };
    Some(WindowSpec {
        count,
        width: SHOP_WINDOWS.into_iter().find(|w| *w <= most)?,
        height: storey - LINTEL - sill,
        sill,
        operation: "fixed",
    })
}

/// The piers of the facades: at their cross walls, and on lines for columns through the whole
/// building, which run where most facades have a cross wall anyway and no inner door is.
fn piers(f: &Facades) -> Vec<(bool, Mm, (Mm, Mm))> {
    let around = |v: Mm| (v - PIER / 2, v + PIER / 2);
    let mut out = Vec::new();
    for vertical in [false, true] {
        let mut facades: Vec<((Mm, Mm, Mm), Vec<Mm>)> = Vec::new();
        let mut doors: Vec<(Mm, Mm)> = Vec::new();
        for (i, run) in f.runs.iter().enumerate() {
            if run.vertical() != vertical {
                continue;
            }
            if run.class != WallClass::Exterior {
                doors.extend(f.taken.get(i).into_iter().flatten());
                continue;
            }
            let (fixed, lo, hi) = run.span();
            let walls = walls::subtract((lo, hi), &walls::free_intervals(&f.runs, i));
            let walls = walls.iter().map(|(a, b)| Mm::midpoint(*a, *b)).collect();
            facades.push(((fixed, lo, hi), walls));
        }
        let from = facades.iter().map(|f| f.0.1).min().unwrap_or(0);
        let to = facades.iter().map(|f| f.0.2).max().unwrap_or(0);
        // The rows of columns of a wing that runs the other way end here.
        let long: Vec<Mm> = f
            .runs
            .iter()
            .filter(|r| r.vertical() != vertical && r.span().2 - r.span().1 >= 5000)
            .map(|r| r.span().0)
            .collect();
        let mut at: Vec<Mm> = facades.iter().flat_map(|f| f.1.iter().copied()).collect();
        at.extend(&long);
        at.extend((from..to).step_by(300));
        at.retain(|v| *v > from + 1000 && *v < to - 1000);
        at.extend([from, to]);
        at.sort_unstable();
        at.dedup();
        // In squares of a tenth of a meter: how far the bays are from the best one, and what a
        // pier costs that has no wall behind it, most where it leaves little beside it.
        let cost = |v: Mm| -> Mm {
            let beside = facades.iter().filter(|f| f.0.1 < v && v < f.0.2);
            let facade = beside.map(|f| {
                let apart = f.1.iter().map(|w| (w - v).abs()).min().unwrap_or(Mm::MAX);
                match apart {
                    0..=100 => 0,
                    101..=1700 => 800,
                    _ => 300,
                }
            });
            let near = |d: &&(Mm, Mm)| d.0 - 350 < v && d.1 + 350 > v;
            let doors: Mm = doors.iter().filter(near).map(|_| 300).sum();
            let row = if long.contains(&v) { 400 } else { 0 };
            facade.sum::<Mm>() + doors + 200 - row
        };
        let mut ways: Vec<(Mm, usize)> = vec![(0, 0)];
        for &v in at.iter().skip(1) {
            let step = |(k, way): (usize, &(Mm, usize))| {
                let bay = (v - at[k]) / 100;
                let over = if bay > PIERS / 100 { 100_000 } else { 0 };
                (way.0 + (bay - 55).pow(2) + over + cost(v), k)
            };
            ways.extend(ways.iter().enumerate().map(step).min());
        }
        let mut lines = vec![from, to];
        let mut k = at.len() - 1;
        while k > 0 {
            k = ways[k].1;
            lines.push(at[k]);
        }
        for ((fixed, lo, hi), walls) in facades {
            let lines = lines.iter().filter(|v| **v >= lo && **v <= hi);
            out.extend(
                walls
                    .iter()
                    .chain([&lo, &hi])
                    .chain(lines)
                    .map(|v| (vertical, fixed, around(*v))),
            );
        }
    }
    out
}

/// The parts of a facade between `piers` for `count` windows of `width`, as even as may be.
fn between((lo, hi): (Mm, Mm), piers: &[(Mm, Mm)], count: Mm, width: Mm) -> Vec<(Mm, Mm)> {
    let mut piers = piers.to_vec();
    piers.sort_unstable();
    let free = walls::subtract((lo, hi), &piers);
    let mut counts = vec![0; free.len()];
    for _ in 0..count {
        // Even a room between two piers gets one, though narrower.
        let best = (0..free.len())
            .map(|i| ((free[i].1 - free[i].0) / (counts[i] + 1), i))
            .filter(|(each, i)| *each >= width + 200 || counts[*i] == 0 && *each >= 800)
            .max();
        if let Some((_, i)) = best {
            counts[i] += 1;
        }
    }
    free.iter()
        .zip(counts)
        .flat_map(|((a, b), n)| {
            (0..n).map(move |i| (a + (b - a) * i / n, a + (b - a) * (i + 1) / n))
        })
        .collect()
}

/// Windows by the use of the room and the clear length of the facade; `None` for a room or a
/// length without one.
fn window_spec(cell: &Cell, storey: Mm, side: Side, length: Mm) -> Option<WindowSpec> {
    let head = storey - LINTEL;
    // A study in a dwelling has the windows of a bedroom.
    let use_ = if cell.unit.is_some() && cell.use_ == Use::Office {
        Use::Bedroom
    } else {
        cell.use_
    };
    let widest = |most: Mm| -> Option<Mm> {
        [2100, 1800, 1500, 1200, 900, 600]
            .into_iter()
            .find(|w| *w <= most && *w + 200 <= length)
    };
    let (every, most, height, sill) = match use_ {
        Use::Elevator | Use::Services | Use::FireLobby | Use::AirShaft => return None,
        Use::Bath | Use::Wc | Use::Storage | Use::Archive | Use::Technical => {
            let height = 600.min(head - 1500);
            return (length >= 800 && height >= 300).then_some(WindowSpec {
                count: 1.max(length / 3000),
                width: 600,
                height,
                sill: 1500,
                operation: "awning",
            });
        }
        Use::Stair => (4000, 1200, 700, 1900),
        Use::Kitchen => (4500, 1500, 1200, 1100),
        Use::Hall | Use::Corridor => (4000, 1200, 1500, 900),
        Use::Living => (3600, 2100, 1500, 900),
        Use::Bedroom | Use::GuestRoom => (4200, 1500, 1500, 900),
        _ => (2700, 1800, 1800, 900),
    };
    let height = height.min(head - sill);
    if height < 300 {
        return None;
    }
    let count = ((length + every / 2) / every).max(1);
    // The short second facade of a corner room gets a smaller window.
    let second = matches!(use_, Use::Bedroom | Use::Living) && side.vertical();
    let most = (length / count - 600).min(if second { 1200 } else { most });
    let width = widest(most)?;
    // Enough light: about a tenth of the floor from one side, else a second window.
    let glass = square_meters(count * width * height);
    let enough = square_meters(cell.rect.area()) / 14.0;
    let count = if glass < enough && length / (count + 1) >= width + 500 && !second {
        count + 1
    } else {
        count
    };
    Some(WindowSpec {
        count,
        width,
        height,
        sill,
        operation: if width > 1500 { "sliding" } else { "casement" },
    })
}

/// The outlines of the flat roofs between the low walls around `loops`, with the edges that have no
/// slope; the walls take `by` of each side. Around a court every wing falls to its outer edge, and the wings meet in the diagonals:
/// roofs with so little slope toward both sides of a court cannot be made.
pub(crate) fn falls(loops: &[Vec<[Mm; 2]>], by: Mm) -> Vec<(Vec<[Mm; 2]>, Vec<usize>)> {
    let Some(outline) = loops.first() else {
        return Vec::new();
    };
    let whole = vec![(inset(outline, by), Vec::new())];
    let Some(f) = bounds(outline) else {
        return whole;
    };
    // The court is a loop of its own, or a notch between two corners of the building.
    let corner = |p: &&[Mm; 2]| (p[0] == f.x0 || p[0] == f.x1) && (p[1] == f.y0 || p[1] == f.y1);
    let notch: Vec<[Mm; 2]> = outline.iter().filter(|p| !corner(p)).copied().collect();
    let four = outline.len() - notch.len() == 4 && notch.len() == 4;
    let court = match loops.get(1) {
        Some(court) => bounds(court),
        None => bounds(&notch).filter(|_| four),
    };
    let Some(c) = court else { return whole };
    let f = Rect::new(f.x0 + by, f.y0 + by, f.x1 - by, f.y1 - by);
    // At the open side the court ends with the wings.
    let c = Rect::new(
        (c.x0 - by).max(f.x0),
        (c.y0 - by).max(f.y0),
        (c.x1 + by).min(f.x1),
        (c.y1 + by).min(f.y1),
    );
    let wing = |outer: [[Mm; 2]; 2], inner: [[Mm; 2]; 2]| {
        let [a, b] = outer;
        let [d, e] = inner;
        vec![a, b, e, d]
    };
    let mut out = Vec::new();
    for (open, outer, inner) in [
        (
            c.y0 == f.y0,
            [[f.x0, f.y0], [f.x1, f.y0]],
            [[c.x0, c.y0], [c.x1, c.y0]],
        ),
        (
            c.x1 == f.x1,
            [[f.x1, f.y0], [f.x1, f.y1]],
            [[c.x1, c.y0], [c.x1, c.y1]],
        ),
        (
            c.y1 == f.y1,
            [[f.x1, f.y1], [f.x0, f.y1]],
            [[c.x1, c.y1], [c.x0, c.y1]],
        ),
        (
            c.x0 == f.x0,
            [[f.x0, f.y1], [f.x0, f.y0]],
            [[c.x0, c.y1], [c.x0, c.y0]],
        ),
    ] {
        if !open {
            out.push((wing(outer, inner), vec![1, 2, 3]));
        }
    }
    out
}

/// The edges of a counter-clockwise outline that are the ends of wings: the short sides of a bar,
/// else those between two corners outward of which one is beside a corner inward.
fn wing_ends(points: &[[Mm; 2]]) -> Vec<usize> {
    let n = points.len();
    let at = |i: usize| points.get(i % n).copied().unwrap_or_default();
    let inward = |i: usize| {
        let (a, b, c) = (at(i + n - 1), at(i), at(i + 1));
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) < 0
    };
    let length = |i: usize| (at(i + 1)[0] - at(i)[0]).abs() + (at(i + 1)[1] - at(i)[1]).abs();
    let outward = (0..n).filter(|i| !inward(*i) && !inward(i + 1));
    if (0..n).any(inward) {
        outward
            .filter(|i| inward(i + n - 1) || inward(i + 2))
            .collect()
    } else {
        outward.filter(|i| length(*i) < length(i + 1)).collect()
    }
}

/// The outlines of the hip roofs of a ring `f` around the court `c` with the edges at which they
/// meet: a roof has no hole, so it is made in two halves.
pub(crate) fn halves(f: Rect, c: Rect) -> Vec<(Vec<[Mm; 2]>, Vec<usize>)> {
    let m = Mm::midpoint(c.y0, c.y1);
    let south = vec![
        [f.x0, f.y0],
        [f.x1, f.y0],
        [f.x1, m],
        [c.x1, m],
        [c.x1, c.y0],
        [c.x0, c.y0],
        [c.x0, m],
        [f.x0, m],
    ];
    let north = vec![
        [f.x1, f.y1],
        [f.x0, f.y1],
        [f.x0, m],
        [c.x0, m],
        [c.x0, c.y1],
        [c.x1, c.y1],
        [c.x1, m],
        [f.x1, m],
    ];
    vec![(south, vec![2, 6]), (north, vec![2, 6])]
}

/// A counter-clockwise outline of axis-parallel edges moved inward by `by`.
#[must_use]
pub fn inset(points: &[[Mm; 2]], by: Mm) -> Vec<[Mm; 2]> {
    let n = points.len();
    let shift = |a: [Mm; 2], b: [Mm; 2]| {
        // The inside is on the left of a counter-clockwise edge.
        let (dx, dy) = ((b[0] - a[0]).signum(), (b[1] - a[1]).signum());
        [-dy * by, dx * by]
    };
    (0..n)
        .filter_map(|i| {
            let before = points.get((i + n - 1) % n)?;
            let p = points.get(i)?;
            let after = points.get((i + 1) % n)?;
            let (s, t) = (shift(*before, *p), shift(*p, *after));
            Some([p[0] + s[0] + t[0], p[1] + s[1] + t[1]])
        })
        .collect()
}

/// The rectangle around everything a building has on the ground, on the site.
#[must_use]
pub fn site_rect(building: &BuildingPlan) -> Rect {
    let corners = building.corners();
    let end = |axis: usize, pick: fn(f64, f64) -> f64| {
        let all = corners.iter().map(|c| c[axis]);
        mm(all.reduce(pick).unwrap_or(0.0))
    };
    Rect::new(
        end(0, f64::min),
        end(1, f64::min),
        end(0, f64::max),
        end(1, f64::max),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inset_outline_keeps_its_corners() {
        let l = [[0, 0], [100, 0], [100, 40], [40, 40], [40, 100], [0, 100]];
        assert_eq!(
            inset(&l, 10),
            vec![[10, 10], [90, 10], [90, 30], [30, 30], [30, 90], [10, 90]]
        );
    }

    #[test]
    fn a_flat_roof_around_a_court_falls_to_the_outer_edges() {
        let u = vec![
            [0, 0],
            [30_000, 0],
            [30_000, 20_000],
            [20_000, 20_000],
            [20_000, 10_000],
            [10_000, 10_000],
            [10_000, 20_000],
            [0, 20_000],
        ];
        let roofs = falls(&[u], 365);
        assert_eq!(roofs.len(), 3);
        let west = vec![[365, 19_635], [365, 365], [9635, 9635], [9635, 19_635]];
        assert_eq!(roofs[2], (west, vec![1, 2, 3]));
        let l = vec![[0, 0], [9, 0], [9, 4], [4, 4], [4, 9], [0, 9]];
        assert_eq!(wing_ends(&l), vec![1, 4]);
        assert_eq!(wing_ends(&[[0, 0], [9, 0], [9, 4], [0, 4]]), vec![1, 3]);
        assert_eq!(falls(&[l], 365).len(), 1);
        let ring = [
            vec![[0, 0], [30_000, 0], [30_000, 30_000], [0, 30_000]],
            vec![
                [9000, 9000],
                [9000, 21_000],
                [21_000, 21_000],
                [21_000, 9000],
            ],
        ];
        assert_eq!(falls(&ring, 365).len(), 4);
    }
}
