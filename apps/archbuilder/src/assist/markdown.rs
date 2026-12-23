//! The little markdown of an answer: paragraphs, lists, headings and bold.

use arc_ui::egui::text::LayoutJob;
use arc_ui::egui::{FontId, Label, TextFormat, TextStyle, Ui};

/// A block of an answer.
#[derive(Debug, PartialEq)]
pub struct Block {
    /// The mark of a list item (`•`, `2.`).
    pub mark: Option<String>,
    /// Pieces of text, and whether each is bold.
    pub spans: Vec<(String, bool)>,
}

/// The pieces of a line between `**`. A mark without its partner stays in the text.
fn spans(line: &str) -> Vec<(String, bool)> {
    let line = line.replace('`', "");
    let parts: Vec<&str> = line.split("**").collect();
    let unpaired = parts.len().is_multiple_of(2);
    let last = parts.len() - 1;
    let mut out: Vec<(String, bool)> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let (mut text, mut bold) = ((*part).to_owned(), i % 2 == 1);
        if unpaired && i == last {
            text = format!("**{text}");
            bold = false;
        }
        if !text.is_empty() {
            out.push((text, bold));
        }
    }
    out
}

/// The mark and the rest of a list item.
fn item(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some(("•".to_owned(), rest));
    }
    let (number, rest) = line.split_once(". ")?;
    (!number.is_empty() && number.len() <= 3 && number.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (format!("{number}."), rest))
}

/// The blocks of `text`; lines of a paragraph are joined.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut open: Option<(Option<String>, String)> = None;
    let close = |open: &mut Option<(Option<String>, String)>, out: &mut Vec<Block>| {
        if let Some((mark, text)) = open.take() {
            out.push(Block {
                mark,
                spans: spans(&text),
            });
        }
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            close(&mut open, &mut out);
        } else if let Some((mark, rest)) = item(line) {
            close(&mut open, &mut out);
            open = Some((Some(mark), rest.to_owned()));
        } else if line.starts_with('#') {
            close(&mut open, &mut out);
            let title = line.trim_start_matches('#').trim();
            out.push(Block {
                mark: None,
                spans: vec![(title.to_owned(), true)],
            });
        } else if let Some((_, text)) = &mut open {
            text.push(' ');
            text.push_str(line);
        } else {
            open = Some((None, line.to_owned()));
        }
    }
    close(&mut open, &mut out);
    out
}

/// Draws `text` with the width of `ui`.
pub fn show(ui: &mut Ui, text: &str) {
    let font = TextStyle::Body.resolve(ui.style());
    let bold_font = FontId::new(font.size, arc_ui::fonts::semibold());
    let (plain, strong) = (ui.visuals().text_color(), ui.visuals().strong_text_color());
    for block in blocks(text) {
        let mut job = LayoutJob::default();
        for (piece, bold) in &block.spans {
            let format = TextFormat {
                font_id: if *bold {
                    bold_font.clone()
                } else {
                    font.clone()
                },
                color: if *bold { strong } else { plain },
                ..TextFormat::default()
            };
            job.append(piece, 0.0, format);
        }
        match block.mark {
            Some(mark) => {
                ui.horizontal_top(|ui| {
                    ui.label(mark);
                    ui.add(Label::new(job).wrap());
                });
            }
            None => {
                ui.add(Label::new(job).wrap());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_split_into_blocks() {
        let found =
            blocks("# Rooms\nTwo **small**\nrooms:\n\n- Bath\n  wide\n2. **Hall**\n\na ** b");
        let block = |mark: Option<&str>, spans: &[(&str, bool)]| Block {
            mark: mark.map(str::to_owned),
            spans: spans.iter().map(|(t, b)| ((*t).to_owned(), *b)).collect(),
        };
        assert_eq!(
            found,
            [
                block(None, &[("Rooms", true)]),
                block(
                    None,
                    &[("Two ", false), ("small", true), (" rooms:", false)]
                ),
                block(Some("•"), &[("Bath wide", false)]),
                block(Some("2."), &[("Hall", true)]),
                block(None, &[("a ", false), ("** b", false)]),
            ]
        );
        assert!(blocks("\n \n").is_empty());
    }
}
