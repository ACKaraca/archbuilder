//! The settings panel: every setting under a name of the interface language, its choices too.

use std::collections::BTreeMap;

use arc_app::settings::{Scope, SettingType, SettingValue, SettingsStore};
use arc_app::settings_editor;
use arc_app::shell::{Action, Panel, PanelContext};
use arc_app::telemetry;
use arc_ui::{Localize, egui::Ui};

use crate::properties::kit;

/// A message of the catalog.
struct Message {
    message_id: &'static str,
}

/// The name of each setting.
const LABELS: [(&str, Message); 21] = [
    (
        telemetry::BASIC,
        Message {
            message_id: "ab-settings-usage-basic",
        },
    ),
    (
        telemetry::ADVANCED,
        Message {
            message_id: "ab-settings-usage-advanced",
        },
    ),
    (
        "ui.language",
        Message {
            message_id: "ab-settings-language",
        },
    ),
    (
        "ui.theme",
        Message {
            message_id: "ab-settings-theme",
        },
    ),
    (
        "ui.density",
        Message {
            message_id: "ab-settings-density",
        },
    ),
    (
        "ui.scale",
        Message {
            message_id: "ab-settings-scale",
        },
    ),
    (
        "ui.scroll_device",
        Message {
            message_id: "ab-settings-scroll-device",
        },
    ),
    (
        "log.level",
        Message {
            message_id: "ab-settings-log-level",
        },
    ),
    (
        "log.max_file_bytes",
        Message {
            message_id: "ab-settings-log-bytes",
        },
    ),
    (
        "log.max_files",
        Message {
            message_id: "ab-settings-log-files",
        },
    ),
    (
        "backup.count",
        Message {
            message_id: "ab-settings-backups",
        },
    ),
    (
        "recent.max_entries",
        Message {
            message_id: "ab-settings-recent",
        },
    ),
    (
        "archbuilder.shortcuts",
        Message {
            message_id: "ab-settings-shortcuts",
        },
    ),
    (
        "archbuilder.snap.enabled",
        Message {
            message_id: "ab-settings-snap",
        },
    ),
    (
        "archbuilder.snap.grid_mm",
        Message {
            message_id: "ab-settings-snap-grid",
        },
    ),
    (
        "archbuilder.assist.provider",
        Message {
            message_id: "ab-settings-assist-provider",
        },
    ),
    (
        "archbuilder.assist.url",
        Message {
            message_id: "ab-settings-assist-url",
        },
    ),
    (
        "archbuilder.assist.model",
        Message {
            message_id: "ab-settings-assist-model",
        },
    ),
    (
        "archbuilder.assist.key_env",
        Message {
            message_id: "ab-settings-assist-key-env",
        },
    ),
    (
        "archbuilder.assist.log",
        Message {
            message_id: "ab-settings-assist-log",
        },
    ),
    (
        "archbuilder.assist.log_texts",
        Message {
            message_id: "ab-settings-assist-log-texts",
        },
    ),
];

/// The name of each value of a choice.
const CHOICES: [(&str, Message); 21] = [
    (
        "system",
        Message {
            message_id: "ab-choice-system",
        },
    ),
    (
        "en-US",
        Message {
            message_id: "ab-choice-english",
        },
    ),
    (
        "tr-TR",
        Message {
            message_id: "ab-choice-turkish",
        },
    ),
    (
        "light",
        Message {
            message_id: "ab-choice-light",
        },
    ),
    (
        "dark",
        Message {
            message_id: "ab-choice-dark",
        },
    ),
    (
        "high_contrast_light",
        Message {
            message_id: "ab-choice-contrast-light",
        },
    ),
    (
        "high_contrast_dark",
        Message {
            message_id: "ab-choice-contrast-dark",
        },
    ),
    (
        "compact",
        Message {
            message_id: "ab-choice-compact",
        },
    ),
    (
        "standard",
        Message {
            message_id: "ab-choice-standard",
        },
    ),
    (
        "comfortable",
        Message {
            message_id: "ab-choice-comfortable",
        },
    ),
    (
        "auto",
        Message {
            message_id: "ab-choice-scroll-auto",
        },
    ),
    (
        "mouse",
        Message {
            message_id: "ab-choice-scroll-mouse",
        },
    ),
    (
        "touchpad",
        Message {
            message_id: "ab-choice-scroll-touchpad",
        },
    ),
    (
        "error",
        Message {
            message_id: "ab-choice-error",
        },
    ),
    (
        "warn",
        Message {
            message_id: "ab-choice-warn",
        },
    ),
    (
        "info",
        Message {
            message_id: "ab-choice-info",
        },
    ),
    (
        "debug",
        Message {
            message_id: "ab-choice-debug",
        },
    ),
    (
        "trace",
        Message {
            message_id: "ab-choice-trace",
        },
    ),
    (
        "environment",
        Message {
            message_id: "ab-choice-environment",
        },
    ),
    (
        "chat",
        Message {
            message_id: "ab-choice-chat",
        },
    ),
    (
        "messages",
        Message {
            message_id: "ab-choice-messages",
        },
    ),
];

