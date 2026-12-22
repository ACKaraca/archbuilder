//! Buildings on small plots: they fit, keep the rules, leave the neighbours' walls closed, and
//! what does not fit is refused with briefs that do.

#![allow(clippy::unwrap_used, reason = "test code")]

use archbuilder_assist::plan::{Severity, Use};
use archbuilder_assist::{Brief, Plan, Rules, Target, emit, plan_with, plot, walls};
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
