//! What the viewport draws for rooms: a tag centered on the placement point (name, number, area in
//! m² with the language's decimal separator, or the state when there is no area), a light
//! translucent fill of the region (one polygon per room), and, for a
//! selected room, its outline at the base and the top with the corner edges: the wireframe volume.
//! Rooms have no mesh, so nothing of a room is drawn as a solid in 3D.
//!
//! Only the rooms of the active storey are drawn, and in a view from above only those whose point
//! is in the visible area. What does not fit is never dropped silently: a notice at the top left
//! of the view says how many tags are not shown.
//! A tag that would overlap another tag or a level label moves to the nearest place that does not,
//! inside its room when it fits there, with a short leader line to the point.
//!
//! The shell hands the selection to the work-plane probe only, and the camera to nobody but the
//! pointer events, so [`shared`] is fed from there ([`RoomView::set_selection`],
//! [`RoomView::set_view`]); the derived data is cached per snapshot, view and language.

use std::sync::{Mutex, OnceLock};

use arc_base::ObjectId;
use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::floor::Boundary;
use archbuilder_model::room::{Entry, State};
use archbuilder_model::room_labels::RoomLabel;

/// A message of the application, named by identifier.
struct Msg {
    message_id: &'static str,
}

const TAG_UNENCLOSED: Msg = Msg {
    message_id: "ab-room-tag-unenclosed",
};
const TAG_REDUNDANT: Msg = Msg {
    message_id: "ab-room-tag-redundant",
};
const TAGS_HIDDEN: Msg = Msg {
    message_id: "ab-room-tags-hidden",
};
/// The view cube's corner of the image, which tags keep clear of, in pixels.
const CUBE_PX: f64 = 112.0;
/// A tag's size is estimated from its text, in pixels.
const LINE_PX: f64 = 15.0;
/// How much smaller than its room a tag may be and still count as inside, in pixels.
const INSET_PX: f64 = 3.0;
/// The gap the viewport leaves between an anchor and its label, in pixels.
const GAP_PX: f64 = 8.0;

/// A rectangle in view pixels: `[left, top, right, bottom]`.
pub type PixelRect = [f64; 4];

/// The visible area of a view from above: where the camera looks, which way the screen's axes run
/// in the plane, the scale and the size of the image in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewRect {
    /// The model point at the center of the image.
    pub center: [f64; 2],
    /// The model direction of the screen's right, a unit vector.
    pub right: [f64; 2],
    /// The model direction of the screen's up, a unit vector.
    pub up: [f64; 2],
    /// Pixels per meter.
    pub ppu: f64,
    /// The image's width and height in pixels.
    pub size: [f64; 2],
}

impl ViewRect {
    /// The pixel of a model point.
    #[must_use]
    pub fn to_pixel(&self, m: [f64; 2]) -> [f64; 2] {
        let d = [m[0] - self.center[0], m[1] - self.center[1]];
        [
            self.size[0] / 2.0 + (d[0] * self.right[0] + d[1] * self.right[1]) * self.ppu,
            self.size[1] / 2.0 - (d[0] * self.up[0] + d[1] * self.up[1]) * self.ppu,
        ]
    }

    /// The model point of a pixel.
    #[must_use]
    pub fn to_model(&self, p: [f64; 2]) -> [f64; 2] {
        let (x, y) = (
            (p[0] - self.size[0] / 2.0) / self.ppu,
            (self.size[1] / 2.0 - p[1]) / self.ppu,
        );
        [
            self.center[0] + x * self.right[0] + y * self.up[0],
            self.center[1] + x * self.right[1] + y * self.up[1],
        ]
    }

    /// Whether the model point is inside the image, or within `margin` pixels of it.
    #[must_use]
    pub fn contains(&self, m: [f64; 2], margin: f64) -> bool {
        let p = self.to_pixel(m);
        p[0] >= -margin
            && p[1] >= -margin
            && p[0] <= self.size[0] + margin
            && p[1] <= self.size[1] + margin
    }

    /// A key that changes when the view changes by a pixel or so, for the cache.
    fn key(&self) -> [i64; 6] {
        #[allow(clippy::cast_possible_truncation, reason = "a quantized cache key")]
        let q = |v: f64, k: f64| (v * k).round() as i64;
        [
            q(self.center[0], 20.0),
            q(self.center[1], 20.0),
            q(self.ppu, 20.0),
            q(self.size[0], 1.0),
            q(self.size[1], 1.0),
            q(self.right[0].atan2(self.right[1]), 100.0),
        ]
    }

