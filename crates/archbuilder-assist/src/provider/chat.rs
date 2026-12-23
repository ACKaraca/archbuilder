//! The chat-completions format: `POST {base}/chat/completions`.

use arc_base::{Error, Result};
use serde_json::{Value, json};

use super::{
    Message, ProviderConfig, Reply, Request, Stop, ToolCall, Usage, codes, number, parse_input,
    text,
};

/// The field that limits the answer. Newer servers refuse the first name and ask for the second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LimitField {
    /// `max_tokens`, which local runtimes know.
    #[default]
    MaxTokens,
    /// `max_completion_tokens`.
    MaxCompletionTokens,
}

impl LimitField {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::MaxTokens => "max_tokens",
            Self::MaxCompletionTokens => "max_completion_tokens",
        }
    }
}

/// The request body.
#[must_use]
pub fn encode(request: &Request, config: &ProviderConfig, limit: LimitField) -> Value {
    let mut messages = Vec::with_capacity(request.messages.len() + 1);
    if !request.system.is_empty() {
        messages.push(json!({ "role": "system", "content": request.system }));
    }
    for message in &request.messages {
        match message {
            Message::User(text) => messages.push(json!({ "role": "user", "content": text })),
            Message::Assistant(reply) => messages.push(reply.raw.clone()),
            Message::Results(results) => messages.extend(results.iter().map(|r| {
                // The format has no error mark on a result, so the text says it.
                let content = if r.is_error {
                    format!("Error: {}", r.content)
                } else {
                    r.content.clone()
                };
                json!({ "role": "tool", "tool_call_id": r.id, "content": content })
            })),
        }
    }
    let tools: Vec<Value> = request
        .tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.schema,
                },
            })
        })
        .collect();
    let mut body = json!({ "model": config.model, "messages": messages });
    if let Some(body) = body.as_object_mut() {
        body.insert(limit.name().to_owned(), config.max_tokens.into());
        if !tools.is_empty() {
            body.insert("tools".to_owned(), tools.into());
        }
        if let Some(effort) = &config.effort {
            body.insert("reasoning_effort".to_owned(), effort.clone().into());
        }
        if config.stream {
            body.insert("stream".to_owned(), true.into());
            body.insert(
                "stream_options".to_owned(),
                json!({ "include_usage": true }),
            );
        }
    }
    body
}

/// Reads a complete answer.
///
/// # Errors
///
/// `ab.assist.reply_invalid` when it has no message.
pub fn decode(answer: &Value) -> Result<Reply> {
    let message = answer
        .pointer("/choices/0/message")
        .filter(|m| m.is_object())
        .ok_or_else(|| Error::new(codes::REPLY_INVALID).with_detail("missing", "choices"))?;
    let calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|call| {
            // Some local runtimes send the arguments as an object instead of a text.
            let (id, name) = (text(call, "/id"), text(call, "/function/name"));
            let arguments = match call.pointer("/function/arguments") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            (id.to_owned(), name.to_owned(), arguments)
        })
        .collect();
    let refusal = !text(message, "/refusal").is_empty();
    let said = if refusal {
        text(message, "/refusal")
    } else {
        text(message, "/content")
    };
    let stop = if refusal {
        "content_filter"
    } else {
        text(answer, "/choices/0/finish_reason")
    };
    Ok(reply(said.to_owned(), calls, stop, usage(answer)))
}

fn usage(answer: &Value) -> Usage {
    Usage {
        input: number(answer, "/usage/prompt_tokens"),
        cached: number(answer, "/usage/prompt_tokens_details/cached_tokens"),
        output: number(answer, "/usage/completion_tokens"),
    }
}

