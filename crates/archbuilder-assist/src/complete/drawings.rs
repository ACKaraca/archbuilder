//! The views, dimensions, tags, schedules and sheets a building does not have yet.
//!
//! What is there stays: a wall with a dimension, a room width that a chain already shows, a tagged
//! door and a view on a sheet are left alone. Of buildings alike, one is drawn.

use std::collections::BTreeSet;

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use arc_geom::Curve2;
use archbuilder_model::annotation::{self, Align, Kind, Role};
use archbuilder_model::datum::Grid;
use archbuilder_model::family::loaded;
use archbuilder_model::family::loaded::Component;
use archbuilder_model::floor::Floor;
use archbuilder_model::insert;
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::plan::{DISCIPLINE_VIEW, SITE_VIEW, outside_discipline};
use archbuilder_model::run::Run;
use archbuilder_model::sheet::{self, Sheet};
use archbuilder_model::stair::Placed;
use archbuilder_model::view::PlanView;
use archbuilder_model::wall::Wall;
use archbuilder_model::{
    graphics, room, room_labels, schedule, spatial, structural, topo, types, view, view_settings,
};
use serde_json::{Value, json};

use super::site::{self, Rect, outward, walls_of};
use super::{Completion, Scene, read};
use crate::docs::{self, Drawing};
use crate::emit::PARAPET;
use crate::geom::{Mm, meters, millimetres};
use crate::outside;
use crate::steps::{Step, reference};

/// A building with what its drawings need.
struct House {
    id: ObjectId,
    /// Its place among all buildings, from 0.
    index: usize,
    name: String,
    /// The box of its walls.
    print: Rect,
    /// The lowest level and the top of the highest storey with walls.
    levels: [f64; 2],
    /// The storeys that have something to draw: the storey and whether it has walls.
    storeys: Vec<(ObjectId, bool)>,
    /// What tells buildings of one kind from others.
    kind: Vec<[i64; 4]>,
}

fn house(snapshot: &Snapshot, index: usize, object: &arc_doc::Object) -> Option<House> {
    let print = site::footprint(snapshot, object.id)?;
    let mut storeys = Vec::new();
    let mut kind = Vec::new();
    let mut levels = [f64::INFINITY, f64::NEG_INFINITY];
    for (k, level) in spatial::storeys(snapshot, object.id).iter().enumerate() {
        let id = level.storey.id;
        let walls = walls_of(snapshot, id);
        let roof = !spatial::children(snapshot, types::ROOF, id).is_empty();
        if walls.is_empty() && !roof {
            continue;
        }
        storeys.push((id, !walls.is_empty()));
        if walls.is_empty() {
            continue;
        }
        let z = level.elevation();
        levels = [
            levels[0].min(z),
            levels[1].max(z + spatial::default_wall_height(snapshot, &level.storey)),
        ];
        for (wall_id, wall) in &walls {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "a coordinate in centimeters"
            )]
            let cm = |v: f64| (v * 100.0).round() as i64;
            let openings: usize = [types::DOOR, types::WINDOW]
                .iter()
                .map(|key| spatial::children(snapshot, key, *wall_id).len())
                .sum();
            kind.push([
                i64::try_from(k).unwrap_or(0),
                cm(wall.start[0] - print.x0) + cm(wall.end[0] - print.x0) * 100_000,
                cm(wall.start[1] - print.y0) + cm(wall.end[1] - print.y0) * 100_000,
                i64::try_from(openings).unwrap_or(0),
            ]);
        }
    }
    kind.sort_unstable();
    Some(House {
        id: object.id,
        index,
        name: types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned(),
        print,
        levels,
        storeys,
        kind,
    })
}

/// What decides how large the drawings are and what the schedules list: of each building the box
/// of its walls, its storeys with their heights, its roofs, rooms, doors and windows; and what the
/// site plan names beside it.
pub(crate) fn shape(snapshot: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    for building in spatial::buildings(snapshot) {
        let print = site::footprint(snapshot, building.id);
        out.push(print.map_or_else(String::new, |p| {
            format!("{:.2} {:.2} {:.2} {:.2}", p.x0, p.y0, p.x1, p.y1)
        }));
        for level in spatial::storeys(snapshot, building.id) {
            let id = level.storey.id;
            let roofs: Vec<_> = spatial::children(snapshot, types::ROOF, id)
                .iter()
                .map(|o| format!("{:?}", o.values))
                .collect();
            let walls = walls_of(snapshot, id);
            let openings: usize = walls
                .iter()
                .flat_map(|(wall, _)| {
                    [types::DOOR, types::WINDOW]
                        .map(|k| spatial::children(snapshot, k, *wall).len())
                })
                .sum();
            let height = walls.iter().map(|w| w.1.height).fold(0.0, f64::max);
            out.push(format!(
                "{:.2} {height:.2} {} {openings} {roofs:?}",
                level.elevation(),
                spatial::children(snapshot, types::ROOM, id).len(),
            ));
        }
    }
    let named = beside(snapshot).into_iter();
    out.extend(named.map(|b| format!("{} {:.2?}", b.name, b.rect.middle())));
    out
}

/// The plan view of a storey that is neither a part of another view nor a site plan.
pub(super) fn plan_of(snapshot: &Snapshot, storey: ObjectId) -> Option<ObjectId> {
    view::of_storey(snapshot, storey)
        .iter()
        .find(|v| {
            archbuilder_model::crop::parent(snapshot, v).is_none()
                && view_settings::of_view(snapshot, v.id, SITE_VIEW).is_none()
        })
        .map(|v| v.id)
}

/// The views of a building of one kind that draws.
fn model_views(snapshot: &Snapshot, building: ObjectId, kind: ViewKind) -> Vec<ObjectId> {
    spatial::children(snapshot, types::MODEL_VIEW, building)
        .iter()
        .filter(|v| ModelView::from_values(&v.values).is_some_and(|m| m.kind == kind))
        .map(|v| v.id)
        .collect()
}

fn placed(snapshot: &Snapshot, view: ObjectId) -> bool {
    sheet::viewport_of_view(snapshot, view).is_some()
}

fn mm(v: f64) -> Mm {
    millimetres(v)
}

/// The scale and paper of the plans of a building.
fn plan_sheet(house: &House) -> (Mm, docs::Paper) {
    docs::sheet_of([mm(house.print.width()), mm(house.print.depth())], 0)
}

/// Two chains outside every outer wall that no dimension measures: openings and walls, and the
/// whole length.
fn outer_dimensions(
    out: &mut Vec<Step>,
    snapshot: &Snapshot,
    (storey, view): (ObjectId, &Value),
    scale: Mm,
) {
    let walls = walls_of(snapshot, storey);
    let measured: BTreeSet<ObjectId> = plan_of(snapshot, storey)
        .map(|v| annotation::of_view(snapshot, v))
        .unwrap_or_default()
        .iter()
        .flat_map(|e| &e.annotation.anchors)
        .filter(|a| a.role == Role::Start)
        .filter_map(|a| a.object)
        .collect();
    for (id, wall) in &walls {
        let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
        if measured.contains(id) || d[0].hypot(d[1]) < 1.0 || wall.arc().is_some() {
            continue;
        }
        let Some(away) = outward(&walls, *id, wall) else {
            continue;
        };
        let left = if away[1] * d[0] - away[0] * d[1] > 0.0 {
            1.0
        } else {
            -1.0
        };
        let [near, far] = docs::CHAINS;
        for (detailed, at) in [(true, near), (false, far)] {
            let offset = left * crate::geom::meters(at * scale);
            out.push(
                Step::new(
                    "archbuilder.annotation.wall_dimension",
                    json!({
                        "view": view,
                        "wall": id.to_string(),
                        "openings": detailed,
                        "walls": detailed,
                        "offset": offset,
                    }),
                )
                .optional(),
            );
        }
    }
}

/// A wall face that bounds a room: the wall, the anchor role, and where the wall begins and ends
/// along the other axis.
#[derive(Clone, Copy)]
struct Face<'a> {
    wall: ObjectId,
    role: &'a str,
    start: f64,
    end: f64,
}

/// The face at `at` on axis `u` of a straight wall across that axis that reaches to `c` on the
/// other one.
fn face_at<'a>(walls: &[(ObjectId, Wall)], u: usize, at: f64, c: f64) -> Option<Face<'a>> {
    let v = 1 - u;
    walls.iter().find_map(|(id, w)| {
        let (start, end) = (w.start, w.end);
        if w.arc().is_some() || (start[u] - end[u]).abs() > 1e-3 {
            return None;
        }
        let span = [start[v].min(end[v]) - 0.01, start[v].max(end[v]) + 0.01];
        if c < span[0] || c > span[1] {
            return None;
        }
        let d = [end[0] - start[0], end[1] - start[1]];
        let length = d[0].hypot(d[1]);
        let normal = [-d[1] / length, d[0] / length];
        let (low, high) = w.extent();
        [("left", high), ("right", low)]
            .into_iter()
            .find(|(_, side)| (start[u] + normal[u] * side - at).abs() < 0.02)
            .map(|(role, _)| Face {
                wall: *id,
                role,
                start: start[v],
                end: end[v],
            })
    })
}

impl Face<'_> {
    /// Whether the end of the wall is nearer to the dimension line, which lies at `c`.
    fn ends_near(&self, c: f64) -> bool {
        (self.end - c).abs() < (self.start - c).abs()
    }

    /// Where the anchor for the line at `c` stands along the wall, on axis `v`: at the corner
    /// with the wall that meets it there, not at the end of its own line.
    fn from(&self, snapshot: &Snapshot, c: f64, v: usize) -> f64 {
        use annotation::Role;
        let role = match (self.role, self.ends_near(c)) {
            ("left", false) => Role::FaceLeftStart,
            ("left", true) => Role::FaceLeftEnd,
            (_, false) => Role::FaceRightStart,
            (_, true) => Role::FaceRightEnd,
        };
        let anchor = annotation::Anchor {
            role,
            object: Some(self.wall),
            ..annotation::Anchor::default()
        };
        annotation::resolve(snapshot, &anchor).map_or(
            if self.ends_near(c) {
                self.end
            } else {
                self.start
            },
            |p| p[v],
        )
    }

    /// The anchor at the end of the wall nearest to the dimension line, which lies at `c`.
    fn anchor(&self, c: f64) -> Value {
        let end = if self.ends_near(c) { "end" } else { "start" };
        json!({
            "role": format!("face_{}_{end}", self.role),
            "object": self.wall.to_string(),
        })
    }
}

/// A box of the plan: min x, min y, max x, max y.
type Area = [f64; 4];

fn meets(a: &Area, b: &Area) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// The box of `text` of `height` around `at`, or right and down of it.
fn text_box(text: &str, at: [f64; 2], height: f64, rotation: f64, centred: bool) -> Area {
    let widest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    let lines = text.lines().count().max(1);
    #[expect(clippy::cast_precision_loss, reason = "counts of characters and lines")]
    let (w, h) = (widest as f64 * 0.55 * height, lines as f64 * 1.2 * height);
    let (w, h) = if rotation.sin().abs() > 0.7 {
        (h, w)
    } else {
        (w, h)
    };
    if centred {
        [
            at[0] - w / 2.0,
            at[1] - h / 2.0,
            at[0] + w / 2.0,
            at[1] + h / 2.0,
        ]
    } else {
        [at[0], at[1] - h, at[0] + w, at[1]]
    }
}

/// From the farthest chain to the end of a grid line, and on to an elevation's mark, so that the
/// heads and marks stand clear; meters on paper.
const HEAD_CLEAR: f64 = 0.003;
const MARK_CLEAR: f64 = 0.015;

