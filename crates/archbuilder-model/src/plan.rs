//! The drawing of a plan view: the model's objects of one storey as the [`ViewSource`] of
//! `arc-view`, and the cached result.
//!
//! Walls give one part per layer (from the cleaned layer solids of [`crate::cleanup`]) whose join
//! key is the layer's material, so layers of one material join across walls and a seam shows only
//! where materials differ; floors give one part per layer of their type; roofs, ceilings and
//! stairs one body each; doors and windows their frame and leaf; every object adds its symbols
//! (swing arcs, glass lines, the walking line and arrow of a stair, outlines and crosses of
//! shafts and openings, the outline of a room). The result is built in two passes that are cached
//! separately: the geometry (walls to shafts) and the notes (rooms), so renaming a room builds
//! only the notes again.
//!
//! The text of a room tag or a stair label is not a symbol (a symbol is a curve); the application
//! draws it.
//!
//! Beside the storey's own elements a view draws the walls and roofs of the storeys below that
//! rise past its level (a double-height wall, a roof over two storeys). An element that the cut
//! crosses draws none of its own parts above the cut: the parts of a wall above a door head are
//! not repeated as overhead lines. A temporary display state of the application ([`Filter`])
//! hides elements through object overrides; it is part of the cache key, never of the document.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use arc_base::math::Point2;
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::{ColorValue, Object, Snapshot};
use arc_geom::{Aabb2, BooleanOp, Curve2, Polyline2, PolylineVertex, Region, prism};
use arc_view::{
    ClassStyles, CutFill, DetailLevel, Geometry, GraphicOverride, LineStyle, Part, PlanRange,
    SourceObject, Symbol, ViewDef, ViewResult, ViewSource, VisibilityClass, build_view,
};

use crate::cleanup::{Deps, Store, cached};
use crate::element_type::{Function, Layers, TypeKind, type_of};
use crate::insert::{Insert, Kind, Role};
use crate::material::Library;
use crate::phase::{Display, Phasing};
use crate::types::{
    AREA, CEILING, COMPONENT, DOOR, ELEVATOR, FAMILY_INSERT, FLOOR, FOREIGN_ELEMENT, LEVEL, LINK,
    MODEL_VIEW, PAD, PLAN_VIEW, PROPERTY_LINE, RAILING, RAMP, ROOF, ROOF_EXTRUSION, ROOM,
    SEPARATION, SHAFT, SITE_REGION, STAIR, STOREY, TERRAIN, VERTICAL_OPENING, WALL, WALL_OPENING,
    WINDOW,
};
use crate::view::{Category, Detail, PlanView};
use crate::wall::Wall;
use crate::{cleanup, occluded, plan_range, spatial};

/// The first part key of the pieces of a skin, past those of the layers of a wall.
const SKIN_KEY: u32 = 0x4000_0000;
/// The sub-key of a symbol that stands for the area of its object: a click inside it picks the
/// object. The loops of an area are `AREA_KEY + k`.
pub const AREA_KEY: u32 = 0xFFFF_0000;
/// The most lines one site element draws in plan.
const MAX_SITE_LINES: usize = 20_000;
/// The sub-key of the first tread line of a stair arriving from below.
pub const TREAD_KEY: u32 = 1100;
/// The first part key of the railings of a stair.
const RAIL_KEY: u32 = 100_000;
/// The first sub-key of the painted regions of a wall's faces in a section or elevation.
pub const FACE_KEY: u32 = 2000;
const CHORD: f64 = 0.01;
/// The drawing category of the markers of sections and elevations, which no view hides.
pub const MARKER_CATEGORY: &str = "view_marker";
const MAX_OBJECTS: usize = 200_000;

/// A temporary display state laid over a view's own settings (the application's hide and
/// isolate): the elements it hides and, when set, the only elements it shows. It is not part of
/// the document and is applied as object overrides of the drawing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    /// The elements not drawn.
    pub hidden: BTreeSet<ObjectId>,
    /// When set, the only elements drawn.
    pub only: Option<BTreeSet<ObjectId>>,
    /// Reveal hidden elements: the temporarily hidden ones named here and those the view's own
    /// list hides are drawn, colored.
    pub reveal: Option<BTreeSet<ObjectId>>,
    /// The colors some elements have for now (sRGB), before those of the view's graphics.
    pub colors: BTreeMap<ObjectId, [u8; 4]>,
}

impl Filter {
    /// Whether the filter hides nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hidden.is_empty()
            && self.only.is_none()
            && self.reveal.is_none()
            && self.colors.is_empty()
    }

    /// Whether the filter shows `id`.
    #[must_use]
    pub fn shows(&self, id: ObjectId) -> bool {
        !self.hidden.contains(&id) && self.only.as_ref().is_none_or(|o| o.contains(&id))
    }

    /// Puts the colors into `overrides`, which holds nothing of the view yet.
    fn color(&self, overrides: &mut arc_view::Overrides) {
        for (id, rgba) in &self.colors {
            overrides.by_object.entry(*id).or_default().color = Some(ColorValue {
                rgba: Color::from_srgb8(*rgba),
                source: None,
            });
        }
    }

    /// The key a drawing with this filter is cached under: 0 for no filter.
    fn key(&self) -> u64 {
        if self.is_empty() {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        h.finish() | 1
    }
}

/// What a view is drawn from: the two passes of a storey's drawing.
#[derive(Debug, Clone)]
pub struct Built {
    /// The document revision the drawing was resolved against.
    pub source_revision: u64,
    /// The storey.
    pub storey: ObjectId,
    /// The elevation of the storey's level.
    pub level: f64,
    /// The range: bottom, cut and top (absolute elevations).
    pub range: (f64, f64, Option<f64>),
    /// The scale denominator.
    pub scale: f64,
    /// The light fill of the floors below the cut, drawn under everything else.
    pub floors: Arc<ViewResult>,
    /// The drawing files laid under the plan.
    pub sheets: Arc<ViewResult>,
    /// The walls, floors, roofs, ceilings, stairs, doors, windows, shafts and openings.
    pub geometry: Arc<ViewResult>,
    /// The rooms.
    pub notes: Arc<ViewResult>,
}

impl Built {
    /// The passes in draw order: the floor fills, the underlays, the geometry over them, the notes over that.
    #[must_use]
    pub fn results(&self) -> [&ViewResult; 4] {
        [&self.floors, &self.sheets, &self.geometry, &self.notes]
    }

    /// The passes without the underlays, which a band drawn over the plan does not take.
    #[must_use]
    pub fn model_results(&self) -> [&ViewResult; 3] {
        [&self.floors, &self.geometry, &self.notes]
    }

    /// The diagnostics of both passes: a failed build's reason, and the elements a pass left out
    /// (a section that does not close, a part too small to draw).
    #[must_use]
    pub fn diagnostics(&self) -> Vec<&arc_view::Diagnostic> {
        self.results()
            .iter()
            .flat_map(|r| r.diagnostics.iter())
            .collect()
    }

    /// The links and primitives of `source` in both passes, as `(pass, index)`.
    #[must_use]
    pub fn primitives_of(&self, source: ObjectId) -> Vec<(usize, usize)> {
        self.results()
            .iter()
            .enumerate()
            .flat_map(|(pass, r)| {
                r.primitives_of(source)
                    .into_iter()
                    .map(move |index| (pass, index))
            })
            .collect()
    }
}

// ----- styles -----------------------------------------------------------------------------------

fn gray(v: f32) -> Color {
    Color::new(v, v, v, 1.0)
}

/// The sheet weight in millimeters of a line of `base` millimeters at 1:100, for the scale
/// denominator `scale`: finer scales draw heavier lines, coarser ones lighter.
#[must_use]
pub fn weight(base: f64, scale: f64) -> f64 {
    base * (100.0 / scale.max(1.0)).powf(0.3).clamp(0.6, 1.6)
}

fn styles(scale: f64, tone: f32) -> ClassStyles {
    let line = |v: f32, w: f64| LineStyle::solid(gray(v)).with_lineweight(Some(weight(w, scale)));
    ClassStyles::default()
        .with(VisibilityClass::Cut, Some(line(0.95 * tone, 0.5)))
        .with(VisibilityClass::Beyond, Some(line(0.55 * tone, 0.18)))
        .with(VisibilityClass::Overhead, Some(line(0.6 * tone, 0.18)))
        .with(VisibilityClass::Visible, Some(line(0.8 * tone, 0.25)))
}

/// The tint of a floor below the cut: a dark gray at low opacity, which prints on paper as a light
/// gray (a fill's lightness is only softened there) and shows on screen as a faint lift.
const FLOOR_TINT: Color = Color::new(0.3, 0.3, 0.3, 0.22);
/// The tint of a shadow; overlapping shadows read darker.
const SHADOW_TINT: Color = Color::new(0.2, 0.22, 0.3, 0.3);
/// How far around the walls of the storey shadows are drawn, in meters.
const SHADOW_MARGIN: f64 = 8.0;

fn fill_of(function: Function, core: bool) -> CutFill {
    let v = if core {
        0.36
    } else {
        match function {
            Function::Finish => 0.64,
            Function::Thermal => 0.5,
            _ => 0.56,
        }
    };
    CutFill::solid(Color::new(v, v * 0.96, v * 0.9, 1.0))
}

fn join_key(material: &str) -> u64 {
    // FNV-1a: only equality matters.
    material
        .trim()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// The drawn stretches of each segment of `points` with a dash, a gap, a dash and so on of the
/// lengths `pattern`; at most twice [`MAX_SITE_LINES`].
fn stretches(points: &[[f64; 2]], pattern: &[f64]) -> Vec<[[f64; 2]; 2]> {
    let mut out = Vec::new();
    for w in points.windows(2) {
        let &[a, b] = w else {
            continue;
        };
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let at = |t: f64| {
            let f = (t / length).min(1.0);
            [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
        };
        let mut t = 0.0;
        for (k, step) in pattern.iter().cycle().enumerate() {
            if t >= length || out.len() >= 2 * MAX_SITE_LINES {
                break;
            }
            if k % 2 == 0 {
                out.push([at(t), at(t + step)]);
            }
            t += step;
        }
    }
    out
}

pub(crate) fn curve(points: &[[f64; 2]], closed: bool) -> Option<Curve2> {
    let mut vertices: Vec<PolylineVertex> = Vec::with_capacity(points.len());
    for p in points {
        if vertices
            .last()
            .is_some_and(|v| (v.point.x - p[0]).hypot(v.point.y - p[1]) < 1.0e-9)
        {
            continue;
        }
        vertices.push(PolylineVertex::new(
            arc_base::math::Point2::new(p[0], p[1]),
            0.0,
        ));
    }
    if closed
        && vertices.len() > 1
        && let (Some(a), Some(b)) = (vertices.first(), vertices.last())
        && (a.point.x - b.point.x).hypot(a.point.y - b.point.y) < 1.0e-9
    {
        vertices.pop();
    }
    Polyline2::new(vertices, closed).ok().map(Curve2::Polyline)
}

pub mod legend;
pub mod pictorial;
pub(crate) mod presentation;
mod services;
pub mod surface;
pub mod symbols;

pub use services::{dash_pieces, service_labels, size_text, system_line};

// ----- the source -------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Floors,
    Sheets,
    Geometry,
    Notes,
}

/// The view setting that makes a plan view a site plan.
pub const SITE_VIEW: &str = "site";

/// The view setting that makes a plan view the structural (`structure`), mechanical
/// (`mechanical`) or electrical (`electrical`) plan of its storey.
pub const DISCIPLINE_VIEW: &str = "discipline";

/// The view setting that names the group of the project browser a view stands in: one of
/// [`BROWSER_GROUPS`] or a name the user typed.
pub const GROUP_SETTING: &str = "browser.group";
/// The groups every project has.
pub const BROWSER_GROUPS: [&str; 6] = [
    "architecture",
    "structure",
    "mechanical",
    "electrical",
    "plumbing",
    "coordination",
];

/// The browser group of `view`: what it sets, else the discipline it draws, else architecture.
#[must_use]
pub fn browser_group(snapshot: &Snapshot, view: ObjectId) -> String {
    let of = |key| crate::view_settings::of_view(snapshot, view, key);
    of(GROUP_SETTING).unwrap_or_else(|| match of(DISCIPLINE_VIEW) {
        Some(d) if BROWSER_GROUPS.contains(&d.as_str()) => d,
        _ => BROWSER_GROUPS[0].to_owned(),
    })
}

/// Whether a callout is a drawing of its own, not marked on the plan it was made from.
pub(crate) fn unmarked(snapshot: &Snapshot, view: ObjectId) -> bool {
    discipline(snapshot, view).is_some_and(|d| d != "architecture")
}

/// `site` for a site plan, else the discipline of the view, if it has one.
#[must_use]
pub fn discipline(snapshot: &Snapshot, view: ObjectId) -> Option<String> {
    if crate::view_settings::of_view(snapshot, view, SITE_VIEW).is_some() {
        return Some("site".to_owned());
    }
    crate::view_settings::of_view(snapshot, view, DISCIPLINE_VIEW)
}

/// What a plan of `discipline` (`site`, `architecture`, `structure`, `mechanical` or
/// `electrical`) leaves out. It is a rule, so what is added later is left out or drawn too.
#[must_use]
pub fn outside_discipline(snapshot: &Snapshot, discipline: &str) -> BTreeSet<ObjectId> {
    use crate::family::def::Category as Family;
    use crate::family::loaded;
    use crate::run::{Domain, Run};
    // By the record of the loaded family: its category and the identifier of the family.
    let families: BTreeMap<ObjectId, (Family, ObjectId)> = loaded::families(snapshot)
        .iter()
        .filter_map(|f| Some((f.record, (f.definition().ok()?.header.category, f.family))))
        .collect();
    let types: BTreeMap<ObjectId, ObjectId> = loaded::family_types(snapshot)
        .iter()
        .map(|t| (t.id, t.family))
        .collect();
    let mut out: BTreeSet<ObjectId> = loaded::components(snapshot)
        .iter()
        .filter(|c| {
            let Some(&(category, family)) = types.get(&c.family_type).and_then(|r| families.get(r))
            else {
                return false;
            };
            let electrical = matches!(
                category,
                Family::LightingFixture
                    | Family::ElectricalEquipment
                    | Family::ElectricalFixture
                    | Family::LightingDevice
                    | Family::DataDevice
                    | Family::FireAlarmDevice
                    | Family::CableFitting
                    | Family::CommunicationDevice
                    | Family::SecurityDevice
                    | Family::AudioVisualDevice
            );
            let mechanical = matches!(
                category,
                Family::MechanicalEquipment
                    | Family::AirTerminal
                    | Family::DuctAccessory
                    | Family::PipeAccessory
                    | Family::Sprinkler
                    | Family::DuctFitting
                    | Family::PipeFitting
                    | Family::PlumbingEquipment
                    | Family::ControlDevice
            );
            match discipline {
                "site" => !crate::family::library::is_outdoor(family),
                "architecture" => electrical || mechanical,
                "mechanical" => !(mechanical || category == Family::PlumbingFixture),
                "electrical" => !electrical,
                _ => true,
            }
        })
        .map(|c| c.id)
        .collect();
    if discipline == "site" {
        return out;
    }
    for object in spatial::objects(snapshot, crate::types::RUN) {
        let kept = Run::from_values(&object.values).is_some_and(|run| {
            let mechanical = matches!(run.domain, Domain::Duct | Domain::Pipe);
            discipline
                == if mechanical {
                    "mechanical"
                } else {
                    "electrical"
                }
        });
        if !kept {
            out.insert(object.id);
        }
    }
    let mut keys = vec![TERRAIN, PAD, PROPERTY_LINE, SITE_REGION];
    if discipline != "electrical" {
        keys.push(crate::types::CIRCUIT);
    }
    if discipline != "structure" {
        keys.push(crate::types::FOUNDATION);
    }
    for key in keys {
        out.extend(spatial::objects(snapshot, key).iter().map(|o| o.id));
    }
    out
}

/// The rule of the view's discipline; services plans draw the architecture pale. The services
/// bring their own lines.
fn apply_discipline(def: &mut ViewDef, snapshot: &Snapshot, view: ObjectId) {
    let Some(discipline) = discipline(snapshot, view) else {
        return;
    };
    if discipline == "mechanical" || discipline == "electrical" {
        for category in [
            Category::Wall,
            Category::Floor,
            Category::Roof,
            Category::Ceiling,
            Category::Door,
            Category::Window,
            Category::Stair,
            Category::Opening,
            Category::Railing,
            Category::Ramp,
            Category::Column,
            Category::Framing,
            Category::Foundation,
            Category::Rebar,
        ] {
            def.overrides
                .by_category
                .entry(category.key().to_owned())
                .or_insert_with(faint);
        }
    }
    for id in outside_discipline(snapshot, &discipline) {
        def.overrides.by_object.insert(id, hide());
    }
}

struct PlanSource<'a> {
    snapshot: &'a Snapshot,
    storey: ObjectId,
    level: f64,
    level_id: Option<ObjectId>,
    /// The lowest elevation drawn (the view depth).
    bottom: f64,
    cut: f64,
    /// The top of the overhead range.
    top: Option<f64>,
    /// The bottom and the view depth of a range set plane by plane; `None` draws as before.
    rules: Option<(f64, f64)>,
    scale: f64,
    tone: f32,
    pass: Pass,
    /// The rooms of the storey, derived once for the whole pass.
    rooms: std::cell::OnceCell<Vec<crate::room::Entry>>,
    /// The materials of the document, read once for the whole pass.
    materials: std::cell::OnceCell<Arc<Library>>,
    /// The area scheme an area plan shows instead of rooms.
    scheme: Option<ObjectId>,
    /// The areas of that scheme on the storey, derived once.
    areas: std::cell::OnceCell<Vec<crate::area::Entry>>,
    /// The move of a shadow per meter of height, in a view with shadows while the sun is up.
    sun: Option<[f64; 2]>,
    /// The colour of each room, in a view with a colour scheme.
    colors: BTreeMap<ObjectId, Color>,
    /// The elements the view's phase draws differently.
    phased: BTreeMap<ObjectId, Display>,
    /// The plan view drawn, whose callouts are marked; `None` where no callout is.
    view: Option<ObjectId>,
    /// The symbols of the services and the walls they stand on, read once.
    signs: std::cell::OnceCell<symbols::Signs>,
}

