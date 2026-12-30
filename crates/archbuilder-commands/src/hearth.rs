//! The fireplace with its chimney and the swimming pool. `archbuilder.fireplace.place` builds a
//! hearth against a wall, sizes the flue from its mouth and leads the chimney through the floors
//! and the roof to where it draws. `archbuilder.pool.create` builds a basin of a floor and walls
//! along an outline and fills it with water.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::Snapshot;
use archbuilder_model::family::def::{Axis, Definition, FormDef, PlaneDef, PlaneRole, origin_key};
use archbuilder_model::family::loaded::families;
use archbuilder_model::material::{Class, Library, Material};
use archbuilder_model::types::{FLOOR, ROOF};
use archbuilder_model::{floor, roof, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::fire_water::{against, place as put};
use crate::in_place::{empty, form, load, meters, number, profile};
use crate::points::PointsPrompts;
use crate::structure::{ensure_valid, language};

/// The identifier of the command that builds a fireplace.
pub const FIREPLACE_PLACE: &str = "archbuilder.fireplace.place";
/// The identifier of the command that builds a pool.
pub const POOL_CREATE: &str = "archbuilder.pool.create";

/// The thickness of the sides of the hearth and of the chimney, in meters.
const SIDE: f64 = 0.2;
const SHAFT: f64 = 0.12;
/// How far the hearthstone reaches in front, and its thickness, in meters.
const STONE: [f64; 2] = [0.4, 0.05];
/// How far a chimney ends above the ridge near it and above the roof beside it, in meters.
const OVER_RIDGE: f64 = 0.6;
const OVER_ROOF: f64 = 1.0;
/// The free height under the cap of a chimney and the thickness of the cap, in meters.
const CAP: [f64; 2] = [0.25, 0.06];
/// The speed of the air in the mouth that keeps smoke out of the room, in m/s.
pub const DRAFT: f64 = 0.2;
/// The height from the mouth to the top from which a chimney draws well, in meters.
const DRAWS: f64 = 4.0;
/// The free space between a chimney and the floors it goes through, in meters.
const CLEAR: f64 = 0.05;

type P = [f64; 2];

/// Parameters of `archbuilder.fireplace.place`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceFireplace {
    /// The place in meters: the wall within 0.6 m carries it on the face toward the point.
    pub point: P,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The width of the mouth (a bare number is meters); 0.8 m when absent.
    #[serde(default)]
    pub width: Option<QuantityParam>,
    /// The height of the mouth (a bare number is meters); 0.65 m when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The depth of the fireplace (a bare number is meters); 0.65 m when absent.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// Whether it has no chimney, for one with its own flue.
    #[serde(default)]
    pub no_chimney: bool,
}

/// What `archbuilder.fireplace.place` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FireplacePlaced {
    /// The fireplace with its chimney.
    pub component: IdParam,
    /// The flue inside, in meters.
    pub flue: [f64; 2],
    /// The elevation of the mouth of the chimney above the storey's level, in meters.
    pub top: f64,
    /// The air the fire takes from the room, in m³/h.
    pub air: f64,
    /// Whether the chimney is too low to draw well.
    pub low: bool,
    /// The openings cut in floors and roofs.
    pub openings: Vec<IdParam>,
}

/// Parameters of `archbuilder.pool.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePool {
    /// The outline of the water in meters, in order, closed implicitly.
    #[schemars(length(min = 3, max = 256))]
    pub points: Vec<P>,
    /// The storey whose level is the edge; else the storey of the selection, else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The depth from the edge to the bottom (a bare number is meters); 1.5 m when absent.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// The thickness of the walls and the bottom (a bare number is meters); 0.25 m when absent.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// How far the water stays below the edge (a bare number is meters); 0.1 m when absent.
    #[serde(default)]
    pub below: Option<QuantityParam>,
    /// The height of the edge above the storey's level (a bare number is meters); 0 when absent.
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The hours in which the pumps turn the water over once; 6 when absent.
    #[serde(default)]
    pub turnover: Option<f64>,
    /// Whether steps lead down into the water at the middle of the first side.
    #[serde(default)]
    pub steps: bool,
}

