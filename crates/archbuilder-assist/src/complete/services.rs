//! Water, waste water, heating or air, and electricity, read from the rooms and fixtures of the
//! building: stacks with a branch to each sanitary object, radiators under the windows or supply
//! and exhaust ducts from a main in the corridor, and a panel with circuits for lights and
//! sockets. Sizes are nominal; what cannot be routed around columns and windows is reported.

mod route;

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{ObjectId, Result};
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::{self, Component};
use archbuilder_model::run::{self, System};
use archbuilder_model::view::{self, Category, PlanView};
use archbuilder_model::{network, phase, spatial, structural, types};
use serde_json::{Value, json};

use self::route::{Obstacles, Spot};
use super::read::{self, Area, Block, Level, P, dist};
use super::{Completion, Scene};
use crate::plan::{Finding, Severity, Use};
use crate::steps::{Step, reference};

/// How far a sanitary object may be from its stack.
const WET_REACH: f64 = 3.5;
/// How far a radiator may be from its riser.
const HEAT_REACH: f64 = 9.0;
/// How far a shaft may be from the middle of a corridor wing before the wing gets its own riser.
const WING_REACH: f64 = 60.0;
/// The most devices on a circuit of lights and of sockets.
const LIGHTS: usize = 12;
const SOCKETS: usize = 8;

/// The commands of this part.
///
/// # Errors
/// The errors of reading the document.
#[allow(clippy::unnecessary_wraps, reason = "every part has the same form")]
pub fn complete(scene: &Scene<'_>) -> Result<Completion> {
    let blocks = read::blocks(scene);
    let mut plan = Plan {
        scene,
        steps: Vec::new(),
        systems: BTreeMap::new(),
        made: 0,
        families: false,
    };
    let mut findings = Vec::new();
    let mut reports = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let mut job = Job::new(&mut plan, block, index);
        let air = job.wants_air();
        job.plumbing();
        if air {
            job.air();
        } else {
            job.radiators();
        }
        job.electricity();
        let count = |key: &str| job.counts.get(key).copied().unwrap_or(0);
        reports.push(json!({
            "climate": if air { "supply_and_exhaust_air" } else { "radiators" },
            "risers": count("riser"),
            "pipes": count("pipe"),
            "ducts": count("duct"),
            "radiators": count("radiator"),
            "air_terminals": count("terminal"),
            "luminaires": count("luminaire"),
            "switches": count("light_switch"),
            "sockets": count("socket"),
            "panels": count("panel_board"),
            "circuits": count("circuit"),
            "unconnected": count("unconnected"),
            "preliminary": true,
        }));
        for (rule, key) in [("unconnected", "unconnected"), ("no_fixtures", "bare")] {
            if count(key) > 0 {
                #[allow(clippy::cast_precision_loss, reason = "a count")]
                findings.push(Finding {
                    rule: format!("services.{rule}"),
                    severity: Severity::Warning,
                    value: count(key) as f64,
                    limit: 0.0,
                    building: index,
                    storey: 0,
                    cell: None,
                    room: None,
                    verified: false,
                });
            }
        }
    }
    if !plan.steps.is_empty() {
        hide_in_plans(&mut plan, &blocks);
    }
    Ok(Completion {
        steps: plan.steps,
        report: json!({ "buildings": reports }),
        findings,
    })
}

/// Wires, pipes and ducts are not drawn on the architectural plans of the storeys.
fn hide_in_plans(plan: &mut Plan<'_>, blocks: &[Block]) {
    for level in blocks.iter().flat_map(|b| &b.levels) {
        for object in view::of_storey(plan.scene.snapshot, level.id) {
            let Some(found) = PlanView::from_values(&object.values) else {
                continue;
            };
            for category in [Category::Electrical, Category::Pipe, Category::Duct] {
                if found.shows(category) {
                    let params = json!({
                        "view": object.id.to_string(),
                        "field": category.field(),
                        "value": false,
                    });
                    plan.steps
                        .push(Step::new("archbuilder.view.set", params).optional());
                }
            }
        }
    }
}

/// The steps of all buildings, and what they share.
struct Plan<'a> {
    scene: &'a Scene<'a>,
    steps: Vec<Step>,
    /// The systems by class.
    systems: BTreeMap<&'static str, Value>,
    /// How many elements have a name of their own.
    made: usize,
    /// Whether the families are loaded by an earlier step.
    families: bool,
}

struct Job<'p, 'a> {
    plan: &'p mut Plan<'a>,
    block: &'a Block,
    index: usize,
    counts: BTreeMap<&'static str, usize>,
    /// What runs keep out of, by storey.
    obstacles: Vec<Obstacles>,
    /// Where stacks stand already.
    stacks: Vec<P>,
}

/// Class, diameter, height of the branches, place beside the stack and labels of a pipe service.
type Service = (&'static str, f64, f64, f64, [&'static str; 2]);
/// A connector of a sanitary object: its service, storey, lead and wet group.
type Fixture = (usize, usize, [[f64; 3]; 2], usize);

/// A stack of a system: a vertical run that the branches end on.
struct Stack {
    at: P,
    /// The highest point a branch reaches, above the ground storey.
    top: f64,
    /// The branches that end on it so far.
    branches: usize,
}

