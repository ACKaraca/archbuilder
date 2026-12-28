//! The legend of the mechanical and electrical plans on a sheet: the symbols and systems that
//! occur on them, each with its name, as lines and texts in millimeters of paper.

use std::collections::BTreeMap;

use arc_base::{Cancel, Color, ObjectId};
use arc_doc::Snapshot;
use arc_geom::Curve2;

use super::services::{bent, dash_pieces, risers, system_line};
use super::symbols::{Sign, Signs, Stroke};
use crate::defaults::system_class;
use crate::family::loaded::Component;
use crate::run::{Class, Domain};
use crate::{sheet, spatial, types};

/// The height of a row, of the title above the rows and the width of the samples.
const ROW: f64 = 6.0;
const HEAD: f64 = 8.0;
const SAMPLE: f64 = 20.0;
const TEXT: f64 = 2.5;

/// What a row of a legend explains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A device's symbol.
    Sign(Sign),
    /// The arcs between the devices of a circuit.
    Wiring,
    /// The arrow toward the board.
    HomeRun,
    /// The line of a system, or of the runs of a domain that have none.
    Run(Domain, Option<Class>),
    /// Where a pipe or duct rises or falls.
    Riser,
}

impl Key {
    /// Its place among the rows.
    fn order(self) -> (u8, u8) {
        match self {
            Self::Sign(s) => (0, s as u8),
            Self::Wiring => (1, 0),
            Self::HomeRun => (1, 1),
            Self::Run(domain, class) => (2, class.map_or(100 + domain as u8, |c| c as u8)),
            Self::Riser => (3, 0),
        }
    }

    /// Its name in `language` (`tr` for Turkish, anything else English).
    fn name(self, language: &str) -> &'static str {
        let (en, tr) = match self {
            Self::Run(_, Some(class)) => return system_class(language, class),
            Self::Run(domain, None) => match domain {
                Domain::Duct => ("Duct", "Hava kanalı"),
                Domain::Pipe => ("Pipe", "Boru"),
                Domain::Tray => ("Cable tray", "Kablo tavası"),
                Domain::Conduit => ("Conduit", "Kablo borusu"),
            },
            Self::Wiring => ("Circuit wiring", "Devre hattı"),
            Self::HomeRun => ("Home run (board/circuit)", "Panoya giden hat (pano/devre)"),
            Self::Riser => ("Riser", "Kolon"),
            Self::Sign(sign) => match sign {
                Sign::Socket => ("Socket outlet", "Priz"),
                Sign::Switch => ("Light switch", "Anahtar"),
                Sign::Luminaire => ("Luminaire", "Aydınlatma armatürü"),
                Sign::Board => ("Distribution board", "Dağıtım panosu"),
                Sign::Junction => ("Junction box", "Buat"),
                Sign::Data => ("Data outlet", "Veri prizi"),
                Sign::Alarm => ("Fire alarm device", "Yangın algılama cihazı"),
                Sign::Radiator => ("Radiator", "Radyatör"),
                Sign::SupplyTerminal => ("Supply air terminal", "Üfleme menfezi"),
                Sign::ExtractTerminal => ("Extract air terminal", "Emiş menfezi"),
                Sign::Valve => ("Valve", "Vana"),
                Sign::Pump => ("Pump", "Pompa"),
                Sign::Drain => ("Floor drain", "Yer süzgeci"),
                Sign::Sprinkler => ("Sprinkler", "Sprinkler"),
                Sign::BallValve => ("Ball valve", "Küresel vana"),
                Sign::CheckValve => ("Check valve", "Çekvalf"),
                Sign::BalancingValve => ("Balancing valve", "Balans vanası"),
                Sign::ControlValve => ("Motorized valve", "Motorlu vana"),
                Sign::Reducer => ("Pressure reducing valve", "Basınç düşürücü vana"),
                Sign::Strainer => ("Strainer", "Pislik tutucu"),
                Sign::Meter => ("Meter", "Sayaç"),
                Sign::Damper => ("Volume damper", "Hava ayar damperi"),
                Sign::FireDamper => ("Fire or smoke damper", "Yangın veya duman damperi"),
                Sign::Silencer => ("Duct silencer", "Kanal susturucusu"),
                Sign::Fan => ("Fan", "Fan"),
                Sign::DuctUnit => ("Duct heater or filter", "Kanal ısıtıcısı veya filtresi"),
                Sign::WallLight => ("Wall light", "Aplik"),
                Sign::EmergencyLight => ("Emergency light", "Acil aydınlatma armatürü"),
                Sign::ExitSign => ("Exit sign", "Acil çıkış levhası"),
                Sign::MotionSensor => ("Motion sensor", "Hareket sensörü"),
                Sign::Thermostat => ("Thermostat", "Oda termostatı"),
                Sign::TvOutlet => ("TV outlet", "TV prizi"),
                Sign::AccessPoint => ("Wireless access point", "Kablosuz erişim noktası"),
                Sign::Camera => ("Security camera", "Güvenlik kamerası"),
                Sign::Intercom => ("Intercom", "Görüntülü diyafon"),
                Sign::SmokeDetector => ("Smoke detector", "Duman dedektörü"),
                Sign::HeatDetector => ("Heat detector", "Isı dedektörü"),
                Sign::CallPoint => ("Fire alarm call point", "Yangın ihbar butonu"),
                Sign::Siren => ("Fire alarm siren", "Yangın sireni"),
                Sign::AlarmPanel => ("Fire alarm panel", "Yangın alarm santrali"),
                Sign::HoseReel => ("Fire hose cabinet", "Yangın dolabı"),
                Sign::Extinguisher => ("Fire extinguisher", "Yangın söndürücü"),
            },
        };
        if language.starts_with("tr") { tr } else { en }
    }
}

