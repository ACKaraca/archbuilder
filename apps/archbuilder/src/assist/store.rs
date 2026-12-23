//! The lines of a conversation, kept per document file in the application's data folder, never in
//! the document. No key is in them: the application does not have any.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The most lines and bytes of one kept conversation; the oldest lines go first.
const MAX_LINES: usize = 200;
const MAX_BYTES: usize = 256 * 1024;
/// The most bytes of one text.
const MAX_TEXT: usize = 16 * 1024;

/// Who said a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Person,
    Assistant,
    /// The application: what became of a request or a proposal.
    Note,
}

/// Objects an answer is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cite {
    pub label: String,
    pub objects: Vec<String>,
}

/// One step the assistant took.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    /// Whether it worked; `None` while it runs.
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub who: Who,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<Cite>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
    /// Whether a note tells of something that failed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    /// Whether the line offers to connect a model.
    #[serde(skip)]
    pub connect: bool,
}

impl Line {
    pub fn new(who: Who, text: impl Into<String>) -> Self {
        Self {
            who,
            text: text.into(),
            cites: Vec::new(),
            assumptions: Vec::new(),
            steps: Vec::new(),
            failed: false,
            connect: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    /// The document, so that two files with the same hash do not share a conversation.
    document: String,
    lines: Vec<Line>,
}

/// The file of the conversation about `document`, in the data folder `data`.
pub fn file(data: &Path, document: &Path) -> PathBuf {
    // FNV-1a: the name must be the same in every build.
    let hash = document
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
    data.join("conversations").join(format!("{hash:016x}.json"))
}

fn cut(text: &mut String) {
    if text.len() > MAX_TEXT {
        let mut at = MAX_TEXT;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
}

/// Writes the lines; without lines the file is removed.
///
/// # Errors
/// The errors of the file system.
pub fn save(data: &Path, document: &Path, lines: &[Line]) -> std::io::Result<()> {
    let path = file(data, document);
    if lines.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let mut kept = Kept {
        document: document.to_string_lossy().into_owned(),
        lines: lines[lines.len().saturating_sub(MAX_LINES)..].to_vec(),
    };
    for line in &mut kept.lines {
        cut(&mut line.text);
    }
    let mut json = serde_json::to_vec(&kept)?;
    while json.len() > MAX_BYTES && kept.lines.len() > 1 {
        kept.lines.drain(..kept.lines.len().div_ceil(4));
        json = serde_json::to_vec(&kept)?;
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    archbuilder_commands::export_file::write_path(&part, &json).map_err(std::io::Error::other)?;
    std::fs::rename(part, path)
}

/// The kept lines; none when there is no file or it cannot be read.
pub fn load(data: &Path, document: &Path) -> Vec<Line> {
    let path = file(data, document);
    let size = std::fs::metadata(&path).map_or(u64::MAX, |m| m.len());
    if size > 2 * MAX_BYTES as u64 {
        return Vec::new();
    }
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok())
        .filter(|kept| kept.document == document.to_string_lossy())
        .map_or_else(Vec::new, |kept| kept.lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_comes_back_and_survives_broken_files() {
        let data = std::env::temp_dir().join(format!("ab-talk-{}", std::process::id()));
        let doc = Path::new("/a/house.archb");
        assert!(load(&data, doc).is_empty());
        let mut lines = vec![
            Line::new(Who::Person, "a house"),
            Line::new(Who::Note, "ok"),
        ];
        lines[1].cites.push(Cite {
            label: "walls".to_owned(),
            objects: vec!["x".to_owned()],
        });
        save(&data, doc, &lines).unwrap();
        assert_eq!(load(&data, doc), lines);
        assert!(load(&data, Path::new("/a/other.archb")).is_empty());

        // Size limited: the newest lines stay.
        let long: Vec<Line> = (0..300)
            .map(|i| Line::new(Who::Person, format!("{i} {}", "x".repeat(4000))))
            .collect();
        save(&data, doc, &long).unwrap();
        let kept = load(&data, doc);
        assert!(std::fs::metadata(file(&data, doc)).unwrap().len() <= MAX_BYTES as u64);
        assert_eq!(kept.last(), long.last());

        for broken in [&b"{\"lines\":[{\"who\":"[..], b"\xff\xfe", b""] {
            std::fs::write(file(&data, doc), broken).unwrap();
            assert!(load(&data, doc).is_empty());
        }
        save(&data, doc, &[]).unwrap();
        assert!(!file(&data, doc).exists());
        save(&data, doc, &[]).unwrap();
        std::fs::remove_dir_all(data).unwrap();
    }
}
