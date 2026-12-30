//! The plan drawing of the building services. In a mechanical or electrical plan devices are their
//! symbols, pipes and ducts are told apart by color and line type, and everywhere a circuit is
//! drawn as arcs from device to device with a home run toward its board.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use arc_base::{Color, ObjectId, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_draft::linetype::{DashOptions, Dashes, Element, Pattern, dashes};
use arc_draft::types::ElementKind;
use arc_geom::{Curve2, Polyline2, PolylineVertex};
use arc_view::{ClassStyles, DetailLevel, LineStyle, SourceObject, Symbol, VisibilityClass};

use super::symbols::{Place, Signs, Stroke};
use super::{AREA_KEY, DISCIPLINE_VIEW, PlanSource, curve, weight};
use crate::circuit::{Circuit, board_names};
use crate::cleanup::{Store, cached};
use crate::family::loaded::Component;
use crate::run::{Class, Domain, Shape};
use crate::section_datums::DatumText;
use crate::view::Category;
use crate::{crop, spatial, types, view_settings};

/// Drawing colors are those of a dark canvas: white prints black.
const INK: Color = Color::new(1.0, 1.0, 1.0, 1.0);
/// The height of a circuit number and of a size on paper, in millimeters.
const TEXT: f64 = 1.8;
/// The height of a room name on a services plan, in millimeters of paper.
const ROOM_TEXT: f64 = 2.0;
/// A vertical piece at least this long is a riser; a shorter one is a drop to a device.
const RISER: f64 = 1.5;
/// The bulge of a wire: its sagitta is a tenth of its chord, up to [`SAG`].
const WIRE_BULGE: f64 = 0.2;
/// The largest sagitta of a wire on paper, in millimeters.
const SAG: f64 = 5.0;
/// Devices farther apart than this are not joined on the plan: each group has its home run.
const LONG_WIRE: f64 = 8.5;
/// The sub-key of the first piece of a dashed line.
const DASH_KEY: u32 = 1000;
/// The most dashes of one line.
const MAX_DASHES: usize = 2_000;

/// The line of a system on paper: dash, gap, … in millimeters (empty: continuous) and the width
/// at 1:100. Each class differs from the others without its color.
#[must_use]
pub fn system_line(class: Option<Class>) -> (&'static [f64], f64) {
    match class {
        Some(Class::ColdWater) => (&[5.0, 1.0, 0.4, 1.0], 0.4),
        Some(Class::HotWater) => (&[5.0, 1.0, 0.4, 1.0, 0.4, 1.0], 0.4),
        Some(Class::Circulation) => (&[2.0, 0.8, 0.4, 0.8, 0.4, 0.8], 0.35),
        Some(Class::HeatingSupply) => (&[], 0.35),
        Some(Class::HeatingReturn) => (&[2.5, 1.2], 0.35),
        Some(Class::ChilledSupply) => (&[9.0, 1.5, 0.4, 1.5], 0.35),
        Some(Class::ChilledReturn) => (&[6.0, 1.0, 1.0, 1.0], 0.25),
        Some(Class::Soil) => (&[], 0.6),
        Some(Class::Rain) => (&[8.0, 1.5, 2.0, 1.5], 0.45),
        Some(Class::Vent) => (&[1.0, 1.0], 0.3),
        Some(Class::Gas) => (&[6.0, 1.0, 1.0, 1.0, 1.0, 1.0], 0.35),
        Some(Class::Fire) => (&[9.0, 3.0], 0.45),
        Some(Class::Return) => (&[3.0, 1.5], 0.25),
        Some(Class::Exhaust) => (&[1.0, 1.0], 0.3),
        Some(Class::Outside) => (&[6.0, 1.5, 1.5, 1.5], 0.25),
        _ => (&[], 0.25),
    }
}

/// The pieces of `line` dashed with `pattern` millimeters of paper (`paper` model meters each).
#[must_use]
pub fn dash_pieces(line: &Curve2, pattern: &[f64], paper: f64) -> Vec<Curve2> {
    let elements = (0_u32..)
        .zip(pattern)
        .map(|(k, mm)| Element {
            kind: if k % 2 == 0 {
                ElementKind::Dash
            } else {
                ElementKind::Gap
            },
            length: mm * paper,
        })
        .collect();
    let options = DashOptions {
        max_dashes: MAX_DASHES,
        ..DashOptions::default()
    };
    let pieces = Pattern::new(elements)
        .ok()
        .and_then(|p| dashes(line, &p, &options, &Tolerance::DEFAULT).ok());
    match pieces {
        Some(Dashes::Pieces(pieces)) if !pattern.is_empty() => pieces
            .iter()
            .filter_map(|d| match arc_draft::clip::piece(line, d.t0, d.t1) {
                Ok(arc_draft::clip::Piece::Curve(c)) => Some(c),
                _ => None,
            })
            .collect(),
        _ => vec![line.clone()],
    }
}

pub(super) fn bent(
    (points, closed): &Stroke,
    place: impl Fn([f64; 2]) -> [f64; 2],
) -> Option<Curve2> {
    let vertices = points
        .iter()
        .map(|&[x, y, bulge]| {
            let p = place([x, y]);
            PolylineVertex::new(arc_base::math::Point2::new(p[0], p[1]), bulge)
        })
        .collect();
    Polyline2::new(vertices, *closed).ok().map(Curve2::Polyline)
}

