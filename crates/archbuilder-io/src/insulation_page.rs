//! `archbuilder.envelope.save_report`: the heat insulation report of the building
//! ([`archbuilder_model::insulation`]) as a page that a browser shows and prints: the verdict, the
//! windows and the energy of the year, and for every wall, roof and floor on the ground its
//! section, its layers with their resistances, and January through it. One file without a script.

use std::fmt::Write as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use archbuilder_commands::export_file;
use archbuilder_commands::structure::language;
use archbuilder_model::envelope::Point;
use archbuilder_model::insulation::{self, Check, Held, Part};
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::presentation::escaped;
use crate::time::iso8601;

/// The identifier of the command.
pub const SAVE_REPORT: &str = "archbuilder.envelope.save_report";

/// Parameters of `archbuilder.envelope.save_report`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveReport {
    /// The file to write (`.html`).
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
}

/// What `archbuilder.envelope.save_report` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ReportSaved {
    /// The build-ups in the report.
    pub parts: usize,
    /// Whether the building passes.
    pub passes: bool,
}

const STYLE: &str = "\
body{margin:0 auto;max-width:900px;padding:24px;font:14px system-ui,sans-serif;color:#222}\
h1{font-size:22px;margin:0 0 4px}h2{font-size:17px;margin:28px 0 6px}p{margin:4px 0}\
table{border-collapse:collapse;width:100%;margin:6px 0}\
th,td{border:1px solid #bbb;padding:4px 8px;text-align:left}th{background:#f0f0ee}\
td.n,th.n{text-align:right}.ok{color:#1b6e2c}.no{color:#b3261e}.note{color:#555;font-size:12px}\
section{break-inside:avoid}svg{width:100%;height:auto}";

/// The names of the uses of [`insulation::USES`], in English and Turkish.
const USES: [[&str; 2]; 18] = [
    ["Detached house", "Müstakil konut"],
    ["Apartment building", "Apartman"],
    ["Office", "Ofis, büro"],
    ["School", "Eğitim ve öğretim binası"],
    ["Hospital", "Hastane"],
    ["Restaurant", "Restoran, lokanta"],
    ["Hotel", "Konaklama binası"],
    ["Shops", "Ticari bina"],
    [
        "Place of worship or sports hall",
        "İbadethane veya spor tesisi",
    ],
    ["Assembly building", "Toplanma amaçlı bina"],
    ["Industrial building", "Endüstriyel bina"],
    ["Barracks", "Kışla"],
    ["Prison", "Ceza ve tutuk evi"],
    ["Museum or gallery", "Müze veya galeri"],
    ["Airport", "Hava limanı"],
    ["Railway station", "Demiryolu garı"],
    ["Indoor pool", "Kapalı yüzme havuzu"],
    ["Storage building", "Depo"],
];

/// The writer of a page in one of the two languages.
struct Page {
    out: String,
    turkish: bool,
}

