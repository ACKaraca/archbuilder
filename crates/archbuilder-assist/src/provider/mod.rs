//! Language model providers: one request and reply type over two wire formats.
//!
//! [`chat`] is the chat-completions format (also spoken by local model runtimes) and [`messages`]
//! the Messages format. Both are pure functions from and to JSON; [`Client`] joins one of them with
//! a [`Transport`], and [`http`] is the transport over the network (feature `http`). [`Replay`]
//! answers from a list, for tests and recorded runs.

pub mod chat;
mod client;
pub mod codes;
mod config;
#[cfg(feature = "http")]
pub mod http;
pub mod messages;
mod replay;
mod sse;

use std::time::Duration;

use arc_base::{Cancel, Result};
use serde_json::Value;

pub use client::Client;
pub use config::{Key, Kind, ProviderConfig};
pub use replay::Replay;

/// A language model that answers with text and tool calls.
pub trait Provider: Send + Sync {
    /// The name of the provider and model, for the log and the screen.
    fn name(&self) -> String;

    /// Sends the conversation and reads the next turn. `on_text` receives the visible text as it
    /// arrives; the reply holds all of it again.
    ///
    /// # Errors
    ///
    /// The codes of [`codes`], or `base.cancelled`.
    fn complete(
        &self,
        request: &Request,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply>;
}

/// One turn's request: the whole conversation so far. The history only ever grows; a provider may
/// refuse one that was edited.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    /// The instructions of the assistant.
    pub system: String,
    /// The conversation, oldest first.
    pub messages: Vec<Message>,
    /// The tools the model may call.
    pub tools: Vec<Tool>,
}

/// A tool the model may call.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    /// The name of the tool.
    pub name: String,
    /// What it does and when to use it.
    pub description: String,
    /// The JSON schema of its input object.
    pub schema: Value,
}

/// One turn of the conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// A text of the user.
    User(String),
    /// A turn of the model, as it was received.
    Assistant(Reply),
    /// The answers to every tool call of the turn before.
    Results(Vec<ToolResult>),
}

/// A turn of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// The visible text.
    pub text: String,
    /// The tools it calls.
    pub calls: Vec<ToolCall>,
    /// Why the turn ended.
    pub stop: Stop,
    /// The tokens used.
    pub usage: Usage,
    /// The provider's own content, sent back unchanged on the next turn.
    pub raw: Value,
}

/// A tool call of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// The identifier its result names.
    pub id: String,
    /// The tool.
    pub name: String,
    /// The input. An empty object when `malformed` is set.
    pub input: Value,
    /// Why the input cannot be used: it is not a JSON object. The tool is not run; the message goes
    /// back to the model.
    pub malformed: Option<String>,
}

/// The answer to a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// The identifier of the call.
    pub id: String,
    /// The answer.
    pub content: String,
    /// Whether the call failed.
    pub is_error: bool,
}

/// Why a turn ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The answer is complete.
    Done,
    /// The model waits for the results of its tool calls.
    Tools,
    /// The answer was cut at the length limit; its tool calls are not run.
    Length,
    /// The provider declined to answer.
    Refused,
    /// Another reason, by the provider's name for it.
    Other(String),
}

/// The tokens of a turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Usage {
    /// Tokens read, those read from or written to a cache included.
    pub input: u64,
    /// Those of `input` that were read from a cache, which costs a small part of the price.
    pub cached: u64,
    /// Tokens written.
    pub output: u64,
}

impl Usage {
    /// Both kinds together.
    #[must_use]
    pub fn total(self) -> u64 {
        self.input.saturating_add(self.output)
    }

    /// Adds the use of another turn.
    pub fn add(&mut self, other: Self) {
        self.input = self.input.saturating_add(other.input);
        self.cached = self.cached.saturating_add(other.cached);
        self.output = self.output.saturating_add(other.output);
    }
}

/// The start of an answer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Head {
    /// The HTTP status.
    pub status: u16,
    /// Whether the body is a stream of events rather than one document.
    pub events: bool,
    /// How long the provider asks to wait before the next try.
    pub retry_after: Option<Duration>,
}

/// Sends one POST request. A status other than success is an answer, not an error.
pub trait Transport: Send + Sync {
    /// Posts `body` and hands the answer to `sink` piece by piece as it arrives.
    ///
    /// # Errors
    ///
    /// `ab.assist.unreachable`, `ab.assist.timeout`, `ab.assist.reply_too_large`,
    /// `base.cancelled`, or the error `sink` returned.
    fn post(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: Vec<u8>,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Head, &[u8]) -> Result<()>,
    ) -> Result<Head>;
}

/// The input of a call as an object, or why it is not one.
fn parse_input(text: &str) -> (Value, Option<String>) {
    let empty = || Value::Object(serde_json::Map::new());
    if text.trim().is_empty() {
        return (empty(), None);
    }
    match serde_json::from_str::<Value>(text) {
        Ok(value) if value.is_object() => (value, None),
        Ok(_) => (empty(), Some("the input is not a JSON object".to_owned())),
        Err(error) => (
            empty(),
            Some(format!("the input is not valid JSON: {error}")),
        ),
    }
}

/// A whole number of a reply, 0 when it is missing.
fn number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

/// A text of a reply, empty when it is missing.
fn text<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or("")
}