/// Moves out what ends inside a side's chains: the grid lines and sections that run out through it
/// end at `edge` past the wall, the elevation that looks at it stands past their heads.
fn lines_past(
    out: &mut Vec<Step>,
    snapshot: &Snapshot,
    building: ObjectId,
    (at, away): ([f64; 2], [f64; 2]),
    (edge, scale): (f64, f64),
) {
    let grids = spatial::children(snapshot, types::GRID, building);
    let grids = grids.iter().filter_map(|o| {
        let grid = Grid::from_values(&o.values).filter(|g| g.bulge == 0.0)?;
        Some((o.id, [grid.start, grid.end], None))
    });
    let views = spatial::children(snapshot, types::MODEL_VIEW, building);
    let views = views.iter().filter_map(|o| {
        let view = ModelView::from_values(&o.values)?;
        let (a, b) = view.line?;
        Some((o.id, [a, b], Some(view.kind)))
    });
    for (id, [start, end], kind) in grids.chain(views) {
        let d = [end[0] - start[0], end[1] - start[1]];
        // An elevation runs along the side it looks at; the others run out through it.
        let (skew, edge) = if kind == Some(ViewKind::Elevation) {
            (d[0] * away[0] + d[1] * away[1], edge + MARK_CLEAR * scale)
        } else {
            (d[0] * away[1] - d[1] * away[0], edge)
        };
        if skew.abs() > 1e-6 {
            continue;
        }
        for (name, p) in [("start", start), ("end", end)] {
            let past = (p[0] - at[0]) * away[0] + (p[1] - at[1]) * away[1];
            if past <= 0.0 || past >= edge - 1e-3 {
                continue;
            }
            for (axis, k) in [("x", 0), ("y", 1)] {
                if away[k].abs() < 1e-6 {
                    continue;
                }
                let field = format!("{name}_{axis}");
                let value = p[k] + away[k] * (edge - past);
                let id = id.to_string();
                out.push(if kind.is_none() {
                    Step::new(
                        "archbuilder.property.set",
                        json!({"objects": [id], "field": field, "value": value}),
                    )
                } else {
                    Step::new(
                        "archbuilder.view.set",
                        json!({"view": id, "field": field, "value": value}),
                    )
                });
            }
        }
    }
}

/// Moves the outer chains of a side past what is built beside the house on that side, and the
/// grid heads and marks past the chains; the chains come back when it has gone.
fn chains_clear(out: &mut Vec<Step>, snapshot: &Snapshot, house: &House) {
    let beside = garages(snapshot);
    for &(storey, _) in &house.storeys {
        let Some(view) = plan_of(snapshot, storey) else {
            continue;
        };
        let Some(scale) = spatial::get(snapshot, view)
            .and_then(|v| PlanView::from_values(&v.values))
            .map(|v| v.scale)
        else {
            continue;
        };
        // `walls_of` leaves out what stands beside; this is that.
        let others: Vec<Wall> = spatial::walls(snapshot, storey)
            .iter()
            .filter(|o| beside.contains(&o.id))
            .filter_map(|o| Wall::of(snapshot, o))
            .collect();
        let entries = annotation::of_view(snapshot, view);
        for (id, wall) in &walls_of(snapshot, storey) {
            let mut farthest = 0.0_f64;
            let mut chains: Vec<_> = entries
                .iter()
                .filter(|e| e.annotation.kind == Kind::Dimension && !inside(&e.annotation))
                .filter(|e| {
                    e.annotation
                        .anchors
                        .first()
                        .is_some_and(|a| a.object == Some(*id) && a.role == Role::Start)
                })
                .collect();
            chains.sort_by(|a, b| {
                a.annotation
                    .offset
                    .abs()
                    .total_cmp(&b.annotation.offset.abs())
            });
            let d = [wall.end[0] - wall.start[0], wall.end[1] - wall.start[1]];
            let length = d[0].hypot(d[1]).max(f64::MIN_POSITIVE);
            let along = [d[0] / length, d[1] / length];
            for (rank, chain) in (0..).zip(chains) {
                let side = chain.annotation.offset.signum();
                let away = [-along[1] * side, along[0] * side];
                // How far out what stands beside this wall reaches.
                let reach = others
                    .iter()
                    .filter_map(|other| {
                        let points = other.plain_footprint();
                        let measure = |p: &[f64; 2], u: [f64; 2]| {
                            (p[0] - wall.start[0]) * u[0] + (p[1] - wall.start[1]) * u[1]
                        };
                        let lo = points.iter().map(|p| measure(p, along)).reduce(f64::min)?;
                        let hi = points.iter().map(|p| measure(p, along)).reduce(f64::max)?;
                        (lo < length - 0.05 && hi > 0.05)
                            .then(|| points.iter().map(|p| measure(p, away)).reduce(f64::max))?
                    })
                    .filter(|r| *r > wall.thickness)
                    .fold(0.0, f64::max);
                let [near, far] = docs::CHAINS.map(|c| meters(c) * scale);
                let step = f64::from(rank) * (far - near);
                // Past the chain of what stands beside, which is where a first chain would be.
                let wanted = step + if reach > 0.0 { reach + far } else { near };
                let now = chain.annotation.offset.abs();
                if reach > 0.0 {
                    let edge = now.max(wanted) + HEAD_CLEAR * scale;
                    if edge > farthest {
                        farthest = edge;
                        lines_past(out, snapshot, house.id, (wall.start, away), (edge, scale));
                    }
                }
                // shortcut: a chain far out with nothing under it is taken to be left over; one a
                // person put more than 1.5 m out comes back too.
                if (reach > 0.0 && now < wanted - 1e-3) || now > wanted + 1.5 {
                    out.push(Step::new(
                        "archbuilder.annotation.set",
                        json!({"annotation": chain.id.to_string(), "offset": side * wanted}),
                    ));
                }
            }
        }
    }
}

/// Moves each tag of a plan that prints over a dimension, a name, another tag or a wall to the
/// nearest free place beside its element; one that finds none stays.
pub(crate) fn clear_tags(snapshot: &Snapshot) -> Vec<Step> {
    let mut out = Vec::new();
    let mut views = spatial::objects(snapshot, types::PLAN_VIEW).to_vec();
    views.sort_by_key(|v| types::text(&v.values, types::plan_view::NAME).map(str::to_owned));
    for view in views {
        let Some(storey) = view.header.owner else {
            continue;
        };
        let mut tags: Vec<_> = annotation::of_view(snapshot, view.id)
            .into_iter()
            .filter(|e| e.annotation.kind == Kind::Tag)
            .collect();
        if tags.is_empty() || sheet::viewport_of_view(snapshot, view.id).is_none() {
            continue;
        }
        let drawn = annotation::drawing(snapshot, view.id, '.');
        // A column and its footing have their tags at one place: then by the text.
        let text = |tag: &annotation::Entry| {
            let mut texts = drawn.texts.iter();
            texts.find(|t| t.annotation == tag.id)
        };
        tags.sort_by_key(|tag| text(tag).map(|t| t.text.clone()));
        read::by_place(&mut tags, |tag| text(tag).map_or([0.0; 2], |t| t.at));
        let mut fixed = names(snapshot, view.id);
        fixed.extend(dimension_lines(snapshot, view.id));
        let mut written = texts(snapshot, view.id);
        let walls = walls_of(snapshot, storey);
        let mut soft = solids(snapshot, storey);
        soft.extend(
            walls
                .iter()
                .filter_map(|(_, w)| Rect::of(w.plain_footprint()))
                .map(|r| [r.x0, r.y0, r.x1, r.y1]),
        );
        for tag in &tags {
            let Some(i) = written.iter().position(|(id, _)| *id == tag.id) else {
                continue;
            };
            let [x0, y0, x1, y1] = written[i].1;
            let now = tag.annotation.position.unwrap_or_default();
            let base = [
                f64::midpoint(x0, x1) - now[0],
                f64::midpoint(y0, y1) - now[1],
            ];
            let height = drawn
                .texts
                .iter()
                .find(|t| t.annotation == tag.id)
                .map_or(0.0, |t| t.height);
            // The box of the tag's frame at an offset from its element.
            let at = |off: [f64; 2]| {
                let (w, h) = ((x1 - x0) / 2.0 + 0.3 * height, (y1 - y0) / 2.0);
                let [x, y] = [base[0] + off[0], base[1] + off[1]];
                [x - w, y - h, x + w, y + h]
            };
            let clear = |area: &Area| {
                // Two marks that only touch read as one.
                let gap = 0.4 * height;
                let [x0, y0, x1, y1] = *area;
                let spaced = [x0 - gap, y0 - gap, x1 + gap, y1 + gap];
                !fixed.iter().any(|a| meets(a, area))
                    && !written
                        .iter()
                        .any(|(id, a)| *id != tag.id && meets(a, &spaced))
            };
            let open = |area: &Area| !soft.iter().any(|a| meets(a, area));
            if clear(&at(now)) && open(&at(now)) {
                continue;
            }
            let near = || {
                [2.5, 3.5, 4.5, 6.0, 7.5].into_iter().flat_map(|k| {
                    let d = k * height;
                    [
                        [0.0, d],
                        [0.0, -d],
                        [d, 0.0],
                        [-d, 0.0],
                        [d, d],
                        [-d, d],
                        [d, -d],
                        [-d, -d],
                    ]
                })
            };
            let found = near().find(|&o| clear(&at(o)) && open(&at(o))).or_else(|| {
                (!clear(&at(now)))
                    .then(|| near().find(|&o| clear(&at(o))))
                    .flatten()
            });
            if let Some(off) = found {
                written[i].1 = at(off);
                out.push(Step::new(
                    "archbuilder.annotation.set",
                    json!({"annotation": tag.id.to_string(), "position": off}),
                ));
            }
        }
    }
    out
}

/// The boxes of the dimension lines and extension lines a plan view draws.
fn dimension_lines(snapshot: &Snapshot, view: ObjectId) -> Vec<Area> {
    let dimensions: BTreeSet<ObjectId> = annotation::of_view(snapshot, view)
        .iter()
        .filter(|e| e.annotation.kind == Kind::Dimension)
        .map(|e| e.id)
        .collect();
    annotation::drawing(snapshot, view, '.')
        .strokes
        .iter()
        .filter_map(|s| match &s.curve {
            Curve2::Segment(g) if dimensions.contains(&s.annotation) => {
                let (a, b) = (g.start(), g.end());
                Some([a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)])
            }
            _ => None,
        })
        .collect()
}

/// The plan boxes of the furniture and the stairs of a storey.
fn solids(snapshot: &Snapshot, storey: ObjectId) -> Vec<Area> {
    let components = spatial::children(snapshot, types::COMPONENT, storey)
        .into_iter()
        .filter_map(|o| Component::of(&o))
        .map(|c| archbuilder_model::family::loaded::outline(snapshot, &c));
    let stairs = spatial::children(snapshot, types::STAIR, storey)
        .into_iter()
        .filter_map(|o| Placed::of(snapshot, &o))
        .map(|s| s.outline());
    components
        .chain(stairs)
        .filter_map(Rect::of)
        .map(|r| [r.x0, r.y0, r.x1, r.y1])
        .collect()
}

/// The texts a plan view draws: the annotation each belongs to and its box.
fn texts(snapshot: &Snapshot, view: ObjectId) -> Vec<(ObjectId, Area)> {
    annotation::drawing(snapshot, view, '.')
        .texts
        .iter()
        .map(|t| {
            let centred = t.align != Align::TopLeft;
            let area = text_box(&t.text, t.at, t.height, t.rotation, centred);
            (t.annotation, area)
        })
        .collect()
}