/// What `archbuilder.pool.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PoolCreated {
    /// The bottom, the walls, the water and the steps.
    pub elements: Vec<IdParam>,
    /// The openings cut in floors.
    pub openings: Vec<IdParam>,
    /// The surface of the water, in m².
    pub area: f64,
    /// The water, in m³.
    pub volume: f64,
    /// The flow of the filter pumps, in m³/h.
    pub flow: f64,
}

/// Adds the box `x`, `y`, `z` to a definition, as the part `slot`.
fn block(def: &mut Definition, [x, y, z]: [[f64; 2]; 3], slot: &str) {
    let corners = [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]];
    prism(def, corners.to_vec(), z, slot);
}

/// Adds the upright prism over `outline` from `z` to `z`.
pub(crate) fn prism(def: &mut Definition, outline: Vec<P>, z: [f64; 2], slot: &str) {
    let k = def.forms.len() + 1;
    let base = if z[0] == 0.0 {
        origin_key(Axis::Z).to_owned()
    } else {
        let key = format!("level{k}");
        def.planes.push(PlaneDef {
            key: key.clone(),
            name: key.clone(),
            axis: Axis::Z,
            offset: number(z[0]),
            role: PlaneRole::None,
            strong: false,
        });
        key
    };
    let key = format!("outline{k}");
    def.profiles.push(profile(key.clone(), Axis::Z, outline));
    def.forms.push(FormDef {
        depth: Some(number(z[1] - z[0])),
        material: slot.to_owned(),
        ..form(format!("body{k}"), key, &base)
    });
}

/// The first free name of a family that begins with `base`.
pub(crate) fn free_name(snapshot: &Snapshot, base: &str) -> Option<String> {
    let taken = families(snapshot);
    (1..=u32::MAX)
        .map(|n| format!("{base} {n}"))
        .find(|n| taken.iter().all(|f| f.name != *n))
}

/// The roofs with the elevation of their top over `p` and of their ridge.
fn roofs_over(snapshot: &Snapshot, p: P) -> Vec<(ObjectId, f64, f64)> {
    let pitched = spatial::objects(snapshot, ROOF);
    let pitched = pitched.iter().filter_map(|o| {
        let made = roof::Derived::of(snapshot, o).ok()?;
        Some((o.id, made.surface.top_at(p)?, made.surface.top()))
    });
    pitched.collect()
}

/// The floors over `p` above `level`.
fn floors_over(snapshot: &Snapshot, p: P, level: f64) -> Vec<(ObjectId, f64)> {
    spatial::objects(snapshot, FLOOR)
        .iter()
        .filter_map(|o| {
            let made = floor::Derived::of(snapshot, o)?;
            (made.top > level && made.boundary.contains(p)).then_some((o.id, made.top))
        })
        .collect()
}

/// The flue for a mouth of the area `mouth` in m²: its area, a tenth of it where the chimney is
/// high and an eighth where it is low, at most `deep`.
fn flue(mouth: f64, high: f64, deep: f64) -> [f64; 2] {
    let area = mouth / if high > 5.0 { 10.0 } else { 8.0 };
    let up = |v: f64| (v * 100.0 - 1.0e-6).ceil() / 100.0;
    let d = up(area.sqrt()).clamp(0.2, deep.max(0.2));
    [up(area / d).max(0.2), d]
}

/// The corners of a rectangle around `middle`, turned with it.
fn around(middle: P, turn: f64, [w, d]: [f64; 2]) -> Vec<P> {
    let (s, c) = turn.sin_cos();
    [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]]
        .map(|[x, y]| {
            let (x, y) = (x * w, y * d);
            [middle[0] + c * x - s * y, middle[1] + s * x + c * y]
        })
        .to_vec()
}