impl Page {
    fn say(&self, words: [&'static str; 2]) -> &'static str {
        words[usize::from(self.turkish)]
    }

    fn number(&self, value: f64, decimals: usize) -> String {
        let text = format!("{value:.decimals$}");
        if self.turkish {
            text.replace('.', ",")
        } else {
            text
        }
    }

    fn known(&self, value: Option<f64>, decimals: usize) -> String {
        value.map_or_else(|| "–".to_owned(), |v| self.number(v, decimals))
    }

    fn add(&mut self, text: &str) {
        self.out.push_str(text);
    }

    /// A row of cells; those from `numbers` on are numbers.
    fn row(&mut self, tag: &str, cells: &[String], numbers: usize) {
        self.add("<tr>");
        for (k, cell) in cells.iter().enumerate() {
            let class = if k >= numbers { " class=\"n\"" } else { "" };
            // Writing to a text does not fail.
            let _ = write!(self.out, "<{tag}{class}>{cell}</{tag}>");
        }
        self.add("</tr>\n");
    }

    fn verdict(&self, good: bool) -> String {
        let (class, words) = if good {
            ("ok", ["Sufficient", "Uygun"])
        } else {
            ("no", ["Not sufficient", "Uygun değil"])
        };
        format!("<b class=\"{class}\">{}</b>", self.say(words))
    }

    /// The verdict of a part; without the conductivity of every layer there is none.
    fn held(&self, part: &Held) -> String {
        if part.u.is_some() {
            return self.verdict(part.enough());
        }
        let words = [
            "Not known: a layer has no conductivity",
            "Bilinmiyor: bir katmanın ısı iletkenliği yok",
        ];
        format!("<b class=\"no\">{}</b>", self.say(words))
    }

    /// The values that are held against a limit.
    fn summary(&mut self, check: &Check) {
        self.add("<table>");
        let head = [
            self.say(["Part", "Yapı elemanı"]),
            self.say(["Value", "Değer"]),
            self.say(["Limit", "Sınır"]),
            self.say(["Result", "Sonuç"]),
        ];
        self.row("th", &head.map(str::to_owned), usize::MAX);
        for p in &check.parts {
            let cells = [
                format!("{}: {}", self.part(p.part), escaped(&p.figures.name)),
                format!("U = {} W/m²K", self.known(p.u, 2)),
                format!("≤ {}", self.number(p.limit, 2)),
                self.held(p),
            ];
            self.row("td", &cells, usize::MAX);
        }
        let cells = [
            self.say(["Windows", "Pencereler"]).to_owned(),
            format!("U = {} W/m²K", self.number(check.window.0, 2)),
            format!("≤ {}", self.number(check.window.1, 2)),
            self.verdict(check.window_enough()),
        ];
        self.row("td", &cells, usize::MAX);
        if check.area > 0.0 {
            let [heating, cooling] = check.energy;
            let cells = [
                self.say([
                    "Energy for heating and cooling",
                    "Isıtma ve soğutma enerjisi ihtiyacı",
                ])
                .to_owned(),
                format!(
                    "{} + {} = {} kWh/m²",
                    self.number(heating, 1),
                    self.number(cooling, 1),
                    self.number(heating + cooling, 1)
                ),
                format!("≤ {}", self.number(check.most, 0)),
                self.verdict(check.energy_enough()),
            ];
            self.row("td", &cells, usize::MAX);
        }
        self.add("</table>\n");
        if check.area <= 0.0 {
            let words = [
                "There are no rooms in the model, so the energy of the year is not known.",
                "Modelde oda olmadığı için yıllık enerji ihtiyacı hesaplanamadı.",
            ];
            let _ = writeln!(self.out, "<p class=\"no\">{}</p>", self.say(words));
        }
    }

    fn part(&self, part: Part) -> &'static str {
        self.say(match part {
            Part::Wall => ["Outside wall", "Dış duvar"],
            Part::Roof => ["Roof", "Çatı"],
            Part::Ground => ["Floor on the ground", "Zemine oturan döşeme"],
        })
    }

    /// A build-up: its section, its layers and its damp.
    fn build_up(&mut self, p: &Held) {
        let _ = writeln!(
            self.out,
            "<section><h2>{}: {}</h2>",
            self.part(p.part),
            escaped(&p.figures.name)
        );
        self.section(p);
        self.add("<table>");
        let head = [
            self.say(["Layer, from the inside", "Katman, içten dışa"]),
            self.say(["Thickness (cm)", "Kalınlık (cm)"]),
            "λ (W/mK)",
            "R (m²K/W)",
        ];
        self.row("th", &head.map(str::to_owned), 1);
        let surface = |page: &mut Self, words, r: f64| {
            let cells = [
                page.say(words).to_owned(),
                String::new(),
                String::new(),
                page.number(r, 2),
            ];
            page.row("td", &cells, 1);
        };
        surface(self, ["Surface inside", "İç yüzey"], p.surfaces[0]);
        for (k, l) in p.layers.iter().enumerate() {
            let cells = [
                format!("{}. {}", k + 1, escaped(&l.material)),
                self.number(l.thickness * 100.0, 1),
                self.known(l.conductivity, 3),
                self.known(l.resistance(), 3),
            ];
            self.row("td", &cells, 1);
        }
        if p.surfaces[1] > 0.0 {
            surface(self, ["Surface outside", "Dış yüzey"], p.surfaces[1]);
        }
        self.add("</table>\n");
        let _ = writeln!(
            self.out,
            "<p>U = <b>{}</b> W/m²K, {} {} W/m²K. {}</p>",
            self.known(p.u, 2),
            self.say(["recommended at most", "tavsiye edilen en çok"]),
            self.number(p.limit, 2),
            self.held(p)
        );
        if let Some(missing) = p.missing() {
            let thick = self.number((missing * 100.0).ceil(), 0);
            let conductivity = self.number(insulation::INSULATION, 3);
            let line = if self.turkish {
                format!("λ = {conductivity} W/mK olan yalıtımdan {thick} cm daha gerekir.")
            } else {
                format!("{thick} cm more insulation of λ = {conductivity} W/mK is needed.")
            };
            let _ = writeln!(self.out, "<p class=\"no\">{line}</p>");
        }
        self.damp(p);
        self.add("</section>\n");
    }

    fn damp(&mut self, p: &Held) {
        if !p.figures.outside || p.u.is_none() {
            return;
        }
        let line = match &p.figures.damp {
            None => self
                .say(["No water condenses in it.", "İçinde yoğuşma olmaz."])
                .to_owned(),
            Some(d) => {
                let (most, left) = (
                    self.number(d.most * 1000.0, 0),
                    self.number(d.left * 1000.0, 0),
                );
                if self.turkish {
                    format!("Kışın en çok {most} g/m² su yoğuşur; yaz sonunda {left} g/m² kalır.")
                } else {
                    format!(
                        "At most {most} g/m² of water condenses in winter; {left} g/m² is left \
                         after summer."
                    )
                }
            }
        };
        let _ = writeln!(
            self.out,
            "<p>{line} {}</p>",
            self.verdict(p.figures.dries())
        );
        let mold = self.say(["Mold on the inner surface", "İç yüzeyde küf"]);
        let _ = writeln!(
            self.out,
            "<p>{mold}: {}</p>",
            self.verdict(p.figures.clean())
        );
        self.january(&p.figures.january);
    }

    /// The layers side by side, the inside on the left.
    fn section(&mut self, p: &Held) {
        const COLORS: [&str; 5] = ["#d9d4c7", "#c9c9c9", "#efe3b8", "#d8b9a4", "#e8e8e8"];
        let deep: f64 = p.layers.iter().map(|l| l.thickness).sum();
        if deep <= 0.0 {
            return;
        }
        self.add("<svg viewBox=\"0 0 900 90\" role=\"img\" aria-hidden=\"true\">");
        let mut x = 0.0;
        for (k, l) in p
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.thickness > 0.0)
        {
            let wide = l.thickness / deep * 898.0;
            // What keeps the heat is yellow; the numbers are those of the table.
            let color = if l.conductivity.is_some_and(|c| c <= 0.065) {
                "#ffe27a"
            } else {
                COLORS[k % COLORS.len()]
            };
            let _ = write!(
                self.out,
                "<rect x=\"{:.1}\" y=\"1\" width=\"{wide:.1}\" height=\"88\" fill=\"{color}\" \
                 stroke=\"#555\"/><text x=\"{:.1}\" y=\"50\" text-anchor=\"middle\" \
                 font-size=\"14\">{}</text>",
                1.0 + x,
                1.0 + x + wide / 2.0,
                k + 1
            );
            x += wide;
        }
        self.add("</svg>\n");
    }