fn solid(color: Color, width: f64, scale: f64) -> LineStyle {
    LineStyle::solid(color).with_lineweight(Some(weight(width, scale)))
}

/// The line styles of a service drawn in `color`.
fn service_styles(color: Color, scale: f64) -> ClassStyles {
    ClassStyles::default()
        .with(VisibilityClass::Visible, Some(solid(color, 0.3, scale)))
        .with(VisibilityClass::Overhead, Some(solid(color, 0.18, scale)))
}

// ----- wiring -----------------------------------------------------------------------------------

/// A device a circuit connects.
#[derive(Debug, Clone, Copy)]
struct Node {
    id: ObjectId,
    /// The middle of its symbol.
    at: [f64; 2],
    /// How far the symbol reaches.
    r: f64,
    /// The way off its wall, when it stands on one.
    into: Option<[f64; 2]>,
}

/// An arc from a point to another with a bulge.
type Wire = ([f64; 2], [f64; 2], f64);

/// The wires of one circuit on a storey.
#[derive(Debug, Default)]
struct Wiring {
    wires: Vec<Wire>,
    /// Each home run: the head of its arrow and where the board and circuit are written.
    homes: Vec<([[f64; 2]; 3], [f64; 2])>,
}

fn unit(v: [f64; 2]) -> Option<[f64; 2]> {
    let l = v[0].hypot(v[1]);
    (l > 1.0e-9).then(|| [v[0] / l, v[1] / l])
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn crosses(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// The walls a straight line from `a` to `b` goes through.
fn walls_between(walls: &[Vec<[f64; 2]>], a: [f64; 2], b: [f64; 2]) -> f64 {
    let count = walls
        .iter()
        .filter(|w| {
            w.iter()
                .zip(w.iter().cycle().skip(1))
                .any(|(c, d)| crosses(a, b, *c, *d))
        })
        .count();
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

/// The arc from `from` to `node`, bulging to the side farther from a wall.
fn arc(from: &Node, node: &Node, signs: &Signs, paper: f64) -> Option<Wire> {
    let d = unit([node.at[0] - from.at[0], node.at[1] - from.at[1]])?;
    if dist(from.at, node.at) <= from.r + node.r {
        return None;
    }
    let a = [from.at[0] + d[0] * from.r, from.at[1] + d[1] * from.r];
    let b = [node.at[0] - d[0] * node.r, node.at[1] - d[1] * node.r];
    let chord = dist(a, b);
    let bulge = WIRE_BULGE.min(2.0 * SAG * paper / chord);
    let sag = bulge * chord / 2.0;
    let room = |side: f64| {
        let mid = [
            f64::midpoint(a[0], b[0]) + d[1] * sag * side,
            f64::midpoint(a[1], b[1]) - d[0] * sag * side,
        ];
        signs.face(mid).map_or(f64::INFINITY, |f| f.0)
    };
    let side = if room(-1.0) > room(1.0) + 1.0e-6 {
        -1.0
    } else {
        1.0
    };
    Some((a, b, bulge * side))
}

/// The arcs of a circuit: the shortest tree over its devices, which keeps to a room where it can
/// (a wall between counts as three more meters), and from the device of each group nearest the
/// board a home run toward it.
fn wiring(nodes: &[Node], board: Option<[f64; 2]>, signs: &Signs, paper: f64) -> Wiring {
    let mut out = Wiring::default();
    let walls = signs.walls();
    let cost = |a: [f64; 2], b: [f64; 2]| dist(a, b) + 3.0 * walls_between(walls, a, b);
    let Some(first) = nodes.first() else {
        return out;
    };
    let mut groups = vec![vec![*first]];
    // Prim: the cheapest way of each device to the tree, as (device, cost, from, its group).
    let mut open: Vec<(Node, f64, Node, usize)> = nodes
        .iter()
        .skip(1)
        .map(|n| (*n, cost(first.at, n.at), *first, 0))
        .collect();
    while let Some(next) = (0..open.len()).min_by(|a, b| {
        let d = |i: &usize| open.get(*i).map_or(f64::INFINITY, |o| o.1);
        d(a).total_cmp(&d(b))
    }) {
        let (node, _, from, mut group) = open.swap_remove(next);
        if dist(from.at, node.at) > LONG_WIRE {
            group = groups.len();
            groups.push(Vec::new());
        } else {
            out.wires.extend(arc(&from, &node, signs, paper));
        }
        if let Some(g) = groups.get_mut(group) {
            g.push(node);
        }
        for o in &mut open {
            let c = cost(node.at, o.0.at);
            if c < o.1 {
                (o.1, o.2, o.3) = (c, node, group);
            }
        }
    }
    let Some(board) = board else {
        return out;
    };
    for group in groups {
        let Some(root) = group
            .iter()
            .min_by(|a, b| cost(a.at, board).total_cmp(&cost(b.at, board)))
        else {
            continue;
        };
        let mut d = unit([board[0] - root.at[0], board[1] - root.at[1]]).unwrap_or([0.0, -1.0]);
        if let Some(n) = root.into
            && d[0] * n[0] + d[1] * n[1] < 0.4
        {
            d = unit([d[0] + 1.2 * n[0], d[1] + 1.2 * n[1]]).unwrap_or(n);
        }
        let a = [root.at[0] + d[0] * root.r, root.at[1] + d[1] * root.r];
        let b = [a[0] + d[0] * 7.0 * paper, a[1] + d[1] * 7.0 * paper];
        out.wires.push((a, b, WIRE_BULGE));
        // The arc ends turned by twice the angle of its bulge.
        let (sin, cos) = (2.0 * WIRE_BULGE.atan()).sin_cos();
        let t = [d[0] * cos - d[1] * sin, d[0] * sin + d[1] * cos];
        let barb = |side: f64| {
            let (sin, cos) = (0.45 * side).sin_cos();
            [
                b[0] - (t[0] * cos - t[1] * sin) * 2.0 * paper,
                b[1] - (t[0] * sin + t[1] * cos) * 2.0 * paper,
            ]
        };
        let label = [b[0] + t[0] * 2.5 * paper, b[1] + t[1] * 2.5 * paper];
        out.homes.push(([barb(1.0), b, barb(-1.0)], label));
    }
    out
}

/// The device `id` as its symbol stands on the plan.
fn node_of(snapshot: &Snapshot, signs: &Signs, id: ObjectId, paper: f64) -> Option<Node> {
    let object =
        spatial::get(snapshot, id).filter(|_| !crate::phase::is_demolished(snapshot, id))?;
    let component = Component::of(&object)?;
    let made = signs.place(snapshot, &component).map_or_else(
        || {
            let outline = crate::family::loaded::outline(snapshot, &component);
            let count = f64::from(u32::try_from(outline.len().max(1)).unwrap_or(1));
            let at = outline
                .iter()
                .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
            Node {
                id,
                at: [at[0] / count, at[1] / count],
                r: 0.0,
                into: None,
            }
        },
        |p| {
            let (at, r) = p.middle(paper);
            Node {
                id,
                at,
                r,
                into: p.walled.then_some(p.into),
            }
        },
    );
    Some(made)
}

/// The devices of `circuit` on `storey` and where its board is.
fn circuit_nodes(
    snapshot: &Snapshot,
    signs: &Signs,
    circuit: &Circuit,
    paper: f64,
) -> (Vec<Node>, Option<[f64; 2]>) {
    let node = |id: ObjectId| node_of(snapshot, signs, id, paper);
    (
        circuit.loads.iter().filter_map(|id| node(*id)).collect(),
        circuit.panel.and_then(node).map(|n| n.at),
    )
}

// ----- labels -----------------------------------------------------------------------------------

/// A box on paper a text must stay clear of: min x, min y, max x, max y.
type Area = [f64; 4];

/// The room a text of `chars` characters takes about its middle, turned by `rotation`.
fn text_box(at: [f64; 2], chars: usize, height: f64, rotation: f64) -> Area {
    let width = 0.6 * height * f64::from(u32::try_from(chars).unwrap_or(u32::MAX));
    let (sin, cos) = rotation.sin_cos();
    let w = (cos * width).abs() + (sin * height).abs();
    let h = (sin * width).abs() + (cos * height).abs();
    [
        at[0] - w / 2.0,
        at[1] - h / 2.0,
        at[0] + w / 2.0,
        at[1] + h / 2.0,
    ]
}

fn overlaps(a: &Area, b: &Area) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Whether the line from `a` to `b` passes through `area`.
fn through(area: &Area, a: [f64; 2], b: [f64; 2]) -> bool {
    let [x0, y0, x1, y1] = *area;
    let inside = |p: [f64; 2]| p[0] > x0 && p[0] < x1 && p[1] > y0 && p[1] < y1;
    inside(a)
        || inside(b)
        || [
            ([x0, y0], [x1, y1]),
            ([x0, y1], [x1, y0]),
            ([x0, y0], [x1, y0]),
        ]
        .iter()
        .any(|(c, d)| crosses(a, b, *c, *d))
}

/// The texts placed so far and what they keep clear of.
struct Labels {
    taken: Vec<Area>,
    height: f64,
    muted: bool,
    out: Vec<DatumText>,
}

impl Labels {
    /// Writes `text` at the first of `places` that is free; whether there was one.
    fn put(
        &mut self,
        source: ObjectId,
        text: &str,
        places: &[([f64; 2], f64)],
        busy: &[([f64; 2], [f64; 2])],
    ) -> bool {
        let free = places.iter().find_map(|&(at, rotation)| {
            let area = text_box(at, text.chars().count(), self.height, rotation);
            (!self.taken.iter().any(|t| overlaps(t, &area))
                && !busy.iter().any(|(a, b)| through(&area, *a, *b)))
            .then_some((at, rotation, area))
        });
        let Some((at, rotation, area)) = free else {
            return false;
        };
        self.taken.push(area);
        self.out.push(DatumText {
            source,
            at,
            height: self.height,
            name: text.to_owned(),
            elevation: None,
            centered: true,
            right: false,
            rotation,
            muted: self.muted,
        });
        true
    }
}

/// Where `run` rises or falls through much of a storey.
pub(super) fn risers(run: &crate::run::Run) -> Vec<[f64; 2]> {
    let mut out: Vec<([f64; 2], f64, f64)> = Vec::new();
    for w in run.path.windows(2) {
        let [a, b] = [w[0], w[1]];
        if dist([a[0], a[1]], [b[0], b[1]]) > 1.0e-4 {
            continue;
        }
        let (lo, hi) = (a[2].min(b[2]), a[2].max(b[2]));
        match out.iter_mut().find(|r| dist(r.0, [a[0], a[1]]) <= 1.0e-4) {
            Some(r) => (r.1, r.2) = (r.1.min(lo), r.2.max(hi)),
            None => out.push(([a[0], a[1]], lo, hi)),
        }
    }
    out.iter()
        .filter(|r| r.2 - r.1 >= RISER)
        .map(|r| r.0)
        .collect()
}

/// The diameter a pipe is called by, in millimeters: the nominal size next to its outer diameter.
fn nominal(diameter: f64) -> u32 {
    let mm = diameter * 1000.0;
    [
        (12.5, 10),
        (17.5, 15),
        (27.0, 20),
        (34.0, 25),
        (43.0, 32),
        (49.0, 40),
        (61.0, 50),
        (77.0, 65),
        (91.0, 80),
        (116.0, 100),
        (141.0, 125),
        (170.0, 150),
    ]
    .iter()
    .find(|(to, _)| mm <= *to)
    .map_or_else(
        || {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a diameter of a few meters in millimeters"
            )]
            let whole = mm.round() as u32;
            whole
        },
        |(_, n)| *n,
    )
}

/// The size written on a run: `DN50` for a pipe, `ø200` or `400x200` for a duct.
#[must_use]
pub fn size_text(run: &crate::run::Run) -> String {
    match (run.domain, run.shape) {
        (Domain::Pipe, _) => format!("DN{}", nominal(run.diameter)),
        (_, Shape::Round) => format!("ø{:.0}", run.diameter * 1000.0),
        _ => format!("{:.0}x{:.0}", run.width * 1000.0, run.height * 1000.0),
    }
}

static LABELS: Store<Vec<DatumText>> = Mutex::new(Vec::new());

/// The texts of the services on the mechanical or electrical plan view `view`: circuit numbers at
/// the devices, the board and circuit at each home run, sizes on the longer pipes and ducts. No
/// text covers another or a symbol. On any other plan that draws the site: the heights of the main
/// contour lines. They are made again only when what the drawing reads changed.
#[must_use]
pub fn service_labels(snapshot: &Snapshot, view: &Arc<Object>) -> Arc<Vec<DatumText>> {
    let mut deps = super::deps(snapshot, view, super::Pass::Geometry);
    let Some(electrical) = discipline(snapshot, view.id) else {
        return cached(&LABELS, view.id, 1, deps, || contour_labels(snapshot, view));
    };
    deps.extend(spatial::objects(snapshot, types::ROOM));
    // The switches of the lamps are kept with the settings of the project.
    deps.extend(spatial::objects(snapshot, types::PROJECT));
    cached(&LABELS, view.id, 0, deps, || {
        made_labels(snapshot, view, electrical)
    })
}

/// The heights on the main contour lines of the terrains, once per line, on a view that draws the
/// site; on every line where a terrain rises over fewer than two main ones.
fn contour_labels(snapshot: &Snapshot, view: &Object) -> Vec<DatumText> {
    use crate::topo::{Terrain, contours, draws_site, graded};
    use crate::types::TERRAIN;
    let (Some(settings), Some((storey, ..))) = (
        crate::view::settings_of(snapshot, view),
        crate::view::levels_of(snapshot, view),
    ) else {
        return Vec::new();
    };
    let site = super::discipline(snapshot, view.id).is_some_and(|d| d == "site");
    if !(site || draws_site(snapshot, storey) && !super::unmarked(snapshot, view.id)) {
        return Vec::new();
    }
    let crop = crate::crop::of(&crate::crop::effective(snapshot, view).values);
    let height = TEXT * settings.scale / 1000.0;
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, TERRAIN) {
        let shown = Terrain::from_values(&object.values).zip(graded(snapshot, &object).ok());
        let Some((terrain, graded)) = shown.filter(|_| !settings.hidden.contains(&object.id))
        else {
            continue;
        };
        // The longest piece of each line inside the crop carries its height.
        let mut lines: BTreeMap<i64, (f64, [[f64; 2]; 2])> = BTreeMap::new();
        for c in contours(&graded.pieces, terrain.interval) {
            let [a, b] = c.ends;
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            let middle = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
            #[expect(clippy::cast_possible_truncation, reason = "a bounded level number")]
            let level = (c.z / terrain.interval).round() as i64;
            let best = lines.get(&level).map_or(0.0, |l| l.0);
            if length > best && crop.as_ref().is_none_or(|c| c.contains(middle)) {
                lines.insert(level, (length, c.ends));
            }
        }
        let main = lines.keys().filter(|l| *l % 5 == 0).count() > 1;
        for (level, (length, [a, b])) in lines {
            if (main && level % 5 != 0) || length < 1.0e-6 {
                continue;
            }
            // Read from below or from the right, and just above the line.
            let mut u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
            if u[0] < -1.0e-9 || (u[0].abs() <= 1.0e-9 && u[1] < 0.0) {
                u = [-u[0], -u[1]];
            }
            let up = height * 0.8;
            #[expect(clippy::cast_precision_loss, reason = "a bounded level number")]
            let z = level as f64 * terrain.interval;
            out.push(DatumText {
                source: object.id,
                at: [
                    f64::midpoint(a[0], b[0]) - u[1] * up,
                    f64::midpoint(a[1], b[1]) + u[0] * up,
                ],
                height,
                name: String::new(),
                elevation: Some(z),
                centered: true,
                right: false,
                rotation: u[1].atan2(u[0]),
                muted: false,
            });
        }
    }
    out
}