impl PlanSource<'_> {
    /// The cut fill of a layer of `material`: the material's pattern, or the gray of its
    /// function when there is no such material or it has no pattern.
    fn layer_fill(&self, material: &str, function: Function, core: bool) -> CutFill {
        self.materials
            .get_or_init(|| Arc::new(Library::of(self.snapshot)))
            .get(material)
            .and_then(|m| m.cut_fill(self.scale))
            .unwrap_or_else(|| fill_of(function, core))
    }

    /// What the view draws: the model of its storey and the marks of its callouts; nothing in a
    /// drafting view.
    fn drawn_ids(&self) -> Vec<ObjectId> {
        let Some(view) = self.view else {
            return self.ids();
        };
        if crate::crop::is_drafting(self.snapshot, view) {
            return Vec::new();
        }
        let mut out = self.ids();
        if !matches!(self.pass, Pass::Notes | Pass::Sheets) {
            // Site and discipline plans are made as callouts and are not marked on the plan.
            let callouts = crate::crop::children(self.snapshot, view, false);
            out.extend(
                callouts
                    .iter()
                    .filter(|v| !unmarked(self.snapshot, v.id))
                    .map(|v| v.id),
            );
        }
        out
    }

    /// What a site plan draws, from above: the site, the roofs, the walls under no roof, and what
    /// stands on the lowest storey of each building.
    fn site_ids(&self) -> Vec<ObjectId> {
        let s = self.snapshot;
        if self.pass == Pass::Notes {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.pass == Pass::Floors {
            out.extend(spatial::objects(s, SITE_REGION).iter().map(|o| o.id));
        }
        if self.pass == Pass::Floors && self.sun.is_some() {
            // One drawing holds every shadow: the first caster stands for it.
            out.extend(crate::sun::casters(s).first());
        }
        for building in spatial::buildings(s) {
            let storeys = spatial::storeys(s, building.id);
            let of = |key| {
                storeys
                    .iter()
                    .flat_map(move |l| spatial::children(s, key, l.storey.id))
                    .map(|o| o.id)
            };
            if let Some(ground) = storeys.first() {
                let id = ground.storey.id;
                if self.pass == Pass::Floors {
                    out.extend(spatial::children(s, FLOOR, id).iter().map(|o| o.id));
                    continue;
                }
                out.extend(spatial::children(s, COMPONENT, id).iter().map(|o| o.id));
            }
            if self.pass != Pass::Floors {
                let roofs: Vec<_> = of(ROOF).collect();
                let covers: Vec<_> = roofs
                    .iter()
                    .filter_map(|r| {
                        crate::roof::Roof::from_values(&spatial::get(s, *r)?.values)?
                            .footprint_in(s)
                    })
                    .map(|points| crate::floor::Boundary {
                        loops: vec![points],
                        ..Default::default()
                    })
                    .collect();
                out.extend(of(WALL).filter(|id| {
                    let wall = spatial::get(s, *id).and_then(|o| crate::wall::Wall::of(s, &o));
                    wall.is_some_and(|w| {
                        let (m, l) = (w.point_at(w.length() / 2.0), w.length().max(1e-9));
                        let n = [(w.start[1] - w.end[1]) / l, (w.end[0] - w.start[0]) / l];
                        // A roof ends at the inner face of a wall that is higher than it.
                        let side = w.thickness / 2.0 + 0.05;
                        let covered = [-side, 0.0, side].iter().any(|t| {
                            let p = [m[0] + n[0] * t, m[1] + n[1] * t];
                            covers.iter().any(|c| c.contains(p))
                        });
                        // The walls of a pool lie in the ground.
                        w.base_offset + w.height > 0.0 && !covered
                    })
                }));
                out.extend(roofs);
            }
        }
        if self.pass != Pass::Floors {
            for key in [TERRAIN, PAD, PROPERTY_LINE, SITE_REGION] {
                out.extend(spatial::objects(s, key).iter().map(|o| o.id));
            }
        }
        out
    }

    #[allow(clippy::too_many_lines, reason = "one line per kind of record")]
    fn ids(&self) -> Vec<ObjectId> {
        let s = self.snapshot;
        if self.pass == Pass::Sheets {
            return crate::underlay::of_storey(s, self.storey)
                .iter()
                .map(|o| o.id)
                .collect();
        }
        if self
            .view
            .is_some_and(|v| crate::view_settings::of_view(s, v, SITE_VIEW).is_some())
        {
            return self.site_ids();
        }
        let mut out: Vec<ObjectId> = Vec::new();
        if self.pass == Pass::Notes {
            if self.scheme.is_some() {
                out.extend(self.areas().iter().map(|a| a.id));
                return out;
            }
            out.extend(spatial::children(s, ROOM, self.storey).iter().map(|o| o.id));
            return out;
        }
        if self.pass == Pass::Floors {
            // The ground lies under the floors.
            if crate::topo::draws_site(s, self.storey) {
                out.extend(spatial::objects(s, SITE_REGION).iter().map(|o| o.id));
            }
            out.extend(
                spatial::children(s, FLOOR, self.storey)
                    .iter()
                    .map(|o| o.id),
            );
            if self.sun.is_some() {
                // One drawing holds every shadow: the first caster stands for it.
                out.extend(crate::sun::casters(s).first());
            }
            out.extend(self.colors.keys().copied());
            return out;
        }
        let own = |key| spatial::children(s, key, self.storey);
        let walls = own(WALL);
        out.extend(walls.iter().map(|w| w.id));
        for w in &walls {
            for key in [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT] {
                out.extend(spatial::children(s, key, w.id).iter().map(|o| o.id));
            }
        }
        let hosts: Vec<_> = [FLOOR, ROOF, CEILING].into_iter().flat_map(own).collect();
        out.extend(hosts.iter().map(|o| o.id));
        for h in &hosts {
            out.extend(
                spatial::children(s, VERTICAL_OPENING, h.id)
                    .iter()
                    .map(|o| o.id),
            );
        }
        out.extend(own(COMPONENT).iter().map(|o| o.id));
        out.extend(own(SEPARATION).iter().map(|o| o.id));
        // A mass shows on every storey it holds a floor on.
        out.extend(
            spatial::objects(s, crate::types::MASS)
                .iter()
                .filter(|o| {
                    o.header.owner == Some(self.storey)
                        || crate::mass::floors(s, o).iter().any(|f| f.0 == self.storey)
                })
                .map(|o| o.id),
        );
        out.extend(own(FOREIGN_ELEMENT).iter().map(|o| o.id));
        out.extend(spatial::objects(s, LINK).iter().map(|o| o.id));
        // The site is drawn under the lowest storey of each building.
        if crate::topo::draws_site(s, self.storey) {
            for key in [TERRAIN, PAD, PROPERTY_LINE, SITE_REGION] {
                out.extend(spatial::objects(s, key).iter().map(|o| o.id));
            }
        }
        out.extend(own(STAIR).iter().map(|o| o.id));
        out.extend(own(RAMP).iter().map(|o| o.id));
        out.extend(own(RAILING).iter().map(|o| o.id));
        out.extend(own(ROOF_EXTRUSION).iter().map(|o| o.id));
        for key in crate::structural::KINDS {
            out.extend(own(key).iter().map(|o| o.id));
        }
        // What reaches up from other storeys is of this building, not of one beside it.
        let building = |storey: ObjectId| spatial::get(s, storey).and_then(|o| o.header.owner);
        let ours = |o: &Object| o.header.owner.and_then(building) == building(self.storey);
        // Columns of the storeys below that reach past this level.
        out.extend(
            spatial::objects(s, crate::types::COLUMN)
                .iter()
                .filter(|o| o.header.owner != Some(self.storey) && ours(o))
                .filter(|o| {
                    crate::structural::body(s, o)
                        .is_some_and(|b| crate::opening::passes_level(b.z, self.level))
                })
                .map(|o| o.id),
        );
        if let Some(level) = self.level_id {
            out.extend(
                spatial::objects(s, STAIR)
                    .iter()
                    .filter(|o| o.header.owner != Some(self.storey) && ours(o))
                    .filter(|o| {
                        crate::stair::Placed::of(s, o).is_some_and(|p| p.top_level == Some(level))
                    })
                    .map(|o| o.id),
            );
        }
        out.extend(self.rising_from_below());
        // The markers of the building's sections and elevations, not on a discipline plan.
        if !self.view.is_some_and(|v| unmarked(s, v))
            && let Some(building) = spatial::get(s, self.storey).and_then(|o| o.header.owner)
        {
            out.extend(
                crate::model_view::markers(s, building, self.view)
                    .iter()
                    .filter(|v| {
                        crate::model_view::ModelView::from_values(&v.values)
                            .is_some_and(|m| m.is_drawing())
                    })
                    .map(|o| o.id),
            );
        }
        // Shafts of every storey whose span reaches this level.
        out.extend(
            spatial::objects(s, SHAFT)
                .iter()
                .filter(|o| {
                    o.header.owner == Some(self.storey)
                        || ours(o)
                            && crate::opening::shaft_span(s, o)
                                .is_some_and(|sp| crate::opening::passes_level(sp.z, self.level))
                })
                .map(|o| o.id),
        );
        // Elevators of every storey whose shaft reaches this level.
        out.extend(
            spatial::objects(s, ELEVATOR)
                .iter()
                .filter(|o| {
                    o.header.owner == Some(self.storey)
                        || ours(o)
                            && crate::elevator::derived(s, o).is_some_and(|d| {
                                crate::opening::passes_level(d.z(), self.level)
                                    || d.elevator.conveyor.is_some()
                                        && (d.top - self.level).abs() < 1.0e-6
                            })
                })
                .map(|o| o.id),
        );
        self.service_ids(&mut out);
        out.truncate(MAX_OBJECTS);
        out
    }

    /// The walls (with their doors, windows and openings) and roofs of the storeys below that
    /// rise past this storey's level; the drawing classifies them against the range.
    fn rising_from_below(&self) -> Vec<ObjectId> {
        let s = self.snapshot;
        let Some(building) = spatial::get(s, self.storey).and_then(|o| o.header.owner) else {
            return Vec::new();
        };
        let reach = self.level + crate::types::HEIGHT_RANGE.0;
        let mut out = Vec::new();
        for below in spatial::storeys(s, building)
            .iter()
            .filter(|b| b.elevation() < self.level - crate::types::HEIGHT_RANGE.0)
        {
            for wall in spatial::children(s, WALL, below.storey.id) {
                // A wall attached to a roof follows it up; the drawing decides what it shows.
                let rises = crate::wall::attachment(&wall.values).is_some()
                    || Wall::of(s, &wall)
                        .is_some_and(|w| below.elevation() + w.base_offset + w.height > reach);
                if rises {
                    out.push(wall.id);
                    for key in [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT] {
                        out.extend(spatial::children(s, key, wall.id).iter().map(|o| o.id));
                    }
                }
            }
            for roof in spatial::children(s, ROOF, below.storey.id) {
                if crate::roof::Derived::of(s, &roof).is_ok_and(|d| d.surface.top() > reach) {
                    out.push(roof.id);
                }
            }
        }
        out
    }

    /// `out` with the panels and bars of the skin of `object`, when it has one.
    fn skin_parts(&self, object: &Object, mut out: SourceObject) -> SourceObject {
        use crate::curtain::Class;
        let skin = crate::skin::Skin::of(self.snapshot, object).unwrap_or_default();
        for (k, piece) in (SKIN_KEY..).zip(skin.pieces) {
            let v = match piece.class {
                Class::Mullion => 0.35,
                Class::Glass => 0.85,
                _ => 0.6,
            };
            out = out.with_part(
                Part::new(k, Geometry::Solid(piece.solid)).with_fill(Some(CutFill::solid(gray(v)))),
            );
        }
        out
    }

    /// A curtain wall: its mullions and panels as parts (cut, they show as mullion sections and
    /// thin panel strips), the baseline as a thin line and the swing of door panels.
    fn curtain_object(&self, curtain: &crate::curtain::Derived) -> Option<SourceObject> {
        use crate::curtain::Class;
        let mut out = SourceObject::new(Category::Wall.key(), styles(self.scale, self.tone));
        for (k, piece) in curtain.solids().ok()?.into_iter().enumerate() {
            let v = match piece.class {
                Class::Mullion | Class::Frame | Class::Handle => 0.35,
                Class::Glass => 0.85,
                Class::Solid | Class::Leaf => 0.6,
            };
            out = out.with_part(
                Part::new(u32::try_from(k).unwrap_or(0), Geometry::Solid(piece.solid))
                    .with_fill(Some(CutFill::solid(gray(v)))),
            );
        }
        let w = &curtain.wall;
        let mid = {
            let (low, high) = w.extent();
            (low + high) / 2.0
        };
        let l = w.length().max(1.0e-9);
        let n = [-(w.end[1] - w.start[1]) / l, (w.end[0] - w.start[0]) / l];
        let line = [
            [w.start[0] + n[0] * mid, w.start[1] + n[1] * mid],
            [w.end[0] + n[0] * mid, w.end[1] + n[1] * mid],
        ];
        if let Some(c) = curve(&line, false) {
            out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, 90));
        }
        for (k, (_, item)) in curtain.leaves().into_iter().enumerate() {
            for (j, poly) in crate::insert::symbol(w, curtain.level, &item)
                .unwrap_or_default()
                .iter()
                .enumerate()
            {
                let points: Vec<[f64; 2]> = poly.iter().map(|p| [p[0], p[1]]).collect();
                if let Some(c) = curve(&points, false) {
                    let key = 200 + u32::try_from(k * 8 + j).unwrap_or(0);
                    out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, key));
                }
            }
        }
        // The outline of the wall, so that a click between the mullions picks it.
        let fp = w.plain_footprint();
        if let Some(c) = curve(&fp, true) {
            out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, AREA_KEY));
        }
        Some(out)
    }

    /// Whether `def` draws the element `id`: not hidden in the view, by its filter, by its
    /// phase or with its category.
    fn draws(&self, def: &ViewDef, id: ObjectId) -> bool {
        let category = spatial::type_of(self.snapshot, id)
            .and_then(|k| Category::of_key(&k))
            .map_or("", Category::key);
        def.overrides.of(id, category).visible != Some(false)
    }

    fn wall_object(&self, object: &Object, detail: Detail, def: &ViewDef) -> Option<SourceObject> {
        if let Some(curtain) = crate::curtain::Derived::of(self.snapshot, object) {
            return self.curtain_object(&curtain);
        }
        // A column or a beam that the wall is not joined to and that this view cuts too stands
        // in front of it: the lines of the wall stop at its outline. One that ends below the
        // cut is seen below and hidden by the cut wall, and takes nothing; nor does one this
        // view does not draw.
        let over: Vec<crate::bodies::Taker> = crate::bodies::in_front(self.snapshot, object)
            .into_iter()
            .filter(|t| t.z.0 < self.cut && self.cut < t.z.1 && self.draws(def, t.by))
            .collect();
        let pieces = if over.is_empty() {
            cleanup::wall_pieces(self.snapshot, object)?.ok()?
        } else {
            cleanup::wall_pieces_under(self.snapshot, object, &over)?.ok()?
        };
        let stacks: Vec<Vec<String>> = (0..crate::cleanup::stack_ranges_of(self.snapshot, object)
            .len()
            .max(1))
            .map(|k| cleanup::layer_materials_in(self.snapshot, object, k))
            .collect();
        let mut out = SourceObject::new(Category::Wall.key(), styles(self.scale, self.tone));
        for piece in pieces {
            let material = stacks
                .get(piece.segment)
                .and_then(|m| m.get(piece.layer))
                .map_or("", String::as_str);
            let core = piece.class == cleanup::PieceClass::Core;
            let function = match piece.class {
                cleanup::PieceClass::Finish => Function::Finish,
                _ => Function::Structure,
            };
            let (fill, join) = if detail == Detail::Coarse {
                (fill_of(Function::Structure, true), join_key("wall"))
            } else {
                (
                    self.layer_fill(material, function, core),
                    join_key(material),
                )
            };
            out = out.with_part(
                Part::new(piece.key, Geometry::Solid(piece.solid))
                    .with_fill(Some(fill))
                    .with_join(Some(join)),
            );
        }
        Some(self.with_panels(object, out))
    }

    /// `out` with the outlines of the precast panels of `object`.
    fn with_panels(&self, object: &Object, mut out: SourceObject) -> SourceObject {
        const FIRST: u32 = 60_000;
        for (k, panel) in (FIRST..).zip(crate::precast::panels(self.snapshot, object)) {
            let class = if panel.wall {
                VisibilityClass::Cut
            } else {
                VisibilityClass::Beyond
            };
            if let Some(c) = curve(&panel.plan, true) {
                out = out.with_symbol(Symbol::new(c, class, AREA_KEY + k));
            }
        }
        out
    }

    fn floor_object(&self, object: &Object) -> Option<SourceObject> {
        let clean = cleanup::clean_floor(self.snapshot, object)?;
        let (z0, z1) = clean.z;
        let layers = type_of(self.snapshot, TypeKind::Floor, &object.values)
            .and_then(|t| Layers::from_values(&t.values))
            .filter(|l| (l.total() - (z1 - z0)).abs() <= 1.0e-6 && !l.layers.is_empty());
        let mut out = SourceObject::new(Category::Floor.key(), styles(self.scale, self.tone));
        let tol = Tolerance::DEFAULT;
        let make = |region: &Region, from: f64, h: f64| {
            prism(region, from, h, CHORD, &tol, &Limits::DEFAULT).ok()
        };
        match layers {
            Some(layers) => {
                // Layers run from the top of the slab down.
                let mut top = z1;
                for (k, layer) in layers.layers.iter().enumerate() {
                    if layer.thickness <= 1.0e-9 {
                        continue;
                    }
                    let core = k >= layers.core.0 && k < layers.core.1;
                    if let Some(solid) = make(&clean.region, top - layer.thickness, layer.thickness)
                    {
                        out = out.with_part(
                            Part::new(u32::try_from(k).unwrap_or(0), Geometry::Solid(solid))
                                .with_fill(Some(self.layer_fill(
                                    &layer.material,
                                    layer.function,
                                    core,
                                )))
                                .with_join(Some(join_key(&layer.material))),
                        );
                    }
                    top -= layer.thickness;
                }
            }
            None => {
                let solid = make(&clean.region, z0, z1 - z0)?;
                out = out.with_part(
                    Part::new(0, Geometry::Solid(solid))
                        .with_fill(Some(fill_of(Function::Structure, true)))
                        .with_join(Some(join_key("floor"))),
                );
            }
        }
        // The boundary as symbols: a slab whose edges follow the wall faces has its projected
        // lines under the walls' cut regions, which hide them, so the outline is drawn as the
        // floor's own lines. Only a slab that reaches into the view range has them.
        if z1 >= self.bottom && self.top.is_none_or(|t| z0 < t) {
            let class = if z0 > self.cut {
                VisibilityClass::Overhead
            } else if z1 < self.cut {
                VisibilityClass::Beyond
            } else {
                VisibilityClass::Cut
            };
            let loops = cleanup::flatten_parts(&clean.faceted)
                .into_iter()
                .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes));
            for (k, points) in loops.enumerate() {
                if let Some(c) = curve(&points, true) {
                    let key = AREA_KEY + u32::try_from(k).unwrap_or(0);
                    out = out.with_symbol(Symbol::new(c, class, key));
                }
            }
        }
        Some(self.with_panels(object, out))
    }

    /// The light fill of the top face of a floor that lies below the cut and inside the view
    /// depth: a thin slab across the cut plane, so that the cut of `arc-view` yields the floor's
    /// outline as a filled region. It has no line styles and sits in a pass of its own under the
    /// others, so it hides nothing. A floor the cut crosses is filled by its own layers.
    fn floor_fill_object(&self, object: &Object) -> Option<SourceObject> {
        let clean = cleanup::clean_floor(self.snapshot, object)?;
        let (z0, z1) = clean.z;
        if z1 >= self.cut || z1 < self.bottom || z0 >= self.cut {
            return None;
        }
        let solid = prism(
            &clean.region,
            self.cut - 0.001,
            0.002,
            CHORD,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()?;
        Some(
            SourceObject::new(Category::Floor.key(), ClassStyles::default()).with_part(
                Part::new(0, Geometry::Solid(solid)).with_fill(Some(CutFill::solid(FLOOR_TINT))),
            ),
        )
    }

    /// A flat ceiling gives a part per layer of its type, like a floor; a sloped one, or one whose
    /// type's layers do not add up to its thickness, one body.
    fn ceiling_object(&self, object: &Arc<Object>) -> Option<SourceObject> {
        let derived = crate::ceiling::derived(self.snapshot, object)?;
        let thickness = derived.ceiling.thickness();
        let layers = type_of(self.snapshot, TypeKind::Ceiling, &object.values)
            .and_then(|t| Layers::from_values(&t.values))
            .filter(|l| (l.total() - thickness).abs() <= 1.0e-6 && !l.layers.is_empty())
            .filter(|_| !derived.ceiling.sloped());
        let Some(layers) = layers else {
            return derived
                .solid()
                .ok()
                .map(|s| self.body(Category::Ceiling, s, 0.85));
        };
        let mut out = SourceObject::new(Category::Ceiling.key(), styles(self.scale, self.tone));
        // Layers run from the top down, as a floor's.
        let mut top = derived.plane.z + thickness;
        for (k, layer) in layers.layers.iter().enumerate() {
            if layer.thickness <= 1.0e-9 {
                continue;
            }
            let core = k >= layers.core.0 && k < layers.core.1;
            if let Ok(solid) = derived.boundary.solid(top, layer.thickness) {
                out = out.with_part(
                    Part::new(u32::try_from(k).unwrap_or(0), Geometry::Solid(solid))
                        .with_fill(Some(self.layer_fill(&layer.material, layer.function, core)))
                        .with_join(Some(join_key(&layer.material))),
                );
            }
            top -= layer.thickness;
        }
        Some(out)
    }

    fn body(&self, category: Category, solid: arc_geom::Polyhedron, v: f32) -> SourceObject {
        SourceObject::new(category.key(), styles(self.scale, self.tone)).with_part(
            Part::new(0, Geometry::Solid(solid)).with_fill(Some(CutFill::solid(Color::new(
                v,
                v * 0.9,
                v * 0.85,
                1.0,
            )))),
        )
    }

    fn insert_object(&self, object: &Object, detail: Detail) -> Option<SourceObject> {
        let host = spatial::get(self.snapshot, object.header.owner?)?;
        let wall = Wall::of(self.snapshot, &host)?;
        let item = Insert::of(self.snapshot, object)?;
        // An arc wall's opening is drawn on its tangent frame.
        let (wall, item) = crate::insert::on_arc(&wall, &item);
        let level = host
            .header
            .owner
            .and_then(|s| spatial::get(self.snapshot, s))
            .map_or(0.0, |s| spatial::storey_elevation(self.snapshot, &s));
        let category = match item.kind {
            Kind::Door => Category::Door,
            Kind::Window => Category::Window,
            Kind::Opening => Category::Opening,
        };
        let mut out = SourceObject::new(category.key(), styles(self.scale, self.tone));
        if detail == Detail::Fine
            && let Ok(pieces) = crate::insert::pieces(&wall, level, &item)
        {
            for (k, (role, solid)) in pieces.into_iter().enumerate() {
                let v = match role {
                    Role::Frame | Role::Handle => 0.5,
                    Role::Surround => 0.75,
                    Role::Panel => 0.7,
                    Role::Glass => 0.8,
                };
                out = out.with_part(
                    Part::new(u32::try_from(k).unwrap_or(0), Geometry::Solid(solid))
                        .with_fill(Some(CutFill::solid(gray(v)))),
                );
            }
        }
        let lines = crate::insert::symbol_at(&wall, level, &item, detail).unwrap_or_default();
        for (k, line) in lines.iter().enumerate() {
            let points: Vec<[f64; 2]> = line.iter().map(|p| [p[0], p[1]]).collect();
            if let Some(c) = curve(&points, false) {
                out = out.with_symbol(Symbol::new(
                    c,
                    VisibilityClass::Visible,
                    100 + u32::try_from(k).unwrap_or(0),
                ));
            }
        }
        // The opening's footprint, so that a click between the jambs picks the insert.
        let corners = lines.first().map_or(&[][..], |outline| outline.as_slice());
        let corners: Vec<[f64; 2]> = corners.iter().take(4).map(|p| [p[0], p[1]]).collect();
        if let Some(c) = curve(&corners, true) {
            out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, AREA_KEY));
        }
        Some(out)
    }

    fn stair_object(&self, object: &Object) -> Option<SourceObject> {
        let placed = crate::stair::Placed::of(self.snapshot, object)?;
        let layout = placed.layout.ok()?;
        let mut out = SourceObject::new(Category::Stair.key(), styles(self.scale, self.tone));
        let arrives = object.header.owner != Some(self.storey);
        // Drawn as lines only: cut bodies would fill a strip of the run at the break line. A stair
        // arriving from below lies under this view's cut, so its treads are lighter.
        let rel = self.cut - placed.base;
        let plan = if arrives {
            layout.plan_above(rel)
        } else {
            layout.plan(rel)
        };
        let mut add = |points: &[[f64; 2]], closed: bool, key: u32, class: VisibilityClass| {
            if let Some(c) = curve(points, closed) {
                out = std::mem::replace(&mut out, SourceObject::new("", ClassStyles::default()))
                    .with_symbol(Symbol::new(c, class, key));
            }
        };
        add(&plan.walk, false, 1001, VisibilityClass::Visible);
        add(&plan.arrow, false, 1002, VisibilityClass::Visible);
        let class = if arrives {
            VisibilityClass::Beyond
        } else {
            VisibilityClass::Visible
        };
        for (k, (pair, above)) in plan.treads.iter().enumerate() {
            if arrives || !above {
                add(
                    pair,
                    false,
                    TREAD_KEY + u32::try_from(k).unwrap_or(0),
                    class,
                );
            }
        }
        if let Some(cut) = &plan.cut {
            add(cut, false, 1003, VisibilityClass::Cut);
        }
        for (k, loop_) in plan.outline.iter().enumerate() {
            let key = if k == 0 {
                AREA_KEY
            } else {
                1010 + u32::try_from(k).unwrap_or(0)
            };
            add(loop_, true, key, VisibilityClass::Visible);
        }
        Some(out)
    }

    fn ramp_object(&self, object: &Object) -> Option<SourceObject> {
        let placed = crate::ramp::Placed::of(self.snapshot, object)?;
        let layout = placed.layout.ok()?;
        let mut out = SourceObject::new(Category::Ramp.key(), styles(self.scale, self.tone));
        out = out.with_part(
            Part::new(0, Geometry::Solid(layout.solid(placed.base).ok()?))
                .with_fill(Some(CutFill::solid(gray(0.55)))),
        );
        let plan = layout.plan();
        let mut add = |points: &[[f64; 2]], closed: bool, key: u32| {
            if let Some(c) = curve(points, closed) {
                out = std::mem::replace(&mut out, SourceObject::new("", ClassStyles::default()))
                    .with_symbol(Symbol::new(c, VisibilityClass::Visible, key));
            }
        };
        add(&plan.walk, false, 1001);
        add(&plan.arrow, false, 1002);
        for (k, tick) in plan.ticks.iter().enumerate() {
            add(tick, false, 1020 + u32::try_from(k).unwrap_or(0));
        }
        add(&plan.outline, true, AREA_KEY);
        Some(out)
    }

    /// The symbol of a railing: its rail line, with the extensions.
    fn railing_object(&self, object: &Object) -> Option<SourceObject> {
        let derived = crate::railing::Derived::of(self.snapshot, object).ok()?;
        let mut out = SourceObject::new(Category::Railing.key(), styles(self.scale, self.tone));
        if let Some(c) = curve(&derived.plan_line(), false) {
            out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, 1001));
        }
        Some(out)
    }

    fn opening_object(&self, object: &Object, key: &str) -> Option<SourceObject> {
        let mut out = SourceObject::new(Category::Opening.key(), styles(self.scale, self.tone));
        let (outline, _own, class) = if key == SHAFT {
            let span = crate::opening::shaft_span(self.snapshot, object)?;
            let own = object.header.owner == Some(self.storey);
            (
                span.outline,
                own,
                if own {
                    VisibilityClass::Visible
                } else {
                    VisibilityClass::Overhead
                },
            )
        } else {
            let host = spatial::get(self.snapshot, object.header.owner?)?;
            let _ = host;
            (
                crate::opening::outline_of(self.snapshot, object, crate::floor::VERTICAL_SLOTS)?,
                false,
                VisibilityClass::Overhead,
            )
        };
        if let Some(c) = curve(&outline, true) {
            out = out.with_symbol(Symbol::new(c, class, AREA_KEY));
        }
        // A cross corner to corner on the storeys a shaft cuts.
        if key == SHAFT && outline.len() >= 4 {
            let (lo, hi) = outline
                .iter()
                .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
                    (
                        [lo[0].min(p[0]), lo[1].min(p[1])],
                        [hi[0].max(p[0]), hi[1].max(p[1])],
                    )
                });
            for (k, (a, b)) in [
                ([lo[0], lo[1]], [hi[0], hi[1]]),
                ([lo[0], hi[1]], [hi[0], lo[1]]),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(c) = curve(&[a, b], false) {
                    out =
                        out.with_symbol(Symbol::new(c, class, 10 + u32::try_from(k).unwrap_or(0)));
                }
            }
        }
        Some(out)
    }

    fn areas(&self) -> &[crate::area::Entry] {
        self.areas
            .get_or_init(|| crate::area::of_storey(self.snapshot, self.storey, self.scheme))
    }

    /// The outline of an area in an area plan.
    fn area_object(&self, id: ObjectId) -> Option<SourceObject> {
        let entry = self.areas().iter().find(|a| a.id == id)?;
        let mut out = SourceObject::new(Category::Room.key(), styles(self.scale, self.tone));
        for (k, l) in entry.loops.iter().enumerate() {
            if let Some(c) = curve(l, true) {
                out = out.with_symbol(Symbol::new(
                    c,
                    VisibilityClass::Visible,
                    AREA_KEY + u32::try_from(k).unwrap_or(0),
                ));
            }
        }
        Some(out)
    }

    /// A room separation line, drawn in dashes of 3 mm with gaps of 1.5 mm on paper.
    fn separation_object(&self, object: &Object) -> Option<SourceObject> {
        let line = crate::separation::Separation::from_values(&object.values)?;
        let mut out = SourceObject::new(Category::Room.key(), styles(self.scale, self.tone));
        let length = line.length();
        let dash = 0.003 * self.scale;
        let step = (dash * 1.5).max(length / 500.0);
        let at = |t: f64| {
            let f = (t / length).min(1.0);
            [
                line.start[0] + (line.end[0] - line.start[0]) * f,
                line.start[1] + (line.end[1] - line.start[1]) * f,
            ]
        };
        let mut t = 0.0;
        let mut k = 0;
        while t < length && k < 500 {
            if let Some(c) = curve(&[at(t), at(t + dash)], false) {
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, AREA_KEY + k));
            }
            t += step;
            k += 1;
        }
        Some(out)
    }

    /// A region of the site: a light tint of its material and the material's pattern.
    fn region_fill_object(&self, object: &Object) -> Option<SourceObject> {
        const TINT: f32 = 0.35;
        let region = crate::site_region::Region::from_values(&object.values)?;
        let material = self
            .materials
            .get_or_init(|| Arc::new(Library::of(self.snapshot)))
            .get(&region.material)?;
        let solid = crate::floor::Boundary::polygons(vec![region.outline()])
            .solid(self.cut - 0.001, 0.002)
            .ok()?;
        let mut out = SourceObject::new("site", ClassStyles::default()).with_part(
            Part::new(0, Geometry::Solid(solid.clone())).with_fill(Some(CutFill::solid(Color {
                a: TINT,
                ..material.color
            }))),
        );
        if let Some(fill) = material
            .cut_fill(self.scale)
            .filter(|_| material.cut_pattern != crate::material::Pattern::Solid)
        {
            out = out.with_part(Part::new(1, Geometry::Solid(solid)).with_fill(Some(fill)));
        }
        Some(out)
    }

    /// The colour of a room in the view's colour scheme.
    fn room_fill_object(&self, id: ObjectId, color: Color) -> Option<SourceObject> {
        let rooms = self
            .rooms
            .get_or_init(|| crate::room::of_storey(self.snapshot, self.storey));
        let loops = rooms.iter().find(|e| e.id == id)?.footprint.loops();
        if loops.is_empty() {
            return None;
        }
        let solid = crate::floor::Boundary::polygons(loops)
            .solid(self.cut + 0.001, 0.002)
            .ok()?;
        Some(
            SourceObject::new(Category::Room.key(), ClassStyles::default()).with_part(
                Part::new(0, Geometry::Solid(solid)).with_fill(Some(CutFill::solid(color))),
            ),
        )
    }

    /// The shadows on the level of the view as one flat tint, off the building itself.
    ///
    /// shortcut: cut off a few meters around the storey, so a low sun does not cover the sheet.
    fn shadow_object(&self, throw: [f64; 2]) -> Option<SourceObject> {
        let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
        let region =
            |points: Vec<[f64; 2]>| crate::floor::Boundary::polygons(vec![points]).region().ok();
        let mut all: Option<Region> = None;
        for id in crate::sun::casters(self.snapshot) {
            let Some(caster) = spatial::get(self.snapshot, id) else {
                continue;
            };
            let outline = crate::sun::shadow(self.snapshot, &caster, self.level, throw);
            let Some(next) = (outline.len() >= 3).then(|| region(outline)).flatten() else {
                continue;
            };
            all = match all {
                None => Some(next),
                Some(a) => arc_geom::boolean(&a, &next, BooleanOp::Union, &tolerance, &limits)
                    .unwrap_or(Some(a)),
            };
        }
        // What the storey stands on takes no shadow: its floors, rooms and walls.
        let floors = spatial::children(self.snapshot, FLOOR, self.storey)
            .iter()
            .filter_map(|f| cleanup::clean_floor(self.snapshot, f))
            .map(|f| f.region.clone())
            .collect::<Vec<_>>();
        let walls = spatial::children(self.snapshot, WALL, self.storey)
            .iter()
            .filter_map(|w| Wall::of(self.snapshot, w))
            .map(|w| w.plain_outline())
            .collect::<Vec<_>>();
        let rooms = crate::room::of_storey(self.snapshot, self.storey)
            .into_iter()
            .map(|r| r.footprint.polygon)
            .filter(|p| p.len() >= 3);
        let mut near = Aabb2::EMPTY;
        for p in walls.iter().flatten() {
            near = near.union(&Aabb2::from_points([&Point2::new(p[0], p[1])]));
        }
        for under in floors
            .into_iter()
            .chain(walls.into_iter().chain(rooms).filter_map(region))
        {
            let a = all?;
            all = arc_geom::boolean(&a, &under, BooleanOp::Difference, &tolerance, &limits)
                .unwrap_or(Some(a));
        }
        if !near.is_empty() {
            let (lo, hi) = (near.min(), near.max());
            let m = SHADOW_MARGIN;
            let clip = region(vec![
                [lo.x - m, lo.y - m],
                [hi.x + m, lo.y - m],
                [hi.x + m, hi.y + m],
                [lo.x - m, hi.y + m],
            ])?;
            let a = all?;
            all = arc_geom::boolean(&a, &clip, BooleanOp::Intersection, &tolerance, &limits)
                .unwrap_or(Some(a));
        }
        let solid = prism(&all?, self.cut - 0.001, 0.002, CHORD, &tolerance, &limits).ok()?;
        Some(
            SourceObject::new(Category::Floor.key(), ClassStyles::default()).with_part(
                Part::new(0, Geometry::Solid(solid)).with_fill(Some(CutFill::solid(SHADOW_TINT))),
            ),
        )
    }

    /// The outline of a mass.
    fn mass_object(&self, object: &Object) -> Option<SourceObject> {
        let mass = crate::mass::Mass::from_values(&object.values)?;
        let mut out = SourceObject::new(Category::Component.key(), styles(self.scale, self.tone));
        let ring: Vec<_> = mass
            .bent_outline(0.0)
            .iter()
            .map(|p| [p[0], p[1]])
            .collect();
        let c = curve(&ring, true)?;
        out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, AREA_KEY));
        Some(out)
    }

    /// The plan symbol of an elevator: the shaft, the car with a cross corner to corner, and a
    /// mark across the landing door on every storey it stops at.
    fn elevator_object(&self, object: &Object) -> Option<SourceObject> {
        let d = crate::elevator::derived(self.snapshot, object)?;
        let own = object.header.owner == Some(self.storey);
        let class = if own {
            VisibilityClass::Visible
        } else {
            VisibilityClass::Overhead
        };
        let mut out = SourceObject::new(Category::Opening.key(), styles(self.scale, self.tone));
        let shaft = d.elevator.shaft_outline();
        if let Some(c) = curve(&shaft, true) {
            out = out.with_symbol(Symbol::new(c, class, AREA_KEY));
        }
        if d.elevator.conveyor.is_some() {
            let car = curve(&d.elevator.car_outline(), true);
            let lines = d.step_lines();
            let lines = lines.iter().filter_map(|l| curve(l, false));
            for (k, c) in car.into_iter().chain(lines).enumerate() {
                let key = 20 + u32::try_from(k).unwrap_or(0);
                out = out.with_symbol(Symbol::new(c, class, key));
            }
            return Some(out);
        }
        let car = d.elevator.car_outline();
        if let Some(c) = curve(&car, true) {
            out = out.with_symbol(Symbol::new(c, class, 20));
        }
        let mut lines = vec![[car[0], car[2]], [car[1], car[3]]];
        lines.push(d.elevator.door_line());
        for (k, l) in lines.into_iter().enumerate() {
            if let Some(c) = curve(&l, false) {
                out = out.with_symbol(Symbol::new(c, class, 30 + u32::try_from(k).unwrap_or(0)));
            }
        }
        Some(out)
    }

    /// A family instance: its solids as parts (the plan section cuts them like any body) and the
    /// symbolic plan geometry its definition shows at the view's detail level, with the footprint
    /// of its solids so that a click inside picks it.
    fn component_object(&self, object: &Object, detail: DetailLevel) -> Option<SourceObject> {
        use crate::family::def::{Detail as Level, SymbolKind, ViewKind};
        let placed = crate::family::loaded::Component::of(object)
            .and_then(|c| crate::family::loaded::place(self.snapshot, &c).ok())?;
        let level = match detail {
            DetailLevel::Coarse => Level::Low,
            DetailLevel::Medium => Level::Medium,
            _ => Level::High,
        };
        // On a service plan what is not a service (a sanitary fixture) steps back from the
        // symbols and runs.
        let tone = if self.discipline().is_some() {
            0.82
        } else {
            self.tone
        };
        let mut out = SourceObject::new(Category::Component.key(), styles(self.scale, tone));
        // A service plan draws the symbol of a device, over its outline where that is its size.
        let sign = self.symbol_place(object);
        if let Some(place) = &sign
            && !place.sign.true_size()
        {
            return Some(self.with_sign(out, place));
        }
        for (k, s) in placed
            .solids
            .iter()
            .filter(|s| s.shown.at(level, ViewKind::Plan))
            .enumerate()
        {
            out = out.with_part(
                Part::new(
                    u32::try_from(k).unwrap_or(0),
                    Geometry::Solid(s.solid.clone()),
                )
                .with_fill(Some(CutFill::solid(gray(0.6)))),
            );
        }
        for (k, sym) in placed
            .plan
            .iter()
            .filter(|s| s.shown.at(level, ViewKind::Plan))
            .enumerate()
        {
            if let Some(c) = curve(&sym.points, sym.kind != SymbolKind::Line) {
                out = out.with_symbol(Symbol::new(
                    c,
                    VisibilityClass::Visible,
                    100 + u32::try_from(k).unwrap_or(0),
                ));
            }
        }
        let solids = placed.solids.iter();
        let shown = solids.filter(|s| s.shown.at(level, ViewKind::Plan));
        if let Some(c) = curve(&around(shown.map(|s| &s.solid)), true) {
            out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, AREA_KEY));
        }
        // How far a crane reaches.
        if let Some(crane) = crate::site_works::crane(self.snapshot, object)
            && let Some(c) = curve(&crane.circle(), true)
        {
            out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, 99));
        }
        Some(match &sign {
            Some(place) => self.with_sign(out, place),
            None => out,
        })
    }

    fn room_object(&self, id: ObjectId) -> Option<SourceObject> {
        let entry = self
            .rooms
            .get_or_init(|| crate::room::of_storey(self.snapshot, self.storey))
            .iter()
            .find(|e| e.id == id)?;
        let mut out = SourceObject::new(
            Category::Room.key(),
            ClassStyles::default()
                .with(
                    VisibilityClass::Visible,
                    Some(
                        LineStyle::solid(gray(0.45 * self.tone))
                            .with_lineweight(Some(weight(0.1, self.scale))),
                    ),
                )
                .with(
                    VisibilityClass::Beyond,
                    Some(
                        LineStyle::solid(gray(0.72))
                            .with_lineweight(Some(weight(0.09, self.scale))),
                    ),
                ),
        );
        for (k, l) in entry.footprint.loops().iter().enumerate() {
            if let Some(c) = curve(l, true) {
                out = out.with_symbol(Symbol::new(
                    c,
                    VisibilityClass::Visible,
                    AREA_KEY + u32::try_from(k).unwrap_or(0),
                ));
            }
        }
        Some(self.with_heating(entry, self.with_tiles(entry, out)))
    }

    /// `out` with the pipes in the floor of `entry`.
    fn with_heating(&self, entry: &crate::room::Entry, mut out: SourceObject) -> SourceObject {
        const FIRST: u32 = 60_000;
        let laid = crate::floor_heating::of_room(self.snapshot, entry);
        for (k, circuit) in (FIRST..).zip(laid.iter().flat_map(|l| &l.circuits)) {
            if let Some(c) = curve(&circuit.points, false) {
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, AREA_KEY + k));
            }
        }
        out
    }

    /// `out` with the joints of the tiles on the floor of `entry`, left out where they would lie
    /// closer than a millimeter on paper.
    fn with_tiles(&self, entry: &crate::room::Entry, mut out: SourceObject) -> SourceObject {
        const FIRST: u32 = 1000;
        let tiling = spatial::get(self.snapshot, entry.id)
            .and_then(|o| crate::tiling::of(&o).floor)
            .filter(|t| t.size[0].min(t.size[1]) >= 0.001 * self.scale);
        let Some((tiling, sheet)) = tiling.zip(crate::tiling::floor_sheet(entry)) else {
            return out;
        };
        for (k, l) in (FIRST..60_000).zip(crate::tiling::joints(&sheet, &tiling)) {
            if let Some(c) = curve(&l, false) {
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Beyond, AREA_KEY + k));
            }
        }
        out
    }
}

