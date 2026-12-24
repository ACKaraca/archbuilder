//! The provider of the assistant: the kind of interface, the address, the model and the key. A
//! key is entered in a masked field and kept by [`Secrets`] for its address only, never in the
//! settings. An environment variable that holds it is the advanced choice.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use arc_app::application::Application;
use arc_app::product::ProductBuilder;
use arc_app::secrets::{Kept, Secret, Secrets};
use arc_app::settings::{Scope, Setting, SettingType, SettingValue};
use arc_app::shell::{Action, PanelContext};
use arc_base::error::Value;
use arc_base::{Cancel, Error, Result};
use arc_ui::egui::{self, Button, Ui};
use arc_ui::quantity::error_text;
use arc_ui::theme::tokens;
use arc_ui::{Localize, SecretAction, SecretField};
use archbuilder_assist::provider::http::{Http, Timeouts};
use archbuilder_assist::provider::{
    Client, Key, Kind, Message as Said, Provider, ProviderConfig, Request,
};

use super::{Message, say};
use crate::properties::kit;

const PROVIDER: &str = "archbuilder.assist.provider";
const URL: &str = "archbuilder.assist.url";
const MODEL: &str = "archbuilder.assist.model";
const KEY_ENV: &str = "archbuilder.assist.key_env";
const LOG: &str = "archbuilder.assist.log";
const LOG_TEXTS: &str = "archbuilder.assist.log_texts";

/// The values of [`PROVIDER`]: `environment` takes the `ARCHBUILDER_ASSIST_` variables.
const KINDS: &[&str] = &["environment", "chat", "messages"];

const CONNECTION: Message = Message {
    message_id: "ab-assist-section-connection",
};
const LOGGING: Message = Message {
    message_id: "ab-assist-section-log",
};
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

const PRESET: Message = Message {
    message_id: "ab-assist-preset",
};
const PRESET_LOCAL: Message = Message {
    message_id: "ab-assist-preset-local",
};
const PRESET_SERVICE: Message = Message {
    message_id: "ab-assist-preset-service",
};
const TEST: Message = Message {
    message_id: "ab-assist-test",
};
const TESTING: Message = Message {
    message_id: "ab-assist-testing",
};
const TEST_OK: Message = Message {
    message_id: "ab-assist-test-ok",
};
const TEST_UNKNOWN: Message = Message {
    message_id: "ab-assist-test-unknown-model",
};
const TEST_NO_NETWORK: Message = Message {
    message_id: "ab-assist-test-unreachable",
};
const TEST_REFUSED: Message = Message {
    message_id: "ab-assist-test-key-refused",
};
const ADVANCED: Message = Message {
    message_id: "ab-assist-advanced",
};
const KEY_INVALID: Message = Message {
    message_id: "ab-assist-key-invalid",
};
const KEY_NOT_STORED: Message = Message {
    message_id: "ab-assist-key-not-stored",
};

/// The name the keys are kept under.
const SERVICE: &str = "archbuilder";

/// The ports local model runtimes usually listen on.
const LOCAL_PORTS: [u16; 3] = [11434, 1234, 8080];

/// Why the test did not work, in plain words.
fn problem(error: &Error, localize: &dyn Localize) -> String {
    let status = error.arguments().get("status");
    let not_found = status == Some(&Value::Int(404));
    let refused = matches!(status, Some(Value::Int(401 | 403)));
    match error.code() {
        "ab.assist.provider_error" if refused => say(localize, &TEST_REFUSED, &[]),
        "ab.assist.provider_error" if not_found => say(localize, &TEST_UNKNOWN, &[]),
        "ab.assist.unreachable" => say(localize, &TEST_NO_NETWORK, &[]),
        // A missing variable, a refused key and the rest say it themselves.
        _ => error_text(error, localize),
    }
}

/// One tiny request on a thread of its own. Dropping it stops the request.
struct Test {
    /// The fields it is about.
    fields: [String; 4],
    cancel: Cancel,
    answer: Receiver<Result<()>>,
    done: Option<Result<()>>,
}

impl Drop for Test {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Test {
    /// A test that could not be sent.
    fn failed(error: Error, fields: [String; 4]) -> Self {
        Self {
            fields,
            cancel: Cancel::new(),
            answer: channel().1,
            done: Some(Err(error)),
        }
    }