impl<'p, 'a> Job<'p, 'a> {
    fn new(plan: &'p mut Plan<'a>, block: &'a Block, index: usize) -> Self {
        let snapshot = plan.scene.snapshot;
        let obstacles = block
            .levels
            .iter()
            .map(|level| Obstacles {
                columns: spatial::children(snapshot, types::COLUMN, level.id)
                    .iter()
                    .filter(|o| !phase::is_demolished(snapshot, o.id))
                    .filter_map(|o| {
                        let c = structural::Column::from_values(&o.values)?;
                        let s = structural::section(snapshot, c.section)?;
                        // Columns the scheme made stand along the axes.
                        let turn = c.rotation - block.frame.turn();
                        let half = if turn.sin().abs() > 0.7 {
                            [s.depth / 2.0, s.width / 2.0]
                        } else {
                            [s.width / 2.0, s.depth / 2.0]
                        };
                        Some((block.frame.local(c.center(&s)), half))
                    })
                    .collect(),
            })
            .collect();
        Self {
            plan,
            block,
            index,
            counts: BTreeMap::new(),
            obstacles,
            stacks: Vec::new(),
        }
    }

    fn add(&mut self, key: &'static str, n: usize) {
        *self.counts.entry(key).or_insert(0) += n;
    }

    fn rooms(&self) -> impl Iterator<Item = &'a Area> {
        self.block.levels.iter().flat_map(|l| &l.rooms)
    }

    /// Offices, schools, clinics and hotels are ventilated from a corridor; homes are not.
    fn wants_air(&self) -> bool {
        let count = |uses: &[Use]| self.rooms().filter(|r| uses.contains(&r.use_)).count();
        let work = count(&[
            Use::Office,
            Use::Classroom,
            Use::Consulting,
            Use::Meeting,
            Use::Laboratory,
        ]);
        let beds = count(&[Use::Bedroom]);
        let kitchens = count(&[Use::Kitchen]);
        count(&[Use::Corridor]) > 0 && (work > beds || (beds >= 8 && kitchens * 4 < beds))
    }

    /// The components of the building, by library family.
    fn standing(&self) -> Vec<(usize, ObjectId, String)> {
        let snapshot = self.plan.scene.snapshot;
        let keys: BTreeMap<ObjectId, &str> = library::FAMILIES
            .iter()
            .map(|f| (library::family_id(f.0), f.0))
            .collect();
        let families: BTreeMap<ObjectId, &str> = loaded::families(snapshot)
            .iter()
            .filter_map(|f| Some((f.record, *keys.get(&f.definition().ok()?.header.id)?)))
            .collect();
        let types: BTreeMap<ObjectId, &str> = loaded::family_types(snapshot)
            .iter()
            .filter_map(|t| Some((t.id, *families.get(&t.family)?)))
            .collect();
        let mut found = Vec::new();
        for (k, level) in self.block.levels.iter().enumerate() {
            for o in spatial::children(snapshot, types::COMPONENT, level.id) {
                if let Some(c) = Component::of(&o)
                    && !phase::is_demolished(snapshot, o.id)
                    && let Some(key) = types.get(&c.family_type)
                {
                    found.push((k, o.id, (*key).to_owned()));
                }
            }
        }
        found
    }

    fn has_family(&self, keys: &[&str]) -> bool {
        self.standing().iter().any(|c| keys.contains(&c.2.as_str()))
    }

    fn has_runs(&self, classes: &[&str]) -> bool {
        let levels: BTreeSet<ObjectId> = self.block.levels.iter().map(|l| l.id).collect();
        run::all(self.plan.scene.snapshot).iter().any(|d| {
            spatial::get(self.plan.scene.snapshot, d.id)
                .and_then(|o| o.header.owner)
                .is_some_and(|o| levels.contains(&o))
                && d.system
                    .as_ref()
                    .is_some_and(|s| classes.contains(&s.class.name()))
        })
    }

    /// The system of a class: the one that stands, else one made by a step.
    fn system(&mut self, class: &'static str) -> Value {
        if let Some(v) = self.plan.systems.get(class) {
            return v.clone();
        }
        let snapshot = self.plan.scene.snapshot;
        let there = spatial::objects(snapshot, types::SYSTEM)
            .iter()
            .find(|o| System::of(o).is_some_and(|s| s.class.name() == class))
            .map(|o| json!(o.id.to_string()));
        let value = there.unwrap_or_else(|| {
            let name = format!("system.{class}");
            let mut params = json!({ "class": class });
            // Return air is what leaves the rooms here: it is all exhausted.
            if class == "return"
                && let Some(map) = params.as_object_mut()
            {
                let text = if self.plan.scene.turkish {
                    "Egzoz havası"
                } else {
                    "Exhaust air"
                };
                map.insert("name".into(), json!(text));
            }
            self.plan
                .steps
                .push(Step::new("archbuilder.system.create", params).bind(name.clone(), "system"));
            reference(name)
        });
        self.plan.systems.insert(class, value.clone());
        value
    }

    /// A step that places a library component by its middle; its reference.
    fn component(&mut self, family: &'static str, level: usize, spot: Spot, offset: f64) -> Value {
        if !self.plan.families {
            self.plan.families = true;
            let load = Step::new("archbuilder.family.load_services", json!({}));
            let load = library::FAMILIES
                .iter()
                .filter(|f| f.1 == "services")
                .enumerate()
                .fold(load, |step, (i, f)| {
                    step.bind(
                        format!("service.{}", f.0),
                        &format!("families/{i}/types/0/id"),
                    )
                });
            self.plan.steps.push(load);
        }
        self.plan.made += 1;
        let name = format!("service.{}", self.plan.made);
        let storey = self.block.levels.get(level).map(|l| l.id.to_string());
        let (sin, cos) = spot.turn.sin_cos();
        let [w, d] = route::footprint(family);
        let origin = [
            spot.at[0] - cos * w / 2.0 + sin * d / 2.0,
            spot.at[1] - sin * w / 2.0 - cos * d / 2.0,
        ];
        let world = self.block.frame.world(origin);
        let turned = self.block.frame.world([cos, sin]);
        self.plan.steps.push(
            Step::new(
                "archbuilder.component.place",
                json!({
                    "storey": storey,
                    "type": reference(format!("service.{family}")),
                    "point": world,
                    "rotation": turned[1].atan2(turned[0]),
                    "offset": offset,
                }),
            )
            .optional()
            .bind(name.clone(), "component"),
        );
        self.add(family, 1);
        reference(name)
    }

    /// A pipe or duct along `path` (turned frame, heights above storey `level`).
    fn run(
        &mut self,
        level: usize,
        path: &[[f64; 3]],
        size: Size,
        system: &Value,
        name: Option<String>,
    ) {
        let Some(storey) = self.block.levels.get(level).map(|l| l.id.to_string()) else {
            return;
        };
        let points = swept(path.iter().map(|p| {
            let at = self.block.frame.world([p[0], p[1]]);
            [at[0], at[1], (p[2] * 1000.0).round() / 1000.0]
        }));
        if points.len() < 2 {
            return;
        }
        let (command, mut params) = match size {
            Size::Pipe(d) => ("archbuilder.pipe.create", json!({ "diameter": d })),
            Size::Duct(d) => (
                "archbuilder.duct.create",
                json!({ "shape": "round", "diameter": d }),
            ),
            Size::Main(w, h) => (
                "archbuilder.duct.create",
                json!({ "shape": "rect", "width": w, "height": h }),
            ),
        };
        if let Some(map) = params.as_object_mut() {
            map.insert("storey".into(), json!(storey));
            map.insert("points".into(), json!(points));
            map.insert("system".into(), system.clone());
            if let Some(name) = name {
                map.insert("name".into(), json!(name));
            }
        }
        self.plan.steps.push(Step::new(command, params).optional());
        self.add(
            if command.ends_with("pipe.create") {
                "pipe"
            } else {
                "duct"
            },
            1,
        );
    }

    /// A stack at `at`, or just beside it, that no column of any storey and no other stack is in
    /// the way of.
    fn upright(&mut self, at: P) -> Stack {
        let free = [0.0, 0.2, -0.2, 0.4, -0.4, 0.6, -0.6]
            .iter()
            .flat_map(|d| [[at[0] + d, at[1]], [at[0], at[1] + d]])
            .find(|p| {
                !self.obstacles.iter().any(|o| o.hits(*p, 0.1))
                    && !self.stacks.iter().any(|s| dist(*s, *p) < 0.11)
            });
        let at = free.unwrap_or(at);
        self.stacks.push(at);
        Stack {
            at,
            top: 0.0,
            branches: 0,
        }
    }

    /// The stack that serves `near`: one within reach, else a new one in a shaft, else at the
    /// wall by the point.
    fn stack(
        &self,
        stacks: &mut Vec<Stack>,
        level: usize,
        near: P,
        reach: f64,
        aside: f64,
    ) -> usize {
        if let Some(i) = stacks.iter().position(|s| dist(s.at, near) <= reach) {
            return i;
        }
        let shaft = self
            .block
            .levels
            .get(level)
            .into_iter()
            .flat_map(|l| {
                let voids = l
                    .voids
                    .iter()
                    .filter(|v| v.0 == Use::Services)
                    .map(|v| &v.1);
                let rooms = l.rooms.iter().filter(|r| r.use_ == Use::Services);
                voids.chain(rooms.map(|r| &r.polygon))
            })
            .map(|p| route::middle(p))
            .filter(|p| dist(*p, near) <= reach)
            .min_by(|a, b| dist(*a, near).total_cmp(&dist(*b, near)));
        let mut at = shaft.unwrap_or_else(|| {
            self.block
                .levels
                .get(level)
                .and_then(|l| route::wall_side(l, near, &self.obstacles[level]))
                .unwrap_or(near)
        });
        // Each system has its own place beside the others.
        at[0] += aside;
        stacks.push(Stack {
            at,
            top: 0.0,
            branches: 0,
        });
        stacks.len() - 1
    }

    /// The level path from the end of `lead` to `to` at height `z`, when the lead and it stay
    /// out of the columns.
    fn way(&self, level: usize, lead: &[[f64; 3]], to: P, z: f64) -> Option<Vec<P>> {
        let l = self.block.levels.get(level)?;
        // A run in the floor passes the columns of the storey below, which are no smaller.
        let below = usize::from(z < 0.0 && level > 0);
        let o = self.obstacles.get(level - below)?;
        let from = lead.last()?;
        // A column the fixture itself stands against does not stop its own pipe.
        let at = lead.first()?;
        let o = &o.without([at[0], at[1]]);
        lead.windows(2)
            .all(|w| o.clear(l, [w[0][0], w[0][1]], [w[1][0], w[1][1]], w[0][2]))
            .then(|| o.way(l, [from[0], from[1]], to, z))?
    }

    /// The lead and stack a fixture connects by: straight out of its wall to its own stack, else
    /// round the column in the way, else to the next stack that can be reached.
    fn around(
        &self,
        level: usize,
        &[at, out]: &[[f64; 3]; 2],
        stacks: &[Stack],
        own: usize,
        z: f64,
    ) -> (Vec<[f64; 3]>, usize) {
        let toward = [at[0] - out[0], at[1] - out[1]];
        let step = |p: [f64; 3], v: [f64; 2], f: f64| [p[0] + v[0] * f, p[1] + v[1] * f, p[2]];
        let mut leads = vec![vec![at, out], vec![at, step(at, toward, -0.25)]];
        // `toward` is 0.2 m long, so these are jogs of 0.35 and 0.6 m along the wall.
        for f in [1.75, -1.75, 3.0, -3.0, 4.5, -4.5] {
            let aside = step(at, [-toward[1], toward[0]], f);
            leads.push(vec![at, aside, step(aside, toward, -1.0)]);
        }
        // Out from the wall first, where a column stands against it.
        for f in [1.75, -1.75, 3.0, -3.0, 4.5, -4.5] {
            let off = step(at, toward, -1.0);
            leads.push(vec![at, off, step(off, [-toward[1], toward[0]], f)]);
        }
        let mut order: Vec<usize> = (0..stacks.len()).collect();
        order.sort_by(|a, b| {
            let near = |i: usize| stacks.get(i).map_or(0.0, |s| dist(s.at, [at[0], at[1]]));
            (*a != own)
                .cmp(&(*b != own))
                .then(near(*a).total_cmp(&near(*b)))
        });
        for i in order {
            let Some(stack) = stacks.get(i) else {
                continue;
            };
            // A stack much farther off would take a run across the whole storey.
            if i != own && dist(stack.at, [at[0], at[1]]) > 3.0 * WET_REACH {
                continue;
            }
            for lead in &leads {
                if self.way(level, lead, stack.at, z).is_some() {
                    return (lead.clone(), i);
                }
            }
        }
        (vec![at, out], own)
    }

    /// A branch from `from` down or up to the height `z` and over to the stack, around columns.
    fn branch(
        &mut self,
        level: usize,
        lead: &[[f64; 3]],
        stack: &mut Stack,
        z: f64,
        size: Size,
        system: &Value,
    ) {
        let Some(l) = self.block.levels.get(level) else {
            return;
        };
        // A height of its own, so that each branch ends on the stack and not on another branch.
        #[allow(clippy::cast_precision_loss, reason = "a branch count")]
        let z = z + 0.002 * (stack.branches % 40) as f64;
        let Some(way) = self.way(level, lead, stack.at, z) else {
            self.add("unconnected", 1);
            return;
        };
        let mut path = lead.to_vec();
        path.extend(way.iter().map(|p| [p[0], p[1], z]));
        stack.branches += 1;
        let ground = self.block.levels.first().map_or(0.0, |g| g.elevation);
        stack.top = stack.top.max(l.elevation - ground + z);
        self.run(level, &path, size, system, None);
    }

    fn risers(
        &mut self,
        stacks: &[Stack],
        bottom: f64,
        top: Option<f64>,
        size: Size,
        system: &Value,
        label: [&str; 2],
    ) {
        let text = label[usize::from(self.plan.scene.turkish)];
        for s in stacks.iter().filter(|s| s.branches > 0) {
            // A duct is wide: a longer end would reach into the mains beside it.
            let beyond = if matches!(size, Size::Pipe(_)) {
                0.2
            } else {
                0.0
            };
            let top = top.unwrap_or(s.top + beyond);
            self.add("riser", 1);
            let name = format!(
                "{text} {}.{}",
                self.index + 1,
                self.counts.get("riser").copied().unwrap_or(0)
            );
            let path = [[s.at[0], s.at[1], bottom], [s.at[0], s.at[1], top]];
            self.run(0, &path, size, system, Some(name));
        }
    }

    /// The pipe connectors of the sanitary objects, and the wet groups they form.
    fn fixtures(
        &self,
        services: &[Service; 3],
        standing: &[(usize, ObjectId, String)],
        connectors: &BTreeMap<ObjectId, Vec<loaded::Connector>>,
    ) -> (Vec<Stack>, Vec<Fixture>) {
        // The places of the wet groups, shared by the three services.
        let mut places: Vec<Stack> = Vec::new();
        let mut fixtures = Vec::new();
        for (k, id, _) in standing {
            let Some(list) = connectors.get(id) else {
                continue;
            };
            for c in list.iter().filter(|c| c.domain == "pipe") {
                if let Some(service) = services.iter().position(|s| s.0 == c.class) {
                    let at = self.block.frame.local([c.point[0], c.point[1]]);
                    let elevation = self.block.levels.get(*k).map_or(0.0, |l| l.elevation);
                    let place = self.stack(&mut places, *k, at, WET_REACH, 0.0);
                    let z = c.point[2] - elevation;
                    // Out of the wall the object stands against, where a column may hide.
                    let toward = self.block.frame.local([c.direction[0], c.direction[1]]);
                    let out = [at[0] - toward[0] * 0.2, at[1] - toward[1] * 0.2];
                    fixtures.push((service, *k, [[at[0], at[1], z], [out[0], out[1], z]], place));
                }
            }
        }
        (places, fixtures)
    }

    /// Cold and hot water and waste water for every sanitary object that stands.
    fn plumbing(&mut self) {
        let snapshot = self.plan.scene.snapshot;
        // The connectors of the sanitary objects, by storey.
        let connectors: BTreeMap<ObjectId, _> = network::equipment(snapshot)
            .into_iter()
            .map(|(id, c, _)| (id, c))
            .collect();
        let standing = self.standing();
        // Rooms that need water and have nothing to connect.
        let bare = self
            .block
            .levels
            .iter()
            .enumerate()
            .flat_map(|(k, l)| l.rooms.iter().map(move |r| (k, r)))
            .filter(|(k, r)| {
                matches!(r.use_, Use::Bath | Use::Wc | Use::Kitchen)
                    && !standing.iter().any(|(level, id, _)| {
                        level == k
                            && connectors.get(id).is_some_and(|c| {
                                c.iter().any(|c| {
                                    c.domain == "pipe"
                                        && r.contains(
                                            self.block.frame.local([c.point[0], c.point[1]]),
                                        )
                                })
                            })
                    })
            })
            .count();
        self.add("bare", bare);
        if self.has_runs(&["cold_water", "hot_water", "soil"]) {
            return;
        }
        // class, diameter, height of the branches, place beside the stack, label.
        let services: [Service; 3] = [
            (
                "cold_water",
                0.022,
                0.2,
                -0.12,
                ["Riser cold water", "Kolon soğuk su"],
            ),
            (
                "hot_water",
                0.022,
                0.3,
                0.0,
                ["Riser hot water", "Kolon sıcak su"],
            ),
            (
                "soil",
                0.1,
                -0.2,
                0.15,
                ["Riser waste water", "Kolon pis su"],
            ),
        ];
        let (places, fixtures) = self.fixtures(&services, &standing, &connectors);
        // A riser through the corner of a lead would join it.
        self.stacks
            .extend(fixtures.iter().map(|f| [f.2[1][0], f.2[1][1]]));
        for (i, &(class, diameter, z, aside, label)) in services.iter().enumerate() {
            let mine: Vec<_> = fixtures.iter().filter(|f| f.0 == i).collect();
            if mine.is_empty() {
                continue;
            }
            let system = self.system(class);
            let mut stacks: Vec<Stack> = places
                .iter()
                .map(|p| self.upright([p.at[0] + aside, p.at[1]]))
                .collect();
            for &&(_, k, lead, place) in &mine {
                let (lead, place) = self.around(k, &lead, &stacks, place, z);
                if let Some(stack) = stacks.get_mut(place) {
                    self.branch(k, &lead, stack, z, Size::Pipe(diameter.min(0.05)), &system);
                }
            }
            // Waste water has its vent through the roof.
            let roof = self
                .block
                .levels
                .last()
                .zip(self.block.levels.first())
                .map_or(3.0, |(t, g)| t.elevation + t.height - g.elevation + 0.5);
            let top = (class == "soil").then_some(roof);
            self.risers(
                &stacks,
                -0.6,
                top,
                Size::Pipe(diameter.max(0.028)),
                &system,
                label,
            );
        }
    }

    /// A radiator under each window of a heated room, with flow and return to a riser.
    fn radiators(&mut self) {
        if self.has_family(&["radiator", "supply_diffuser"]) {
            return;
        }
        let mut places: Vec<Stack> = Vec::new();
        let mut placed: Vec<(usize, Spot, usize)> = Vec::new();
        for (k, level) in self.block.levels.iter().enumerate() {
            for room in &level.rooms {
                if !(room.use_.is_habitable() || matches!(room.use_, Use::Bath | Use::Kitchen)) {
                    continue;
                }
                let mut spots = route::under_windows(level, room);
                if let (Use::Shop, Some(obstacles)) = (room.use_, self.obstacles.get(k)) {
                    spots = inner_radiators(level, room, obstacles, spots.len());
                }
                for spot in spots {
                    if self.obstacles.get(k).is_some_and(|o| o.hits(spot.at, 0.62)) {
                        continue;
                    }
                    let place = self.stack(&mut places, k, spot.at, HEAT_REACH, 0.0);
                    placed.push((k, spot, place));
                }
            }
        }
        if placed.is_empty() {
            return;
        }
        for (_, spot, _) in &placed {
            let (sin, cos) = spot.turn.sin_cos();
            for out in [0.52, 0.56] {
                self.stacks
                    .push([spot.at[0] - cos * out, spot.at[1] - sin * out]);
            }
        }
        let supply = self.system("heating_supply");
        let back = self.system("heating_return");
        let mut beside = |aside: f64| -> Vec<Stack> {
            places
                .iter()
                .map(|p| self.upright([p.at[0] + aside, p.at[1] - 0.12]))
                .collect()
        };
        let (mut flows, mut returns) = (beside(-0.12), beside(0.12));
        for (k, spot, place) in placed {
            // The connectors are at the left end, at a quarter and three quarters of the height.
            let (sin, cos) = spot.turn.sin_cos();
            let end = [spot.at[0] - cos * 0.5, spot.at[1] - sin * 0.5];
            let lead = |z: f64, out: f64, height: f64| {
                let beyond = [end[0] - cos * out, end[1] - sin * out];
                [
                    [end[0], end[1], z],
                    [beyond[0], beyond[1], z],
                    [beyond[0], beyond[1], height],
                ]
            };
            let both = [lead(0.6, 0.06, 0.1), lead(0.3, 0.02, 0.01)];
            let reachable = both.iter().zip([&flows, &returns]).all(|(lead, stacks)| {
                stacks
                    .get(place)
                    .is_some_and(|s| self.way(k, lead, s.at, lead[2][2]).is_some())
            });
            if !reachable {
                self.add("unconnected", 1);
                continue;
            }
            self.component("radiator", k, spot, 0.15);
            for (lead, stacks, system) in [
                (both[0], &mut flows, &supply),
                (both[1], &mut returns, &back),
            ] {
                if let Some(stack) = stacks.get_mut(place) {
                    self.branch(k, &lead, stack, lead[2][2], Size::Pipe(0.015), system);
                }
            }
        }
        self.risers(
            &flows,
            -0.6,
            None,
            Size::Pipe(0.028),
            &supply,
            ["Riser heating flow", "Kolon ısıtma gidiş"],
        );
        self.risers(
            &returns,
            -0.6,
            None,
            Size::Pipe(0.028),
            &back,
            ["Riser heating return", "Kolon ısıtma dönüş"],
        );
    }

    /// The air risers that a main joins, up to the height of the highest.
    fn air_risers(
        &mut self,
        reach: BTreeMap<(usize, usize), f64>,
        risers: &[[P; 2]],
        systems: [&Value; 2],
    ) {
        for ((place, side), top) in reach {
            let (system, label) = if side == 0 {
                (systems[0], ["Riser supply air", "Kolon üfleme havası"])
            } else {
                (systems[1], ["Riser exhaust air", "Kolon egzoz havası"])
            };
            let stack = [Stack {
                at: risers[place][side],
                top,
                branches: 1,
            }];
            self.risers(&stack, 0.0, None, Size::Main(0.3, 0.3), system, label);
        }
    }

    /// Supply and exhaust terminals in the rooms, on mains in the corridor ceiling.
    fn air(&mut self) {
        if self.has_family(&["radiator", "supply_diffuser", "return_grille"]) {
            return;
        }
        let supply = self.system("supply");
        let exhaust = self.system("return");
        let ground = self.block.levels.first().map_or(0.0, |g| g.elevation);
        let mut places: Vec<Stack> = Vec::new();
        let mut risers: Vec<[P; 2]> = Vec::new();
        // The height each riser reaches, by place and side.
        let mut reach: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for (k, level) in self.block.levels.iter().enumerate() {
            let mains = route::Main::of(level);
            let (group, served) = self.wing_risers(k, &mains, &mut places, &mut risers);
            // terminal, its offset, the main's height, its place across the corridor.
            let sides = [
                (
                    "supply_diffuser",
                    level.height - 0.75,
                    level.height - 0.35,
                    -0.3,
                    &supply,
                ),
                (
                    "return_grille",
                    level.height - 0.95,
                    level.height - 0.6,
                    0.3,
                    &exhaust,
                ),
            ];
            for (side, &(family, offset, z, across, system)) in sides.iter().enumerate() {
                // Where branches, junctions and risers meet each main.
                let mut taken: Vec<Vec<f64>> = vec![Vec::new(); mains.len()];
                for room in &level.rooms {
                    let wet = matches!(room.use_, Use::Bath | Use::Wc | Use::Kitchen);
                    if !(room.use_.is_habitable() || (side == 1 && wet)) || mains.is_empty() {
                        continue;
                    }
                    let Some(at) = self
                        .obstacles
                        .get(k)
                        .and_then(|o| route::within(room, o, across))
                    else {
                        continue;
                    };
                    let Some((i, path, along)) = self.onto(k, &mains, at, z, across, &taken) else {
                        self.add("unconnected", 1);
                        continue;
                    };
                    taken[i].push(along);
                    self.component(family, k, Spot { at, turn: 0.0 }, offset);
                    self.add("terminal", 1);
                    let mut run = vec![[at[0], at[1], offset + 0.25]];
                    run.extend(path.iter().map(|p| [p[0], p[1], z]));
                    self.run(k, &run, Size::Duct(0.2), system, None);
                }
                // The link of each group of wings to its riser.
                for (&g, &place) in &served {
                    if !(0..mains.len()).any(|i| group[i] == g && !taken[i].is_empty()) {
                        continue;
                    }
                    let from = risers[place][side];
                    let found = self.onto(k, &mains, from, z, across, &taken);
                    let Some((i, path, along)) = found.filter(|f| group[f.0] == g) else {
                        self.add("unconnected", 1);
                        continue;
                    };
                    taken[i].push(along);
                    let run: Vec<[f64; 3]> = path.iter().map(|p| [p[0], p[1], z]).collect();
                    self.run(k, &run, Size::Main(0.4, 0.2), system, None);
                    let top = reach.entry((place, side)).or_insert(0.0);
                    *top = top.max(level.elevation - ground + z);
                }
                // Mains in use reach to where they meet the next.
                let used: Vec<bool> = taken.iter().map(|t| !t.is_empty()).collect();
                for i in 0..mains.len() {
                    for j in 0..mains.len() {
                        if used[i]
                            && used[j]
                            && let Some(p) = mains[i].meets(&mains[j], across)
                        {
                            taken[i].push(p[mains[i].axis]);
                            taken[j].push(p[mains[j].axis]);
                        }
                    }
                }
                for (main, taken) in mains.iter().zip(&taken) {
                    let first = taken.iter().copied().fold(f64::INFINITY, f64::min);
                    let last = taken.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    if last - first > 0.05 {
                        let (a, b) = (main.point(first, across), main.point(last, across));
                        let run = [[a[0], a[1], z], [b[0], b[1], z]];
                        self.run(k, &run, Size::Main(0.4, 0.2), system, None);
                    }
                }
            }
        }
        self.air_risers(reach, &risers, [&supply, &exhaust]);
    }

    /// The group of each corridor wing, those that meet being one, and by group the place of its
    /// riser.
    fn wing_risers(
        &mut self,
        k: usize,
        mains: &[route::Main],
        places: &mut Vec<Stack>,
        risers: &mut Vec<[P; 2]>,
    ) -> (Vec<usize>, BTreeMap<usize, usize>) {
        // Corridor wings that meet share a riser.
        let mut group: Vec<usize> = (0..mains.len()).collect();
        for _ in 0..mains.len() {
            for i in 0..mains.len() {
                for j in 0..mains.len() {
                    if mains[i].meets(&mains[j], 0.0).is_some() {
                        group[i] = group[i].min(group[j]);
                        group[j] = group[i];
                    }
                }
            }
        }
        // By group: the place of its riser.
        let mut served: BTreeMap<usize, usize> = BTreeMap::new();
        for (i, main) in mains.iter().enumerate() {
            if served.contains_key(&group[i]) {
                continue;
            }
            let place = self.stack(places, k, main.centre(), WING_REACH, 0.0);
            while risers.len() < places.len() {
                let at = places[risers.len()].at;
                let pair = [-0.3, 0.3].map(|a| self.upright([at[0] + a, at[1]]).at);
                risers.push(pair);
            }
            served.insert(group[i], place);
        }
        (group, served)
    }

    /// The branch from `p` onto the nearest main it can reach: which main, the path and where
    /// along the main it ends.
    fn onto(
        &self,
        level: usize,
        mains: &[route::Main],
        p: P,
        z: f64,
        across: f64,
        taken: &[Vec<f64>],
    ) -> Option<(usize, Vec<P>, f64)> {
        let l = self.block.levels.get(level)?;
        let o = self.obstacles.get(level)?;
        let mut order: Vec<usize> = (0..mains.len()).collect();
        order.sort_by(|a, b| mains[*a].distance(p).total_cmp(&mains[*b].distance(p)));
        order.into_iter().find_map(|i| {
            let (path, along) = mains[i].branch(o, l, p, z, across, &taken[i])?;
            Some((i, path, along))
        })
    }

    /// A panel for each dwelling or storey, lights, switches and sockets in the rooms, and their
    /// circuits.
    fn electricity(&mut self) {
        if self.has_family(&["panel_board", "luminaire", "socket", "light_switch"]) {
            return;
        }
        for k in 0..self.block.levels.len() {
            let Some(level) = self.block.levels.get(k) else {
                continue;
            };
            let mains = route::Main::of(level);
            // A dwelling or department has its own panel; else each corridor wing has one, so
            // that no circuit runs from one wing into another.
            let mut units: BTreeMap<(Option<&str>, usize), Vec<&Area>> = BTreeMap::new();
            // A corridor round a corner counts as one room for each wing.
            let pieces: Vec<Area> = level
                .rooms
                .iter()
                .filter(|r| r.use_ == Use::Corridor && mains.len() > 1)
                .flat_map(|r| {
                    mains.iter().map(|m| Area {
                        use_: Use::Corridor,
                        unit: r.unit.clone(),
                        polygon: m.outline(),
                        holes: Vec::new(),
                    })
                })
                .collect();
            let whole = level
                .rooms
                .iter()
                .filter(|r| r.use_ != Use::Corridor || mains.len() < 2);
            for room in whole.chain(&pieces) {
                if !matches!(room.use_, Use::Services | Use::Elevator) {
                    let at = route::middle(&room.polygon);
                    let unit = room.unit.as_deref();
                    let wing = (0..mains.len())
                        .filter(|_| unit.is_none())
                        .min_by(|a, b| mains[*a].distance(at).total_cmp(&mains[*b].distance(at)))
                        .unwrap_or(0);
                    units.entry((unit, wing)).or_default().push(room);
                }
            }
            // Neighbours along the wing share circuits.
            for ((_, wing), rooms) in &mut units {
                if let Some(main) = mains.get(*wing) {
                    let along = |r: &Area| route::middle(&r.polygon)[main.axis];
                    rooms.sort_by(|a, b| along(a).total_cmp(&along(b)));
                }
            }
            for (n, rooms) in units.values().enumerate() {
                let mark = format!("P-{}{}.{}", self.letter(), k + 1, n + 1);
                self.unit(k, level, rooms, mark);
            }
        }
    }

    /// The letter of the building in the marks of its panels, when there are several.
    fn letter(&self) -> String {
        let all = spatial::buildings(self.plan.scene.snapshot);
        let found = all.iter().position(|b| b.id == self.block.id);
        match found.and_then(|i| u8::try_from(i % 26).ok()) {
            Some(i) if all.len() > 1 => char::from(b'A' + i).to_string(),
            _ => String::new(),
        }
    }

    fn unit(&mut self, k: usize, level: &Level, rooms: &[&Area], mark: String) {
        let Some(obstacles) = self.obstacles.get(k) else {
            return;
        };
        let entry = [Use::Hall, Use::Lobby, Use::Corridor, Use::Shop]
            .iter()
            .find_map(|u| rooms.iter().find(|r| r.use_ == *u))
            .or_else(|| rooms.first());
        let Some(panel_spot) = entry.and_then(|r| {
            route::wall_spots(level, r, obstacles, 0.15, 0.55)
                .into_iter()
                .next()
        }) else {
            return;
        };
        let mut lights = Vec::new();
        let mut switches = Vec::new();
        let mut sockets = Vec::new();
        let mut kitchen = Vec::new();
        let mut devices: Vec<(&'static str, Spot, f64, u8)> = Vec::new();
        for room in rooms {
            for at in route::ceiling_spots(room, obstacles) {
                devices.push(("luminaire", Spot { at, turn: 0.0 }, level.height - 0.2, 0));
            }
            let mut walls = route::wall_spots(level, room, obstacles, 0.04, 0.1);
            walls.retain(|s| dist(s.at, panel_spot.at) > 0.5);
            if let Some(i) = route::by_door(level, room, &walls) {
                devices.push(("light_switch", walls.remove(i), 1.1, 0));
            }
            let wanted = match room.use_ {
                Use::Living | Use::Kitchen => 4,
                Use::Bedroom | Use::Office | Use::Consulting | Use::Meeting => 3,
                Use::Classroom | Use::Laboratory | Use::Library | Use::MultiPurpose => 4,
                Use::Shop => 6,
                Use::Stair => 0,
                _ => 1,
            };
            for i in 0..wanted.min(walls.len()) {
                let spot = walls[(2 * i + 1) * walls.len() / (2 * wanted.min(walls.len()))];
                let group = if room.use_ == Use::Kitchen { 2 } else { 1 };
                devices.push(("socket", spot, 0.3, group));
            }
        }
        if devices.is_empty() {
            return;
        }
        let panel = self.component("panel_board", k, panel_spot, 1.2);
        // The schedules tell the panels apart by their marks.
        if let Some(step) = self.plan.steps.last_mut()
            && let Value::Object(params) = &mut step.params
        {
            params.insert("name".into(), json!(mark));
        }
        for (family, spot, offset, group) in devices {
            let made = self.component(family, k, spot, offset);
            match group {
                // A switch loads nothing: it goes with a luminaire before it.
                0 if family == "light_switch" => switches.push((lights.len(), made)),
                0 => lights.push(made),
                1 => sockets.push(made),
                _ => kitchen.push(made),
            }
        }
        // A panel has room for some eighty circuits; a large storey puts more on each.
        let all = lights.len() + sockets.len() + kitchen.len();
        for (list, most, with_switches) in [
            (lights, LIGHTS, true),
            (sockets, SOCKETS, false),
            (kitchen, SOCKETS, false),
        ] {
            let size = most.max(all / 60);
            for (n, chunk) in list.chunks(size).enumerate() {
                let mut chunk = chunk.to_vec();
                if with_switches {
                    let last = list.len().div_ceil(size) - 1;
                    chunk.extend(
                        switches
                            .iter()
                            .filter(|s| (s.0.saturating_sub(1) / size).min(last) == n)
                            .map(|s| s.1.clone()),
                    );
                }
                self.plan.steps.push(
                    Step::new(
                        "archbuilder.circuit.create",
                        json!({"panel": panel, "objects": chunk}),
                    )
                    .optional(),
                );
                self.add("circuit", 1);
            }
        }
    }
}