    /// The view assumed when none is known: axes of the plan, 20 px per meter.
    fn assumed() -> Self {
        Self {
            center: [0.0, 0.0],
            right: [1.0, 0.0],
            up: [0.0, 1.0],
            ppu: 20.0,
            size: [800.0, 600.0],
        }
    }
}

/// The width of one character of the viewport's label font (12 pt), estimated by class.
fn char_px(c: char) -> f64 {
    match c {
        'i' | 'l' | 'j' | 't' | 'f' | 'r' | 'I' | '.' | ',' | ':' | '\'' | '|' => 4.5,
        ' ' => 4.0,
        'm' | 'w' | 'M' | 'W' => 11.5,
        '²' | '³' => 6.0,
        '0'..='9' => 8.0,
        c if c.is_uppercase() => 8.5,
        _ => 7.0,
    }
}

/// The estimated size in pixels of a label with `text`: the text, as the viewport lays it out
/// (its plate adds a pixel or two around).
#[must_use]
pub fn label_size(text: &str) -> [f64; 2] {
    let lines = text.lines().count().max(1);
    let widest = text
        .lines()
        .map(|l| l.chars().map(char_px).sum::<f64>())
        .fold(0.0_f64, f64::max);
    [widest, lines as f64 * LINE_PX]
}

/// The model anchor that puts a label of `size` pixels with its center at pixel `center`
/// (the viewport draws a label up and to the right of its anchor).
pub fn anchor_for_center(view: &ViewRect, center: [f64; 2], size: [f64; 2]) -> [f64; 2] {
    view.to_model([
        center[0] - GAP_PX - size[0] / 2.0,
        center[1] + GAP_PX + size[1] / 2.0,
    ])
}

fn overlaps(a: PixelRect, b: PixelRect) -> bool {
    a[0] < b[2] + 1.0 && b[0] < a[2] + 1.0 && a[1] < b[3] + 1.0 && b[1] < a[3] + 1.0
}

fn rect_at(center: [f64; 2], size: [f64; 2]) -> PixelRect {
    [
        center[0] - size[0] / 2.0,
        center[1] - size[1] / 2.0,
        center[0] + size[0] / 2.0,
        center[1] + size[1] / 2.0,
    ]
}

/// Where the notice sits: the top left of the image.
fn notice_rect(text: &str) -> PixelRect {
    let size = label_size(text);
    [6.0, 24.0, 6.0 + size[0], 24.0 + size[1]]
}

/// The words a room's label says for its state, in `language`: what stands where the area would.
pub fn state_words(language: &str) -> impl Fn(State) -> String {
    let localizer = crate::localizer(&[language.to_owned()]).ok();
    move |state| {
        let id = match state {
            State::Enclosed => return String::new(),
            State::Unenclosed => TAG_UNENCLOSED.message_id,
            State::Redundant => TAG_REDUNDANT.message_id,
        };
        localizer
            .as_ref()
            .map_or_else(|| id.to_owned(), |l| l.format(id, &[]).text)
    }
}

/// The text of a room's tag: the label of the plan drawing, so the window and the sheet agree.
fn tag(
    entry: &Entry,
    area: Option<f64>,
    unit: &archbuilder_model::units::UnitSettings,
    language: &str,
) -> String {
    RoomLabel::of(entry, area, 100.0).text(
        unit,
        archbuilder_model::units::decimal_separator(language),
        &state_words(language),
    )
}

/// The fill of an enclosed room: a faint blue that tints a dark and a light drawing alike. It
/// lies over the drawing, so it is thin enough for the lines below it to keep their contrast.
const ENCLOSED_FILL: OverlayColor = OverlayColor::Rgba([70, 120, 170, 28]);
/// The fill of a redundant room, whose region another room holds: amber.
const REDUNDANT_FILL: OverlayColor = OverlayColor::Rgba([230, 165, 55, 105]);

