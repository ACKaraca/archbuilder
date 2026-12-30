//! The figures of a project as a table on a sheet: the entry of its plot in the land register, the
//! development ratios beside their limits, and the areas by storey and by department
//! ([`crate::targets`]). They are worked out when the sheet is drawn and never stored.

use arc_doc::Snapshot;

use crate::code_needs;
use crate::defaults::turkish;
use crate::land_shares::{self, Land};
use crate::targets::{self, Targets};

/// The width of the table when none is given, and the narrowest one, in millimeters.
pub const DEFAULT_WIDTH: f64 = 150.0;
const NARROWEST: f64 = 110.0;
/// The height of a row, of a text and of a title, in millimeters.
const ROW: f64 = 6.0;
const TEXT: f64 = 2.5;
const TITLE: f64 = 3.5;
/// The part of the width the first column takes, and the space beside a text in millimeters.
const FIRST: f64 = 0.4;
const PAD: f64 = 1.5;

/// The table as it is drawn, with its top left corner at the origin, in millimeters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    /// The texts with the place of their middle line, whether that is the right end, and their
    /// height.
    pub texts: Vec<([f64; 2], bool, String, f64)>,
    /// The lines.
    pub lines: Vec<[[f64; 2]; 2]>,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

impl Drawn {
    /// Takes the space after the last part away.
    pub(crate) fn close(&mut self) {
        self.height = (self.height - ROW).max(0.0);
    }

    /// Adds a part: its title, the names of its columns and its rows.
    pub(crate) fn part(&mut self, title: &str, columns: [&str; 4], rows: &[[String; 4]]) {
        let w = self.width;
        let mut y = -self.height;
        self.texts
            .push(([0.0, y - ROW / 2.0], false, title.to_owned(), TITLE));
        y -= ROW + 1.0;
        let top = y;
        let heads = columns.map(str::to_owned);
        let headed = heads.iter().any(|h| !h.is_empty());
        let step = w * (1.0 - FIRST) / 3.0;
        for row in headed.then_some(&heads).into_iter().chain(rows) {
            self.lines.push([[0.0, y], [w, y]]);
            for (k, text) in (0_u8..).zip(row).filter(|(_, t)| !t.is_empty()) {
                let middle = y - ROW / 2.0;
                self.texts.push(if k == 0 {
                    ([PAD, middle], false, text.clone(), TEXT)
                } else {
                    let right = w * FIRST + step * f64::from(k) - PAD;
                    ([right, middle], true, text.clone(), TEXT)
                });
            }
            y -= ROW;
        }
        self.lines.push([[0.0, y], [w, y]]);
        for x in [0.0, w] {
            self.lines.push([[x, top], [x, y]]);
        }
        self.height = -y + ROW;
    }
}

/// The width of a table for the size of its item.
#[must_use]
pub fn width(size: f64) -> f64 {
    if size > 0.0 {
        size.max(NARROWEST)
    } else {
        DEFAULT_WIDTH
    }
}

