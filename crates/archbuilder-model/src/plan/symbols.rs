//! The plan symbols of service devices and their places in a view. A symbol has the same size on
//! paper at every scale, and one that belongs to a wall stands on its face, turned into the room.
//! What is drawn at its true size (radiators, air terminals) only gets the lines that tell it apart.

use std::cell::RefCell;
use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::def::{Category, ConnectorDef, Header};
use crate::family::loaded::{self, Component};
use crate::spatial;
use crate::wall::Wall;

/// How far from a wall face a device may stand and still belong to it, in meters.
const WALL_REACH: f64 = 0.35;

/// The plan symbol of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    /// A socket outlet.
    Socket,
    /// A light switch.
    Switch,
    /// A luminaire.
    Luminaire,
    /// A distribution board.
    Board,
    /// A junction box.
    Junction,
    /// A data outlet.
    Data,
    /// A fire alarm device.
    Alarm,
    /// A radiator or another emitter of heat.
    Radiator,
    /// A supply air terminal.
    SupplyTerminal,
    /// A return or exhaust air terminal.
    ExtractTerminal,
    /// A valve.
    Valve,
    /// A pump.
    Pump,
    /// A floor drain.
    Drain,
    /// A sprinkler head.
    Sprinkler,
    /// A ball valve.
    BallValve,
    /// A check valve.
    CheckValve,
    /// A valve that sets the flow by hand.
    BalancingValve,
    /// A motorized valve.
    ControlValve,
    /// A pressure reducing valve.
    Reducer,
    /// A strainer.
    Strainer,
    /// A water or heat meter.
    Meter,
    /// A volume damper.
    Damper,
    /// A fire or smoke damper.
    FireDamper,
    /// A duct silencer.
    Silencer,
    /// A fan.
    Fan,
    /// A filter or a heater in a duct.
    DuctUnit,
    /// A wall light.
    WallLight,
    /// An emergency light.
    EmergencyLight,
    /// An exit sign.
    ExitSign,
    /// A motion sensor.
    MotionSensor,
    /// A thermostat.
    Thermostat,
    /// A television outlet.
    TvOutlet,
    /// A wireless access point.
    AccessPoint,
    /// A camera.
    Camera,
    /// An intercom.
    Intercom,
    /// A smoke detector.
    SmokeDetector,
    /// A heat detector.
    HeatDetector,
    /// A call point.
    CallPoint,
    /// A siren.
    Siren,
    /// A fire alarm panel.
    AlarmPanel,
    /// A fire hose cabinet.
    HoseReel,
    /// A fire extinguisher.
    Extinguisher,
}

/// The symbols told apart by the predefined type a family names for exchange files.
const BY_TYPE: [(&str, Sign); 32] = [
    ("PULLBOX", Sign::Junction),
    ("STOPCOCK", Sign::BallValve),
    ("CHECK", Sign::CheckValve),
    ("REGULATING", Sign::BalancingValve),
    ("DIVERTING", Sign::ControlValve),
    ("PRESSUREREDUCING", Sign::Reducer),
    ("STRAINER", Sign::Strainer),
    ("WATERMETER", Sign::Meter),
    ("ENERGYMETER", Sign::Meter),
    ("GASMETER", Sign::Meter),
    ("SAFETYCUTOFF", Sign::ControlValve),
    ("BALANCINGDAMPER", Sign::Damper),
    ("FIREDAMPER", Sign::FireDamper),
    ("SMOKEDAMPER", Sign::FireDamper),
    ("RECTANGULAR", Sign::Silencer),
    ("TUBEAXIAL", Sign::Fan),
    ("PROPELLORAXIAL", Sign::Fan),
    ("WATERHEATINGCOIL", Sign::DuctUnit),
    ("AIRPARTICLEFILTER", Sign::DuctUnit),
    ("WALLLIGHT", Sign::WallLight),
    ("SECURITYLIGHTING", Sign::EmergencyLight),
    ("EXITSIGN", Sign::ExitSign),
    ("MOVEMENTSENSOR", Sign::MotionSensor),
    ("THERMOSTAT", Sign::Thermostat),
    ("AUDIOVISUALOUTLET", Sign::TvOutlet),
    ("NETWORKAPPLIANCE", Sign::AccessPoint),
    ("CAMERA", Sign::Camera),
    ("INTERCOM", Sign::Intercom),
    ("SMOKESENSOR", Sign::SmokeDetector),
    ("HEATSENSOR", Sign::HeatDetector),
    ("MANUALPULLBOX", Sign::CallPoint),
    ("SIREN", Sign::Siren),
];

