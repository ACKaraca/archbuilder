//! The answer of a run that ended on its budget, made without another call to the model: what was
//! changed, and that the rest of the request is open.

use super::Toolbox;
use super::offline::say::{Message, number, say, told};

/// The most of the request that is quoted.
const QUOTED: usize = 200;

pub(super) fn cut_short(
    tools: &Toolbox<'_>,
    turkish: bool,
    request: &str,
    refused: Option<&str>,
) -> String {
    let turkish = turkish || request.contains(['ı', 'ğ', 'ş', 'İ', 'Ğ', 'Ş']);
    let mut done: Vec<String> = Vec::new();
    if let Some(design) = &tools.design {
        let [storeys, area] = [f64::from(design.metrics.storeys), design.metrics.gross_area]
            .map(|v| number(v, turkish));
        let message = Message {
            message_id: "ab-assist-cut-short-design",
        };
        done.push(say(
            turkish,
            &message,
            &[("storeys", &storeys), ("area", &area)],
        ));
    }
    // The first step of a run that goes on from a proposal is that proposal.
    let mut others = 0_u32;
    for step in &tools.steps {
        others += u32::from(step.done.is_empty());
        done.extend(step.done.iter().map(|text| told(text, turkish)));
    }
    if others > 0 {
        let message = Message {
            message_id: "ab-assist-cut-short-others",
        };
        done.push(say(turkish, &message, &[("count", &others.to_string())]));
    }
    let mut parts = vec![say(
        turkish,
        &Message {
            message_id: "ab-assist-cut-short",
        },
        &[],
    )];
    let list: Vec<&str> = done.iter().map(|t| t.trim_end_matches('.')).collect();
    if list.is_empty() {
        let message = Message {
            message_id: "ab-assist-cut-short-nothing",
        };
        parts.push(say(turkish, &message, &[]));
    } else {
        let message = Message {
            message_id: "ab-assist-cut-short-done",
        };
        parts.push(say(turkish, &message, &[("list", &list.join("; "))]));
    }
    if let Some(reason) = refused {
        let message = Message {
            message_id: "ab-assist-cut-short-refused",
        };
        let reason = told(reason, turkish);
        parts.push(say(
            turkish,
            &message,
            &[("reason", reason.trim_end_matches('.'))],
        ));
    }
    let request = request.trim();
    let mut quoted: String = request.chars().take(QUOTED).collect();
    if quoted.len() < request.len() {
        quoted.push('…');
    }
    let message = Message {
        message_id: "ab-assist-cut-short-open",
    };
    parts.push(say(turkish, &message, &[("request", &quoted)]));
    parts.join(" ")
}