/// Adds the bodies of a fireplace of the plan `[wide, deep]`: the hearth with its mouth, whose
/// chimney with its flue ends at the height it comes with.
fn masonry(
    def: &mut Definition,
    ([wide, deep], [mouth_h, breast]): (P, P),
    chimney: Option<(P, f64)>,
    [brick, stone]: [&str; 2],
) {
    let (y, z) = ([0.0, deep], [0.0, breast]);
    block(def, [[0.0, SIDE], y, z], brick);
    block(def, [[wide - SIDE, wide], y, z], brick);
    let inner = [SIDE, wide - SIDE];
    block(def, [inner, [deep - SHAFT, deep], z], brick);
    block(def, [inner, [0.0, deep - SHAFT], [mouth_h, breast]], brick);
    block(def, [[0.0, wide], [-STONE[0], 0.0], [0.0, STONE[1]]], stone);
    block(
        def,
        [[-0.04, wide + 0.04], [-0.05, deep], [breast, breast + 0.05]],
        stone,
    );
    if let Some(([flue_w, flue_d], top)) = chimney {
        let half = flue_w / 2.0 + SHAFT;
        let x = [wide / 2.0 - half, wide / 2.0 + half];
        let y = [deep - flue_d - 2.0 * SHAFT, deep];
        let z = [breast + 0.05, top];
        let sides = [z[0], top + CAP[0]];
        block(def, [[x[0], x[0] + SHAFT], y, sides], brick);
        block(def, [[x[1] - SHAFT, x[1]], y, sides], brick);
        let inner = [x[0] + SHAFT, x[1] - SHAFT];
        block(def, [inner, [y[0], y[0] + SHAFT], z], brick);
        block(def, [inner, [y[1] - SHAFT, y[1]], z], brick);
        let cap = [[x[0] - 0.05, x[1] + 0.05], [y[0] - 0.05, y[1] + 0.05]];
        block(def, [cap[0], cap[1], [sides[1], sides[1] + CAP[1]]], stone);
    }
}