    /// January from the inside to the outside: the temperature, and the pressure of the vapor
    /// under that of saturation.
    fn january(&mut self, points: &[Point]) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let deep = last.depth.max(1.0e-6);
        let top = points.iter().fold(1.0_f64, |a, p| a.max(p.saturation));
        let line = |of: &dyn Fn(&Point) -> f64| {
            points.iter().fold(String::new(), |mut out, p| {
                let _ = write!(
                    out,
                    "{:.1},{:.1} ",
                    1.0 + p.depth / deep * 898.0,
                    159.0 - of(p).clamp(0.0, 1.0) * 150.0
                );
                out
            })
        };
        let (warm, cold) = (first.temperature, last.temperature.min(0.0));
        let range = (warm - cold).max(1.0);
        let curves = [
            (line(&|p| (p.temperature - cold) / range), "#c2410c"),
            (line(&|p| p.saturation / top), "#777"),
            (line(&|p| p.vapor / top), "#1d5fa8"),
        ];
        self.add("<svg viewBox=\"0 0 900 160\" role=\"img\" aria-hidden=\"true\"><rect x=\"1\" y=\"1\" width=\"898\" height=\"158\" fill=\"none\" stroke=\"#bbb\"/>");
        for (points, color) in curves {
            let _ = write!(
                self.out,
                "<polyline points=\"{points}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\"/>"
            );
        }
        self.add("</svg>\n");
        let (inside, outside) = (
            self.number(first.temperature, 1),
            self.number(last.temperature, 1),
        );
        let line = if self.turkish {
            format!(
                "Ocak ayı, içten ({inside} °C) dışa ({outside} °C): turuncu sıcaklık, gri doyma \
                 basıncı, mavi buhar basıncı."
            )
        } else {
            format!(
                "January, from the inside ({inside} °C) to the outside ({outside} °C): orange the \
                 temperature, gray the pressure of saturation, blue that of the vapor."
            )
        };
        let _ = writeln!(self.out, "<p class=\"note\">{line}</p>");
    }
}

