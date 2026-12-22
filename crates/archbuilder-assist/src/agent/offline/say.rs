//! What the assistant says without a model: sentences from the message catalogs, and the answers
//! of the tools, which are English, in the language of the person.

use serde_json::Value;

use crate::agent::texts;

/// A message of the catalog.
pub(super) struct Message {
    pub(super) message_id: &'static str,
}

/// A message with its arguments.
pub(super) fn say(turkish: bool, message: &Message, args: &[(&str, &str)]) -> String {
    let mut text = texts::messages(turkish)
        .get(message.message_id)
        .cloned()
        .unwrap_or_else(|| message.message_id.to_owned());
    for (name, value) in args {
        text = text.replace(&format!("{{ ${name} }}"), value);
    }
    text
}

/// A number with at most two decimals, with the decimal mark of the language.
pub(super) fn number(value: f64, turkish: bool) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if turkish {
        text.replace('.', ",")
    } else {
        text.to_owned()
    }
}

/// A text of the tools and the message that says it to a person. `{}` stands for a part that is
/// different each time; it is the argument `a`, the next one `b`, and so on.
struct Said {
    tool: &'static str,
    message_id: &'static str,
}

const ARGUMENTS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

macro_rules! said {
    ($($tool:literal => $message:expr,)*) => {
        &[$(Said { tool: $tool, message_id: $message.message_id },)*]
    };
}

use Message as M;