/// A vertex of a stroke: x, y and the bulge of the segment to the next one.
pub type Vertex = [f64; 3];

/// A polyline of a symbol and whether it closes.
pub type Stroke = (Vec<Vertex>, bool);

fn line(points: &[[f64; 2]]) -> Stroke {
    (points.iter().map(|p| [p[0], p[1], 0.0]).collect(), false)
}

fn closed(points: &[[f64; 2]]) -> Stroke {
    (line(points).0, true)
}

fn circle([x, y]: [f64; 2], r: f64) -> Stroke {
    (vec![[x - r, y, 1.0], [x + r, y, 1.0]], true)
}

const BOW: [[f64; 2]; 4] = [[-2.0, -1.2], [2.0, 1.2], [2.0, -1.2], [-2.0, 1.2]];

/// The true outline of an accessory of a duct and the lines that tell it apart.
fn in_duct(sign: Sign, w: f64, d: f64) -> Vec<Stroke> {
    let mut out = vec![closed(&[[-w, -d], [w, -d], [w, d], [-w, d]])];
    match sign {
        Sign::Damper => out.push(line(&[[-w, -d], [w, d]])),
        Sign::FireDamper => out.extend([
            line(&[[-w, -d], [w, d]]),
            line(&[[-w, d], [w, -d]]),
            line(&[[0.0, -d], [0.0, d]]),
        ]),
        // The lining along both sides.
        Sign::Silencer => out.extend([
            line(&[[-w, -0.6 * d], [w, -0.6 * d]]),
            line(&[[-w, 0.6 * d], [w, 0.6 * d]]),
        ]),
        _ => {
            let zigzag: Vec<[f64; 2]> = (0..=6)
                .map(|k: u32| {
                    let x = if k.is_multiple_of(2) {
                        -0.5 * w
                    } else {
                        0.5 * w
                    };
                    [x, -d + f64::from(k) * d / 3.0]
                })
                .collect();
            out.push(line(&zigzag));
        }
    }
    out
}

/// The strokes of the accessories and small devices, in millimeters of paper.
fn device_strokes(sign: Sign) -> Vec<Stroke> {
    let bow = || closed(&BOW);
    let ring = || circle([0.0, 0.0], 1.8);
    match sign {
        Sign::BallValve => vec![bow(), circle([0.0, 0.0], 0.6)],
        Sign::CheckValve => vec![
            closed(&[[-1.6, -1.2], [1.2, 0.0], [-1.6, 1.2]]),
            line(&[[1.2, -1.2], [1.2, 1.2]]),
        ],
        Sign::BalancingValve => vec![
            bow(),
            line(&[[0.0, 0.0], [0.0, 1.8]]),
            line(&[[-0.8, 1.8], [0.8, 1.8]]),
        ],
        Sign::ControlValve => vec![
            bow(),
            line(&[[0.0, 0.0], [0.0, 1.4]]),
            circle([0.0, 2.2], 0.8),
        ],
        Sign::Reducer => vec![
            closed(&[[-2.0, -1.2], [2.0, -0.4], [2.0, 0.4], [-2.0, 1.2]]),
            line(&[[0.0, 0.8], [0.0, 1.8]]),
        ],
        Sign::Strainer => vec![
            closed(&[[-1.6, -0.8], [1.6, -0.8], [1.6, 0.8], [-1.6, 0.8]]),
            line(&[[0.0, 0.0], [1.4, -2.2]]),
        ],
        Sign::Meter => vec![
            ring(),
            line(&[
                [-0.9, -0.8],
                [-0.9, 0.8],
                [0.0, -0.2],
                [0.9, 0.8],
                [0.9, -0.8],
            ]),
        ],
        Sign::Fan => vec![
            ring(),
            closed(&[[0.0, 0.0], [-0.6, 1.5], [0.6, 1.5]]),
            closed(&[[0.0, 0.0], [-0.6, -1.5], [0.6, -1.5]]),
        ],
        _ => small_strokes(sign),
    }
}

