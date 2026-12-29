//! Saved sets of files a project is handed over as: which sheets go out as PDF, DWG and DXF, and
//! whether the model and the schedules go with them. They are kept with the project.

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::types::{self, PROJECT, project};
use crate::{names, spatial};

/// The most bytes of the sets in the project record.
pub const MAX_BYTES: u64 = 65_536;
/// The most sets of a project.
const MAX_SETUPS: usize = 100;
/// The longest name of a set and of the pattern of its files, in characters.
const MAX_TEXT: usize = 200;
/// The usual pattern of the name of a file for one sheet.
pub const PATTERN: &str = "{file}-{number}-{name}";

/// How the sheets go into PDF files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pdf {
    /// No PDF file.
    None,
    /// All sheets in one file.
    #[default]
    One,
    /// A file for each sheet.
    Each,
}

/// One set of files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Setup {
    /// Its name.
    pub name: String,
    /// The sheet set that goes out; every sheet without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheets: Option<String>,
    /// The PDF files.
    pub pdf: Pdf,
    /// Whether each sheet goes out as DWG.
    pub dwg: bool,
    /// Whether each sheet goes out as DXF.
    pub dxf: bool,
    /// Whether the DWG and DXF files hold all sheets, each a layout, instead of one sheet each.
    pub one_drawing: bool,
    /// Whether the model goes out as IFC.
    pub ifc: bool,
    /// Whether the model goes out as glTF.
    pub model: bool,
    /// Whether every schedule goes out as a workbook.
    pub schedules: bool,
    /// The name of a file for one sheet: `{file}`, `{number}`, `{name}` and `{date}` stand for
    /// the name of the whole, the number and the name of the sheet and the day.
    pub pattern: String,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            name: String::new(),
            sheets: None,
            pdf: Pdf::One,
            dwg: false,
            dxf: false,
            one_drawing: false,
            ifc: false,
            model: false,
            schedules: false,
            pattern: PATTERN.to_owned(),
        }
    }
}

impl Setup {
    /// Whether the set can be kept and gives at least one file.
    #[must_use]
    pub fn sound(&self) -> bool {
        let short = |t: &str| t.chars().count() <= MAX_TEXT && !t.chars().any(char::is_control);
        !self.name.trim().is_empty()
            && short(&self.name)
            && self.sheets.as_deref().is_none_or(short)
            && short(&self.pattern)
            && (self.pattern.contains("{number}") || !self.by_sheet())
            && (self.pdf != Pdf::None || self.draws() || self.ifc || self.model || self.schedules)
    }

    /// Whether the sheets go out as DWG or DXF.
    #[must_use]
    pub fn draws(&self) -> bool {
        self.dwg || self.dxf
    }

    /// Whether sheets get files of their own.
    #[must_use]
    pub fn by_sheet(&self) -> bool {
        self.pdf == Pdf::Each || (self.draws() && !self.one_drawing)
    }

    /// The name, without its ending, of the file for the sheet `number` called `name`.
    #[must_use]
    pub fn file_of(&self, file: &str, (number, name): (&str, &str), date: &str) -> String {
        let mut out = String::new();
        let mut rest = self.pattern.as_str();
        while let Some(at) = rest.find('{') {
            let (before, from) = rest.split_at(at);
            out.push_str(before);
            let word = [
                ("{file}", file),
                ("{number}", number),
                ("{name}", name),
                ("{date}", date),
            ]
            .into_iter()
            .find(|(word, _)| from.starts_with(word));
            if let Some((word, value)) = word {
                out.push_str(value);
                rest = from.get(word.len()..).unwrap_or_default();
            } else {
                out.push('{');
                rest = from.get(1..).unwrap_or_default();
            }
        }
        out.push_str(rest);
        clean(&out)
    }
}

/// `text` as the name of a file on every system: what a system keeps for itself becomes a line,
/// and it has at most 120 characters.
#[must_use]
pub fn clean(text: &str) -> String {
    let out: String = text
        .chars()
        .take(120)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let out = out.trim().trim_end_matches('.').trim_start_matches('.');
    if out.is_empty() {
        "_".to_owned()
    } else {
        out.to_owned()
    }
}

/// The sets of the project of `snapshot`.
#[must_use]
pub fn setups(snapshot: &Snapshot) -> Vec<Setup> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .and_then(|p| parse(types::text(&p.values, project::PUBLISHING)?))
        .unwrap_or_default()
}

/// The sets of the project of `snapshot` called `name`.
#[must_use]
pub fn find(snapshot: &Snapshot, name: &str) -> Option<Setup> {
    setups(snapshot)
        .into_iter()
        .find(|s| names::same(&s.name, name.trim()))
}

/// The sets a text holds, when they are sound.
#[must_use]
pub fn parse(text: &str) -> Option<Vec<Setup>> {
    serde_json::from_str::<Vec<Setup>>(text)
        .ok()
        .filter(|s| all_sound(s))
}

/// Whether `setups` can be kept: each sound, and no name twice.
#[must_use]
pub fn all_sound(setups: &[Setup]) -> bool {
    setups.len() <= MAX_SETUPS
        && setups.iter().enumerate().all(|(i, s)| {
            s.sound()
                && setups
                    .iter()
                    .take(i)
                    .all(|o| !names::same(&o.name, &s.name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_by_its_sheet_and_never_leaves_the_folder() {
        let mut setup = Setup {
            name: "Ruhsat".to_owned(),
            dwg: true,
            ..Setup::default()
        };
        assert!(setup.sound());
        assert_eq!(
            setup.file_of("Villa", ("A-01", "Zemin Kat"), "2026-12-28"),
            "Villa-A-01-Zemin Kat"
        );
        setup.pattern = "{date} {number} {what}".to_owned();
        assert_eq!(
            setup.file_of("Villa", ("../A:1", ""), "2026-12-28"),
            "2026-12-28 .._A_1 {what}"
        );
        assert_eq!(clean("../x"), "_x");
        assert_eq!(clean(" .. "), "_");
        // Two sheets would write one file.
        setup.pattern = "{file}".to_owned();
        assert!(!setup.sound());
        setup.dwg = false;
        assert!(setup.sound());
        setup.pdf = Pdf::None;
        assert!(!setup.sound());
        let twice = [
            Setup {
                pdf: Pdf::One,
                ..setup.clone()
            },
            Setup {
                pdf: Pdf::One,
                ..setup
            },
        ];
        assert!(!all_sound(&twice));
        let text = serde_json::to_string(&twice[..1]).unwrap_or_default();
        assert_eq!(parse(&text).as_deref(), Some(&twice[..1]));
    }
}