/// The texts of the tools, more special ones first.
const SAID: &[Said] = said! {
    // What was done.
    "the {} wall of {} moved {} m {}" => M { message_id: "ab-assist-did-wall-of-room" },
    "the wall between {} and {} moved {} m" => M { message_id: "ab-assist-did-wall-between" },
    "the {} side moved {} m {}" => M { message_id: "ab-assist-did-side" },
    "{} moved {} m" => M { message_id: "ab-assist-also-moved" },
    "{} is divided; the new room {} is on the {} side{}" => M { message_id: "ab-assist-did-divided" },
    "{} is divided; the new room {} is on the {} side" => M { message_id: "ab-assist-did-divided-plain" },
    "{} is now part of {}; {} m of wall were taken away" => M { message_id: "ab-assist-did-merged" },
    "{} walls are now {}" => M { message_id: "ab-assist-did-wall-type" },
    "{} walls deleted" => M { message_id: "ab-assist-did-walls-deleted" },
    "{} is now {}" => M { message_id: "ab-assist-did-renamed" },
    "{} joins {} and {}" => M { message_id: "ab-assist-did-joined" },
    "{} removed: {}" => M { message_id: "ab-assist-did-removed" },
    "{} is removed, with {} rooms" => M { message_id: "ab-assist-did-storey-removed" },
    "new, like {}: {}" => M { message_id: "ab-assist-did-storey-added" },
    "{} is {} m high; it was {} m" => M { message_id: "ab-assist-did-storey-height" },
    "{} roof of {}° instead of {} old roof" => M { message_id: "ab-assist-did-roof" },
    "{} roof of {}° instead of {} old roofs" => M { message_id: "ab-assist-did-roof" },
    "{} balcony added" => M { message_id: "ab-assist-did-balcony" },
    "{} balconies added" => M { message_id: "ab-assist-did-balcony" },
    "{} added" => M { message_id: "ab-assist-did-added" },
    // What else happened.
    "the furniture of {} was set out again" => M { message_id: "ab-assist-also-furniture" },
    "{} pieces of {} are now in the way of a wall or a door" => M { message_id: "ab-assist-also-in-the-way" },
    "the furniture stays: {}" => M { message_id: "ab-assist-also-furniture-stays" },
    "{}: {} pieces removed" => M { message_id: "ab-assist-also-pieces-removed" },
    "{}: {} pieces" => M { message_id: "ab-assist-also-pieces" },
    "; the wall stands beside a window or door, not exactly where asked{}" => M { message_id: "ab-assist-also-beside-window" },
    ", with a door between them" => M { message_id: "ab-assist-also-door-between" },
    "{} has {} m², {} m² are usual at least" => M { message_id: "ab-assist-also-small" },
    "{} is {} m wide, {} m are usual at least" => M { message_id: "ab-assist-also-narrow" },
    "outer doors of the copied ground floor became windows, because there is no ground in front of them" => M { message_id: "ab-assist-also-doors-to-windows" },
    "the new plans have no dimensions, tags or sheets yet: `complete_project` with `drawings` makes them" => M { message_id: "ab-assist-also-new-plans" },
    "the building has no stair, so none leads to the new storey" => M { message_id: "ab-assist-also-no-stair" },
    "{} of kind {} could not be copied" => M { message_id: "ab-assist-also-not-copied" },
    // Why something was not done, and what would work.
    "no wall can move that far. {} Moving the {} wall by {} m would work, which is {} m²" => M { message_id: "ab-assist-why-not-that-far-but" },
    "no wall can move that far. {}" => M { message_id: "ab-assist-why-not-that-far" },
    "the walls around do not let it become that size" => M { message_id: "ab-assist-why-walls-around" },
    "nothing would be left of the room" => M { message_id: "ab-assist-why-nothing-left" },
    "the room has no wall on that side" => M { message_id: "ab-assist-why-no-wall-there" },
    "the room has that size already" => M { message_id: "ab-assist-why-that-size-already" },
    "{} would be only {} m wide there; {} m are usual at least" => M { message_id: "ab-assist-why-way-too-narrow" },
    "{} is {} m deep in that direction; a part would be narrower than 0.5 m" => M { message_id: "ab-assist-why-part-too-narrow" },
    "the wall does not divide the room" => M { message_id: "ab-assist-why-does-not-divide" },
    "a part has no place for its label" => M { message_id: "ab-assist-why-no-place-for-label" },
    "a room has no place for its label" => M { message_id: "ab-assist-why-no-place-for-label" },
    "the room has another shape there; choose another side" => M { message_id: "ab-assist-why-other-shape" },
    "{} is where the wall would meet the side" => M { message_id: "ab-assist-why-meets" },
    "{} stands where the wall would go" => M { message_id: "ab-assist-why-stands-there" },
    "the two must be different rooms on one storey" => M { message_id: "ab-assist-why-two-rooms" },
    "the wall between {} and {} has room for a width of {} m at most" => M { message_id: "ab-assist-why-wall-too-short" },
    "{} and {} have no wall in common" => M { message_id: "ab-assist-why-no-common-wall" },
    "there is no wall between {} and {}" => M { message_id: "ab-assist-why-no-common-wall" },
    "there is no wall between these rooms" => M { message_id: "ab-assist-why-no-wall-between" },
    "the {} side of {} is a facade; `extend_building` moves the facade" => M { message_id: "ab-assist-why-facade" },
    "{} is only {} m deep there, so its wall cannot move {} m into it" => M { message_id: "ab-assist-why-neighbour-too-small" },
    "{} does not meet the wall that would move at a right angle" => M { message_id: "ab-assist-why-no-right-angle" },
    "{} would no longer open into its room and has no other place in its wall" => M { message_id: "ab-assist-why-door-lost" },
    "{} is curved" => M { message_id: "ab-assist-why-curved" },
    "a room separation line is there, not a wall" => M { message_id: "ab-assist-why-separation" },
    "the rooms beside the wall would not be closed any more" => M { message_id: "ab-assist-why-rooms-open" },
    "without the walls {} would not be closed any more; `merge_rooms` joins two rooms" => M { message_id: "ab-assist-why-room-open" },
    "the room is not closed by walls, so its shape is not known" => M { message_id: "ab-assist-why-not-closed" },
    "{} runs toward the {}; it moves across that" => M { message_id: "ab-assist-why-across" },
    "the wall is not beside that room" => M { message_id: "ab-assist-why-not-beside" },
    "there are no such walls" => M { message_id: "ab-assist-why-no-such-walls" },
    "a width or height is between 0.1 and 20 m" => M { message_id: "ab-assist-why-size-limits" },
    "a sill is between 0 and 20 m" => M { message_id: "ab-assist-why-sill-limits" },
    "nothing was changed. {}" => M { message_id: "ab-assist-why-nothing-changed" },
    "nothing was added. {}" => M { message_id: "ab-assist-why-nothing-added" },
    "a door has no sill" => M { message_id: "ab-assist-why-door-sill" },
    "its wall is {} m high; {} m of sill and height do not fit" => M { message_id: "ab-assist-why-wall-too-low" },
    "its wall is {} m high" => M { message_id: "ab-assist-why-wall-height" },
    "there is room for {} m of width between the walls and openings beside it" => M { message_id: "ab-assist-why-room-for-width" },
    "a {} cannot be {}" => M { message_id: "ab-assist-why-operation" },
    "its type comes from a family; give it another type" => M { message_id: "ab-assist-why-family" },
    "it has no outer wall there" => M { message_id: "ab-assist-why-no-outer-wall" },
    "the longest free part of its outer wall is {} m" => M { message_id: "ab-assist-why-free-part" },
    "no room has an outer wall there" => M { message_id: "ab-assist-why-no-room-outer" },
    "a balcony is at least 0.8 m wide and 0.5 m deep" => M { message_id: "ab-assist-why-balcony-limits" },
    "the outer wall of {} is only {} m long there" => M { message_id: "ab-assist-why-outer-wall-short" },
    "{} has no outer wall there" => M { message_id: "ab-assist-why-has-no-outer-wall" },
    "another part of the building is in front of {} there" => M { message_id: "ab-assist-why-building-in-front" },
    "{} is already in front of {} there" => M { message_id: "ab-assist-why-already-in-front" },
    "there is no space for a door to the balcony: {} m are free" => M { message_id: "ab-assist-why-no-balcony-door" },
    "a storey is between 2.2 and 12 m high" => M { message_id: "ab-assist-why-storey-limits" },
    "the lowest storey carries the building and stays; remove one above it" => M { message_id: "ab-assist-why-lowest-storey" },
    "{} starts on this storey and serves others" => M { message_id: "ab-assist-why-starts-here" },
    "{} reaches {} m high" => M { message_id: "ab-assist-why-reaches" },
    "there is nothing on that storey to copy" => M { message_id: "ab-assist-why-empty-storey" },
    "give a distance between 0.05 and {} m" => M { message_id: "ab-assist-why-distance-limits" },
    "the building has no straight facade to the {}" => M { message_id: "ab-assist-why-no-facade" },
    "the facade to the {} has parts at an angle to each other, so it cannot move as one" => M { message_id: "ab-assist-why-facade-angles" },
    "a pitch is between 1 and 75 degrees" => M { message_id: "ab-assist-why-pitch-limits" },
    "an overhang is between 0 and 3 m" => M { message_id: "ab-assist-why-overhang-limits" },
    "a {} roof does not fit the outline of {} that way; a hip roof does, or another side. {}" => M { message_id: "ab-assist-why-roof-shape" },
    "the building has no storey with rooms" => M { message_id: "ab-assist-why-no-rooms" },
    "the outer walls of {} are not closed" => M { message_id: "ab-assist-why-outer-walls-open" },
    "there is no building with walls" => M { message_id: "ab-assist-why-no-building" },
    "say which building: {}" => M { message_id: "ab-assist-why-which-building" },
    "there is no {} there" => M { message_id: "ab-assist-why-none-there" },
    "there is no furniture in these rooms" => M { message_id: "ab-assist-why-no-furniture" },
    "the name of {} does not tell its use; give it one with `change_room`" => M { message_id: "ab-assist-why-no-use" },
    "{} has walls that are not at right angles" => M { message_id: "ab-assist-why-slanted-room" },
    "not done, the model would get new errors: {}" => M { message_id: "ab-assist-why-new-errors" },
    // Single words of those texts.
    "north" => M { message_id: "ab-assist-word-north" },
    "south" => M { message_id: "ab-assist-word-south" },
    "east" => M { message_id: "ab-assist-word-east" },
    "west" => M { message_id: "ab-assist-word-west" },
    "outward" => M { message_id: "ab-assist-word-outward" },
    "inward" => M { message_id: "ab-assist-word-inward" },
    "out" => M { message_id: "ab-assist-word-outward" },
    "in" => M { message_id: "ab-assist-word-inward" },
    "the outside" => M { message_id: "ab-assist-word-outside" },
    "window" => M { message_id: "ab-assist-word-window" },
    "door" => M { message_id: "ab-assist-word-door" },
    "opening" => M { message_id: "ab-assist-word-opening" },
    "flat" => M { message_id: "ab-assist-word-flat" },
    "gable" => M { message_id: "ab-assist-word-gable" },
    "hip" => M { message_id: "ab-assist-word-hip" },
    "shed" => M { message_id: "ab-assist-word-shed" },
};