/// The strokes of lamps, sensors, outlets, alarm devices and firefighting equipment.
fn small_strokes(sign: Sign) -> Vec<Stroke> {
    let boxed = || closed(&[[-1.6, 0.0], [1.6, 0.0], [1.6, 3.2], [-1.6, 3.2]]);
    let ring = || circle([0.0, 0.0], 1.8);
    match sign {
        Sign::WallLight => vec![
            circle([0.0, 1.6], 1.4),
            line(&[[-1.0, 0.6], [1.0, 2.6]]),
            line(&[[-1.0, 2.6], [1.0, 0.6]]),
        ],
        Sign::EmergencyLight => vec![
            boxed(),
            line(&[[-1.6, 0.0], [1.6, 3.2]]),
            line(&[[-1.6, 3.2], [1.6, 0.0]]),
        ],
        Sign::ExitSign => vec![
            closed(&[[-2.2, 0.0], [2.2, 0.0], [2.2, 2.4], [-2.2, 2.4]]),
            line(&[[-1.4, 1.2], [1.4, 1.2]]),
            line(&[[0.7, 0.6], [1.4, 1.2], [0.7, 1.8]]),
        ],
        Sign::MotionSensor => vec![
            circle([0.0, 0.0], 0.6),
            (vec![[-1.4, -0.6, -0.4], [-1.4, 0.6, 0.0]], false),
            (vec![[1.4, -0.6, 0.4], [1.4, 0.6, 0.0]], false),
        ],
        Sign::Thermostat => vec![
            circle([0.0, 1.6], 1.5),
            line(&[[-0.7, 2.3], [0.7, 2.3]]),
            line(&[[0.0, 2.3], [0.0, 0.8]]),
        ],
        Sign::TvOutlet => vec![
            boxed(),
            line(&[[-0.8, 2.5], [0.8, 2.5]]),
            line(&[[0.0, 2.5], [0.0, 0.8]]),
        ],
        Sign::AccessPoint => vec![
            circle([0.0, -0.9], 0.3),
            (vec![[0.9, -0.2, 0.4], [-0.9, -0.2, 0.0]], false),
            (vec![[1.6, 0.5, 0.4], [-1.6, 0.5, 0.0]], false),
        ],
        Sign::Camera => vec![
            closed(&[[-1.0, -1.6], [1.0, -1.6], [1.0, 0.6], [-1.0, 0.6]]),
            closed(&[[-0.5, 0.6], [0.5, 0.6], [1.2, 1.8], [-1.2, 1.8]]),
        ],
        Sign::Intercom => vec![
            boxed(),
            circle([0.0, 2.1], 0.6),
            line(&[[-0.8, 0.8], [0.8, 0.8]]),
        ],
        Sign::SmokeDetector => vec![
            ring(),
            line(&[[-1.0, -0.3], [-0.3, 0.5], [0.3, -0.5], [1.0, 0.3]]),
        ],
        Sign::HeatDetector => vec![
            ring(),
            line(&[[-0.6, -0.9], [-0.6, 0.9]]),
            line(&[[0.6, -0.9], [0.6, 0.9]]),
            line(&[[-0.6, 0.0], [0.6, 0.0]]),
        ],
        Sign::CallPoint => vec![boxed(), circle([0.0, 1.6], 0.7)],
        Sign::Siren => vec![
            closed(&[[-0.6, 0.0], [0.6, 0.0], [1.7, 3.0], [-1.7, 3.0]]),
            line(&[[-1.0, 1.2], [1.0, 1.2]]),
        ],
        Sign::AlarmPanel => vec![
            closed(&[[-4.0, 0.0], [4.0, 0.0], [4.0, 3.0], [-4.0, 3.0]]),
            line(&[[-4.0, 1.5], [4.0, 1.5]]),
            circle([0.0, 2.25], 0.5),
        ],
        Sign::HoseReel => vec![boxed(), circle([0.0, 1.6], 1.2), circle([0.0, 1.6], 0.4)],
        Sign::Extinguisher => vec![closed(&[[-1.4, 0.0], [1.4, 0.0], [0.0, 2.8]])],
        _ => Vec::new(),
    }
}

