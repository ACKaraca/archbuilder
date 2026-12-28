//! Keynotes: the numbered notes of a project. The project keeps one list of keys with their texts;
//! a drawing carries only keys (`{key:07.21}` in a note, `{keynote}` in a tag, which reads the
//! material of its element) and a sheet lists the texts of the keys its views show.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::annotation::{self, Kind};
use crate::types::{self, PROJECT, project};
use crate::{sheet, spatial};

/// The longest text the project keeps for its keynotes, in bytes.
pub const MAX_BYTES: u64 = 1_048_576;
/// The most keynotes, and the most characters of a key and of a text.
pub const MAX_NOTES: usize = 5_000;
const MAX_KEY: usize = 64;
const MAX_TEXT: usize = 2_000;

/// A keynote.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keynote {
    /// The key, such as `07.21`.
    pub key: String,
    /// The text.
    pub text: String,
    /// The key of the group it stands in; empty at the top.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
}

/// Whether `notes` can be kept: sound keys, each only once.
#[must_use]
pub fn sound(notes: &[Keynote]) -> bool {
    let mut seen = BTreeSet::new();
    notes.len() <= MAX_NOTES
        && notes.iter().all(|n| {
            is_key(&n.key)
                && (n.parent.is_empty() || is_key(&n.parent))
                && n.text.chars().count() <= MAX_TEXT
                && seen.insert(&n.key)
        })
}

fn is_key(key: &str) -> bool {
    !key.is_empty()
        && key.chars().count() <= MAX_KEY
        && key.trim() == key
        && !key
            .chars()
            .any(|c| c.is_control() || matches!(c, '{' | '}'))
}

/// The keynotes of the project, by key.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Keynote> {
    spatial::objects(snapshot, PROJECT)
        .first()
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::KEYNOTES)?).ok())
        .filter(|n: &Vec<Keynote>| sound(n))
        .unwrap_or_default()
}

/// The keynotes of a text file: a line for each, its key, text and group parted by tabs (or its
/// key and text by the first blanks when the line has no tab). Empty lines and lines that start
/// with `#` are left out; of two lines with one key the later one counts.
#[must_use]
pub fn read(text: &str) -> Vec<Keynote> {
    let mut notes: Vec<Keynote> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts: Vec<&str> = line.split('\t').map(str::trim).collect();
        if parts.len() == 1 {
            parts = line
                .trim()
                .split_once(char::is_whitespace)
                .map_or_else(|| vec![line.trim()], |(k, t)| vec![k, t.trim()]);
        }
        let part = |k: usize| parts.get(k).copied().unwrap_or_default().to_owned();
        let note = Keynote {
            key: part(0),
            text: part(1),
            parent: part(2),
        };
        match notes.iter_mut().find(|n| n.key == note.key) {
            Some(old) => *old = note,
            None => notes.push(note),
        }
    }
    notes
}

/// The text file of `notes`, which [`read`] reads.
#[must_use]
pub fn write(notes: &[Keynote]) -> String {
    let flat = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    notes
        .iter()
        .map(|n| format!("{}\t{}\t{}\n", flat(&n.key), flat(&n.text), flat(&n.parent)))
        .collect()
}

/// The keys in the places `{key:…}` of `text`.
pub fn keys_in(text: &str) -> impl Iterator<Item = &str> {
    text.split("{key:")
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(key, _)| key.trim()))
}

/// `text` as it is drawn: each place `{key:…}` shows only the key.
#[must_use]
pub fn shown(text: &str) -> String {
    let mut parts = text.split("{key:");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for rest in parts {
        match rest.split_once('}') {
            Some((key, after)) => {
                out.push_str(key.trim());
                out.push_str(after);
            }
            None => {
                out.push_str("{key:");
                out.push_str(rest);
            }
        }
    }
    out
}

