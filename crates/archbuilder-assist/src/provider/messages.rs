//! The Messages format: `POST {base}/v1/messages`.

use arc_base::{Error, Result};
use serde_json::{Map, Value, json};

use super::{
    Message, ProviderConfig, Reply, Request, Stop, ToolCall, Usage, codes, number, parse_input,
    text,
};

/// The version of the format this module speaks.
pub const VERSION: &str = "2026-10-21";

/// The request body.
#[must_use]
pub fn encode(request: &Request, config: &ProviderConfig) -> Value {
    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|message| match message {
            Message::User(text) => json!({ "role": "user", "content": text }),
            Message::Assistant(reply) => json!({ "role": "assistant", "content": reply.raw }),
            Message::Results(results) => {
                let blocks: Vec<Value> = results
                    .iter()
                    .map(|r| {
                        json!({
                            "type": "tool_result",
                            "tool_use_id": r.id,
                            "content": r.content,
                            "is_error": r.is_error,
                        })
                    })
                    .collect();
                json!({ "role": "user", "content": blocks })
            }
        })
        .collect();
    let tools: Vec<Value> = request
        .tools
        .iter()
        .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.schema }))
        .collect();
    let mut body = json!({
        "model": config.model,
        "max_tokens": config.max_tokens,
        "system": request.system,
        // Every turn repeats the conversation, so the part before the last block is cached.
        "cache_control": { "type": "ephemeral" },
        "messages": messages,
    });
    if let Some(body) = body.as_object_mut() {
        if !tools.is_empty() {
            body.insert("tools".to_owned(), tools.into());
        }
        if let Some(effort) = &config.effort {
            body.insert("output_config".to_owned(), json!({ "effort": effort }));
        }
        if config.stream {
            body.insert("stream".to_owned(), true.into());
        }
    }
    body
}

/// Reads a complete answer.
///
/// # Errors
///
/// `ab.assist.reply_invalid` when it has no content list.
pub fn decode(answer: &Value) -> Result<Reply> {
    let content = answer
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new(codes::REPLY_INVALID).with_detail("missing", "content"))?;
    let mut said = String::new();
    let mut calls = Vec::new();
    for block in content {
        match text(block, "/type") {
            "text" => said.push_str(text(block, "/text")),
            "tool_use" => {
                let input = block.get("input").cloned().unwrap_or_default();
                let malformed =
                    (!input.is_object()).then(|| "the input is not a JSON object".to_owned());
                calls.push(ToolCall {
                    id: text(block, "/id").to_owned(),
                    name: text(block, "/name").to_owned(),
                    input: if malformed.is_some() {
                        json!({})
                    } else {
                        input
                    },
                    malformed,
                });
            }
            // Thinking and any block added to the format later stay in `raw`.
            _ => {}
        }
    }
    let stop = match text(answer, "/stop_reason") {
        "end_turn" | "stop_sequence" => Stop::Done,
        "tool_use" => Stop::Tools,
        "max_tokens" | "model_context_window_exceeded" => Stop::Length,
        "refusal" => Stop::Refused,
        other => Stop::Other(other.to_owned()),
    };
    Ok(Reply {
        text: said,
        calls,
        stop,
        usage: Usage {
            input: number(answer, "/usage/input_tokens")
                .saturating_add(number(answer, "/usage/cache_read_input_tokens"))
                .saturating_add(number(answer, "/usage/cache_creation_input_tokens")),
            cached: number(answer, "/usage/cache_read_input_tokens"),
            output: number(answer, "/usage/output_tokens"),
        },
        raw: Value::Array(content.clone()),
    })
}

/// Puts the events of a streamed answer together to the complete one.
#[derive(Debug, Default)]
pub(super) struct Stream {
    content: Vec<Value>,
    /// The input text of the block being written, when it is a tool call.
    input: String,
    malformed: Vec<(usize, String)>,
    stop_reason: Value,
    usage: Map<String, Value>,
    ended: bool,
}

impl Stream {
    /// Takes one event; visible text goes to `on_text`.
    pub(super) fn event(&mut self, event: &Value, on_text: &mut dyn FnMut(&str)) {
        match text(event, "/type") {
            "message_start" => self.add_usage(event.pointer("/message/usage")),
            "content_block_start" => {
                self.content
                    .push(event.get("content_block").cloned().unwrap_or_default());
                self.input.clear();
            }
            "content_block_delta" => self.delta(event, on_text),
            "content_block_stop" => self.close_block(),
            "message_delta" => {
                self.stop_reason = event
                    .pointer("/delta/stop_reason")
                    .cloned()
                    .unwrap_or_default();
                self.add_usage(event.get("usage"));
            }
            "message_stop" => self.ended = true,
            _ => {}
        }
    }

    fn add_usage(&mut self, usage: Option<&Value>) {
        for (name, value) in usage.and_then(Value::as_object).into_iter().flatten() {
            self.usage.insert(name.clone(), value.clone());
        }
    }

    fn delta(&mut self, event: &Value, on_text: &mut dyn FnMut(&str)) {
        let Some(block) = self.content.last_mut().and_then(Value::as_object_mut) else {
            return;
        };
        let mut append = |field: &str, piece: &str| {
            if let Value::String(whole) = block.entry(field.to_owned()).or_insert_with(|| "".into())
            {
                whole.push_str(piece);
            }
        };
        match text(event, "/delta/type") {
            "text_delta" => {
                let piece = text(event, "/delta/text");
                append("text", piece);
                on_text(piece);
            }
            "thinking_delta" => append("thinking", text(event, "/delta/thinking")),
            "signature_delta" => append("signature", text(event, "/delta/signature")),
            "input_json_delta" => self.input.push_str(text(event, "/delta/partial_json")),
            _ => {}
        }
    }

    fn close_block(&mut self) {
        let at = self.content.len().saturating_sub(1);
        let Some(block) = self.content.last_mut().and_then(Value::as_object_mut) else {
            return;
        };
        if self.input.is_empty() {
            return;
        }
        let (input, malformed) = parse_input(&std::mem::take(&mut self.input));
        block.insert("input".to_owned(), input);
        if let Some(reason) = malformed {
            self.malformed.push((at, reason));
        }
    }

    /// The complete answer.
    pub(super) fn finish(mut self) -> Result<Reply> {
        self.close_block();
        if !self.ended {
            return Err(Error::new(codes::REPLY_INVALID).with_detail("missing", "message_stop"));
        }
        let mut reply = decode(&json!({
            "content": self.content,
            "stop_reason": self.stop_reason,
            "usage": self.usage,
        }))?;
        for (at, reason) in self.malformed {
            let id = self
                .content
                .get(at)
                .map(|b| text(b, "/id"))
                .unwrap_or_default();
            if let Some(call) = reply.calls.iter_mut().find(|c| c.id == id) {
                call.malformed = Some(reason);
            }
        }
        Ok(reply)
    }
}
