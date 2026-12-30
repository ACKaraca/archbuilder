//! The points of linked scans as they are drawn. The record of a scan holds no points
//! ([`archbuilder_model::link`]): they are read from the scan's file on threads of their own and
//! kept for the session. An extraction that finds a scan not read yet asks for it and draws its
//! frame; when the points are there the controller asks for the extraction again ([`generation`]).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use arc_base::Color;
use arc_base::math::{Matrix4, Point3};
use arc_doc::{Object, Snapshot, Value};
use arc_gpu::{Extraction, LineItem, LinePath, LineStyle, LineWidth, RenderItem};
use archbuilder_io::cloud::{self, Cloud};
use archbuilder_model::link;
use archbuilder_model::plan::Built;
use archbuilder_model::spatial;
use archbuilder_model::types::{LINK, link as field, text};

/// The most scans kept at once; past it the one read first goes.
const MAX_KEPT: usize = 24;
/// The most scans read at once.
const MAX_READING: usize = 2;
/// The width of a point, in pixels.
const POINT: f32 = 2.0;
/// The thickness of the slice of a scan a plan shows, above and below its cut, in meters.
const SLICE: f64 = 0.05;

/// The length and the time of change of a file.
type Stamp = (u64, Option<SystemTime>);

struct Kept {
    path: String,
    mark: String,
    stamp: Stamp,
    /// `None` while it is read, and when it could not be.
    cloud: Option<Arc<Cloud>>,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
/// One read at a time takes one of these, so many scans do not fill the memory while they load.
static TURNS: LazyLock<[Mutex<()>; MAX_READING]> = LazyLock::new(Default::default);
static NEXT_TURN: AtomicUsize = AtomicUsize::new(0);
static READING: AtomicUsize = AtomicUsize::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// A number that changes when the points of a scan have been read.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Whether a scan is being read.
pub fn is_reading() -> bool {
    READING.load(Ordering::Acquire) > 0
}

/// Counts a read, also one that ends early.
struct Reading;

impl Drop for Reading {
    fn drop(&mut self) {
        READING.fetch_sub(1, Ordering::AcqRel);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

/// The points of the scan record `values`; `None` until they are read, and when its file is not
/// there.
fn points(values: &[Option<Value>]) -> Option<Arc<Cloud>> {
    let path = text(values, field::PATH)?;
    let mark = text(values, field::HASH)?;
    let shift = link::scan_shift(values)?;
    // Opening a path of the network sends the user's name to that machine, which the file of a
    // stranger could name: only a scan linked or read again in this session is.
    if path.starts_with(['/', '\\'])
        && path[1..].starts_with(['/', '\\'])
        && !archbuilder_io::link::was_read(path)
    {
        return None;
    }
    let file = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    let stamp = (file.len(), file.modified().ok());
    let mut kept = KEPT.lock().ok()?;
    if let Some(at) = kept.iter().position(|k| k.path == path && k.mark == mark) {
        if kept[at].stamp == stamp {
            return kept[at].cloud.clone();
        }
        kept.remove(at);
    }
    if kept.len() >= MAX_KEPT {
        kept.remove(0);
    }
    kept.push(Kept {
        path: path.to_owned(),
        mark: mark.to_owned(),
        stamp,
        cloud: None,
    });
    drop(kept);
    let (path, mark) = (path.to_owned(), mark.to_owned());
    READING.fetch_add(1, Ordering::AcqRel);
    let reading = Reading;
    // A thread that does not start drops `reading`; the scan then shows its frame.
    let _ = std::thread::Builder::new()
        .name("scan".to_owned())
        .spawn(move || {
            let _reading = reading;
            let turn = NEXT_TURN.fetch_add(1, Ordering::Relaxed) % MAX_READING;
            let _turn = TURNS.get(turn).map(Mutex::lock);
            let extension = Path::new(&path)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let cloud = std::fs::File::open(&path).ok().and_then(|file| {
                let mut go_on = || Ok(());
                cloud::read(file, &extension, Some(shift), cloud::MAX_POINTS, &mut go_on).ok()
            });
            if let Ok(mut kept) = KEPT.lock()
                && let Some(entry) = kept
                    .iter_mut()
                    .find(|k| k.path == path && k.mark == mark && k.stamp == stamp)
            {
                entry.cloud = cloud.map(Arc::new);
            }
        });
    None
}

/// Draws `points` (each relative to `origin`, with its color) as dots: one item for each of the
/// colors, which are rounded to eight steps a channel.
fn dots(
    extraction: &mut Extraction,
    origin: Point3,
    points: impl Iterator<Item = ([f32; 3], [u8; 3])>,
) {
    let mut by_color: BTreeMap<[u8; 3], Vec<LinePath>> = BTreeMap::new();
    for (p, color) in points {
        by_color
            .entry(color.map(|c| c >> 5))
            .or_default()
            .push(LinePath {
                points: vec![p],
                closed: false,
            });
    }
    for (color, paths) in by_color {
        // The middle of the step, from the screen's scale to the linear one of the renderer.
        let [r, g, b] = color.map(|c| ((f32::from(c) + 0.5) / 8.0).powf(2.2));
        extraction.items.push(RenderItem::Lines(LineItem {
            origin,
            paths,
            style: LineStyle::round(LineWidth::Screen(POINT)),
            color: Color::new(r, g, b, 1.0),
        }));
    }
}

/// The matrix that takes a scan's points to the project.
fn matrix(object: &Object) -> Matrix4 {
    *link::placement(&object.values).matrix()
}

fn put(m: &Matrix4, p: [f32; 3]) -> [f64; 3] {
    let [x, y, z] = p.map(f64::from);
    [0, 1, 2].map(|i| m[(i, 0)] * x + m[(i, 1)] * y + m[(i, 2)] * z + m[(i, 3)])
}

#[expect(clippy::cast_possible_truncation, reason = "display precision")]
fn relative(p: [f64; 3], origin: Point3) -> [f32; 3] {
    [
        (p[0] - origin.x) as f32,
        (p[1] - origin.y) as f32,
        (p[2] - origin.z) as f32,
    ]
}

/// The points of every scan of `snapshot` in project coordinates; `None` until all are read, and
/// when a file is not there.
pub fn all_points(snapshot: &Snapshot) -> Option<Vec<[f64; 3]>> {
    // Every scan is asked for, so that they are read together.
    let clouds: Vec<_> = spatial::objects(snapshot, LINK)
        .into_iter()
        .filter(|o| link::is_scan(&o.values))
        .map(|o| (matrix(&o), points(&o.values)))
        .collect();
    let mut out = Vec::new();
    for (m, cloud) in clouds {
        out.extend(cloud?.points.iter().map(|p| put(&m, *p)));
    }
    Some(out)
}

/// Adds the points of the scan `object` where the link places them.
pub fn draw(object: &Object, extraction: &mut Extraction) {
    let Some(cloud) = points(&object.values) else {
        return;
    };
    let m = matrix(object);
    let Some(first) = cloud.points.first().map(|p| put(&m, *p)) else {
        return;
    };
    let origin = Point3::new(first[0], first[1], first[2]);
    dots(
        extraction,
        origin,
        cloud
            .points
            .iter()
            .zip(&cloud.colors)
            .map(|(p, c)| (relative(put(&m, *p), origin), *c)),
    );
}

/// The scans the plan `built` shows, each with a number that changes with what is drawn of it.
pub fn of_plan(snapshot: &Snapshot, built: &Built) -> Vec<(Arc<Object>, usize)> {
    spatial::objects(snapshot, LINK)
        .into_iter()
        .filter(|o| link::is_scan(&o.values))
        // The frame is there unless the view, a phase or a filter leaves the link out.
        .filter(|o| built.geometry.links.iter().any(|l| l.source == o.id))
        .map(|o| {
            let ready = points(&o.values).map_or(0, |c| Arc::as_ptr(&c) as usize);
            let place = place_key(&matrix(&o));
            #[expect(clippy::cast_possible_truncation, reason = "a key")]
            let key = ready ^ (place as usize);
            (o, key)
        })
        .collect()
}

/// Adds the slice of `scans` at the cut of the plan `built`, laid flat under its lines.
pub fn draw_slice(scans: &[(Arc<Object>, usize)], built: &Built, extraction: &mut Extraction) {
    let (_, cut, _) = built.range;
    for (object, _) in scans {
        let Some(cloud) = points(&object.values) else {
            continue;
        };
        let m = matrix(object);
        let found: Vec<_> = cloud
            .points
            .iter()
            .zip(&cloud.colors)
            .filter_map(|(p, c)| {
                let p = put(&m, *p);
                ((p[2] - cut).abs() <= SLICE).then_some(([p[0], p[1], built.level], *c))
            })
            .collect();
        let Some(([x, y, z], _)) = found.first().copied() else {
            continue;
        };
        let origin = Point3::new(x, y, z);
        dots(
            extraction,
            origin,
            found.iter().map(|(p, c)| (relative(*p, origin), *c)),
        );
    }
}

/// The points of a scan within [`SLICE`] of a height, in plan, and what they were taken from.
type Slice = ([u64; 3], Arc<Vec<[f64; 2]>>);
/// The slices taken last; a pointer moves over the same few for long.
static SLICES: Mutex<Vec<Slice>> = Mutex::new(Vec::new());
/// The most slices kept.
const MAX_SLICES: usize = 8;

/// The faces of the scans around `at` in the slice a plan of the level at `level` shows: what the
/// pointer snaps to. `unseen` (sorted) names what the view does not show.
pub fn lines_near(
    snapshot: &Snapshot,
    level: f64,
    unseen: &[arc_base::ObjectId],
    at: [f64; 2],
) -> Vec<[[f64; 2]; 2]> {
    let cut = level + archbuilder_model::view::DEFAULT_CUT;
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, LINK) {
        if !link::is_scan(&object.values) || unseen.binary_search(&object.id).is_ok() {
            continue;
        }
        let Some(cloud) = points(&object.values) else {
            continue;
        };
        let m = matrix(&object);
        let key = [Arc::as_ptr(&cloud) as u64, place_key(&m), cut.to_bits()];
        let kept = SLICES
            .lock()
            .ok()
            .and_then(|s| Some(Arc::clone(&s.iter().find(|(k, _)| *k == key)?.1)));
        let slice = kept.unwrap_or_else(|| {
            let slice: Vec<[f64; 2]> = cloud
                .points
                .iter()
                .map(|p| put(&m, *p))
                .filter(|p| (p[2] - cut).abs() <= SLICE)
                .map(|p| [p[0], p[1]])
                .collect();
            let slice = Arc::new(slice);
            if let Ok(mut all) = SLICES.lock() {
                if all.len() >= MAX_SLICES {
                    all.remove(0);
                }
                all.push((key, Arc::clone(&slice)));
            }
            slice
        });
        out.extend(archbuilder_model::scan_build::lines_near(&slice, at));
    }
    out
}

/// A number that changes with where a scan is.
fn place_key(m: &Matrix4) -> u64 {
    m.iter().fold(0_u64, |h, v| h.rotate_left(7) ^ v.to_bits())
}

/// Adds the points of the scans the section or elevation `settings` shows (`shown` says which), each
/// where it is: of a section the slice at its cut, of an elevation all before its depth. The view
/// looks from its line, `axes` are its directions to the right, up and to the eye.
pub fn draw_vertical(
    snapshot: &Snapshot,
    settings: &archbuilder_model::model_view::ModelView,
    shown: &dyn Fn(arc_base::ObjectId) -> bool,
    (from, axes): (Point3, [arc_base::math::Vector3; 3]),
    extraction: &mut Extraction,
) {
    let section = settings.kind == archbuilder_model::model_view::ViewKind::Section;
    // shortcut: a stepped section takes its points at the first cut; follow the steps when asked for.
    let deep = if section { SLICE } else { settings.depth };
    let near = if section { SLICE } else { 0.0 };
    let width = settings.width();
    let inside = |p: [f64; 3]| {
        let v = Point3::new(p[0], p[1], p[2]) - from;
        let (x, z) = (v.dot(&axes[0]), v.dot(&axes[2]));
        (-deep..=near).contains(&z)
            && (!settings.crop
                || (0.0..=width).contains(&x)
                    && settings.bottom.is_none_or(|b| p[2] >= b)
                    && settings.top.is_none_or(|t| p[2] <= t))
    };
    for object in spatial::objects(snapshot, LINK) {
        if !link::is_scan(&object.values) || !shown(object.id) {
            continue;
        }
        let Some(cloud) = points(&object.values) else {
            continue;
        };
        let m = matrix(&object);
        let found: Vec<_> = cloud
            .points
            .iter()
            .zip(&cloud.colors)
            .map(|(p, c)| (put(&m, *p), *c))
            .filter(|(p, _)| inside(*p))
            .collect();
        let Some(([x, y, z], _)) = found.first().copied() else {
            continue;
        };
        let origin = Point3::new(x, y, z);
        dots(
            extraction,
            origin,
            found.iter().map(|(p, c)| (relative(*p, origin), *c)),
        );
    }
}
