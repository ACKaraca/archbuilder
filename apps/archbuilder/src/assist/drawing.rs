//! The plan of a storey as a proposal would leave it: cut walls solid, partitions lighter, doors
//! and windows as gaps with their marks, the rooms by name and area. What the proposal changes
//! stands out by its color and by its line, so it can be told apart without the color too.

use std::collections::{BTreeMap, BTreeSet};

use arc_app::shell::PanelContext;
use arc_base::{ObjectId, Result};
use arc_doc::{Object, Snapshot};
use arc_ui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2};
use arc_ui::theme::{Colors, tokens};
use archbuilder_assist::agent::Outcome;
use archbuilder_assist::agent::query::storey_of;
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::room;
use archbuilder_model::units::UnitSettings;
use archbuilder_model::wall::Wall;
use archbuilder_model::{cleanup, spatial, types};

use super::{Message, say};
use crate::properties::kit;
use crate::sheet_panel::ear_clip;

type P = [f64; 2];

/// Walls thinner than this, in meters, are drawn as partitions.
const PARTITION: f64 = 0.15;

/// What a proposal does to an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Change {
    None,
    Changed,
    Added,
    Removed,
}

const LEGEND: [(Change, Message); 3] = [
    (
        Change::Added,
        Message {
            message_id: "ab-assist-legend-added",
        },
    ),
    (
        Change::Changed,
        Message {
            message_id: "ab-assist-legend-changed",
        },
    ),
    (
        Change::Removed,
        Message {
            message_id: "ab-assist-legend-removed",
        },
    ),
];

/// A closed area of the plan, in meters.
struct Area {
    points: Vec<P>,
    triangles: Vec<[usize; 3]>,
    change: Change,
    /// Drawn lighter.
    thin: bool,
}

impl Area {
    fn new(mut points: Vec<P>, change: Change, thin: bool) -> Option<Self> {
        let near = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-6;
        points.dedup_by(|a, b| near(*a, *b));
        if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied())
            && points.len() > 1
            && near(first, last)
        {
            points.pop();
        }
        (points.len() >= 3).then(|| Self {
            triangles: ear_clip(&points),
            points,
            change,
            thin,
        })
    }
}

/// The lines of one storey.
pub struct Floor {
    pub name: String,
    /// How many of its objects the proposal touches.
    pub touched: usize,
    walls: Vec<Area>,
    /// The openings across their walls.
    gaps: Vec<Area>,
    /// The leaves, swings, frames and panes in them.
    marks: Vec<(Vec<P>, Change)>,
    /// Walls and openings that the proposal deletes.
    removed: Vec<Area>,
    /// The center lines and thicknesses of the walls, between which the names stand.
    lines: Vec<(P, P, f64)>,
    /// The place, the name and the area of each room.
    rooms: Vec<(P, String, Option<f64>)>,
    units: UnitSettings,
}

/// The outlines of the wall `object`, joined to its neighbors.
fn outlines(snapshot: &Snapshot, object: &Object, wall: &Wall) -> Vec<Vec<P>> {
    let joined = cleanup::wall_outline(snapshot, object);
    if joined.is_empty() {
        vec![wall.plain_outline()]
    } else {
        joined
    }
}

/// The opening of an insert across its wall and the marks in it.
fn opening(snapshot: &Snapshot, object: &Object) -> Option<(Vec<P>, Vec<Vec<P>>)> {
    let item = Insert::of(snapshot, object)?;
    let host = spatial::get(snapshot, object.header.owner?)?;
    let wall = Wall::of(snapshot, &host)?;
    let mut lines = insert::symbol(&wall, 0.0, &item)
        .ok()?
        .into_iter()
        .map(|l| l.into_iter().map(|p| [p[0], p[1]]).collect::<Vec<P>>());
    Some((lines.next()?, lines.collect()))
}

