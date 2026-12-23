//! The figures of the buildings in one place, so that none is made up or read off a plan.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use archbuilder_model::floor;
use serde_json::{Value, json};

use super::layout::{Layout, Side, axis, bounds, local};
use super::roof::footprints;
use super::{entrance, openings, round, uses};
use crate::agent::Answer;
use crate::agent::tools::Toolbox;
use crate::plan::Use;

/// The most rooms that are listed.
const ROOMS: usize = 120;

/// A room without its number, to compare storeys, and as it is listed.
fn room_lines(layout: &Layout, beside: &BTreeSet<ObjectId>) -> Vec<(String, String)> {
    let sites: Vec<_> = layout
        .hosted
        .iter()
        .filter(|h| !beside.contains(&h.id))
        .map(|h| (h.kind, openings::site(layout, h)))
        .collect();
    let mut out: Vec<(String, String)> = layout
        .regions
        .iter()
        .enumerate()
        .filter_map(|(at, region)| {
            let room = region.room.as_ref()?;
            let sides = |kind: &str| -> Option<String> {
                let sides: BTreeSet<&str> = sites
                    .iter()
                    .filter(|(k, s)| *k == kind && s.rooms.contains(&at))
                    .filter_map(|(_, s)| Some(s.facade?.name()))
                    .collect();
                let sides: Vec<&str> = sides.into_iter().collect();
                (!sides.is_empty()).then(|| sides.join(", "))
            };
            let windows =
                sides("window").map_or("no window".to_owned(), |s| format!("windows {s}"));
            let doors =
                sides("door").map_or(String::new(), |s| format!(", door to the outside {s}"));
            let rest = format!("{} m², {windows}{doors}", round(region.area));
            Some((
                format!("{}: {rest}", room.name),
                format!("{}: {rest}", region.label()),
            ))
        })
        .collect();
    out.sort();
    out
}

/// The sums of a building, or of all.
#[derive(Default)]
struct Sums {
    gross: f64,
    net: f64,
    /// Not known when rooms of several dwellings do not say to which they belong.
    dwellings: Option<usize>,
    rooms: usize,
    /// The rooms by the name of their use, or by their own where all of a use have the same.
    kinds: BTreeMap<String, usize>,
    shops: usize,
}

impl Sums {
    fn of(storeys: &[(Layout, f64)], turkish: bool) -> Self {
        let mut out = Self::default();
        // By storey and name: a copied storey can have the names of the one below.
        let mut homes: BTreeSet<(ObjectId, &str)> = BTreeSet::new();
        let mut kinds: BTreeMap<&str, (BTreeSet<&str>, usize)> = BTreeMap::new();
        let (mut kitchens, mut lived, mut slept) = (0, false, false);
        for (layout, gross) in storeys {
            out.gross += gross;
            for region in &layout.regions {
                let Some(room) = &region.room else { continue };
                let use_ = uses::of_name(&room.name);
                out.net += region.area;
                out.rooms += 1;
                out.shops += usize::from(use_ == Some(Use::Shop));
                let own = room
                    .name
                    .trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
                let kind = kinds
                    .entry(use_.map_or(own, |u| uses::name(u, turkish)))
                    .or_default();
                kind.0.insert(own);
                kind.1 += 1;
                // The bedrooms of a dwelling on two storeys are no dwelling of their own.
                let lives = matches!(use_, Some(Use::Living | Use::Kitchen));
                if let Some(home) = &room.home {
                    if lives {
                        homes.insert((layout.storey, home));
                    }
                } else {
                    kitchens += usize::from(use_ == Some(Use::Kitchen));
                    lived |= lives;
                    slept |= use_ == Some(Use::Bedroom);
                }
            }
        }
        for (kind, (own, count)) in kinds {
            let name = own.first().filter(|_| own.len() == 1).unwrap_or(&kind);
            *out.kinds.entry((*name).to_owned()).or_default() += count;
        }
        let alone = homes.is_empty() && lived && slept;
        out.dwellings = (!alone || kitchens < 2).then_some(homes.len() + usize::from(alone));
        out
    }

    fn add(&mut self, other: &Self) {
        self.gross += other.gross;
        self.net += other.net;
        self.rooms += other.rooms;
        self.shops += other.shops;
        self.dwellings = self.dwellings.zip(other.dwellings).map(|(a, b)| a + b);
        for (kind, count) in &other.kinds {
            *self.kinds.entry(kind.clone()).or_default() += count;
        }
    }

