//! Buildings on small plots: they fit, keep the rules, leave the neighbours' walls closed, and
//! what does not fit is refused with briefs that do.

#![allow(clippy::unwrap_used, reason = "test code")]

use archbuilder_assist::geom::{Rect, Side};
use archbuilder_assist::plan::{Severity, StoreyPlan, Use};
use archbuilder_assist::{Brief, Plan, Rules, Target, emit, furniture, plan_with, plot, walls};
use serde_json::{Value, json};

fn brief(value: Value) -> Brief {
    serde_json::from_value(value).unwrap()
}

/// What is wrong with a plan on its plot.
fn faults(asked: &Brief, plan: &Plan) -> Vec<String> {
    let mut out: Vec<String> = plan
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| format!("{} {:.2}/{:.2} {:?}", f.rule, f.value, f.limit, f.room))
        .collect();
    if plot::exceeds(plan) || !plot::suits(asked, plan) {
        out.push("larger than the plot".into());
    }
    let building = &plan.buildings[0];
    if let Some(plot) = plan.plot {
        let f = building.footprint;
        if f.x0 < plot.x0 || f.x1 > plot.x1 || f.y0 < plot.y0 || f.y1 > plot.y1 {
            out.push("outside the plot".into());
        }
    }
    for storey in &building.storeys {
        for door in storey.doors.iter().filter(|d| d.to.is_none()) {
            if door.side.is_some_and(|s| building.blind.contains(&s)) {
                out.push(format!("a door to the neighbour on {}", storey.name));
            }
        }
        for cell in &storey.cells {
            let clear = walls::clear_rect(storey, cell);
            if cell.use_ == Use::Living && clear.width().min(clear.depth()) < 1500 {
                out.push(format!("a narrow part of {}", cell.name));
            }
        }
    }
    out
}

#[test]
fn small_plots_get_buildings_that_fit() {
    for rules in ["tr", "default"] {
        for (kind, attached, sizes, more) in [
            (
                "apartment",
                "detached",
                &[(14, 24), (16, 25), (18, 24), (20, 26), (22, 28)][..],
                json!({}),
            ),
            (
                "apartment",
                "twin",
                &[(12, 24), (16, 25), (18, 26)][..],
                json!({"storeys": 4}),
            ),
            (
                "apartment",
                "row",
                &[(9, 25), (14, 25), (16, 26)][..],
                json!({"storeys": 4}),
            ),
            (
                "apartment",
                "detached",
                &[(18, 24), (22, 26)][..],
                json!({"storeys": 5, "shop_count": 2}),
            ),
            (
                "apartment",
                "row",
                &[(9, 26), (14, 26)][..],
                json!({"storeys": 4, "shops": true}),
            ),
            (
                "house",
                "row",
                &[(6, 22), (7, 22), (8, 20), (9, 24)][..],
                json!({"bedrooms": 3}),
            ),
            ("house", "twin", &[(9, 22), (11, 24)][..], json!({})),
            (
                "house",
                "detached",
                &[(12, 22), (14, 25)][..],
                json!({"bedrooms": 4}),
            ),
            (
                "office",
                "detached",
                &[(20, 30), (22, 32)][..],
                json!({"storeys": 5}),
            ),
            ("office", "row", &[(20, 26)][..], json!({"storeys": 3})),
        ] {
            for &(width, depth) in sizes {
                for seed in 1..=3 {
                    let mut value = json!({
                        "building_type": kind, "attached": attached, "seed": seed,
                        "site": {"width": width, "depth": depth}, "rules": rules,
                    });
                    let fields = value.as_object_mut().unwrap();
                    fields.extend(more.as_object().unwrap().clone());
                    let asked = brief(value.clone());
                    let rules = Rules::named(rules).unwrap();
                    let plan = plan_with(&asked, &rules).unwrap();
                    assert_eq!(faults(&asked, &plan), [""; 0], "{value}");
                }
            }
        }
    }
}

