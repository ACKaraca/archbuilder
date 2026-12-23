//! Questions about the building, answered from its rooms and elements.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use archbuilder_model::{spatial, types};

use super::climbs::about_climbs;
use super::outside::beside_the_house;
use super::parse::{Clause, Measure, RoomRef};
use super::say::{Message, told};
use super::words::{Act, Ask, Dim, Lex, Thing, Unit, plain};
use super::{LISTED, Level, Place, Step, Stop, Work};
use crate::agent::edit::{ask, uses};
use crate::agent::query::storey_of;
use crate::agent::tools::problems;
use crate::plan::Use;
use crate::rules::Rules;

/// The things a person counts, with the types that are it.
const COUNTED: [(Thing, &str); 8] = [
    (Thing::Door, types::DOOR),
    (Thing::Window, types::WINDOW),
    (Thing::Opening, types::WALL_OPENING),
    (Thing::Wall, types::WALL),
    (Thing::Stair, types::STAIR),
    (Thing::Elevator, types::ELEVATOR),
    (Thing::Column, types::COLUMN),
    (Thing::Furniture, types::COMPONENT),
];

impl Work<'_, '_> {
    pub(super) fn question(&mut self, clause: &Clause) -> Step<()> {
        if self.levels().is_empty() {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-no-building",
                },
                &[],
            );
        }
        if clause.thing(Thing::Problem) {
            self.problems();
            return Ok(());
        }
        let many = clause.ask == Some(Ask::HowMany);
        if about_climbs(clause) {
            return self.about_climbs(clause);
        }
        if clause.has(Lex::Picked) && clause.things.is_empty() && clause.storeys.is_empty() {
            return self.describe();
        }
        if let Some(kind) = beside_the_house(clause, Act::List) {
            return self.about_outside(kind);
        }
        if let Some((thing, key)) = COUNTED
            .into_iter()
            .find(|(t, _)| clause.thing(*t))
            .filter(|_| many || clause.ask != Some(Ask::HowLarge))
        {
            if clause.has(Lex::None) && matches!(thing, Thing::Door | Thing::Window) {
                return self.rooms_without(clause, thing, key);
            }
            return self.count(clause, thing, key);
        }
        if clause.thing(Thing::Dwelling) && clause.rooms.is_empty() && clause.dwellings.is_empty() {
            return self.dwellings(clause);
        }
        if clause.thing(Thing::Roof) || clause.dims.contains(&Dim::Pitch) {
            return self.about_roof();
        }
        // "how many storeys", not "how many rooms on the first floor".
        let only_storeys =
            clause.thing(Thing::Storey) && clause.rooms.is_empty() && !clause.thing(Thing::Room);
        if clause.dims.contains(&Dim::Height)
            || clause.adjectives.contains(&Act::Raise)
            || (only_storeys && clause.storeys.is_empty() && !clause.dims.contains(&Dim::Area))
        {
            let levels = self.storeys(clause)?;
            let levels = if levels.is_empty() {
                self.levels()
            } else {
                levels
            };
            return self.list_storeys(&levels, many);
        }
        self.about_rooms(clause, many)
    }

    /// The rooms a question is about; every one that fits, because nothing is changed.
    fn asked_rooms(&mut self, clause: &Clause) -> Step<Vec<Place>> {
        let mut every = clause.clone();
        if every.rooms.is_empty() {
            every.rooms.push(RoomRef::default());
        }
        for room in &mut every.rooms {
            room.case.plural = true;
        }
        let mut out: Vec<Place> = Vec::new();
        for place in self.rooms(&every)?.into_iter().flatten() {
            if !out.iter().any(|p| p.id == place.id) {
                out.push(place);
            }
        }
        Ok(out)
    }

    fn about_rooms(&mut self, clause: &Clause, many: bool) -> Step<()> {
        let about = clause.thing(Thing::Room)
            || clause.thing(Thing::Building)
            || clause.dims.contains(&Dim::Area)
            || !clause.rooms.is_empty()
            || !clause.storeys.is_empty()
            || !clause.dwellings.is_empty();
        if !about {
            return Err(Stop::Unread);
        }
        let mut rooms = self.asked_rooms(clause)?;
        let limit = clause
            .measures
            .iter()
            .find(|m| m.is(Unit::Square) || m.unit.is_none());
        let less =
            clause.adjectives.contains(&Act::Shrink) || clause.adjectives.contains(&Act::Narrow);
        if clause.has(Lex::Rules) {
            return self.below_rules(rooms);
        }
        if let Some(most) = clause.items.iter().find(|i| i.is(Lex::Most)) {
            let word = plain(&most.text);
            rooms.sort_by(|a, b| a.area.unwrap_or(0.0).total_cmp(&b.area.unwrap_or(0.0)));
            let one = if word.contains("kucuk") || word.contains("small") {
                rooms.first()
            } else {
                rooms.last()
            };
            let one: Vec<Place> = one.cloned().into_iter().collect();
            self.list_rooms(&one, false);
            return Ok(());
        }
        if let Some(limit) = limit {
            let value = Self::as_written(limit);
            let fits = |p: &Place| {
                p.area
                    .is_some_and(|a| if less { a < value } else { a > value })
            };
            rooms.retain(fits);
            let size = self.number(value);
            let count = rooms.len().to_string();
            let args = [("count", count.as_str()), ("area", size.as_str())];
            let message = match (rooms.is_empty(), less) {
                (true, _) => Message {
                    message_id: "ab-assist-say-none-fits",
                },
                (_, true) => Message {
                    message_id: "ab-assist-say-smaller",
                },
                _ => Message {
                    message_id: "ab-assist-say-larger",
                },
            };
            let line = self.say(&message, &args);
            self.lines.push(line);
            if !rooms.is_empty() {
                self.list_rooms(&rooms, false);
            }
            return Ok(());
        }
        // The whole building or a storey is a sum; its rooms are a list when they are asked for.
        let whole = clause.rooms.is_empty()
            && clause.dwellings.is_empty()
            && (clause.ask == Some(Ask::HowLarge) || clause.dims.contains(&Dim::Area))
            && !clause.thing(Thing::Room);
        if whole {
            return self.areas(clause, &rooms);
        }
        if many {
            let count = rooms.len().to_string();
            let line = self.say(
                &Message {
                    message_id: "ab-assist-say-count-rooms",
                },
                &[("count", &count)],
            );
            self.lines.push(line);
            if clause.rooms.is_empty() {
                self.per_storey(&rooms);
                self.cite(
                    &Message {
                        message_id: "ab-assist-cite-rooms",
                    },
                    rooms.iter().map(|p| p.id).collect(),
                );
                return Ok(());
            }
        }
        self.list_rooms(&rooms, rooms.len() > 1 && !many);
        Ok(())
    }

    /// A number without a unit is one of square meters here, never of centimeters.
    fn as_written(measure: &Measure) -> f64 {
        match measure.unit {
            None => measure
                .text
                .replace(',', ".")
                .parse()
                .unwrap_or(measure.value),
            _ => measure.value,
        }
    }

    fn per_storey(&mut self, rooms: &[Place]) {
        let mut lines: Vec<String> = Vec::new();
        for level in self.levels() {
            let here = rooms.iter().filter(|p| p.storey == level.id).count();
            if here > 0 {
                lines.push(format!("- {}: {here}", level.name));
            }
        }
        if lines.len() > 1 {
            self.lines.push(lines.join("\n"));
        }
    }

    fn list_rooms(&mut self, rooms: &[Place], total: bool) {
        let mut lines: Vec<String> = rooms
            .iter()
            .take(LISTED)
            .map(|p| {
                let area = p.area.map_or_else(|| "?".to_owned(), |a| self.number(a));
                format!("- {}: {area} m²", p.whole())
            })
            .collect();
        if rooms.len() > LISTED {
            lines.push(format!("- … (+{})", rooms.len() - LISTED));
        }
        self.lines.push(lines.join("\n"));
        if total {
            let sum = self.number(rooms.iter().filter_map(|p| p.area).sum());
            let count = rooms.len().to_string();
            let line = self.say(
                &Message {
                    message_id: "ab-assist-say-total",
                },
                &[("count", &count), ("area", &sum)],
            );
            self.lines.push(line);
        }
        self.memory.rooms = rooms.iter().map(|p| p.id).collect();
        let ids = self.memory.rooms.clone();
        self.cite(
            &Message {
                message_id: "ab-assist-cite-rooms",
            },
            ids,
        );
    }

    fn areas(&mut self, clause: &Clause, rooms: &[Place]) -> Step<()> {
        let named = self.storeys(clause)?;
        let levels = if named.is_empty() {
            self.levels()
        } else {
            named
        };
        let mut lines = Vec::new();
        for level in &levels {
            let here: f64 = rooms
                .iter()
                .filter(|p| p.storey == level.id)
                .filter_map(|p| p.area)
                .sum();
            lines.push(format!("- {}: {} m²", level.name, self.number(here)));
        }
        let sum: f64 = rooms.iter().filter_map(|p| p.area).sum();
        let (count, sum) = (rooms.len().to_string(), self.number(sum));
        let line = self.say(
            &Message {
                message_id: "ab-assist-say-total",
            },
            &[("count", &count), ("area", &sum)],
        );
        self.lines.push(line);
        if lines.len() > 1 {
            self.lines.push(lines.join("\n"));
        }
        let ids = rooms.iter().map(|p| p.id).collect();
        self.cite(
            &Message {
                message_id: "ab-assist-cite-rooms",
            },
            ids,
        );
        Ok(())
    }

    /// The rooms with less area than is usual for their use.
    fn below_rules(&mut self, rooms: Vec<Place>) -> Step<()> {
        let rules =
            Rules::named(if self.turkish { "tr" } else { "default" }).map_err(Stop::Error)?;
        let small: Vec<(Place, f64)> = rooms
            .into_iter()
            .filter_map(|p| {
                let key = uses::of_name(&p.name).and_then(uses::rule_key)?;
                let least = rules.num(&format!("room.{key}.min_area"));
                (p.area? + 0.005 < least).then_some((p, least))
            })
            .collect();
        if small.is_empty() {
            let line = self.say(
                &Message {
                    message_id: "ab-assist-say-rules-kept",
                },
                &[],
            );
            self.lines.push(line);
            return Ok(());
        }
        let line = self.say(
            &Message {
                message_id: "ab-assist-say-below-rules",
            },
            &[("count", &small.len().to_string())],
        );
        self.lines.push(line);
        let lines: Vec<String> = small
            .iter()
            .take(LISTED)
            .map(|(p, least)| {
                let area = self.number(p.area.unwrap_or(0.0));
                format!("- {}: {area} m² < {} m²", p.whole(), self.number(*least))
            })
            .collect();
        self.lines.push(lines.join("\n"));
        let ids = small.iter().map(|(p, _)| p.id).collect();
        self.cite(
            &Message {
                message_id: "ab-assist-cite-rooms",
            },
            ids,
        );
        Ok(())
    }

    fn list_storeys(&mut self, levels: &[Level], count: bool) -> Step<()> {
        if count {
            let count = levels.len().to_string();
            let line = self.say(
                &Message {
                    message_id: "ab-assist-say-count-storeys",
                },
                &[("count", &count)],
            );
            self.lines.push(line);
        }
        let lines: Vec<String> = levels
            .iter()
            .map(|l| {
                let height = self.number(l.height);
                self.say(
                    &Message {
                        message_id: "ab-assist-say-storey",
                    },
                    &[("storey", &l.name), ("height", &height)],
                )
            })
            .map(|l| format!("- {l}"))
            .collect();
        self.lines.push(lines.join("\n"));
        Ok(())
    }

    fn about_roof(&mut self) -> Step<()> {
        let snapshot = self.snapshot();
        let storeys: Vec<ObjectId> = spatial::objects(&snapshot, types::STOREY)
            .iter()
            .map(|s| s.id)
            .collect();
        let Some((shape, pitch, _)) = ask::roof(&snapshot, &storeys) else {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-no-roof",
                },
                &[],
            );
        };
        let (shape, pitch) = (told(shape, self.turkish), self.number(pitch));
        let line = self.say(
            &Message {
                message_id: "ab-assist-say-roof",
            },
            &[("shape", &shape), ("pitch", &pitch)],
        );
        self.lines.push(line);
        Ok(())
    }

    fn dwellings(&mut self, clause: &Clause) -> Step<()> {
        let mut found: Vec<(String, usize, f64)> = Vec::new();
        let mut shops = BTreeSet::new();
        for place in self
            .asked_rooms(clause)?
            .iter()
            .filter(|p| !p.dwelling.is_empty())
        {
            let area = place.area.unwrap_or(0.0);
            if uses::of_name(&place.name) == Some(Use::Shop) {
                shops.insert(place.dwelling.clone());
            }
            match found.iter_mut().find(|(name, ..)| *name == place.dwelling) {
                Some((_, rooms, sum)) => {
                    *rooms += 1;
                    *sum += area;
                }
                None => found.push((place.dwelling.clone(), 1, area)),
            }
        }
        found.sort_by_key(|(name, ..)| shops.contains(name));
        let dwellings = Message {
            message_id: "ab-assist-say-count-dwellings",
        };
        let count = (found.len() - shops.len()).to_string();
        let line = self.say(&dwellings, &[("count", &count)]);
        self.lines.push(line);
        if !shops.is_empty() {
            let message = Message {
                message_id: "ab-assist-say-count-shops",
            };
            let line = self.say(&message, &[("count", &shops.len().to_string())]);
            self.lines.push(line);
        }
        let lines: Vec<String> = found
            .iter()
            .take(LISTED)
            .map(|(name, rooms, area)| {
                let (rooms, area) = (rooms.to_string(), self.number(*area));
                self.say(
                    &Message {
                        message_id: "ab-assist-say-dwelling",
                    },
                    &[("dwelling", name), ("count", &rooms), ("area", &area)],
                )
            })
            .map(|l| format!("- {l}"))
            .collect();
        if !lines.is_empty() {
            self.lines.push(lines.join("\n"));
        }
        Ok(())
    }

    /// Which rooms have no window or no door.
    fn rooms_without(&mut self, clause: &Clause, thing: Thing, key: &str) -> Step<()> {
        let mut rooms = self.asked_rooms(clause)?;
        let named = self.storeys(clause)?;
        rooms.retain(|p| named.is_empty() || named.iter().any(|l| l.id == p.storey));
        let snapshot = self.snapshot();
        let lit: BTreeSet<(ObjectId, bool)> = self
            .levels()
            .iter()
            .flat_map(|l| ask::openings(&snapshot, l.id))
            .filter(|o| key.ends_with(o.kind) || thing == Thing::Window && o.facade.is_some())
            .flat_map(|o| o.rooms.into_iter().map(move |r| (r, o.kind == "window")))
            .collect();
        // The glazed door to a balcony or a terrace is a window too; the front door is not.
        let stays = |p: &Place| uses::of_name(&p.name).is_some_and(Use::is_habitable);
        rooms.retain(|p| {
            let has = |window| lit.contains(&(p.id, window));
            !(has(true) || has(false) && (thing == Thing::Door || stays(p)))
        });
        let message = if thing == Thing::Window {
            Message {
                message_id: "ab-assist-say-rooms-without-window",
            }
        } else {
            Message {
                message_id: "ab-assist-say-rooms-without-door",
            }
        };
        let line = self.say(&message, &[("count", &rooms.len().to_string())]);
        self.lines.push(line);
        if !rooms.is_empty() {
            self.list_rooms(&rooms, false);
        }
        Ok(())
    }

    /// How many of a kind there are: in the building, on a storey, in a room or on a side.
    fn count(&mut self, clause: &Clause, thing: Thing, key: &str) -> Step<()> {
        let snapshot = self.snapshot();
        let named = self.storeys(clause)?;
        let levels = if named.is_empty() {
            self.levels()
        } else {
            named.clone()
        };
        let rooms: Vec<ObjectId> = if clause.rooms.is_empty() && clause.dwellings.is_empty() {
            Vec::new()
        } else {
            self.asked_rooms(clause)?.iter().map(|p| p.id).collect()
        };
        let side = clause.sides.first().copied();
        let inside = matches!(thing, Thing::Door | Thing::Window | Thing::Opening);
        if !inside && (!rooms.is_empty() || side.is_some() || !self.without.is_empty()) {
            return Err(Stop::Unread);
        }
        let mut ids: Vec<ObjectId> = Vec::new();
        let mut lines = Vec::new();
        for level in &levels {
            let here: Vec<ObjectId> = if inside {
                ask::openings(&snapshot, level.id)
                    .into_iter()
                    .filter(|o| key.ends_with(o.kind))
                    .filter(|o| rooms.is_empty() || o.rooms.iter().any(|r| rooms.contains(r)))
                    .filter(|o| side.is_none() || o.facade == side)
                    .filter(|o| !o.rooms.iter().any(|r| self.without.contains(r)))
                    .map(|o| o.id)
                    .collect()
            } else {
                spatial::objects(&snapshot, key)
                    .iter()
                    .filter(|o| storey_of(&snapshot, o.id).is_some_and(|s| s.id == level.id))
                    .map(|o| o.id)
                    .collect()
            };
            if !here.is_empty() {
                lines.push(format!("- {}: {}", level.name, here.len()));
            }
            ids.extend(here);
        }
        let message = match thing {
            Thing::Door => Message {
                message_id: "ab-assist-say-count-doors",
            },
            Thing::Window => Message {
                message_id: "ab-assist-say-count-windows",
            },
            Thing::Opening => Message {
                message_id: "ab-assist-say-count-openings",
            },
            Thing::Wall => Message {
                message_id: "ab-assist-say-count-walls",
            },
            Thing::Stair => Message {
                message_id: "ab-assist-say-count-stairs",
            },
            Thing::Elevator => Message {
                message_id: "ab-assist-say-count-elevators",
            },
            Thing::Column => Message {
                message_id: "ab-assist-say-count-columns",
            },
            _ => Message {
                message_id: "ab-assist-say-count-furniture",
            },
        };
        let line = self.say(&message, &[("count", &ids.len().to_string())]);
        self.lines.push(line);
        if lines.len() > 1 {
            self.lines.push(lines.join("\n"));
        }
        self.cite(
            &Message {
                message_id: "ab-assist-cite-elements",
            },
            ids,
        );
        Ok(())
    }

    fn problems(&mut self) {
        let snapshot = self.snapshot();
        let found = problems(&snapshot, &snapshot);
        let list = found["problems"].as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            let line = self.say(
                &Message {
                    message_id: "ab-assist-say-no-problems",
                },
                &[],
            );
            self.lines.push(line);
            return;
        }
        let count: u64 = list.iter().filter_map(|p| p["count"].as_u64()).sum();
        let line = self.say(
            &Message {
                message_id: "ab-assist-say-problems",
            },
            &[("count", &count.to_string())],
        );
        self.lines.push(line);
        let mut ids = Vec::new();
        let lines: Vec<String> = list
            .iter()
            .take(LISTED)
            .map(|p| {
                let text = told(p["first"].as_str().unwrap_or_default(), self.turkish);
                let of = p["objects"].as_array().cloned().unwrap_or_default();
                ids.extend(
                    of.iter()
                        .filter_map(|o| o.as_str()?.parse::<ObjectId>().ok()),
                );
                format!("- {} × {text}", p["count"])
            })
            .collect();
        self.lines.push(lines.join("\n"));
        self.cite(
            &Message {
                message_id: "ab-assist-cite-elements",
            },
            ids,
        );
    }

    /// What is selected, with its place and size.
    fn describe(&mut self) -> Step<()> {
        let objects = self.selection().to_vec();
        if objects.is_empty() {
            return self.refuse(
                &Message {
                    message_id: "ab-assist-say-nothing-selected",
                },
                &[],
            );
        }
        let snapshot = self.snapshot();
        let places = self.places();
        let mut lines = Vec::new();
        for id in objects.iter().take(LISTED) {
            if let Some(place) = places.iter().find(|p| p.id == *id) {
                let area = place
                    .area
                    .map_or_else(|| "?".to_owned(), |a| self.number(a));
                lines.push(format!("- {}: {area} m²", place.whole()));
                continue;
            }
            let Some(object) = spatial::get(&snapshot, *id) else {
                continue;
            };
            let storey = storey_of(&snapshot, *id);
            let at = storey
                .as_ref()
                .filter(|s| s.id != *id)
                .and_then(|s| types::text(&s.values, 0).map(str::to_owned));
            let mut line = format!("- {}", types::text(&object.values, 0).unwrap_or("?"));
            if let Some(at) = at {
                line.push_str(&format!(" ({at})"));
            }
            let size = storey.and_then(|s| {
                ask::openings(&snapshot, s.id)
                    .into_iter()
                    .find(|o| o.id == *id)
            });
            if let Some(size) = size {
                line.push_str(&format!(
                    ": {} × {} m",
                    self.number(size.width),
                    self.number(size.height)
                ));
            }
            lines.push(line);
        }
        let count = objects.len().to_string();
        let line = self.say(
            &Message {
                message_id: "ab-assist-say-selected",
            },
            &[("count", &count)],
        );
        self.lines.push(line);
        self.lines.push(lines.join("\n"));
        self.cite(
            &Message {
                message_id: "ab-assist-cite-elements",
            },
            objects,
        );
        Ok(())
    }
}