    fn told(&self) -> Value {
        json!({
            "gross_area_m2": round(self.gross),
            "net_area_of_rooms_m2": round(self.net),
            "dwellings": self.dwellings,
            "shops": self.shops,
            "rooms": self.rooms,
            "rooms_by_kind": self.kinds,
        })
    }
}

impl Toolbox<'_> {
    /// The answer of an edit of the outline or the storeys, with the figures as they are then.
    pub(super) fn with_facts(&self, answer: Answer) -> Answer {
        answer.map(|mut value| {
            value["facts"] = self.facts();
            value
        })
    }

    /// Outer sizes, storeys, areas, rooms, windows and entrances of every building.
    pub(in crate::agent) fn facts(&self) -> Value {
        let snapshot = self.workspace.snapshot();
        let buildings = archbuilder_model::spatial::buildings(&snapshot);
        let mut left = ROOMS;
        let mut all = Sums {
            dwellings: Some(0),
            ..Sums::default()
        };
        let mut out: Vec<Value> = buildings
            .iter()
            .filter_map(|b| self.building_facts(b.id, &mut left, &mut all))
            .collect();
        if out.len() > 1 {
            out.push(json!({ "all_buildings_together": all.told() }));
        }
        Value::Array(out)
    }

    fn building_facts(
        &self,
        building: ObjectId,
        left: &mut usize,
        all: &mut Sums,
    ) -> Option<Value> {
        let turkish = self.turkish();
        let mut doors: BTreeSet<&str> = BTreeSet::new();
        // The door into a garage is no way in from outside.
        let snapshot = self.workspace.snapshot();
        let beside = crate::outside::parts(&snapshot);
        let mut layouts: Vec<(Layout, f64)> = Vec::new();
        let mut storeys: Vec<Value> = Vec::new();
        let mut before: Option<(Vec<String>, String)> = None;
        let mut size = None;
        for (k, storey) in self.stack(building).iter().filter(|f| f.rooms).enumerate() {
            let mut layout = self.layout(storey.id);
            layout.as_scheduled(&snapshot);
            let outer = footprints(self, storey.id);
            if size.is_none() && storey.elevation > -1.0 {
                size = outer
                    .iter()
                    .max_by(|a, b| floor::signed_area(a).total_cmp(&floor::signed_area(b)))
                    .map(|main| {
                        let u = axis(main);
                        let all: Vec<_> = outer.iter().flatten().map(|p| local(*p, u)).collect();
                        let (low, high) = bounds(&all);
                        let [x, y] = [high[0] - low[0], high[1] - low[1]].map(round);
                        if u[1].abs() < 1e-3 {
                            json!({ "east_west_m": x, "north_south_m": y })
                        } else {
                            json!({ "length_m": x.max(y), "width_m": x.min(y) })
                        }
                    });
                for hosted in layout
                    .hosted
                    .iter()
                    .filter(|h| h.kind == "door" && !beside.contains(&h.id))
                {
                    let site = openings::site(&layout, hosted);
                    let into = site.rooms.iter().any(|at| {
                        let room = layout.regions[*at].room.as_ref();
                        room.is_some_and(|r| entrance(&layout, *at, &r.name))
                    });
                    doors.extend(site.facade.filter(|_| into).map(Side::name));
                }
            }
            let area: f64 = outer
                .into_iter()
                .chain(self.courts(storey.id))
                .map(|l| floor::signed_area(&l))
                .sum();
            let (plain, lines): (Vec<_>, Vec<_>) = room_lines(&layout, &beside).into_iter().unzip();
            let mut line = json!({ "storey": storey.name, "gross_area_m2": round(area) });
            match &before {
                Some((same, name)) if k > 0 && *same == plain => {
                    line["rooms"] = json!(format!("as on {name}"));
                }
                _ => {
                    let shown = lines.len().min(*left);
                    *left -= shown;
                    if shown < lines.len() {
                        line["rooms_not_listed"] = json!(lines.len() - shown);
                    }
                    line["rooms"] = json!(lines.into_iter().take(shown).collect::<Vec<_>>());
                    before = Some((plain, storey.name.clone()));
                }
            }
            storeys.push(line);
            layouts.push((layout, area));
        }
        if storeys.is_empty() {
            return None;
        }
        let sums = Sums::of(&layouts, turkish);
        all.add(&sums);
        Some(json!({
                "building": self.name_of(building),
                "outer_size": size,
                "storeys": storeys.len(),
                "whole_building": sums.told(),
                "entrance_side": doors,
                "by_storey": storeys,
        }))
    }
}