#[test]
fn what_does_not_fit_is_refused_with_briefs_that_do() {
    let rules = Rules::named("tr").unwrap();
    for (value, least) in [
        (
            json!({"building_type": "apartment", "storeys": 4, "units": 12, "site": {"width": 18, "depth": 24}}),
            2,
        ),
        // Two flats of three bedrooms on a floor above two shops.
        (
            json!({
                "building_type": "apartment", "storeys": 5, "units": 8, "shop_count": 2,
                "unit_mix": [{"bedrooms": 3, "share": 1}], "site": {"width": 18, "depth": 24}
            }),
            1,
        ),
        (
            json!({"building_type": "house", "storeys": 2, "site": {"width": 8, "depth": 20}}),
            2,
        ),
        (
            json!({"building_type": "office", "storeys": 5, "gross_area": 3000, "site": {"width": 20, "depth": 30}}),
            1,
        ),
    ] {
        let asked = brief(value.clone());
        let error = plot::refusal(&asked, &rules).unwrap();
        assert_eq!(error.code(), "ab.assist.plot_exceeded", "{value}");
        let proposals = plot::proposals(&asked, &rules);
        assert!(proposals.len() >= least, "{value}: {proposals:?}");
        for change in proposals {
            let mut next = value.clone();
            next.as_object_mut().unwrap().extend(change);
            let asked = brief(next.clone());
            let plan = plan_with(&asked, &rules).unwrap();
            assert_eq!(faults(&asked, &plan), [""; 0], "{next}");
        }
    }
}

#[test]
fn a_neighbours_side_has_no_windows_and_no_eaves() {
    let rules = Rules::named("tr").unwrap();
    let asked = brief(json!({
        "building_type": "house", "attached": "row", "site": {"width": 8, "depth": 20}
    }));
    let plan = plan_with(&asked, &rules).unwrap();
    let steps = emit::steps(&plan, &Target::NewProject);
    let edges = |s: &&archbuilder_assist::steps::Step| s.command == "archbuilder.roof.set_edge";
    let edge = steps.iter().find(edges).unwrap();
    assert_eq!(edge.params["overhang"], json!(0.0));
    assert_eq!(edge.params["edges"].as_array().unwrap().len(), 2);
    // The plot is drawn with the street at the front distance and the borders at the walls.
    let line = "archbuilder.property_line.create";
    let line = steps.iter().find(|s| s.command == line).unwrap();
    assert_eq!(line.params["points"][0], json!([0.0, -5.0]));
    assert_eq!(line.params["points"][2], json!([8.0, 15.0]));
}

/// The room with a name: its storey, clear area and the sides it has a facade to.
fn room(plan: &Plan, name: &str) -> Option<(usize, f64, Vec<Side>)> {
    let building = &plan.buildings[0];
    building.storeys.iter().enumerate().find_map(|(k, storey)| {
        let cell = storey.cells.iter().find(|c| c.name == name)?;
        let cells = storey.cells.iter().filter(|c| c.room == cell.room);
        let area: i64 = cells.map(|c| walls::clear_rect(storey, c).area()).sum();
        let outer = |s: &&Side| !walls::facade(storey, cell, **s).is_empty();
        let sides = Side::ALL.iter().filter(outer).copied().collect();
        Some((k, area as f64 / 1e6, sides))
    })
}