/// The languages offered for the text setting that names one.
const LANGUAGES: [&str; 3] = ["system", "en-US", "tr-TR"];

/// The settings of the usage data.
const USAGE: &str = "telemetry.";

/// The sections of the panel; the last holds what no other names.
const SECTIONS: [(&str, Message); 5] = [
    (
        "ui.",
        Message {
            message_id: "ab-settings-section-look",
        },
    ),
    (
        "archbuilder.",
        Message {
            message_id: "ab-settings-section-drawing",
        },
    ),
    (
        "archbuilder.assist.",
        Message {
            message_id: "ab-settings-section-assist",
        },
    ),
    (
        USAGE,
        Message {
            message_id: "ab-settings-section-usage",
        },
    ),
    (
        "",
        Message {
            message_id: "ab-settings-section-files",
        },
    ),
];

/// The place in [`SECTIONS`] of the setting `key`: the one with the longest matching beginning.
fn section_of(key: &str) -> usize {
    let starts = SECTIONS.iter().enumerate();
    starts
        .filter(|(_, (start, _))| key.starts_with(start))
        .max_by_key(|(_, (start, _))| start.len())
        .map_or(SECTIONS.len() - 1, |(at, _)| at)
}

const RESET: Message = Message {
    message_id: "ab-settings-reset",
};

fn say(localize: &dyn Localize, id: &str) -> String {
    localize.message(id, &[]).unwrap_or_else(|| id.to_owned())
}

/// The text of `key` in `table`, or the key itself when the table does not name it.
fn named(localize: &dyn Localize, table: &[(&str, Message)], key: &str) -> String {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map_or_else(|| key.to_owned(), |(_, m)| say(localize, m.message_id))
}

fn shown(value: &SettingValue) -> String {
    match value {
        SettingValue::Bool(v) => v.to_string(),
        SettingValue::Int(v) => v.to_string(),
        SettingValue::Float(v) => v.to_string(),
        SettingValue::Text(v) => v.clone(),
    }
}

/// `text` as a value of `ty`, when it is one.
fn parsed(ty: &SettingType, text: &str) -> Option<SettingValue> {
    match ty {
        SettingType::Int { min, max } => text
            .trim()
            .parse()
            .ok()
            .filter(|v| (*min..=*max).contains(v))
            .map(SettingValue::Int),
        SettingType::Float => text
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(SettingValue::Float),
        SettingType::Text => Some(SettingValue::Text(text.to_owned())),
        _ => None,
    }
}

/// The panel.
#[derive(Default)]
pub struct SettingsPanel {
    /// The text being typed per setting.
    drafts: BTreeMap<&'static str, String>,
}

impl Panel for SettingsPanel {
    fn needs_document(&self) -> bool {
        false
    }

    fn flush(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        use arc_ui::egui;
        let localize = cx.localize;
        let store = cx.app.settings();
        // In the order of [`LABELS`], which is the order they are used in.
        let mut rows = settings_editor::rows(store);
        rows.sort_by_key(|r| {
            let at = LABELS.iter().position(|(k, _)| *k == r.key);
            at.unwrap_or(LABELS.len())
        });
        egui::ScrollArea::vertical()
            .id_salt("ab-settings-rows")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let columns: [&[usize]; 3] = [&[0], &[1, 4], &[2, 3]];
                kit::spread(ui, columns.len(), kit::FORM, |ui, column| {
                    for at in columns[column].iter().copied() {
                        let (salt, title) = &SECTIONS[at];
                        // A build without a receiver has nothing to show here.
                        if *salt == USAGE && !telemetry::is_available() {
                            continue;
                        }
                        kit::section(ui, salt, &say(localize, title.message_id), |ui| {
                            for row in rows.iter().filter(|r| section_of(r.key) == at) {
                                if let Some(value) = self.row(ui, store, row, localize) {
                                    cx.actions.push(Action::Setting {
                                        key: row.key.to_owned(),
                                        value,
                                    });
                                }
                            }
                            if *salt == USAGE {
                                kit::padded(ui, |ui| {
                                    arc_app::shell::usage::settings(ui, cx);
                                });
                            }
                        });
                    }
                });
            });
    }
}