    fn start(config: ProviderConfig, fields: [String; 4]) -> Self {
        let (send, answer) = channel();
        let cancel = Cancel::new();
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let config = ProviderConfig {
                max_tokens: 64,
                ..config
            };
            let timeouts = Timeouts {
                total: Duration::from_secs(60),
                ..Timeouts::default()
            };
            let done = Client::new(config, Http::new(timeouts)).and_then(|client| {
                let request = Request {
                    messages: vec![Said::User("Answer with OK.".to_owned())],
                    ..Request::default()
                };
                client.complete(&request, &stop, &mut |_| {}).map(|_| ())
            });
            let _ = send.send(done);
        });
        Self {
            fields,
            cancel,
            answer,
            done: None,
        }
    }
}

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

fn text_field(ui: &mut Ui, label: &str, text: &mut String) {
    kit::field(ui, label, |ui, label| {
        let wide = ui.available_width();
        ui.add(kit::edit(text).desired_width(wide))
            .labelled_by(label);
    });
}

/// Fills the fields with those of a usual provider.
fn presets(ui: &mut Ui, localize: &dyn Localize, fields: &mut [String; 4]) {
    kit::field(ui, &say(localize, &PRESET, &[]), |ui, label| {
        let _ = kit::combo("archbuilder-assist-preset")
            .width(ui.available_width())
            .selected_text("…")
            .show_ui(ui, |ui| {
                let mut preset = |ui: &mut Ui, text: String, kind: Kind, url: Option<String>| {
                    if ui.selectable_label(false, text).clicked() {
                        let usual = ProviderConfig::new(kind);
                        fields[0] = if kind == Kind::Chat {
                            "chat"
                        } else {
                            "messages"
                        }
                        .to_owned();
                        fields[1] = url.unwrap_or(usual.base_url);
                        fields[2] = usual.model;
                        fields[3] = usual.key_env.unwrap_or_default();
                    }
                };
                for port in LOCAL_PORTS {
                    let args = [("port", Value::Int(port.into()))];
                    let url = format!("http://localhost:{port}/v1");
                    let text = say(localize, &PRESET_LOCAL, &args);
                    preset(ui, text, Kind::Chat, Some(url));
                }
                let text = say(localize, &PRESET_SERVICE, &[]);
                preset(ui, text, Kind::Messages, None);
            })
            .response
            .labelled_by(label);
    });
}

/// The key field of one provider address.
struct KeyEntry {
    address: String,
    field: SecretField,
    /// The end of the key kept for the address, when one is.
    kept: Option<String>,
    /// What went wrong with the last thing done with the key.
    problem: Option<String>,
}

/// What the person did with the key.
enum Asked {
    Nothing,
    /// A key was saved or removed: an earlier test says nothing about the one there is now.
    Changed,
    Test,
}

/// The keys of the providers and the field of the address shown.
struct Keys {
    secrets: Secrets,
    entry: Option<KeyEntry>,
}

impl Keys {
    fn saved(&self, address: &str) -> Result<Option<Key>> {
        let secret = self.secrets.get(address)?;
        Ok(secret.map(|s| Key::new(s.expose())))
    }

    /// The masked key field of `address`.
    fn show(&mut self, ui: &mut Ui, cx: &PanelContext<'_>, address: &str) -> Asked {
        let localize = cx.localize;
        let address = address.trim().trim_end_matches('/');
        // Another address: another field, with nothing typed for the one before.
        if self.entry.as_ref().is_none_or(|e| e.address != address) {
            self.entry = None;
        }
        let entry = self.entry.get_or_insert_with(|| {
            let (kept, problem) = match self.secrets.get(address) {
                Ok(secret) => (secret.map(|s| s.ending().to_owned()), None),
                Err(error) => (None, Some(error_text(&error, localize))),
            };
            KeyEntry {
                address: address.to_owned(),
                field: SecretField::default(),
                kept,
                problem,
            }
        });
        let persists = self.secrets.persists();
        let action = ui.push_id(address, |ui| {
            let kept = entry.kept.as_deref();
            entry.field.show(ui, kept, persists, localize)
        });
        let asked = match action.inner {
            Some(SecretAction::Save(text)) if !Key::new(&text).is_usable() => {
                entry.problem = Some(say(localize, &KEY_INVALID, &[]));
                Asked::Nothing
            }
            Some(SecretAction::Save(text)) => {
                let secret = Secret::new(text);
                let end = secret.ending().to_owned();
                match self.secrets.set(address, secret) {
                    Ok(kept) => {
                        entry.kept = Some(end);
                        entry.problem = (persists && kept == Kept::Session)
                            .then(|| say(localize, &KEY_NOT_STORED, &[]));
                    }
                    Err(error) => entry.problem = Some(error_text(&error, localize)),
                }
                Asked::Changed
            }
            Some(SecretAction::Remove) => {
                match self.secrets.remove(address) {
                    Ok(()) => (entry.kept, entry.problem) = (None, None),
                    Err(error) => entry.problem = Some(error_text(&error, localize)),
                }
                Asked::Changed
            }
            Some(SecretAction::Test) => Asked::Test,
            None => Asked::Nothing,
        };
        if let Some(problem) = &entry.problem {
            kit::remark(ui, "warning", cx.colors.warning, problem.clone());
        }
        asked
    }
}

