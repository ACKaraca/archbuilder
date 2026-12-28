//! The prompts of commands that take a list of plan points until Enter: room separation lines,
//! mass outlines and boundary chains.

use arc_base::Result;
use arc_command::prompt::{
    Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use serde_json::{Map, Value as Json};

use crate::outline;
use crate::structure::LANGUAGE_SETTING;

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
    /// Whether a rectangle or a polygon can be given instead, sent as closed points.
    pub shapes: bool,
}

impl PromptMachine for PointsPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        let mut points: Vec<Json> = Vec::new();
        let done = |points: Vec<Json>, closed: bool| {
            let mut params = Map::new();
            params.insert("points".into(), Json::Array(points));
            // An outline of three points or more is closed anyway.
            if closed && self.least < 3 {
                params.insert("closed".into(), Json::from(true));
            }
            for key in self.keep {
                if let Some(v) = state.preset.get(*key) {
                    params.insert((*key).into(), v.clone());
                }
            }
            Ok(Step::Done(params))
        };
        let turkish = || {
            state
                .setting(LANGUAGE_SETTING)
                .is_some_and(|v| v.as_str().is_some_and(|l| l.starts_with("tr")))
        };
        let mut at = 0;
        while let Some(answer) = state.answers.get(at) {
            at += 1;
            match &answer.input {
                PromptInput::Point(p) => points.push(Json::from(vec![p.x, p.y])),
                PromptInput::Keyword(k) if k == "done" && points.len() >= self.least => {
                    return done(points, false);
                }
                PromptInput::Keyword(k)
                    if self.shapes && points.is_empty() && outline::is_shape(k) =>
                {
                    match outline::walk(k, state, &mut at, &[], turkish(), |_, _| Ok(())) {
                        Err(prompt) => return Ok(Step::Ask(*prompt)),
                        Ok(Some((corners, _))) => {
                            let corners = corners.iter().map(|p| Json::from(p.to_vec()));
                            return done(corners.collect(), true);
                        }
                        // Refused by the check before it got here.
                        Ok(None) => {}
                    }
                }
                _ => {}
            }
        }
        let count = points.len();
        let message = if count == 0 { self.first } else { self.next };
        let mut prompt = Prompt::new(
            format!("point-{}", state.answers.len()),
            message,
            Accept::Point {
                dims: PointDims::Two,
            },
        )
        .with_arg("count", count.to_string());
        if self.shapes && count == 0 {
            prompt = prompt.or(Accept::keywords(outline::keywords(turkish(), false)));
        }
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

    fn check(&self, state: &PromptState<'_>, prompt: &Prompt, input: &PromptInput) -> Result<()> {
        outline::check(state, prompt, input)
    }
}