impl SettingsPanel {
    /// One setting; the value the user gave it, or `None` in it to reset it.
    fn row(
        &mut self,
        ui: &mut Ui,
        store: &SettingsStore,
        row: &settings_editor::Row,
        localize: &dyn Localize,
    ) -> Option<Option<SettingValue>> {
        let setting = store.registry().get(row.key)?;
        let description = arc_ui::resolve(localize, row.message_id, &[]);
        let basic = matches!(
            store.get(telemetry::BASIC).map(|e| e.value),
            Ok(SettingValue::Bool(true))
        );
        // The advanced part counts only together with the basic one.
        let idle = row.key == telemetry::ADVANCED && !basic;
        let editable = row.scope >= Scope::User && !row.locked && !idle;
        let changed = row.source == Scope::User;
        let mut set = None;
        kit::field(ui, &named(localize, &LABELS, row.key), |ui, label| {
            let m = arc_ui::theme::tokens(ui).metrics;
            let gap = ui.spacing().item_spacing.x;
            // Every field leaves the place of the button that resets it.
            let wide = ui.available_width().min(m.row_height * 9.0) - m.row_height - gap;
            ui.add_enabled_ui(editable, |ui| {
                let choices: Option<&[&str]> = match &setting.ty {
                    SettingType::Choice(choices) => Some(choices),
                    _ if row.key == "ui.language" => Some(&LANGUAGES),
                    _ => None,
                };
                match (choices, &row.value) {
                    (Some(choices), SettingValue::Text(current)) => {
                        let _ = kit::combo(("ab-setting", row.key))
                            .width(wide)
                            .selected_text(named(localize, &CHOICES, current))
                            .show_ui(ui, |ui| {
                                for choice in choices {
                                    let on = *choice == current;
                                    let text = named(localize, &CHOICES, choice);
                                    if ui.selectable_label(on, text).clicked() && !on {
                                        let value = SettingValue::Text((*choice).to_owned());
                                        set = Some(Some(value));
                                    }
                                }
                            })
                            .response
                            .labelled_by(label);
                    }
                    (_, SettingValue::Bool(on)) => {
                        let mut v = *on;
                        if ui.checkbox(&mut v, "").labelled_by(label).changed() {
                            set = Some(Some(SettingValue::Bool(v)));
                        }
                    }
                    (_, value) => {
                        let draft = self.drafts.entry(row.key).or_insert_with(|| shown(value));
                        let field = kit::edit(draft).desired_width(wide);
                        let response = ui.add(field).labelled_by(label);
                        if response.lost_focus() {
                            set = parsed(&setting.ty, draft).filter(|v| v != value).map(Some);
                            self.drafts.remove(row.key);
                        } else if !response.has_focus() {
                            *draft = shown(value);
                        }
                    }
                }
            })
            .response
            .on_hover_text(description);
            if changed && kit::tool(ui, "undo", &say(localize, RESET.message_id), true).clicked() {
                set = Some(None);
            }
        });
        set
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn every_setting_and_choice_of_the_product_has_a_name() {
        let owner = arc_doc::package::LockOwner {
            user: "test".into(),
            host: "test".into(),
            application: "test".into(),
            time_unix_ms: 0,
        };
        let clock = std::sync::Arc::new(arc_command::FixedClock(0));
        let product = crate::product(clock, owner).unwrap();
        for setting in product.settings().iter() {
            assert!(
                LABELS.iter().any(|(k, _)| *k == setting.key),
                "{}",
                setting.key
            );
            if let SettingType::Choice(choices) = &setting.ty {
                for choice in *choices {
                    assert!(CHOICES.iter().any(|(k, _)| k == choice), "{choice}");
                }
            }
        }
    }

    #[test]
    fn every_setting_stands_in_the_section_of_its_kind() {
        let at = |key| SECTIONS[section_of(key)].0;
        assert_eq!(at("ui.theme"), "ui.");
        assert_eq!(at("archbuilder.snap.enabled"), "archbuilder.");
        assert_eq!(at("archbuilder.assist.url"), "archbuilder.assist.");
        assert_eq!(at("log.level"), "");
    }
}