/// The storeys with walls that the proposal of `done` touches, the lowest first; none without a
/// proposal. It derives the joins and the rooms: for a worker, not for the interface.
#[allow(clippy::too_many_lines, reason = "one pass over each kind of object")]
pub fn floors(base: &Snapshot, done: &Result<Outcome>) -> Vec<Floor> {
    let Ok(outcome) = done else {
        return Vec::new();
    };
    let (Some(snapshot), Some(proposal)) = (&outcome.preview, &outcome.proposal) else {
        return Vec::new();
    };
    let items = || proposal.items.iter();
    let created: BTreeSet<ObjectId> = items().flat_map(|i| &i.created).map(|t| t.id).collect();
    let changed: BTreeSet<ObjectId> = items().flat_map(|i| &i.changed).map(|t| t.id).collect();
    // A whole building is new throughout: marking all of it would mark nothing.
    let marked = outcome.design.is_none();
    let change = |id: ObjectId| match (created.contains(&id), changed.contains(&id)) {
        _ if !marked => Change::None,
        (true, _) => Change::Added,
        (_, true) => Change::Changed,
        _ => Change::None,
    };
    let named = |object: &Object| {
        types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned()
    };
    let units = spatial::unit_settings(snapshot);
    let several = spatial::buildings(snapshot).len() > 1;
    let mut found: BTreeMap<ObjectId, (Floor, bool)> = BTreeMap::new();
    let mut place = |id: ObjectId, put: &mut dyn FnMut(&mut Floor)| {
        let Some(storey) = storey_of(snapshot, id) else {
            return;
        };
        let (floor, any) = found.entry(storey.id).or_insert_with(|| {
            let mut name = named(&storey);
            if several && let Some(building) = storey.header.owner {
                let building = spatial::get(snapshot, building);
                let building = building.as_deref().map_or_else(String::new, named);
                // The storeys of an added building carry its name already.
                if !name.starts_with(&building) {
                    name = format!("{building} · {name}");
                }
            }
            let floor = Floor {
                name,
                touched: 0,
                walls: Vec::new(),
                gaps: Vec::new(),
                marks: Vec::new(),
                removed: Vec::new(),
                lines: Vec::new(),
                rooms: Vec::new(),
                units,
            };
            (floor, false)
        });
        put(floor);
        let touched = created.contains(&id) || changed.contains(&id);
        *any |= touched;
        floor.touched += usize::from(touched);
    };
    for object in spatial::objects(snapshot, types::WALL) {
        if let Some(wall) = Wall::of(snapshot, &object) {
            place(object.id, &mut |floor| {
                let thin = wall.thickness < PARTITION;
                floor.lines.push((wall.start, wall.end, wall.thickness));
                let areas = outlines(snapshot, &object, &wall).into_iter();
                floor
                    .walls
                    .extend(areas.filter_map(|l| Area::new(l, change(object.id), thin)));
            });
        }
    }
    for kind in [
        types::DOOR,
        types::WINDOW,
        types::WALL_OPENING,
        types::FAMILY_INSERT,
    ] {
        for object in spatial::objects(snapshot, kind) {
            if let Some((gap, marks)) = opening(snapshot, &object) {
                place(object.id, &mut |floor| {
                    let change = change(object.id);
                    floor.gaps.extend(Area::new(gap.clone(), change, false));
                    floor
                        .marks
                        .extend(marks.iter().map(|l| (l.clone(), change)));
                });
            }
        }
    }
    for object in spatial::objects(snapshot, types::ROOM) {
        // Counts the room; its name and area follow for the storeys that are shown.
        place(object.id, &mut |_| {});
    }
    // What is deleted is only in the document without the changes.
    for item in proposal.items.iter().flat_map(|i| &i.deleted) {
        let Some(object) = spatial::get(base, item.id) else {
            continue;
        };
        let lines = match Wall::of(base, &object) {
            Some(wall) => outlines(base, &object, &wall),
            None => opening(base, &object).map(|o| o.0).into_iter().collect(),
        };
        if !lines.is_empty()
            && let Some(storey) = storey_of(base, item.id)
            && let Some((floor, any)) = found.get_mut(&storey.id)
        {
            let gone = lines.into_iter();
            floor
                .removed
                .extend(gone.filter_map(|l| Area::new(l, Change::Removed, false)));
            floor.touched += 1;
            *any = true;
        }
    }
    let mut out: Vec<(String, f64, Floor)> = found
        .into_iter()
        .filter(|(_, (floor, any))| *any && !(floor.walls.is_empty() && floor.removed.is_empty()))
        .map(|(id, (mut floor, _))| {
            let rooms = room::of_storey(snapshot, id).into_iter();
            floor.rooms = rooms
                .map(|r| (r.room.point, r.room.name.clone(), r.area()))
                .collect();
            let height = spatial::get(snapshot, id)
                .and_then(|s| spatial::level_of(snapshot, &s))
                .and_then(|l| types::meters(&l.values, types::level::ELEVATION))
                .unwrap_or(0.0);
            let building = spatial::get(snapshot, id)
                .and_then(|s| spatial::get(snapshot, s.header.owner?))
                .map_or_else(String::new, |b| named(&b));
            (building, height, floor)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out.into_iter().map(|(.., floor)| floor).collect()
}

/// A length on the screen.
#[expect(clippy::cast_possible_truncation, reason = "screen coordinates")]
fn pixels(length: f64) -> f32 {
    length as f32
}

fn color_of(change: Change, colors: &Colors) -> Color32 {
    match change {
        Change::None => colors.text,
        Change::Changed => colors.warning,
        Change::Added => colors.accent,
        Change::Removed => colors.error,
    }
}

/// Fills `points` as an existing thing is drawn, or as `change` asks: something added is solid
/// inside a second line, something changed is a light area in a line, something removed is a
/// dashed line around nothing.
fn paint(
    painter: &egui::Painter,
    points: Vec<Pos2>,
    triangles: &[[usize; 3]],
    (change, thin): (Change, bool),
    ground: Color32,
    ui: &Ui,
) {
    let t = tokens(ui);
    let m = &t.metrics;
    let color = color_of(change, &t.colors);
    let filled = |color: Color32| {
        let mut mesh = egui::epaint::Mesh::default();
        for p in &points {
            mesh.colored_vertex(*p, color);
        }
        for [a, b, c] in triangles {
            #[expect(clippy::cast_possible_truncation, reason = "a wall has few corners")]
            mesh.add_triangle(*a as u32, *b as u32, *c as u32);
        }
        painter.add(Shape::mesh(mesh));
    };
    let line = Stroke::new(m.stroke, color);
    match change {
        Change::None if thin => filled(t.colors.text_muted),
        Change::None => filled(color),
        Change::Added => {
            let gap = m.stroke * 1.5;
            let halo = Stroke::new((gap + m.stroke) * 2.0, color);
            painter.add(Shape::closed_line(points.clone(), halo));
            painter.add(Shape::closed_line(
                points.clone(),
                Stroke::new(gap * 2.0, ground),
            ));
            filled(color);
        }
        Change::Changed => {
            filled(ground);
            filled(color.gamma_multiply(0.35));
            painter.add(Shape::closed_line(points, line));
        }
        Change::Removed => {
            filled(ground);
            let mut path = points;
            path.extend(path.first().copied());
            let dash = m.spacing;
            painter.extend(Shape::dashed_line(&path, line, dash, dash * 0.75));
        }
    }
}

impl Floor {
    /// The lowest and highest corner of the space around `point` up to the next walls; `None`
    /// where a side is open.
    fn free_around(&self, point: P) -> Option<[P; 2]> {
        let [x, y] = point;
        let (mut low, mut high) = ([f64::MIN; 2], [f64::MAX; 2]);
        let mut meet = |axis: usize, at: f64, half: f64| {
            if at < point[axis] {
                low[axis] = low[axis].max(at + half);
            } else {
                high[axis] = high[axis].min(at - half);
            }
        };
        for (start, end, thickness) in &self.lines {
            let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
            if (start[1] - y) * (end[1] - y) <= 0.0 && dy.abs() > 1e-6 {
                meet(0, start[0] + dx * (y - start[1]) / dy, thickness / 2.0);
            }
            if (start[0] - x) * (end[0] - x) <= 0.0 && dx.abs() > 1e-6 {
                meet(1, start[1] + dy * (x - start[0]) / dx, thickness / 2.0);
            }
        }
        let closed = (0..2).all(|i| low[i] > f64::MIN && high[i] < f64::MAX && low[i] < high[i]);
        closed.then_some([low, high])
    }

    /// The corners of the box around everything drawn.
    fn extent(&self) -> [P; 2] {
        let areas = self.walls.iter().chain(&self.removed);
        areas
            .flat_map(|a| &a.points)
            .fold([[f64::MAX; 2], [f64::MIN; 2]], |[low, high], p| {
                [
                    [low[0].min(p[0]), low[1].min(p[1])],
                    [high[0].max(p[0]), high[1].max(p[1])],
                ]
            })
    }

    /// Draws the storey in the width of `ui`, not higher than `tall`, with the key of what the
    /// proposal changes under it.
    pub fn show(&self, ui: &mut Ui, cx: &PanelContext<'_>, tall: f32) {
        let t = tokens(ui);
        let (c, m) = (&t.colors, &t.metrics);
        let has = |change: Change| match change {
            Change::Removed => !self.removed.is_empty(),
            _ => {
                let areas = self.walls.iter().chain(&self.gaps);
                areas.map(|a| a.change).any(|a| a == change)
            }
        };
        let key: Vec<_> = LEGEND.iter().filter(|(change, _)| has(*change)).collect();
        let tall = if key.is_empty() {
            tall
        } else {
            tall - m.row_height - ui.spacing().item_spacing.y
        };
        let [low, high] = self.extent();
        let (width, depth) = (
            (high[0] - low[0]).max(0.1) + 1.0,
            (high[1] - low[1]).max(0.1) + 1.0,
        );
        let room = ui.available_width().max(m.row_height * 3.0);
        let scale = (f64::from(room) / width).min(f64::from(tall) / depth);
        let size = vec2(room, pixels(depth * scale));
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(area);
        let ground = c.viewport;
        painter.rect_filled(area, m.radius_control, ground);
        // In the middle of the width.
        let left = area.left() + (area.width() - pixels(width * scale)) / 2.0;
        let at = |p: P| {
            Pos2::new(
                left + pixels((p[0] - low[0] + 0.5) * scale),
                area.bottom() - pixels((p[1] - low[1] + 0.5) * scale),
            )
        };
        let placed = |points: &[P]| points.iter().map(|p| at(*p)).collect::<Vec<_>>();
        // What changes is drawn over what stays.
        for pass in [Change::None, Change::Changed, Change::Added] {
            for wall in self.walls.iter().filter(|w| w.change == pass) {
                let points = placed(&wall.points);
                let how = (wall.change, wall.thin);
                paint(&painter, points, &wall.triangles, how, ground, ui);
            }
        }
        for gap in &self.gaps {
            painter.add(Shape::convex_polygon(
                placed(&gap.points),
                ground,
                Stroke::NONE,
            ));
        }
        for (line, change) in &self.marks {
            let wide = if *change == Change::None {
                m.stroke
            } else {
                m.stroke * 2.0
            };
            let stroke = Stroke::new(wide, color_of(*change, c));
            painter.add(Shape::line(placed(line), stroke));
        }
        for gone in &self.removed {
            let how = (Change::Removed, false);
            let points = placed(&gone.points);
            paint(&painter, points, &gone.triangles, how, ground, ui);
        }
        self.names(&painter, cx, ui, &at, scale);
        if key.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            for (change, message) in key {
                let size = vec2(m.row_height, m.row_height);
                let (place, _) = ui.allocate_exact_size(size, Sense::hover());
                let bar = Rect::from_center_size(place.center(), vec2(m.icon, m.icon * 0.4));
                let corners = [
                    bar.left_top(),
                    bar.right_top(),
                    bar.right_bottom(),
                    bar.left_bottom(),
                ];
                let triangles = [[0, 1, 2], [0, 2, 3]];
                let painter = ui.painter().clone();
                let surface = ui.visuals().window_fill;
                let how = (*change, false);
                paint(&painter, corners.to_vec(), &triangles, how, surface, ui);
                kit::muted(ui, say(cx.localize, message, &[]));
                ui.add_space(m.spacing);
            }
        });
    }

    /// The names of the rooms with their areas. A name stands inside its room, in smaller letters
    /// where the room is small; first the area, then the name is left out where it does not fit.
    fn names(
        &self,
        painter: &egui::Painter,
        cx: &PanelContext<'_>,
        ui: &Ui,
        at: &dyn Fn(P) -> Pos2,
        scale: f64,
    ) {
        let t = tokens(ui);
        let m = &t.metrics;
        let color = t.colors.text_muted;
        let separator = archbuilder_model::units::decimal_separator(cx.language);
        let usual = pixels(scale * 0.35).clamp(m.text_small, m.text_heading);
        for (point, name, area) in &self.rooms {
            let Some([low, high]) = self.free_around(*point) else {
                continue;
            };
            let space = Rect::from_two_pos(at(low), at(high)).shrink(m.spacing * 0.5);
            // The unit stays on the line of its number.
            let area = area.map(|a| self.units.area_text(a, separator).replace(' ', "\u{a0}"));
            let whole = area.as_ref().map(|a| format!("{name}\n{a}"));
            let texts = whole.iter().chain([name]);
            let sizes = [usual, m.text_small, m.text_small * 0.8];
            let text = sizes
                .into_iter()
                .flat_map(|size| texts.clone().map(move |text| (size, text)))
                .find_map(|(size, text)| {
                    let mut job = egui::text::LayoutJob::simple(
                        text.clone(),
                        FontId::proportional(size),
                        color,
                        space.width(),
                    );
                    job.halign = egui::Align::Center;
                    let text = painter.layout_job(job);
                    // A number is not broken over two lines: then the name stands alone.
                    let number = area.as_ref().filter(|a| text.text().ends_with(a.as_str()));
                    let number = number.is_none_or(|a| {
                        let font = FontId::proportional(size);
                        let line = painter.layout_no_wrap(a.clone(), font, color);
                        line.size().x <= space.width()
                    });
                    (number && text.size().x <= space.width() && text.size().y <= space.height())
                        .then_some(text)
                });
            if let Some(text) = text {
                let top = Align2::CENTER_CENTER
                    .align_size_within_rect(text.size(), space)
                    .center_top();
                // The marks of the doors stop at the letters.
                let behind = Align2::CENTER_TOP.anchor_size(top, text.size());
                painter.rect_filled(behind, m.radius_small, t.colors.viewport);
                painter.galley(top, text, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_drops_repeated_corners_and_needs_three() {
        let square = vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            [0.0, 0.0],
        ];
        let area = Area::new(square, Change::None, false).unwrap();
        assert_eq!((area.points.len(), area.triangles.len()), (4, 2));
        assert!(Area::new(vec![[0.0, 0.0], [1.0, 0.0]], Change::None, false).is_none());
    }
}