/// The translucent fill of a room's region at height `z`: one muted tone for an enclosed room, the
/// warning tone for a redundant one (its region is another room's too). An unenclosed room has no
/// region and no fill.
fn fill(entry: &Entry) -> Option<ProductOverlay> {
    let polygon = &entry.footprint.polygon;
    if polygon.len() < 3 {
        return None;
    }
    let rings = entry
        .footprint
        .loops()
        .iter()
        .map(|l| {
            l.iter()
                .map(|p| Point3::new(p[0], p[1], entry.base))
                .collect()
        })
        .collect();
    let color = match entry.state() {
        State::Enclosed => ENCLOSED_FILL,
        State::Unenclosed | State::Redundant => REDUNDANT_FILL,
    };
    Some(ProductOverlay::Fill { rings }.colored(color))
}

/// A room's tag to lay out, in view pixels.
pub struct TagIn {
    /// Where the tag is centered: the room's point.
    pub center: [f64; 2],
    /// The tag's size.
    pub size: [f64; 2],
    /// The room's region; empty for a room without one.
    pub polygon: Vec<[f64; 2]>,
    /// The holes of the region (courtyards); a tag never covers one.
    pub holes: Vec<Vec<[f64; 2]>>,
    /// The room's area, which decides who keeps the place when two tags would overlap.
    pub area: f64,
    /// A well-inside place of the room (display only), tried when the point does not fit.
    pub alt: Option<[f64; 2]>,
}

/// Where each of `tags` is shown, `None` for a tag that is not. A tag is centered on its point,
/// else on the room's well-inside place when the point does not suit; it is shown when it lies
/// inside the image and inside its room's region (a few pixels of slack), overlaps none of the
/// `blocked` rectangles (the notice, the view cube, the level labels) and no tag of a larger room
/// (the room with the larger area keeps the place; ties by order).
#[must_use]
pub fn layout_tags(
    tags: &[TagIn],
    image: [f64; 2],
    blocked: &[PixelRect],
) -> Vec<Option<[f64; 2]>> {
    let mut order: Vec<usize> = (0..tags.len()).collect();
    order.sort_by(|a, b| tags[*b].area.total_cmp(&tags[*a].area));
    let mut shown: Vec<Option<[f64; 2]>> = vec![None; tags.len()];
    let mut taken: Vec<PixelRect> = blocked.to_vec();
    for k in order {
        let t = &tags[k];
        let mut loops = vec![t.polygon.clone()];
        loops.extend(t.holes.iter().cloned());
        let boundary = Boundary {
            loops,
            ..Boundary::default()
        };
        let mid = |a: f64, b: f64| (a + b) / 2.0;
        let suits = |c: [f64; 2], taken: &[PixelRect]| {
            let r = rect_at(c, t.size);
            let on_image = r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= image[0] && r[3] <= image[1];
            // The room is tested with the tag drawn a little smaller than it is.
            let q = [
                r[0] + INSET_PX,
                r[1] + INSET_PX,
                r[2] - INSET_PX,
                r[3] - INSET_PX,
            ];
            let in_room = t.polygon.len() < 3
                || [
                    [q[0], q[1]],
                    [q[2], q[1]],
                    [q[2], q[3]],
                    [q[0], q[3]],
                    [mid(q[0], q[2]), q[1]],
                    [mid(q[0], q[2]), q[3]],
                    [q[0], mid(q[1], q[3])],
                    [q[2], mid(q[1], q[3])],
                ]
                .iter()
                .all(|p| boundary.contains(*p));
            on_image && in_room && !taken.iter().any(|b| overlaps(r, *b))
        };
        let at = [Some(t.center), t.alt]
            .into_iter()
            .flatten()
            .find(|c| suits(*c, &taken));
        if let Some(c) = at {
            taken.push(rect_at(c, t.size));
            shown[k] = Some(c);
        }
    }
    shown
}

struct Cache {
    snapshot: Snapshot,
    language: String,
    active: Option<ObjectId>,
    view: Option<[i64; 6]>,
    hidden: Vec<ObjectId>,
    rooms: Vec<Entry>,
    drawn: Vec<ProductOverlay>,
}

/// The room overlays of one application.
#[derive(Default)]
pub struct RoomView {
    cache: Mutex<Option<Cache>>,
    selection: Mutex<Vec<ObjectId>>,
    active: Mutex<Option<ObjectId>>,
    view: Mutex<Option<ViewRect>>,
    /// The rooms a temporary hide or isolation does not show, sorted.
    hidden: Mutex<Vec<ObjectId>>,
}