/// The keynotes the views on the sheet of `viewport` show, by key. A key the project has no text for comes with an
/// empty one, so that it is seen.
#[must_use]
pub fn of_sheet(snapshot: &Snapshot, viewport: ObjectId) -> Vec<Keynote> {
    let Some(sheet) = spatial::get(snapshot, viewport).and_then(|v| v.header.owner) else {
        return Vec::new();
    };
    let mut used = BTreeSet::new();
    for placed in sheet::viewports(snapshot, sheet) {
        for entry in crate::crop::family(snapshot, placed.viewport.view)
            .into_iter()
            .flat_map(|v| annotation::of_view(snapshot, v))
        {
            let a = &entry.annotation;
            let text = a.text.as_deref().unwrap_or_default();
            match a.kind {
                Kind::Text => used.extend(keys_in(text).map(str::to_owned)),
                Kind::Tag if text.contains("{keynote}") => {
                    let element = a.anchors.first().and_then(|n| n.object);
                    let key = element
                        .and_then(|e| annotation::tag_text(snapshot, e, Some("{keynote}"), '.'));
                    used.extend(key.filter(|k| !k.is_empty()));
                }
                _ => {}
            }
        }
    }
    let notes = all(snapshot);
    used.into_iter()
        .map(|key| {
            let known = notes.iter().find(|n| n.key == key).cloned();
            known.unwrap_or(Keynote {
                key,
                ..Keynote::default()
            })
        })
        .collect()
}

/// The keynotes of a sheet as they are drawn, in millimeters from the upper left of the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct List {
    /// The texts with the left end of their middle line and their height.
    pub texts: Vec<([f64; 2], String, f64)>,
    /// The height of the list.
    pub height: f64,
}

/// The width of a list when none is given, and the narrowest one, in millimeters.
pub const DEFAULT_WIDTH: f64 = 90.0;
const NARROWEST: f64 = 40.0;
/// The room for the keys, and the height and the lines of the texts, in millimeters.
const KEY_WIDTH: f64 = 20.0;
const TEXT: f64 = 2.5;
const LINE: f64 = 4.0;

/// The width a list of `size` millimeters is drawn in.
#[must_use]
pub fn list_width(size: f64) -> f64 {
    if size > 0.0 {
        size.max(NARROWEST)
    } else {
        DEFAULT_WIDTH
    }
}

/// The list of the keynotes the views on the sheet of `viewport` show, as wide as [`list_width`] says for `size`.
#[must_use]
pub fn list(snapshot: &Snapshot, viewport: ObjectId, size: f64, language: &str) -> List {
    let title = crate::defaults::keynotes(language).to_owned();
    let mut out = List {
        texts: vec![([0.0, -LINE], title, 3.5)],
        height: 0.0,
    };
    let mut y = -2.5 * LINE;
    for note in of_sheet(snapshot, viewport) {
        out.texts.push(([0.0, y], note.key, TEXT));
        let width = list_width(size) - KEY_WIDTH;
        let mut lines = annotation::wrap(&note.text, Some(width), TEXT);
        if lines.is_empty() {
            lines.push(String::new());
        }
        for line in lines {
            if !line.is_empty() {
                out.texts.push(([KEY_WIDTH, y], line, TEXT));
            }
            y -= LINE;
        }
        y -= LINE / 4.0;
    }
    out.height = -y;
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn a_file_is_read_as_it_was_written_and_places_show_their_keys() {
        let text = "# list\n07\tInsulation\t\n07.21\tMineral wool, 100 mm\t07\n09.29 Gypsum board\n07.21\tMineral wool\t07\n";
        let notes = read(text);
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[1].text, "Mineral wool");
        assert_eq!(notes[2].text, "Gypsum board");
        assert!(sound(&notes));
        assert_eq!(read(&write(&notes)), notes);
        assert_eq!(
            shown("See {key:07.21}, {key: 09.29 }."),
            "See 07.21, 09.29."
        );
        assert_eq!(shown("open {key:07"), "open {key:07");
        assert_eq!(keys_in("{key:a} {key:b}").collect::<Vec<_>>(), ["a", "b"]);
        assert!(!sound(&[Keynote::default()]));
    }
}
