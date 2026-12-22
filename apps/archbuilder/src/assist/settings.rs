//! The provider of the assistant: the kind of interface, the address, the model, and the name of
//! the environment variable that holds the key. The key itself is never entered, kept or shown.

use std::path::PathBuf;

use arc_app::application::Application;
use arc_app::product::ProductBuilder;
use arc_app::settings::{Scope, Setting, SettingType, SettingValue};
use arc_app::shell::{Action, PanelContext};
use arc_base::Result;
use arc_ui::egui::{ComboBox, TextEdit, Ui};
use arc_ui::quantity::error_text;
use archbuilder_assist::provider::{Kind, ProviderConfig};

use super::{Message, say};

const PROVIDER: &str = "archbuilder.assist.provider";
const URL: &str = "archbuilder.assist.url";
const MODEL: &str = "archbuilder.assist.model";
const KEY_ENV: &str = "archbuilder.assist.key_env";
const LOG: &str = "archbuilder.assist.log";
const LOG_TEXTS: &str = "archbuilder.assist.log_texts";

/// The values of [`PROVIDER`]: `environment` takes the `ARCHBUILDER_ASSIST_` variables.
const KINDS: &[&str] = &["environment", "chat", "messages"];

const ABOUT: Message = Message {
    message_id: "ab-assist-settings-about",
};
const KIND: Message = Message {
    message_id: "ab-setting-assist-provider",
};
const ADDRESS: Message = Message {
    message_id: "ab-setting-assist-url",
};
const MODEL_NAME: Message = Message {
    message_id: "ab-setting-assist-model",
};
const VARIABLE: Message = Message {
    message_id: "ab-setting-assist-key-env",
};
const KEY_SET: Message = Message {
    message_id: "ab-assist-key-set",
};
const KEY_UNSET: Message = Message {
    message_id: "ab-assist-key-unset",
};
const KEY_NONE: Message = Message {
    message_id: "ab-assist-key-none",
};
const LOCAL: Message = Message {
    message_id: "ab-assist-stays-here",
};
const SENDS: Message = Message {
    message_id: "ab-assist-sends",
};
const SAVE: Message = Message {
    message_id: "ab-assist-save",
};
const LOG_ON: Message = Message {
    message_id: "ab-setting-assist-log",
};
const LOG_WITH_TEXTS: Message = Message {
    message_id: "ab-setting-assist-log-texts",
};

/// Registers the settings.
///
/// # Errors
/// The errors of the settings registry; none for this set.
pub fn register(builder: &mut ProductBuilder) -> Result<()> {
    let texts = [
        (URL, "ab-setting-assist-url"),
        (MODEL, "ab-setting-assist-model"),
        (KEY_ENV, "ab-setting-assist-key-env"),
    ];
    builder.setting(Setting {
        key: PROVIDER,
        ty: SettingType::Choice(KINDS),
        default: SettingValue::Text("environment".to_owned()),
        scope: Scope::User,
        message_id: "ab-setting-assist-provider",
    })?;
    for (key, message_id) in texts {
        builder.setting(Setting {
            key,
            ty: SettingType::Text,
            default: SettingValue::Text(String::new()),
            scope: Scope::User,
            message_id,
        })?;
    }
    for (key, default, message_id) in [
        (LOG, true, "ab-setting-assist-log"),
        (LOG_TEXTS, false, "ab-setting-assist-log-texts"),
    ] {
        builder.setting(Setting {
            key,
            ty: SettingType::Bool,
            default: SettingValue::Bool(default),
            scope: Scope::User,
            message_id,
        })?;
    }
    Ok(())
}

fn text(app: &Application, key: &str) -> String {
    match app.settings().get(key).map(|e| e.value) {
        Ok(SettingValue::Text(text)) => text,
        _ => String::new(),
    }
}

fn on(app: &Application, key: &str) -> bool {
    matches!(
        app.settings().get(key).map(|e| e.value),
        Ok(SettingValue::Bool(true))
    )
}

/// The provider of the settings; `None` when none is set.
///
/// # Errors
/// `ab.assist.config_invalid` and `ab.assist.insecure_url`.
pub fn provider(app: &Application) -> Result<Option<ProviderConfig>> {
    let kind = text(app, PROVIDER);
    let config = if kind == "chat" || kind == "messages" {
        let key_env = text(app, KEY_ENV);
        Some(ProviderConfig {
            base_url: text(app, URL),
            model: text(app, MODEL),
            key_env: (!key_env.is_empty()).then_some(key_env),
            ..ProviderConfig::new(Kind::parse(&kind)?)
        })
    } else {
        ProviderConfig::from_env()?
    };
    if let Some(config) = &config {
        config.check()?;
    }
    Ok(config)
}

