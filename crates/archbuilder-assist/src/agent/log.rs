//! The record of what was sent to a provider and what came of it: one JSON line for each request.
//!
//! The texts of a request and its answer are only in it when the person turned that on. The key of
//! the provider never is.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use arc_base::Error;
use serde::Serialize;

use super::{Outcome, Stopped, Trace};

/// What became of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Every item was applied.
    Applied,
    /// Some items were applied.
    PartlyApplied,
    /// It was discarded.
    Discarded,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Entry {
    /// A request.
    Request {
        /// Milliseconds since 1970, UTC.
        time: u64,
        /// The provider and the model.
        provider: String,
        /// The kinds of data that were sent.
        sent: Vec<&'static str>,
        /// What it used and how much was sent.
        #[serde(flatten)]
        trace: Trace,
        /// The proposal, if there is one.
        proposal: Option<String>,
        /// Why the run ended early.
        stopped: Option<Stopped>,
        /// The code of the error that ended the run.
        error: Option<&'static str>,
        /// The request and the answer, when the person turned that on.
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<[String; 2]>,
    },
    /// The decision on a proposal.
    Decision {
        /// Milliseconds since 1970, UTC.
        time: u64,
        /// The proposal.
        proposal: String,
        /// What became of it.
        decision: Decision,
        /// The number of items applied.
        items: usize,
    },
}

/// The kinds of data the tools send.
fn sent(tools: &BTreeMap<String, u32>) -> Vec<&'static str> {
    let used = |names: &[&str]| names.iter().any(|n| tools.contains_key(*n));
    let mut out = vec!["request", "commands"];
    if used(&["model_overview"]) {
        out.push("model_structure");
    }
    if used(&[
        "find_objects",
        "object_details",
        "run_command",
        "locate",
        "check",
    ]) {
        out.push("object_data");
    }
    out
}

impl Entry {
    /// The entry of a finished request. `text` is what the person wrote; give it only when the
    /// person turned the recording of texts on.
    #[must_use]
    pub fn of(time: u64, provider: String, outcome: &Outcome, text: Option<&str>) -> Self {
        Self::Request {
            time,
            provider,
            sent: sent(&outcome.trace.tools),
            trace: outcome.trace.clone(),
            proposal: outcome.proposal.as_ref().map(|p| p.id.clone()),
            stopped: outcome.stopped.clone(),
            error: None,
            content: text.map(|t| [t.to_owned(), outcome.answer.clone()]),
        }
    }

    /// The entry of a request that failed; `trace` is [`super::Conversation::last`].
    #[must_use]
    pub fn failed(time: u64, provider: String, trace: &Trace, error: &Error) -> Self {
        Self::Request {
            time,
            provider,
            sent: sent(&trace.tools),
            trace: trace.clone(),
            proposal: None,
            stopped: None,
            error: Some(error.code()),
            content: None,
        }
    }

    /// Appends the entry to the file at `path`, which is made when it does not exist.
    ///
    /// # Errors
    /// The error of the file system.
    pub fn append(&self, path: &Path) -> std::io::Result<()> {
        let mut line = serde_json::to_string(self)?;
        line.push('\n');
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(line.as_bytes())
    }
}
