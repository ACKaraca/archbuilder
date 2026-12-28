//! The way of the sun around the model in a 3D view: a compass on the ground, the paths of the
//! solstices and the equinox, the path of the day shown with its hours, and a line to the sun. It
//! is switched on in the display window and lasts for the session.

use std::cell::{Cell, RefCell};

use arc_base::math::Point3;
use arc_doc::Snapshot;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::sun::{self, Setting};
use archbuilder_model::{coordinates::Coordinates, model_view};

/// Whether the path is drawn, and the sun of the 3D view shown.
#[derive(Clone, Copy)]
struct State {
    on: bool,
    sun: Option<Setting>,
}

/// The middle of the model on its ground and the radius of the path, for one snapshot.
type Place = Option<(Snapshot, Option<([f64; 3], f64)>)>;

thread_local! {
    static STATE: Cell<State> = const { Cell::new(State { on: false, sun: None }) };
    static PLACE: RefCell<Place> = const { RefCell::new(None) };
}

/// Whether the path is drawn.
pub fn on() -> bool {
    STATE.get().on
}

/// Draws the path, or stops drawing it.
pub fn set(on: bool) {
    STATE.set(State { on, ..STATE.get() });
}

/// Says which sun the 3D view of this frame has; `None` for a drawing.
pub fn follow(sun: Option<Setting>) {
    STATE.set(State { sun, ..STATE.get() });
}

fn place(snapshot: &Snapshot) -> Option<([f64; 3], f64)> {
    PLACE.with_borrow_mut(|kept| match kept {
        Some((of, place)) if of.ptr_eq(snapshot) => *place,
        _ => {
            let place = model_view::bounds(snapshot, None).map(|(lo, hi)| {
                let mid = |k: usize| f64::midpoint(lo[k], hi[k]);
                let size = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).hypot(hi[2] - lo[2]);
                ([mid(0), mid(1), lo[2]], (0.8 * size).max(5.0))
            });
            *kept = Some((snapshot.clone(), place));
            place
        }
    })
}

/// The path in the 3D view of this frame, when it is switched on.
pub fn overlays(snapshot: &Snapshot, language: &str) -> Vec<ProductOverlay> {
    let State {
        on: true,
        sun: Some(setting),
    } = STATE.get()
    else {
        return Vec::new();
    };
    let Some((center, radius)) = place(snapshot) else {
        return Vec::new();
    };
    let north = Coordinates::of(snapshot).true_north;
    let at = |d: [f64; 3], r: f64| {
        Point3::new(
            center[0] + d[0] * r,
            center[1] + d[1] * r,
            center[2] + d[2] * r,
        )
    };
    let path = |points, dashed, color| ProductOverlay::Path { points, dashed }.colored(color);
    let label = |at, text: String| ProductOverlay::Label { at, text }.colored(OverlayColor::Datum);
    let round = |degrees: f64| {
        let a = std::f64::consts::FRAC_PI_2 + north - degrees.to_radians();
        [a.cos(), a.sin(), 0.0]
    };
    let ring = (0..=72)
        .map(|k| at(round(f64::from(k) * 5.0), radius))
        .collect();
    let mut out = vec![path(ring, false, OverlayColor::Datum)];
    let names = if language.starts_with("tr") {
        ["K", "D", "G", "B"]
    } else {
        ["N", "E", "S", "W"]
    };
    for (name, degrees) in names.into_iter().zip([0.0, 90.0, 180.0, 270.0]) {
        let d = round(degrees);
        out.push(path(
            vec![at(d, 0.95 * radius), at(d, 1.05 * radius)],
            false,
            OverlayColor::Datum,
        ));
        out.push(label(at(d, 1.1 * radius), name.to_owned()));
    }
    let year = setting.date.0;
    for (month, day) in [(6, 21), (3, 21), (12, 21)] {
        let of = Setting {
            date: (year, month, day),
            ..setting
        };
        let points = sun::day(north, &of).into_iter().map(|(_, d)| at(d, radius));
        out.push(path(points.collect(), true, OverlayColor::Datum));
    }
    let today = sun::day(north, &setting);
    let sunny = OverlayColor::Warning;
    out.push(path(
        today.iter().map(|(_, d)| at(*d, radius)).collect(),
        false,
        sunny,
    ));
    for (minute, d) in today.iter().filter(|(m, _)| m % 60 == 0) {
        out.push(path(
            vec![at(*d, 0.98 * radius), at(*d, 1.02 * radius)],
            false,
            sunny,
        ));
        if minute % 180 == 0 {
            out.push(label(
                at(*d, 1.04 * radius),
                format!("{:02}:00", minute / 60),
            ));
        }
    }
    let now = sun::toward(north, &setting);
    if now[2] > 0.0 {
        out.push(path(vec![at([0.0; 3], 0.0), at(now, radius)], false, sunny));
    }
    out
}