/// The rows the legend of the sheet of `viewport` needs, with the color of each: what the plans of
/// that sheet with the mechanical or electrical discipline draw.
#[must_use]
pub fn keys(snapshot: &Snapshot, viewport: ObjectId) -> Vec<(Key, Color)> {
    let Some(sheet) = spatial::get(snapshot, viewport).and_then(|v| v.header.owner) else {
        return Vec::new();
    };
    let mut found: BTreeMap<(u8, u8), (Key, Color)> = BTreeMap::new();
    let mut add = |key: Key, color: Color| {
        found.entry(key.order()).or_insert((key, color));
    };
    for placed in sheet::viewports(snapshot, sheet) {
        let view = placed.viewport.view;
        let Some(electrical) = super::services::discipline(snapshot, view) else {
            continue;
        };
        let Some(object) = spatial::get(snapshot, view) else {
            continue;
        };
        let Some(drawing) = crate::drawing::view_drawing(snapshot, &object, &Cancel::new()) else {
            continue;
        };
        let mut ids: Vec<ObjectId> = drawing.primitives.iter().map(|p| p.source).collect();
        ids.sort_unstable();
        ids.dedup();
        let signs = object.header.owner.map(|s| Signs::of(snapshot, s));
        for id in ids {
            let Some(source) = spatial::get(snapshot, id) else {
                continue;
            };
            match spatial::type_of(snapshot, id).as_deref() {
                Some(types::COMPONENT) => {
                    let sign = Component::of(&source)
                        .and_then(|c| signs.as_ref()?.place(snapshot, &c))
                        .map(|p| p.sign);
                    if let Some(sign) = sign {
                        add(Key::Sign(sign), Color::BLACK);
                    }
                }
                Some(types::CIRCUIT) if electrical => {
                    add(Key::Wiring, Color::BLACK);
                    add(Key::HomeRun, Color::BLACK);
                }
                Some(types::RUN) => {
                    let Some(d) = crate::run::derived(snapshot, &source) else {
                        continue;
                    };
                    let class = d.system.as_ref().map(|s| s.class);
                    let color = if electrical { Color::BLACK } else { d.color() };
                    add(Key::Run(d.run.domain, class), color);
                    if !electrical && !risers(&d.run).is_empty() {
                        add(Key::Riser, Color::BLACK);
                    }
                }
                _ => {}
            }
        }
    }
    found.into_values().collect()
}