/// The room overlays the shell's probes feed and read.
#[must_use]
pub fn shared() -> &'static RoomView {
    static SHARED: OnceLock<RoomView> = OnceLock::new();
    SHARED.get_or_init(RoomView::default)
}

fn set<T: PartialEq>(slot: &Mutex<T>, value: T) {
    if let Ok(mut s) = slot.lock()
        && *s != value
    {
        *s = value;
    }
}

impl RoomView {
    /// Remembers the tab's selection for the highlight of selected rooms.
    pub fn set_selection(&self, selection: &[ObjectId]) {
        set(&self.selection, selection.to_vec());
    }

    /// Remembers the storey the viewport works on: the only one whose rooms are drawn.
    pub fn set_active(&self, storey: Option<ObjectId>) {
        set(&self.active, storey);
    }

    /// Remembers the rooms the tab does not show (a temporary hide or isolation).
    pub fn set_hidden(&self, mut rooms: Vec<ObjectId>) {
        rooms.sort_unstable();
        set(&self.hidden, rooms);
    }

    /// Remembers the visible area of a view from above, `None` for any other view.
    pub fn set_view(&self, view: Option<ViewRect>) {
        set(&self.view, view);
    }

    /// The storey the viewport works on, last remembered.
    #[must_use]
    pub fn active(&self) -> Option<ObjectId> {
        self.active.lock().ok().and_then(|a| *a)
    }

    /// Whether a temporary hide or isolation does not show `id` (a room or a stair).
    #[must_use]
    pub fn is_hidden(&self, id: ObjectId) -> bool {
        self.hidden
            .lock()
            .is_ok_and(|h| h.binary_search(&id).is_ok())
    }

