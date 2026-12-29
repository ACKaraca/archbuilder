//! Places on the earth: where a longitude and a latitude of a map file lie in the project.
//!
//! The project says it by its coordinate reference system and the map position of its survey
//! point, for the transverse Mercator systems of [`Zone::of_epsg`]; else a map that is already
//! linked says it; else the place given for the project's survey point does. Around a point the
//! earth is taken as flat, which over the few kilometers of a site is exact to centimeters.

use arc_base::math::Point3;
use arc_doc::Snapshot;

use crate::coordinates::Coordinates;
use crate::types::LINK;
use crate::{link, spatial};

type P = [f64; 2];

/// Half the long axis of the ellipsoid (GRS 80, which WGS 84 follows to a tenth of a millimeter).
const AXIS: f64 = 6_378_137.0;
/// The square of its first eccentricity.
const E2: f64 = 0.006_694_380_022_90;

/// A zone of a transverse Mercator map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    /// The longitude of its middle, in degrees.
    pub middle: f64,
    /// The scale on the middle.
    pub scale: f64,
    /// What is added to the northings.
    pub north: f64,
}

impl Zone {
    /// The zone of the EPSG code in `text`: UTM on WGS 84 (326xx, 327xx) and on ETRS89 (258xx),
    /// and the three degree zones of TUREF (5253 to 5259).
    #[must_use]
    pub fn of_epsg(text: &str) -> Option<Self> {
        let text = text.trim();
        let code: u32 = text
            .rsplit(':')
            .next()
            .filter(|_| text.len() < 24)?
            .trim()
            .parse()
            .ok()?;
        let utm = |zone: u32, north: f64| Self {
            middle: f64::from(zone) * 6.0 - 183.0,
            scale: 0.9996,
            north,
        };
        match code {
            32601..=32660 => Some(utm(code - 32600, 0.0)),
            32701..=32760 => Some(utm(code - 32700, 10_000_000.0)),
            25828..=25838 => Some(utm(code - 25800, 0.0)),
            5253..=5259 => Some(Self {
                middle: 27.0 + 3.0 * f64::from(code - 5253),
                scale: 1.0,
                north: 0.0,
            }),
            _ => None,
        }
    }

    /// The easting and northing of the longitude and latitude `at`, in meters.
    #[must_use]
    pub fn map_of(&self, at: P) -> P {
        let phi = at[1].to_radians();
        let (s, c) = phi.sin_cos();
        let second = E2 / (1.0 - E2);
        let n = AXIS / (1.0 - E2 * s * s).sqrt();
        let t = (s / c).powi(2);
        let k = second * c * c;
        let a = (at[0] - self.middle).to_radians() * c;
        let (e4, e6) = (E2 * E2, E2 * E2 * E2);
        let along = AXIS
            * ((1.0 - E2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * phi
                - (3.0 * E2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * phi).sin()
                + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * phi).sin()
                - (35.0 * e6 / 3072.0) * (6.0 * phi).sin());
        let east = n
            * (a + (1.0 - t + k) * a.powi(3) / 6.0
                + (5.0 - 18.0 * t + t * t + 72.0 * k - 58.0 * second) * a.powi(5) / 120.0);
        let north = along
            + n * (s / c)
                * (a * a / 2.0
                    + (5.0 - t + 9.0 * k + 4.0 * k * k) * a.powi(4) / 24.0
                    + (61.0 - 58.0 * t + t * t + 600.0 * k - 330.0 * second) * a.powi(6) / 720.0);
        [
            500_000.0 + self.scale * east,
            self.north + self.scale * north,
        ]
    }
}

/// How far the longitude and latitude `at` lie east and north of `from`, in meters.
#[must_use]
pub fn beside(from: P, at: P) -> P {
    let (s, c) = from[1].to_radians().sin_cos();
    let w = 1.0 - E2 * s * s;
    let across = AXIS / w.sqrt() * c;
    let along = AXIS * (1.0 - E2) / w.powf(1.5);
    [
        (at[0] - from[0]).to_radians() * across,
        (at[1] - from[1]).to_radians() * along,
    ]
}

/// The longitude and latitude that lie `by` meters east and north of `from`.
#[must_use]
pub fn away(from: P, by: P) -> P {
    let [across, along] = beside(from, [from[0] + 1.0, from[1] + 1.0]);
    [from[0] + by[0] / across, from[1] + by[1] / along]
}

/// The hash field of a linked map: the longitude and latitude its coordinates are read against,
/// and `hash` of what was read.
#[must_use]
pub fn map_mark(at: P, hash: &str) -> String {
    format!("{} {} {hash}", at[0], at[1])
}

/// What says where a longitude and a latitude lie in the project.
#[derive(Debug, Clone)]
pub enum Locator {
    /// The coordinate reference system of the project.
    System(Coordinates, Zone),
    /// The survey point stands at this longitude and latitude.
    Place(Coordinates, P),
    /// A linked map: its longitude and latitude, and where the link puts them.
    Map(P, arc_base::math::Transform3),
}