/// Builds the reply. The turn that is sent back holds only the fields every server accepts, with
/// arguments that are always valid JSON.
fn reply(said: String, calls: Vec<(String, String, String)>, stop: &str, usage: Usage) -> Reply {
    let calls: Vec<ToolCall> = calls
        .into_iter()
        .enumerate()
        .map(|(i, (id, name, arguments))| {
            let (input, malformed) = parse_input(&arguments);
            let id = if id.is_empty() {
                format!("call_{i}")
            } else {
                id
            };
            ToolCall {
                id,
                name,
                input,
                malformed,
            }
        })
        .collect();
    let mut raw = json!({ "role": "assistant", "content": said });
    if let (false, Some(raw)) = (calls.is_empty(), raw.as_object_mut()) {
        let calls: Vec<Value> = calls
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "type": "function",
                    "function": { "name": c.name, "arguments": c.input.to_string() },
                })
            })
            .collect();
        raw.insert("tool_calls".to_owned(), calls.into());
    }
    let stop = match stop {
        "length" => Stop::Length,
        "content_filter" => Stop::Refused,
        // Several runtimes report `stop`, or nothing, for a turn that calls tools.
        "tool_calls" | "stop" | "" if !calls.is_empty() => Stop::Tools,
        "stop" | "" => Stop::Done,
        other => Stop::Other(other.to_owned()),
    };
    Reply {
        text: said,
        calls,
        stop,
        usage,
        raw,
    }
}

/// Puts the events of a streamed answer together to the complete one.
#[derive(Debug, Default)]
pub(super) struct Stream {
    text: String,
    /// The server's index, identifier, name and argument text of each call.
    calls: Vec<(Option<u64>, String, String, String)>,
    refused: bool,
    stop: String,
    usage: Usage,
    ended: bool,
}

impl Stream {
    /// Takes the data of one event; visible text goes to `on_text`.
    pub(super) fn event(&mut self, event: &Value, on_text: &mut dyn FnMut(&str)) {
        if event.get("usage").is_some_and(Value::is_object) {
            self.usage = usage(event);
        }
        for field in ["/choices/0/delta/content", "/choices/0/delta/refusal"] {
            let piece = text(event, field);
            if !piece.is_empty() {
                self.refused |= field.ends_with("refusal");
                self.text.push_str(piece);
                on_text(piece);
            }
        }
        let calls = event
            .pointer("/choices/0/delta/tool_calls")
            .and_then(Value::as_array);
        for call in calls.into_iter().flatten() {
            self.call(call);
        }
        let stop = text(event, "/choices/0/finish_reason");
        if !stop.is_empty() {
            stop.clone_into(&mut self.stop);
            self.ended = true;
        }
    }

    /// The end mark of the stream.
    pub(super) fn end(&mut self) {
        self.ended = true;
    }

    fn call(&mut self, call: &Value) {
        let index = call.get("index").and_then(Value::as_u64);
        let id = text(call, "/id");
        let known = self.calls.iter().rposition(|(i, known, _, _)| match index {
            Some(_) => *i == index && (id.is_empty() || known.is_empty() || known == id),
            None => id.is_empty() || known == id,
        });
        let at = known.unwrap_or_else(|| {
            self.calls
                .push((index, String::new(), String::new(), String::new()));
            self.calls.len() - 1
        });
        let Some((_, known, name, arguments)) = self.calls.get_mut(at) else {
            return;
        };
        if known.is_empty() {
            id.clone_into(known);
        }
        if name.is_empty() {
            text(call, "/function/name").clone_into(name);
        }
        match call.pointer("/function/arguments") {
            Some(Value::String(piece)) => arguments.push_str(piece),
            Some(Value::Null) | None => {}
            Some(whole) => arguments.push_str(&whole.to_string()),
        }
    }

    /// The complete answer.
    pub(super) fn finish(self) -> Result<Reply> {
        if !self.ended {
            return Err(Error::new(codes::REPLY_INVALID).with_detail("missing", "finish_reason"));
        }
        let calls = self
            .calls
            .into_iter()
            .map(|(_, id, name, args)| (id, name, args))
            .collect();
        let stop = if self.refused {
            "content_filter"
        } else {
            &self.stop
        };
        Ok(reply(self.text, calls, stop, self.usage))
    }
}