    /// The visible area last remembered.
    #[must_use]
    pub fn view(&self) -> Option<ViewRect> {
        self.view.lock().ok().and_then(|v| *v)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass: filter, lay out, budget, notice"
    )]
    /// The cache for `rooms` (derived already, with their areas in `areas`).
    fn build(
        snapshot: &Snapshot,
        language: &str,
        (active, view): (Option<ObjectId>, Option<ViewRect>),
        hide_rooms: &[ObjectId],
        (mut rooms, areas): Derived,
    ) -> Cache {
        rooms.retain(|e| hide_rooms.binary_search(&e.id).is_err());
        let net_area = |e: &Entry| areas.get(&e.id).copied().flatten();
        let localizer = crate::localizer(&[language.to_owned()]).ok();
        let say = |id: &str, count: usize| {
            localizer.as_ref().map_or_else(
                || id.to_owned(),
                |l| {
                    l.format(
                        id,
                        &[(
                            "count",
                            arc_base::error::Value::Int(i64::try_from(count).unwrap_or(i64::MAX)),
                        )],
                    )
                    .text
                },
            )
        };
        let frame = view.unwrap_or_else(ViewRect::assumed);
        let unit = archbuilder_model::spatial::unit_settings(snapshot);
        // Only the rooms whose point is in view count; the others are not drawn or counted.
        let seen: Vec<&Entry> = rooms
            .iter()
            .filter(|e| view.is_none_or(|v| v.contains(e.room.point, 0.0)))
            .collect();
        let texts: Vec<String> = seen
            .iter()
            .map(|e| tag(e, net_area(e), &unit, language))
            .collect();
        let shown: Vec<Option<[f64; 2]>> = match view {
            None => vec![Some([0.0, 0.0]); seen.len()],
            Some(v) => {
                let tags: Vec<TagIn> = seen
                    .iter()
                    .zip(&texts)
                    .map(|(e, t)| TagIn {
                        center: v.to_pixel(e.room.point),
                        size: label_size(t),
                        polygon: e.footprint.polygon.iter().map(|p| v.to_pixel(*p)).collect(),
                        holes: e
                            .footprint
                            .holes
                            .iter()
                            .map(|h| h.iter().map(|p| v.to_pixel(*p)).collect())
                            .collect(),
                        area: net_area(e).unwrap_or(0.0),
                        alt: archbuilder_model::room::pole_of(&e.footprint.loops())
                            .map(|p| v.to_pixel(p)),
                    })
                    .collect();
                let mut blocked = crate::labels::level_rects(snapshot, language, view);
                blocked.push([v.size[0] - CUBE_PX, 0.0, v.size[0], CUBE_PX]);
                let first = layout_tags(&tags, v.size, &blocked);
                if first.iter().all(Option::is_some) {
                    first
                } else {
                    // The notice takes its place too; lay out again around it.
                    blocked.push(notice_rect(&say(TAGS_HIDDEN.message_id, seen.len())));
                    layout_tags(&tags, v.size, &blocked)
                }
            }
        };
        let hidden = shown.iter().filter(|s| s.is_none()).count();
        let mut drawn: Vec<ProductOverlay> = Vec::new();
        for ((entry, text), at) in seen.iter().zip(texts).zip(&shown) {
            drawn.extend(fill(entry));
            let Some(center) = at else {
                continue;
            };
            let at = if view.is_some() {
                anchor_for_center(&frame, *center, label_size(&text))
            } else {
                entry.room.point
            };
            drawn.push(ProductOverlay::Label {
                at: Point3::new(at[0], at[1], entry.base),
                text,
            });
        }
        // Whatever was left out is said, at the top left of the view.
        let notice = (hidden > 0).then(|| say(TAGS_HIDDEN.message_id, hidden));
        if let Some(text) = notice {
            let r = notice_rect(&text);
            let size = label_size(&text);
            let at = if view.is_some() {
                anchor_for_center(&frame, [r[0] + size[0] / 2.0, r[1] + size[1] / 2.0], size)
            } else {
                rooms.first().map_or([0.0, 0.0], |e| e.room.point)
            };
            drawn.push(ProductOverlay::Label {
                at: Point3::new(at[0], at[1], rooms.first().map_or(0.0, |e| e.base)),
                text,
            });
        }
        Cache {
            snapshot: snapshot.clone(),
            language: language.to_owned(),
            active,
            view: view.map(|v| v.key()),
            hidden: hide_rooms.to_vec(),
            rooms,
            drawn,
        }
    }

    /// The overlays of the rooms of `snapshot`.
    #[must_use]
    pub fn overlays(&self, snapshot: &Snapshot, language: &str) -> Vec<ProductOverlay> {
        self.overlays_with(snapshot, language, Marks::All)
    }

    /// [`Self::overlays`], of which `marks` says what is drawn.
    #[must_use]
    pub fn overlays_with(
        &self,
        snapshot: &Snapshot,
        language: &str,
        marks: Marks,
    ) -> Vec<ProductOverlay> {
        let active = self.active.lock().ok().and_then(|a| *a);
        let view = self.view();
        let hidden = self.hidden.lock().map(|h| h.clone()).unwrap_or_default();
        let Ok(mut guard) = self.cache.lock() else {
            return Vec::new();
        };
        let fresh = guard.as_ref().is_some_and(|c| {
            c.snapshot.ptr_eq(snapshot)
                && c.language == language
                && c.active == active
                && c.view == view.map(|v| v.key())
                && c.hidden == hidden
        });
        // The rooms and their areas are derived on the extraction workers after an edit: until
        // they are, the tags of before stay, and the next frame looks again.
        if !fresh && let Some(derived) = ready(snapshot, active) {
            *guard = Some(Self::build(
                snapshot,
                language,
                (active, view),
                &hidden,
                derived,
            ));
        }
        let Some(cache) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = match marks {
            Marks::Selected => Vec::new(),
            Marks::All | Marks::Fills => cache.drawn.clone(),
        };
        if marks == Marks::Fills {
            out.retain(|o| !matches!(o, ProductOverlay::Label { .. }));
        }
        let selected = self.selection.lock().map(|s| s.clone()).unwrap_or_default();
        for entry in cache.rooms.iter().filter(|e| selected.contains(&e.id)) {
            out.extend(volume(snapshot, entry));
        }
        out
    }
}

/// What is drawn of the rooms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marks {
    /// Fills and tags, and the volume of the selected rooms.
    All,
    /// No tags: a plan view labels its rooms in the drawing
    /// ([`crate::annotation_view::room_labels`]).
    Fills,
    /// The volume of the selected rooms alone.
    Selected,
}

/// The rooms of a storey with the net area of each.
type Derived = (Vec<Entry>, std::collections::HashMap<ObjectId, Option<f64>>);