impl Sign {
    /// The symbol of a family with these connectors; `None` for one that is drawn as it is.
    #[must_use]
    pub fn of(header: &Header, connectors: &[ConnectorDef]) -> Option<Self> {
        let named = header.ifc_type.trim().to_ascii_uppercase();
        match named.as_str() {
            "ALARMPANEL" => return Some(Self::AlarmPanel),
            "HOSEREEL" => return Some(Self::HoseReel),
            "FIREEXTINGUISHER" => return Some(Self::Extinguisher),
            "MANIFOLD" | "GASHOB" | "FLUETERMINAL" => return None,
            // A grille without a duct lets air through a wall or a door.
            "GRILLE" if connectors.is_empty() => return None,
            _ => {}
        }
        if let Some((_, sign)) = BY_TYPE.iter().find(|(name, _)| *name == named) {
            return Some(*sign);
        }
        let category = header.category;
        let has = |domain: &str, flow: &str| {
            connectors
                .iter()
                .any(|c| c.domain == domain && c.flow == flow)
        };
        Some(match category {
            Category::ElectricalFixture => Self::Socket,
            Category::LightingDevice => Self::Switch,
            Category::LightingFixture => Self::Luminaire,
            Category::ElectricalEquipment if has("cable", "out") => Self::Board,
            Category::ElectricalEquipment => Self::Junction,
            Category::DataDevice => Self::Data,
            Category::FireAlarmDevice => Self::Alarm,
            Category::AirTerminal if has("duct", "out") => Self::ExtractTerminal,
            Category::AirTerminal => Self::SupplyTerminal,
            Category::Sprinkler => Self::Sprinkler,
            Category::PipeAccessory => Self::Valve,
            // Only a drain has nothing but a waste outlet.
            Category::PlumbingFixture
                if !connectors.is_empty()
                    && connectors
                        .iter()
                        .all(|c| c.class == "soil" && c.flow == "out") =>
            {
                Self::Drain
            }
            Category::MechanicalEquipment if !connectors.iter().all(|c| c.domain == "pipe") => {
                return None;
            }
            Category::MechanicalEquipment
                if connectors
                    .iter()
                    .any(|c| c.flow == "in" && c.class == "heating_supply") =>
            {
                Self::Radiator
            }
            Category::MechanicalEquipment
                if connectors.iter().all(|c| c.class.is_empty())
                    && has("pipe", "in")
                    && has("pipe", "out") =>
            {
                Self::Pump
            }
            _ => return None,
        })
    }

    /// Whether the symbol stands on a wall face.
    #[must_use]
    pub const fn on_wall(self) -> bool {
        matches!(
            self,
            Self::Socket
                | Self::Switch
                | Self::Board
                | Self::Data
                | Self::TvOutlet
                | Self::WallLight
                | Self::EmergencyLight
                | Self::ExitSign
                | Self::Thermostat
                | Self::Intercom
                | Self::CallPoint
                | Self::Siren
                | Self::AlarmPanel
                | Self::HoseReel
                | Self::Extinguisher
        )
    }

    /// Whether the symbol adds lines to the true outline instead of standing for it.
    #[must_use]
    pub const fn true_size(self) -> bool {
        matches!(
            self,
            Self::Radiator
                | Self::SupplyTerminal
                | Self::ExtractTerminal
                | Self::Damper
                | Self::FireDamper
                | Self::Silencer
                | Self::DuctUnit
        )
    }

    /// The middle of the symbol from its foot and the radius that holds it, in millimeters of
    /// paper.
    #[must_use]
    pub const fn reach(self) -> (f64, f64) {
        match self {
            Self::Socket => (2.1, 1.9),
            Self::Switch => (1.1, 1.2),
            Self::Luminaire => (0.0, 2.0),
            Self::Board => (1.5, 2.5),
            Self::Junction => (0.0, 1.1),
            Self::Data => (1.8, 1.8),
            Self::Alarm => (0.0, 2.0),
            sign if sign.on_wall() => (1.6, 1.8),
            _ => (0.0, 1.5),
        }
    }