#[test]
fn houses_have_the_rooms_of_their_list() {
    let wanted = |value: Value, names: &[(&str, usize, f64)]| {
        let asked = brief(value.clone());
        let rules = Rules::named(asked.rules.as_deref().unwrap()).unwrap();
        let plan = plan_with(&asked, &rules).unwrap();
        assert_eq!(faults(&asked, &plan), [""; 0], "{value}");
        for (name, storey, least) in names {
            let (k, area, _) = room(&plan, name).unwrap_or_else(|| panic!("no {name}"));
            assert_eq!(k, *storey, "{name}");
            assert!(area >= *least, "{name}: {area}");
        }
        plan
    };
    wanted(
        json!({
            "building_type": "house", "rules": "tr", "attached": "row", "storeys": 2,
            "site": {"width": 8, "depth": 22},
            "rooms": [
                {"use": "living", "name": "Salon"}, {"use": "kitchen", "name": "Ayrı mutfak"},
                {"use": "bedroom", "count": 3}, {"use": "bath", "count": 2},
                {"use": "office", "name": "Çalışma köşesi", "area": 6},
            ],
        }),
        &[("Salon", 0, 16.0), ("Ayrı mutfak", 0, 5.0)],
    );
    let plan = wanted(
        json!({
            "building_type": "house", "rules": "tr", "storeys": 2,
            "site": {"width": 20, "depth": 30},
            "rooms": [
                {"use": "living", "name": "Salon", "area": 40},
                {"use": "kitchen", "name": "Açık mutfak"},
                {"use": "guest_room", "name": "Misafir odası", "storey": "ground"},
                {"use": "multi_purpose", "name": "Ev sineması", "storey": "ground"},
                {"use": "bath", "name": "Sauna", "area": 6, "storey": "ground"},
                {"use": "bedroom", "count": 3, "storey": "upper"},
                {"use": "bedroom", "name": "Ebeveyn odası", "storey": "upper"},
                {"use": "storage", "name": "Giyinme odası", "of": "Ebeveyn odası"},
                {"use": "bath", "name": "Ebeveyn banyosu", "of": "Ebeveyn odası"},
            ],
        }),
        &[
            ("Salon", 0, 36.0),
            ("Misafir odası", 0, 9.0),
            ("Ev sineması", 0, 12.0),
            ("Sauna", 0, 3.0),
            ("Ebeveyn odası", 1, 12.0),
        ],
    );
    // The rooms of the main bedroom are reached from it.
    let storey = &plan.buildings[0].storeys[1];
    for name in ["Giyinme odası", "Ebeveyn banyosu"] {
        let from_bedroom = |d: &&archbuilder_assist::plan::Door| {
            let to = d.to.map(|t| storey.cells[t].name.as_str());
            [Some(storey.cells[d.from].name.as_str()), to].contains(&Some("Ebeveyn odası"))
                && [Some(storey.cells[d.from].name.as_str()), to].contains(&Some(name))
        };
        assert!(storey.doors.iter().any(|d| from_bedroom(&d)), "{name}");
    }
    let plan = wanted(
        json!({
            "building_type": "house", "rules": "default", "storeys": 1, "street": "north",
            "site": {"width": 15, "depth": 25},
            "rooms": [
                {"use": "bedroom", "count": 2},
                {"use": "living", "name": "Living room", "area": 32, "side": "south"},
                {"use": "office", "name": "Study"},
                {"use": "bath", "name": "Accessible bathroom"},
            ],
        }),
        &[("Living room", 0, 28.0), ("Study", 0, 7.0)],
    );
    let (_, _, sides) = room(&plan, "Living room").unwrap();
    assert!(sides.contains(&Side::South), "{sides:?}");
    // The entrance is at the street.
    let storey = &plan.buildings[0].storeys[0];
    let entrance = storey.doors.iter().find(|d| d.to.is_none()).unwrap();
    assert_eq!(entrance.side, Some(Side::North));
}

/// The names of the rooms that a room has a door to.
fn doors_to(storey: &StoreyPlan, name: &str) -> Vec<String> {
    let cell = |i: usize| storey.cells[i].name.clone();
    let doors = storey.doors.iter().filter_map(|d| {
        let ends = [cell(d.from), cell(d.to?)];
        let at = ends.iter().position(|n| n == name)?;
        Some(ends[1 - at].clone())
    });
    doors.collect()
}

