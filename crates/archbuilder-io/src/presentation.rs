//! A page for the browser that turns around the model and walks through it: one file with the
//! pictures in it and no script, so it opens from a mail or a stick without an internet
//! connection. Every picture has a strip of the page; the one under the pointer shows, and the
//! arrow keys go through them.

use std::fmt::Write as _;

/// One way of looking at the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    /// What stands above the pictures.
    pub name: String,
    /// The pictures one after the other, as JPEG files.
    pub pictures: Vec<Vec<u8>>,
}

const STYLE: &str = "\
body{margin:0 auto;max-width:1280px;padding:24px;font:16px system-ui,sans-serif;color:#222;background:#f4f4f2}\
h1{font-size:24px;margin:0 0 4px}h2{font-size:18px;margin:32px 0 8px}p{margin:0;color:#555}\
.way{position:relative;display:flex;border:0;margin:0;padding:0;background:#fff;overflow:hidden}\
.way:focus-within{outline:3px solid #2a6fbb}\
.way label{flex:1;cursor:ew-resize}\
.way input{position:absolute;opacity:0;pointer-events:none}\
.way img{position:absolute;inset:0;width:100%;height:100%;visibility:hidden;pointer-events:none}\
.way input:checked+img{visibility:visible;z-index:1}\
.way label:hover img{visibility:visible;z-index:2}";

/// `text` as it stands in a page.
pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The page in `language` with `title`, `hint` below it and the pictures of `ways`, `width` by
/// `height` pixels each.
#[must_use]
pub fn page(
    (language, title, hint): (&str, &str, &str),
    (width, height): (u32, u32),
    ways: &[Way],
) -> String {
    let title = escaped(title);
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{title}</title><style>{STYLE}</style></head><body>\n<h1>{title}</h1><p>{}</p>\n",
        escaped(language),
        escaped(hint)
    );
    for (k, way) in ways.iter().enumerate() {
        let name = escaped(&way.name);
        // Writing to a text does not fail.
        let _ = write!(
            out,
            "<h2>{name}</h2>\n<fieldset class=\"way\" style=\"aspect-ratio:{width}/{height}\" \
             aria-label=\"{name}\">\n"
        );
        for (i, picture) in way.pictures.iter().enumerate() {
            let checked = if i == 0 { " checked" } else { "" };
            let _ = writeln!(
                out,
                "<label><input type=\"radio\" name=\"way{k}\"{checked}>\
                 <img alt=\"{name} {}/{}\" src=\"data:image/jpeg;base64,{}\"></label>",
                i + 1,
                way.pictures.len(),
                crate::mesh::base64(picture)
            );
        }
        out.push_str("</fieldset>\n");
    }
    out.push_str("</body></html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_holds_its_pictures_and_shows_the_first() {
        let way = |name: &str, count: usize| Way {
            name: name.to_owned(),
            pictures: vec![b"abc".to_vec(); count],
        };
        let ways = [way("Around <A&B>", 3), way("Walk", 2)];
        let page = page(("en", "House \"1\"", "Hint"), (16, 9), &ways);
        assert_eq!(page.matches("data:image/jpeg;base64,YWJj").count(), 5);
        assert_eq!(page.matches(" checked>").count(), 2);
        assert!(page.contains("<h2>Around &lt;A&amp;B&gt;</h2>"));
        assert!(page.contains("<title>House &quot;1&quot;</title>"));
        assert!(!page.contains("<script"));
    }
}