/// The table of the project of `snapshot` in `language`, as wide as [`width`] says for `size`.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one table from top to bottom")]
pub fn table(snapshot: &Snapshot, size: f64, language: &str) -> Drawn {
    let turkish = turkish(language);
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let number = |v: f64| {
        let text = format!("{v:.2}");
        if turkish {
            text.replace('.', ",")
        } else {
            text
        }
    };
    let area = |v: f64| format!("{} m²", number(v));
    let wanted = Targets::of(snapshot);
    let r = targets::ratios(snapshot, &wanted);
    let mut out = Drawn {
        width: width(size),
        ..Drawn::default()
    };
    let entry = &wanted.entry;
    let named: Vec<[String; 4]> = [
        (t("Town and quarter", "İlçe ve mahalle"), &entry.town),
        (t("Map sheet", "Pafta"), &entry.map),
        (t("Block", "Ada"), &entry.block),
        (t("Parcel", "Parsel"), &entry.parcel),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(n, v)| [n.to_owned(), String::new(), String::new(), v.clone()])
    .collect();
    if !named.is_empty() {
        out.part(t("Plot", "Parsel bilgileri"), [""; 4], &named);
    }
    let limit = |v: f64| if v > 0.0 { number(v) } else { "–".to_owned() };
    let ratio = |v: Option<f64>| v.map_or_else(|| "–".to_owned(), number);
    let row = |name: &str, a: String, b: String, c: String| [name.to_owned(), a, b, c];
    let mut rows = Vec::new();
    if r.plot > 0.0 {
        let plot = t("Plot area", "Arsa alanı");
        rows.push(row(plot, area(r.plot), String::new(), String::new()));
    }
    rows.push(row(
        t("Site coverage", "Taban alanı (TAKS)"),
        area(r.footprint),
        ratio(r.coverage()),
        limit(wanted.coverage),
    ));
    rows.push(row(
        t("Floor area ratio", "Emsal alanı (KAKS)"),
        area(r.counted()),
        ratio(r.ratio()),
        limit(wanted.ratio),
    ));
    rows.push(row(
        t("Storeys above the ground", "Zemin üstü kat adedi"),
        String::new(),
        r.high.to_string(),
        if wanted.storeys > 0 {
            wanted.storeys.to_string()
        } else {
            "–".to_owned()
        },
    ));
    if r.stalls > 0 {
        let stalls = t("Parking stalls", "Otopark yeri");
        rows.push(row(
            stalls,
            String::new(),
            r.stalls.to_string(),
            String::new(),
        ));
    }
    let heads = [
        "",
        t("Area", "Alan"),
        t("Ratio", "Oran"),
        t("Allowed", "İzin verilen"),
    ];
    out.part(t("Development ratios", "Emsal hesabı"), heads, &rows);
    let mut rows: Vec<[String; 4]> = r
        .storeys
        .iter()
        .map(|s| row(&s.name, area(s.built), area(s.counted), area(s.net)))
        .collect();
    let sum = |of: fn(&targets::StoreyArea) -> f64| area(r.storeys.iter().map(of).sum());
    rows.push(row(
        t("Total", "Toplam"),
        sum(|s| s.built),
        sum(|s| s.counted),
        sum(|s| s.net),
    ));
    let heads = [
        t("Storey", "Kat"),
        t("Built area", "İnşaat alanı"),
        t("Counted", "Emsale giren"),
        t("Net rooms", "Net alan"),
    ];
    out.part(t("Areas by storey", "Kat alanları"), heads, &rows);
    if !wanted.land.is_empty() {
        land(&mut out, snapshot, &wanted.land, turkish, &area);
        needs(&mut out, snapshot, &wanted, &r, turkish);
        out.close();
        return out;
    }
    let units: Vec<[String; 4]> = targets::units(snapshot)
        .into_iter()
        .filter(|u| !u.name.is_empty())
        .map(|u| {
            row(
                &u.name,
                u.rooms.len().to_string(),
                area(u.net),
                area(u.gross),
            )
        })
        .collect();
    if !units.is_empty() {
        let heads = [
            t("Unit", "Bağımsız bölüm"),
            t("Rooms", "Mahal"),
            t("Net", "Net"),
            t("Gross", "Brüt"),
        ];
        out.part(t("Units", "Bağımsız bölümler"), heads, &units);
        needs(&mut out, snapshot, &wanted, &r, turkish);
    }
    out.close();
    out
}

/// Adds the parking stalls and the shelter the regulations ask for.
fn needs(
    out: &mut Drawn,
    snapshot: &Snapshot,
    wanted: &Targets,
    ratios: &targets::Ratios,
    turkish: bool,
) {
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let n = code_needs::of(snapshot, &targets::units(snapshot), ratios, &wanted.land);
    if n.rows.is_empty() {
        return;
    }
    let area = |v: f64| {
        let text = format!("{v:.2} m²");
        if turkish {
            text.replace('.', ",")
        } else {
            text
        }
    };
    let mut rows: Vec<[String; 4]> = (n.rows.iter())
        .map(|r| {
            [
                format!("{} ({})", r.usage.name(turkish), r.units),
                area(r.gross),
                r.stalls.to_string(),
                String::new(),
            ]
        })
        .collect();
    rows.push([
        t("Parking stalls in all", "Toplam otopark yeri").to_owned(),
        String::new(),
        n.stalls.to_string(),
        n.has_stalls.to_string(),
    ]);
    if let Some(s) = &n.shelter {
        let people = t("people", "kişi");
        rows.push([
            format!("{} ({} {people})", t("Shelter", "Sığınak"), s.people),
            String::new(),
            area(s.area),
            area(n.has_shelter),
        ]);
    }
    let heads = [
        t("Use", "Kullanım"),
        t("Gross", "Brüt"),
        t("Needed", "Gereken"),
        t("In the project", "Projede"),
    ];
    out.part(
        t("Parking and shelter", "Otopark ve sığınak hesabı"),
        heads,
        &rows,
    );
}

/// Adds the units with their shares of the plot.
fn land(
    out: &mut Drawn,
    snapshot: &Snapshot,
    land: &Land,
    turkish: bool,
    area: &dyn Fn(f64) -> String,
) {
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let (shares, whole) = land_shares::shares(snapshot, land);
    let rows: Vec<[String; 4]> = shares
        .iter()
        .map(|s| {
            let e = &s.entry;
            let mut name = if e.common {
                e.department.clone()
            } else {
                format!("{}  {}", e.number, e.department)
            };
            for more in [&e.kind, &e.extras].into_iter().filter(|m| !m.is_empty()) {
                name = format!("{name}, {more}");
            }
            let part = if e.common {
                "–".to_owned()
            } else {
                format!("{}/{whole}", s.part)
            };
            [name, s.storeys.clone(), area(s.gross), part]
        })
        .collect();
    let heads = [
        t("Unit", "Bağımsız bölüm"),
        t("Storey", "Kat"),
        t("Gross", "Brüt"),
        t("Share of the plot", "Arsa payı"),
    ];
    out.part(
        t(
            "Units and shares of the plot",
            "Bağımsız bölümler ve arsa payları",
        ),
        heads,
        &rows,
    );
}