#[test]
fn the_dressing_room_and_the_bathroom_of_the_main_bedroom_open_into_it() {
    for (rooms, site) in [
        // By name, by the word for the main bedroom, and without a word about the bedroom.
        (
            json!([
                {"use": "bedroom", "name": "Yatak odası", "count": 3},
                {"use": "bedroom", "name": "Ebeveyn yatak odası"},
                {"use": "storage", "name": "Giyinme", "of": "Ebeveyn yatak odası"},
                {"use": "bath", "name": "Özel banyo", "of": "Ebeveyn yatak odası"},
            ]),
            json!(null),
        ),
        (
            json!([
                {"use": "bedroom", "name": "Yatak odası"},
                {"use": "storage", "name": "Giyinme", "of": "Master bedroom"},
                {"use": "bath", "name": "Özel banyo", "of": "Master bedroom"},
                {"use": "bedroom", "name": "Ebeveyn yatak odası"},
            ]),
            json!({"width": 24, "depth": 20}),
        ),
        (json!([{"use": "storage", "name": "Giyinme"}]), json!(null)),
        (json!([]), json!({"width": 9.5, "depth": 30})),
    ] {
        let value = json!({
            "building_type": "house", "rules": "tr", "storeys": 2, "gross_area": 200,
            "bedrooms": 4, "rooms": rooms, "site": site,
            "attached": if rooms == json!([]) { "row" } else { "detached" },
        });
        let asked = brief(value.clone());
        let plan = plan_with(&asked, &Rules::named("tr").unwrap()).unwrap();
        let main = "Ebeveyn yatak odası";
        let mut dressing = 0;
        for storey in &plan.buildings[0].storeys {
            for cell in &storey.cells {
                let mut to = doors_to(storey, &cell.name);
                if cell.name.starts_with("Giyinme") {
                    dressing += 1;
                    assert!(to.iter().any(|n| n == main), "{value}: {to:?}");
                    to.retain(|n| n.starts_with("Yatak odası"));
                    assert_eq!(to, [""; 0], "{value}");
                } else if ["Özel banyo", "E. banyosu"].contains(&&*cell.name) {
                    assert!(
                        to[0] == main || to[0].starts_with("Giyinme"),
                        "{value}: {to:?}"
                    );
                }
            }
        }
        assert_eq!(dressing, 1, "{value}");
    }
}

#[test]
fn the_entrance_hall_is_at_the_street_also_on_a_narrow_plot() {
    for kind in ["hotel", "public", "clinic", "school", "dormitory", "office"] {
        for (site, street) in [([25, 60], "south"), ([25, 60], "north"), ([60, 25], "west")] {
            for seed in 1..=2 {
                let value = json!({
                    "building_type": kind, "street": street, "seed": seed,
                    "site": {"width": site[0], "depth": site[1]},
                });
                let plan = archbuilder_assist::plan(&brief(value.clone())).unwrap();
                let ground = &plan.buildings[0].storeys[0];
                let mut halls = ground
                    .doors
                    .iter()
                    .filter(|d| d.to.is_none() && ground.cells[d.from].use_ == Use::Lobby);
                assert!(halls.any(|d| d.side == Some(plan.brief.street)), "{value}");
            }
        }
    }
}

#[test]
fn a_room_without_a_place_is_not_left_out_in_silence() {
    let rules = Rules::named("tr").unwrap();
    let asked = brief(json!({
        "building_type": "house", "rules": "tr", "storeys": 1, "site": {"width": 14, "depth": 20},
        "rooms": [
            {"use": "living", "area": 60}, {"use": "kitchen"}, {"use": "bedroom", "count": 6},
            {"use": "multi_purpose", "name": "Ev sineması", "area": 40},
        ],
    }));
    let plan = plan_with(&asked, &rules).unwrap();
    assert!(plot::exceeds(&plan));
    let mut missing = plan.findings.iter().filter(|f| f.rule == "brief.rooms");
    assert!(missing.any(|f| f.room.as_deref() == Some("Ev sineması")));
}