/// Radiators of a shop, not in front of its windows: up to `most`, along the inner walls.
fn inner_radiators(level: &Level, room: &Area, obstacles: &Obstacles, most: usize) -> Vec<Spot> {
    let free = route::wall_spots(level, room, obstacles, 0.16, 1.2);
    // The places are 0.3 m apart.
    let most = most.min(free.len() / 5);
    (0..most)
        .filter_map(|i| free.get((2 * i + 1) * free.len() / (2 * most)))
        .map(|s| Spot {
            turn: s.turn + std::f64::consts::PI,
            ..*s
        })
        .collect()
}

/// The path without pieces too short to sweep and without turning back on itself; the ends
/// stay where they are.
fn swept(path: impl Iterator<Item = [f64; 3]>) -> Vec<[f64; 3]> {
    let mut points: Vec<[f64; 3]> = Vec::new();
    for p in path {
        while let [.., a, b] = points[..]
            && run::turn(a, b, p) > run::MAX_TURN - 0.01
        {
            points.pop();
        }
        match points.last() {
            Some(l) if run::distance(*l, p) < run::MIN_SEGMENT * 1.5 => {
                if points.len() > 1 {
                    points.pop();
                    points.push(p);
                }
            }
            _ => points.push(p),
        }
    }
    points
}

/// The cross section of a run.
#[derive(Clone, Copy)]
enum Size {
    Pipe(f64),
    Duct(f64),
    Main(f64, f64),
}
