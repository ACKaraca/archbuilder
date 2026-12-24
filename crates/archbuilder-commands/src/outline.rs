//! The shapes of the wall tool in the sketch prompts of floors, ceilings, roofs and room
//! separation lines: a rectangle, a polygon or a circle from two points.

use arc_base::{Error, Result};
use arc_command::prompt::{Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptState};
use archbuilder_model::shape::{MAX_SIDES, MIN_SIDES, Segment, Shape};

use crate::error::codes;
use crate::wall::Msg;

/// The corners of an outline in order, and its arc edges as pairs of the number of the vertex the
/// edge starts at and its bulge.
pub type Outline = (Vec<[f64; 2]>, Vec<[f64; 2]>);

/// The sides a polygon has when none are given.
pub const SIDES: u32 = 6;

const PROMPT_SIDES: Msg = Msg {
    message_id: "ab-prompt-outline-sides",
};
const PROMPT_POINT: Msg = Msg {
    message_id: "ab-prompt-outline-point",
};

/// The keywords that start a shape, in English or with the Turkish shortcuts; `circle` where the
/// element's edges may be arcs.
#[must_use]
pub fn keywords(turkish: bool, circle: bool) -> Vec<KeywordOption> {
    let key = |word, message_id, en, tr| {
        KeywordOption::new(word, message_id).with_shortcut(if turkish { tr } else { en })
    };
    let mut out = vec![
        key(
            "rectangle",
            Msg {
                message_id: "ab-keyword-outline-rectangle",
            }
            .message_id,
            'r',
            'r',
        ),
        key(
            "polygon",
            Msg {
                message_id: "ab-keyword-outline-polygon",
            }
            .message_id,
            'g',
            'n',
        ),
    ];
    if circle {
        out.push(key(
            "circle",
            Msg {
                message_id: "ab-keyword-outline-circle",
            }
            .message_id,
            'i',
            'i',
        ));
    }
    out
}

/// Whether a keyword starts a shape.
#[must_use]
pub fn is_shape(word: &str) -> bool {
    matches!(word, "rectangle" | "polygon" | "circle")
}

/// The shape `word` names through `a` and `b`: opposite corners of a rectangle, the center and a
/// corner of a polygon of `sides` sides, or the center and a point of a circle.
#[must_use]
pub fn outline(word: &str, a: [f64; 2], b: [f64; 2], sides: u32) -> Option<Outline> {
    let shape = match word {
        "rectangle" => Shape::Rectangle {
            corner: a,
            opposite: b,
        },
        "polygon" => Shape::Polygon {
            center: a,
            through: b,
            sides,
            circumscribed: false,
        },
        "circle" => Shape::Circle {
            center: a,
            through: b,
        },
        _ => return None,
    };
    // A boundary wants three corners: the halves of a circle are cut in two.
    let segments: Vec<Segment> = shape
        .segments()?
        .into_iter()
        .flat_map(|s| {
            if s.bulge == 0.0 {
                return vec![s];
            }
            let half = s.bulge / 2.0;
            let middle = [
                f64::midpoint(s.start[0], s.end[0]) + (s.end[1] - s.start[1]) * half,
                f64::midpoint(s.start[1], s.end[1]) - (s.end[0] - s.start[0]) * half,
            ];
            let bulge = s.bulge / (1.0 + s.bulge.hypot(1.0));
            vec![
                Segment {
                    start: s.start,
                    end: middle,
                    bulge,
                },
                Segment {
                    start: middle,
                    end: s.end,
                    bulge,
                },
            ]
        })
        .collect();
    let points = segments.iter().map(|s| s.start).collect();
    let arcs = segments
        .iter()
        .enumerate()
        .filter(|(_, s)| s.bulge != 0.0)
        .map(|(k, s)| [f64::from(u32::try_from(k).unwrap_or(u32::MAX)), s.bulge])
        .collect();
    Some((points, arcs))
}