#[test]
fn deep_plots_get_deep_bungalows() {
    for (width, depth, bedrooms, area) in [(15, 25, 2, 100), (14, 28, 3, 110)] {
        for seed in 1..=3 {
            let asked = brief(json!({
                "building_type": "house", "bedrooms": bedrooms, "storeys": 1, "gross_area": area,
                "site": {"width": width, "depth": depth}, "seed": seed,
            }));
            let rules = Rules::named("default").unwrap();
            let plan = plan_with(&asked, &rules).unwrap();
            assert_eq!(faults(&asked, &plan), [""; 0], "{width} x {depth}");
            let cells = plan.buildings[0].storeys[0].cells.iter();
            let rooms: std::collections::BTreeSet<u32> = cells
                .filter(|c| c.use_ == Use::Bedroom)
                .map(|c| c.room)
                .collect();
            assert_eq!(rooms.len(), bedrooms);
        }
    }
}

#[test]
fn shallow_plots_get_shallow_houses() {
    let rules = Rules::named("tr").unwrap();
    // Next to nothing is left between the side borders: the refusal says so, and what fits.
    let value = json!({
        "building_type": "house", "storeys": 2, "gross_area": 80,
        "site": {"width": 10, "depth": 14},
    });
    let asked = brief(value.clone());
    assert!(plot::exceeds(&plan_with(&asked, &rules).unwrap()));
    let error = plot::refusal(&asked, &rules).unwrap();
    assert_eq!(error.code(), "ab.assist.plot_exceeded");
    assert!(format!("{error:?}").contains("= 120 m²"));
    let change = plot::proposals(&asked, &rules).remove(0);
    assert_eq!(change["attached"], json!("row"));
    let mut next = value;
    next.as_object_mut().unwrap().extend(change);
    let asked = brief(next);
    let plan = plan_with(&asked, &rules).unwrap();
    assert!(plot::suits(&asked, &plan), "{:?}", plan.findings);
}

#[test]
fn a_small_clinic_stands_on_a_small_plot() {
    for rules in ["tr", "default"] {
        for more in [json!({"gross_area": 250}), json!({}), json!({"storeys": 2})] {
            let mut value = json!({
                "building_type": "clinic", "rules": rules, "site": {"width": 18, "depth": 20},
            });
            value
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let asked = brief(value.clone());
            let plan = plan_with(&asked, &Rules::named(rules).unwrap()).unwrap();
            assert_eq!(faults(&asked, &plan), [""; 0], "{value}");
            assert_eq!(plan.buildings[0].storeys.len(), 2, "{value}");
            let of = |use_: Use| {
                let cells = plan.buildings[0].storeys.iter().flat_map(|s| &s.cells);
                cells.filter(|c| c.use_ == use_).count()
            };
            assert!(of(Use::Consulting) >= 3 && of(Use::Waiting) == 1, "{value}");
            assert_eq!(of(Use::Elevator), 2, "{value}");
        }
    }
}