    /// The strokes of the symbol in meters about its foot, x along the wall and y into the room.
    /// `paper` is meters of the model per millimeter of paper, `half` half the true width and
    /// depth. The first stroke is the body, which a click inside picks.
    #[must_use]
    pub fn strokes(self, paper: f64, half: [f64; 2]) -> Vec<Stroke> {
        let [w, d] = half;
        let mm: Vec<Stroke> = match self {
            Self::Socket => vec![
                (vec![[-1.8, 3.0, 1.0], [1.8, 3.0, 0.0]], false),
                line(&[[0.0, 0.0], [0.0, 1.2]]),
                line(&[[-1.8, 1.2], [1.8, 1.2]]),
            ],
            Self::Switch => vec![
                circle([0.0, 1.1], 0.9),
                line(&[[0.64, 1.74], [2.5, 3.6], [3.3, 2.8]]),
            ],
            Self::Luminaire => {
                const D: f64 = 1.414;
                vec![
                    circle([0.0, 0.0], 2.0),
                    line(&[[-D, -D], [D, D]]),
                    line(&[[-D, D], [D, -D]]),
                ]
            }
            Self::Board => {
                let mut out = vec![
                    closed(&[[-4.0, 0.0], [4.0, 0.0], [4.0, 3.0], [-4.0, 3.0]]),
                    line(&[[-4.0, 0.0], [4.0, 3.0]]),
                ];
                // The half under the diagonal is filled by lines closer than the pen is wide.
                for k in 1..40 {
                    let x = -4.0 + 0.2 * f64::from(k);
                    out.push(line(&[[x, 0.0], [x, 0.375 * (x + 4.0)]]));
                }
                out
            }
            Self::Junction => vec![circle([0.0, 0.0], 1.1), circle([0.0, 0.0], 0.2)],
            Self::Data => vec![
                closed(&[[-1.6, 0.8], [1.6, 0.8], [0.0, 3.4]]),
                line(&[[0.0, 0.0], [0.0, 0.8]]),
            ],
            Self::Alarm => vec![
                closed(&[[-1.8, -1.8], [1.8, -1.8], [1.8, 1.8], [-1.8, 1.8]]),
                circle([0.0, 0.0], 0.9),
            ],
            Self::Valve => vec![closed(&[
                [-2.0, -1.2],
                [2.0, 1.2],
                [2.0, -1.2],
                [-2.0, 1.2],
            ])],
            Self::Pump => vec![
                circle([0.0, 0.0], 2.2),
                line(&[[-1.1, 1.9], [2.2, 0.0], [-1.1, -1.9]]),
            ],
            Self::Drain => vec![
                circle([0.0, 0.0], 1.5),
                line(&[[-1.06, -1.06], [1.06, 1.06]]),
            ],
            Self::Sprinkler => vec![circle([0.0, 0.0], 1.2), circle([0.0, 0.0], 0.25)],
            Self::Radiator => {
                // Fins across its depth.
                let pitch = 1.5 * paper;
                let count = (2.0 * w / pitch).floor().clamp(1.0, 40.0);
                let step = 2.0 * w / count;
                let mut out = vec![closed(&[[-w, -d], [w, -d], [w, d], [-w, d]])];
                let mut x = -w + step;
                while x < w - step / 2.0 {
                    out.push(line(&[[x, -d], [x, d]]));
                    x += step;
                }
                return out;
            }
            Self::Damper | Self::FireDamper | Self::Silencer | Self::DuctUnit => {
                return in_duct(self, w, d);
            }
            Self::SupplyTerminal => {
                return vec![
                    closed(&[[-w, -d], [w, -d], [w, d], [-w, d]]),
                    line(&[[-w, -d], [w, d]]),
                    line(&[[-w, d], [w, -d]]),
                ];
            }
            Self::ExtractTerminal => {
                return vec![
                    closed(&[[-w, -d], [w, -d], [w, d], [-w, d]]),
                    line(&[[-w, -d], [w, d]]),
                ];
            }
            other => device_strokes(other),
        };
        mm.into_iter()
            .map(|(points, close)| {
                let points = points
                    .into_iter()
                    .map(|[x, y, b]| [x * paper, y * paper, b])
                    .collect();
                (points, close)
            })
            .collect()
    }
}

/// Where the symbol of a component stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// What it is.
    pub sign: Sign,
    /// The foot: on the wall face for a symbol of a wall, else the middle of the device.
    pub foot: [f64; 2],
    /// The direction into the room (the y of the symbol), a unit vector.
    pub into: [f64; 2],
    /// Half the true width and depth.
    pub half: [f64; 2],
    /// Whether it stands on a wall.
    pub walled: bool,
}

impl Place {
    /// The point of the symbol at `p` of its own frame, in meters.
    #[must_use]
    pub fn point(&self, p: [f64; 2]) -> [f64; 2] {
        let [nx, ny] = self.into;
        // The x axis lies right of the y axis, so bulges keep their sense.
        [
            self.foot[0] + ny * p[0] + nx * p[1],
            self.foot[1] - nx * p[0] + ny * p[1],
        ]
    }