/// The boxes of the room names a plan view draws.
fn names(snapshot: &Snapshot, view: ObjectId) -> Vec<Area> {
    let units = spatial::unit_settings(snapshot);
    room_labels::labels(snapshot, view)
        .iter()
        .map(|l| {
            let text = l.text(&units, '.', &|_| String::new());
            text_box(&text, l.at, l.height, 0.0, true)
        })
        .collect()
}

/// Whether a dimension measures between two wall faces: a clear size inside.
fn inside(a: &annotation::Annotation) -> bool {
    a.kind == Kind::Dimension
        && a.anchors
            .iter()
            .all(|p| format!("{:?}", p.role).starts_with("Face"))
}

/// What prints over something on the plan view `view`: a room name over furniture or a stair, an
/// inner dimension figure over a room name, a text, furniture or a stair, and a tag over a text, a
/// room name or a dimension line.
#[must_use]
pub fn clashes(snapshot: &Snapshot, view: ObjectId) -> Vec<String> {
    let Some(storey) = spatial::get(snapshot, view).and_then(|v| v.header.owner) else {
        return Vec::new();
    };
    let figures: BTreeSet<ObjectId> = annotation::of_view(snapshot, view)
        .iter()
        .filter(|e| inside(&e.annotation))
        .map(|e| e.id)
        .collect();
    let written = texts(snapshot, view);
    let names = names(snapshot, view);
    let solids = solids(snapshot, storey);
    let mut out: Vec<String> = names
        .iter()
        .filter(|n| solids.iter().any(|b| meets(n, b)))
        .map(|n| format!("{n:?}: a room name over furniture or a stair"))
        .collect();
    let lines = dimension_lines(snapshot, view);
    let tags: BTreeSet<ObjectId> = annotation::of_view(snapshot, view)
        .iter()
        .filter(|e| e.annotation.kind == Kind::Tag)
        .map(|e| e.id)
        .collect();
    for (id, area) in written.iter().filter(|(id, _)| tags.contains(id)) {
        let other = written.iter().any(|(o, b)| o != id && meets(area, b));
        for (hit, what) in [
            (other, "a text"),
            (names.iter().any(|b| meets(area, b)), "a room name"),
            (lines.iter().any(|b| meets(area, b)), "a dimension line"),
        ] {
            if hit {
                out.push(format!("tag {area:?} over {what}"));
            }
        }
    }
    for (i, (id, area)) in written.iter().enumerate() {
        if !figures.contains(id) {
            continue;
        }
        let other = written
            .iter()
            .enumerate()
            .any(|(k, (o, b))| k != i && (k > i || !figures.contains(o)) && meets(area, b));
        for (hit, what) in [
            (other, "a text"),
            (names.iter().any(|b| meets(area, b)), "a room name"),
            (
                solids.iter().any(|b| meets(area, b)),
                "furniture or a stair",
            ),
        ] {
            if hit {
                out.push(format!("{area:?} over {what}"));
            }
        }
    }
    out
}

