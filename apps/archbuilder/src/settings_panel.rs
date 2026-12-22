//! The settings panel: every setting under a name of the interface language, its choices too.

use std::collections::BTreeMap;

use arc_app::settings::{Scope, SettingType, SettingValue};
use arc_app::settings_editor;
use arc_app::shell::{Action, Panel, PanelContext};
use arc_ui::{Localize, egui::Ui};

/// A message of the catalog.
struct Message {
    message_id: &'static str,
}

/// The name of each setting.
const LABELS: [(&str, Message); 17] = [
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
const CHOICES: [(&str, Message); 18] = [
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
        _ => String::new(),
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
    fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        use arc_ui::egui;
        let localize = cx.localize;
        let store = cx.app.settings();
        egui::ScrollArea::vertical()
            .id_salt("ab-settings-rows")
            .show(ui, |ui| {
                for row in settings_editor::rows(store) {
                    let Some(setting) = store.registry().get(row.key) else {
                        continue;
                    };
                    let description = arc_ui::resolve(localize, row.message_id, &[]);
                    let editable = row.scope >= Scope::User && !row.locked;
                    let mut set = None;
                    ui.horizontal(|ui| {
                        let label = ui.label(named(localize, &LABELS, row.key));
                        ui.add_enabled_ui(editable, |ui| {
                            let choices: Option<&[&str]> = match &setting.ty {
                                SettingType::Choice(choices) => Some(choices),
                                _ if row.key == "ui.language" => Some(&LANGUAGES),
                                _ => None,
                            };
                            match (choices, &row.value) {
                                (Some(choices), SettingValue::Text(current)) => {
                                    egui::ComboBox::from_id_salt(("ab-setting", row.key))
                                        .selected_text(named(localize, &CHOICES, current))
                                        .show_ui(ui, |ui| {
                                            for choice in choices {
                                                let text = named(localize, &CHOICES, choice);
                                                if ui
                                                    .selectable_label(*choice == current, text)
                                                    .clicked()
                                                    && *choice != current
                                                {
                                                    set = Some(Some(SettingValue::Text(
                                                        (*choice).to_owned(),
                                                    )));
                                                }
                                            }
                                        });
                                }
                                (_, SettingValue::Bool(on)) => {
                                    let mut v = *on;
                                    if ui.checkbox(&mut v, "").labelled_by(label.id).changed() {
                                        set = Some(Some(SettingValue::Bool(v)));
                                    }
                                }
                                (_, value) => {
                                    let draft =
                                        self.drafts.entry(row.key).or_insert_with(|| shown(value));
                                    let response =
                                        ui.text_edit_singleline(draft).labelled_by(label.id);
                                    if response.lost_focus() {
                                        set = parsed(&setting.ty, draft)
                                            .filter(|v| v != value)
                                            .map(Some);
                                        self.drafts.remove(row.key);
                                    } else if !response.has_focus() {
                                        *draft = shown(value);
                                    }
                                }
                            }
                        })
                        .response
                        .on_hover_text(description);
                        if row.source == Scope::User
                            && ui.button(say(localize, RESET.message_id)).clicked()
                        {
                            set = Some(None);
                        }
                    });
                    if let Some(value) = set {
                        cx.actions.push(Action::Setting {
                            key: row.key.to_owned(),
                            value,
                        });
                    }
                }
            });
    }
}