#[test]
fn an_office_has_a_desk_for_everybody() {
    for value in [
        json!({"occupants": 25, "storeys": 2}),
        json!({"occupants": 60, "storeys": 3, "rules": "tr"}),
        json!({"occupants": 8, "storeys": 1}),
        json!({"occupants": 25, "site": {"width": 22, "depth": 26}}),
        json!({
            "occupants": 25, "storeys": 2, "gross_area": 600,
            "rooms": [{"use": "technical", "name": "Server room"}],
        }),
        // The open office is on the list of the brief, with an area that is too small for all.
        json!({
            "occupants": 25, "storeys": 1, "gross_area": 300,
            "rooms": [{"use": "open_office"}, {"use": "meeting"}],
        }),
        json!({
            "occupants": 25, "storeys": 2, "gross_area": 450,
            "rooms": [{"use": "open_office", "area": 60}],
        }),
        json!({
            "occupants": 25, "storeys": 2, "only_these_rooms": true,
            "rooms": [{"use": "open_office"}, {"use": "kitchen"}],
        }),
    ] {
        let mut value = value;
        value["building_type"] = json!("office");
        let asked = brief(value.clone());
        let rules = Rules::named(asked.rules.as_deref().unwrap_or("default")).unwrap();
        let plan = plan_with(&asked, &rules).unwrap();
        let people = plan.brief.occupants;
        assert!(
            plan.metrics.desks >= people,
            "{value}: {}",
            plan.metrics.desks
        );
        let mut meeting = 0.0;
        for storey in &plan.buildings[0].storeys {
            for cell in &storey.cells {
                let area = walls::clear_rect(storey, cell).area() as f64 / 1e6;
                if cell.use_ == Use::Meeting {
                    meeting += area;
                }
                if cell.name == "Server room" {
                    assert!((8.0..=15.0).contains(&area), "{value}: {area}");
                }
            }
        }
        // One room at least, and no more than 1.5 m² for each of many.
        let most = (1.5 * f64::from(people)).max(25.0);
        assert!(meeting <= most, "{value}: {meeting}");
    }
}

/// The families of the pieces in the rooms whose name begins with `name`, room by room.
fn furnished(storey: &StoreyPlan, name: &str) -> Vec<Vec<&'static str>> {
    let all = furniture::pieces(storey);
    let rooms = storey.cells.iter().filter(|c| c.name.starts_with(name));
    let inside = |r: Rect| all.iter().filter(move |p| r.contains(p.rect.center()));
    rooms
        .map(|c| inside(c.rect).map(|p| p.family).collect())
        .collect()
}

#[test]
fn small_public_buildings_are_in_proportion() {
    let rules = Rules::named("tr").unwrap();
    let of = |value| plan_with(&brief(value), &rules).unwrap();

    let clinic = of(json!({
        "building_type": "clinic", "storeys": 2, "site": {"width": 18, "depth": 20},
    }));
    let storeys = &clinic.buildings[0].storeys;
    let hall = furnished(&storeys[0], "Giriş");
    assert!(
        hall.iter().any(|h| h.contains(&"reception_desk")),
        "{hall:?}"
    );
    assert!(furnished(&storeys[1], "Muayene").len() >= 3);

    // Thirteen people on a storey.
    let office = of(json!({"building_type": "office", "storeys": 2, "occupants": 25}));
    for storey in &office.buildings[0].storeys {
        for toilet in furnished(storey, "WC") {
            assert_eq!(toilet.iter().filter(|f| **f == "wc").count(), 1);
        }
    }
}

#[test]
fn an_armchair_stands_clear_of_the_table() {
    let house = brief(json!({
        "building_type": "house", "storeys": 1, "site": {"width": 15, "depth": 25},
    }));
    let plan = plan_with(&house, &Rules::named("tr").unwrap()).unwrap();
    let pieces = furniture::pieces(&plan.buildings[0].storeys[0]);
    let of = |family| pieces.iter().filter(move |p| p.family == family);
    for table in of("dining_table") {
        let around = table.rect.inset(-900).unwrap();
        assert!(of("armchair").all(|a| !a.rect.overlaps(&around)));
    }
}

#[test]
fn the_storeys_asked_for_are_kept_or_the_brief_is_refused() {
    let asked = brief(json!({
        "building_type": "office", "occupants": 25, "storeys": 2,
        "site": {"width": 22, "depth": 26},
    }));
    let rules = Rules::named("tr").unwrap();
    match plot::within(&asked, &rules) {
        Ok(plan) => assert_eq!(plan.buildings[0].storeys.len(), 2),
        Err(error) => assert_eq!(error.code(), "ab.assist.plot_exceeded"),
    }
}

