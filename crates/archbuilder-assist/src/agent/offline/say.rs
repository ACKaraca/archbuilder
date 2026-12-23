//! What the assistant says without a model: sentences from the message catalogs, and the answers
//! of the tools, which are English, in the language of the person.

use serde_json::Value;

use crate::agent::texts;

/// A message of the catalog.
pub(in crate::agent) struct Message {
    pub(in crate::agent) message_id: &'static str,
}

/// A message with its arguments.
pub(in crate::agent) fn say(turkish: bool, message: &Message, args: &[(&str, &str)]) -> String {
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
pub(in crate::agent) fn number(value: f64, turkish: bool) -> String {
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
    "{} gave {} m²" => M { message_id: "ab-assist-did-gave" },
    "{} leads from {} into the garage" => M { message_id: "ab-assist-also-garage-way" },
    "{} would lose too much" => M { message_id: "ab-assist-why-loses-much" },
    "{}. What works there: {}" => M { message_id: "ab-assist-why-works-there" },
    "point [{}, {}] with rotation \"{} deg\"" => M { message_id: "ab-assist-word-point-turned" },
    "{} keeps its size" => M { message_id: "ab-assist-why-keeps-size" },
    // What stands beside the building.
    "{} of {} was behind it and is gone" => M { message_id: "ab-assist-also-behind-outbuilding" },
    "the wall around the plot opens where the driveway crosses it" => M { message_id: "ab-assist-also-boundary-open" },
    "{} would leave the plot; make it smaller, put it elsewhere or remove it first with `change_outbuilding`" => M { message_id: "ab-assist-why-outbuilding-leaves-plot" },
    "it does not fit there; in the way is {}. What fits: {}" => M { message_id: "ab-assist-why-outbuilding-what-fits" },
    "there is no space for it on the plot, not even for {} x {} m; in the way is {}. Make the plot larger or take another kind" => M { message_id: "ab-assist-why-outbuilding-no-space" },
    "side {}, width {}, length {}; {}" => M { message_id: "ab-assist-word-places" },
    "side {}, width {}, length {}" => M { message_id: "ab-assist-word-place" },
    "{}, distance {}" => M { message_id: "ab-assist-word-apart" },
    "there is no outbuilding {}; there are: {}" => M { message_id: "ab-assist-why-no-such-outbuilding" },
    "there is no outbuilding; `add_outbuilding` makes one" => M { message_id: "ab-assist-why-no-outbuilding" },
    "nothing is left of the outbuilding; add a new one" => M { message_id: "ab-assist-why-outbuilding-empty" },
    "the outbuilding is no longer as it was made; remove it and add a new one" => M { message_id: "ab-assist-why-outbuilding-changed" },
    "the outer walls of the house are not closed" => M { message_id: "ab-assist-why-house-open" },
    "{} has no outer wall there; leave `side` out to take the wall it has" => M { message_id: "ab-assist-why-terrace-side" },
    "no room has an outer wall on that side; take another side" => M { message_id: "ab-assist-why-terrace-no-room" },
    "the height is at most {} m, that of the storey beside it" => M { message_id: "ab-assist-why-outbuilding-height" },
    "its {} is between {} and {} m" => M { message_id: "ab-assist-why-outbuilding-limits" },
    "the garage has no side to the street" => M { message_id: "ab-assist-why-garage-street" },
    "the model has no plot; `complete_project` with `site` makes one, or take a garden_wall" => M { message_id: "ab-assist-why-no-plot" },
    "the plot has no outline" => M { message_id: "ab-assist-why-plot-open" },
    "the plot is not a rectangle; take a garden_wall on each side" => M { message_id: "ab-assist-why-plot-shape" },
    "the house, which is in the way to the street" => M { message_id: "ab-assist-word-house-before-street" },
    "{}, which is in the way to the street" => M { message_id: "ab-assist-word-before-street" },
    "the only window of {}" => M { message_id: "ab-assist-word-only-window" },
    "the edge of the plot" => M { message_id: "ab-assist-word-plot-edge" },
    "the wall around the plot stands already" => M { message_id: "ab-assist-why-plot-wall-stands" },
    "the wall around the plot" => M { message_id: "ab-assist-word-plot-wall" },
    "the way to the street" => M { message_id: "ab-assist-word-way-to-street" },
    "the paving is cut where {} stands" => M { message_id: "ab-assist-also-paving-cut" },
    "the paving" => M { message_id: "ab-assist-word-paving-plain" },
    "the path to the entrance" => M { message_id: "ab-assist-word-entrance-path" },
    "the paving {}" => M { message_id: "ab-assist-word-paving" },
    "a parking space" => M { message_id: "ab-assist-word-parking" },
    "the house" => M { message_id: "ab-assist-word-house" },
    "width" => M { message_id: "ab-assist-word-width" },
    "length" => M { message_id: "ab-assist-word-length" },
    "height" => M { message_id: "ab-assist-word-height" },
    "distance" => M { message_id: "ab-assist-word-distance" },
    // What was done.
    "{} m of the {} wall of {} moved {} m {}" => M { message_id: "ab-assist-did-wall-part" },
    "the {} wall of {} moved {} m {}" => M { message_id: "ab-assist-did-wall-of-room" },
    "the wall between {} and {} moved {} m" => M { message_id: "ab-assist-did-wall-between" },
    "the {} side moved {} m {}" => M { message_id: "ab-assist-did-side" },
    "{} moved in its whole length, because {} m is too little for a step in it" => M { message_id: "ab-assist-also-whole-length" },
    "{} moved {} m {} in all storeys" => M { message_id: "ab-assist-did-stair-shifted" },
    "{} moved {} m {}" => M { message_id: "ab-assist-did-wall-moved" },
    "{} is now at another place between the same rooms" => M { message_id: "ab-assist-also-door-moved" },
    "{} is only {} m wide now" => M { message_id: "ab-assist-also-narrower" },
    "{} moved {} m" => M { message_id: "ab-assist-also-moved" },
    "{} is divided; the new room {} is on the {} side" => M { message_id: "ab-assist-did-divided-plain" },
    "{} is divided; the new room {} is on the {} side{}" => M { message_id: "ab-assist-did-divided" },
    "{} is now part of {}; {} m of wall were taken away" => M { message_id: "ab-assist-did-merged" },
    "{} is now {}: an entrance on the {} side, {} shop windows and a toilet" => M { message_id: "ab-assist-did-shop" },
    "{} is not on the street side, {}" => M { message_id: "ab-assist-also-not-at-street" },
    "{} devices hang on another wall now" => M { message_id: "ab-assist-also-devices" },
    "{} walls are now {}" => M { message_id: "ab-assist-did-wall-type" },
    "{} walls deleted" => M { message_id: "ab-assist-did-walls-deleted" },
    "{} balcony changed" => M { message_id: "ab-assist-did-balcony-changed" },
    "{} balconies changed" => M { message_id: "ab-assist-did-balcony-changed" },
    "{} balcony removed" => M { message_id: "ab-assist-did-balcony-removed" },
    "{} balconies removed" => M { message_id: "ab-assist-did-balcony-removed" },
    "{} is new, behind walls beside {}" => M { message_id: "ab-assist-did-stair-new-walled" },
    "{} is new, in {}" => M { message_id: "ab-assist-did-stair-new-open" },
    "{} stands behind walls beside {} now" => M { message_id: "ab-assist-did-stair-moved-walled" },
    "{} stands in {} now" => M { message_id: "ab-assist-did-stair-moved-open" },
    "{} is gone from all storeys" => M { message_id: "ab-assist-did-stair-gone" },
    "{} pipes or ducts could not follow the facade" => M { message_id: "ab-assist-also-stiff" },
    "{} doors to a balcony became windows" => M { message_id: "ab-assist-also-balcony-doors" },
    "no stair leads to the upper storeys now" => M { message_id: "ab-assist-also-no-stair-left" },
    "{} would leave only {} m to pass in {}; {} m are needed" => M { message_id: "ab-assist-why-closes-way" },
    "{} would be only {} m wide where people pass; {} m are needed" => M { message_id: "ab-assist-why-way-narrow" },
    "a wall or a door of {} is now in the way of {}" => M { message_id: "ab-assist-also-in-the-way" },
    "the {} side is now {} m from the boundary of the plot, and the roof reaches {} m over it; {} m are usual there at least" => M { message_id: "ab-assist-also-roof-over-boundary" },
    "the {} side is now {} m from the boundary of the plot; {} m are usual there at least" => M { message_id: "ab-assist-also-near-boundary" },
    "the house keeps its one kitchen and living room: {} is now {}, and {} is now {}" => M { message_id: "ab-assist-also-one-kitchen" },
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
    "the furniture stays: {}" => M { message_id: "ab-assist-also-furniture-stays" },
    "{} is not of the same dwelling, and the wall to it moves only with `from_neighbor_dwelling`" => M { message_id: "ab-assist-why-other-dwelling" },
    "{} is not of the same dwelling, and the two become one only with `from_neighbor_dwelling`" => M { message_id: "ab-assist-why-other-dwelling" },
    "no room changes" => M { message_id: "ab-assist-why-no-room-changes" },
    "placed {}" => M { message_id: "ab-assist-furniture-placed" },
    "set out again {}" => M { message_id: "ab-assist-furniture-again" },
    "moved {}" => M { message_id: "ab-assist-furniture-moved" },
    "taken away {}" => M { message_id: "ab-assist-furniture-gone" },
    "{} finds no place at the {} wall of {} clear of the doors, the ways and what stands there" => M { message_id: "ab-assist-why-piece-no-place-side" },
    "{} finds no place in {} clear of the doors, the ways and what stands there" => M { message_id: "ab-assist-why-piece-no-place" },
    "{} has no {} to move or take away" => M { message_id: "ab-assist-why-piece-missing" },
    "{} has {} of these: {}; say `all` or name one kind" => M { message_id: "ab-assist-why-pieces-several" },
    "{} has no space for furniture of its use" => M { message_id: "ab-assist-why-no-space-for-furniture" },
    "; the wall stands beside a window or door, not exactly where asked{}" => M { message_id: "ab-assist-also-beside-window" },
    ", with a door to {}" => M { message_id: "ab-assist-also-door-to" },
    ", with a door between them" => M { message_id: "ab-assist-also-door-between" },
    "{} has {} m², {} m² are usual at least" => M { message_id: "ab-assist-also-small" },
    "{} is {} m wide, {} m are usual at least" => M { message_id: "ab-assist-also-narrow" },
    "outer doors of the copied ground floor became windows, because there is no ground in front of them" => M { message_id: "ab-assist-also-doors-to-windows" },
    "the new plans have no dimensions, tags or sheets yet: `complete_project` with `drawings` makes them" => M { message_id: "ab-assist-also-new-plans" },
    "the stair goes on up to {}: it starts on {} in {} and ends in {}" => M { message_id: "ab-assist-also-way-up" },
    "{} trees and shrubs were in the way and are gone" => M { message_id: "ab-assist-also-plants-gone" },
    "{} stands at the place of the parking space, and the car goes into it" => M { message_id: "ab-assist-also-parking-taken" },
    "{} is in the way: {} m are free up to it" => M { message_id: "ab-assist-why-free-up-to" },
    "{} is {} m from the boundary of the plot on the {} side; {} m are usual there at least" => M { message_id: "ab-assist-also-stands-near-boundary" },
    "the {} side would leave the plot: up to its boundary {} m are free there, and {} m with the usual distance of {} m from it" => M { message_id: "ab-assist-why-leaves-plot" },
    "{}; no wall there has space for it clear of the doors and the ways" => M { message_id: "ab-assist-why-no-wall-clear" },
    "{} would stand in front of the door {} in {}" => M { message_id: "ab-assist-why-front-of-door" },
    "the building has no stair and no good place for one was found, so none leads to the new storey" => M { message_id: "ab-assist-also-no-stair" },
    "{} of kind {} could not be copied" => M { message_id: "ab-assist-also-not-copied" },
    // Why something was not done, and what would work.
    "{} cannot get {} m². {}. What fits is {} m², with a room beside it smaller than usual: ask for that, or first move what is in the way" => M { message_id: "ab-assist-why-cannot-get-but-small" },
    "{} cannot get {} m². {}. What fits is {} m²: ask for that, or first move what is in the way" => M { message_id: "ab-assist-why-cannot-get-but" },
    "{} cannot get {} m². {}" => M { message_id: "ab-assist-why-cannot-get" },
    "{} cannot give {} m². {}. What fits is {} m², with a room beside it smaller than usual: ask for that, or first move what is in the way" => M { message_id: "ab-assist-why-cannot-give-but-small" },
    "{} cannot give {} m². {}. What fits is {} m²: ask for that, or first move what is in the way" => M { message_id: "ab-assist-why-cannot-give-but" },
    "{} cannot give {} m². {}" => M { message_id: "ab-assist-why-cannot-give" },
    "a facade; only if the person wants a larger building, `extend_building` with side {} and distance {} would give it" => M { message_id: "ab-assist-why-facade-would" },
    "a facade" => M { message_id: "ab-assist-why-a-facade" },
    "{} is {} m deep there and keeps {} m" => M { message_id: "ab-assist-why-keeps" },
    "{} has only {} m²" => M { message_id: "ab-assist-why-has-only" },
    "there is no place of {} × {} m that is free on all {} storeys. {}. It can go a little with `side` and `distance`: {}" => M { message_id: "ab-assist-why-no-place-but-slides" },
    "there is no place of {} × {} m that is free on all {} storeys. {}. Make a room beside the hall larger with `resize_room`, or remove what is in the way, then call this again" => M { message_id: "ab-assist-why-no-place-for-stair" },
    "there is no place as asked. {}. These work as `room`, without `side`: {}" => M { message_id: "ab-assist-why-no-place-but-rooms" },
    "\"{}\" ({})" => M { message_id: "ab-assist-why-room-and-cost" },
    "{}. A distance of {} m works" => M { message_id: "ab-assist-why-less-works" },
    "{}. Without `distance` it goes to the nearest free place, also into another room" => M { message_id: "ab-assist-why-without-distance" },
    "{} changed places with {}" => M { message_id: "ab-assist-did-stair-swapped" },
    "pipes, ducts and outlets of these rooms stay where they were" => M { message_id: "ab-assist-also-pipes-stay" },
    "{} has no space for it there" => M { message_id: "ab-assist-why-no-space-there" },
    "{} has to stay whole" => M { message_id: "ab-assist-why-stays-whole" },
    "the building or its court is not a rectangle" => M { message_id: "ab-assist-why-court" },
    "the building has only one storey with rooms" => M { message_id: "ab-assist-why-one-storey" },
    "the room is in another building" => M { message_id: "ab-assist-why-other-building" },
    "the walls would cut {} in two" => M { message_id: "ab-assist-why-cuts-room" },
    "{} would lose its door" => M { message_id: "ab-assist-why-loses-door" },
    "the walls around it do not close" => M { message_id: "ab-assist-why-walls-around-open" },
    "the walls there meet at no clear angle" => M { message_id: "ab-assist-why-walls-no-angle" },
    "its door would lead outside" => M { message_id: "ab-assist-why-door-outside" },
    "an upper storey is smaller" => M { message_id: "ab-assist-why-storey-smaller" },
    "no hall or corridor is beside it on every storey" => M { message_id: "ab-assist-why-no-hall-beside" },
    "a stair with two ends does not fit between walls" => M { message_id: "ab-assist-why-stair-two-ends" },
    "a window of {} is there" => M { message_id: "ab-assist-why-window-there" },
    "{} would get too small" => M { message_id: "ab-assist-why-too-small" },
    "the stair would open into {}" => M { message_id: "ab-assist-why-opens-into" },
    "it stands at another angle than the sides of the plan" => M { message_id: "ab-assist-why-stair-angle" },
    "{} has no balcony there" => M { message_id: "ab-assist-why-no-balcony" },
    "the building has no stair" => M { message_id: "ab-assist-why-has-no-stair" },
    "the building has no elevator" => M { message_id: "ab-assist-why-has-no-elevator" },
    "say which stair: {}" => M { message_id: "ab-assist-why-which-stair" },
    "say which elevator: {}" => M { message_id: "ab-assist-why-which-elevator" },
    "the stair cannot be read" => M { message_id: "ab-assist-why-model-gap" },
    "{} is in the way" => M { message_id: "ab-assist-why-in-the-way" },
    "{} is where the wall would be cut" => M { message_id: "ab-assist-why-cut-there" },
    "{} is where the wall would go" => M { message_id: "ab-assist-why-stands-there" },
    "{} needs its place in its wall" => M { message_id: "ab-assist-why-needs-place" },
    "{} opens there" => M { message_id: "ab-assist-why-opens-there" },
    "it would cut a room in two" => M { message_id: "ab-assist-why-cut-in-two" },
    "{} would have no way through" => M { message_id: "ab-assist-why-no-way-through" },
    "not done, the walls of {} would no longer close" => M { message_id: "ab-assist-why-would-not-close" },
    "the walls of {} would not close" => M { message_id: "ab-assist-why-would-not-close" },
    "no wall of the new room has a place for a door" => M { message_id: "ab-assist-why-no-place-for-door" },
    "{} and {} meet at no clear angle" => M { message_id: "ab-assist-why-no-clear-angle" },
    "{} would stand in the wall and has no other place" => M { message_id: "ab-assist-why-door-in-wall" },
    "a wall under it cannot be closed up to the roof" => M { message_id: "ab-assist-why-wall-to-roof" },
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
    "the room of {} would be too small for it; `edit_stairs` can put it elsewhere first" => M { message_id: "ab-assist-why-stairwell" },
    "{} stands where the wall would go" => M { message_id: "ab-assist-why-stands-there" },
    "the two must be different rooms on one storey" => M { message_id: "ab-assist-why-two-rooms" },
    "the wall between {} and {} has room for a width of {} m at most" => M { message_id: "ab-assist-why-wall-too-short" },
    "{} and {} have no wall in common" => M { message_id: "ab-assist-why-no-common-wall" },
    "there is no wall between {} and {}" => M { message_id: "ab-assist-why-no-common-wall" },
    "there is no wall between these rooms" => M { message_id: "ab-assist-why-no-wall-between" },
    "the {} side of {} is a facade; `extend_building` moves the facade" => M { message_id: "ab-assist-why-facade" },
    "{} is only {} m deep there, so its wall cannot move {} m into it" => M { message_id: "ab-assist-why-neighbour-too-small" },
    "{} does not meet the wall that would move at a right angle" => M { message_id: "ab-assist-why-no-right-angle" },
    "{} would no longer open into its room and has no other place: {}" => M { message_id: "ab-assist-why-door-lost-because" },
    "{} would no longer open into its room and has no other place" => M { message_id: "ab-assist-why-door-lost" },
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
    "nothing was added. {}. Make what is there wider with action `change`, or take another side" => M { message_id: "ab-assist-why-nothing-added" },
    "a door has no sill" => M { message_id: "ab-assist-why-door-sill" },
    "its wall is {} m high; {} m of sill and height do not fit" => M { message_id: "ab-assist-why-wall-too-low" },
    "its wall is {} m high" => M { message_id: "ab-assist-why-wall-height" },
    "there is room for {} m of width between the walls and openings beside it" => M { message_id: "ab-assist-why-room-for-width" },
    "a curved wall cannot be moved sideways" => M { message_id: "ab-assist-why-curved-wall" },
    "a {} cannot be {}" => M { message_id: "ab-assist-why-operation" },
    "its type comes from a family; give it another type" => M { message_id: "ab-assist-why-family" },
    "it has no outer wall there" => M { message_id: "ab-assist-why-no-outer-wall" },
    "the longest free part of its outer wall is {} m" => M { message_id: "ab-assist-why-free-part" },
    "no room has an outer wall there" => M { message_id: "ab-assist-why-no-room-outer" },
    "say which dwellings or which storey" => M { message_id: "ab-assist-why-which-dwellings" },
    "there is no dwelling {} there" => M { message_id: "ab-assist-why-no-dwelling" },
    "there are no dwellings there; the department of a room tells its dwelling" => M { message_id: "ab-assist-why-no-dwellings" },
    "only a dwelling on the ground storey can become a shop" => M { message_id: "ab-assist-why-shop-ground" },
    "it has a stair to another storey" => M { message_id: "ab-assist-why-shop-stair" },
    "it has no bathroom or toilet that could stay" => M { message_id: "ab-assist-why-shop-toilet" },
    "it has no room beside its bathroom" => M { message_id: "ab-assist-why-shop-room" },
    "{} between {} and {} carries the floor above" => M { message_id: "ab-assist-why-shop-carries" },
    "none of its outer walls is {} m long" => M { message_id: "ab-assist-why-shop-front" },
    "there is no free place for an entrance in its outer wall" => M { message_id: "ab-assist-why-shop-entrance" },
    "there is no free place for a shop window beside the entrance" => M { message_id: "ab-assist-why-shop-window" },
    "there is no free name for a shop" => M { message_id: "ab-assist-why-shop-name" },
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
    // What a sentence cannot cause by itself: it is told in general.
    "the wall is gone" => M { message_id: "ab-assist-why-model-gap" },
    "a wall is gone" => M { message_id: "ab-assist-why-model-gap" },
    "the wall cannot be read" => M { message_id: "ab-assist-why-model-gap" },
    "there is no straight wall" => M { message_id: "ab-assist-why-no-straight-wall" },
    "a side of the room there is no straight wall" => M { message_id: "ab-assist-why-no-straight-wall" },
    // Single words of those texts.
    "a space without a room ({} m²)" => M { message_id: "ab-assist-word-space" },
    "a room separation line" => M { message_id: "ab-assist-word-separation" },
    "the floor in front of {}" => M { message_id: "ab-assist-word-floor-before" },
    "the floor at the top of {}" => M { message_id: "ab-assist-word-floor-top" },
    "the opening above {}" => M { message_id: "ab-assist-word-opening-above" },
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
    "{} changed" => M { message_id: "ab-assist-did-outbuilding-changed" },
    "{} removed" => M { message_id: "ab-assist-did-outbuilding-removed" },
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
pub(in crate::agent) fn told(text: &str, turkish: bool) -> String {
    told_to(text.trim(), turkish, 12)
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
    // A command that failed inside a tool speaks English and ends with its code.
    if turkish && text.contains("[ab.") {
        let message = Message {
            message_id: "ab-assist-why-part-does-not-follow",
        };
        return say(turkish, &message, &[]);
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
    // "Salon 101: it has no outer wall there"
    if let Some((who, why)) = text.split_once(": it")
        && !who.contains([';', ':'])
        && !who.contains(". ")
    {
        return format!("{}: {}", inner(who), inner(&format!("it{why}")));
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
    fn no_text_is_taken_for_a_shorter_one_before_it() {
        let wrong: Vec<(&str, &str)> = SAID
            .iter()
            .filter_map(|said| {
                let text = said.tool.replace("{}", "Hol");
                let first = SAID.iter().find(|s| holes(&text, s.tool).is_some())?;
                (first.tool != said.tool).then_some((said.tool, first.tool))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn reasons_of_the_tools_are_told_in_turkish() {
        for (tool, said) in [
            (
                "no wall can move that far. west: Hol 101 is only 1.9 m deep there, so its wall \
                 cannot move 2.5 m into it. Moving the east wall by 0.5 m would work, which is 1.95 m².",
                ["batı: Hol 101", "0,5 m", "1,95 m²"],
            ),
            (
                "it does not fit there; in the way is the paving Döşeme 3. What fits: side east, \
                 width 3, length 5.5; side south, width 3.5, length 6, distance 1",
                [
                    "kaplama Döşeme 3",
                    "doğu 3 × 5,5; ",
                    "güney 3,5 × 6, evden 1 uzakta",
                ],
            ),
            (
                "The object is not the kind of object this command works on. [ab.cmd.kind_mismatch] object=a",
                ["modelin bir parçası", "", ""],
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

    /// The texts of `source` that are written for a person or a model to read.
    fn literals(source: &str) -> Vec<String> {
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        let code: String = code
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .flat_map(|l| [l, "\n"])
            .collect();
        let mut out = Vec::new();
        let mut rest = code.as_str();
        while let Some(at) = rest.find('"') {
            let lint = rest[..at].ends_with("reason = ");
            let mut text = String::new();
            let mut chars = rest[at + 1..].char_indices();
            let mut end = rest.len();
            let mut hole = false;
            while let Some((k, c)) = chars.next() {
                match c {
                    '"' => {
                        end = at + 2 + k;
                        break;
                    }
                    '\\' => {
                        if chars.next().is_some_and(|(_, c)| c == '\n') {
                            let blank = chars.as_str();
                            let skip = blank.len() - blank.trim_start().len();
                            for _ in 0..skip {
                                chars.next();
                            }
                        }
                    }
                    '{' => {
                        hole = true;
                        text.push_str("{}");
                    }
                    '}' => hole = false,
                    _ if hole => {}
                    _ => text.push(c),
                }
            }
            rest = rest.get(end..).unwrap_or_default();
            if !lint {
                out.push(text);
            }
        }
        out
    }

    /// Whether the words of a text with holes stand in `pattern` in the same order.
    fn fits(pattern: &str, text: &str) -> bool {
        let mut rest = pattern;
        text.trim_start_matches("{}: ")
            .split("{}")
            .map(|part| part.trim_matches([' ', '.']))
            .filter(|part| part.contains(char::is_alphabetic))
            .all(|part| {
                let found = rest.split_once(part);
                rest = found.map_or("", |(_, after)| after);
                found.is_some()
            })
    }

    /// A text a tool gets later has to be told in the language of the person as well.
    #[test]
    fn every_text_of_the_edit_tools_can_be_told() {
        // Asked for by name or left incomplete: a sentence is never turned into such a call.
        const NOT_FROM_A_SENTENCE: &[&str] = &[
            "say which storey: {}",
            "there is no {} in {}",
            "there is no {} {}; there are {}",
            "{} is not one object but {}: {}; give the storey, the number or the identifier",
            "there are no such rooms",
            "a name fits one storey only",
            // Told as one change of all windows, with the count of this module.
            "{} of {} changed",
            "both storeys must be of one building",
            // The sentence names a known piece, one room and the side.
            "there is no piece {}; there are: {}",
            "{} fits {} rooms; give the number of one",
            "`move` needs a side",
        ];
        // Beginnings of a call that lacks something, and objects a sound model always has.
        const INTERNAL: &[&str] = &[
            "say ",
            "give ",
            "`add` takes",
            "the command gave no",
            "the type ",
            "the storey ",
            "the level ",
            "the roof has no",
            "the room has no name",
            "the room stands on no",
            "the new room was not",
            "the shape of the room",
            "the end of the wall",
            "a storey has",
            "an element stands",
            "an elevator cannot",
            "the wall between the rooms has no clear",
            "the wall was not",
            "the wall stands on no",
            "the side has no wall",
            "the floor",
        ];
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/agent/edit");
        let mut missing = Vec::new();
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            // Room names, and listings for models.
            if ["uses.rs", "plan.rs", "facts.rs"].contains(&name.as_str()) {
                continue;
            }
            for text in literals(&std::fs::read_to_string(&path).unwrap()) {
                let text = text.trim_matches([' ', '.', ';']);
                let words = text
                    .split(' ')
                    .filter(|w| w.starts_with(char::is_alphabetic));
                // The description of a tool is a sentence, a type has a name.
                if words.count() < 2 || text.starts_with(char::is_uppercase) {
                    continue;
                }
                let told = SAID.iter().any(|s| fits(s.tool, text))
                    || NOT_FROM_A_SENTENCE.contains(&text)
                    || INTERNAL.iter().any(|i| text.starts_with(i));
                if !told {
                    missing.push(format!("{name}: {text}"));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "give each a row in SAID and a message in both catalogs:\n{}",
            missing.join("\n")
        );
    }

    /// The names of the tools mean nothing to a person.
    #[test]
    fn no_message_names_a_tool() {
        for turkish in [false, true] {
            for (id, text) in texts::messages(turkish) {
                let ours = SAID.iter().any(|s| s.message_id == *id);
                assert!(!ours || !text.contains(['`', '_']), "{id}: {text}");
            }
        }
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