    /// The middle of the symbol and the radius that holds it, in meters.
    #[must_use]
    pub fn middle(&self, paper: f64) -> ([f64; 2], f64) {
        if self.sign.true_size() {
            return (self.foot, self.half[0].min(self.half[1]));
        }
        let (up, r) = self.sign.reach();
        (self.point([0.0, up * paper]), r * paper)
    }
}

/// What the symbols of one storey are placed with: the families that have one and the walls.
pub struct Signs {
    /// The symbol of each family type.
    types: BTreeMap<ObjectId, Sign>,
    /// The outline of each wall of the storey.
    walls: Vec<Vec<[f64; 2]>>,
    /// The box of each family type placed as it is (and mirrored): a family is evaluated once
    /// for all its devices.
    boxes: RefCell<BTreeMap<(ObjectId, bool), Option<LocalBox>>>,
}

/// The least and most x and y of a device about its origin, in its own directions.
type LocalBox = ([f64; 2], [f64; 2]);

fn local_box(snapshot: &Snapshot, component: &Component) -> Option<LocalBox> {
    let placed = loaded::place(snapshot, component).ok()?;
    let (sin, cos) = component.rotation.sin_cos();
    let [ox, oy] = component.origin;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for v in placed.solids.iter().flat_map(|s| s.solid.vertices()) {
        let (x, y) = (v.x - ox, v.y - oy);
        let local = [x * cos + y * sin, y * cos - x * sin];
        for i in 0..2 {
            lo[i] = lo[i].min(local[i]);
            hi[i] = hi[i].max(local[i]);
        }
    }
    lo[0].is_finite().then_some((lo, hi))
}

fn nearest(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> ([f64; 2], f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 < 1.0e-18 {
        0.0
    } else {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
    };
    let q = [a[0] + d[0] * t, a[1] + d[1] * t];
    (q, (p[0] - q[0]).hypot(p[1] - q[1]))
}

fn edges(polygon: &[[f64; 2]]) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
    polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b))
}

impl Signs {
    /// The symbols and walls of `storey`.
    #[must_use]
    pub fn of(snapshot: &Snapshot, storey: ObjectId) -> Self {
        let families: BTreeMap<ObjectId, Sign> = loaded::families(snapshot)
            .iter()
            .filter_map(|f| {
                let d = f.definition().ok()?;
                Some((f.record, Sign::of(&d.header, &d.connectors)?))
            })
            .collect();
        let types = loaded::family_types(snapshot)
            .iter()
            .filter_map(|t| Some((t.id, *families.get(&t.family)?)))
            .collect();
        let walls = spatial::walls(snapshot, storey)
            .iter()
            .filter(|w| !crate::phase::is_demolished(snapshot, w.id))
            .filter_map(|w| Wall::of(snapshot, w))
            .map(|w| w.plain_outline())
            .collect();
        Self {
            types,
            walls,
            boxes: RefCell::default(),
        }
    }

    /// The box of a component in its own directions, kept for the types placed as they are.
    fn local_box(&self, snapshot: &Snapshot, component: &Component) -> Option<LocalBox> {
        if !component.values.is_empty() {
            return local_box(snapshot, component);
        }
        *self
            .boxes
            .borrow_mut()
            .entry((component.family_type, component.mirror))
            .or_insert_with(|| local_box(snapshot, component))
    }

