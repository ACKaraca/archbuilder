//! Every parameter a command line prompts for has a prompt in words, in Turkish too.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::collections::BTreeSet;

use arc_ui::Localize;

#[test]
fn every_required_parameter_has_a_prompt_in_words() {
    let localizer = archbuilder::localizer(&["tr-TR".to_owned()]).unwrap();
    let mut registry = archbuilder_commands::registry().unwrap();
    archbuilder_io::register(&mut registry).unwrap();
    let mut names = BTreeSet::new();
    for spec in registry.iter() {
        let schema = spec.params_schema();
        let required = schema.get("required").and_then(serde_json::Value::as_array);
        for name in required.into_iter().flatten() {
            names.extend(name.as_str().map(str::to_owned));
        }
    }
    let raw: Vec<&String> = names
        .iter()
        .filter(|name| {
            let args = [("name", arc_base::error::Value::Text((*name).clone()))];
            localizer
                .message("cmd-prompt-param", &args)
                .is_none_or(|text| {
                    text.starts_with(&format!("\u{2068}{name}")) || text.starts_with(name.as_str())
                })
        })
        .collect();
    assert!(raw.is_empty(), "{raw:?}");
}
