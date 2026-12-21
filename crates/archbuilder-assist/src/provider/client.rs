//! A provider over a transport: headers, retries, status codes and the two formats.

use std::time::{Duration, Instant};

use arc_base::{Cancel, Error, Result};
use serde_json::Value;

use super::chat::LimitField;
use super::sse::Events;
use super::{
    Head, Key, Kind, Provider, ProviderConfig, Reply, Request, Transport, chat, codes, messages,
    text,
};

/// The largest answer that is read.
pub(super) const MAX_ANSWER: usize = 8 * 1024 * 1024;
/// The waits before the second and the third try.
const WAITS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(4)];
/// The longest wait a provider can ask for.
const MAX_WAIT: Duration = Duration::from_secs(30);

/// A provider that speaks one of the two formats over a [`Transport`].
pub struct Client<T> {
    config: ProviderConfig,
    transport: T,
}

impl<T: Transport> Client<T> {
    /// Joins settings and transport.
    ///
    /// # Errors
    ///
    /// The errors of [`ProviderConfig::check`].
    pub fn new(config: ProviderConfig, transport: T) -> Result<Self> {
        config.check()?;
        Ok(Self { config, transport })
    }

    /// The address and body a request would have, without the key: what the user sees before
    /// anything is sent.
    #[must_use]
    pub fn show(&self, request: &Request) -> (String, Value) {
        self.encode(request, LimitField::default())
    }

    fn encode(&self, request: &Request, limit: LimitField) -> (String, Value) {
        match self.config.kind {
            Kind::Chat => (
                self.config.url("/chat/completions"),
                chat::encode(request, &self.config, limit),
            ),
            Kind::Messages => (
                self.config.url("/v1/messages"),
                messages::encode(request, &self.config),
            ),
        }
    }

    fn headers(&self, key: Option<&Key>) -> Vec<(&'static str, String)> {
        let mut headers = vec![("content-type", "application/json".to_owned())];
        if self.config.kind == Kind::Messages {
            headers.push(("anthropic-version", messages::VERSION.to_owned()));
        }
        if let Some(key) = key {
            headers.push(match self.config.kind {
                Kind::Chat => ("authorization", format!("Bearer {}", key.expose())),
                Kind::Messages => ("x-api-key", key.expose().to_owned()),
            });
        }
        headers
    }

    /// One try: the reply, or the head and body of an answer that is not a success.
    fn attempt(
        &self,
        request: &Request,
        limit: LimitField,
        key: Option<&Key>,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<std::result::Result<Reply, (Head, Vec<u8>)>> {
        let (url, body) = self.encode(request, limit);
        let body = serde_json::to_vec(&body)
            .map_err(|e| Error::new(codes::REPLY_INVALID).with_source(e))?;
        let mut reader = Reader::new(self.config.kind);
        let mut read = 0_usize;
        let head = self.transport.post(
            &url,
            &self.headers(key),
            body,
            cancel,
            &mut |head, bytes| {
                read = read.saturating_add(bytes.len());
                if read > MAX_ANSWER {
                    return Err(Error::new(codes::REPLY_TOO_LARGE));
                }
                reader.take(head, bytes, on_text)
            },
        )?;
        if (200..300).contains(&head.status) {
            reader.finish(on_text).map(Ok)
        } else {
            Ok(Err((head, reader.whole)))
        }
    }
}

impl<T: Transport> Provider for Client<T> {
    fn name(&self) -> String {
        self.config.model.clone()
    }