/// The outline in plan of `solids`: that of the one that covers nearly all, as curved as it is,
/// else the convex outline of all.
fn around<'a>(solids: impl Iterator<Item = &'a arc_geom::Polyhedron>) -> Vec<[f64; 2]> {
    use crate::floor::signed_area;
    use crate::structural::convex_hull;
    let solids: Vec<_> = solids.collect();
    let hull = |of: &[&arc_geom::Polyhedron]| {
        let points = of.iter().flat_map(|s| s.vertices()).map(|p| [p.x, p.y]);
        convex_hull(points.collect())
    };
    let all = hull(&solids);
    let area = signed_area(&all).abs();
    solids
        .iter()
        .filter(|s| signed_area(&hull(&[**s])).abs() > area * 0.9)
        .find_map(|s| from_above(s))
        .unwrap_or(all)
}

/// The outer line of `solid` seen from above: the edges that only one of its faces that look up
/// has. `None` for a solid whose upper faces do not meet in plan.
fn from_above(solid: &arc_geom::Polyhedron) -> Option<Vec<[f64; 2]>> {
    type Key = ([i64; 2], usize);
    // Corners above each other are one place, also when they differ in the last digits.
    let mut places: BTreeMap<[i64; 2], Vec<[f64; 2]>> = BTreeMap::new();
    let mut key = |p: &arc_base::math::Point3| -> Key {
        #[allow(clippy::cast_possible_truncation, reason = "tenths of a millimeter")]
        let cell = [p.x, p.y].map(|c| (c * 1.0e4).round() as i64);
        for (i, j) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))) {
            let near = [cell[0] + i, cell[1] + j];
            let same = |q: &[f64; 2]| (q[0] - p.x).hypot(q[1] - p.y) < 1.0e-5;
            if let Some(n) = places.get(&near).and_then(|q| q.iter().position(same)) {
                return (near, n);
            }
        }
        let here = places.entry(cell).or_default();
        here.push([p.x, p.y]);
        (cell, here.len() - 1)
    };
    let corner = |v: u32| solid.vertices().get(usize::try_from(v).ok()?);
    let mut next: BTreeMap<Key, Vec<(Key, [f64; 2])>> = BTreeMap::new();
    for (k, face) in solid.faces().iter().enumerate() {
        if solid.face_normal(k).is_none_or(|n| n.z < 1.0e-6) {
            continue;
        }
        for ring in face.loops() {
            for (at, v) in ring.iter().enumerate() {
                let (a, b) = (corner(*v)?, corner(ring[(at + 1) % ring.len()])?);
                let (from, to) = (key(a), key(b));
                let back = next.get_mut(&to);
                if let Some(back) = back
                    && let Some(i) = back.iter().position(|(k, _)| *k == from)
                {
                    back.swap_remove(i);
                } else if from != to {
                    next.entry(from).or_default().push((to, [a.x, a.y]));
                }
            }
        }
    }
    next.retain(|_, to| !to.is_empty());
    let mut best: Option<(f64, Vec<[f64; 2]>)> = None;
    while let Some(first) = next.keys().next().copied() {
        let (mut at, mut line) = (first, Vec::new());
        loop {
            let to = next.remove(&at)?;
            let [(on, point)] = to.as_slice() else {
                return None;
            };
            line.push(*point);
            at = *on;
            if at == first {
                break;
            }
        }
        let area = crate::floor::signed_area(&line);
        if best.as_ref().is_none_or(|(a, _)| area > *a) {
            best = Some((area, line));
        }
    }
    best.map(|(_, line)| line)
}