/// The fields while they are edited. They are written to the settings only when they are valid, so
/// a key that was entered in place of a name never gets into the settings file.
pub struct Form {
    /// The kind, address, model and variable; `None` until the settings are read.
    fields: Option<[String; 4]>,
    test: Option<Test>,
    keys: Keys,
}

impl Default for Form {
    fn default() -> Self {
        Self::new(Secrets::new(SERVICE))
    }
}

impl Form {
    /// The form over `secrets`.
    fn new(secrets: Secrets) -> Self {
        Self {
            fields: None,
            test: None,
            keys: Keys {
                secrets,
                entry: None,
            },
        }
    }

    /// `config` with the key saved for its address, when the settings name the address.
    ///
    /// # Errors
    /// `app.secrets.store` when the credential store cannot be read.
    pub fn with_saved_key(
        &self,
        app: &Application,
        mut config: ProviderConfig,
    ) -> Result<ProviderConfig> {
        if Kind::parse(&text(app, PROVIDER)).is_ok() {
            config.saved_key = self.keys.saved(&config.base_url)?;
        }
        Ok(config)
    }

    #[allow(clippy::too_many_lines, reason = "one form, top to bottom")]
    pub fn show(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let localize = cx.localize;
        let stored = [PROVIDER, URL, MODEL, KEY_ENV].map(|key| text(cx.app, key));
        let fields = self.fields.get_or_insert_with(|| stored.clone());
        kit::padded(ui, |ui| kit::note(ui, &say(localize, &ABOUT, &[])));
        let before = fields[0].clone();
        let mut ready = None;
        let mut try_key = false;
        kit::section(ui, "assist-model", &say(localize, &CONNECTION, &[]), |ui| {
            kit::field(ui, &say(localize, &KIND, &[]), |ui, label| {
                let _ = kit::combo("archbuilder-assist-kind")
                    .width(ui.available_width())
                    .selected_text(kind_name(&fields[0], cx))
                    .show_ui(ui, |ui| {
                        for kind in KINDS {
                            ui.selectable_value(
                                &mut fields[0],
                                (*kind).to_owned(),
                                kind_name(kind, cx),
                            );
                        }
                    })
                    .response
                    .labelled_by(label);
            });
            if fields[0] != before
                && let Ok(kind) = Kind::parse(&fields[0])
            {
                let usual = ProviderConfig::new(kind);
                fields[1] = usual.base_url;
                fields[2] = usual.model;
                fields[3] = usual.key_env.unwrap_or_default();
            }
            presets(ui, localize, fields);
            let custom = Kind::parse(&fields[0]).ok();
            if custom.is_some() {
                for (message, field) in [&ADDRESS, &MODEL_NAME].into_iter().zip(&mut fields[1..]) {
                    text_field(ui, &say(localize, message, &[]), field);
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
            // A key is entered for an address a request could go to.
            if custom.is_some() && checked.is_ok() {
                match self.keys.show(ui, cx, &fields[1]) {
                    Asked::Test => try_key = true,
                    Asked::Changed => self.test = None,
                    Asked::Nothing => {}
                }
            }
            if custom.is_some() {
                let title = say(localize, &ADVANCED, &[]);
                kit::fold(ui, "assist-advanced", &title, false, |ui| {
                    text_field(ui, &say(localize, &VARIABLE, &[]), &mut fields[3]);
                });
            }
            match (&config, &checked) {
                (Some(_), Err(error)) => {
                    kit::remark(ui, "error", cx.colors.error, error_text(error, localize));
                }
                (Some(config), Ok(())) => {
                    let c = cx.colors;
                    let saved = custom.is_some()
                        && self.keys.entry.as_ref().is_some_and(|e| e.kept.is_some());
                    if !saved {
                        let (icon, color, message) = match config.key_is_set() {
                            Some(true) => ("success", c.success, &KEY_SET),
                            Some(false) => ("warning", c.warning, &KEY_UNSET),
                            None => ("info", c.info, &KEY_NONE),
                        };
                        kit::remark(ui, icon, color, say(localize, message, &[]));
                    }
                    let (icon, message) = if config.is_local() {
                        ("lock", &LOCAL)
                    } else {
                        ("info", &SENDS)
                    };
                    kit::remark(ui, icon, c.info, say(localize, message, &[]));
                }
                (None, _) => {}
            }
            let valid = checked.is_ok();
            ready = Some((config.filter(|_| valid), valid));
        });
        let edited = fields.clone();
        let (config, valid) = ready.unwrap_or_default();
        kit::padded(ui, |ui| {
            let mut save = false;
            self.test_ui(ui, cx, config, &edited, try_key, |ui| {
                let ready = edited != stored && valid;
                save = kit::primary(ui, &say(localize, &SAVE, &[]), ready).clicked();
            });
            if save {
                for (key, value) in [PROVIDER, URL, MODEL, KEY_ENV].into_iter().zip(&edited) {
                    cx.actions.push(Action::Setting {
                        key: key.to_owned(),
                        value: Some(SettingValue::Text(value.trim().to_owned())),
                    });
                }
            }
        });
        kit::section(ui, "assist-log", &say(localize, &LOGGING, &[]), |ui| {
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
            let path = crate::data_dir().join("assistance.jsonl");
            kit::note(ui, &path.display().to_string());
        });
    }

    /// The button that tries the settings, beside the one that `save` draws, and what came of it.
    fn test_ui(
        &mut self,
        ui: &mut Ui,
        cx: &PanelContext<'_>,
        ready: Option<ProviderConfig>,
        fields: &[String; 4],
        asked: bool,
        save: impl FnOnce(&mut Ui),
    ) {
        let localize = cx.localize;
        if self.test.as_ref().is_some_and(|t| t.fields != *fields) {
            self.test = None;
        }
        let mut arrived = false;
        if let Some(test) = &mut self.test
            && test.done.is_none()
        {
            match test.answer.try_recv() {
                Ok(done) => {
                    test.done = Some(done);
                    arrived = true;
                }
                Err(TryRecvError::Empty) => ui.ctx().request_repaint(),
                Err(TryRecvError::Disconnected) => self.test = None,
            }
        }
        let running = self.test.as_ref().is_some_and(|t| t.done.is_none());
        let mut tried = false;
        kit::line_with(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = tokens(ui).metrics.margin;
                save(ui);
                let button = Button::new(say(localize, &TEST, &[]));
                tried = ui
                    .add_enabled(!running && ready.is_some(), button)
                    .clicked();
            },
            |_| {},
        );
        if (tried || (asked && !running))
            && let Some(mut config) = ready
        {
            // The key is read for the request only.
            let saved = if Kind::parse(&fields[0]).is_ok() {
                self.keys.saved(&config.base_url)
            } else {
                Ok(None)
            };
            self.test = Some(match saved {
                Ok(key) => {
                    config.saved_key = key;
                    Test::start(config, fields.clone())
                }
                Err(error) => Test::failed(error, fields.clone()),
            });
        }
        match self.test.as_ref().map(|t| &t.done) {
            Some(None) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(cx.colors.accent));
                    ui.label(say(localize, &TESTING, &[]));
                });
            }
            Some(Some(Ok(()))) => {
                kit::remark(
                    ui,
                    "success",
                    cx.colors.success,
                    say(localize, &TEST_OK, &[]),
                );
            }
            Some(Some(Err(error))) => {
                kit::remark(ui, "error", cx.colors.error, problem(error, localize));
            }
            None => {}
        }
        // The settings may be longer than the panel is high.
        if arrived {
            ui.scroll_to_cursor(None);
        }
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn a_saved_key_is_handed_to_its_address_only_and_never_printed() {
        let mut form = Form::new(Secrets::with_store("test", None));
        let secret = Secret::new("test-key-0001");
        form.keys
            .secrets
            .set("https://one.example/v1", secret)
            .unwrap();
        // As the settings name the address, with a trailing slash.
        let key = form.keys.saved("https://one.example/v1/").unwrap();
        assert!(key.is_some());
        assert_eq!(form.keys.saved("https://two.example/v1").unwrap(), None);
        let config = ProviderConfig {
            saved_key: key,
            ..ProviderConfig::new(Kind::Messages)
        };
        assert_eq!(config.key_is_set(), Some(true));
        let written = format!("{config:?} {}", serde_json::to_string(&config).unwrap());
        assert!(!written.contains("test-key"), "{written}");
    }
}