/// One clear width and one clear depth chain through each row of rooms: a line that crosses as
/// many rooms as it can without a figure over anything measures each, and two walls are measured
/// once.
#[allow(clippy::too_many_lines, reason = "one line per step of the chain")]
fn inner_dimensions(
    out: &mut Vec<Step>,
    snapshot: &Snapshot,
    storey: ObjectId,
    view: &Value,
    scale: Mm,
) {
    let walls = walls_of(snapshot, storey);
    // A scale of 1:N draws the paper's text N times as tall in the model.
    #[expect(clippy::cast_precision_loss, reason = "a drawing scale")]
    let height = annotation::paper::TEXT * scale as f64 / 1000.0;
    let mut solid = solids(snapshot, storey);
    let stairs: Vec<[f64; 2]> = spatial::children(snapshot, types::STAIR, storey)
        .into_iter()
        .filter_map(|o| Placed::of(snapshot, &o))
        .filter_map(|s| Rect::of(s.outline()))
        .map(|r| r.middle())
        .collect();
    let entries = room::of_storey(snapshot, storey);
    // A room with a stair in it is measured by the walls around it.
    let mut rooms: Vec<Rect> = entries
        .iter()
        .filter_map(|r| Rect::of(r.footprint.polygon.iter().copied()))
        .filter(|r| !stairs.iter().any(|s| r.contains(*s)))
        .collect();
    read::by_place(&mut rooms, |r| [r.x0, r.y0, r.x1, r.y1]);
    let existing = plan_of(snapshot, storey);
    let mut written = existing.map(|v| texts(snapshot, v)).unwrap_or_default();
    // Tags move off the dimensions afterwards, and their places at the doors are kept clear below:
    // where one has been moved to must not count, or a second run finds a place the first did not.
    let tags: BTreeSet<ObjectId> = existing
        .map(|v| annotation::of_view(snapshot, v))
        .unwrap_or_default()
        .iter()
        .filter(|e| e.annotation.kind == Kind::Tag)
        .map(|e| e.id)
        .collect();
    written.retain(|(id, _)| !tags.contains(id));
    // A figure that stands takes the room a new one would, or more: what was in the way of a
    // figure in one run is then in its way in the next.
    let figures: BTreeSet<ObjectId> = existing
        .map(|v| annotation::of_view(snapshot, v))
        .unwrap_or_default()
        .iter()
        .filter(|e| inside(&e.annotation))
        .map(|e| e.id)
        .collect();
    solid.extend(written.iter().map(|(id, [x0, y0, x1, y1])| {
        if !figures.contains(id) {
            return [*x0, *y0, *x1, *y1];
        }
        let middle = [f64::midpoint(*x0, *x1), f64::midpoint(*y0, *y1)];
        let turned = if y1 - y0 > x1 - x0 {
            std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        let [x0, y0, x1, y1] = text_box("00.000 m", middle, height, turned, true);
        // The figure is drawn a little off where it was planned.
        let slack = 0.25 * height;
        [x0 - slack, y0 - slack, x1 + slack, y1 + slack]
    }));
    // Room names and tags are kept clear where the rooms and the doors are, whatever has been
    // written since: what is in the way of a figure in one run is in its way in the next.
    solid.extend(entries.iter().map(|e| {
        let name = format!("{}  000\n00.00 m2", e.room.name);
        text_box(&name, e.room.point, height, 0.0, true)
    }));
    for (id, wall) in &walls {
        for key in [types::DOOR, types::WINDOW] {
            for o in spatial::children(snapshot, key, *id) {
                if let Some(insert) = archbuilder_model::insert::Insert::of(snapshot, &o) {
                    let at = wall.point_at(insert.distance);
                    let mark = types::text(&o.values, 0).unwrap_or("W000");
                    solid.push(text_box(mark, at, height, 0.0, true));
                }
            }
        }
    }
    let columns: Vec<Area> = spatial::children(snapshot, types::COLUMN, storey)
        .iter()
        .filter_map(|o| structural::body(snapshot, o))
        .flat_map(|b| b.outlines)
        .filter_map(Rect::of)
        .map(|r| [r.x0, r.y0, r.x1, r.y1])
        .collect();
    // The pairs of walls a dimension of the view measures already.
    let mut done: BTreeSet<[ObjectId; 2]> = existing
        .map(|v| annotation::of_view(snapshot, v))
        .unwrap_or_default()
        .iter()
        .filter(|e| inside(&e.annotation))
        .filter_map(|e| match e.annotation.anchors.as_slice() {
            [a, b] => {
                let mut pair = [a.object?, b.object?];
                pair.sort_unstable();
                Some(pair)
            }
            _ => None,
        })
        .collect();
    for u in 0..2 {
        let v = 1 - u;
        let low = |r: &Rect, axis: usize| [r.x0, r.y0][axis];
        let high = |r: &Rect, axis: usize| [r.x1, r.y1][axis];
        // The rooms a line at `c` can measure, with their two faces and the figure's box.
        let at = |c: f64, done: &BTreeSet<[ObjectId; 2]>| {
            let mut found: Vec<([ObjectId; 2], Face<'_>, Face<'_>, Area, &Rect)> = Vec::new();
            for r in &rooms {
                if high(r, u) - low(r, u) < 0.6 || c <= low(r, v) || c >= high(r, v) {
                    continue;
                }
                let (Some(a), Some(b)) = (
                    face_at(&walls, u, low(r, u), c),
                    face_at(&walls, u, high(r, u), c),
                ) else {
                    continue;
                };
                // An L-shaped room is measured where no wall stands in the way.
                let crossed = walls.iter().any(|(_, w)| {
                    (w.start[u] - w.end[u]).abs() <= 1e-3
                        && w.start[u] > low(r, u) + 0.05
                        && w.start[u] < high(r, u) - 0.05
                        && c >= w.start[v].min(w.end[v])
                        && c <= w.start[v].max(w.end[v])
                });
                if crossed {
                    continue;
                }
                let mut pair = [a.wall, b.wall];
                pair.sort_unstable();
                if !done.contains(&pair) && !found.iter().any(|f| f.0 == pair) {
                    // The figure reads above a level line and left of an upright one.
                    let middle = f64::midpoint(low(r, u), high(r, u));
                    let figure = if u == 0 {
                        text_box("00.000 m", [middle, c + 0.82 * height], height, 0.0, true)
                    } else {
                        let turned = std::f64::consts::FRAC_PI_2;
                        text_box(
                            "00.000 m",
                            [c - 0.82 * height, middle],
                            height,
                            turned,
                            true,
                        )
                    };
                    found.push((pair, a, b, figure, r));
                }
            }
            found
        };
        // Room by room, so that the cost grows with the rooms and not with their cube.
        for room in &rooms {
            let size = high(room, v) - low(room, v);
            // A figure stays between the walls of its room.
            let inside_room = |solid: &[Area], figure: &Area, r: &Rect| {
                figure[0] >= r.x0
                    && figure[1] >= r.y0
                    && figure[2] <= r.x1
                    && figure[3] <= r.y1
                    && !solid.iter().any(|a| meets(a, figure))
            };
            // A corridor around a corner has more than one pair of walls; one is enough.
            let measured = (1..20).any(|k| {
                let found = at(low(room, v) + f64::from(k) * size / 20.0, &BTreeSet::new());
                found
                    .iter()
                    .any(|f| std::ptr::eq(f.4, room) && done.contains(&f.0))
            });
            if measured {
                continue;
            }
            // Of the lines that measure this room with a clear figure, the one that measures
            // the most rooms so. A line stands off the walls, where the windows and doors are,
            // and off the columns; only a room that leaves no such line has one along a wall.
            let chosen = [(2.0 * height).min(size / 4.0), 0.0]
                .into_iter()
                .find_map(|margin| {
                    let mut best: Option<((usize, f64), f64)> = None;
                    for k in 1..20 {
                        let c = low(room, v) + f64::from(k) * size / 20.0;
                        let clear = |solid: &[Area], figure: &Area, r: &Rect| {
                            let crosses = |b: &Area| {
                                c > b[v] - 0.05
                                    && c < b[v + 2] + 0.05
                                    && b[u] < high(r, u)
                                    && b[u + 2] > low(r, u)
                            };
                            inside_room(solid, figure, r)
                                && (margin == 0.0
                                    || c - low(r, v) >= margin - 1e-9
                                        && high(r, v) - c >= margin - 1e-9
                                        && !columns.iter().any(crosses))
                        };
                        let found = at(c, &done);
                        if !found
                            .iter()
                            .any(|f| std::ptr::eq(f.4, room) && clear(&solid, &f.3, f.4))
                        {
                            continue;
                        }
                        let count = found.iter().filter(|f| clear(&solid, &f.3, f.4)).count();
                        // Among equal lines the one that stands furthest from the walls, as far
                        // as it matters.
                        let away = (c - low(room, v)).min(high(room, v) - c).min(5.0 * height);
                        let score = (count, away);
                        if best.is_none_or(|(s, _)| {
                            score.0 > s.0 || (score.0 == s.0 && score.1 > s.1 + 1e-9)
                        }) {
                            best = Some((score, c));
                        }
                    }
                    best.map(|b| (b.1, margin))
                });
            // shortcut: a room with no clear place for its figure is left without it; move the
            // figure along the line when the product can.
            let Some((c, margin)) = chosen else {
                continue;
            };
            let found = at(c, &done);
            for (pair, a, b, figure, r) in found {
                // Another room on the same line must take it as well.
                if !inside_room(&solid, &figure, r)
                    || margin > 0.0 && (c - low(r, v) < margin || high(r, v) - c < margin)
                {
                    continue;
                }
                done.insert(pair);
                solid.push(figure);
                // Where the line lies from the first point, to its left.
                let (rotation, sign) = if u == 0 {
                    (0.0, 1.0)
                } else {
                    (std::f64::consts::FRAC_PI_2, -1.0)
                };
                let from = a.from(snapshot, c, v);
                out.push(
                    Step::new(
                        "archbuilder.annotation.dimension",
                        json!({
                            "view": view,
                            "style": "linear",
                            "rotation": rotation,
                            "anchors": [a.anchor(c), b.anchor(c)],
                            "offset": sign * (c - from),
                        }),
                    )
                    .optional(),
                );
            }
        }
    }
}

/// Tags for the doors and windows of the storey, when one has none.
fn tags(out: &mut Vec<Step>, snapshot: &Snapshot, storey: ObjectId, view: &Value) {
    let tagged: BTreeSet<ObjectId> = plan_of(snapshot, storey)
        .map(|v| annotation::of_view(snapshot, v))
        .unwrap_or_default()
        .iter()
        .filter(|e| e.annotation.kind == Kind::Tag)
        .filter_map(|e| e.annotation.anchors.first()?.object)
        .collect();
    let lacking = walls_of(snapshot, storey).iter().any(|(wall, _)| {
        [types::DOOR, types::WINDOW].iter().any(|key| {
            spatial::children(snapshot, key, *wall)
                .iter()
                .any(|o| !tagged.contains(&o.id))
        })
    });
    if lacking {
        out.push(
            Step::new(
                "archbuilder.annotation.tag_all",
                json!({"view": view, "mark_only": true}),
            )
            .optional(),
        );
    }
}

/// The first of `count` free sheet numbers `<prefix><from + n>`.
fn free_number(taken: &BTreeSet<String>, prefix: &str, from: usize, count: usize) -> usize {
    (from..from + 900)
        .find(|first| (*first..first + count).all(|n| !taken.contains(&format!("{prefix}{n}"))))
        .unwrap_or(from)
}

/// Puts `drawings` on new sheets numbered from the first free number at or after `from`, and
/// returns those numbers.
fn new_sheets(
    out: &mut Vec<Step>,
    taken: &mut BTreeSet<String>,
    (prefix, from, scale, paper): (&str, usize, Mm, docs::Paper),
    name: &str,
    drawings: &[Drawing],
) -> Vec<String> {
    // A drawing larger than the paper takes larger paper, up to A0, then a smaller scale.
    let pages = |scale, paper| {
        let sizes: Vec<_> = drawings
            .iter()
            .map(|d: &Drawing| d.on_paper(scale))
            .collect();
        docs::arrange(&sizes, paper).and_then(|p| p.last().map(|p| p.0))
    };
    let larger = (0..4)
        .map(docs::Paper::of)
        .filter(|p| p.width >= paper.width);
    let Some((scale, paper, last)) = [scale, scale * 2, scale * 4, scale * 10]
        .into_iter()
        .flat_map(|s| larger.clone().map(move |p| (s, p)))
        .find_map(|(s, p)| Some((s, p, pages(s, p)?)))
    else {
        return Vec::new();
    };
    let first = free_number(taken, prefix, from, last + 1);
    let numbers: Vec<_> = (first..=first + last)
        .map(|n| format!("{prefix}{n}"))
        .collect();
    taken.extend(numbers.iter().cloned());
    docs::place(out, prefix, (first, scale, paper), name, drawings);
    numbers
}

/// Plans, sections and elevations of a building: the views it lacks and sheets for those that are
/// on none.
#[allow(clippy::too_many_lines, reason = "one block per drawing")]
fn building(
    out: &mut Vec<Step>,
    scene: &Scene<'_>,
    house: &House,
    (many, taken): (bool, &mut BTreeSet<String>),
) {
    let snapshot = scene.snapshot;
    let turkish = scene.turkish;
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let (scale, mut paper) = plan_sheet(house);
    // A new plan goes on the paper the plans of the building are on.
    let used = house
        .storeys
        .iter()
        .filter_map(|s| plan_of(snapshot, s.0))
        .find_map(|v| {
            let viewport = sheet::viewport_of_view(snapshot, v)?;
            let sheet = spatial::get(snapshot, viewport.header.owner?)?;
            let sheet = Sheet::from_values(&sheet.values)?;
            let name = sheet::paper_name(sheet.width, sheet.height);
            (0..4).map(docs::Paper::of).find(|p| p.name == name)
        });
    paper = used.unwrap_or(paper);
    let id = house.id.to_string();
    let prefix = if many {
        format!("A{}-", house.index + 1)
    } else {
        "A-".to_owned()
    };
    let named = |name: &str| {
        if many {
            format!("{} - {name}", house.name)
        } else {
            name.to_owned()
        }
    };

    let [width, depth] =
        docs::plan_size([mm(house.print.width()), mm(house.print.depth())], 0, scale);
    let mut plans = Vec::new();
    for &(storey, walled) in &house.storeys {
        let existing = plan_of(snapshot, storey);
        // A storey stands for its first view in the commands.
        let view = json!(existing.unwrap_or(storey).to_string());
        if walled {
            outer_dimensions(out, snapshot, (storey, &view), scale);
            inner_dimensions(out, snapshot, storey, &view, scale);
            tags(out, snapshot, storey, &view);
        }
        if existing.is_none_or(|v| view_settings::of_view(snapshot, v, DISCIPLINE_VIEW).is_none()) {
            out.push(
                Step::new(
                    "archbuilder.view.set_setting",
                    json!({"view": view, "key": DISCIPLINE_VIEW, "value": "architecture"}),
                )
                .optional(),
            );
        }
        if existing.is_none_or(|v| !placed(snapshot, v)) {
            plans.push(Drawing {
                view: existing.map_or_else(
                    || json!({"$plan_view": storey.to_string()}),
                    |v| json!(v.to_string()),
                ),
                width,
                height: depth,
                around: [0, 0],
            });
        }
    }

    // The heights of sections and elevations, with the roof.
    let tall = mm(house.levels[1] - house.levels[0])
        + mm(house.print.width().min(house.print.depth())) / 4
        + 1500;
    let marks = docs::LEVELS[0];
    let drawing = |view: Value, length: f64| Drawing {
        view,
        width: mm(length) + 3000,
        height: tall,
        around: [marks, docs::LEVELS[1]],
    };
    let mut sections = Vec::new();
    let there = model_views(snapshot, house.id, ViewKind::Section);
    let p = house.print;
    // Off the middle, where walls often stand.
    let (x, y) = (p.x0 + p.width() * 0.55, p.y0 + p.depth() * 0.3);
    if there.is_empty() {
        for (letter, start, end, length) in [
            ("A", [x, p.y0 - 1.5], [x, p.y1 + 1.5], p.depth()),
            ("B", [p.x0 - 1.5, y], [p.x1 + 1.5, y], p.width()),
        ] {
            let word = t("Section", "Kesit");
            let name = named(&format!("{word} {letter}-{letter}"));
            let key = format!("drawings.{}.{letter}", house.index);
            out.push(
                Step::new(
                    "archbuilder.view.create_section",
                    json!({"start": start, "end": end, "name": name, "building": id}),
                )
                .bind(&*key, "view"),
            );
            sections.push(drawing(reference(key), length));
        }
    }
    for view in there.into_iter().filter(|v| !placed(snapshot, *v)) {
        sections.push(drawing(json!(view.to_string()), p.width().max(p.depth())));
    }
    let mut elevations = Vec::new();
    let there = model_views(snapshot, house.id, ViewKind::Elevation);
    if there.is_empty() {
        let mut step = Step::new(
            "archbuilder.view.create_elevations",
            json!({ "building": id }),
        );
        // North, east, south and west.
        for (i, length) in [p.width(), p.depth(), p.width(), p.depth()]
            .into_iter()
            .enumerate()
        {
            let key = format!("drawings.{}.e{i}", house.index);
            step = step.bind(&*key, &format!("views/{i}"));
            elevations.push(drawing(reference(key), length));
        }
        out.push(step);
        let [mark, past] = docs::PAST_DIMENSIONS;
        docs::close_elevations(
            out,
            &std::array::from_fn(|i| reference(format!("drawings.{}.e{i}", house.index))),
            [mm(p.x0), mm(p.y0), mm(p.x1), mm(p.y1)],
            [past * 100 + docs::EAVE; 4],
            mark * scale,
            |p| p.map(crate::geom::meters),
        );
    }
    let seen = there
        .iter()
        .filter(|v| view_settings::of_view(snapshot, **v, "hide.foundation").is_none())
        .map(|v| json!(v.to_string()));
    let new = (0..if there.is_empty() { 4 } else { 0 })
        .map(|i| reference(format!("drawings.{}.e{i}", house.index)));
    // What is under the ground is not part of an elevation.
    for view in seen.chain(new) {
        out.push(
            Step::new(
                "archbuilder.view.set_setting",
                json!({"view": view, "key": "hide.foundation", "value": "true"}),
            )
            .optional(),
        );
    }
    for view in there.into_iter().filter(|v| !placed(snapshot, *v)) {
        elevations.push(drawing(json!(view.to_string()), p.width().max(p.depth())));
    }

    for (from, name, scale, drawings) in [
        (101, t("Floor plans", "Kat planları"), scale, plans),
        (
            201,
            t("Sections", "Kesitler"),
            docs::scale_for(&sections, paper),
            sections,
        ),
        (
            301,
            t("Elevations", "Görünüşler"),
            docs::scale_for(&elevations, paper),
            elevations,
        ),
    ] {
        if !drawings.is_empty() {
            new_sheets(
                out,
                taken,
                (&prefix, from, scale, paper),
                &named(name),
                &drawings,
            );
        }
    }
}

/// The lists that the document lacks: of each kind of building when there are several.
fn schedules(out: &mut Vec<Step>, scene: &Scene<'_>, completed: &[&House], many: bool) {
    let snapshot = scene.snapshot;
    let there = schedule::all(snapshot);
    let t = |en: &'static str, tr: &'static str| if scene.turkish { tr } else { en };
    let of: Vec<Option<(usize, &str)>> = if many {
        completed
            .iter()
            .map(|h| Some((h.index + 1, h.name.as_str())))
            .collect()
    } else {
        vec![None]
    };
    for building in of {
        let filter = building.map(|(_, name)| format!("building == \"{name}\""));
        let lacks = |name: &str| {
            let Some(category) = schedule::Category::of_name(name) else {
                return false;
            };
            let listed = there
                .iter()
                .any(|s| s.category == category && (s.filter.is_none() || s.filter == filter));
            let mut all = schedule::Schedule::new(name, category);
            all.filter.clone_from(&filter);
            !listed && schedule::table(snapshot, &all).is_ok_and(|t| !t.rows.is_empty())
        };
        if ["rooms", "doors", "windows"].iter().any(|c| lacks(c)) {
            out.push(docs::schedule_step(t, building, lacks));
        }
    }
    let circuits = schedule::Category::Circuits;
    if !there.iter().any(|s| s.category == circuits)
        && !spatial::objects(snapshot, types::CIRCUIT).is_empty()
    {
        out.push(
            Step::new(
                "archbuilder.schedule.place_all",
                json!({
                    "lists": [{"category": "circuits", "name": t("Panel schedule", "Pano listesi")}],
                    "sheet_name": t("Panel schedule", "Pano listesi"),
                    "prefix": "E-",
                    "first": 601,
                }),
            )
            .optional(),
        );
    }
}

/// The room on paper for the dimensions around the plot.
const SITE_DIMENSIONS: Mm = 28;
/// The width on paper of the figures beside the plot.
const FIGURES: Mm = 52;

/// The figures of the plot: its area, what is built on it and the ratios.
fn site_figures(snapshot: &Snapshot, plot: Rect, turkish: bool) -> String {
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let mut footprint = 0.0;
    let mut gross = 0.0;
    let mut storeys = 0;
    for b in &spatial::buildings(snapshot) {
        let levels = spatial::storeys(snapshot, b.id);
        for (k, s) in levels.iter().enumerate() {
            let places: Vec<[f64; 2]> = room::of_storey(snapshot, s.storey.id)
                .iter()
                .filter_map(|r| Rect::of(r.footprint.polygon.iter().copied()))
                .map(Rect::middle)
                .collect();
            // Slabs that carry rooms: not the paving and not the balconies.
            let area: f64 = spatial::children(snapshot, types::FLOOR, s.storey.id)
                .iter()
                .filter(|f| !site::is_paving(snapshot, f))
                .filter_map(|f| Floor::from_values(&f.values)?.boundary_in(snapshot))
                .filter(|b| {
                    let slab = Rect::of(b.loops.iter().flatten().copied());
                    slab.is_some_and(|r| places.iter().any(|p| r.contains(*p)))
                })
                .map(|b| b.area())
                .sum();
            gross += area;
            if k == 0 {
                footprint += area;
            }
        }
        storeys = storeys.max(used(snapshot, b.id));
    }
    let size = plot.width() * plot.depth();
    let bays = bays(snapshot);
    let accessible = bays.iter().filter(|b| b.1).count();
    let ratio = |v: f64| {
        let text = format!("{:.2}", v / size);
        if turkish {
            text.replace('.', ",")
        } else {
            text
        }
    };
    let mut rows = vec![
        format!("{}: {size:.0} m²", t("Plot area", "Arsa alanı")),
        format!("{}: {footprint:.0} m²", t("Footprint", "Taban alanı")),
        format!(
            "{}: {gross:.0} m²",
            t("Gross floor area", "Toplam kat alanı")
        ),
        format!("{}: {}", t("Site coverage", "TAKS"), ratio(footprint)),
        format!("{}: {}", t("Floor area ratio", "KAKS"), ratio(gross)),
        format!("{}: {storeys}", t("Storeys", "Kat sayısı")),
    ];
    let cars = bays.len() + outside::car_places(snapshot);
    if cars > 0 {
        rows.push(format!("{}: {cars}", t("Parking spaces", "Otopark yeri")));
    }
    if accessible > 0 {
        rows.push(format!(
            "{}: {accessible}",
            t("of these accessible", "Engelli yeri")
        ));
    }
    rows.join("\n")
}

/// The number of storeys with rooms.
fn used(snapshot: &Snapshot, building: ObjectId) -> usize {
    spatial::storeys(snapshot, building)
        .iter()
        .filter(|s| !room::of_storey(snapshot, s.storey.id).is_empty())
        .count()
}

/// The parking bays outdoors: the middle of the aisle in front of each, and whether it is an
/// accessible one.
fn bays(snapshot: &Snapshot) -> Vec<([f64; 2], bool)> {
    let mut bays: Vec<_> = spatial::objects(snapshot, types::COMPONENT)
        .iter()
        .filter_map(|o| {
            let c = Component::of(o)?;
            let accessible = match site::family_key(snapshot, &c)? {
                "parking_bay" => false,
                "parking_bay_accessible" => true,
                _ => return None,
            };
            let [x, y] = [site::bay_width(accessible) / 2.0, -site::AISLE / 2.0];
            let (sin, cos) = c.rotation.sin_cos();
            Some((
                [
                    c.origin[0] + x * cos - y * sin,
                    c.origin[1] + x * sin + y * cos,
                ],
                accessible,
            ))
        })
        .collect();
    read::by_place(&mut bays, |b: &([f64; 2], bool)| b.0);
    bays
}

/// What is written on the parking of the site plan, in English and in Turkish.
const PARKING: [&str; 2] = ["PARKING", "OTOPARK"];

/// Writes the names on the site plan: the street, the entrances, the parking, the buildings and,
/// beside the plot, its figures.
fn site_names(out: &mut Vec<Step>, scene: &Scene<'_>, houses: &[House], (plot, scale): (Rect, Mm)) {
    let snapshot = scene.snapshot;
    let t = |en: &'static str, tr: &'static str| if scene.turkish { tr } else { en };
    let paper = f64::from(u32::try_from(scale).unwrap_or(100)) / 1000.0;
    let height = 2.5 * paper;
    let mut note = |text: &str, at: [f64; 2], centred: bool| {
        let [x0, y0, x1, y1] = text_box(text, at, height, 0.0, centred);
        let at = if centred { [x0, y1] } else { at };
        out.push(
            Step::new(
                "archbuilder.annotation.text",
                json!({"view": reference("drawings.site"), "text": text, "at": at}),
            )
            .optional(),
        );
        [x1 - x0, y1 - y0]
    };
    let doors: Vec<_> = houses
        .iter()
        .flat_map(|h| {
            let all = site::entrances(snapshot, h.id);
            all.into_iter().map(move |e| (h.id, e))
        })
        .collect();
    let street = site::street(&doors).world([0.0, -1.0]);
    let middle = plot.middle();
    // Below the plot nothing else is written; on the other sides past the dimensions.
    let below = street[1] < -0.5;
    let away = if below { 5.0 } else { 24.0 } * paper;
    // On a narrow plot beside the title, which begins at its left edge.
    let past = plot.x0 + if below { 40.0 * paper } else { 0.0 };
    note(
        t("STREET", "YOL"),
        [
            middle[0].max(past) + street[0] * (plot.width() / 2.0 + away),
            middle[1] + street[1] * (plot.depth() / 2.0 + away),
        ],
        true,
    );
    let faces = |d: &site::Entrance| d.out[0] * street[0] + d.out[1] * street[1] > 0.5;
    for (of, door) in &doors {
        let mut same = doors.iter().filter(|d| d.0 == *of).map(|d| &d.1);
        // The door to the garden of a house that is entered from the street.
        if !same.clone().any(|d| d.main) && !faces(door) && same.any(|d| faces(d) && !d.shop) {
            continue;
        }
        // On the small scales the shops stand closer than the word is long.
        if door.shop && scale > 200 {
            continue;
        }
        let text = if door.shop {
            t("Shop", "Dükkan")
        } else if door.main || !doors.iter().any(|d| d.0 == *of && d.1.main) {
            t("Entrance", "Giriş")
        } else {
            t("Exit", "Çıkış")
        };
        let [x0, y0, x1, y1] = text_box(text, [0.0, 0.0], height, 0.0, true);
        let half = (door.out[0] * (x1 - x0))
            .abs()
            .max((door.out[1] * (y1 - y0)).abs())
            / 2.0;
        let off = half + 1.5 * paper;
        note(
            text,
            [
                door.at[0] + door.out[0] * off,
                door.at[1] + door.out[1] * off,
            ],
            true,
        );
    }
    if let Some(all) = Rect::of(bays(snapshot).iter().map(|b| b.0)) {
        // On the aisle nearest to the middle of the parking.
        let far = |p: &[f64; 2]| {
            let m = all.middle();
            (p[0] - m[0]).hypot(p[1] - m[1])
        };
        let near = bays(snapshot).into_iter().map(|b| b.0);
        if let Some(at) = near.min_by(|a, b| far(a).total_cmp(&far(b))) {
            note(PARKING[usize::from(scene.turkish)], at, true);
        }
    }
    for house in houses {
        note(&roof_name(scene, house), house.print.middle(), true);
    }
    note(
        &site_figures(snapshot, plot, scene.turkish),
        [plot.x1 + 18.0 * paper, plot.y1],
        false,
    );
}

/// What the site plan names beside the houses.
struct Beside {
    name: String,
    rect: Rect,
    /// A floor that must not look like the paving, and its color.
    colored: Option<(ObjectId, &'static str)>,
}

fn beside(snapshot: &Snapshot) -> Vec<Beside> {
    let all = outside::all(snapshot).into_iter();
    all.filter(|o| {
        !matches!(
            o.kind,
            outside::Kind::GardenWall | outside::Kind::BoundaryWall
        )
    })
    .filter_map(|o| {
        let floors: Vec<_> = o
            .parts
            .iter()
            .filter_map(|p| spatial::get(snapshot, *p))
            .filter(|f| Floor::from_values(&f.values).is_some())
            .collect();
        let own = |f: &&std::sync::Arc<arc_doc::Object>| {
            types::text(&f.values, 0) == Some(o.name.as_str())
        };
        let body = floors.iter().find(own)?;
        let colored = match o.kind {
            outside::Kind::Terrace => Some((body.id, "#ecd9c0")),
            outside::Kind::Pool => floors
                .iter()
                .find(|f| !site::is_paving(snapshot, f))
                .map(|water| (water.id, "#c3def0")),
            _ => None,
        };
        Some(Beside {
            rect: Rect::of(outside::floor_outline(snapshot, body.id)?)?,
            name: o.name,
            colored,
        })
    })
    .collect()
}

/// Names what stands beside the houses on the site plan `view`, and gives a terrace and the water
/// of a pool a color, so that neither reads as paving. The names of what is gone go too.
fn name_beside(
    out: &mut Vec<Step>,
    snapshot: &Snapshot,
    (view, scale): (&Value, f64),
    there: Option<ObjectId>,
) {
    let height = annotation::paper::TEXT * scale / 1000.0;
    let entries = there.map_or_else(Vec::new, |v| annotation::of_view(snapshot, v));
    let object = there.and_then(|v| spatial::get(snapshot, v));
    let overrides = object.map_or_else(Vec::new, |v| graphics::read_elements(&v.values));
    let mut old: Vec<(ObjectId, String, [f64; 2])> = entries
        .iter()
        .filter(|e| e.annotation.kind == Kind::Text)
        .filter_map(|e| Some((e.id, e.annotation.text.clone()?, e.annotation.position?)))
        .filter(|(_, text, _)| outside::is_name(text))
        .collect();
    for one in beside(snapshot) {
        if let Some((floor, color)) = one.colored
            && !overrides.iter().any(|(e, _)| *e == floor)
        {
            out.push(
                Step::new(
                    "archbuilder.view.override_elements",
                    json!({"view": view, "elements": [floor.to_string()], "color": color}),
                )
                .optional(),
            );
        }
        let kept = |(_, text, at): &(ObjectId, String, [f64; 2])| {
            *text == one.name && one.rect.grown(1.0).contains(*at)
        };
        if let Some(k) = old.iter().position(kept) {
            old.remove(k);
            continue;
        }
        let [x0, _, _, y1] = text_box(&one.name, one.rect.middle(), height, 0.0, true);
        out.push(
            Step::new(
                "archbuilder.annotation.text",
                json!({"view": view, "text": one.name, "at": [x0, y1]}),
            )
            .optional(),
        );
    }
    if !old.is_empty() {
        let gone: Vec<String> = old.iter().map(|o| o.0.to_string()).collect();
        out.push(
            Step::new(
                "archbuilder.annotation.delete",
                json!({ "annotations": gone }),
            )
            .optional(),
        );
    }
}

/// What stands on the roof of a building in the site plan: its name and its storeys.
fn roof_name(scene: &Scene<'_>, house: &House) -> String {
    let storeys = match (scene.turkish, used(scene.snapshot, house.id)) {
        (true, n) => format!("{n} kat"),
        (false, 1) => "1 storey".to_owned(),
        (false, n) => format!("{n} storeys"),
    };
    format!("{}\n{storeys}", house.name)
}

/// The parts of the garages: of all that stands beside a house, they alone have walls that are on
/// its floor plan and count for the distance to the plot line.
fn garages(snapshot: &Snapshot) -> BTreeSet<ObjectId> {
    outside::all(snapshot)
        .into_iter()
        .filter(|o| o.kind == outside::Kind::Garage)
        .flat_map(|o| o.parts)
        .collect()
}

/// The box of the walls of the houses with the garages beside them.
fn built(snapshot: &Snapshot, houses: &[House]) -> Option<Rect> {
    let garages = garages(snapshot)
        .into_iter()
        .filter_map(|p| Wall::of(snapshot, &*spatial::get(snapshot, p)?))
        .filter_map(|w| Rect::of(w.plain_footprint()));
    houses
        .iter()
        .map(|h| h.print)
        .chain(garages)
        .reduce(Rect::union)
}

/// The lines that measure from the buildings to the plot line on the four sides, and their turn.
/// They stand above and right of the plot, on its edge: the bays and paths inside it stay clear.
fn yards(plot: Rect, union: Rect) -> Vec<([[f64; 2]; 2], f64)> {
    let up = std::f64::consts::FRAC_PI_2;
    [
        ([[plot.x1, plot.y0], [plot.x1, union.y0]], up),
        ([[plot.x1, union.y1], [plot.x1, plot.y1]], up),
        ([[plot.x0, plot.y1], [union.x0, plot.y1]], 0.0),
        ([[union.x1, plot.y1], [plot.x1, plot.y1]], 0.0),
    ]
    .into_iter()
    .filter(|([a, b], _)| (a[0] - b[0]).hypot(a[1] - b[1]) > 0.05)
    .collect()
}

/// A linear dimension between two points of a view.
fn free_dimension(view: &Value, [a, b]: [[f64; 2]; 2], rotation: f64, offset: f64) -> Step {
    Step::new(
        "archbuilder.annotation.dimension",
        json!({
            "view": view,
            "style": "linear",
            "rotation": rotation,
            "anchors": [{"role": "free", "at": a}, {"role": "free", "at": b}],
            "offset": offset,
        }),
    )
    .optional()
}

/// The distances to the plot line in a site plan, after a building has another outline.
fn yards_follow(
    out: &mut Vec<Step>,
    snapshot: &Snapshot,
    houses: &[House],
    (view, plot): (ObjectId, Rect),
) {
    let Some(union) = built(snapshot, houses) else {
        return;
    };
    let near = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.005;
    let mut wanted = yards(plot, union);
    let on =
        |axis: usize, at: f64, ends: &[[f64; 2]]| ends.iter().all(|p| (p[axis] - at).abs() < 0.005);
    let slabs: Vec<Vec<[f64; 2]>> = outside::parts(snapshot)
        .into_iter()
        .filter_map(|p| outside::floor_outline(snapshot, p))
        .collect();
    let mut offset = None;
    let mut old = Vec::new();
    for entry in annotation::of_view(snapshot, view) {
        let a = &entry.annotation;
        let free = a.kind == Kind::Dimension && a.anchors.iter().all(|a| a.object.is_none());
        let ends: Vec<[f64; 2]> = a.anchors.iter().map(|a| a.at).collect();
        let [p, q] = ends[..] else { continue };
        let whole = near(p, [plot.x0, plot.y1]) && near(q, [plot.x1, plot.y1]);
        // The size of a terrace that ends at the plot line.
        let slab = slabs
            .iter()
            .any(|s| ends.iter().all(|e| s.iter().any(|c| near(*c, *e))));
        if !free || whole || slab || !(on(0, plot.x1, &ends) || on(1, plot.y1, &ends)) {
            continue;
        }
        offset = Some(a.offset.abs());
        let there = wanted
            .iter()
            .position(|([a, b], _)| near(*a, p) && near(*b, q));
        match there {
            Some(k) => {
                wanted.remove(k);
            }
            None => old.push(entry.id.to_string()),
        }
    }
    // A plan whose distances someone took away stays without them.
    let Some(chain) = offset else {
        return;
    };
    for (ends, rotation) in wanted {
        let offset = if rotation > 0.0 { -chain } else { chain };
        out.push(free_dimension(
            &json!(view.to_string()),
            ends,
            rotation,
            offset,
        ));
    }
    if !old.is_empty() {
        out.push(
            Step::new(
                "archbuilder.annotation.delete",
                json!({ "annotations": old }),
            )
            .optional(),
        );
    }
}

/// Brings the figures of a site plan that stands up to date.
fn refresh_site(
    out: &mut Vec<Step>,
    scene: &Scene<'_>,
    houses: &[House],
    (view, plot): (ObjectId, Rect),
) {
    yards_follow(out, scene.snapshot, houses, (view, plot));
    let scale = spatial::get(scene.snapshot, view)
        .and_then(|v| PlanView::from_values(&v.values))
        .map_or(200.0, |v| v.scale);
    let shown = json!(view.to_string());
    name_beside(out, scene.snapshot, (&shown, scale), Some(view));
    let figures = site_figures(scene.snapshot, plot, scene.turkish);
    let mut wanted: Vec<(String, String)> = houses
        .iter()
        .map(|h| (format!("{}\n", h.name), roof_name(scene, h)))
        .collect();
    wanted.push((
        figures.split(':').next().unwrap_or_default().to_owned(),
        figures,
    ));
    for entry in annotation::of_view(scene.snapshot, view) {
        let Some(old) = entry.annotation.text else {
            continue;
        };
        if PARKING.contains(&old.as_str()) && bays(scene.snapshot).is_empty() {
            out.push(
                Step::new(
                    "archbuilder.annotation.delete",
                    json!({"annotations": [entry.id.to_string()]}),
                )
                .optional(),
            );
        }
        let now = wanted.iter().find(|(start, _)| old.starts_with(start));
        if let Some((_, now)) = now.filter(|(_, now)| *now != old) {
            out.push(
                Step::new(
                    "archbuilder.annotation.replace_text",
                    json!({"view": view.to_string(), "find": old, "replace": now}),
                )
                .optional(),
            );
        }
    }
}

/// The largest scale and the smallest paper that take a drawing of the plot and its figures.
fn site_sheet([width, depth]: [Mm; 2]) -> (Mm, docs::Paper) {
    [
        (100, 0),
        (100, 1),
        (200, 0),
        (200, 1),
        (500, 0),
        (500, 1),
        (500, 2),
    ]
    .into_iter()
    .map(|(scale, paper)| (scale, docs::Paper::of(paper)))
    .find(|&(scale, paper)| {
        docs::arrange(
            &[[
                width / scale + 2 * SITE_DIMENSIONS + FIGURES,
                depth / scale + 2 * SITE_DIMENSIONS + docs::TITLE,
            ]],
            paper,
        )
        .is_some()
    })
    .unwrap_or((1000, docs::Paper::of(2)))
}

/// A plan of the whole plot from above with the distances to its boundary, on a sheet of its own.
#[allow(clippy::too_many_lines, reason = "one step per part of the plan")]
fn site_plan(
    out: &mut Vec<Step>,
    scene: &Scene<'_>,
    houses: &[House],
    taken: &mut BTreeSet<String>,
) {
    let snapshot = scene.snapshot;
    let plot = spatial::objects(snapshot, types::PROPERTY_LINE)
        .iter()
        .filter_map(|o| topo::line_points(&o.values))
        .filter_map(Rect::of)
        .reduce(Rect::union);
    let (Some(plot), Some(union), Some(ground)) = (
        plot,
        houses.iter().map(|h| h.print).reduce(Rect::union),
        houses.first().and_then(|h| h.storeys.first()),
    ) else {
        return;
    };
    let there = view::all(snapshot)
        .into_iter()
        // The plans of a shadow study are seen like a site plan but are not it.
        .find(|v| view_settings::of_view(snapshot, v.id, SITE_VIEW).as_deref() == Some("true"));
    if let Some(view) = there {
        refresh_site(out, scene, houses, (view.id, plot));
        return;
    }
    let name = if scene.turkish {
        "Vaziyet planı"
    } else {
        "Site plan"
    };
    let (scale, paper) = site_sheet([mm(plot.width()), mm(plot.depth())]);
    let shown = plot.grown(meters(SITE_DIMENSIONS * scale));
    let shown = Rect {
        x1: shown.x1 + meters(FIGURES * scale),
        ..shown
    };
    let parent = plan_of(snapshot, ground.0).unwrap_or(ground.0).to_string();
    let site = reference("drawings.site");
    out.push(
        Step::new(
            "archbuilder.view.create_callout",
            json!({
                "view": parent,
                "from": [shown.x0, shown.y0],
                "to": [shown.x1, shown.y1],
                "name": name,
                "scale": scale,
            }),
        )
        .bind("drawings.site", "view")
        .optional(),
    );
    out.push(
        Step::new(
            "archbuilder.view.set_setting",
            json!({"view": site, "key": SITE_VIEW, "value": "true"}),
        )
        .optional(),
    );
    // From above, everything down to the paving.
    for (field, value) in [
        ("top", json!(1000.0)),
        ("cut", json!(999.0)),
        ("depth", json!(-5.0)),
    ] {
        out.push(
            Step::new(
                "archbuilder.view.set",
                json!({"view": site, "field": field, "value": value}),
            )
            .optional(),
        );
    }
    // The grids are not of the site; what stands inside the buildings is left out by the rule
    // of the view.
    let unwanted: Vec<String> = spatial::objects(snapshot, types::GRID)
        .iter()
        .map(|g| g.id.to_string())
        .collect();
    if !unwanted.is_empty() {
        out.push(
            Step::new(
                "archbuilder.view.hide_elements",
                json!({"view": site, "objects": unwanted}),
            )
            .optional(),
        );
    }
    let chain = f64::from(u32::try_from(scale).unwrap_or(100)) * 0.008;
    let up = std::f64::consts::FRAC_PI_2;
    for (ends, rotation) in yards(plot, built(snapshot, houses).unwrap_or(union)) {
        // A positive offset is up, or left of a turned chain.
        let offset = if rotation > 0.0 { -chain } else { chain };
        out.push(free_dimension(&site, ends, rotation, offset));
    }
    // The size of the plot: the width outside the chain above, the depth on the left.
    out.push(free_dimension(
        &site,
        [[plot.x0, plot.y1], [plot.x1, plot.y1]],
        0.0,
        2.0 * chain,
    ));
    let left = [[plot.x0, plot.y0], [plot.x0, plot.y1]];
    out.push(free_dimension(&site, left, up, chain));
    site_names(out, scene, houses, (plot, scale));
    let denominator = f64::from(u32::try_from(scale).unwrap_or(100));
    name_beside(out, snapshot, (&site, denominator), None);
    let drawing = Drawing {
        view: site,
        width: mm(shown.width()),
        height: mm(shown.depth()),
        around: [0, 0],
    };
    new_sheets(out, taken, ("A-", 1, scale, paper), name, &[drawing]);
}

/// The plans of the structure and the services that stand in a building: one per storey of
/// each arrangement, without furniture and room names, on sheets of their own.
#[allow(clippy::too_many_lines, reason = "one step per setting of the view")]
fn discipline_plans(
    out: &mut Vec<Step>,
    scene: &Scene<'_>,
    house: &House,
    (many, taken): (bool, &mut BTreeSet<String>),
) {
    let snapshot = scene.snapshot;
    let t = |en: &'static str, tr: &'static str| if scene.turkish { tr } else { en };
    let (scale, paper) = plan_sheet(house);
    let shown = house.print.grown(2.0);
    let views = view::all(snapshot);
    for (discipline, letter, title) in [
        (
            "structure",
            "S",
            t("Structural plan", "Taşıyıcı sistem planı"),
        ),
        (
            "mechanical",
            "M",
            t("Mechanical plan", "Mekanik tesisat planı"),
        ),
        (
            "electrical",
            "E",
            t("Electrical plan", "Elektrik tesisat planı"),
        ),
    ] {
        // What stands alike on several storeys is drawn once, and named after all of them.
        let mut groups: Vec<Alike> = Vec::new();
        for (at, &(storey, _)) in house.storeys.iter().enumerate() {
            let (arrangement, footed) = arrangement(snapshot, storey, discipline);
            if arrangement.is_empty() {
                continue;
            }
            let level = spatial::get(snapshot, storey)
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                .unwrap_or_default();
            let level = (at, level);
            match groups.iter_mut().find(|g| g.0 == arrangement) {
                Some(group) => {
                    group.3.push(level);
                    group.4.push(storey);
                }
                None => groups.push((arrangement, storey, footed, vec![level], vec![storey])),
            }
        }
        let mut drawings = Vec::new();
        for (n, (_, storey, footed, levels, stored)) in groups.into_iter().enumerate() {
            let level = span(&levels);
            let title = if footed {
                t("Foundation plan", "Temel planı")
            } else {
                title
            };
            let name = if many {
                format!("{} - {title} - {level}", house.name)
            } else {
                format!("{title} - {level}")
            };
            let there: Vec<_> = stored
                .iter()
                .flat_map(|s| {
                    views.iter().filter(|v| {
                        v.header.owner == Some(*s)
                            && view_settings::of_view(snapshot, v.id, DISCIPLINE_VIEW).as_deref()
                                == Some(discipline)
                    })
                })
                .collect();
            if let Some((first, rest)) = there.split_first() {
                follow(out, first, (shown, &name, title));
                // Storeys that have become alike are drawn once.
                for other in rest {
                    if types::text(&other.values, 0).is_some_and(|n| n.contains(title)) {
                        out.push(
                            Step::new(
                                "archbuilder.view.delete",
                                json!({"view": other.id.to_string()}),
                            )
                            .optional(),
                        );
                    }
                }
                continue;
            }
            let bound = format!("drawings.{discipline}.{}.{n}", house.id);
            let view = reference(&bound);
            let parent = plan_of(snapshot, storey).unwrap_or(storey).to_string();
            out.push(
                Step::new(
                    "archbuilder.view.create_callout",
                    json!({
                        "view": parent,
                        "from": [shown.x0, shown.y0],
                        "to": [shown.x1, shown.y1],
                        "name": name,
                        "scale": scale,
                    }),
                )
                .bind(bound, "view")
                .optional(),
            );
            out.push(
                Step::new(
                    "archbuilder.view.set_setting",
                    json!({"view": view, "key": DISCIPLINE_VIEW, "value": discipline}),
                )
                .optional(),
            );
            for (field, shown) in [
                ("show_ducts", discipline == "mechanical"),
                ("show_pipes", discipline == "mechanical"),
                ("show_electrical", discipline == "electrical"),
            ] {
                out.push(
                    Step::new(
                        "archbuilder.view.set",
                        json!({"view": view, "field": field, "value": shown}),
                    )
                    .optional(),
                );
            }
            let paving: Vec<String> = spatial::children(snapshot, types::FLOOR, storey)
                .iter()
                .filter(|f| site::is_paving(snapshot, f))
                .map(|f| f.id.to_string())
                .collect();
            if !paving.is_empty() {
                out.push(
                    Step::new(
                        "archbuilder.view.hide_elements",
                        json!({"view": view, "objects": paving}),
                    )
                    .optional(),
                );
            }
            if discipline == "structure" {
                // Columns by mark; footings by their sizes on the foundation plan, which would
                // be unreadable with the beams too.
                let sized = if footed { "foundations" } else { "framing" };
                for (category, mark_only) in [("structural_columns", true), (sized, false)] {
                    out.push(
                        Step::new(
                            "archbuilder.annotation.tag_all",
                            json!({"view": view, "category": category, "mark_only": mark_only}),
                        )
                        .optional(),
                    );
                }
            }
            // The bubbles of the grids stand outside the crop.
            let width = mm(shown.width()) + 3000;
            // Room for the legend beside a services plan, where the paper has it.
            let legend = if discipline == "structure" {
                0
            } else {
                (paper.width - 40 - width / scale).clamp(0, 90)
            };
            drawings.push(Drawing {
                view,
                width,
                height: mm(shown.depth()) + 3000,
                around: [legend, 0],
            });
        }
        if !drawings.is_empty() {
            let prefix = if many {
                format!("{letter}{}-", house.index + 1)
            } else {
                format!("{letter}-")
            };
            let name = if many {
                format!("{} - {title}", house.name)
            } else {
                title.to_owned()
            };
            let numbers = new_sheets(out, taken, (&prefix, 101, scale, paper), &name, &drawings);
            // The structural plan has its marks in the schedules; services plans are read with a
            // legend beside them.
            if discipline != "structure" {
                for number in numbers {
                    out.push(
                        Step::new(
                            "archbuilder.sheet.place_item",
                            json!({
                                "sheet": reference(format!("sheet.{number}")),
                                "kind": "legend",
                                "viewport": reference(format!("viewport.{number}")),
                            }),
                        )
                        .optional(),
                    );
                }
            }
        }
    }
}

/// Storeys that are drawn once: what they have, the first of them, whether it stands on
/// foundations, and the places, names and identifiers of all.
type Alike = (
    Vec<String>,
    ObjectId,
    bool,
    Vec<(usize, String)>,
    Vec<ObjectId>,
);

/// Keeps the plan of a discipline around the building and named after the storeys it shows.
fn follow(out: &mut Vec<Step>, view: &arc_doc::Object, (shown, name, title): (Rect, &str, &str)) {
    let now = types::text(&view.values, 0).unwrap_or_default();
    // A name a person gave stays.
    if now != name && now.contains(title) {
        out.push(
            Step::new(
                "archbuilder.view.rename",
                json!({"view": view.id.to_string(), "name": name}),
            )
            .optional(),
        );
    }
    let covers = archbuilder_model::crop::of(&view.values).is_some_and(|c| {
        [
            c.min[0] - shown.x0,
            c.min[1] - shown.y0,
            c.max[0] - shown.x1,
            c.max[1] - shown.y1,
        ]
        .iter()
        .all(|d| d.abs() < 0.05)
    });
    if !covers {
        out.push(
            Step::new(
                "archbuilder.view.set_crop",
                json!({
                    "view": view.id.to_string(),
                    "from": [shown.x0, shown.y0],
                    "to": [shown.x1, shown.y1],
                }),
            )
            .optional(),
        );
    }
}

/// The names of storeys drawn once: "1.–4. kat" for "1. kat" to "4. kat", and "2. kat, 4. kat"
/// when the one between them is drawn on its own.
fn span(levels: &[(usize, String)]) -> String {
    let named: Vec<String> = levels
        .chunk_by(|a, b| a.0 + 1 == b.0)
        .filter_map(|run| {
            let (first, last) = (&run.first()?.1, &run.last()?.1);
            Some(match (first.split_once(' '), last.split_once(' ')) {
                _ if first == last => first.clone(),
                (Some((a, x)), Some((b, y))) if x == y && a.ends_with('.') => {
                    format!("{a}–{b} {x}")
                }
                _ => format!("{first} – {last}"),
            })
        })
        .collect();
    named.join(", ")
}

/// What a storey has of a discipline, the same on storeys that are alike, and whether it
/// stands on foundations.
fn arrangement(snapshot: &Snapshot, storey: ObjectId, discipline: &str) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut footed = false;
    if discipline == "structure" {
        for key in [types::COLUMN, types::BEAM, types::FOUNDATION] {
            for object in spatial::children(snapshot, key, storey) {
                footed |= key == types::FOUNDATION;
                if let Some(body) = structural::body(snapshot, &object) {
                    out.push(format!("{key} {:.2?}", body.outlines));
                }
            }
        }
    } else {
        let left_out = outside_discipline(snapshot, discipline);
        for object in spatial::children(snapshot, types::RUN, storey) {
            if !left_out.contains(&object.id)
                && let Some(run) = Run::from_values(&object.values)
            {
                out.push(format!("{:.2?}", run.path));
            }
        }
        // Sanitary fixtures alone make no mechanical plan.
        if !out.is_empty() || discipline == "electrical" {
            out.extend(
                loaded::components(snapshot)
                    .iter()
                    .filter(|c| c.storey == Some(storey) && !left_out.contains(&c.id))
                    .map(|c| format!("{} {:.2?}", c.family_type, c.origin)),
            );
        }
    }
    // The sheet shows the walls and rooms too, so storeys are alike only when these are.
    if !out.is_empty() {
        for object in spatial::walls(snapshot, storey) {
            if let Some(wall) = Wall::of(snapshot, &object) {
                out.push(format!("wall {:.2?}", wall.plain_footprint()));
                for (_, door) in insert::hosted(snapshot, object.id) {
                    let spot = (door.distance, door.width, door.sill);
                    out.push(format!("opening {:.2?} {spot:.2?}", wall.start));
                }
            }
        }
        // Where a room is, not the point it was made at, which a drawing does not show.
        for entry in room::of_storey(snapshot, storey) {
            let middle = Rect::of(entry.footprint.polygon).map(Rect::middle);
            out.push(format!("room {} {middle:.1?}", entry.room.name));
        }
    }
    out.sort();
    (out, footed)
}

/// The disciplines that get plans of their own.
const SERVICE_PLANS: [&str; 3] = ["structure", "mechanical", "electrical"];

/// What is built beside a house is on the plan of the storey it stands on: the storeys above and
/// the plans of the services leave it out. The site plan shows that of every house.
// shortcut: a lamp or socket out there is left off the services plans too; draw outbuildings
// whole on them when they get services of their own.
fn hide_beside(out: &mut Vec<Step>, snapshot: &Snapshot, houses: &[House]) {
    let mut parts = outside::parts(snapshot);
    if parts.is_empty() {
        return;
    }
    let storeys: BTreeSet<ObjectId> = houses
        .iter()
        .flat_map(|h| h.storeys.iter().map(|s| s.0))
        .collect();
    let stands: BTreeSet<ObjectId> = parts
        .iter()
        .filter_map(|id| spatial::get(snapshot, *id)?.header.owner)
        .collect();
    // Hiding a wall does not hide the doors and windows in it.
    let hosted: Vec<ObjectId> = parts
        .iter()
        .flat_map(|id| insert::hosted(snapshot, *id))
        .map(|(o, _)| o.id)
        .collect();
    parts.extend(hosted);
    let mut views: Vec<(Value, Vec<ObjectId>)> = view::all(snapshot)
        .iter()
        .filter(|v| {
            let site = view_settings::of_view(snapshot, v.id, SITE_VIEW).is_some();
            v.header.owner.filter(|_| !site).is_some_and(|s| {
                storeys.contains(&s)
                    && (!stands.contains(&s)
                        || view_settings::of_view(snapshot, v.id, DISCIPLINE_VIEW)
                            .is_some_and(|d| SERVICE_PLANS.contains(&d.as_str())))
            })
        })
        .filter_map(|v| {
            let hidden = PlanView::from_values(&v.values)?.hidden;
            Some((json!(v.id.to_string()), hidden))
        })
        .collect();
    // The plans of the services this completion makes.
    views.extend(
        out.iter()
            .filter(|s| s.command == "archbuilder.view.create_callout")
            .flat_map(|s| s.bind.iter())
            .filter(|b| b.0.starts_with("drawings.") && b.0 != "drawings.site")
            .map(|b| (reference(b.0.clone()), Vec::new())),
    );
    for (view, hidden) in views {
        let objects: Vec<String> = parts
            .iter()
            .filter(|id| !hidden.contains(id))
            .map(ToString::to_string)
            .collect();
        if !objects.is_empty() {
            out.push(
                Step::new(
                    "archbuilder.view.hide_elements",
                    json!({"view": view, "objects": objects}),
                )
                .optional(),
            );
        }
    }
}

/// Keeps the site out of the floor plans, sections and elevations: the terrain, the pads, the
/// plot line, the paving and what stands outside the buildings are for the site plan.
fn hide_site(out: &mut Vec<Step>, snapshot: &Snapshot, houses: &[House], made: &[Value]) {
    let prints: Vec<Rect> = houses.iter().map(|h| h.print).collect();
    let mut site: Vec<ObjectId> = [types::TERRAIN, types::PAD, types::PROPERTY_LINE]
        .iter()
        .flat_map(|key| spatial::objects(snapshot, key))
        .map(|o| o.id)
        .collect();
    site.extend(
        spatial::objects(snapshot, types::FLOOR)
            .iter()
            .filter(|f| site::is_paving(snapshot, f))
            .map(|o| o.id),
    );
    site.extend(
        spatial::objects(snapshot, types::COMPONENT)
            .iter()
            .filter_map(|o| Component::of(o))
            .filter(|c| !prints.iter().any(|r| r.contains(c.origin)))
            .map(|c| c.id),
    );
    if site.is_empty() {
        return;
    }
    let mut views: Vec<(Value, Vec<ObjectId>)> = Vec::new();
    for h in houses {
        for v in h.storeys.iter().filter_map(|s| plan_of(snapshot, s.0)) {
            let Some(object) = spatial::get(snapshot, v) else {
                continue;
            };
            let hidden = PlanView::from_values(&object.values).map_or_else(Vec::new, |p| p.hidden);
            views.push((json!(v.to_string()), hidden));
        }
        for object in spatial::children(snapshot, types::MODEL_VIEW, h.id) {
            if let Some(m) = ModelView::from_values(&object.values)
                && m.is_drawing()
            {
                views.push((json!(object.id.to_string()), m.hidden));
            }
        }
    }
    views.extend(made.iter().map(|v| (v.clone(), Vec::new())));
    for (view, hidden) in views {
        let objects: Vec<String> = site
            .iter()
            .filter(|id| !hidden.contains(id))
            .map(ToString::to_string)
            .collect();
        if !objects.is_empty() {
            out.push(
                Step::new(
                    "archbuilder.view.hide_elements",
                    json!({"view": view, "objects": objects}),
                )
                .optional(),
            );
        }
    }
}

/// The chains of storey heights on sections and elevations that pass a storey by are made again
/// over all of them.
fn storey_chains(out: &mut Vec<Step>, snapshot: &Snapshot, house: &House) {
    let levels: Vec<(ObjectId, f64)> = spatial::storeys(snapshot, house.id)
        .iter()
        .filter_map(|s| Some((s.level.as_ref()?.id, s.elevation())))
        .collect();
    let views = [ViewKind::Section, ViewKind::Elevation]
        .into_iter()
        .flat_map(|k| model_views(snapshot, house.id, k));
    for view in views {
        for entry in annotation::of_view(snapshot, view) {
            let a = &entry.annotation;
            let measured: Option<Vec<ObjectId>> = a
                .anchors
                .iter()
                .map(|p| p.object.filter(|_| p.role == Role::Level))
                .collect();
            let Some(measured) = measured.filter(|m| a.kind == Kind::Dimension && m.len() > 1)
            else {
                continue;
            };
            let heights: Vec<f64> = levels
                .iter()
                .filter(|l| measured.contains(&l.0))
                .map(|l| l.1)
                .collect();
            let (Some(low), Some(high)) = (
                heights.iter().copied().reduce(f64::min),
                heights.iter().copied().reduce(f64::max),
            ) else {
                continue;
            };
            let between: Vec<ObjectId> = levels
                .iter()
                .filter(|l| l.1 >= low && l.1 <= high)
                .map(|l| l.0)
                .collect();
            let Some(at) = a.anchors.first().map(|p| p.at) else {
                continue;
            };
            if between.len() == measured.len() {
                continue;
            }
            let anchors: Vec<Value> = between
                .iter()
                .map(|id| json!({"role": "level", "object": id.to_string(), "at": at}))
                .collect();
            out.push(
                Step::new(
                    "archbuilder.annotation.dimension",
                    json!({
                        "view": view.to_string(),
                        "style": "linear",
                        "rotation": std::f64::consts::FRAC_PI_2,
                        "anchors": anchors,
                        "offset": a.offset,
                    }),
                )
                .optional(),
            );
            out.push(
                Step::new(
                    "archbuilder.annotation.delete",
                    json!({"annotations": [entry.id.to_string()]}),
                )
                .optional(),
            );
        }
    }
}

/// The levels written on a roof plan and its overall dimensions, after the roof has moved.
fn roof_follows(out: &mut Vec<Step>, snapshot: &Snapshot, house: &House) {
    let Some(&(storey, false)) = house.storeys.last() else {
        return;
    };
    let (Some(view), Some(object)) = (plan_of(snapshot, storey), spatial::get(snapshot, storey))
    else {
        return;
    };
    let level = spatial::storey_elevation(snapshot, &object);
    let parapet = f64::from(i32::try_from(PARAPET).unwrap_or(0)) / 1000.0;
    let labels = [
        ("Top of slab ", '.', 0.0),
        ("Döşeme üst kotu ", ',', 0.0),
        ("Roof level ", '.', 0.0),
        ("Çatı kotu ", ',', 0.0),
        ("Top of parapet ", '.', parapet),
        ("Parapet üst kotu ", ',', parapet),
    ];
    let print = house.print;
    for entry in annotation::of_view(snapshot, view) {
        let a = &entry.annotation;
        if let Some(text) = a.text.as_ref().filter(|_| a.kind == Kind::Text) {
            let now: Vec<String> = text
                .lines()
                .map(|line| {
                    labels.iter().find(|l| line.starts_with(l.0)).map_or_else(
                        || line.to_owned(),
                        |(label, mark, above)| {
                            let value = format!("{:+.3}", level + above);
                            format!("{label}{}", value.replace('.', &mark.to_string()))
                        },
                    )
                })
                .collect();
            let now = now.join("\n");
            if &now != text {
                out.push(
                    Step::new(
                        "archbuilder.annotation.set",
                        json!({"annotation": entry.id.to_string(), "text": now}),
                    )
                    .optional(),
                );
            }
        }
        // An overall dimension with one end left behind by a facade that moved.
        let [from, to] = a.anchors.as_slice() else {
            continue;
        };
        if a.kind != Kind::Dimension || [from, to].iter().any(|p| p.role != Role::Free) {
            continue;
        }
        let near = |v: f64, w: f64| (v - w).abs() < 0.01;
        for u in 0..2 {
            let across = [[print.y0, print.y1], [print.x0, print.x1]][u];
            let along = [[print.x0, print.x1], [print.y0, print.y1]][u];
            if !near(from.at[1 - u], to.at[1 - u])
                || !across.iter().any(|c| near(*c, from.at[1 - u]))
            {
                continue;
            }
            let ends = [from.at[u], to.at[u]];
            let kept = ends.map(|e| along.iter().any(|c| near(*c, e)));
            if kept[0] == kept[1] {
                continue;
            }
            let mut moved = [from.at, to.at];
            for (i, p) in moved.iter_mut().enumerate() {
                p[u] = along[i];
            }
            out.push(
                Step::new(
                    "archbuilder.annotation.dimension",
                    json!({
                        "view": view.to_string(),
                        "anchors": moved.map(|p| json!({"role": "free", "at": p})),
                        "offset": a.offset,
                    }),
                )
                .optional(),
            );
            out.push(
                Step::new(
                    "archbuilder.annotation.delete",
                    json!({"annotations": [entry.id.to_string()]}),
                )
                .optional(),
            );
        }
    }
}

/// The commands of this part.
///
/// # Errors
/// The errors of reading the document.
#[allow(clippy::unnecessary_wraps, reason = "every part has the same form")]
pub fn complete(scene: &Scene<'_>) -> Result<Completion> {
    let snapshot = scene.snapshot;
    let buildings = read::buildings(snapshot);
    let houses: Vec<House> = buildings
        .iter()
        .enumerate()
        .filter_map(|(i, b)| house(snapshot, i, b))
        .collect();
    if houses.is_empty() {
        return Ok(Completion::default());
    }
    let mut out = Vec::new();
    // Storeys without a view get one.
    if houses
        .iter()
        .flat_map(|h| &h.storeys)
        .any(|s| view::of_storey(snapshot, s.0).is_empty())
    {
        out.push(Step::new("archbuilder.view.ensure_defaults", json!({})).optional());
    }
    let mut taken: BTreeSet<String> = sheet::sheets(snapshot)
        .iter()
        .filter_map(|s| Sheet::from_values(&s.values))
        .map(|s| s.number)
        .collect();
    let many = buildings.len() > 1;
    let drawn = |h: &House| {
        h.storeys
            .first()
            .and_then(|s| plan_of(snapshot, s.0))
            .is_some_and(|v| placed(snapshot, v))
    };
    // Of each kind, the buildings that are drawn, else the first that is asked for.
    let wanted = |h: &&House| scene.buildings.is_empty() || scene.buildings.contains(&h.id);
    let mut kinds: Vec<&Vec<[i64; 4]>> = Vec::new();
    let mut completed = Vec::new();
    for h in houses.iter().filter(|h| drawn(h)) {
        kinds.push(&h.kind);
        if wanted(&h) {
            completed.push(h);
        }
    }
    for h in houses.iter().filter(wanted) {
        if !drawn(h) && !kinds.contains(&&h.kind) {
            kinds.push(&h.kind);
            completed.push(h);
        }
    }
    for h in &completed {
        building(&mut out, scene, h, (many, &mut taken));
        discipline_plans(&mut out, scene, h, (many, &mut taken));
        storey_chains(&mut out, snapshot, h);
        roof_follows(&mut out, snapshot, h);
        chains_clear(&mut out, snapshot, h);
    }
    schedules(&mut out, scene, &completed, many);
    site_plan(&mut out, scene, &houses, &mut taken);
    let made: Vec<Value> = out
        .iter()
        .filter(|s| {
            s.command == "archbuilder.view.create_section"
                || s.command == "archbuilder.view.create_elevations"
        })
        .flat_map(|s| s.bind.iter().map(|b| reference(b.0.clone())))
        .collect();
    hide_site(&mut out, snapshot, &houses, &made);
    hide_beside(&mut out, snapshot, &houses);
    docs::plain_dimensions(&mut out);
    let sheets = out
        .iter()
        .filter(|s| s.command == "archbuilder.sheet.create")
        .count();
    Ok(Completion {
        report: json!({
            "buildings_drawn": completed.len(),
            "dimensions_added": out.iter().filter(|s| s.command.ends_with("dimension")).count(),
            "sheets_added": sheets,
        }),
        steps: out,
        findings: Vec::new(),
    })
}