impl ViewSource for PlanSource<'_> {
    fn objects(&self, _: &ViewDef) -> Result<Vec<ObjectId>> {
        Ok(self.drawn_ids())
    }

    fn object(&self, id: ObjectId, def: &ViewDef) -> Result<Option<SourceObject>> {
        Ok(self
            .made(id, def)
            .map(|o| without_own_overhead(o, self.cut))
            .and_then(|o| self.ranged(id, o))
            .map(|o| apart(o, self.phased.get(&id))))
    }
}

impl PlanSource<'_> {
    /// `object` drawn by the rules of a range set plane by plane; `None` when it lies outside.
    fn ranged(&self, id: ObjectId, mut object: SourceObject) -> Option<SourceObject> {
        let Some((bottom, depth)) = self.rules else {
            return Some(object);
        };
        let span = object
            .parts
            .iter()
            .filter_map(|p| match &p.geometry {
                Geometry::Solid(solid) => Some(solid.bounding_box()),
                _ => None,
            })
            .fold(None, |all: Option<(f64, f64)>, b| {
                let (lo, hi) = (b.min().z, b.max().z);
                Some(all.map_or((lo, hi), |(a, z)| (a.min(lo), z.max(hi))))
            });
        let Some((low, high)) = span else {
            return Some(object);
        };
        let category = object.category.clone();
        let is = |c: Category| c.key() == category;
        let line = |v: f32, w: f64| {
            LineStyle::solid(gray(v * self.tone)).with_lineweight(Some(weight(w, self.scale)))
        };
        let projection = line(0.8, 0.25);
        if low >= self.cut {
            // Between the cut and the top only these are seen, from above.
            if !(is(Category::Window) || is(Category::Component)) {
                return None;
            }
            object.styles = object
                .styles
                .with(VisibilityClass::Overhead, Some(projection));
        } else if high < self.cut {
            let floorish = is(Category::Floor) || is(Category::Stair) || is(Category::Ramp);
            let reach = if floorish {
                plan_range::FLOOR_REACH
            } else {
                0.0
            };
            let style = if high >= bottom - reach {
                projection
            } else if high >= depth {
                line(0.4, 0.13)
            } else {
                return None;
            };
            object.styles = object.styles.with(VisibilityClass::Beyond, Some(style));
        } else {
            let low_wall = is(Category::Wall)
                && high - bottom < plan_range::LOW_WALL
                && spatial::get(self.snapshot, id)
                    .is_some_and(|w| crate::wall::Wall::top_level(&w.values).is_none());
            let cuttable = !(is(Category::Component)
                || is(Category::Railing)
                || is(Category::Duct)
                || is(Category::Pipe)
                || is(Category::Electrical));
            if low_wall || !cuttable {
                // Seen from above: the solids are drawn as if they ended just under the cut.
                let down = arc_base::math::Transform3::from_matrix_unchecked(
                    arc_base::math::Matrix4::new_translation(&arc_base::math::Vector3::new(
                        0.0,
                        0.0,
                        self.cut - 1.0e-3 - high,
                    )),
                );
                for part in &mut object.parts {
                    if let Geometry::Solid(solid) = &part.geometry
                        && let Ok(under) =
                            solid.transformed(&down, &Tolerance::DEFAULT, &Limits::DEFAULT)
                    {
                        part.geometry = Geometry::Solid(under);
                    }
                }
                object.styles = object
                    .styles
                    .with(VisibilityClass::Beyond, Some(projection));
            }
        }
        Some(object)
    }

    /// What `id` gives the drawing, before the parts of a cut element above the cut are dropped.
    fn made(&self, id: ObjectId, def: &ViewDef) -> Option<SourceObject> {
        let object = spatial::get(self.snapshot, id)?;
        if self.pass == Pass::Sheets {
            return crate::underlay::source(&object);
        }
        if self.pass == Pass::Floors {
            match spatial::type_of(self.snapshot, id).as_deref() {
                Some(FLOOR) => return self.floor_fill_object(&object),
                Some(SITE_REGION) => return self.region_fill_object(&object),
                _ => {}
            }
            if let Some(color) = self.colors.get(&id) {
                return self.room_fill_object(id, *color);
            }
            return self.shadow_object(self.sun?);
        }
        let key = spatial::type_of(self.snapshot, id).unwrap_or_default();
        let detail = match def.detail {
            DetailLevel::Coarse => Detail::Coarse,
            DetailLevel::Medium => Detail::Medium,
            _ => Detail::Fine,
        };
        match key.as_str() {
            WALL => {
                let made = self.wall_object(&object, detail, def)?;
                Some(self.skin_parts(&object, made))
            }
            ROOF | ROOF_EXTRUSION if crate::skin::type_id(self.snapshot, &object).is_some() => {
                let empty = SourceObject::new(Category::Roof.key(), styles(self.scale, self.tone));
                Some(self.skin_parts(&object, empty))
            }
            FLOOR => self.floor_object(&object),
            ROOF => crate::roof::Derived::of(self.snapshot, &object)
                .ok()
                .and_then(|d| d.solid_cut().ok())
                .map(|(s, _)| self.body(Category::Roof, s, 0.62)),
            ROOF_EXTRUSION => crate::roof_extrusion::Derived::of(self.snapshot, &object)
                .ok()
                .and_then(|d| d.solid().ok())
                .map(|s| self.body(Category::Roof, s, 0.62)),
            CEILING => self.ceiling_object(&object),
            DOOR | WINDOW | WALL_OPENING | FAMILY_INSERT => self.insert_object(&object, detail),
            STAIR => self.stair_object(&object),
            RAMP => self.ramp_object(&object),
            RAILING => self.railing_object(&object),
            SHAFT | VERTICAL_OPENING => self.opening_object(&object, &key),
            ELEVATOR => self.elevator_object(&object),
            crate::types::RUN => self.run_object(&object, def.detail),
            crate::types::CIRCUIT => self.circuit_object(&object),
            SEPARATION => self.separation_object(&object),
            crate::types::MASS => self.mass_object(&object),
            TERRAIN | PAD | PROPERTY_LINE | SITE_REGION => self.site_object(&object, &key),
            LINK => crate::link::placed(&object.values).map(|m| self.reference(m, 0.5)),
            FOREIGN_ELEMENT => {
                crate::foreign::mesh(&object.values).map(|m| self.reference(m, 0.62))
            }
            COMPONENT => self.component_object(&object, def.detail),
            ROOM => self.room_object(id),
            AREA => self.area_object(id),
            MODEL_VIEW => self.marker_object(&object),
            PLAN_VIEW => self.callout_object(&object),
            k if crate::structural::KINDS.contains(&k) => self.structural_object(&object, detail),
            _ => None,
        }
    }

    /// Reference geometry (a link or an imported element): its mesh, cut and projected.
    fn reference(&self, mesh: arc_mesh::TriMesh, v: f32) -> SourceObject {
        SourceObject::new(
            Category::Component.key(),
            styles(self.scale, 0.7 * self.tone),
        )
        .with_part(Part::new(0, Geometry::Mesh(mesh)).with_fill(Some(CutFill::solid(gray(v)))))
    }

    /// The dashed outline of a callout in the plan it was made from.
    fn callout_object(&self, object: &Object) -> Option<SourceObject> {
        let crop = crate::crop::of(&object.values)?;
        let symbol = Symbol::new(
            curve(&crop.corners(), true)?,
            VisibilityClass::Overhead,
            AREA_KEY,
        );
        Some(SourceObject::new(MARKER_CATEGORY, styles(self.scale, self.tone)).with_symbol(symbol))
    }

    /// The plan symbol of a terrain (its outline and contour lines, every fifth heavier), a pad
    /// (its boundary) or a property line (dash and dot).
    fn site_object(&self, object: &Object, key: &str) -> Option<SourceObject> {
        let mut out = SourceObject::new("site", styles(self.scale, self.tone));
        let mut next = 0_u32;
        let mut line = |out: &mut SourceObject, points: &[[f64; 2]], closed, v: f32, w: f64| {
            if let Some(c) = curve(points, closed) {
                let style = LineStyle::solid(gray(v * self.tone))
                    .with_lineweight(Some(weight(w, self.scale)));
                let mut symbol = Symbol::new(c, VisibilityClass::Visible, AREA_KEY + next);
                symbol.style = Some(style);
                out.symbols.push(symbol);
                next += 1;
            }
        };
        let corners = crate::topo::plan_points(key, object);
        match key {
            TERRAIN => {
                let terrain = crate::topo::Terrain::from_values(&object.values)?;
                let graded = crate::topo::graded(self.snapshot, object).ok()?;
                line(&mut out, &corners, true, 0.6, 0.18);
                for c in crate::topo::contours(&graded.pieces, terrain.interval)
                    .iter()
                    .take(MAX_SITE_LINES)
                {
                    #[expect(clippy::cast_possible_truncation, reason = "a bounded level number")]
                    let level = (c.z / terrain.interval).round() as i64;
                    let (v, w) = if level % 5 == 0 {
                        (0.6, 0.25)
                    } else {
                        (0.45, 0.13)
                    };
                    line(&mut out, &c.ends, false, v, w);
                }
            }
            PAD => line(&mut out, &corners, true, 0.7, 0.25),
            SITE_REGION => {
                let region = crate::site_region::Region::from_values(&object.values)?;
                if region.stalls.is_none() && region.road.is_none() {
                    line(&mut out, &corners, true, 0.6, 0.18);
                }
                if let Some(road) = &region.road {
                    let (own, others) = crate::road::layout(self.snapshot, object.id);
                    for edge in crate::road::plan_lines(&own, &others) {
                        line(&mut out, &edge, false, 0.6, 0.18);
                    }
                    let mm = self.scale / 1000.0;
                    let axis = road.axis(&region.points);
                    // The axis ends at the road it joins on.
                    let lanes: Vec<&[[f64; 2]]> = others
                        .iter()
                        .flat_map(|o| &o.lane)
                        .map(Vec::as_slice)
                        .collect();
                    for piece in stretches(&axis, &[6.0 * mm, 1.5 * mm, mm, 1.5 * mm])
                        .into_iter()
                        .flat_map(|piece| crate::road::outside(piece, &lanes))
                    {
                        line(&mut out, &piece, false, 0.5, 0.13);
                    }
                }
                for mark in region.paint() {
                    line(&mut out, &mark, false, 0.6, 0.18);
                }
            }
            _ => {
                let mm = self.scale / 1000.0;
                for piece in stretches(&corners, &[8.0 * mm, 1.5 * mm, mm, 1.5 * mm]) {
                    line(&mut out, &piece, false, 0.85, 0.35);
                }
                // Where the building has to stay inside.
                if let Some(mut inside) = crate::site_region::setback_outline(&object.values) {
                    inside.extend(inside.first().copied());
                    for piece in stretches(&inside, &[3.0 * mm, 1.5 * mm]) {
                        line(&mut out, &piece, false, 0.6, 0.18);
                    }
                }
            }
        }
        Some(out)
    }

    /// A structural element: its solids, cut and projected like any body, its axis, and its
    /// outline so that a click inside picks it.
    /// The key that unites the cut region of a joined structural element with regions of the
    /// same material; `None` for an element without an active join. At coarse detail walls are
    /// one fill, so the element joins them when a wall it is joined to has a layer of its
    /// material.
    fn structural_join(&self, object: &Object, material: &str, detail: Detail) -> Option<u64> {
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let partners: Vec<ObjectId> = crate::bodies::joins(self.snapshot)
            .iter()
            // The joins of this element first: whether one has an effect is the dear question.
            .filter(|j| j.partner(object.id).is_some())
            .filter(|j| crate::bodies::is_active(self.snapshot, j))
            .filter_map(|j| j.partner(object.id))
            .collect();
        if partners.is_empty() {
            return None;
        }
        let in_a_wall = detail == Detail::Coarse
            && partners.iter().any(|id| {
                spatial::get(self.snapshot, *id).is_some_and(|wall| {
                    cleanup::layer_materials_in(self.snapshot, &wall, 0)
                        .iter()
                        .any(|m| same(m, material))
                })
            });
        Some(join_key(if in_a_wall { "wall" } else { material }))
    }

    fn structural_object(&self, object: &Object, detail: Detail) -> Option<SourceObject> {
        let body = crate::structural::body(self.snapshot, object)?;
        // A joined body reads as one with what it is joined to: no line inside one material,
        // and no outline of its own over the cut.
        let join = self.structural_join(object, &body.section.material, detail);
        let category = Category::of_key(&spatial::type_of(self.snapshot, object.id)?)?;
        let tone = match body.section.class {
            crate::profile::Material::Steel | crate::profile::Material::Aluminium => 0.45,
            crate::profile::Material::Timber => 0.7,
            crate::profile::Material::Concrete => 0.55,
        };
        let mut out = SourceObject::new(category.key(), styles(self.scale, self.tone));
        for (k, solid) in body.solids.into_iter().enumerate() {
            out = out.with_part(
                Part::new(u32::try_from(k).unwrap_or(0), Geometry::Solid(solid))
                    .with_fill(Some(CutFill::solid(gray(tone))))
                    .with_join(join),
            );
        }
        // A leaning column shows its cut and a line from its foot to its head.
        let outlines = if join.is_some() || body.path.len() == 2 {
            0
        } else {
            600
        };
        for (k, outline) in body.outlines.iter().enumerate().take(outlines) {
            if let Some(c) = curve(outline, true) {
                let key = AREA_KEY + u32::try_from(k).unwrap_or(0);
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, key));
            }
        }
        for (k, line) in body.lines.iter().enumerate() {
            if let Some(c) = curve(line, false) {
                let key = AREA_KEY + 10_000 + u32::try_from(k).unwrap_or(0);
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Overhead, key));
            }
        }
        Some(out)
    }

    /// The marker of a section or elevation in plan: a section's line with a triangle at each end
    /// pointing the way it looks, an elevation's circle with a triangle pointing at the building.
    /// Its size is fixed on the sheet.
    fn marker_object(&self, object: &Object) -> Option<SourceObject> {
        use crate::model_view::{ModelView, ViewKind};
        let view = ModelView::from_values(&object.values)?;
        let mut path = view.path();
        let look = view.looking();
        let size = 0.004 * self.scale;
        // The heads of a line that leaves the crop stand at its border.
        let own = self.view.and_then(|v| spatial::get(self.snapshot, v));
        if view.kind == ViewKind::Section
            && let Some(crop) = own.and_then(|v| crate::crop::of(&v.values))
        {
            path = kept_inside(&path, &crop.corners(), size * 1.7);
        }
        let (a, b) = (*path.first()?, *path.last()?);
        let mut out = SourceObject::new(MARKER_CATEGORY, styles(self.scale, self.tone));
        let triangle = |at: [f64; 2]| {
            let side = [look[1] * size * 0.6, -look[0] * size * 0.6];
            let tip = [at[0] + look[0] * size * 1.6, at[1] + look[1] * size * 1.6];
            vec![
                [at[0] + side[0], at[1] + side[1]],
                tip,
                [at[0] - side[0], at[1] - side[1]],
            ]
        };
        let mut symbols: Vec<(Vec<[f64; 2]>, bool)> = Vec::new();
        match view.kind {
            ViewKind::Section => {
                symbols.push((path, false));
                symbols.push((triangle(a), true));
                symbols.push((triangle(b), true));
            }
            _ => {
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let circle: Vec<[f64; 2]> = (0..24)
                    .map(|k| {
                        let t = f64::from(k) * std::f64::consts::TAU / 24.0;
                        [mid[0] + size * t.cos(), mid[1] + size * t.sin()]
                    })
                    .collect();
                symbols.push((circle, true));
                symbols.push((triangle(mid), true));
            }
        }
        for (k, (points, closed)) in symbols.into_iter().enumerate() {
            if let Some(c) = curve(&points, closed) {
                let key = if k == 0 {
                    AREA_KEY
                } else {
                    1 + u32::try_from(k).unwrap_or(0)
                };
                out = out.with_symbol(Symbol::new(c, VisibilityClass::Visible, key));
            }
        }
        Some(out)
    }
}