fn fireplace(ctx: &mut Context<'_>, p: PlaceFireplace) -> Result<FireplacePlaced> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let snapshot = ctx.snapshot().clone();
    let [mouth_w, mouth_h, deep] = [
        meters(ctx, p.width.as_ref(), 0.8)?,
        meters(ctx, p.height.as_ref(), 0.65)?,
        meters(ctx, p.depth.as_ref(), 0.65)?,
    ];
    let fits = (0.3..=3.0).contains(&mouth_w)
        && (0.3..=2.0).contains(&mouth_h)
        && (0.45..=1.5).contains(&deep);
    if !fits || !p.point.iter().all(|v| v.is_finite()) {
        return Err(Error::new(PARAMS_INVALID));
    }
    let (at, out) = crate::lettering::face(&snapshot, storey, p.point)
        .ok_or_else(|| Error::new(codes::HEARTH_NO_WALL))?;
    let (middle, turn) = against(at, out, deep);
    let level =
        spatial::get(&snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
    // The chimney stands at the back.
    let shaft_deep = deep.min(0.45 + 2.0 * SHAFT);
    let back = [0, 1].map(|i| at[i] + out[i] * shaft_deep / 2.0);
    let roofs = roofs_over(&snapshot, back);
    let floors = floors_over(&snapshot, back, level + 0.1);
    let highest = floors.iter().map(|f| f.1 - level + OVER_ROOF);
    let over = roofs.iter().map(|(_, here, ridge)| {
        // Near the ridge over it; far from it, over the roof beside it.
        (ridge - level + OVER_RIDGE).max(here - level + OVER_ROOF)
    });
    let breast = mouth_h + 0.55;
    let top = highest.chain(over).fold(breast + 2.0, f64::max);
    let [flue_w, flue_d] = flue(mouth_w * mouth_h, top - mouth_h, shaft_deep - 2.0 * SHAFT);
    let wide = mouth_w + 2.0 * SIDE;
    let (brick, stone) = if language(ctx).starts_with("tr") {
        ("Tuğla", "Taş")
    } else {
        ("Brick", "Stone")
    };
    let base = if brick == "Tuğla" {
        "Şömine"
    } else {
        "Fireplace"
    };
    let name = free_name(&snapshot, base);
    let mut def = empty(ctx, None, name)?;
    let chimney = (!p.no_chimney).then_some(([flue_w, flue_d], top));
    masonry(
        &mut def,
        ([wide, deep], [mouth_h, breast]),
        chimney,
        [brick, stone],
    );
    let kind = load(ctx, &def)?.1;
    let id = put(
        ctx,
        storey,
        kind,
        (middle, turn, 0.0),
        [wide, deep],
        BTreeMap::new(),
    )?;
    let mut openings = Vec::new();
    if !p.no_chimney {
        let d = flue_d + 2.0 * SHAFT;
        let middle = [0, 1].map(|i| at[i] + out[i] * d / 2.0);
        let size = [flue_w + 2.0 * SHAFT + 2.0 * CLEAR, d + 2.0 * CLEAR];
        let points = around(middle, turn, size);
        let hosts = floors.iter().map(|f| f.0).chain(roofs.iter().map(|r| r.0));
        for host in hosts {
            openings.push(IdParam(cut(ctx, host, &points)?));
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(FireplacePlaced {
        component: IdParam(id),
        flue: [flue_w, flue_d],
        top,
        air: mouth_w * mouth_h * DRAFT * 3600.0,
        low: !p.no_chimney && top - mouth_h < DRAWS,
        openings,
    })
}

/// Cuts `points` out of the floor or roof `host`.
fn cut(ctx: &mut Context<'_>, host: ObjectId, points: &[P]) -> Result<ObjectId> {
    let made = crate::opening::create_cut(
        ctx,
        crate::opening::CreateCut {
            work_plane: None,
            host: Some(IdParam(host)),
            storey: None,
            points: points.to_vec(),
            arcs: None,
            name: None,
            mode: None,
        },
    )?;
    Ok(made.opening.0)
}

/// The outline moved out by `by`, its corners mitred. The outline runs counterclockwise.
fn outward(points: &[P], by: f64) -> Vec<P> {
    let n = points.len();
    let normal = |a: P, b: P| {
        let long = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.0e-9);
        [(b[1] - a[1]) / long, (a[0] - b[0]) / long]
    };
    (0..n)
        .filter_map(|k| {
            let (a, p, b) = (
                points.get((k + n - 1) % n)?,
                points.get(k)?,
                points.get((k + 1) % n)?,
            );
            let (u, v) = (normal(*a, *p), normal(*p, *b));
            let scale = by / (1.0 + u[0] * v[0] + u[1] * v[1]).max(0.2);
            Some([p[0] + (u[0] + v[0]) * scale, p[1] + (u[1] + v[1]) * scale])
        })
        .collect()
}

#[allow(clippy::too_many_lines, reason = "one step after the other")]
fn pool(ctx: &mut Context<'_>, p: CreatePool) -> Result<PoolCreated> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let snapshot = ctx.snapshot().clone();
    let [depth, thick, below, offset] = [
        meters(ctx, p.depth.as_ref(), 1.5)?,
        meters(ctx, p.thickness.as_ref(), 0.25)?,
        meters(ctx, p.below.as_ref(), 0.1)?,
        meters(ctx, p.offset.as_ref(), 0.0)?,
    ];
    let hours = p.turnover.unwrap_or(6.0);
    let mut points = p.points;
    let area = floor::signed_area(&points);
    let fits = (0.3..=6.0).contains(&depth)
        && (0.1..=1.0).contains(&thick)
        && (0.0..depth).contains(&below)
        && (0.5..=48.0).contains(&hours)
        && area.is_finite()
        && area.abs() >= 1.0;
    if !fits {
        return Err(Error::new(PARAMS_INVALID));
    }
    if area < 0.0 {
        points.reverse();
    }
    let stairs = if p.steps {
        // The side that was drawn first stays the first one.
        let side = if area < 0.0 {
            [points[points.len() - 2], points[points.len() - 1]]
        } else {
            [points[0], points[1]]
        };
        Some(PoolSteps::at(side, &points, depth)?)
    } else {
        None
    };
    let level =
        spatial::get(&snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(&snapshot, &s));
    let shell = outward(&points, thick);
    // A floor the basin hangs in gets its opening first.
    let mut openings = Vec::new();
    for object in spatial::objects(&snapshot, FLOOR) {
        let Some(made) = floor::Derived::of(&snapshot, &object) else {
            continue;
        };
        let within = made.top > level + offset - depth && made.top < level + offset + 0.3;
        if within && points.iter().any(|q| made.boundary.contains(*q)) {
            openings.push(IdParam(cut(ctx, object.id, &shell)?));
        }
    }
    let quantity = |v: f64| Some(QuantityParam::Si(v));
    let turkish = language(ctx).starts_with("tr");
    let base = if turkish {
        "Havuz tabanı"
    } else {
        "Pool bottom"
    };
    let floors = spatial::objects(&snapshot, FLOOR);
    let taken = |name: &str| {
        floors
            .iter()
            .any(|f| archbuilder_model::types::text(&f.values, 0) == Some(name))
    };
    // The first pool has no number.
    let name = if taken(base) {
        (2..=u32::MAX)
            .map(|n| format!("{base} {n}"))
            .find(|n| !taken(n))
    } else {
        Some(base.to_owned())
    };
    let made = crate::floor::create_floor(
        ctx,
        crate::floor::CreateFloor {
            storey: Some(IdParam(storey)),
            points: Some(shell),
            thickness: quantity(thick),
            offset: quantity(offset - depth),
            name,
            ..Default::default()
        },
    )?;
    let mut elements = vec![made.floor];
    let line = outward(&points, thick / 2.0);
    for (a, b) in line.iter().zip(line.iter().cycle().skip(1)) {
        let wall = crate::wall::CreateWall {
            start: *a,
            end: *b,
            storey: Some(IdParam(storey)),
            thickness: quantity(thick),
            height: quantity(depth),
            base_offset: quantity(offset - depth),
            ..Default::default()
        };
        elements.push(crate::wall::create_wall(ctx, wall)?.wall);
    }
    elements.push(IdParam(water(
        ctx,
        storey,
        &points,
        (depth - below, offset - depth),
        turkish,
    )?));
    if let Some(steps) = stairs {
        elements.push(IdParam(steps.build(
            ctx,
            storey,
            offset - depth,
            turkish,
        )?));
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(elements.iter().map(|e| e.0).collect());
    let volume = area.abs() * (depth - below);
    Ok(PoolCreated {
        elements,
        openings,
        area: area.abs(),
        volume,
        flow: volume / hours,
    })
}

/// The width of the steps of a pool, the depth of a tread and the highest riser, in meters.
const STEPS_WIDE: f64 = 2.0;
const TREAD: f64 = 0.3;
const RISER: f64 = 0.2;

/// Steps down into a pool: the corner at the edge, the direction along it and the measures.
struct PoolSteps {
    corner: P,
    along: P,
    width: f64,
    count: u32,
    riser: f64,
}

impl PoolSteps {
    /// Steps at the middle of `side` of the counterclockwise outline `points`.
    fn at([a, b]: [P; 2], points: &[P], depth: f64) -> Result<Self> {
        let refused = || Error::new(codes::POOL_STEPS);
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        if long < 0.8 {
            return Err(refused());
        }
        let along = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let width = STEPS_WIDE.min(long - 2.0 * FREE);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most thirty"
        )]
        let count = (depth / RISER - 1.0e-9).ceil().max(2.0) as u32;
        let start = (long - width) / 2.0;
        let corner = [
            a[0] + along[0] * start - along[1] * FREE,
            a[1] + along[1] * start + along[0] * FREE,
        ];
        let run = TREAD * f64::from(count - 1);
        // They must not leave the basin: no side of it may cross theirs.
        let reach = [0.0, width].map(|u| {
            [
                corner[0] + along[0] * u - along[1] * run,
                corner[1] + along[1] * u + along[0] * run,
            ]
        });
        let foot = [
            corner,
            [corner[0] + along[0] * width, corner[1] + along[1] * width],
            reach[1],
            reach[0],
        ];
        let inside = |p: P| archbuilder_model::wall::inside_outline(points, p);
        let cross =
            |a: P, b: P, c: P| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let meets = |a: P, b: P, c: P, d: P| {
            cross(a, b, c) * cross(a, b, d) < 0.0 && cross(c, d, a) * cross(c, d, b) < 0.0
        };
        let sides = |of: &[P]| -> Vec<[P; 2]> {
            let next = of.iter().cycle().skip(1);
            of.iter().zip(next).map(|(a, b)| [*a, *b]).collect()
        };
        let crossed = sides(&foot)
            .iter()
            .any(|s| sides(points).iter().any(|o| meets(s[0], s[1], o[0], o[1])));
        if crossed || !foot.into_iter().all(inside) {
            return Err(refused());
        }
        Ok(Self {
            corner,
            along,
            width,
            count,
            riser: depth / f64::from(count),
        })
    }

    fn build(
        &self,
        ctx: &mut Context<'_>,
        storey: ObjectId,
        offset: f64,
        turkish: bool,
    ) -> Result<ObjectId> {
        let base = if turkish {
            "Havuz basamağı"
        } else {
            "Pool steps"
        };
        let name = free_name(ctx.snapshot(), base);
        let mut def = empty(ctx, None, name)?;
        for k in 1..self.count {
            let out = TREAD * f64::from(self.count - k);
            let z = [k - 1, k].map(|n| self.riser * f64::from(n));
            block(&mut def, [[0.0, self.width], [0.0, out], z], "Concrete");
        }
        let kind = load(ctx, &def)?.1;
        let turn = self.along[1].atan2(self.along[0]);
        put(
            ctx,
            storey,
            kind,
            (self.corner, turn, offset),
            [0.0, 0.0],
            BTreeMap::new(),
        )
    }
}

/// How far the water stays off its basin, in meters.
const FREE: f64 = 0.005;

/// The water of a basin, with its material.
fn water(
    ctx: &mut Context<'_>,
    storey: ObjectId,
    points: &[P],
    (high, offset): (f64, f64),
    turkish: bool,
) -> Result<ObjectId> {
    let (slot, base) = if turkish {
        ("Su", "Havuz suyu")
    } else {
        ("Water", "Pool water")
    };
    if Library::of(ctx.snapshot()).get(slot).is_none() {
        // Clear like glass, blue, and without its figures.
        let water = Material {
            density: 1000.0,
            conductivity: 0.6,
            heat_capacity: 4186.0,
            carbon_factor: 0.0,
            color: arc_base::Color::new(0.05, 0.35, 0.55, 1.0),
            transparency: 0.45,
            ..Material::of_class(slot, Class::Glass)
        };
        crate::material::add(ctx, &water)?;
    }
    let low = points
        .iter()
        .fold([f64::INFINITY; 2], |l, p| [l[0].min(p[0]), l[1].min(p[1])]);
    let name = free_name(ctx.snapshot(), base);
    let mut def = empty(ctx, None, name)?;
    // A hair off the walls and the bottom: faces in one plane flicker through each other.
    let own = outward(points, -FREE);
    let own = own.iter().map(|p| [p[0] - low[0], p[1] - low[1]]);
    prism(&mut def, own.collect(), [FREE, high], slot);
    let kind = load(ctx, &def)?.1;
    put(
        ctx,
        storey,
        kind,
        (low, 0.0, offset),
        [0.0, 0.0],
        BTreeMap::new(),
    )
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-fireplace-place-label",
    };
    let description = Msg {
        message_id: "ab-cmd-fireplace-place-description",
    };
    registry.register(CommandSpec::new(
        FIREPLACE_PLACE,
        label.message_id,
        description.message_id,
        fireplace,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-pool-create-label",
    };
    let description = Msg {
        message_id: "ab-cmd-pool-create-description",
    };
    let first = Msg {
        message_id: "ab-prompt-pool-first",
    };
    let next = Msg {
        message_id: "ab-prompt-pool-next",
    };
    registry.register(
        CommandSpec::new(POOL_CREATE, label.message_id, description.message_id, pool).with_prompt(
            Arc::new(PointsPrompts {
                first: first.message_id,
                next: next.message_id,
                least: 3,
                keep: &[
                    "storey",
                    "depth",
                    "thickness",
                    "below",
                    "offset",
                    "turnover",
                    "steps",
                ],
                shapes: true,
            }),
        ),
    )
}