/// The parts of `text` where `pattern` has `{}`.
pub(super) fn holes<'t>(text: &'t str, pattern: &str) -> Option<Vec<&'t str>> {
    let mut parts = pattern.split("{}");
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut out = Vec::new();
    let parts: Vec<&str> = parts.collect();
    for (k, part) in parts.iter().enumerate() {
        let end = if k + 1 == parts.len() {
            rest.len()
                .checked_sub(part.len())
                .filter(|at| rest.get(*at..) == Some(*part))?
        } else {
            rest.find(part)?
        };
        out.push(rest.get(..end)?);
        rest = &rest[end + part.len()..];
    }
    // Without holes the whole text has to be the pattern.
    (!parts.is_empty() || rest.is_empty()).then_some(out)
}

/// A text of a tool in the language of the person. What has no text of its own stays English.
pub(super) fn told(text: &str, turkish: bool) -> String {
    told_to(text.trim(), turkish, 6)
}

fn told_to(text: &str, turkish: bool, depth: u8) -> String {
    // The messages have their own points.
    let text = text.trim_end_matches('.');
    if depth == 0 || text.is_empty() {
        return text.to_owned();
    }
    if let Ok(value) = text.parse::<f64>() {
        return number(value, turkish);
    }
    let inner = |t: &str| told_to(t, turkish, depth - 1);
    // The first new problem of a list, as the tools give it.
    if let Some((before, json)) = text.split_once("[{")
        && let Ok(list) = serde_json::from_str::<Vec<Value>>(&format!("[{{{json}"))
    {
        let problem = list
            .first()
            .and_then(|p| p["problem"].as_str())
            .unwrap_or_default();
        return inner(&format!("{before}{problem}"));
    }
    // "west: why not; east: why not"
    let side = |t: &str| {
        ["north: ", "south: ", "east: ", "west: "]
            .iter()
            .any(|s| t.starts_with(s))
    };
    if side(text) {
        if let Some((at, _)) = text
            .match_indices("; ")
            .find(|(at, _)| side(&text[at + 2..]))
        {
            return format!("{}; {}", inner(&text[..at]), inner(&text[at + 2..]));
        }
        if let Some((who, why)) = text.split_once(": ") {
            return format!("{}: {}", inner(who), inner(why));
        }
    }
    for said in SAID {
        let Some(found) = holes(text, said.tool) else {
            continue;
        };
        let args: Vec<(&str, String)> = ARGUMENTS
            .iter()
            .copied()
            .zip(found.iter().map(|f| inner(f.trim_start_matches(' '))))
            .collect();
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        return say(
            turkish,
            &Message {
                message_id: said.message_id,
            },
            &args,
        );
    }
    if let Some(text) = of_command(text, turkish) {
        return text;
    }
    // A reason can have a semicolon itself; the next one starts with whom it is about.
    let next = |at: &usize| {
        text[at + 2..]
            .split("; ")
            .next()
            .is_some_and(|t| t.contains(": "))
    };
    let mut marks = text.match_indices("; ").map(|(at, _)| at);
    let listed = marks.clone().find(next);
    // "north: the reason"
    if let (None, Some((who, why))) = (listed, text.split_once(": ")) {
        return format!("{}: {}", inner(who), inner(why));
    }
    if let Some(at) = listed.or_else(|| marks.next()).or_else(|| text.find(". ")) {
        let (first, rest) = (inner(&text[..at]), inner(&text[at + 2..]));
        return format!("{}{}{rest}", first.trim_end_matches('.'), &text[at..at + 2]);
    }
    text.to_owned()
}