/// The part of `path` inside the box around `corners`, `margin` away from its border.
fn kept_inside(path: &[[f64; 2]], corners: &[[f64; 2]], margin: f64) -> Vec<[f64; 2]> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in corners {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] + margin);
            hi[k] = hi[k].max(p[k] - margin);
        }
    }
    let mut out: Vec<[f64; 2]> = Vec::new();
    for ends in path.windows(2) {
        let (a, d) = (ends[0], [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]]);
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        for k in 0..2 {
            if d[k].abs() <= f64::EPSILON {
                if a[k] < lo[k] || a[k] > hi[k] {
                    to = -1.0;
                }
                continue;
            }
            let (s, t) = ((lo[k] - a[k]) / d[k], (hi[k] - a[k]) / d[k]);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        if from >= to {
            continue;
        }
        let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
        if out.last() != Some(&at(from)) {
            out.push(at(from));
        }
        out.push(at(to));
    }
    out
}

/// `object` with its cut regions kept apart from those of elements drawn differently because of
/// their phase: a new wall does not merge into an existing one of the same material.
fn apart(mut object: SourceObject, display: Option<&Display>) -> SourceObject {
    let mark = match display {
        Some(Display::Halftone) => 0x9e37_79b9_7f4a_7c15,
        Some(Display::Dashed) => 0xc2b2_ae3d_27d4_eb4f,
        _ => return object,
    };
    for part in &mut object.parts {
        part.join = part.join.map(|k| k ^ mark);
    }
    object
}

/// The display of every element of `ids` that the phase of `view` changes.
fn phased(snapshot: &Snapshot, view: &Object, ids: Vec<ObjectId>) -> BTreeMap<ObjectId, Display> {
    let Some(phasing) = Phasing::of_view(snapshot, view) else {
        return BTreeMap::new();
    };
    ids.into_iter()
        .map(|id| (id, phasing.display(snapshot, id)))
        .filter(|(_, d)| *d != Display::Normal)
        .collect()
}

/// Lays the phase displays over `def`: hidden elements, lighter existing ones, demolished ones
/// without fill (their lines are dashed by [`dash`]).
fn phase_overrides(def: &mut ViewDef, phased: &BTreeMap<ObjectId, Display>) {
    for (id, display) in phased {
        let over = def.overrides.by_object.entry(*id).or_default();
        match display {
            Display::Hidden => over.visible = Some(false),
            Display::Halftone => over.halftone = Some(true),
            Display::Dashed => over.fill = Some(None),
            Display::Normal => {}
        }
    }
}

/// Puts the lines of demolished elements in the overhead class, which every output dashes.
fn dash(result: &mut ViewResult, phased: &BTreeMap<ObjectId, Display>) {
    for link in &mut result.links {
        if phased.get(&link.source) == Some(&Display::Dashed) {
            link.class = VisibilityClass::Overhead;
        }
    }
}

/// `object` without its parts above the cut when the cut crosses one of its parts: an element
/// that is cut shows its section, not overhead copies of its own upper bands (the wall above a
/// door head, the head of a door frame).
fn without_own_overhead(mut object: SourceObject, cut: f64) -> SourceObject {
    let span = |part: &Part| match &part.geometry {
        Geometry::Solid(solid) => {
            let b = solid.bounding_box();
            Some((b.min().z, b.max().z))
        }
        _ => None,
    };
    // The test of `arc-view`: a part is cut when it starts below the cut and reaches it.
    let cut_through = object
        .parts
        .iter()
        .filter_map(span)
        .any(|(lo, hi)| lo < cut && hi >= cut);
    if cut_through {
        object
            .parts
            .retain(|p| span(p).is_none_or(|(lo, _)| lo < cut));
    }
    object
}

// ----- building and caching ---------------------------------------------------------------------

static FLOORS: Store<ViewResult> = Mutex::new(Vec::new());
static SHEETS: Store<ViewResult> = Mutex::new(Vec::new());
static GEOMETRY: Store<ViewResult> = Mutex::new(Vec::new());
static NOTES: Store<ViewResult> = Mutex::new(Vec::new());

/// What a pass reads: every object of the kinds it draws or derives them from, and the levels and
/// storeys. The geometry reads walls, inserts, floors, roofs, ceilings, stairs, shafts, openings
/// and every element type; the notes read rooms, walls and wall types (which walls bound rooms).
/// A rename of a room, or an edit of anything else, leaves the other pass's inputs alone.
fn deps(snapshot: &Snapshot, view: &Arc<Object>, pass: Pass) -> Deps {
    let mut deps: Deps = vec![Arc::clone(view)];
    deps.extend(crate::crop::parent(snapshot, view));
    deps.extend(crate::crop::children(snapshot, view.id, false));
    deps.extend(spatial::objects(snapshot, LEVEL));
    deps.extend(spatial::objects(snapshot, STOREY));
    let keys: &[&str] = match pass {
        Pass::Sheets => &[crate::types::UNDERLAY, crate::types::PHASE],
        // The room outlines follow the walls that bound rooms, by their types.
        Pass::Notes => &[
            ROOM,
            AREA,
            crate::types::AREA_SCHEME,
            SEPARATION,
            WALL,
            crate::types::WALL_TYPE,
            crate::types::PHASE,
            // Walls modeled in place bound rooms too.
            crate::types::COMPONENT,
            crate::types::FAMILY,
            crate::types::FAMILY_TYPE,
            crate::types::VARIABLE,
        ],
        Pass::Geometry | Pass::Floors => &[
            WALL,
            DOOR,
            WINDOW,
            WALL_OPENING,
            FLOOR,
            ROOF,
            CEILING,
            STAIR,
            RAMP,
            RAILING,
            ROOF_EXTRUSION,
            crate::types::COLUMN,
            crate::types::BEAM,
            crate::types::FOUNDATION,
            crate::types::BEAM_SYSTEM,
            crate::types::TRUSS,
            crate::types::REBAR,
            crate::types::CONNECTION,
            crate::types::SECTION_TYPE,
            crate::types::BODY_JOIN,
            crate::types::BODY_CUT,
            // The painted regions of a wall's faces show in sections and elevations.
            crate::types::FACE_REGION,
            SHAFT,
            ELEVATOR,
            SEPARATION,
            crate::types::MASS,
            TERRAIN,
            PAD,
            PROPERTY_LINE,
            SITE_REGION,
            LINK,
            FOREIGN_ELEMENT,
            VERTICAL_OPENING,
            MODEL_VIEW,
            crate::types::RUN,
            crate::types::SYSTEM,
            crate::types::CIRCUIT,
            crate::types::PHASE,
            crate::types::COMPONENT,
            crate::types::FAMILY,
            crate::types::FAMILY_TYPE,
            crate::types::VARIABLE,
            crate::types::MATERIAL,
            crate::types::WORK_PLANE,
        ],
    };
    for key in keys {
        deps.extend(spatial::objects(snapshot, key));
    }
    deps.extend(crate::graphics::dependencies(snapshot));
    if pass == Pass::Geometry {
        // The tiles on the walls show in sections and elevations.
        deps.extend(
            spatial::objects(snapshot, ROOM)
                .into_iter()
                .filter(|r| crate::tiling::of(r).walls.is_some()),
        );
    }
    if !matches!(pass, Pass::Notes | Pass::Sheets) {
        deps.extend(
            crate::annotation::plan_regions(snapshot, view.id)
                .into_iter()
                .filter_map(|r| spatial::get(snapshot, r.id)),
        );
        // The place of the project turns the shadows, and the rooms carry the colors: read only by
        // a view that shows them, so renaming either leaves the drawing of the others.
        if crate::sun::of_view(snapshot, view.id).is_some() {
            deps.extend(spatial::objects(snapshot, crate::types::PROJECT));
        }
        if crate::color_scheme::of_view(snapshot, view.id).is_some() {
            for key in [ROOM, crate::types::PARAMETER, crate::types::PROJECT] {
                deps.extend(spatial::objects(snapshot, key));
            }
        }
        for key in crate::types::TYPE_KEYS {
            deps.extend(spatial::objects(snapshot, key));
        }
    }
    deps
}

/// The color of a revealed hidden element.
const REVEALED: [u8; 4] = [200, 0, 200, 255];

fn hide() -> GraphicOverride {
    let mut o = GraphicOverride::default();
    o.visible = Some(false);
    o
}

fn faint() -> GraphicOverride {
    let mut o = GraphicOverride::default();
    o.halftone = Some(true);
    o
}

/// Hides the structural categories the settings of the view record `view` turn off.
fn hide_structure(def: &mut ViewDef, view_type: &str, view: &Object) {
    for category in Category::STRUCTURAL {
        if category.hidden_by_setting(view_type, &view.values) {
            def.overrides
                .by_category
                .insert(category.key().to_owned(), hide());
        }
    }
}

/// The tests of what covers what in one drawing: a site of several blocks from above takes some
/// times the default of `arc-view`, and past the bound the drawing would be empty.
const MAX_OCCLUSION_TESTS: u64 = 1_000_000_000;

fn definition(
    settings: &PlanView,
    range: (f64, f64, Option<f64>),
    halftone: bool,
    filtered: &[ObjectId],
) -> ViewDef {
    let (bottom, cut, top) = range;
    let mut def = ViewDef::plan(PlanRange::new(cut, bottom, top));
    def.scale = settings.scale;
    def.limits.max_occlusion_tests = MAX_OCCLUSION_TESTS;
    def.detail = match settings.detail {
        Detail::Coarse => DetailLevel::Coarse,
        Detail::Medium => DetailLevel::Medium,
        Detail::Fine => DetailLevel::Fine,
    };
    for category in Category::ALL {
        if !settings.shows(category) {
            def.overrides
                .by_category
                .insert(category.key().to_owned(), hide());
        } else if halftone {
            def.overrides
                .by_category
                .insert(category.key().to_owned(), faint());
        }
    }
    for id in settings.hidden.iter().chain(filtered) {
        def.overrides.by_object.insert(*id, hide());
    }
    def
}