/// The report of `check` for the project `name` at `address`, made on `date`.
#[must_use]
pub fn page(check: &Check, turkish: bool, (name, address, date): (&str, &str, &str)) -> String {
    let mut page = Page {
        out: String::new(),
        turkish,
    };
    let title = page.say(["Heat Insulation Report", "Isı Yalıtım Raporu"]);
    let _ = write!(
        page.out,
        "<!DOCTYPE html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{title}</title><style>{STYLE}</style></head><body>\n<h1>{title}</h1>\n\
         <p><b>{}</b> {}</p>\n",
        if turkish { "tr" } else { "en" },
        escaped(name),
        escaped(address)
    );
    let basis = if turkish {
        format!(
            "Dayanak: TS 825:2024. İklim bölgesi {}. Kullanım: {}. Şartlandırılan alan {} m². \
             Cephede cam oranı %{}. Tarih: {date}",
            check.zone,
            USES.get(check.usage).map_or("", |u| u[1]),
            page.number(check.area, 1),
            page.number(check.glazed * 100.0, 0),
        )
    } else {
        format!(
            "Basis: TS 825:2024. Climate zone {}. Use: {}. Heated floor area {} m². Glazed share \
             of the facade {}%. Date: {date}",
            check.zone,
            USES.get(check.usage).map_or("", |u| u[0]),
            page.number(check.area, 1),
            page.number(check.glazed * 100.0, 0),
        )
    };
    let _ = writeln!(page.out, "<p>{basis}</p>");
    page.summary(check);
    for p in &check.parts {
        page.build_up(p);
    }
    let note = page.say([
        "The energy is a monthly balance with the climate and the U-values kept with the project. \
         Check the climate data and the materials against the standard before the report is handed \
         in; a person entitled to do so signs it.",
        "Enerji ihtiyacı, projede kayıtlı iklim ve U değerleriyle aylık denge üzerinden \
         hesaplanır. Rapor teslim edilmeden önce iklim verisi ve malzeme değerleri standartla \
         karşılaştırılmalı, rapor yetkili kişi tarafından imzalanmalıdır.",
    ]);
    let _ = writeln!(page.out, "<p class=\"note\">{note}</p>");
    page.add("</body></html>\n");
    page.out
}

fn save(ctx: &mut Context<'_>, p: SaveReport) -> Result<ReportSaved> {
    let check =
        insulation::check(ctx.snapshot()).ok_or_else(|| Error::new(codes::CLIMATE_ZONE_UNKNOWN))?;
    let project = spatial::project(ctx.snapshot());
    let text = |at: usize| {
        project
            .as_ref()
            .and_then(|o| types::text(&o.values, at))
            .unwrap_or_default()
    };
    let date = iso8601(ctx.now_unix_millis());
    let html = page(
        &check,
        language(ctx).starts_with("tr"),
        (
            text(types::project::NAME),
            text(types::project::ADDRESS),
            date.get(..10).unwrap_or(&date),
        ),
    );
    export_file::write(ctx, Path::new(&p.path), html.as_bytes())?;
    Ok(ReportSaved {
        parts: check.parts.len(),
        passes: check.passes(),
    })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the command.
///
/// # Errors
/// `cmd.duplicate` when it is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-io-command-insulation-report-label",
    };
    let description = Msg {
        message_id: "ab-io-command-insulation-report-description",
    };
    registry.register(
        CommandSpec::new(SAVE_REPORT, label.message_id, description.message_id, save)
            .with_undo(UndoBehavior::NotUndoable)
            .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
