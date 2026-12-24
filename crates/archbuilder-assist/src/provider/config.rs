//! The settings of a provider. A key is never written with them: they name the environment
//! variable that holds it, and a key the person saved is handed over for the requests only.

use arc_base::{Error, Result};
use serde::{Deserialize, Serialize};

use super::codes;

/// The wire format a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The chat-completions format, which most local model runtimes speak too.
    Chat,
    /// The Messages format.
    Messages,
}

/// The settings of one provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderConfig {
    /// The wire format.
    pub kind: Kind,
    /// The address the format's path is added to: with the version segment for `chat`
    /// (`http://localhost:11434/v1`), without it for `messages` (`https://api.anthropic.com`).
    pub base_url: String,
    /// The model, by the provider's name for it.
    pub model: String,
    /// The name of the environment variable that holds the key; never the key. `None` sends no key
    /// (local runtimes).
    #[serde(default)]
    pub key_env: Option<String>,
    /// A key the person saved for this address, used before the variable; never serialized.
    #[serde(skip)]
    pub saved_key: Option<Key>,
    /// The longest answer of one turn, in tokens.
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    /// How much the model works on an answer, by the provider's name for the level.
    #[serde(default)]
    pub effort: Option<String>,
    /// Whether the answer is read as it is written (the default) or in one piece.
    #[serde(default = "default_stream")]
    pub stream: bool,
}

fn default_max_tokens() -> u32 {
    16_000
}

fn default_stream() -> bool {
    true
}

/// A key read from the environment or saved by the person. Its `Debug` form does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(hidden)")
    }
}

impl Key {
    /// Wraps a key.
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self(key.trim().to_owned())
    }

    /// Whether the text can be sent as a key.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        !self.0.is_empty() && self.0.chars().all(|c| c.is_ascii_graphic())
    }

    pub(super) fn expose(&self) -> &str {
        &self.0
    }

    /// Replaces the key in a text of the provider, so an echo of it is never shown.
    pub(super) fn redact(&self, text: &str) -> String {
        if self.0.is_empty() {
            text.to_owned()
        } else {
            text.replace(&self.0, "[key]")
        }
    }
}

/// The error for a setting that cannot be used.
fn invalid(setting: &'static str) -> Error {
    Error::new(codes::CONFIG_INVALID).with_arg("setting", setting)
}

impl ProviderConfig {
    /// The settings of a kind with its usual address, model and key variable.
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        let (base_url, model, key_env) = match kind {
            Kind::Chat => ("http://localhost:11434/v1", "", None),
            Kind::Messages => (
                "https://api.anthropic.com",
                "claude-opus-5-6",
                Some("ANTHROPIC_API_KEY".to_owned()),
            ),
        };
        Self {
            kind,
            base_url: base_url.to_owned(),
            model: model.to_owned(),
            key_env,
            saved_key: None,
            // What the model thinks counts too; a local runtime may hold no more than the default.
            max_tokens: match kind {
                Kind::Chat => default_max_tokens(),
                Kind::Messages => 64_000,
            },
            effort: None,
            stream: true,
        }
    }

    /// The settings of the environment: `ARCHBUILDER_ASSIST_PROVIDER` (`chat` or `messages`),
    /// `_URL`, `_MODEL`, `_KEY_ENV` and `_EFFORT`. `None` when no provider is named.
    ///
    /// # Errors
    ///
    /// `ab.assist.config_invalid` for a provider that is not one of the two kinds.
    pub fn from_env() -> Result<Option<Self>> {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Option<Self>> {
        let read = |name: &str| var(name).filter(|v| !v.trim().is_empty());
        let Some(kind) = read("ARCHBUILDER_ASSIST_PROVIDER") else {
            return Ok(None);
        };
        let mut config = Self::new(Kind::parse(&kind)?);
        if let Some(url) = read("ARCHBUILDER_ASSIST_URL") {
            config.base_url = url;
        }
        if let Some(model) = read("ARCHBUILDER_ASSIST_MODEL") {
            config.model = model;
        }
        if let Some(name) = read("ARCHBUILDER_ASSIST_KEY_ENV") {
            config.key_env = Some(name);
        }
        config.effort = read("ARCHBUILDER_ASSIST_EFFORT");
        Ok(Some(config))
    }

    /// Checks every setting that can be checked without a request.
    ///
    /// # Errors
    ///
    /// `ab.assist.config_invalid` or `ab.assist.insecure_url`.
    pub fn check(&self) -> Result<()> {
        check_url(&self.base_url)?;
        if self.model.trim().is_empty() {
            return Err(invalid("model"));
        }
        if self.max_tokens == 0 {
            return Err(invalid("max_tokens"));
        }
        // A key pasted in the place of the variable's name does not look like a name. The value is
        // not repeated in the error.
        if let Some(name) = &self.key_env {
            let named = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !named {
                return Err(invalid("key_env"));
            }
        }
        Ok(())
    }

    /// Whether requests stay on this machine.
    #[must_use]
    pub fn is_local(&self) -> bool {
        parse_url(&self.base_url).is_some_and(|u| is_loopback(u.host))
    }

    /// Whether a key is saved or the variable is set; `None` when there is neither to look for.
    #[must_use]
    pub fn key_is_set(&self) -> Option<bool> {
        if self.saved_key.is_some() {
            return Some(true);
        }
        self.key_env
            .as_ref()
            .map(|name| std::env::var(name).is_ok_and(|v| !v.trim().is_empty()))
    }

    /// The saved key, else the one the variable holds, if the settings name a variable.
    pub(super) fn key(&self) -> Result<Option<Key>> {
        if let Some(key) = self.saved_key.as_ref().filter(|key| key.is_usable()) {
            return Ok(Some(key.clone()));
        }
        let Some(name) = &self.key_env else {
            return Ok(None);
        };
        std::env::var(name)
            .ok()
            .map(|value| Key::new(&value))
            .filter(Key::is_usable)
            .map(Some)
            .ok_or_else(|| Error::new(codes::KEY_MISSING).with_arg("variable", name.as_str()))
    }

    /// The address of a path below the base address.
    pub(super) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url.trim().trim_end_matches('/'))
    }
}