    fn complete(
        &self,
        request: &Request,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply> {
        let key = self.config.key()?;
        let mut waits = WAITS.iter();
        let mut limit = LimitField::default();
        loop {
            cancel.check()?;
            let (head, body) = match self
                .attempt(request, limit, key.as_ref(), cancel, on_text)
                .map_err(|e| hide(e, key.as_ref()))?
            {
                Ok(reply) => return Ok(reply),
                Err(refused) => refused,
            };
            if head.status == 400
                && self.config.kind == Kind::Chat
                && limit == LimitField::MaxTokens
                && String::from_utf8_lossy(&body).contains(LimitField::MaxCompletionTokens.name())
            {
                limit = LimitField::MaxCompletionTokens;
                continue;
            }
            if !matches!(head.status, 429 | 500 | 502 | 503 | 504 | 529) {
                return Err(status_error(head.status, &body, key.as_ref()));
            }
            let wait = waits.next().map(|wait| head.retry_after.unwrap_or(*wait));
            // A provider that asks for a long pause is reported, not kept waiting for.
            let Some(wait) = wait.filter(|w| *w <= MAX_WAIT) else {
                return Err(status_error(head.status, &body, key.as_ref()));
            };
            sleep(wait, cancel)?;
        }
    }
}

/// An error that arrived inside a stream carries the provider's text; a key echoed in it is
/// removed.
fn hide(error: Error, key: Option<&Key>) -> Error {
    let Some(key) = key else { return error };
    let message = match error.arguments().get("message") {
        Some(arc_base::error::Value::Text(message)) => key.redact(message),
        _ => return error,
    };
    error.with_arg("message", message)
}

/// Waits, and stops at once when cancelled.
fn sleep(wait: Duration, cancel: &Cancel) -> Result<()> {
    let end = Instant::now() + wait;
    loop {
        cancel.check()?;
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

/// The error of an answer that is not a success: its status, the provider's error type and, except
/// for a refused key, its message. Headers are never part of it.
fn status_error(status: u16, body: &[u8], key: Option<&Key>) -> Error {
    let code = match status {
        401 | 403 => codes::KEY_REFUSED,
        429 | 503 | 529 => codes::BUSY,
        _ => codes::PROVIDER_ERROR,
    };
    let body: Value = serde_json::from_slice(body).unwrap_or_default();
    let kind = error_type(&body);
    let mut error = Error::new(code)
        .with_arg("status", i64::from(status))
        .with_detail("type", kind);
    if !matches!(status, 401 | 403) {
        let message = short(text(&body, "/error/message"));
        error = error.with_arg(
            "message",
            key.map_or(message.clone(), |k| k.redact(&message)),
        );
    }
    error
}

/// The provider's error type, kept to a plain identifier.
fn error_type(body: &Value) -> String {
    let kind: String = text(body, "/error/type")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(64)
        .collect();
    if kind.is_empty() {
        "unknown".to_owned()
    } else {
        kind
    }
}

fn short(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(400).collect()
}

/// Reads one answer in either form, a document or a stream of events.
struct Reader {
    events: Events,
    whole: Vec<u8>,
    form: Form,
    kind: Kind,
}

enum Form {
    Document,
    Chat(chat::Stream),
    Messages(messages::Stream),
}

impl Reader {
    fn new(kind: Kind) -> Self {
        Self {
            events: Events::default(),
            whole: Vec::new(),
            form: Form::Document,
            kind,
        }
    }

    fn take(&mut self, head: Head, bytes: &[u8], on_text: &mut dyn FnMut(&str)) -> Result<()> {
        if !head.events || !(200..300).contains(&head.status) {
            self.whole.extend_from_slice(bytes);
            return Ok(());
        }
        if matches!(self.form, Form::Document) {
            self.form = match self.kind {
                Kind::Chat => Form::Chat(chat::Stream::default()),
                Kind::Messages => Form::Messages(messages::Stream::default()),
            };
        }
        let form = &mut self.form;
        self.events
            .push(bytes, &mut |data| event(form, data, on_text))
    }

    fn finish(mut self, on_text: &mut dyn FnMut(&str)) -> Result<Reply> {
        let form = &mut self.form;
        self.events.finish(&mut |data| event(form, data, on_text))?;
        match self.form {
            Form::Chat(stream) => stream.finish(),
            Form::Messages(stream) => stream.finish(),
            Form::Document => {
                let answer: Value = serde_json::from_slice(&self.whole)
                    .map_err(|e| Error::new(codes::REPLY_INVALID).with_source(e))?;
                let reply = match self.kind {
                    Kind::Chat => chat::decode(&answer),
                    Kind::Messages => messages::decode(&answer),
                }?;
                if !reply.text.is_empty() {
                    on_text(&reply.text);
                }
                Ok(reply)
            }
        }
    }
}

fn event(form: &mut Form, data: &str, on_text: &mut dyn FnMut(&str)) -> Result<()> {
    if data.trim() == "[DONE]" {
        if let Form::Chat(stream) = form {
            stream.end();
        }
        return Ok(());
    }
    let event: Value =
        serde_json::from_str(data).map_err(|e| Error::new(codes::REPLY_INVALID).with_source(e))?;
    // Both formats report a failure after the start of the answer as an event with an error.
    if event.get("error").is_some_and(|e| !e.is_null()) {
        let kind = error_type(&event);
        let code = match kind.as_str() {
            "overloaded_error" | "rate_limit_error" => codes::BUSY,
            _ => codes::PROVIDER_ERROR,
        };
        return Err(Error::new(code)
            .with_arg("status", 200)
            .with_arg("message", short(text(&event, "/error/message")))
            .with_detail("type", kind));
    }
    match form {
        Form::Chat(stream) => stream.event(&event, on_text),
        Form::Messages(stream) => stream.event(&event, on_text),
        Form::Document => {}
    }
    Ok(())
}
