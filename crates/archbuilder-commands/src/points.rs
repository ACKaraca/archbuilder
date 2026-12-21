//! The prompts of commands that take a list of plan points until Enter: room separation lines,
//! mass outlines and boundary chains.

use arc_command::prompt::{
    Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_base::Result;
use serde_json::{Map, Value as Json};

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

const KEY_DONE: Msg = Msg {
    message_id: "ab-keyword-points-done",
};

/// Asks for points until Enter and sends them as `points`, with the preset parameters `keep`.
#[derive(Debug)]
pub struct PointsPrompts {
    /// The prompt for the first point.
    pub first: &'static str,
    /// The prompt for every further point.
    pub next: &'static str,
    /// The fewest points.
    pub least: usize,
    /// The preset parameters passed on.
    pub keep: &'static [&'static str],
}

impl PromptMachine for PointsPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut points: Vec<Json> = Vec::new();
        for answer in state.answers {
            match &answer.input {
                PromptInput::Point(p) => points.push(Json::from(vec![p.x, p.y])),
                PromptInput::Keyword(k) if k == "done" && points.len() >= self.least => {
                    let mut params = Map::new();
                    params.insert("points".into(), Json::Array(points));
                    for key in self.keep {
                        if let Some(v) = state.preset.get(*key) {
                            params.insert((*key).into(), v.clone());
                        }
                    }
                    return Ok(Step::Done(params));
                }
                _ => {}
            }
        }
        let count = points.len();
        let message = if count == 0 {
            self.first
        } else {
            self.next
        };
        let mut prompt = Prompt::new(
            format!("point-{}", state.answers.len()),
            message,
            Accept::Point {
                dims: PointDims::Two,
            },
        )
        .with_arg("count", count.to_string());
        if count >= self.least {
            prompt = prompt
                .or(Accept::keywords([KeywordOption::new(
                    "done",
                    KEY_DONE.message_id,
                )
                .with_shortcut('d')]))
                .with_default(PromptInput::Keyword("done".to_owned()));
        }
        Ok(Step::Ask(prompt))
    }
}