/// A drawn legend, in millimeters from its top left corner with y up, so everything lies at y 0 or
/// below.
#[derive(Debug, Clone, Default)]
pub struct Legend {
    /// Lines with their color and width.
    pub strokes: Vec<(Curve2, Color, f64)>,
    /// Texts by their left middle point, with their height.
    pub texts: Vec<([f64; 2], &'static str, f64)>,
    /// The width taken.
    pub width: f64,
    /// The height taken.
    pub height: f64,
}

/// The legend of `keys` in `language`; empty without any.
#[must_use]
pub fn legend(keys: &[(Key, Color)], language: &str) -> Legend {
    let mut out = Legend::default();
    if keys.is_empty() {
        return out;
    }
    let chars = keys
        .iter()
        .map(|(k, _)| k.name(language).chars().count())
        .max()
        .unwrap_or(0);
    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    out.width = SAMPLE + 0.6 * TEXT * count(chars) + 3.0;
    out.height = HEAD + ROW * count(keys.len()) + 1.0;
    let title = if language.starts_with("tr") {
        "Lejant"
    } else {
        "Legend"
    };
    out.texts.push(([3.0, -HEAD / 2.0], title, 3.5));
    let (w, h) = (out.width, out.height);
    let frame = [[0.0, 0.0], [w, 0.0], [w, -h], [0.0, -h]];
    out.line(&frame, true, Color::BLACK, 0.35);
    out.line(&[[0.0, -HEAD], [w, -HEAD]], false, Color::BLACK, 0.18);
    for (row, (key, color)) in keys.iter().enumerate() {
        let y = -HEAD - ROW * (count(row) + 0.5);
        sample(&mut out, *key, *color, y);
        out.texts.push(([SAMPLE, y], key.name(language), TEXT));
    }
    out
}

impl Legend {
    fn add(&mut self, stroke: &Stroke, at: [f64; 2], color: Color, width: f64) {
        if let Some(c) = bent(stroke, |p| [at[0] + p[0], at[1] + p[1]]) {
            self.strokes.push((c, color, width));
        }
    }

    fn line(&mut self, points: &[[f64; 2]], closed: bool, color: Color, width: f64) {
        let stroke = (points.iter().map(|p| [p[0], p[1], 0.0]).collect(), closed);
        self.add(&stroke, [0.0, 0.0], color, width);
    }
}

/// The sample of `key` in the row whose middle is at `y`.
fn sample(out: &mut Legend, key: Key, color: Color, y: f64) {
    match key {
        Key::Sign(sign) => {
            let half = match sign {
                Sign::Radiator => [6.0, 1.2],
                _ => [2.0, 2.0],
            };
            // The middle of the symbol in its own frame.
            let middle = match sign {
                Sign::Socket => [0.0, 1.5],
                Sign::Switch => [1.2, 1.9],
                s if s.true_size() => [0.0, 0.0],
                s => [0.0, s.reach().0],
            };
            let at = [SAMPLE / 2.0 - middle[0], y - middle[1]];
            for stroke in sign.strokes(1.0, half) {
                out.add(&stroke, at, color, 0.18);
            }
        }
        Key::Wiring => {
            let arc = (vec![[4.0, y - 1.0, -0.3], [16.0, y - 1.0, 0.0]], false);
            out.add(&arc, [0.0, 0.0], color, 0.18);
        }
        Key::HomeRun => {
            let arc = (vec![[4.0, y - 1.0, -0.2], [15.0, y, 0.0]], false);
            out.add(&arc, [0.0, 0.0], color, 0.18);
            out.line(
                &[[13.0, y + 0.9], [15.0, y], [13.6, y - 1.6]],
                false,
                color,
                0.18,
            );
        }
        Key::Run(domain, class) => {
            let (pattern, width) = system_line(class);
            // A duct is drawn by its two sides.
            let sides: &[f64] = if domain == Domain::Duct {
                &[-1.0, 1.0]
            } else {
                &[0.0]
            };
            for side in sides {
                let ends = (
                    vec![[2.0, y + side, 0.0], [SAMPLE - 3.0, y + side, 0.0]],
                    false,
                );
                if let Some(line) = bent(&ends, |p| p) {
                    for piece in dash_pieces(&line, pattern, 1.0) {
                        out.strokes.push((piece, color, width));
                    }
                }
            }
        }
        Key::Riser => {
            let r = 1.1;
            let circle = (vec![[-r, 0.0, 1.0], [r, 0.0, 1.0]], true);
            out.add(&circle, [SAMPLE / 2.0, y], color, 0.25);
            out.line(
                &[
                    [SAMPLE / 2.0 - 1.5 * r, y - 1.5 * r],
                    [SAMPLE / 2.0 + 1.5 * r, y + 1.5 * r],
                ],
                false,
                color,
                0.25,
            );
        }
    }
}