/// The rooms of `active` and their net areas, when every one is derived already for `snapshot`.
fn ready(snapshot: &Snapshot, active: Option<ObjectId>) -> Option<Derived> {
    let Some(storey) = active else {
        return Some((Vec::new(), std::collections::HashMap::new()));
    };
    let rooms = archbuilder_model::room::of_storey_ready(snapshot, storey)?;
    let areas = rooms
        .iter()
        .map(|e| Some((e.id, archbuilder_model::room::net_area_ready(snapshot, e)?)))
        .collect::<Option<_>>()?;
    Some((rooms, areas))
}

/// The wireframe of a selected room: base loop, top loop and the corner edges. The top follows
/// the room's solid: under a sloped ceiling or a roof it is the outline of each piece of the top.
fn volume(snapshot: &Snapshot, entry: &Entry) -> Vec<ProductOverlay> {
    let polygon = &entry.footprint.polygon;
    if polygon.is_empty() {
        return Vec::new();
    }
    if let Some(shape) = archbuilder_model::room::shape_ready(snapshot, entry).flatten()
        && shape.flat_top().is_none()
    {
        let mut out: Vec<ProductOverlay> = Vec::new();
        // The top follows the surfaces above: its outline is drawn at the height each corner
        // has (the triangulation of the pieces is not shown).
        let top_at = |p: &[f64; 2]| {
            shape
                .pieces
                .iter()
                .filter(|pc| {
                    pc.points
                        .iter()
                        .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 1.0e-6)
                })
                .map(|pc| pc.plane.z(*p))
                .fold(entry.base, f64::max)
        };
        out.push(ProductOverlay::Path {
            points: polygon
                .iter()
                .chain(polygon.first())
                .map(|p| Point3::new(p[0], p[1], top_at(p)))
                .collect(),
            dashed: false,
        });
        for l in std::iter::once(polygon).chain(&entry.footprint.holes) {
            out.push(ProductOverlay::Path {
                points: l
                    .iter()
                    .chain(l.first())
                    .map(|p| Point3::new(p[0], p[1], entry.base))
                    .collect(),
                dashed: false,
            });
        }
        for p in polygon.iter().take(64) {
            let top = shape
                .pieces
                .iter()
                .filter(|pc| {
                    pc.points
                        .iter()
                        .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 1.0e-6)
                })
                .map(|pc| pc.plane.z(*p))
                .fold(entry.base, f64::max);
            out.push(ProductOverlay::Path {
                points: vec![
                    Point3::new(p[0], p[1], entry.base),
                    Point3::new(p[0], p[1], top),
                ],
                dashed: true,
            });
        }
        return out;
    }
    let top = archbuilder_model::room::shape_ready(snapshot, entry)
        .flatten()
        .and_then(|s| s.flat_top())
        .unwrap_or(entry.top);
    let ring = |l: &Vec<[f64; 2]>, z: f64| ProductOverlay::Path {
        points: l
            .iter()
            .chain(l.first())
            .map(|p| Point3::new(p[0], p[1], z))
            .collect(),
        dashed: false,
    };
    let mut out = Vec::new();
    for l in std::iter::once(polygon).chain(&entry.footprint.holes) {
        out.extend([ring(l, entry.base), ring(l, top)]);
    }
    out.extend(polygon.iter().take(64).map(|p| ProductOverlay::Path {
        points: vec![
            Point3::new(p[0], p[1], entry.base),
            Point3::new(p[0], p[1], top),
        ],
        dashed: true,
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag_at(center: [f64; 2], room: [f64; 4], area: f64) -> TagIn {
        TagIn {
            center,
            size: [50.0, 45.0],
            holes: Vec::new(),
            polygon: vec![
                [room[0], room[1]],
                [room[2], room[1]],
                [room[2], room[3]],
                [room[0], room[3]],
            ],
            area,
            alt: None,
        }
    }

    fn flags(tags: &[TagIn], image: [f64; 2], blocked: &[PixelRect]) -> Vec<bool> {
        layout_tags(tags, image, blocked)
            .iter()
            .map(Option::is_some)
            .collect()
    }

    const IMAGE: [f64; 2] = [800.0, 600.0];

    #[test]
    fn a_tag_that_fits_its_room_is_shown_and_one_that_does_not_is_counted() {
        let big = tag_at([150.0, 150.0], [100.0, 100.0, 200.0, 200.0], 9.0);
        let small = tag_at([400.0, 150.0], [390.0, 140.0, 420.0, 160.0], 1.0);
        assert_eq!(flags(&[big, small], IMAGE, &[]), [true, false]);
    }

    #[test]
    fn two_tags_that_would_overlap_keep_the_larger_room() {
        // Both rooms are large enough, but the points are close.
        let a = tag_at([300.0, 300.0], [200.0, 200.0, 400.0, 400.0], 4.0);
        let b = tag_at([320.0, 310.0], [250.0, 250.0, 450.0, 450.0], 6.0);
        assert_eq!(flags(&[a, b], IMAGE, &[]), [false, true]);
    }

    #[test]
    fn the_notice_the_cube_and_the_level_labels_are_respected() {
        let a = tag_at([150.0, 150.0], [100.0, 100.0, 200.0, 200.0], 9.0);
        let b = tag_at([450.0, 150.0], [400.0, 100.0, 500.0, 200.0], 9.0);
        let c = tag_at([750.0, 60.0], [700.0, 10.0, 799.0, 110.0], 9.0);
        let blocked = [
            [120.0, 120.0, 180.0, 140.0],
            [800.0 - CUBE_PX, 0.0, 800.0, CUBE_PX],
        ];
        assert_eq!(flags(&[a, b, c], IMAGE, &blocked), [false, true, false]);
    }

    #[test]
    fn a_tag_leaving_the_image_is_not_shown_and_a_centered_one_is_not_moved() {
        let edge = tag_at([10.0, 150.0], [0.0, 100.0, 100.0, 200.0], 9.0);
        let free = tag_at([300.0, 300.0], [200.0, 200.0, 400.0, 400.0], 9.0);
        assert_eq!(flags(&[edge, free], IMAGE, &[]), [false, true]);
    }

    #[test]
    fn a_room_region_is_one_translucent_fill_and_an_unenclosed_room_has_none() {
        let mut entry = Entry {
            id: arc_base::id::Identifier::from_u128(1),
            room: archbuilder_model::room::Room {
                name: "Living".into(),
                number: Some("101".into()),
                point: [1.0, 1.0],
                department: None,
                finishes: [None, None, None, None],
                upper_level: None,
                upper_offset: 0.0,
                base_offset: 0.0,
                label: None,
            },
            footprint: archbuilder_model::room::Footprint {
                state: State::Enclosed,
                polygon: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]],
                holes: vec![vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]]],
                gross: 11.0,
            },
            base: 3.0,
            top: 5.8,
        };
        let Some(ProductOverlay::Styled { color, item }) = fill(&entry) else {
            panic!("a styled fill");
        };
        assert_eq!(color, ENCLOSED_FILL);
        let ProductOverlay::Fill { rings } = *item else {
            panic!("a fill");
        };
        assert_eq!(rings.len(), 2, "the outline and the courtyard hole");
        assert!(rings[0].iter().all(|p| p.z == 3.0));
        entry.footprint.state = State::Redundant;
        assert!(matches!(
            fill(&entry),
            Some(ProductOverlay::Styled {
                color: REDUNDANT_FILL,
                ..
            })
        ));
        entry.footprint = archbuilder_model::room::Footprint {
            state: State::Unenclosed,
            polygon: Vec::new(),
            holes: Vec::new(),
            gross: 0.0,
        };
        assert!(fill(&entry).is_none());
    }

    #[test]
    fn a_tag_a_little_larger_than_its_room_still_fits_and_the_inside_place_is_tried() {
        // The room is 2 px narrower than the tag: within the slack.
        let snug = tag_at([100.0, 100.0], [75.0, 70.0, 123.0, 130.0], 1.0);
        assert_eq!(flags(&[snug], IMAGE, &[]), [true]);
        // An L-shaped room whose point is in the notch of the corner: the centered tag does not
        // fit, the well-inside place does and the tag is centered there.
        let mut l = tag_at([95.0, 95.0], [0.0, 0.0, 10.0, 10.0], 5.0);
        l.polygon = vec![
            [0.0, 0.0],
            [300.0, 0.0],
            [300.0, 80.0],
            [100.0, 80.0],
            [100.0, 300.0],
            [0.0, 300.0],
        ];
        l.center = [90.0, 75.0];
        l.alt = Some([150.0, 40.0]);
        let placed = layout_tags(&[l], IMAGE, &[]);
        assert_eq!(placed, [Some([150.0, 40.0])]);
    }
}
