//! Texts of the commands and findings, read from the message catalogs: in English for the model,
//! in both languages for the answers without one.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use arc_base::Error;
use arc_base::error::Value;

/// The catalogs in English and in Turkish.
const CATALOGS: [[&str; 3]; 2] = [
    [
        include_str!("../../../../locales/en-US/archbuilder-commands.ftl"),
        include_str!("../../../../locales/en-US/archbuilder-model.ftl"),
        include_str!("../../../../locales/en-US/archbuilder-assist.ftl"),
    ],
    [
        include_str!("../../../../locales/tr-TR/archbuilder-commands.ftl"),
        include_str!("../../../../locales/tr-TR/archbuilder-model.ftl"),
        include_str!("../../../../locales/tr-TR/archbuilder-assist.ftl"),
    ],
];

/// The messages of the catalogs by identifier. Selectors are kept as they are written.
pub(super) fn messages(turkish: bool) -> &'static BTreeMap<&'static str, String> {
    static MESSAGES: [OnceLock<BTreeMap<&'static str, String>>; 2] = [const { OnceLock::new() }; 2];
    let at = usize::from(turkish);
    MESSAGES[at].get_or_init(|| {
        let mut out: BTreeMap<&'static str, String> = BTreeMap::new();
        for catalog in CATALOGS[at] {
            let mut last: Option<&'static str> = None;
            for line in catalog.lines() {
                if line.starts_with([' ', '\t']) {
                    if let Some(text) = last.and_then(|id| out.get_mut(id)) {
                        text.push(' ');
                        text.push_str(line.trim());
                    }
                    continue;
                }
                last = match line.split_once(" =") {
                    Some((id, text)) if !line.starts_with('#') => {
                        out.insert(id, text.trim().to_owned());
                        Some(id)
                    }
                    _ => None,
                };
            }
        }
        out
    })
}

/// The English text of the message `id`; the identifier itself when there is none.
#[must_use]
pub fn text(id: &str) -> &str {
    messages(false).get(id).map_or(id, String::as_str)
}

fn shown(value: &Value) -> String {
    match value {
        Value::Bool(v) => v.to_string(),
        Value::Int(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Text(v) => v.clone(),
    }
}

/// The error in one English line: its message with the arguments filled in, its code and its
/// details, for example the parameter that was refused.
#[must_use]
pub fn explain(error: &Error) -> String {
    let mut out = match messages(false).get(error.message_id()) {
        Some(message) => {
            let mut message = message.clone();
            for (name, value) in error.arguments() {
                message = message.replace(&format!("{{ ${name} }}"), &shown(value));
            }
            format!("{message} [{}]", error.code())
        }
        None => error.code().to_owned(),
    };
    for (name, value) in error.details() {
        out.push_str(&format!(" {name}={}", shown(value)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_read_as_sentences() {
        let error = Error::new(archbuilder_commands::error::codes::KIND_MISMATCH)
            .with_detail("object", "a".to_owned());
        assert_eq!(
            explain(&error),
            "The object is not the kind of object this command works on. [ab.cmd.kind_mismatch] object=a"
        );
        assert!(text("ab-cmd-wall-create-description").starts_with("Places a wall"));
        assert_eq!(text("nothing"), "nothing");
    }
}