/// `build_view`, with a failure as the result's one diagnostic, on the view `view`: the drawing is
/// empty and says why.
fn build_or_report(
    view: ObjectId,
    def: &ViewDef,
    source: &impl ViewSource,
    cancel: &Cancel,
) -> ViewResult {
    build_view(def, source, &Tolerance::DEFAULT, cancel).unwrap_or_else(|error| {
        let mut failed = ViewResult::default();
        failed.diagnostics.push(arc_view::Diagnostic {
            object: view,
            error,
        });
        failed
    })
}

/// A plan region of a view: the part of the view it covers and the range it is drawn with.
struct Zone {
    crop: Region,
    range: (f64, f64, Option<f64>),
    rules: Option<(f64, f64)>,
}

/// The plan regions of `view` (a dependent view has those of its parent), each without what an
/// earlier one covers, and the crop of the rest of the view. The outer `None` stands for a view
/// without regions, the inner one for a view its regions cover whole.
fn zones(
    snapshot: &Snapshot,
    view: &Object,
    settings: &PlanView,
    (storey, level, above): (ObjectId, f64, Option<f64>),
) -> Option<(Option<Region>, Vec<Zone>)> {
    use arc_geom::{BooleanOp, boolean};
    let regions = crate::annotation::plan_regions(snapshot, view.id);
    if regions.is_empty() {
        return None;
    }
    let far = VERTICAL_REACH;
    let mut rest = Some(
        match crate::crop::of(&view.values).and_then(|c| c.region()) {
            Some(crop) => crop,
            None => arc_view::crop_rectangle(
                arc_base::math::Point2::new(-far, -far),
                arc_base::math::Point2::new(far, far),
                &Tolerance::DEFAULT,
            )
            .ok()?,
        },
    );
    let mut out = Vec::new();
    for region in regions {
        let Some(left) = &rest else { break };
        let part = |op| {
            boolean(
                left,
                &region.area,
                op,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            )
        };
        // A region that cannot be cut out leaves the view as it is.
        let (Ok(inside), Ok(outside)) =
            (part(BooleanOp::Intersection), part(BooleanOp::Difference))
        else {
            continue;
        };
        if let Some(crop) = inside {
            let shown = crate::crop::effective(snapshot, view);
            let (range, rules) = if plan_range::is_set(&shown) {
                let mut planes = plan_range::bounds(&shown, settings);
                if let Some(below) = region.below {
                    let under = plan_range::Bound {
                        anchor: plan_range::Anchor::Associated,
                        offset: region.cut - below,
                    };
                    [planes[1], planes[2]] = [under, under];
                }
                drawn_range(snapshot, storey, (region.cut, planes), settings.overhead)
            } else {
                let mut own = settings.clone();
                own.cut = region.cut;
                if let Some(below) = region.below {
                    (own.bottom, own.depth) = (region.cut - below, region.cut - below);
                }
                (own.range(level, above), None)
            };
            out.push(Zone { crop, range, rules });
        }
        rest = outside;
    }
    Some((rest, out))
}

fn pass_result(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    (pass, sources): (Pass, &[(Option<Region>, PlanSource<'_>)]),
    (settings, filter): (&PlanView, &Filter),
    cancel: &Cancel,
) -> Option<Arc<ViewResult>> {
    let store = match pass {
        Pass::Floors => &FLOORS,
        Pass::Sheets => &SHEETS,
        Pass::Geometry => &GEOMETRY,
        Pass::Notes => &NOTES,
    };
    let key = filter.key();
    let make = |crop: &Option<Region>, source: &PlanSource<'_>| {
        draw_pass(
            snapshot,
            view,
            (pass, source, crop.clone()),
            (settings, filter),
            cancel,
        )
    };
    // One filter per view is kept: the one the view is shown with.
    cleanup::keep_only(store, view.id, key);
    // The definition is the view record, which is among the dependencies, and the filter, which
    // is the key.
    let stored = cached(store, view.id, key, deps(snapshot, view, pass), || {
        let mut whole = ViewResult::default();
        for (crop, source) in sources {
            append(&mut whole, make(crop, source));
        }
        if pass != Pass::Sheets {
            crate::linework::apply(&mut whole, &crate::linework::of_view(snapshot, view));
        }
        whole
    });
    if cancel.is_cancelled() {
        // A cancelled build is no result: it is not kept.
        cleanup::forget(store, view.id, key);
        return None;
    }
    Some(stored)
}

/// What one pass draws of `source` inside `crop`.
fn draw_pass(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    (pass, source, crop): (Pass, &PlanSource<'_>, Option<Region>),
    (settings, filter): (&PlanView, &Filter),
    cancel: &Cancel,
) -> ViewResult {
    let filtered: Vec<ObjectId> = if filter.is_empty() {
        Vec::new()
    } else {
        source
            .ids()
            .into_iter()
            .filter(|id| !filter.shows(*id))
            .collect()
    };
    let mut def = definition(
        settings,
        (source.bottom, source.cut, source.top),
        false,
        &filtered,
    );
    def.crop = crop;
    let shown = crate::crop::effective(snapshot, view);
    filter.color(&mut def.overrides);
    crate::graphics::apply(snapshot, Some(&shown), || source.ids(), &mut def.overrides);
    phase_overrides(&mut def, &source.phased);
    hide_structure(&mut def, crate::types::PLAN_VIEW, view);
    apply_discipline(&mut def, snapshot, view.id);
    if let Some(temporary) = &filter.reveal {
        for id in settings.hidden.iter().chain(temporary) {
            let over = def.overrides.by_object.entry(*id).or_default();
            over.visible = None;
            over.color = Some(ColorValue {
                rgba: Color::from_srgb8(REVEALED),
                source: None,
            });
        }
    }
    let tinted = Tinted {
        source,
        colors: &filter.colors,
    };
    let mut result = build_or_report(view.id, &def, &tinted, cancel);
    if source.rules.is_some() {
        // What a set range keeps above the cut is seen from above, not an overhead outline.
        for link in &mut result.links {
            if link.class == VisibilityClass::Overhead {
                link.class = VisibilityClass::Visible;
            }
        }
    }
    dash(&mut result, &source.phased);
    if pass == Pass::Sheets {
        crate::underlay::fill(snapshot, &mut result);
        let hidden = |o: Option<&GraphicOverride>| o.is_some_and(|o| o.visible == Some(false));
        let over = &def.overrides;
        if !hidden(over.by_category.get("underlay")) {
            let ids = source.ids().into_iter();
            let ids = ids.filter(|id| {
                filtered.binary_search(id).is_err() && !hidden(over.by_object.get(id))
            });
            crate::underlay::pictures(snapshot, ids, def.crop.as_ref(), &mut result);
        }
    }
    result
}

/// A range as `(lowest, cut, top)` and, when it was set plane by plane, its bottom and depth.
type Drawn = ((f64, f64, Option<f64>), Option<(f64, f64)>);

/// What is drawn of the range with the cut `cut` above the level and the `planes`.
fn drawn_range(
    snapshot: &Snapshot,
    storey: ObjectId,
    (cut, planes): (f64, [plan_range::Bound; 3]),
    overhead: bool,
) -> Drawn {
    let set = plan_range::Range::of(snapshot, storey, cut, planes);
    let lowest = set
        .depth
        .min(set.bottom - plan_range::FLOOR_REACH)
        .min(set.cut - crate::view::MIN_BAND);
    let top = set.top.max(set.cut + crate::view::MIN_BAND);
    (
        (lowest, set.cut, Some(top).filter(|_| overhead)),
        Some((set.bottom, set.depth)),
    )
}

/// The other storeys a set range reaches into, with their elevations.
fn reached(
    snapshot: &Snapshot,
    storey: ObjectId,
    level: f64,
    ((lowest, _, top), rules): Drawn,
) -> Vec<(ObjectId, f64)> {
    let Some((bottom, depth)) = rules else {
        return Vec::new();
    };
    let top = top.unwrap_or(lowest);
    let storeys = spatial::get(snapshot, storey)
        .and_then(|s| s.header.owner)
        .map(|building| spatial::storeys(snapshot, building))
        .unwrap_or_default();
    storeys
        .iter()
        .enumerate()
        .filter(|(_, s)| s.storey.id != storey)
        .filter(|(k, s)| {
            if s.elevation() < level {
                // Up to the next level there may be a roof or a terrace above the depth.
                let next = storeys.get(k + 1).map_or(level, |n| n.elevation());
                depth.min(bottom) < next - crate::view::MIN_BAND - 1.0e-6
            } else {
                top > s.elevation() + crate::view::MIN_BAND
            }
        })
        .map(|(_, s)| (s.storey.id, s.elevation()))
        .collect()
}

/// What of `crop` (everything when `None`) the floors of `storey` leave open: what lies below the
/// storey shows only there. `None` when they cover it all.
fn uncovered(snapshot: &Snapshot, storey: ObjectId, crop: Option<Region>) -> Option<Region> {
    let far = VERTICAL_REACH;
    let mut left = match crop {
        Some(crop) => crop,
        None => arc_view::crop_rectangle(
            arc_base::math::Point2::new(-far, -far),
            arc_base::math::Point2::new(far, far),
            &Tolerance::DEFAULT,
        )
        .ok()?,
    };
    for floor in spatial::children(snapshot, FLOOR, storey) {
        let Some(area) =
            crate::floor::Derived::of(snapshot, &floor).and_then(|d| d.boundary.region().ok())
        else {
            continue;
        };
        // A floor that cannot be cut out leaves the view as it is.
        if let Ok(outside) = arc_geom::boolean(
            &left,
            &area,
            arc_geom::BooleanOp::Difference,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        ) {
            left = outside?;
        }
    }
    Some(left)
}

/// The drawing of the plan view record `view` with the temporary `filter` laid over it: both
/// passes, rebuilt only when what they read or the filter changed. `None` when the record or its
/// storey cannot be read or the build was cancelled. A build that fails gives an empty pass whose
/// diagnostic says why ([`Built::diagnostics`]).
#[allow(
    clippy::too_many_lines,
    reason = "one source per pass, range and storey"
)]
#[must_use]
pub fn build(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    filter: &Filter,
    cancel: &Cancel,
) -> Option<Arc<Built>> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view.id) {
        let built = build(&seen, view, filter, cancel)?;
        return Some(Arc::new(Built {
            source_revision: snapshot.revision(),
            ..(*built).clone()
        }));
    }
    let settings = crate::view::settings_of(snapshot, view)?;
    let (storey, level, above) = crate::view::levels_of(snapshot, view)?;
    // A dependent view shows its parent's range.
    let shown = crate::crop::effective(snapshot, view);
    let drawn_as = if plan_range::is_set(&shown) {
        let planes = plan_range::bounds(&shown, &settings);
        drawn_range(snapshot, storey, (settings.cut, planes), settings.overhead)
    } else {
        (settings.range(level, above), None)
    };
    let range = drawn_as.0;
    let others = reached(snapshot, storey, level, drawn_as);
    let level_id = spatial::get(snapshot, storey)
        .and_then(|s| spatial::level_of(snapshot, &s))
        .map(|l| l.id);
    let source = |pass, range: (f64, f64, Option<f64>)| PlanSource {
        snapshot,
        storey,
        level,
        level_id,
        bottom: range.0,
        cut: range.1,
        top: range.2,
        scale: settings.scale,
        tone: 1.0,
        rules: None,
        pass,
        rooms: std::cell::OnceCell::new(),
        materials: std::cell::OnceCell::new(),
        scheme: crate::area::of_view(snapshot, view.id),
        areas: std::cell::OnceCell::new(),
        sun: crate::sun::of_view(snapshot, view.id)
            .and_then(|sun| crate::sun::throw(snapshot, &sun)),
        colors: crate::color_scheme::of_view(snapshot, view.id)
            .map(|scheme| crate::color_scheme::legend(snapshot, storey, &scheme, '.'))
            .unwrap_or_default()
            .into_iter()
            .flat_map(|e| e.rooms.into_iter().map(move |id| (id, e.color)))
            .collect(),
        phased: BTreeMap::new(),
        view: Some(view.id),
        signs: std::cell::OnceCell::new(),
    };
    let source = |pass, (range, rules): Drawn| {
        let mut made = source(pass, range);
        made.rules = rules;
        made.phased = phased(
            snapshot,
            &crate::crop::effective(snapshot, view),
            made.ids(),
        );
        made
    };
    let zones = zones(snapshot, view, &settings, (storey, level, above));
    let drawn = |pass| {
        let mut sources: Vec<(Option<Region>, PlanSource<'_>)> = match &zones {
            // Only the model is cut: images and notes lie in the plan.
            Some((rest, zones)) if matches!(pass, Pass::Floors | Pass::Geometry) => rest
                .iter()
                .map(|crop| (crop, drawn_as))
                .chain(zones.iter().map(|z| (&z.crop, (z.range, z.rules))))
                .map(|(crop, drawn)| (Some(crop.clone()), source(pass, drawn)))
                .collect(),
            _ => vec![(
                crate::crop::of(&view.values).and_then(|c| c.region()),
                source(pass, drawn_as),
            )],
        };
        if matches!(pass, Pass::Floors | Pass::Geometry) {
            for (other, at) in &others {
                let mut crop = crate::crop::of(&view.values).and_then(|c| c.region());
                if *at < level {
                    let Some(open) = uncovered(snapshot, storey, crop) else {
                        continue;
                    };
                    crop = Some(open);
                }
                let mut made = source(pass, drawn_as);
                made.storey = *other;
                made.level = *at;
                made.level_id = spatial::get(snapshot, *other)
                    .and_then(|s| spatial::level_of(snapshot, &s))
                    .map(|l| l.id);
                made.view = None;
                made.phased = phased(snapshot, &shown, made.ids());
                sources.push((crop, made));
            }
        }
        pass_result(
            snapshot,
            view,
            (pass, &sources),
            (&settings, filter),
            cancel,
        )
    };
    let floors = drawn(Pass::Floors)?;
    let sheets = drawn(Pass::Sheets)?;
    let geometry = drawn(Pass::Geometry)?;
    let notes = drawn(Pass::Notes)?;
    Some(Arc::new(Built {
        source_revision: snapshot.revision(),
        storey,
        level,
        range,
        scale: settings.scale,
        floors,
        sheets,
        geometry,
        notes,
    }))
}

/// The solids of every element of every storey as a plan draws them, at their place, for
/// picking a face.
#[must_use]
pub fn element_solids(snapshot: &Snapshot) -> Vec<(ObjectId, arc_geom::Polyhedron)> {
    let mut out = Vec::new();
    let def = ViewDef::plan(PlanRange::new(VERTICAL_REACH, -VERTICAL_REACH, None));
    for building in spatial::buildings(snapshot) {
        for storey in spatial::storeys(snapshot, building.id) {
            let source = PlanSource {
                snapshot,
                storey: storey.storey.id,
                level: storey.elevation(),
                level_id: storey.level.as_ref().map(|l| l.id),
                bottom: -VERTICAL_REACH,
                cut: VERTICAL_REACH,
                top: None,
                rules: None,
                scale: crate::view::DEFAULT_SCALE,
                tone: 1.0,
                pass: Pass::Geometry,
                rooms: std::cell::OnceCell::new(),
                materials: std::cell::OnceCell::new(),
                scheme: None,
                areas: std::cell::OnceCell::new(),
                sun: None,
                colors: BTreeMap::new(),
                phased: BTreeMap::new(),
                view: None,
                signs: std::cell::OnceCell::new(),
            };
            for id in source.ids() {
                // A plan draws a slab flat; its slope is in the solid the 3D view shows.
                if spatial::type_of(snapshot, id).as_deref() == Some(FLOOR)
                    && let Some(Ok(solid)) =
                        spatial::get(snapshot, id).and_then(|o| cleanup::floor_solid(snapshot, &o))
                {
                    out.push((id, solid));
                    continue;
                }
                let parts = source.made(id, &def).map(|o| o.parts).unwrap_or_default();
                out.extend(parts.into_iter().filter_map(|p| match p.geometry {
                    Geometry::Solid(solid) => Some((id, solid)),
                    _ => None,
                }));
            }
        }
    }
    out
}

static UNDER: Store<ViewResult> = Mutex::new(Vec::new());

/// The underlay of the plan view `view`, drawn faint: the storeys of its settings
/// ([`plan_range::underlay`]), else the storey below, each through its own default range.
/// Looking up shows ceilings in place of floors. `None` when there is no such storey or the build
/// was cancelled.
#[must_use]
pub fn underlay(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    cancel: &Cancel,
) -> Option<Arc<ViewResult>> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view.id) {
        return underlay(&seen, view, cancel);
    }
    let settings = crate::view::settings_of(snapshot, view)?;
    let (storey, ..) = crate::view::levels_of(snapshot, view)?;
    let shown = crate::crop::effective(snapshot, view);
    let (storeys, up) = plan_range::underlay(snapshot, &shown, storey);
    if storeys.is_empty() {
        return None;
    }
    let mut own = PlanView::new("underlay");
    for (shows, category) in own.shown.iter_mut().zip(Category::ALL) {
        match category {
            Category::Ceiling => *shows = up,
            Category::Floor => *shows = !up,
            _ => {}
        }
    }
    let mut keep = deps(snapshot, view, Pass::Geometry);
    keep.extend(storeys.iter().filter_map(|s| spatial::get(snapshot, *s)));
    let stored = cached(&UNDER, view.id, 1, keep, || {
        let mut whole = ViewResult::default();
        for below in &storeys {
            let Some(object) = spatial::get(snapshot, *below) else {
                continue;
            };
            let at = spatial::storey_elevation(snapshot, &object);
            let above = spatial::level_above(snapshot, &object)
                .and_then(|l| crate::types::meters(&l.values, crate::types::level::ELEVATION));
            let range = own.range(at, above);
            let mut def = definition(&own, range, true, &[]);
            let mut source = PlanSource {
                snapshot,
                storey: *below,
                level: at,
                level_id: spatial::level_of(snapshot, &object).map(|l| l.id),
                bottom: range.0,
                cut: range.1,
                top: range.2,
                rules: None,
                scale: settings.scale,
                tone: 0.7,
                pass: Pass::Geometry,
                rooms: std::cell::OnceCell::new(),
                materials: std::cell::OnceCell::new(),
                scheme: None,
                areas: std::cell::OnceCell::new(),
                sun: None,
                colors: BTreeMap::new(),
                phased: BTreeMap::new(),
                view: None,
                signs: std::cell::OnceCell::new(),
            };
            def.crop = crate::crop::of(&view.values).and_then(|c| c.region());
            source.phased = phased(snapshot, &shown, source.ids());
            phase_overrides(&mut def, &source.phased);
            let mut result = build_or_report(view.id, &def, &source, cancel);
            dash(&mut result, &source.phased);
            append(&mut whole, result);
        }
        whole
    });
    if cancel.is_cancelled() {
        cleanup::forget(&UNDER, view.id, 1);
        return None;
    }
    Some(stored)
}