impl Kind {
    /// Reads `chat` or `messages`.
    ///
    /// # Errors
    ///
    /// `ab.assist.config_invalid` for anything else.
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim() {
            "chat" => Ok(Self::Chat),
            "messages" => Ok(Self::Messages),
            _ => Err(invalid("provider")),
        }
    }
}

struct Url<'a> {
    secure: bool,
    host: &'a str,
}

/// Splits scheme and host. User information, a query and a fragment are refused: they can hide the
/// real host or carry a key.
fn parse_url(url: &str) -> Option<Url<'_>> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let bad = |c: char| matches!(c, '@' | '?' | '#' | '\\') || c.is_whitespace() || c.is_control();
    if rest.contains(bad) {
        return None;
    }
    let authority = rest.split('/').next().unwrap_or_default();
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (host, port) = v6.split_once(']')?;
        (
            host,
            port.strip_prefix(':').or(port.is_empty().then_some("")),
        )
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port).filter(|p| !p.is_empty())),
            None => (authority, Some("")),
        }
    };
    let port = port?;
    (!host.is_empty() && (port.is_empty() || port.parse::<u16>().is_ok()))
        .then_some(Url { secure, host })
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn check_url(url: &str) -> Result<()> {
    let parsed = parse_url(url).ok_or_else(|| invalid("url"))?;
    if parsed.secure || is_loopback(parsed.host) {
        Ok(())
    } else {
        Err(Error::new(codes::INSECURE_URL))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_key_goes_before_the_variable() {
        let config = ProviderConfig {
            key_env: Some("ARCHBUILDER_TEST_NO_SUCH_VARIABLE".to_owned()),
            saved_key: Some(Key::new(" saved-key-value\n")),
            ..ProviderConfig::new(Kind::Chat)
        };
        assert_eq!(config.key().unwrap().unwrap().expose(), "saved-key-value");
    }

    #[test]
    fn only_https_or_this_machine() {
        for good in [
            "https://api.example.com",
            "https://api.example.com:8443/v1/",
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080",
            "http://[::1]:8080/v1",
        ] {
            assert!(check_url(good).is_ok(), "{good}");
        }
        for plain in [
            "http://example.com",
            "http://192.168.1.4:1234/v1",
            "http://localhost.example.com",
        ] {
            assert_eq!(
                check_url(plain).unwrap_err().code(),
                "ab.assist.insecure_url",
                "{plain}"
            );
        }
        for bad in [
            "",
            "example.com",
            "ftp://localhost",
            "http://localhost@example.com",
            "http://localhost:80@example.com/",
            "https://example.com/?key=secret",
            "https://",
            "https://a b",
            "http://localhost:99999",
            "http://[::1",
        ] {
            assert_eq!(
                check_url(bad).unwrap_err().code(),
                "ab.assist.config_invalid",
                "{bad}"
            );
        }
    }

    #[test]
    fn a_pasted_key_is_refused_and_not_repeated() {
        let config = ProviderConfig {
            key_env: Some("sk-secret-123".to_owned()),
            ..ProviderConfig::new(Kind::Messages)
        };
        let error = config.check().unwrap_err();
        assert_eq!(error.code(), "ab.assist.config_invalid");
        assert!(!format!("{error:?}").contains("secret"));
        assert_eq!(format!("{:?}", Key::new("sk-secret")), "Key(hidden)");
        assert_eq!(Key::new("sk-secret").redact("bad sk-secret!"), "bad [key]!");
    }

    #[test]
    fn the_environment_selects_the_provider() {
        assert!(ProviderConfig::from_vars(|_| None).unwrap().is_none());
        let config = ProviderConfig::from_vars(|name| match name {
            "ARCHBUILDER_ASSIST_PROVIDER" => Some("chat".to_owned()),
            "ARCHBUILDER_ASSIST_MODEL" => Some("local".to_owned()),
            _ => None,
        })
        .unwrap()
        .unwrap();
        assert_eq!((config.kind, config.model.as_str()), (Kind::Chat, "local"));
        assert!(config.is_local() && config.check().is_ok());
        assert!(ProviderConfig::from_vars(|_| Some("other".to_owned())).is_err());
    }
}
