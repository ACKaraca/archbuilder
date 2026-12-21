//! A provider that answers from a list.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use arc_base::{Cancel, Error, Result};
use serde_json::{Value, json};

use super::{Provider, Reply, Request, Stop, ToolCall, Usage, codes};

/// Answers with the given replies in order and keeps the requests it was sent.
#[derive(Debug, Default)]
pub struct Replay {
    replies: Mutex<VecDeque<Reply>>,
    requests: Mutex<Vec<Request>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Replay {
    /// A provider with these replies.
    #[must_use]
    pub fn new(replies: Vec<Reply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::default(),
        }
    }

    /// The requests received so far.
    #[must_use]
    pub fn requests(&self) -> Vec<Request> {
        lock(&self.requests).clone()
    }
}

impl Provider for Replay {
    fn name(&self) -> String {
        "replay".to_owned()
    }

    fn complete(
        &self,
        request: &Request,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply> {
        cancel.check()?;
        lock(&self.requests).push(request.clone());
        let reply = lock(&self.replies).pop_front().ok_or_else(|| {
            Error::new(codes::UNREACHABLE).with_detail("reason", "no more replies")
        })?;
        if !reply.text.is_empty() {
            on_text(&reply.text);
        }
        Ok(reply)
    }
}

impl Reply {
    /// A complete answer without tool calls.
    #[must_use]
    pub fn say(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            calls: Vec::new(),
            stop: Stop::Done,
            usage: Usage::default(),
            raw: json!([{ "type": "text", "text": text }]),
        }
    }

    /// A turn that calls tools, given as name and input; the identifiers are `call_0`, `call_1`…
    #[must_use]
    pub fn call(calls: &[(&str, Value)]) -> Self {
        let calls: Vec<ToolCall> = calls
            .iter()
            .enumerate()
            .map(|(i, (name, input))| ToolCall {
                id: format!("call_{i}"),
                name: (*name).to_owned(),
                input: input.clone(),
                malformed: None,
            })
            .collect();
        let raw = calls
            .iter()
            .map(|c| json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": c.input }))
            .collect();
        Self {
            text: String::new(),
            calls,
            stop: Stop::Tools,
            usage: Usage::default(),
            raw,
        }
    }
}