// ----- sections and elevations ----------------------------------------------------------------

/// The storey `id` stands on: its owner, or its owner's owner (a door's wall, an opening's floor).
fn storey_of_element(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    let mut at = spatial::get(snapshot, id)?.header.owner?;
    for _ in 0..4 {
        if spatial::type_of(snapshot, at).as_deref() == Some(STOREY) {
            return Some(at);
        }
        at = spatial::get(snapshot, at)?.header.owner?;
    }
    None
}

/// The objects of buildings in a vertical drawing: what the plan views of its storeys draw, but
/// with the solids only (the plan symbols are drawn in plan coordinates and have no place in a
/// vertical frame), every part of an element (none is dropped above a cut) and no rooms.
struct VerticalSource<'a> {
    snapshot: &'a Snapshot,
    buildings: Vec<ObjectId>,
    scale: f64,
    materials: std::cell::OnceCell<Arc<Library>>,
    /// The elements the view's phase draws differently.
    phased: BTreeMap<ObjectId, Display>,
    /// Whether ducts, pipes and trays are drawn: in the views of a set of elements.
    ///
    /// shortcut: the views of the whole building leave them out, as their hidden lines would cost
    /// much and hide the architecture; draw them there once a view can ask for them.
    runs: bool,
}

impl VerticalSource<'_> {
    fn storey_source(&self, storey: ObjectId) -> Option<PlanSource<'_>> {
        let object = spatial::get(self.snapshot, storey)?;
        let level = spatial::storey_elevation(self.snapshot, &object);
        Some(PlanSource {
            snapshot: self.snapshot,
            storey,
            level,
            level_id: spatial::level_of(self.snapshot, &object).map(|l| l.id),
            bottom: level - 1.0,
            cut: level + crate::view::DEFAULT_CUT,
            top: Some(level + crate::view::DEFAULT_TOP),
            scale: self.scale,
            tone: 1.0,
            rules: None,
            pass: Pass::Geometry,
            rooms: std::cell::OnceCell::new(),
            materials: std::cell::OnceCell::from(Arc::clone(
                self.materials
                    .get_or_init(|| Arc::new(Library::of(self.snapshot))),
            )),
            scheme: None,
            areas: std::cell::OnceCell::new(),
            sun: None,
            colors: BTreeMap::new(),
            phased: BTreeMap::new(),
            view: None,
            signs: std::cell::OnceCell::new(),
        })
    }

    fn storeys(&self) -> impl Iterator<Item = spatial::StoreyLevel> {
        self.buildings
            .iter()
            .flat_map(|b| spatial::storeys(self.snapshot, *b))
    }

    fn ids(&self) -> Vec<ObjectId> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for entry in self.storeys() {
            let Some(source) = self.storey_source(entry.storey.id) else {
                continue;
            };
            for id in source.ids() {
                if spatial::type_of(self.snapshot, id).as_deref() != Some(MODEL_VIEW)
                    && seen.insert(id)
                {
                    out.push(id);
                }
            }
        }
        out.truncate(MAX_OBJECTS);
        out
    }
}

impl VerticalSource<'_> {
    /// The joints of the materials of the document.
    fn surfaces(&self) -> surface::Surfaces {
        let library = self
            .materials
            .get_or_init(|| Arc::new(Library::of(self.snapshot)));
        surface::Surfaces::of(library, self.scale)
    }

    /// The material on the outside of the roof `id`, whose body is one part.
    fn cover(&self, id: ObjectId) -> Option<String> {
        let object = spatial::get(self.snapshot, id)?;
        matches!(
            spatial::type_of(self.snapshot, id).as_deref(),
            Some(ROOF | ROOF_EXTRUSION)
        )
        .then(|| crate::material::face_material(self.snapshot, TypeKind::Roof, &object.values))
    }
}

/// A section or elevation: the solids of its source with the joints of their materials.
struct Faced<'a> {
    source: &'a VerticalSource<'a>,
    /// `None` at the coarse level of detail.
    surfaces: Option<surface::Surfaces>,
    /// The joints of the tiles on each wall; none at the coarse level of detail.
    tiles: BTreeMap<ObjectId, Vec<crate::tiling::WallJoint>>,
}

impl ViewSource for Faced<'_> {
    fn objects(&self, def: &ViewDef) -> Result<Vec<ObjectId>> {
        self.source.objects(def)
    }

    fn object(&self, id: ObjectId, def: &ViewDef) -> Result<Option<SourceObject>> {
        let mut object = self.source.object(id, def)?;
        if let (Some(object), Some(surfaces)) = (&mut object, &self.surfaces) {
            let cover = self.source.cover(id);
            surfaces.add(&mut object.parts, cover.as_deref(), Some(def.direction));
        }
        if let (Some(object), Some(tiles)) = (&mut object, self.tiles.get(&id)) {
            object.parts.extend(surface::tiles(tiles, def.direction));
        }
        Ok(object)
    }
}

/// A source whose elements colored by a [`Filter`] keep their cut regions apart from those of
/// another color.
struct Tinted<'a, S: ?Sized> {
    source: &'a S,
    colors: &'a BTreeMap<ObjectId, [u8; 4]>,
}

impl<S: ViewSource + ?Sized> ViewSource for Tinted<'_, S> {
    fn objects(&self, def: &ViewDef) -> Result<Vec<ObjectId>> {
        self.source.objects(def)
    }

    fn object(&self, id: ObjectId, def: &ViewDef) -> Result<Option<SourceObject>> {
        let mut object = self.source.object(id, def)?;
        if let (Some(object), Some(rgba)) = (&mut object, self.colors.get(&id)) {
            // Odd, so that no color leaves a key as it is.
            let mark = (u64::from(u32::from_be_bytes(*rgba)) << 1) | 1;
            for part in &mut object.parts {
                part.join = part.join.map(|k| k ^ mark);
            }
        }
        Ok(object)
    }
}

impl ViewSource for VerticalSource<'_> {
    fn objects(&self, _: &ViewDef) -> Result<Vec<ObjectId>> {
        Ok(self.ids())
    }

    fn object(&self, id: ObjectId, def: &ViewDef) -> Result<Option<SourceObject>> {
        // The terrain stands on no storey: a section cuts its solid.
        if spatial::type_of(self.snapshot, id).as_deref() == Some(TERRAIN) {
            return Ok(spatial::get(self.snapshot, id)
                .and_then(|o| crate::topo::solid(self.snapshot, &o).ok())
                .map(|solid| {
                    let earth = SourceObject::new("site", styles(self.scale, 1.0)).with_part(
                        Part::new(0, Geometry::Solid(solid))
                            .with_fill(Some(CutFill::solid(Color::new(0.45, 0.38, 0.3, 1.0)))),
                    );
                    apart(earth, self.phased.get(&id))
                }));
        }
        // A link stands on no storey either.
        let link = spatial::type_of(self.snapshot, id).as_deref() == Some(LINK);
        let storey = storey_of_element(self.snapshot, id).or_else(|| {
            link.then(|| self.storeys().next().map(|s| s.storey.id))
                .flatten()
        });
        let Some(source) = storey.and_then(|s| self.storey_source(s)) else {
            return Ok(None);
        };
        if spatial::type_of(self.snapshot, id).as_deref() == Some(crate::types::RUN) {
            return Ok(self
                .runs
                .then(|| spatial::get(self.snapshot, id))
                .flatten()
                .and_then(|o| crate::run::derived(self.snapshot, &o))
                .and_then(|d| Some((d.run.domain, d.run.solids(d.base).ok()?)))
                .map(|(domain, solids)| {
                    let mut out = SourceObject::new(
                        Category::of_domain(domain).key(),
                        vertical_styles(self.scale),
                    );
                    out.parts = (0..)
                        .zip(solids)
                        .map(|(k, solid)| Part::new(k, Geometry::Solid(solid)))
                        .collect();
                    apart(out, self.phased.get(&id))
                }));
        }
        // Seen from the side, a door or window is its frame and leaf at every level of detail but
        // the coarse one; without them the opening shows the room behind it.
        let fine = (def.detail == DetailLevel::Medium
            && matches!(
                spatial::type_of(self.snapshot, id).as_deref(),
                Some(DOOR | WINDOW)
            ))
        .then(|| {
            let mut fine = def.clone();
            fine.detail = DetailLevel::Fine;
            fine
        });
        Ok(source
            .made(id, fine.as_ref().unwrap_or(def))
            .and_then(|mut o| {
                o.symbols.clear();
                o.styles = vertical_styles(self.scale);
                // A stair is only its lines in plan; a section cuts its steps.
                if spatial::type_of(self.snapshot, id).as_deref() == Some(STAIR)
                    && let Some(placed) = spatial::get(self.snapshot, id)
                        .and_then(|s| crate::stair::Placed::of(self.snapshot, &s))
                    && let Ok(layout) = placed.layout
                    && let Ok(steps) = layout.solids(placed.base)
                {
                    let rails = layout.railing_solids(placed.base).unwrap_or_default();
                    let fill = Some(CutFill::solid(gray(0.55)));
                    o.parts = (0..)
                        .zip(steps)
                        .map(|(k, s)| Part::new(k, Geometry::Solid(s)).with_fill(fill.clone()))
                        .chain(
                            (RAIL_KEY..)
                                .zip(rails)
                                .map(|(k, s)| Part::new(k, Geometry::Solid(s))),
                        )
                        .collect();
                }
                // A railing is only a line in plan; seen from the side it is its solids.
                if spatial::type_of(self.snapshot, id).as_deref() == Some(RAILING)
                    && let Some(solids) = spatial::get(self.snapshot, id)
                        .and_then(|r| crate::railing::Derived::of(self.snapshot, &r).ok())
                        .and_then(|d| d.solids().ok())
                {
                    o.parts = (0..)
                        .zip(solids)
                        .map(|(k, solid)| Part::new(k, Geometry::Solid(solid)))
                        .collect();
                }
                if spatial::type_of(self.snapshot, id).as_deref() == Some(WALL) {
                    lap(&mut o.parts);
                    // The painted regions of its faces stand a little proud of them, so an
                    // elevation has their outlines.
                    if let Some(wall) = spatial::get(self.snapshot, id) {
                        let slabs = crate::face_region::slabs(self.snapshot, &wall);
                        o.parts.extend((FACE_KEY..).zip(slabs).map(|(key, slab)| {
                            Part::new(key, Geometry::Solid(slab.solid))
                                .with_join(Some(join_key(&slab.material)))
                        }));
                    }
                }
                (!o.parts.is_empty()).then(|| apart(o, self.phased.get(&id)))
            }))
    }
}

/// The corners of the solids of the elements `ids` of `building`, in model coordinates; an element
/// without a body has none.
#[must_use]
pub fn corners(snapshot: &Snapshot, building: ObjectId, ids: &[ObjectId]) -> Vec<[f64; 3]> {
    let source = VerticalSource {
        snapshot,
        buildings: vec![building],
        scale: crate::view::DEFAULT_SCALE,
        materials: std::cell::OnceCell::new(),
        phased: BTreeMap::new(),
        runs: true,
    };
    let def = ViewDef::plan(PlanRange::new(1.0, 0.0, Some(2.0)));
    let mut out = Vec::new();
    for object in ids
        .iter()
        .filter_map(|id| source.object(*id, &def).ok().flatten())
    {
        for part in &object.parts {
            match &part.geometry {
                Geometry::Solid(s) => out.extend(s.vertices().iter().map(|p| [p.x, p.y, p.z])),
                Geometry::Mesh(m) => out.extend(m.positions().iter().map(|p| [p.x, p.y, p.z])),
                _ => {}
            }
        }
    }
    out
}

static VERTICAL: Store<ViewResult> = Mutex::new(Vec::new());

/// The definition of the section or elevation `settings`: its frame, the cut at the line, the far
/// clip behind it, nothing in front, the crop to the line and the vertical range, and the
/// visibility of the view. `stretch` is the part of a stepped section drawn: from, to and how far
/// its cut lies beyond the line.
fn vertical_definition(
    settings: &crate::model_view::ModelView,
    filtered: &[ObjectId],
    (from, to, offset): (f64, f64, f64),
) -> Result<ViewDef> {
    let mut def = ViewDef::plan(PlanRange::new(-offset, -settings.depth, None));
    def.crease_angle = CREASE;
    def.direction = settings.direction()?;
    def.scale = settings.scale;
    def.detail = match settings.detail {
        Detail::Coarse => DetailLevel::Coarse,
        Detail::Medium => DetailLevel::Medium,
        Detail::Fine => DetailLevel::Fine,
    };
    let (first, last) = (from <= 0.0, to >= settings.width());
    if settings.crop || !(first && last) {
        // Without a vertical range the crop is the line's length only; without a crop the first
        // and the last stretch run on.
        let far = VERTICAL_REACH;
        let kept = |v: Option<f64>| v.filter(|_| settings.crop);
        let left = if first && !settings.crop { -far } else { from };
        let right = if last && !settings.crop { far } else { to };
        def.crop = Some(arc_view::crop_rectangle(
            arc_base::math::Point2::new(left, kept(settings.bottom).unwrap_or(-far)),
            arc_base::math::Point2::new(right, kept(settings.top).unwrap_or(far)),
            &Tolerance::DEFAULT,
        )?);
    }
    for category in Category::ALL {
        if !settings.shows(category) {
            def.overrides
                .by_category
                .insert(category.key().to_owned(), hide());
        }
    }
    for id in settings.hidden.iter().chain(filtered) {
        def.overrides.by_object.insert(*id, hide());
    }
    Ok(def)
}

/// The crease angle of a section or elevation: 12 degrees. The default of 30 degrees leaves out
/// the hips and valleys of a roof under 25 degrees (the default roof is 15), so a hip roof drew
/// only its eave box and its ridge, detached. Arcs are polygons of 0.01 m chord, whose facets
/// stay below it from a radius of 1.7 m.
const CREASE: f64 = std::f64::consts::PI / 15.0;

/// How far up and down an uncropped vertical range reaches, in meters.
const VERTICAL_REACH: f64 = 10_000.0;

/// The drawing of the section or elevation record `view` with the temporary `filter`, in view
/// coordinates (x along the line from its start, y the elevation): rebuilt only when what it reads
/// or the filter changed. `None` for a record that is not a section or elevation of a building, or
/// a cancelled build; a build that fails gives an empty drawing whose diagnostic says why.
#[must_use]
pub fn build_vertical(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    filter: &Filter,
    cancel: &Cancel,
) -> Option<Arc<ViewResult>> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view.id) {
        return build_vertical(&seen, view, filter, cancel);
    }
    let settings = crate::model_view::effective(snapshot, view)
        .filter(crate::model_view::ModelView::is_drawing)?;
    let building = view.header.owner?;
    let mut source = VerticalSource {
        snapshot,
        buildings: vec![building],
        scale: settings.scale,
        materials: std::cell::OnceCell::new(),
        phased: BTreeMap::new(),
        runs: crate::selection::of_view(snapshot, view.id).is_some(),
    };
    source.phased = phased(snapshot, view, source.ids());
    let key = filter.key();
    cleanup::keep_only(&VERTICAL, view.id, key);
    let stored = cached(
        &VERTICAL,
        view.id,
        key,
        deps(snapshot, view, Pass::Geometry),
        || {
            let filtered: Vec<ObjectId> = if filter.is_empty() {
                Vec::new()
            } else {
                source
                    .ids()
                    .into_iter()
                    .filter(|id| !filter.shows(*id))
                    .collect()
            };
            let mut whole = ViewResult::default();
            let look = crate::view_look::drawn(snapshot, view).filter(|l| !l.plain());
            let faced = Faced {
                source: &source,
                surfaces: (settings.detail != Detail::Coarse).then(|| source.surfaces()),
                tiles: if settings.detail == Detail::Coarse {
                    BTreeMap::new()
                } else {
                    crate::tiling::wall_joints(snapshot, &source.buildings)
                },
            };
            let tinted = Tinted {
                source: &faced,
                colors: &filter.colors,
            };
            for stretch in settings.stretches() {
                let drawn =
                    vertical_definition(&settings, &filtered, stretch).and_then(|mut def| {
                        filter.color(&mut def.overrides);
                        crate::graphics::apply(
                            snapshot,
                            Some(view),
                            || source.ids(),
                            &mut def.overrides,
                        );
                        phase_overrides(&mut def, &source.phased);
                        hide_structure(&mut def, MODEL_VIEW, view);
                        let seen = occluded::seen(&tinted, &def)?;
                        let mut drawn = build_view(&def, &seen, &Tolerance::DEFAULT, cancel)?;
                        if let Some(look) = &look {
                            let surfaces = presentation::Surfaces::of(seen.triangles(), &def);
                            if let Some(surfaces) = surfaces {
                                let sun = toward_sun(snapshot, look, &def);
                                let paper = (view.id, settings.scale);
                                presentation::apply(&mut drawn, &surfaces, look, paper, sun);
                            }
                        }
                        Ok(drawn)
                    });
                append(
                    &mut whole,
                    drawn.unwrap_or_else(|error| failed(view.id, error)),
                );
            }
            dash(&mut whole, &source.phased);
            without_seams(snapshot, &settings, &mut whole);
            surface::soften(&mut whole, settings.scale);
            crate::linework::apply(&mut whole, &crate::linework::of_view(snapshot, view));
            whole
        },
    );
    if cancel.is_cancelled() {
        cleanup::forget(&VERTICAL, view.id, key);
        return None;
    }
    Some(stored)
}