/// The file of the assistance log and whether it holds the texts; `None` when it is off.
pub fn log(app: &Application) -> Option<(PathBuf, bool)> {
    on(app, LOG).then(|| {
        (
            crate::data_dir().join("assistance.jsonl"),
            on(app, LOG_TEXTS),
        )
    })
}

/// The fields while they are edited. They are written to the settings only when they are valid, so
/// a key that was entered in place of a name never gets into the settings file.
#[derive(Default)]
pub struct Form {
    /// The kind, address, model and variable; `None` until the settings are read.
    fields: Option<[String; 4]>,
}

impl Form {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let localize = cx.localize;
        let stored = [PROVIDER, URL, MODEL, KEY_ENV].map(|key| text(cx.app, key));
        let fields = self.fields.get_or_insert_with(|| stored.clone());
        ui.label(say(localize, &ABOUT, &[]));
        ui.add_space(6.0);
        ui.label(say(localize, &KIND, &[]));
        let before = fields[0].clone();
        ComboBox::from_id_salt("archbuilder-assist-kind")
            .selected_text(kind_name(&fields[0], cx))
            .show_ui(ui, |ui| {
                for kind in KINDS {
                    ui.selectable_value(&mut fields[0], (*kind).to_owned(), kind_name(kind, cx));
                }
            });
        if fields[0] != before
            && let Ok(kind) = Kind::parse(&fields[0])
        {
            let usual = ProviderConfig::new(kind);
            fields[1] = usual.base_url;
            fields[2] = usual.model;
            fields[3] = usual.key_env.unwrap_or_default();
        }
        let custom = Kind::parse(&fields[0]).ok();
        if custom.is_some() {
            for (message, field) in [&ADDRESS, &MODEL_NAME, &VARIABLE]
                .into_iter()
                .zip(&mut fields[1..])
            {
                let label = ui.label(say(localize, message, &[]));
                ui.add(TextEdit::singleline(field).desired_width(f32::INFINITY))
                    .labelled_by(label.id);
            }
        }
        let config = match custom {
            Some(kind) => Some(ProviderConfig {
                base_url: fields[1].trim().to_owned(),
                model: fields[2].trim().to_owned(),
                key_env: Some(fields[3].trim().to_owned()).filter(|v| !v.is_empty()),
                ..ProviderConfig::new(kind)
            }),
            None => ProviderConfig::from_env().ok().flatten(),
        };
        let checked = config.as_ref().map_or(Ok(()), ProviderConfig::check);
        match (&config, &checked) {
            (Some(_), Err(error)) => {
                ui.colored_label(cx.colors.error, error_text(error, localize));
            }
            (Some(config), Ok(())) => {
                ui.label(match config.key_is_set() {
                    Some(true) => say(localize, &KEY_SET, &[]),
                    Some(false) => say(localize, &KEY_UNSET, &[]),
                    None => say(localize, &KEY_NONE, &[]),
                });
                ui.label(if config.is_local() {
                    say(localize, &LOCAL, &[])
                } else {
                    say(localize, &SENDS, &[])
                });
            }
            (None, _) => {}
        }
        let changed = *fields != stored;
        let save = arc_ui::egui::Button::new(say(localize, &SAVE, &[]));
        if ui.add_enabled(changed && checked.is_ok(), save).clicked() {
            for (key, value) in [PROVIDER, URL, MODEL, KEY_ENV].into_iter().zip(&*fields) {
                cx.actions.push(Action::Setting {
                    key: key.to_owned(),
                    value: Some(SettingValue::Text(value.trim().to_owned())),
                });
            }
        }
        ui.separator();
        for (key, message) in [(LOG, &LOG_ON), (LOG_TEXTS, &LOG_WITH_TEXTS)] {
            let mut value = on(cx.app, key);
            if ui
                .checkbox(&mut value, say(localize, message, &[]))
                .changed()
            {
                cx.actions.push(Action::Setting {
                    key: key.to_owned(),
                    value: Some(SettingValue::Bool(value)),
                });
            }
        }
        ui.weak(
            crate::data_dir()
                .join("assistance.jsonl")
                .display()
                .to_string(),
        );
    }
}

fn kind_name(kind: &str, cx: &PanelContext<'_>) -> String {
    let message = match kind {
        "chat" => Message {
            message_id: "ab-assist-kind-chat",
        },
        "messages" => Message {
            message_id: "ab-assist-kind-messages",
        },
        _ => Message {
            message_id: "ab-assist-kind-environment",
        },
    };
    say(cx.localize, &message, &[])
}