/// The message of a command, which the tools give as `Text. [code] detail=…`.
fn of_command(text: &str, turkish: bool) -> Option<String> {
    let (message, _) = text.split_once(" [")?;
    if !turkish {
        return Some(message.to_owned());
    }
    let (id, found) = texts::messages(false).iter().find_map(|(id, english)| {
        let mut names = Vec::new();
        let mut pattern = String::new();
        let mut rest = english.as_str();
        while let Some((before, after)) = rest.split_once("{ $") {
            let (name, after) = after.split_once(" }")?;
            pattern.push_str(before);
            pattern.push_str("{}");
            names.push(name);
            rest = after;
        }
        pattern.push_str(rest);
        // A message that is nothing but an argument fits everything.
        if pattern.trim_matches(['{', '}', ' ', '.']).is_empty() {
            return None;
        }
        let found = holes(message, &pattern)?;
        Some((*id, names.into_iter().zip(found).collect::<Vec<_>>()))
    })?;
    let mut out = texts::messages(true).get(id)?.clone();
    for (name, value) in found {
        out = out.replace(&format!("{{ ${name} }}"), value);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_of_the_tools_are_told_in_turkish() {
        for (tool, said) in [
            (
                "no wall can move that far. west: Hol 101 is only 1.9 m deep there, so its wall \
                 cannot move 2.5 m into it. Moving the east wall by 0.5 m would work, which is 1.95 m².",
                ["batı: Hol 101", "0,5 m", "1,95 m²"],
            ),
            (
                "The object is not the kind of object this command works on. [ab.cmd.kind_mismatch] object=a",
                ["nesne", "", ""],
            ),
        ] {
            let text = told(tool, true);
            assert!(
                said.iter()
                    .all(|s| text.to_lowercase().contains(&s.to_lowercase())),
                "{text}"
            );
            assert!(!text.contains(" the ") && !text.contains('['), "{text}");
        }
        assert_eq!(
            told("Mutfak 3 has no outer wall there", false),
            "Mutfak 3 has no outer wall there"
        );
    }

    #[test]
    fn every_text_has_its_arguments_in_both_languages() {
        for said in SAID {
            let count = said.tool.matches("{}").count();
            for turkish in [false, true] {
                let text = texts::messages(turkish).get(said.message_id);
                let text = text.unwrap_or_else(|| panic!("{} is missing", said.message_id));
                for name in &ARGUMENTS[..count] {
                    // The wall of a merge is not worth a word in every language.
                    assert!(
                        text.contains(&format!("{{ ${name} }}")),
                        "{}: {name}",
                        said.message_id
                    );
                }
            }
        }
    }
}
