//! The shapes the drawing tools offer, as the segments they are drawn with.
//!
//! A closed shape always runs clockwise, whichever way it was drawn. A wall's exterior is on the
//! left of its direction, so the exterior faces out and the position line reads against the
//! enclosed side.

use crate::floor::arc_geometry;
use crate::types::MIN_WALL_LENGTH;
use arc_base::Tolerance;

type P = [f64; 2];

/// The fewest sides of a polygon.
pub const MIN_SIDES: u32 = 3;
/// The most sides of a polygon.
pub const MAX_SIDES: u32 = 64;

/// One straight or curved stretch of a shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// Where it starts.
    pub start: P,
    /// Where it ends.
    pub end: P,
    /// The tangent of a quarter of the sweep, positive counterclockwise; 0 for a straight line.
    pub bulge: f64,
}

impl Segment {
    fn line(start: P, end: P) -> Self {
        Self {
            start,
            end,
            bulge: 0.0,
        }
    }
}

/// A shape as its defining points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A rectangle along the axes.
    Rectangle {
        /// A corner.
        corner: P,
        /// The corner across from it.
        opposite: P,
    },
    /// A regular polygon.
    Polygon {
        /// The center.
        center: P,
        /// A corner when inscribed, the middle of a side when circumscribed.
        through: P,
        /// The number of sides, [`MIN_SIDES`] to [`MAX_SIDES`].
        sides: u32,
        /// Whether the circle through `through` lies inside the polygon.
        circumscribed: bool,
    },
    /// A circle, drawn as two half circles.
    Circle {
        /// The center.
        center: P,
        /// A point on the circle, where the halves meet.
        through: P,
    },
    /// The arc from `from` to `to` that passes through `through`.
    Arc {
        /// The start.
        from: P,
        /// The end.
        to: P,
        /// A point of the arc between them.
        through: P,
    },
    /// The shorter arc of a radius from `from` to `to`.
    ArcRadius {
        /// The start.
        from: P,
        /// The end.
        to: P,
        /// The radius, at least half the distance of the ends.
        radius: f64,
        /// A point on the side of the chord the arc bulges to.
        side: P,
    },
    /// The arc around a center.
    CenterArc {
        /// The center.
        center: P,
        /// The start; its distance to the center is the radius.
        from: P,
        /// The direction of the end, seen from the center.
        toward: P,
        /// Whether the arc runs counterclockwise from the start to the end.
        counterclockwise: bool,
    },
    /// The arc that leaves `from` along `direction` and ends at `to`.
    TangentArc {
        /// The start.
        from: P,
        /// The direction at the start; need not be of unit length.
        direction: P,
        /// The end.
        to: P,
    },
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(a: P) -> f64 {
    a[0].hypot(a[1])
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn polar(center: P, radius: f64, angle: f64) -> P {
    [
        center[0] + radius * angle.cos(),
        center[1] + radius * angle.sin(),
    ]
}

/// `segments` when each is finite and at least a wall long.
fn checked(segments: Vec<Segment>) -> Option<Vec<Segment>> {
    segments
        .iter()
        .all(|s| {
            let size = length(sub(s.end, s.start));
            size.is_finite() && size >= MIN_WALL_LENGTH && s.bulge.is_finite()
        })
        .then_some(segments)
        .filter(|s| !s.is_empty())
}

fn loop_of(corners: &[P]) -> Vec<Segment> {
    (0..corners.len())
        .map(|k| Segment::line(corners[k], corners[(k + 1) % corners.len()]))
        .collect()
}

impl Shape {
    /// The segments in drawing order; `None` when the points give no such shape.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "one arm per shape")]
    pub fn segments(&self) -> Option<Vec<Segment>> {
        let arc = |start: P, end: P, bulge: f64| vec![Segment { start, end, bulge }];
        checked(match *self {
            Self::Rectangle { corner, opposite } => {
                let (x0, x1) = (corner[0].min(opposite[0]), corner[0].max(opposite[0]));
                let (y0, y1) = (corner[1].min(opposite[1]), corner[1].max(opposite[1]));
                loop_of(&[[x0, y0], [x0, y1], [x1, y1], [x1, y0]])
            }
            Self::Polygon {
                center,
                through,
                sides,
                circumscribed,
            } => {
                if !(MIN_SIDES..=MAX_SIDES).contains(&sides) {
                    return None;
                }
                let out = sub(through, center);
                let step = std::f64::consts::TAU / f64::from(sides);
                let (radius, first) = if circumscribed {
                    (
                        length(out) / (step / 2.0).cos(),
                        out[1].atan2(out[0]) + step / 2.0,
                    )
                } else {
                    (length(out), out[1].atan2(out[0]))
                };
                let corners: Vec<P> = (0..sides)
                    .map(|k| polar(center, radius, first - step * f64::from(k)))
                    .collect();
                loop_of(&corners)
            }
            Self::Circle { center, through } => {
                let out = sub(through, center);
                let across = sub(center, out);
                vec![
                    Segment {
                        start: through,
                        end: across,
                        bulge: -1.0,
                    },
                    Segment {
                        start: across,
                        end: through,
                        bulge: -1.0,
                    },
                ]
            }
            Self::Arc { from, to, through } => {
                let bulge = crate::sketch::bulge_through(from, through, to)?;
                arc(from, to, bulge)
            }
            Self::ArcRadius {
                from,
                to,
                radius,
                side,
            } => {
                let chord = sub(to, from);
                let half = length(chord) / 2.0 / radius;
                if !(half > 0.0 && half <= 1.0 + 1.0e-9) {
                    return None;
                }
                let bulge = (half.min(1.0).asin() / 2.0).tan();
                // A counterclockwise arc lies on the right of its chord.
                let right = cross(chord, sub(side, from)) < 0.0;
                arc(from, to, if right { bulge } else { -bulge })
            }
            Self::CenterArc {
                center,
                from,
                toward,
                counterclockwise,
            } => {
                let (a, b) = (sub(from, center), sub(toward, center));
                if length(b) <= 0.0 {
                    return None;
                }
                let first = a[1].atan2(a[0]);
                let last = b[1].atan2(b[0]);
                let tau = std::f64::consts::TAU;
                let sweep = if counterclockwise {
                    (last - first).rem_euclid(tau)
                } else {
                    -(first - last).rem_euclid(tau)
                };
                arc(from, polar(center, length(a), last), (sweep / 4.0).tan())
            }
            Self::TangentArc {
                from,
                direction,
                to,
            } => {
                let chord = sub(to, from);
                if length(direction) <= 0.0 {
                    return None;
                }
                let turn = cross(direction, chord).atan2(dot(direction, chord));
                // Straight back along the tangent has no arc.
                if (std::f64::consts::PI - turn.abs()) < 1.0e-6 {
                    return None;
                }
                arc(from, to, (turn / 2.0).tan())
            }
        })
    }
}

/// The segments through `points` in order, closed back to the first when `closed`. A closed one
/// runs clockwise, whichever way the points do. `None` when they give no walls.
#[must_use]
pub fn polyline(points: &[[f64; 2]], closed: bool) -> Option<Vec<Segment>> {
    if points.len() < if closed { 3 } else { 2 } {
        return None;
    }
    if !closed {
        return checked(
            points
                .windows(2)
                .map(|w| Segment::line(w[0], w[1]))
                .collect(),
        );
    }
    let mut corners = points.to_vec();
    let area: f64 = (0..corners.len())
        .map(|k| cross(corners[k], corners[(k + 1) % corners.len()]))
        .sum();
    if area > 0.0 {
        corners[1..].reverse();
    }
    checked(loop_of(&corners))
}

/// The direction a segment runs in at its start, or at its end.
#[must_use]
pub fn heading(segment: &Segment, at_end: bool) -> [f64; 2] {
    let chord = sub(segment.end, segment.start);
    let turn = 2.0 * segment.bulge.atan() * if at_end { 1.0 } else { -1.0 };
    let (sin, cos) = turn.sin_cos();
    [
        chord[0] * cos - chord[1] * sin,
        chord[0] * sin + chord[1] * cos,
    ]
}

/// `segments` moved `distance` to their left: outward for a closed shape. Straight neighbors meet
/// again where their lines cross; arcs keep their center. `None` when a segment would vanish.
#[must_use]
pub fn offset(segments: &[Segment], distance: f64, closed: bool) -> Option<Vec<Segment>> {
    let mut out: Vec<Segment> = segments
        .iter()
        .map(|s| {
            if let Some((center, sweep, radius)) = arc_geometry(s.start, s.end, s.bulge) {
                // The left of a counterclockwise arc is toward its center.
                let to = radius - distance * sweep.signum();
                let moved = |p: P| {
                    let d = sub(p, center);
                    [
                        center[0] + d[0] * to / radius,
                        center[1] + d[1] * to / radius,
                    ]
                };
                (to >= MIN_WALL_LENGTH).then(|| Segment {
                    start: moved(s.start),
                    end: moved(s.end),
                    bulge: s.bulge,
                })
            } else {
                let d = sub(s.end, s.start);
                let l = length(d);
                let n = [-d[1] / l * distance, d[0] / l * distance];
                Some(Segment::line(
                    [s.start[0] + n[0], s.start[1] + n[1]],
                    [s.end[0] + n[0], s.end[1] + n[1]],
                ))
            }
        })
        .collect::<Option<_>>()?;
    let n = out.len();
    for k in usize::from(!closed)..n {
        let before = (k + n - 1) % n;
        let (a, b) = (out[before], out[k]);
        if before == k || a.bulge != 0.0 || b.bulge != 0.0 {
            continue;
        }
        let (u, v) = (sub(a.end, a.start), sub(b.end, b.start));
        let turn = cross(u, v);
        if turn.abs() <= 1.0e-9 * length(u) * length(v) {
            continue;
        }
        let t = cross(sub(b.start, a.start), v) / turn;
        let meet = [a.start[0] + u[0] * t, a.start[1] + u[1] * t];
        out[before].end = meet;
        out[k].start = meet;
    }
    // A line that turned around was offset past its neighbors.
    let kept = out.iter().zip(segments).all(|(new, old)| {
        dot(sub(new.end, new.start), sub(old.end, old.start)) > 0.0 || old.bulge != 0.0
    });
    checked(out).filter(|_| kept)
}

/// `segments` with each corner between straight segments rounded by `radius`. `None` when a
/// segment is too short for its corners.
#[must_use]
pub fn fillet(segments: &[Segment], radius: f64, closed: bool) -> Option<Vec<Segment>> {
    if !(radius.is_finite() && radius > 0.0) {
        return checked(segments.to_vec());
    }
    let n = segments.len();
    let mut lines = segments.to_vec();
    let mut corners: Vec<Option<Segment>> = vec![None; n];
    for k in usize::from(!closed)..n {
        let before = (k + n - 1) % n;
        let (a, b) = (segments[before], segments[k]);
        if before == k || a.bulge != 0.0 || b.bulge != 0.0 {
            continue;
        }
        let (u, v) = (sub(a.end, a.start), sub(b.end, b.start));
        let (lu, lv) = (length(u), length(v));
        let turn = cross(u, v).atan2(dot(u, v));
        if turn.abs() < 1.0e-9 {
            continue;
        }
        let trim = radius * (turn.abs() / 2.0).tan();
        if !(trim <= lu && trim <= lv) {
            return None;
        }
        let from = [a.end[0] - u[0] / lu * trim, a.end[1] - u[1] / lu * trim];
        let to = [b.start[0] + v[0] / lv * trim, b.start[1] + v[1] / lv * trim];
        lines[before].end = from;
        lines[k].start = to;
        corners[k] = Some(Segment {
            start: from,
            end: to,
            bulge: (turn / 4.0).tan(),
        });
    }
    let mut out = Vec::with_capacity(2 * n);
    for ((line, corner), old) in lines.into_iter().zip(corners).zip(segments) {
        out.extend(corner);
        let left = sub(line.end, line.start);
        // Both corners together may not take more than the segment has; what they use up is left
        // out.
        let along = sub(old.end, old.start);
        if line.bulge == 0.0 && dot(left, along) < -Tolerance::DEFAULT.linear * length(along) {
            return None;
        }
        if length(left) >= MIN_WALL_LENGTH {
            out.push(line);
        }
    }
    // Where a straight part under a wall's length was left out, the corners still meet.
    for k in usize::from(!closed)..out.len() {
        out[k].start = out[(k + out.len() - 1) % out.len()].end;
    }
    checked(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;
    use crate::wall::{JoinStyle, LocationLine, Wall};

    fn close(a: P, b: P) -> bool {
        length(sub(a, b)) < 1.0e-9
    }

    fn starts(segments: &[Segment]) -> Vec<P> {
        segments.iter().map(|s| s.start).collect()
    }

    fn same(a: &[P], b: &[P]) {
        assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
        assert!(a.iter().zip(b).all(|(a, b)| close(*a, *b)), "{a:?} {b:?}");
    }

    /// Twice the signed area under the flattened segments; negative when clockwise.
    fn winding(segments: &[Segment]) -> f64 {
        let points: Vec<P> = segments
            .iter()
            .flat_map(|s| crate::floor::flatten_edge(s.start, s.end, s.bulge, 0.001))
            .collect();
        (0..points.len())
            .map(|k| cross(points[k], points[(k + 1) % points.len()]))
            .sum()
    }

    /// The middle of the body of a wall on `segment` whose position line is its interior face.
    fn body(segment: &Segment) -> P {
        let wall = Wall {
            start: segment.start,
            end: segment.end,
            thickness: 0.2,
            core: [0.0, 0.0],
            height: 3.0,
            base_offset: 0.0,
            location: LocationLine::Interior,
            start_join: JoinStyle::Auto,
            end_join: JoinStyle::Auto,
            bulge: segment.bulge,
            lean: [0.0; 2],
        };
        let (low, high) = wall.extent();
        let d = sub(segment.end, segment.start);
        let across = (low + high) / 2.0 / length(d);
        [
            f64::midpoint(segment.start[0], segment.end[0]) - d[1] * across,
            f64::midpoint(segment.start[1], segment.end[1]) + d[0] * across,
        ]
    }

    #[test]
    fn a_rectangle_gives_its_exact_points() {
        // Drawn from any corner to the one across, the same loop, clockwise.
        let expected = [[0.0, 0.0], [0.0, 3.0], [4.0, 3.0], [4.0, 0.0]];
        for (corner, opposite) in [
            ([0.0, 0.0], [4.0, 3.0]),
            ([4.0, 3.0], [0.0, 0.0]),
            ([0.0, 3.0], [4.0, 0.0]),
            ([4.0, 0.0], [0.0, 3.0]),
        ] {
            let made = Shape::Rectangle { corner, opposite }.segments().unwrap();
            same(&starts(&made), &expected);
            assert!(winding(&made) < 0.0);
        }
    }

    #[test]
    fn a_polygon_is_inscribed_or_circumscribed_about_its_circle() {
        let polygon = |circumscribed| {
            Shape::Polygon {
                center: [0.0, 0.0],
                through: [2.0, 0.0],
                sides: 4,
                circumscribed,
            }
            .segments()
            .unwrap()
        };
        same(
            &starts(&polygon(false)),
            &[[2.0, 0.0], [0.0, -2.0], [-2.0, 0.0], [0.0, 2.0]],
        );
        let outside = polygon(true);
        same(
            &starts(&outside),
            &[[2.0, 2.0], [2.0, -2.0], [-2.0, -2.0], [-2.0, 2.0]],
        );
        assert!(winding(&outside) < 0.0);
        let few = Shape::Polygon {
            center: [0.0, 0.0],
            through: [2.0, 0.0],
            sides: 2,
            circumscribed: false,
        };
        assert_eq!(few.segments(), None);
    }

    #[test]
    fn the_position_line_is_read_against_the_enclosed_side() {
        let inside = |shape: Shape, holds: &dyn Fn(P) -> bool| {
            for segment in shape.segments().unwrap() {
                let at = body(&segment);
                assert!(!holds(at), "{shape:?} {segment:?} {at:?}");
            }
        };
        let rectangle = |p: P| (0.0..=4.0).contains(&p[0]) && (0.0..=3.0).contains(&p[1]);
        for (corner, opposite) in [([0.0, 0.0], [4.0, 3.0]), ([4.0, 3.0], [0.0, 0.0])] {
            inside(Shape::Rectangle { corner, opposite }, &rectangle);
        }
        for through in [[2.0, 0.0], [-2.0, 0.0]] {
            inside(
                Shape::Polygon {
                    center: [0.0, 0.0],
                    through,
                    sides: 6,
                    circumscribed: true,
                },
                &|p| length(p) < 1.99,
            );
        }
    }

    #[test]
    fn a_circle_is_two_half_circles_clockwise() {
        let made = Shape::Circle {
            center: [1.0, 1.0],
            through: [4.0, 1.0],
        }
        .segments()
        .unwrap();
        same(&starts(&made), &[[4.0, 1.0], [-2.0, 1.0]]);
        assert!(made.iter().all(|s| s.bulge == -1.0));
        assert!(winding(&made) < 0.0);
        // Clockwise from the right goes under the center.
        let (center, sweep, radius) = arc_geometry([4.0, 1.0], [-2.0, 1.0], -1.0).unwrap();
        assert!(close(center, [1.0, 1.0]) && sweep < 0.0 && (radius - 3.0).abs() < 1.0e-9);
    }

    #[test]
    fn the_arcs_give_their_exact_ends_and_side() {
        let quarter = (std::f64::consts::FRAC_PI_2 / 4.0).tan();
        let one = |shape: Shape| {
            let made = shape.segments().unwrap();
            assert_eq!(made.len(), 1);
            made[0]
        };
        // Through the lowest point of the circle around (0, 2).
        let through = one(Shape::Arc {
            from: [-2.0, 2.0],
            to: [2.0, 2.0],
            through: [0.0, 0.0],
        });
        assert!((through.bulge - 1.0).abs() < 1.0e-9);
        let chord = 2.0 * std::f64::consts::SQRT_2;
        for (side, sign) in [([1.0, -1.0], 1.0), ([1.0, 1.0], -1.0)] {
            let made = one(Shape::ArcRadius {
                from: [0.0, 0.0],
                to: [chord, 0.0],
                radius: 2.0,
                side,
            });
            assert!((made.bulge - sign * quarter).abs() < 1.0e-9);
        }
        let too_small = Shape::ArcRadius {
            from: [0.0, 0.0],
            to: [4.0, 0.0],
            radius: 1.0,
            side: [0.0, 1.0],
        };
        assert_eq!(too_small.segments(), None);
        for counterclockwise in [true, false] {
            let made = one(Shape::CenterArc {
                center: [0.0, 0.0],
                from: [2.0, 0.0],
                toward: [0.0, 9.0],
                counterclockwise,
            });
            assert!(close(made.end, [0.0, 2.0]));
            let (center, ..) = arc_geometry(made.start, made.end, made.bulge).unwrap();
            assert!(close(center, [0.0, 0.0]));
        }
        // Leaving (0,0) eastward to (2,2): a quarter turn to the left around (0,2).
        let tangent = one(Shape::TangentArc {
            from: [0.0, 0.0],
            direction: [5.0, 0.0],
            to: [2.0, 2.0],
        });
        assert!((tangent.bulge - quarter).abs() < 1.0e-9);
    }

    #[test]
    fn an_offset_moves_a_closed_shape_outward_and_a_circle_keeps_its_center() {
        let room = Shape::Rectangle {
            corner: [0.0, 0.0],
            opposite: [4.0, 3.0],
        }
        .segments()
        .unwrap();
        same(
            &starts(&offset(&room, 0.5, true).unwrap()),
            &[[-0.5, -0.5], [-0.5, 3.5], [4.5, 3.5], [4.5, -0.5]],
        );
        same(
            &starts(&offset(&room, -0.5, true).unwrap()),
            &[[0.5, 0.5], [0.5, 2.5], [3.5, 2.5], [3.5, 0.5]],
        );
        assert_eq!(offset(&room, -2.0, true), None);
        let circle = Shape::Circle {
            center: [0.0, 0.0],
            through: [3.0, 0.0],
        }
        .segments()
        .unwrap();
        same(
            &starts(&offset(&circle, 0.5, true).unwrap()),
            &[[3.5, 0.0], [-3.5, 0.0]],
        );
        // An open line moves to the left of its direction.
        let line = [Segment::line([0.0, 0.0], [4.0, 0.0])];
        assert_eq!(
            offset(&line, 0.2, false).unwrap(),
            [Segment::line([0.0, 0.2], [4.0, 0.2])]
        );
    }

    #[test]
    fn a_closed_polyline_runs_clockwise_and_an_arc_knows_its_heading() {
        let ccw = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]];
        same(
            &starts(&polyline(&ccw, true).unwrap()),
            &[[0.0, 0.0], [4.0, 3.0], [4.0, 0.0]],
        );
        same(&starts(&polyline(&ccw, false).unwrap()), &ccw[..2]);
        assert_eq!(polyline(&ccw[..1], false), None);
        // The quarter arc that leaves (0,0) eastward and arrives at (2,2) northward.
        let arc = Shape::TangentArc {
            from: [0.0, 0.0],
            direction: [1.0, 0.0],
            to: [2.0, 2.0],
        }
        .segments()
        .unwrap()[0];
        let (first, last) = (heading(&arc, false), heading(&arc, true));
        assert!(first[1].abs() < 1.0e-9 && first[0] > 0.0);
        assert!(last[0].abs() < 1.0e-9 && last[1] > 0.0);
    }

    #[test]
    fn a_corner_radius_rounds_each_straight_corner() {
        let room = Shape::Rectangle {
            corner: [0.0, 0.0],
            opposite: [4.0, 3.0],
        }
        .segments()
        .unwrap();
        let round = fillet(&room, 0.5, true).unwrap();
        assert_eq!(round.len(), 8);
        same(
            &starts(&round)[..4],
            &[[0.5, 0.0], [0.0, 0.5], [0.0, 2.5], [0.5, 3.0]],
        );
        let quarter = (std::f64::consts::FRAC_PI_2 / 4.0).tan();
        assert!((round[0].bulge + quarter).abs() < 1.0e-9);
        for k in 0..round.len() {
            assert!(close(round[k].end, round[(k + 1) % round.len()].start));
        }
        // Half the short side: the two short sides are used up.
        assert_eq!(fillet(&room, 1.5, true).unwrap().len(), 6);
        assert_eq!(fillet(&room, 1.6, true), None);
        assert_eq!(fillet(&room, 0.0, true).unwrap(), room);
    }

    #[test]
    fn corners_that_nearly_use_up_a_side_meet_and_corners_past_it_are_refused() {
        let corners = loop_of(&[[0.0, 0.0], [0.0, 0.5], [10.0, 0.5], [10.0, 0.0]]);
        assert!(fillet(&corners, 0.2503, true).is_none());
        let rounded = fillet(&corners, 0.2497, true).unwrap();
        for (k, segment) in rounded.iter().enumerate() {
            let before = rounded[(k + rounded.len() - 1) % rounded.len()];
            assert_eq!(segment.start, before.end);
        }
    }
}