/// The direction to the sun of a drawing in view coordinates.
fn toward_sun(
    snapshot: &Snapshot,
    look: &crate::view_look::Drawn,
    def: &ViewDef,
) -> arc_base::math::Vector3 {
    use arc_base::math::{Point3, Vector3};
    match &look.sun {
        Some(sun) => {
            let north = crate::coordinates::Coordinates::of(snapshot).true_north;
            let toward = Vector3::from(crate::sun::toward(north, sun));
            let origin = Point3::origin();
            def.direction.to_view(origin + toward) - def.direction.to_view(origin)
        }
        None => Vector3::new(-1.0, 1.0, 1.0).normalize(),
    }
}

/// Adds what `part` draws, which lies beside what `whole` draws, to `whole`.
fn append(whole: &mut ViewResult, part: ViewResult) {
    whole.list.primitives.extend(part.list.primitives);
    whole.list.failed.extend(part.list.failed);
    whole.list.problems.extend(part.list.problems);
    whole.links.extend(part.links);
    whole.diagnostics.extend(part.diagnostics);
}

/// The line styles of a section or elevation: what is cut is heavy and what is seen beyond it a
/// full dark line, so the building stands out from its datums, which are lighter than both.
fn vertical_styles(scale: f64) -> ClassStyles {
    let line = |v: f32, w: f64| LineStyle::solid(gray(v)).with_lineweight(Some(weight(w, scale)));
    ClassStyles::default()
        .with(VisibilityClass::Cut, Some(line(1.0, 0.5)))
        .with(VisibilityClass::Beyond, Some(line(1.0, 0.25)))
        .with(VisibilityClass::Overhead, Some(line(0.6, 0.18)))
        .with(VisibilityClass::Visible, Some(line(1.0, 0.25)))
}

/// How far the solids of a wall reach over each other in a section or elevation, in meters.
const LAP: f64 = 1.0e-4;

/// Lets the solids of a wall, which meet at the sill and the head of its openings, reach over each
/// other by a tenth of a millimeter: through the joint of two that only touch, a line lying behind
/// at the same height would show.
fn lap(parts: &mut [Part]) {
    let span = |part: &Part| match &part.geometry {
        Geometry::Solid(solid) => {
            let b = solid.bounding_box();
            Some((b.min().z, b.max().z))
        }
        _ => None,
    };
    let (low, high) = parts
        .iter()
        .filter_map(span)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (a, b)| {
            (lo.min(a), hi.max(b))
        });
    for part in parts {
        let Some((a, b)) = span(part) else { continue };
        let from = if a > low + LAP { a - LAP } else { a };
        let to = if b < high - LAP { b + LAP } else { b };
        if b - a <= LAP || (from >= a && to <= b) {
            continue;
        }
        let k = (to - from) / (b - a);
        let stretch =
            arc_base::math::Transform3::from_matrix_unchecked(arc_base::math::Matrix4::new(
                1.0,
                0.0,
                0.0,
                0.0, //
                0.0,
                1.0,
                0.0,
                0.0, //
                0.0,
                0.0,
                k,
                from - a * k, //
                0.0,
                0.0,
                0.0,
                1.0,
            ));
        if let Geometry::Solid(solid) = &mut part.geometry
            && let Ok(longer) = solid.transformed(&stretch, &Tolerance::DEFAULT, &Limits::DEFAULT)
        {
            *solid = longer;
        }
    }
}

/// Takes away the lines where the bands of heights a wall is built in meet: its solids part at the
/// sill and the head of every opening, and such a line belongs to the drawing only along the
/// opening itself.
fn without_seams(
    snapshot: &Snapshot,
    settings: &crate::model_view::ModelView,
    result: &mut ViewResult,
) {
    use arc_draft::display::Shape;
    const NEAR: f64 = 1.0e-6;
    let (Some((a, b)), width) = (settings.line, settings.width()) else {
        return;
    };
    if width <= 0.0 {
        return;
    }
    let along = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
    // For each wall the elevations of its seams, each with the spans its openings keep.
    #[allow(clippy::type_complexity, reason = "the shape is used once")]
    let mut walls: BTreeMap<ObjectId, Vec<(f64, Vec<(f64, f64)>)>> = BTreeMap::new();
    let mut seams = |id: ObjectId| {
        walls
            .entry(id)
            .or_insert_with(|| wall_seams(snapshot, id, a, along))
            .clone()
    };
    let primitives = std::mem::take(&mut result.list.primitives);
    let links = std::mem::take(&mut result.links);
    for (primitive, link) in primitives.into_iter().zip(links) {
        let level = match &primitive.shape {
            Shape::Stroke { curve, .. } if link.class != VisibilityClass::Cut => {
                let points = flatten(curve);
                match points.as_slice() {
                    [p, q] if (p[1] - q[1]).abs() < NEAR => {
                        Some((p[1], p[0].min(q[0]), p[0].max(q[0])))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let kept = level.and_then(|(z, x0, x1)| {
            seams(link.source)
                .into_iter()
                .find(|(at, _)| (at - z).abs() < 2.0 * LAP)
                .map(|(_, spans)| {
                    spans
                        .into_iter()
                        .map(|(from, to)| (from.max(x0), to.min(x1), z))
                        .filter(|(from, to, _)| to - from > NEAR)
                        .collect::<Vec<_>>()
                })
        });
        let Some(spans) = kept else {
            result.list.primitives.push(primitive);
            result.links.push(link);
            continue;
        };
        for (from, to, z) in spans {
            if let Some(curve) = curve(&[[from, z], [to, z]], false) {
                let mut piece = primitive.clone();
                piece.shape = Shape::Stroke { curve, drawn: None };
                result.list.primitives.push(piece);
                result.links.push(link.clone());
            }
        }
    }
}

/// The elevations at which the solids of the wall `id` part for its openings, each with the
/// spans of those openings along the line from `a` in the direction `along`, joined where they
/// overlap. Empty for anything else than a wall.
fn wall_seams(
    snapshot: &Snapshot,
    id: ObjectId,
    a: [f64; 2],
    along: [f64; 2],
) -> Vec<(f64, Vec<(f64, f64)>)> {
    const NEAR: f64 = 1.0e-6;
    let Some(object) = spatial::get(snapshot, id) else {
        return Vec::new();
    };
    let (Some(wall), Some((base, height))) = (
        crate::wall::Wall::of(snapshot, &object),
        cleanup::wall_range(snapshot, &object),
    ) else {
        return Vec::new();
    };
    // The border of a stacked wall's segments is a line of its own.
    let borders: Vec<f64> = cleanup::stack_ranges_of(snapshot, &object)
        .into_iter()
        .flat_map(|(from, to)| [from, to])
        .collect();
    let mut out: Vec<(f64, Vec<(f64, f64)>)> = Vec::new();
    for insert in crate::insert::openings_of(snapshot, id) {
        let (from, to) = insert.extent();
        let (p, q) = (wall.point_at(from), wall.point_at(to));
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let chord = dx.hypot(dy).max(1.0e-9);
        // The corners of the opening on both faces, as the reveal is seen from an angle.
        let half = wall.thickness;
        let normal = [-dy / chord * half, dx / chord * half];
        let seen = [p, q].into_iter().flat_map(|c| {
            [-1.0, 1.0].map(|side| {
                (c[0] + side * normal[0] - a[0]) * along[0]
                    + (c[1] + side * normal[1] - a[1]) * along[1]
            })
        });
        let (x0, x1) = seen.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        });
        for h in [insert.sill, insert.top()] {
            if h < NEAR || h > height - NEAR || borders.iter().any(|b| (b - h).abs() < NEAR) {
                continue;
            }
            match out.iter_mut().find(|(z, _)| (z - base - h).abs() < NEAR) {
                Some((_, spans)) => spans.push((x0, x1)),
                None => out.push((base + h, vec![(x0, x1)])),
            }
        }
    }
    for (_, spans) in &mut out {
        spans.sort_by(|p, q| p.0.total_cmp(&q.0));
        spans.dedup_by(|next, last| {
            let joins = next.0 <= last.1;
            if joins {
                last.1 = last.1.max(next.1);
            }
            joins
        });
    }
    out
}

fn failed(view: ObjectId, error: arc_base::Error) -> ViewResult {
    let mut failed = ViewResult::default();
    failed.diagnostics.push(arc_view::Diagnostic {
        object: view,
        error,
    });
    failed
}

// ----- picking ----------------------------------------------------------------------------------

fn distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
}

/// The points of a curve, arcs flattened.
#[must_use]
pub fn flatten(c: &Curve2) -> Vec<[f64; 2]> {
    use arc_geom::CurveFlatten;
    c.flatten(CHORD, 0.2, 4096)
        .map(|v| v.iter().map(|p| [p.x, p.y]).collect())
        .unwrap_or_default()
}

fn inside(polygon: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut in_ = false;
    for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            in_ = !in_;
        }
    }
    in_
}

/// What a drawing has under a point: the objects with a line or fill of their own there, and the
/// objects only a joined fill names (a joined fill is one region of several objects, so it cannot
/// say which of them lies under the point).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hits {
    /// Objects whose own primitive lies under the point.
    pub direct: Vec<ObjectId>,
    /// Objects a joined fill under the point was made from.
    pub joined: Vec<ObjectId>,
}

impl Hits {
    /// Every object the drawing has under the point.
    #[must_use]
    pub fn all(&self) -> std::collections::BTreeSet<ObjectId> {
        self.direct.iter().chain(&self.joined).copied().collect()
    }

    /// Orders `stack` (the objects under a point in picking order, from the model) by what the
    /// drawing shows: only objects the drawing has under the point stay, in the order of the
    /// stack; direct hits the stack lacks come after.
    #[must_use]
    pub fn filter(&self, stack: Vec<ObjectId>) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = stack
            .into_iter()
            .filter(|id| self.direct.contains(id) || self.joined.contains(id))
            .collect();
        let extra: Vec<ObjectId> = self
            .direct
            .iter()
            .filter(|id| !out.contains(id))
            .copied()
            .collect();
        out.extend(extra);
        out
    }
}

/// The objects whose drawing lies under `at`: a line within `aperture` meters, a fill or an area
/// symbol containing the point.
#[must_use]
pub fn hits(built: &Built, at: [f64; 2], aperture: f64) -> Hits {
    use arc_draft::display::Shape;
    let mut out = Hits::default();
    let point = arc_base::math::Point2::new(at[0], at[1]);
    // What lies on an underlay is picked before it.
    for result in [&built.floors, &built.geometry, &built.notes, &built.sheets] {
        for (p, link) in result.list.primitives.iter().zip(&result.links) {
            let hit = match &p.shape {
                Shape::Stroke { curve, .. } => {
                    let pts = flatten(curve);
                    if link.sub_key >= AREA_KEY {
                        inside(&pts, at)
                            || pts
                                .iter()
                                .zip(pts.iter().cycle().skip(1))
                                .any(|(a, b)| distance(*a, *b, at) <= aperture)
                    } else {
                        pts.windows(2).any(|w| match (w.first(), w.get(1)) {
                            (Some(a), Some(b)) => distance(*a, *b, at) <= aperture,
                            _ => false,
                        })
                    }
                }
                Shape::Region(region) => region
                    .classify(point, &Tolerance::DEFAULT)
                    .is_ok_and(|c| c != arc_geom::Containment::Outside),
                _ => false,
            };
            if hit {
                if !out.direct.contains(&link.source) {
                    out.direct.push(link.source);
                }
                for (id, _) in &link.joined {
                    if !out.joined.contains(id) {
                        out.joined.push(*id);
                    }
                }
            }
        }
    }
    out
}

/// The objects a rubber band takes of a drawing: with `crossing` every object with a line that
/// passes through the rectangle from `lo` to `hi`, else those whose lines all lie in it. `to` maps
/// the coordinates of the drawing to those of the band. A fill joined from several objects says
/// nothing of any one of them, so only the lines of an object's own count.
#[must_use]
pub fn in_band(
    results: &[&ViewResult],
    to: &dyn Fn([f64; 2]) -> [f64; 2],
    (lo, hi): ([f64; 2], [f64; 2]),
    crossing: bool,
) -> Vec<ObjectId> {
    use arc_draft::display::Shape;
    let mut found: BTreeMap<ObjectId, bool> = BTreeMap::new();
    for result in results {
        for (p, link) in result.list.primitives.iter().zip(&result.links) {
            if !link.joined.is_empty() {
                continue;
            }
            let lines: Vec<Vec<[f64; 2]>> = match &p.shape {
                Shape::Stroke { curve, .. } => vec![flatten(curve)],
                Shape::Region(region) => cleanup::flatten_parts(region)
                    .into_iter()
                    .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes))
                    .map(|mut l| {
                        l.extend(l.first().copied());
                        l
                    })
                    .collect(),
                _ => continue,
            };
            for line in lines.iter().filter(|l| !l.is_empty()) {
                let line: Vec<[f64; 2]> = line.iter().map(|p| to(*p)).collect();
                let taken = band_takes(&line, (lo, hi), crossing);
                let entry = found.entry(link.source).or_insert(!crossing);
                *entry = if crossing {
                    *entry || taken
                } else {
                    *entry && taken
                };
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(id, taken)| taken.then_some(id))
        .collect()
}

/// The end or corner of a line of the drawing `result` nearest to `at`, within `reach`.
#[must_use]
pub fn corner_near(result: &ViewResult, at: [f64; 2], reach: f64) -> Option<[f64; 2]> {
    use arc_draft::display::Shape;
    let far = |p: &[f64; 2]| (p[0] - at[0]).hypot(p[1] - at[1]);
    result
        .list
        .primitives
        .iter()
        .flat_map(|p| match &p.shape {
            Shape::Stroke { curve, .. } => flatten(curve),
            Shape::Region(region) => cleanup::flatten_parts(region)
                .into_iter()
                .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes))
                .flatten()
                .collect(),
            _ => Vec::new(),
        })
        .filter(|p| far(p) <= reach)
        .min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// Whether a band from `lo` to `hi` takes a polyline: touches it when `crossing`, else holds it.
#[must_use]
pub fn band_takes(line: &[[f64; 2]], (lo, hi): ([f64; 2], [f64; 2]), crossing: bool) -> bool {
    let holds = |p: &[f64; 2]| (0..2).all(|i| p[i] >= lo[i] && p[i] <= hi[i]);
    if !crossing {
        return line.iter().all(holds);
    }
    line.iter().any(holds)
        || line.windows(2).any(|w| {
            // The part of the segment within both slabs of the rectangle is not empty.
            let (a, b) = (w[0], w[1]);
            let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
            for i in 0..2 {
                let d = b[i] - a[i];
                if d.abs() < 1.0e-12 {
                    if a[i] < lo[i] || a[i] > hi[i] {
                        return false;
                    }
                } else {
                    let (u, v) = ((lo[i] - a[i]) / d, (hi[i] - a[i]) / d);
                    t0 = t0.max(u.min(v));
                    t1 = t1.min(u.max(v));
                }
            }
            t0 <= t1
        })
}

/// The drawing of `view` with `filter` when it is already built from what the snapshot holds
/// (nothing is built): what an interaction may use without waiting.
#[must_use]
pub fn peek(snapshot: &Snapshot, view: &Arc<Object>, filter: &Filter) -> Option<Arc<Built>> {
    let settings = crate::view::settings_of(snapshot, view)?;
    let (storey, level, above) = crate::view::levels_of(snapshot, view)?;
    let key = filter.key();
    let geometry = cleanup::lookup(
        &GEOMETRY,
        view.id,
        key,
        &deps(snapshot, view, Pass::Geometry),
    )?;
    let floors = cleanup::lookup(&FLOORS, view.id, key, &deps(snapshot, view, Pass::Floors))?;
    let sheets = cleanup::lookup(&SHEETS, view.id, key, &deps(snapshot, view, Pass::Sheets))?;
    let notes = cleanup::lookup(&NOTES, view.id, key, &deps(snapshot, view, Pass::Notes))?;
    Some(Arc::new(Built {
        source_revision: snapshot.revision(),
        storey,
        level,
        range: settings.range(level, above),
        scale: settings.scale,
        floors,
        sheets,
        geometry,
        notes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    #[test]
    fn a_build_that_fails_says_why_instead_of_drawing_nothing() {
        let mut registry = arc_doc::TypeRegistry::new();
        crate::register_types(&mut registry).unwrap_or_default();
        let snapshot = Snapshot::empty(Arc::new(registry));
        let view = ObjectId::from_u128(7);
        let source = PlanSource {
            snapshot: &snapshot,
            storey: ObjectId::from_u128(8),
            level: 0.0,
            level_id: None,
            bottom: -0.01,
            cut: 1.2,
            top: Some(3.0),
            scale: 100.0,
            tone: 1.0,
            rules: None,
            pass: Pass::Geometry,
            rooms: std::cell::OnceCell::new(),
            materials: std::cell::OnceCell::new(),
            scheme: None,
            areas: std::cell::OnceCell::new(),
            sun: None,
            colors: BTreeMap::new(),
            phased: BTreeMap::new(),
            view: None,
            signs: std::cell::OnceCell::new(),
        };
        let mut def = ViewDef::plan(PlanRange::new(1.2, -0.01, Some(3.0)));
        def.scale = f64::NAN;
        let result = build_or_report(view, &def, &source, &Cancel::new());
        assert!(result.list.primitives.is_empty());
        let [diagnostic] = result.diagnostics.as_slice() else {
            panic!("{:?}", result.diagnostics);
        };
        assert_eq!(diagnostic.object, view);
        assert_eq!(diagnostic.error.code(), "view.definition.invalid");
    }
}