impl Locator {
    /// What the document says; `at` is the longitude and latitude of the survey point when the
    /// caller gives them. `None` when nothing says where the project stands.
    #[must_use]
    pub fn of(snapshot: &Snapshot, at: Option<P>) -> Option<Self> {
        let coordinates = Coordinates::of(snapshot);
        if let Some(at) = at {
            return Some(Self::Place(coordinates, at));
        }
        let zone = coordinates.crs.as_deref().and_then(Zone::of_epsg);
        if let Some(zone) = zone.filter(|_| coordinates.map.is_some()) {
            return Some(Self::System(coordinates, zone));
        }
        spatial::objects(snapshot, LINK).iter().find_map(|o| {
            let at = link::map_place(&o.values)?;
            Some(Self::Map(at, link::placement(&o.values)))
        })
    }

    /// Where the longitude and latitude `at` lie in the project.
    #[must_use]
    pub fn internal_of(&self, at: P) -> P {
        match self {
            Self::System(coordinates, zone) => {
                let [e, n] = zone.map_of(at);
                let height = coordinates.map.map_or(0.0, |m| m[2]);
                coordinates
                    .internal_of([e, n, height])
                    .map_or([0.0; 2], |p| [p[0], p[1]])
            }
            Self::Place(coordinates, from) => {
                let [east, north] = beside(*from, at);
                let (s, c) = coordinates.true_north.sin_cos();
                [
                    coordinates.survey[0] + east * c - north * s,
                    coordinates.survey[1] + east * s + north * c,
                ]
            }
            Self::Map(from, place) => {
                let [east, north] = beside(*from, at);
                let p = place.transform_point(&Point3::new(east, north, 0.0));
                [p.x, p.y]
            }
        }
    }

    /// The longitude and latitude of the project's origin, nearly.
    #[must_use]
    pub fn origin(&self) -> P {
        let mut at = match self {
            Self::System(coordinates, zone) => {
                let map = coordinates.map.unwrap_or_default();
                // The latitude of the northing on a ball, made right below.
                [zone.middle, ((map[1] - zone.north) / AXIS).to_degrees()]
            }
            Self::Place(_, at) | Self::Map(at, _) => *at,
        };
        for _ in 0..12 {
            let here = self.internal_of(at);
            // East as the project sees it, by a step of a hundred meters.
            let east = self.internal_of(away(at, [100.0, 0.0]));
            let turn = (east[1] - here[1]).atan2(east[0] - here[0]);
            let (s, c) = turn.sin_cos();
            at = away(
                at,
                [-(here[0] * c + here[1] * s), here[0] * s - here[1] * c],
            );
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_gives_the_easting_and_northing() {
        // On the middle of a zone the northing is the length of the meridian: 45 degrees are
        // 4 984 944.378 m on this ellipsoid.
        let zone = Zone::of_epsg("EPSG:32635").unwrap_or(Zone {
            middle: 0.0,
            scale: 0.0,
            north: 0.0,
        });
        assert!((zone.middle - 27.0).abs() < 1.0e-12);
        let [e, n] = zone.map_of([27.0, 45.0]);
        assert!((e - 500_000.0).abs() < 1.0e-6);
        assert!((n - 0.9996 * 4_984_944.378).abs() < 0.01, "{n}");
        assert_eq!(Zone::of_epsg("5254").map(|z| z.middle), Some(30.0));
        assert_eq!(Zone::of_epsg("EPSG:4326"), None);
    }

    #[test]
    fn a_place_goes_to_the_survey_point_and_north_turns_with_the_project() {
        let coordinates = Coordinates {
            survey: [10.0, 5.0, 0.0],
            true_north: std::f64::consts::FRAC_PI_2,
            ..Coordinates::default()
        };
        let at = [29.0, 41.0];
        let locator = Locator::Place(coordinates, at);
        assert_eq!(locator.internal_of(at), [10.0, 5.0]);
        // A hundred meters north is a hundred to the left.
        let [x, y] = locator.internal_of(away(at, [0.0, 100.0]));
        assert!((x + 90.0).abs() < 1.0e-6 && (y - 5.0).abs() < 1.0e-6);
        let [x, y] = locator.internal_of(locator.origin());
        assert!(x.hypot(y) < 1.0e-6);
        // The flat neighborhood agrees with the map.
        let zone = Zone::of_epsg("5254").unwrap_or(Zone {
            middle: 0.0,
            scale: 0.0,
            north: 0.0,
        });
        let (a, b) = (
            zone.map_of([30.0, 41.0]),
            zone.map_of(away([30.0, 41.0], [1000.0, 1000.0])),
        );
        assert!((b[0] - a[0] - 1000.0).abs() < 0.3 && (b[1] - a[1] - 1000.0).abs() < 0.3);
    }
}