fn made_labels(snapshot: &Snapshot, view: &Object, electrical: bool) -> Vec<DatumText> {
    let (Some(settings), Some((storey, ..))) = (
        crate::view::settings_of(snapshot, view),
        crate::view::levels_of(snapshot, view),
    ) else {
        return Vec::new();
    };
    let paper = settings.scale / 1000.0;
    let mut labels = Labels {
        taken: Vec::new(),
        height: TEXT * paper,
        muted: false,
        out: Vec::new(),
    };
    let signs = Signs::of(snapshot, storey);
    for component in spatial::children(snapshot, types::COMPONENT, storey) {
        let Some(component) = Component::of(&component) else {
            continue;
        };
        if let Some(place) = signs.place(snapshot, &component) {
            let ([x, y], r) = place.middle(paper);
            // A device drawn at its true size takes its whole outline.
            labels.taken.push(if place.sign.true_size() {
                let points = place
                    .sign
                    .strokes(paper, place.half)
                    .into_iter()
                    .flat_map(|(points, _)| points)
                    .map(|p| place.point([p[0], p[1]]));
                points.fold([x, y, x, y], |b, p| {
                    [
                        b[0].min(p[0]),
                        b[1].min(p[1]),
                        b[2].max(p[0]),
                        b[3].max(p[1]),
                    ]
                })
            } else {
                [x - r, y - r, x + r, y + r]
            });
        } else if !electrical {
            // Sanitary fixtures stand in the way of a size too.
            labels.taken.extend(signs.bounds(snapshot, &component));
        }
    }
    // The rooms first: every other text keeps clear of where it is written.
    // The wiring is made once: the room names keep off it and the circuits are written by it.
    let wired: Vec<Wired> = if electrical {
        circuits_of(snapshot, storey)
            .map(|circuit| {
                let (nodes, board) = circuit_nodes(snapshot, &signs, &circuit, paper);
                let made = wiring(&nodes, board, &signs, paper);
                Wired {
                    circuit,
                    nodes,
                    made,
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    room_names(snapshot, &signs, storey, (paper, &wired), &mut labels);
    if electrical {
        circuit_labels(snapshot, &signs, (storey, &wired), paper, &mut labels);
    } else {
        run_labels(snapshot, &signs, storey, paper, &mut labels);
    }
    let crop = crop::of(&view.values);
    let hidden = &settings.hidden;
    labels
        .out
        .retain(|t| crop.as_ref().is_none_or(|c| c.contains(t.at)) && !hidden.contains(&t.source));
    labels.out
}

/// The circuits fed from a board on `storey`.
fn circuits_of(snapshot: &Snapshot, storey: ObjectId) -> impl Iterator<Item = Circuit> + '_ {
    crate::circuit::all(snapshot).into_iter().filter(move |c| {
        c.panel
            .and_then(|p| spatial::get(snapshot, p))
            .is_some_and(|p| p.header.owner == Some(storey))
    })
}

/// A circuit of a storey with what is drawn for it.
struct Wired {
    circuit: Circuit,
    nodes: Vec<Node>,
    made: Wiring,
}

/// The lines of the services of `storey`, which a room name keeps off: the wires as their two
/// halves, and the runs.
fn service_lines(
    snapshot: &Snapshot,
    storey: ObjectId,
    wired: &[Wired],
) -> Vec<([f64; 2], [f64; 2])> {
    let mut out = Vec::new();
    for &(a, b, bulge) in wired.iter().flat_map(|w| &w.made.wires) {
        // The top of the arc stands off the chord by half the chord times the bulge.
        let mid = [
            f64::midpoint(a[0], b[0]) + (b[1] - a[1]) * bulge / 2.0,
            f64::midpoint(a[1], b[1]) - (b[0] - a[0]) * bulge / 2.0,
        ];
        out.extend([(a, mid), (mid, b)]);
    }
    for d in spatial::children(snapshot, types::RUN, storey)
        .iter()
        .filter_map(|o| crate::run::derived(snapshot, o))
        .filter(|d| matches!(d.run.domain, Domain::Duct | Domain::Pipe))
    {
        out.extend(
            d.run
                .path
                .windows(2)
                .map(|w| ([w[0][0], w[0][1]], [w[1][0], w[1][1]])),
        );
    }
    out
}

/// The name and number of each room, small and gray, at its point or as near as it is free; the
/// number alone where the name does not fit.
fn room_names(
    snapshot: &Snapshot,
    signs: &Signs,
    storey: ObjectId,
    (paper, wired): (f64, &[Wired]),
    labels: &mut Labels,
) {
    let walls = wall_edges(signs);
    let mut busy = walls.clone();
    busy.extend(service_lines(snapshot, storey, wired));
    (labels.height, labels.muted) = (ROOM_TEXT * paper, true);
    for object in spatial::children(snapshot, types::ROOM, storey) {
        let Some(room) = crate::room::Room::from_values(&object.values) else {
            continue;
        };
        let full = match &room.number {
            Some(n) => format!("{}  {n}", room.name),
            None => room.name.clone(),
        };
        let [x, y] = room.point;
        let h = ROOM_TEXT * paper;
        let places = [
            (0.0, 0.0),
            (0.0, 2.0),
            (0.0, -2.0),
            (0.0, 4.0),
            (0.0, -4.0),
            (4.0, 0.0),
            (-4.0, 0.0),
            (4.0, 3.0),
            (-4.0, -3.0),
            (0.0, 6.5),
            (0.0, -6.5),
        ]
        .map(|(dx, dy)| ([x + dx * h, y + dy * h], 0.0));
        let short = room.number.as_deref().unwrap_or(&room.name);
        // Clear of the lines of the services where there is such a place; a whole name over a
        // line says more than a number beside it.
        let _placed = labels.put(object.id, &full, &places, &busy)
            || labels.put(object.id, &full, &places, &walls)
            || labels.put(object.id, short, &places, &busy)
            || labels.put(object.id, short, &places, &walls);
    }
    (labels.height, labels.muted) = (TEXT * paper, false);
}

/// The sides of the walls' outlines.
fn wall_edges(signs: &Signs) -> Vec<([f64; 2], [f64; 2])> {
    signs
        .walls()
        .iter()
        .flat_map(|w| w.iter().zip(w.iter().cycle().skip(1)))
        .map(|(a, b)| (*a, *b))
        .collect()
}

fn circuit_labels(
    snapshot: &Snapshot,
    signs: &Signs,
    (storey, wired): (ObjectId, &[Wired]),
    paper: f64,
    labels: &mut Labels,
) {
    let boards = board_names(snapshot);
    // The letter of its switch follows the number of a lamp.
    let mut letters = crate::switching::letters(snapshot, storey);
    let mut numbered = Vec::new();
    // Each board by its name, beside it.
    for (id, name) in &boards {
        let Some(place) = spatial::get(snapshot, *id)
            .filter(|o| o.header.owner == Some(storey))
            .and_then(|o| Component::of(&o))
            .and_then(|c| signs.place(snapshot, &c))
        else {
            continue;
        };
        let places = [[0.0, 5.0], [7.0, 1.5], [-7.0, 1.5], [0.0, 7.5]]
            .map(|p| (place.point([p[0] * paper, p[1] * paper]), 0.0));
        labels.put(*id, name, &places, &[]);
    }
    let walls = wall_edges(signs);
    // The home runs first: a plan is read from them.
    for Wired {
        circuit,
        nodes,
        made,
    } in wired
    {
        let Some(name) = circuit.panel.and_then(|p| boards.get(&p)) else {
            continue;
        };
        for &(_, at) in &made.homes {
            let text = format!("{name}/{}", circuit.slot);
            let step = 2.2 * paper;
            let places: Vec<_> = [0.0, 1.0, -1.0, 2.0, -2.0]
                .iter()
                .map(|k| ([at[0], at[1] + k * step], 0.0))
                .collect();
            // Off the walls where there is room for it.
            let _placed = labels.put(circuit.id, &text, &places, &walls)
                || labels.put(circuit.id, &text, &places, &[]);
        }
        for n in nodes {
            let letters = letters.remove(&n.id).unwrap_or_default();
            numbered.push((circuit.id, format!("{}{letters}", circuit.slot), *n));
        }
    }
    // The switches and lamps without a circuit have their letter alone.
    for (id, letters) in letters {
        numbered.extend(node_of(snapshot, signs, id, paper).map(|n| (id, letters, n)));
    }
    for (id, text, node) in numbered {
        let (gap, up) = (node.r + 1.2 * paper, node.r + 0.6 * paper);
        let [x, y] = node.at;
        // A device on a wall is numbered on the room side of it.
        let places = match node.into {
            Some([nx, ny]) => {
                let out = node.r + 1.3 * paper;
                [
                    (gap, 0.6 * paper),
                    (-gap, 0.6 * paper),
                    (0.0, out),
                    (gap, out),
                    (-gap, out),
                    (0.0, out + 2.0 * paper),
                ]
                .map(|(along, off)| [x + ny * along + nx * off, y - nx * along + ny * off])
            }
            None => [
                [x + gap, y - up],
                [x - gap, y - up],
                [x + gap, y + up],
                [x - gap, y + up],
                [x, y - up - 1.0 * paper],
                [x, y + up + 1.0 * paper],
            ],
        };
        // A text within a wall touches none of its sides.
        let places: Vec<_> = places
            .into_iter()
            .filter(|p| !signs.walls().iter().any(|w| super::inside(w, *p)))
            .map(|p| (p, 0.0))
            .collect();
        labels.put(id, &text, &places, &walls);
    }
}

fn run_labels(
    snapshot: &Snapshot,
    signs: &Signs,
    storey: ObjectId,
    paper: f64,
    labels: &mut Labels,
) {
    let runs: Vec<_> = spatial::children(snapshot, types::RUN, storey)
        .iter()
        .filter_map(|o| crate::run::derived(snapshot, o))
        .filter(|d| matches!(d.run.domain, Domain::Duct | Domain::Pipe))
        .collect();
    let lines: Vec<(ObjectId, [f64; 2], [f64; 2])> = runs
        .iter()
        .flat_map(|d| {
            let path = d.run.plan_path();
            path.windows(2)
                .filter_map(|w| Some((d.id, *w.first()?, *w.get(1)?)))
                .collect::<Vec<_>>()
        })
        .collect();
    // The longest first: they have the most places for their text.
    let mut pieces = lines.clone();
    pieces.sort_by(|a, b| dist(b.1, b.2).total_cmp(&dist(a.1, a.2)));
    let mut written: Vec<(String, Option<Class>, [f64; 2])> = Vec::new();
    for (id, a, b) in pieces {
        let Some(d) = runs.iter().find(|d| d.id == id) else {
            continue;
        };
        let text = size_text(&d.run);
        let length = dist(a, b);
        let count = f64::from(u32::try_from(text.chars().count()).unwrap_or(1));
        if length < 0.6 * TEXT * paper * count + 6.0 * paper {
            continue;
        }
        let class = d.system.as_ref().map(|s| s.class);
        let mid = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        // The same size of the same system is not repeated close by.
        if written
            .iter()
            .any(|w| w.0 == text && w.1 == class && dist(w.2, mid) < 45.0 * paper)
        {
            continue;
        }
        // Read from the left or from below.
        let mut angle = (b[1] - a[1]).atan2(b[0] - a[0]);
        if angle > std::f64::consts::FRAC_PI_2 + 1.0e-6 {
            angle -= std::f64::consts::PI;
        } else if angle < -std::f64::consts::FRAC_PI_2 + 1.0e-6 {
            angle += std::f64::consts::PI;
        }
        let off = d.run.outer().0 / 2.0 + TEXT * paper * 0.8;
        let (sin, cos) = angle.sin_cos();
        let places: Vec<_> = [0.5, 0.3, 0.7, 0.15, 0.85]
            .iter()
            .flat_map(|t| {
                [1.0, -1.0].map(|side| {
                    let p = [
                        a[0] + (b[0] - a[0]) * t - sin * off * side,
                        a[1] + (b[1] - a[1]) * t + cos * off * side,
                    ];
                    (p, angle)
                })
            })
            .collect();
        let mut busy: Vec<_> = lines
            .iter()
            .filter(|l| l.0 != id)
            .map(|l| (l.1, l.2))
            .collect();
        let others = busy.len();
        busy.extend(wall_edges(signs));
        // Clear of the walls too where there is such a place.
        if labels.put(id, &text, &places, &busy) || labels.put(id, &text, &places, &busy[..others])
        {
            written.push((text, class, mid));
        }
    }
}

/// Whether `view` is an electrical (`true`) or a mechanical (`false`) plan.
pub(super) fn discipline(snapshot: &Snapshot, view: ObjectId) -> Option<bool> {
    match view_settings::of_view(snapshot, view, DISCIPLINE_VIEW)?.as_str() {
        "electrical" => Some(true),
        "mechanical" => Some(false),
        _ => None,
    }
}

impl PlanSource<'_> {
    /// Meters of the model per millimeter of paper.
    fn paper(&self) -> f64 {
        self.scale / 1000.0
    }

    /// Whether the view is an electrical (`true`) or mechanical plan, which draws symbols.
    pub(super) fn discipline(&self) -> Option<bool> {
        self.view.and_then(|v| discipline(self.snapshot, v))
    }

    fn signs(&self) -> &Signs {
        self.signs
            .get_or_init(|| Signs::of(self.snapshot, self.storey))
    }

    /// The symbol of `component` in this view.
    pub(super) fn symbol_place(&self, object: &Object) -> Option<Place> {
        self.discipline()?;
        self.signs().place(self.snapshot, &Component::of(object)?)
    }

    /// Adds the strokes of `place` to `out`, black.
    pub(super) fn with_sign(&self, mut out: SourceObject, place: &Place) -> SourceObject {
        let style = solid(INK, 0.25, self.scale);
        for (k, stroke) in (0_u32..).zip(place.sign.strokes(self.paper(), place.half)) {
            if let Some(c) = bent(&stroke, |p| place.point(p)) {
                let key = if k == 0 { AREA_KEY } else { DASH_KEY + k };
                out = out.with_symbol(
                    Symbol::new(c, VisibilityClass::Visible, key).with_style(Some(style.clone())),
                );
            }
        }
        out
    }

    /// The services of this storey, and the runs of other storeys that pass through it.
    pub(super) fn service_ids(&self, out: &mut Vec<ObjectId>) {
        let s = self.snapshot;
        out.extend(
            spatial::children(s, types::RUN, self.storey)
                .iter()
                .map(|o| o.id),
        );
        out.extend(
            spatial::objects(s, types::RUN)
                .iter()
                .filter(|o| o.header.owner != Some(self.storey))
                .filter(|o| {
                    crate::run::derived(s, o).is_some_and(|d| {
                        let (lo, hi) = d.z();
                        lo < self.level + self.cut && hi > self.level + self.cut
                    })
                })
                .map(|o| o.id),
        );
        // The home runs of the panels of this storey.
        out.extend(circuits_of(s, self.storey).map(|c| c.id));
    }

    /// A circuit: arcs from device to device and the home run toward its board.
    pub(super) fn circuit_object(&self, object: &Object) -> Option<SourceObject> {
        let circuit = Circuit::of(object)?;
        let paper = self.paper();
        let (nodes, board) = circuit_nodes(self.snapshot, self.signs(), &circuit, paper);
        let made = wiring(&nodes, board, self.signs(), paper);
        let color = if self.discipline().is_some() {
            INK
        } else {
            crate::run::domain_color(Domain::Conduit)
        };
        let mut styles = service_styles(color, self.scale);
        styles = styles.with(
            VisibilityClass::Visible,
            Some(solid(color, 0.18, self.scale)),
        );
        let mut out = SourceObject::new(Category::Electrical.key(), styles);
        let mut key = 1;
        for (a, b, bulge) in &made.wires {
            let stroke = (vec![[a[0], a[1], *bulge], [b[0], b[1], 0.0]], false);
            if let Some(c) = bent(&stroke, |p| p) {
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, key));
                key += 1;
            }
        }
        for (arrow, _) in &made.homes {
            if let Some(c) = curve(arrow, false) {
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, key));
                key += 1;
            }
        }
        Some(out)
    }

    /// A run: both edges closed at the ends, the center line and a cross at every rise or fall.
    /// At coarse detail only the center line. A mechanical plan draws a pipe as one line and a
    /// duct as its edges, both in the line of their system, and a riser as a circle.
    pub(super) fn run_object(&self, object: &Object, detail: DetailLevel) -> Option<SourceObject> {
        let d = crate::run::derived(self.snapshot, object)?;
        let discipline = self.discipline();
        if discipline == Some(false) {
            return Some(self.system_object(&d, detail));
        }
        let color = if discipline.is_some() { INK } else { d.color() };
        let mut out = SourceObject::new(
            Category::of_domain(d.run.domain).key(),
            service_styles(color, self.scale),
        );
        let class = VisibilityClass::Visible;
        let center = d.run.plan_path();
        if detail != DetailLevel::Coarse
            && let Some(c) = curve(&d.run.plan_outline(), true)
        {
            out = out.with_symbol(Symbol::new(c, class, AREA_KEY));
        }
        if let Some(c) = curve(&center, false) {
            out = out.with_symbol(Symbol::new(c, class, 1));
        }
        let half = d.run.outer().0 / 2.0;
        for (k, p) in d.run.risers().iter().enumerate().take(64) {
            let corners = crate::run::riser_outline(*p, half, false);
            if let [a, b, c, e] = corners[..] {
                let base = 10 + u32::try_from(k).unwrap_or(0) * 2;
                for (j, line) in [[a, c], [b, e]].iter().enumerate() {
                    if let Some(c) = curve(line, false) {
                        out = out.with_symbol(Symbol::new(
                            c,
                            class,
                            base + u32::try_from(j).unwrap_or(0),
                        ));
                    }
                }
            }
        }
        Some(out)
    }

    fn system_object(&self, d: &crate::run::Derived, detail: DetailLevel) -> SourceObject {
        let (pattern, width) = system_line(d.system.as_ref().map(|s| s.class));
        let color = d.color();
        let paper = self.paper();
        let class = VisibilityClass::Visible;
        let mut out = SourceObject::new(
            Category::of_domain(d.run.domain).key(),
            ClassStyles::default().with(class, Some(solid(color, width, self.scale))),
        );
        let line = if d.run.domain == Domain::Duct && detail != DetailLevel::Coarse {
            curve(&d.run.plan_outline(), true)
        } else {
            curve(&d.run.plan_path(), false)
        };
        if let Some(line) = line {
            for (k, piece) in (0_u32..).zip(dash_pieces(&line, pattern, paper)) {
                out = out.with_symbol(Symbol::new(piece, class, DASH_KEY + k));
            }
        }
        // A riser: a circle with a stroke through it.
        for (k, p) in (0_u32..).zip(risers(&d.run).iter().take(64)) {
            let r = (d.run.outer().0 / 2.0).max(1.1 * paper);
            let circle = (vec![[-r, 0.0, 1.0], [r, 0.0, 1.0]], true);
            let stroke = (
                vec![[-1.5 * r, -1.5 * r, 0.0], [1.5 * r, 1.5 * r, 0.0]],
                false,
            );
            for (j, shape) in (0_u32..).zip([circle, stroke]) {
                if let Some(c) = bent(&shape, |q| [p[0] + q[0], p[1] + q[1]]) {
                    out = out.with_symbol(Symbol::new(c, class, 10 + 2 * k + j));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_is_called_by_its_nominal_size() {
        assert_eq!(nominal(0.022), 20);
        assert_eq!(nominal(0.1), 100);
        assert_eq!(nominal(0.5), 500);
    }

    #[test]
    fn a_dashed_line_has_the_pieces_of_its_pattern() {
        let line = curve(&[[0.0, 0.0], [1.0, 0.0]], false);
        let Some(line) = line else {
            return assert!(line.is_some());
        };
        // Dashes of 2 mm and gaps of 2 mm at 1:100 are 0.2 m each.
        assert_eq!(dash_pieces(&line, &[2.0, 2.0], 0.1).len(), 3);
        assert_eq!(dash_pieces(&line, &[], 0.1).len(), 1);
    }
}