/// Refuses, at the prompt, a number of sides a polygon does not take and a second point that
/// gives no shape.
///
/// # Errors
/// `ab.cmd.outline_shape`.
pub fn check(state: &PromptState<'_>, prompt: &Prompt, input: &PromptInput) -> Result<()> {
    let refused = || Err(Error::new(codes::OUTLINE_SHAPE));
    if prompt.message.id == PROMPT_SIDES.message_id
        && let PromptInput::Text(t) = input
        && sides_of(t).is_none()
    {
        return refused();
    }
    let arg = |name: &str| prompt.message.args.get(name);
    if prompt.message.id == PROMPT_POINT.message_id
        && arg("step").is_some_and(|s| s == "second")
        && let PromptInput::Point(b) = input
        && let Some(word) = arg("shape")
        && let Some(a) = state.answers.iter().rev().find_map(|a| match &a.input {
            PromptInput::Point(p) => Some(p),
            _ => None,
        })
    {
        let sides = arg("sides").and_then(|s| sides_of(s)).unwrap_or(SIDES);
        if outline(word, [a.x, a.y], [b.x, b.y], sides).is_none() {
            return refused();
        }
    }
    Ok(())
}

/// The sides a text answer gives, when it is a number a polygon takes.
#[must_use]
pub fn sides_of(text: &str) -> Option<u32> {
    text.trim()
        .parse()
        .ok()
        .filter(|n| (MIN_SIDES..=MAX_SIDES).contains(n))
}

/// The shape the answers are giving: its keyword, the sides of a polygon and its first point.
#[must_use]
pub fn given<'a>(
    answers: impl Iterator<Item = &'a PromptInput>,
) -> Option<(&'a str, u32, Option<[f64; 2]>)> {
    let mut found = None;
    let mut asked_sides = false;
    for input in answers {
        match (input, &mut found) {
            (PromptInput::Keyword(k), None) if is_shape(k) => {
                found = Some((k.as_str(), SIDES, None));
            }
            (PromptInput::Keyword(k), _) => asked_sides = k == "sides",
            (PromptInput::Text(t), Some((_, sides, _))) if asked_sides => {
                *sides = sides_of(t).unwrap_or(*sides);
                asked_sides = false;
            }
            (PromptInput::Point(p), Some((_, _, first @ None))) => *first = Some([p.x, p.y]),
            _ => {}
        }
    }
    found
}

/// Reads the answers that follow the keyword `word` from `*at` on. The shape's prompts also offer
/// `options`, the caller's values; `other` reads the answers that follow one of them.
///
/// # Errors
/// The next prompt of the shape, or of a value, while an answer is missing.
pub fn walk(
    word: &str,
    state: &PromptState<'_>,
    at: &mut usize,
    options: &[KeywordOption],
    turkish: bool,
    mut other: impl FnMut(&str, &mut usize) -> std::result::Result<(), Box<Prompt>>,
) -> std::result::Result<Option<Outline>, Box<Prompt>> {
    let next = |at: &mut usize, prompt: Prompt| {
        let answer = state.answers.get(*at).ok_or_else(|| Box::new(prompt))?;
        *at += 1;
        Ok::<_, Box<Prompt>>(&answer.input)
    };
    let mut options = options.to_vec();
    if word == "polygon" {
        let sides = Msg {
            message_id: "ab-keyword-outline-sides",
        };
        options.push(
            KeywordOption::new("sides", sides.message_id).with_shortcut(if turkish {
                'n'
            } else {
                'd'
            }),
        );
    }
    let mut sides = SIDES;
    let mut points = Vec::with_capacity(2);
    while points.len() < 2 {
        let step = if points.is_empty() { "first" } else { "second" };
        let mut prompt = Prompt::new(
            format!("{word}-{at}"),
            PROMPT_POINT.message_id,
            Accept::Point {
                dims: PointDims::Two,
            },
        )
        .with_arg("shape", word)
        .with_arg("step", step)
        .with_arg("sides", sides.to_string());
        if !options.is_empty() {
            prompt = prompt.or(Accept::keywords(options.clone()));
        }
        match next(at, prompt)? {
            PromptInput::Point(p) => points.push([p.x, p.y]),
            PromptInput::Keyword(k) if k == "sides" => {
                let prompt = Prompt::new(
                    format!("sides-{at}"),
                    PROMPT_SIDES.message_id,
                    Accept::Text {
                        min_chars: 1,
                        max_chars: Some(4),
                    },
                )
                .with_default(PromptInput::Text(sides.to_string()));
                if let PromptInput::Text(t) = next(at, prompt)? {
                    sides = sides_of(t).unwrap_or(sides);
                }
            }
            PromptInput::Keyword(k) => other(k, at)?,
            _ => {}
        }
    }
    Ok(match points.as_slice() {
        &[a, b] => outline(word, a, b, sides),
        _ => None,
    })
}