    /// The box of a component on the plan.
    pub(super) fn bounds(&self, snapshot: &Snapshot, component: &Component) -> Option<[f64; 4]> {
        let (lo, hi) = self.local_box(snapshot, component)?;
        let (sin, cos) = component.rotation.sin_cos();
        let [ox, oy] = component.origin;
        let corners = [
            [lo[0], lo[1]],
            [hi[0], lo[1]],
            [hi[0], hi[1]],
            [lo[0], hi[1]],
        ]
        .map(|[x, y]| [ox + x * cos - y * sin, oy + x * sin + y * cos]);
        Some(corners.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        ))
    }

    /// The walls' outlines.
    #[must_use]
    pub fn walls(&self) -> &[Vec<[f64; 2]>] {
        &self.walls
    }

    /// The distance from `p` to the nearest wall face, with that point of the face and the
    /// direction from the wall there.
    #[must_use]
    pub fn face(&self, p: [f64; 2]) -> Option<(f64, [f64; 2], [f64; 2])> {
        let mut best = None::<(f64, [f64; 2], [f64; 2], _)>;
        for wall in &self.walls {
            for (a, b) in edges(wall) {
                let (q, d) = nearest(p, a, b);
                let l = (b[0] - a[0]).hypot(b[1] - a[1]);
                if l > 1.0e-6 && best.is_none_or(|x: (f64, _, _, &Vec<[f64; 2]>)| d < x.0) {
                    best = Some((d, q, [(a[1] - b[1]) / l, (b[0] - a[0]) / l], wall));
                }
            }
        }
        let (d, q, n, wall) = best?;
        let probe = [q[0] + n[0] * 0.005, q[1] + n[1] * 0.005];
        let n = if super::inside(wall, probe) {
            [-n[0], -n[1]]
        } else {
            n
        };
        Some((d, q, n))
    }

    /// Where the symbol of `component` stands; `None` for one without a symbol.
    #[must_use]
    pub fn place(&self, snapshot: &Snapshot, component: &Component) -> Option<Place> {
        let sign = *self.types.get(&component.family_type)?;
        let (sin, cos) = component.rotation.sin_cos();
        let (lo, hi) = self.local_box(snapshot, component)?;
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let mid = [
            component.origin[0] + mid[0] * cos - mid[1] * sin,
            component.origin[1] + mid[0] * sin + mid[1] * cos,
        ];
        let half = [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0];
        let face = sign
            .on_wall()
            .then(|| self.face(mid))
            .flatten()
            .filter(|f| f.0 <= WALL_REACH);
        let (foot, into) = face.map_or((mid, [-sin, cos]), |f| (f.1, f.2));
        Some(Place {
            sign,
            foot,
            into,
            half,
            walled: face.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::family::library;

    #[test]
    fn each_service_family_has_the_symbol_of_its_kind() {
        let cases = [
            ("socket", Some(Sign::Socket)),
            ("light_switch", Some(Sign::Switch)),
            ("luminaire", Some(Sign::Luminaire)),
            ("panel_board", Some(Sign::Board)),
            ("junction_box", Some(Sign::Junction)),
            ("radiator", Some(Sign::Radiator)),
            ("panel_radiator", Some(Sign::Radiator)),
            ("supply_diffuser", Some(Sign::SupplyTerminal)),
            ("return_grille", Some(Sign::ExtractTerminal)),
            ("supply_valve", Some(Sign::SupplyTerminal)),
            ("extract_valve", Some(Sign::ExtractTerminal)),
            ("valve", Some(Sign::Valve)),
            ("pump", Some(Sign::Pump)),
            ("floor_drain", Some(Sign::Drain)),
            ("sprinkler", Some(Sign::Sprinkler)),
            ("check_valve", Some(Sign::CheckValve)),
            ("fire_damper", Some(Sign::FireDamper)),
            ("smoke_detector", Some(Sign::SmokeDetector)),
            ("fire_alarm_panel", Some(Sign::AlarmPanel)),
            ("fire_extinguisher", Some(Sign::Extinguisher)),
            ("pull_box", Some(Sign::Junction)),
            ("manifold", None),
            ("flexible_connector", None),
            ("boiler", None),
            ("fan_coil", None),
            ("air_handling_unit", None),
            ("wc", None),
            ("washbasin", None),
        ];
        for (key, sign) in cases {
            let found = library::definition(key, false).ok().flatten();
            assert!(found.is_some(), "{key}");
            let found = found.and_then(|d| Sign::of(&d.header, &d.connectors));
            assert_eq!(found, sign, "{key}");
        }
    }

    #[test]
    fn a_symbol_on_a_wall_stands_off_its_face_into_the_room() {
        // A wall along x with its room above: the socket's arc opens upward, three millimeters.
        let place = Place {
            sign: Sign::Socket,
            foot: [1.0, 2.0],
            into: [0.0, 1.0],
            half: [0.04, 0.02],
            walled: true,
        };
        assert_eq!(place.point([0.5, 0.25]), [1.5, 2.25]);
        let (middle, r) = place.middle(0.05);
        assert!((middle[1] - 2.105).abs() < 1e-9 && (r - 0.095).abs() < 1e-9);
    }
}