#[test]
fn a_wheelchair_turns_in_an_accessible_toilet_and_bathroom() {
    for value in [
        json!({"building_type": "clinic", "rooms": [{"use": "bath", "name": "Engelli banyosu"}]}),
        json!({
            "building_type": "public", "storeys": 1, "gross_area": 350,
            "rooms": [
                {"use": "library", "area": 120},
                {"use": "wc", "name": "Engelli WC", "area": 14},
            ],
        }),
        json!({
            "building_type": "house",
            "rooms": [{"use": "bath", "name": "Erişilebilir banyo"}],
        }),
    ] {
        let plan = plan_with(&brief(value.clone()), &Rules::named("tr").unwrap()).unwrap();
        let mut found = 0;
        for storey in &plan.buildings[0].storeys {
            let all = furniture::pieces(storey);
            for cell in &storey.cells {
                if !furniture::is_accessible(&cell.name) {
                    continue;
                }
                found += 1;
                let room = walls::clear_rect(storey, cell);
                let here: Vec<Rect> = all
                    .iter()
                    .map(|p| p.rect)
                    .filter(|r| room.contains(r.center()))
                    .collect();
                let of = |family: &str| {
                    all.iter()
                        .filter(|p| p.family == family && room.contains(p.rect.center()))
                        .count()
                };
                let shower = usize::from(cell.use_ == Use::Bath);
                let has = [of("wc"), of("washbasin"), of("shower"), of("bathtub")];
                assert_eq!(has, [1, 1, shower, 0], "{value}: {}", cell.name);
                // A square is a little more than the circle needs, so the corners may be taken.
                let turns = (room.x0..=room.x1 - 1500).step_by(50).any(|x| {
                    (room.y0..=room.y1 - 1500).step_by(50).any(|y| {
                        let (x, y) = (x + 750, y + 750);
                        here.iter().all(|r| {
                            let dx = (r.x0 - x).max(x - r.x1).max(0);
                            let dy = (r.y0 - y).max(y - r.y1).max(0);
                            dx * dx + dy * dy >= 750 * 750
                        })
                    })
                });
                assert!(turns, "{value}: {} {here:?}", cell.name);
            }
        }
        assert!(found > 0, "{value}");
    }
}

#[test]
fn a_lounge_has_sofas_and_a_library_has_shelves() {
    let asked = brief(json!({
        "building_type": "public", "storeys": 1, "gross_area": 400, "language": "en",
        "rooms": [
            {"use": "library", "area": 100},
            {"use": "waiting", "name": "Lounge", "area": 40},
            {"use": "waiting", "name": "Staff lounge", "area": 40},
        ],
    }));
    let plan = plan_with(&asked, &Rules::named("default").unwrap()).unwrap();
    let storey = &plan.buildings[0].storeys[0];
    let count = |name: &str, families: &[&str]| {
        let rooms = furnished(storey, name);
        rooms[0].iter().filter(|f| families.contains(f)).count()
    };
    assert!(count("Library", &["bookshelf"]) >= 20);
    assert!(count("Library", &["dining_table"]) >= 3);
    assert!(count("Lounge", &["sofa_two", "sofa_three"]) >= 2);
    assert!(count("Lounge", &["chair"]) <= 4);
    assert!(count("Staff lounge", &["dining_table", "round_table"]) >= 1);
}

#[test]
fn a_house_between_neighbours_reaches_both_borders_without_a_given_plot() {
    let rules = Rules::named("default").unwrap();
    for (attached, street, free) in [
        ("row", "south", 0),
        ("row", "east", 0),
        ("twin", "south", 3000),
    ] {
        let brief =
            brief(json!({ "building_type": "house", "attached": attached, "street": street }));
        let plan = plan_with(&brief, &rules).unwrap();
        let (plot, house) = (plan.plot.unwrap(), plan.buildings[0].footprint);
        let across = if street == "east" {
            plot.depth() - house.depth()
        } else {
            plot.width() - house.width()
        };
        assert_eq!(across, free, "{attached} {street}");
    }
}
