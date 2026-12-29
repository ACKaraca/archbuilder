//! The site and the drawings of a building that stands: made once, nothing over a building.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::BTreeSet;
use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_assist::complete::{Finish, Part, Scene, complete, drawings};
use archbuilder_assist::run::{RunOptions, run};
use archbuilder_assist::{Brief, BuildingType, Rules, Target, emit, plan};
use archbuilder_model::annotation::{self, Kind};
use archbuilder_model::element_type::{self, TypeKind};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::sheet::{self, ItemKind, Viewport};
use archbuilder_model::wall::Wall;
use archbuilder_model::{drawing, sheet_layout, spatial, topo, types, view};
use serde_json::{Value, json};

const PARTS: [Part; 2] = [Part::Site, Part::Drawings];

struct Env {
    document: Document,
    session: Session,
    registry: Registry,
}

impl Env {
    fn new() -> Self {
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        archbuilder_commands::install(&document);
        Self {
            document,
            session: Session::new(Surface::Automation, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        }
    }

    fn command(&self, command: &str, params: Value) -> Value {
        let invocation = Invocation {
            seed: 7,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry)
            .invoke(&self.document, &self.session, invocation)
            .unwrap()
            .value
    }

    /// Adds the parts and fails on a step that was skipped.
    fn finish(&self, site: Option<[f64; 2]>) {
        let rules = Rules::named("default").unwrap();
        let snapshot = self.document.snapshot();
        let buildings: Vec<ObjectId> = spatial::buildings(&snapshot).iter().map(|b| b.id).collect();
        let mut options = RunOptions::new(3, "complete");
        options.finish = Some(Finish {
            parts: &PARTS,
            rules: &rules,
            turkish: false,
            site,
            street: None,
            buildings: Some(&buildings),
        });
        let report = run(&self.registry, &self.document, &self.session, &[], &options).unwrap();
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    }

    /// The steps each part would still add.
    fn lacking(&self) -> Vec<String> {
        let rules = Rules::named("default").unwrap();
        let snapshot = self.document.snapshot();
        PARTS
            .iter()
            .flat_map(|part| {
                let scene = Scene {
                    snapshot: &snapshot,
                    buildings: &[],
                    rules: &rules,
                    turkish: false,
                    site: None,
                    street: None,
                };
                complete(*part, &scene).unwrap().steps
            })
            .map(|s| format!("{} {}", s.command, s.params))
            .collect()
    }

    fn generate(building_type: BuildingType, change: impl FnOnce(&mut Brief)) -> Self {
        let env = Self::new();
        let mut brief = Brief {
            building_type,
            ..Brief::default()
        };
        change(&mut brief);
        let steps = emit::steps(&plan(&brief).unwrap(), &Target::NewProject);
        let options = RunOptions::new(1, "generate");
        run(&env.registry, &env.document, &env.session, &steps, &options).unwrap();
        env
    }

    fn count(&self, key: &str) -> usize {
        spatial::objects(&self.document.snapshot(), key).len()
    }

    /// What every completed project keeps.
    fn check(&self) {
        let snapshot = self.document.snapshot();
        let buildings: Vec<[f64; 4]> = spatial::buildings(&snapshot)
            .iter()
            .map(|b| {
                let corners = spatial::storeys(&snapshot, b.id)
                    .iter()
                    .flat_map(|s| spatial::walls(&snapshot, s.storey.id))
                    .filter_map(|w| Wall::of(&snapshot, &w))
                    .flat_map(|w| w.plain_footprint())
                    .collect::<Vec<_>>();
                box_of(&corners)
            })
            .collect();
        let plot: Vec<[f64; 2]> = spatial::objects(&snapshot, types::PROPERTY_LINE)
            .iter()
            .flat_map(|o| topo::line_points(&o.values).unwrap())
            .collect();
        let plot = box_of(&plot);
        // Outdoor bays and trees: on the plot and over no building.
        for object in spatial::objects(&snapshot, types::COMPONENT) {
            let c = Component::of(&object).unwrap();
            let [x, y] = c.origin;
            if buildings
                .iter()
                .any(|b| x > b[0] && x < b[2] && y > b[1] && y < b[3])
            {
                continue;
            }
            assert!(
                x >= plot[0] - 0.01 && x <= plot[2] + 0.01,
                "{x} outside {plot:?}"
            );
            assert!(
                y >= plot[1] - 0.01 && y <= plot[3] + 0.01,
                "{y} outside {plot:?}"
            );
        }
        let mut shown = BTreeSet::new();
        for s in sheet::sheets(&snapshot) {
            let on = sheet::viewports(&snapshot, s.id);
            for placed in &on {
                let viewport: &Viewport = &placed.viewport;
                assert!(shown.insert(viewport.view), "a view on two sheets");
            }
            assert!(
                !on.is_empty() || !sheet::items(&snapshot, s.id).is_empty(),
                "an empty sheet"
            );
        }
        // Lists stand beside each other, inside the frame.
        for s in sheet::sheets(&snapshot) {
            let paper = sheet::Sheet::from_values(&s.values).unwrap();
            let frame = sheet_layout::frame(paper.width, paper.height);
            let lists: Vec<[f64; 4]> = sheet::items(&snapshot, s.id)
                .iter()
                .filter(|(_, i)| i.kind == ItemKind::Schedule)
                .map(|(_, i)| sheet_layout::extent(&snapshot, i))
                .collect();
            for (i, a) in lists.iter().enumerate() {
                assert!(a[0] >= frame[0] && a[1] >= frame[1], "{a:?} {frame:?}");
                assert!(a[2] <= frame[2] && a[3] <= frame[3], "{a:?} {frame:?}");
                for b in &lists[..i] {
                    assert!(a[0] >= b[2] || b[0] >= a[2], "{a:?} over {b:?}");
                }
            }
        }
        let mut names = BTreeSet::new();
        for v in view::all(&snapshot) {
            let name = types::text(&v.values, 0).unwrap().to_owned();
            assert!(names.insert((v.header.owner, name)), "a view twice");
        }
        assert!(self.lacking().is_empty(), "{:#?}", self.lacking());
    }

    fn view_named(&self, name: &str) -> Arc<arc_doc::Object> {
        view::all(&self.document.snapshot())
            .into_iter()
            .find(|v| types::text(&v.values, 0) == Some(name))
            .unwrap()
    }

    fn has_view(&self, start: &str) -> bool {
        view::all(&self.document.snapshot())
            .iter()
            .any(|v| types::text(&v.values, 0).is_some_and(|n| n.starts_with(start)))
    }

    fn width_of(&self, view: &Arc<arc_doc::Object>) -> f64 {
        let drawing = drawing::view_drawing(&self.document.snapshot(), view, &Cancel::new());
        let (low, high) = drawing.unwrap().bounds().unwrap();
        high[0] - low[0]
    }
}

fn box_of(points: &[[f64; 2]]) -> [f64; 4] {
    let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for [x, y] in points {
        out = [
            out[0].min(*x),
            out[1].min(*y),
            out[2].max(*x),
            out[3].max(*y),
        ];
    }
    out
}

#[test]
fn a_drawn_two_room_building_gets_a_site_and_drawings_once() {
    let env = Env::new();
    env.command("archbuilder.project.new", json!({}));
    let wall = |start: [f64; 2], end: [f64; 2]| {
        let made = env.command(
            "archbuilder.wall.create",
            json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0}),
        );
        made["wall"].as_str().unwrap().to_owned()
    };
    let south = wall([0.0, 0.0], [9.0, 0.0]);
    wall([9.0, 0.0], [9.0, 6.0]);
    wall([9.0, 6.0], [0.0, 6.0]);
    wall([0.0, 6.0], [0.0, 0.0]);
    wall([5.0, 0.0], [5.0, 6.0]);
    env.command(
        "archbuilder.door.place",
        json!({"wall": south, "distance": 2.0}),
    );
    for (x, name) in [(2.0, "Living room"), (7.0, "Bedroom")] {
        env.command(
            "archbuilder.room.place",
            json!({"points": [[x, 3.0]], "name": name}),
        );
    }
    env.finish(None);
    env.check();
    assert_eq!(env.count(types::PROPERTY_LINE), 1);
    assert_eq!(env.count(types::TERRAIN), 1);
    assert_eq!(env.count(types::PAD), 1);
    // Two widths and one depth: the two rooms have the same pair of walls along the depth.
    let inner = view::all(&env.document.snapshot())
        .iter()
        .flat_map(|v| annotation::of_view(&env.document.snapshot(), v.id))
        .filter(|a| {
            a.annotation.kind == Kind::Dimension
                && a.annotation
                    .anchors
                    .iter()
                    .all(|p| format!("{:?}", p.role).starts_with("Face"))
        })
        .count();
    assert_eq!(inner, 3);
}

#[test]
fn no_room_name_tag_or_inner_figure_of_a_plan_runs_over_anything() {
    for kind in [
        BuildingType::House,
        BuildingType::Apartment,
        BuildingType::Hotel,
        BuildingType::School,
    ] {
        let env = Env::generate(kind, |b| b.storeys = Some(3));
        env.finish(None);
        let snapshot = env.document.snapshot();
        let (mut figures, mut found) = (0, Vec::new());
        for v in view::all(&snapshot) {
            figures += annotation::of_view(&snapshot, v.id)
                .iter()
                .filter(|e| e.annotation.kind == Kind::Dimension)
                .count();
            found.extend(drawings::clashes(&snapshot, v.id));
        }
        assert!(figures > 20, "{kind:?}");
        assert!(found.is_empty(), "{kind:?} {}: {found:#?}", found.len());
    }
}

#[test]
fn what_stands_of_structure_and_services_gets_its_plans_once() {
    let env = Env::generate(BuildingType::House, |_| {});
    env.finish(None);
    assert!(!env.has_view("Structural plan"), "nothing stands yet");
    let storey = spatial::storeys(
        &env.document.snapshot(),
        spatial::buildings(&env.document.snapshot())[0].id,
    )[0]
    .storey
    .id
    .to_string();
    env.command(
        "archbuilder.column.create",
        json!({"storey": storey, "at": [1.0, 1.0]}),
    );
    env.command(
        "archbuilder.pipe.create",
        json!({"storey": storey, "diameter": 0.1,
               "points": [[1.0, 2.0, 2.5], [4.0, 2.0, 2.5]]}),
    );
    env.finish(None);
    env.check();
    assert!(env.has_view("Structural plan") && env.has_view("Mechanical plan"));
    assert!(!env.has_view("Electrical plan"));
    let numbers: Vec<String> = sheet::sheets(&env.document.snapshot())
        .iter()
        .map(|s| sheet::Sheet::from_values(&s.values).unwrap().number)
        .collect();
    assert!(numbers.contains(&"S-101".to_owned()) && numbers.contains(&"M-101".to_owned()));
}

#[test]
fn a_plan_is_named_after_the_storeys_it_shows() {
    let env = Env::generate(BuildingType::Apartment, |b| {
        b.storeys = Some(5);
        b.units = Some(10);
    });
    let now = env.document.snapshot();
    let storeys = spatial::storeys(&now, spatial::buildings(&now)[0].id);
    for (k, x) in [(1, 1.0), (2, 2.0), (3, 1.0), (4, 1.0)] {
        env.command(
            "archbuilder.column.create",
            json!({"storey": storeys[k].storey.id.to_string(), "at": [x, 1.0]}),
        );
    }
    env.finish(None);
    for name in ["Floor 1, Floor 3 – Floor 4", "Floor 2"] {
        let name = format!("Structural plan - {name}");
        assert!(env.has_view(&name), "{name}");
    }
}

#[test]
fn a_house_keeps_the_given_site_size() {
    for site in [None, Some([22.0, 34.0])] {
        let env = Env::generate(BuildingType::House, |_| {});
        env.finish(site);
        env.check();
        if let Some([width, depth]) = site {
            let snapshot = env.document.snapshot();
            let line = &spatial::objects(&snapshot, types::PROPERTY_LINE)[0];
            let [x0, y0, x1, y1] = box_of(&topo::line_points(&line.values).unwrap());
            assert!((x1 - x0 - width).abs() < 0.01 && (y1 - y0 - depth).abs() < 0.01);
        }
    }
}

#[test]
fn an_office_and_an_apartment_block_get_their_parking() {
    for kind in [BuildingType::Office, BuildingType::Apartment] {
        let env = Env::generate(kind, |b| b.storeys = Some(2));
        env.finish(None);
        env.check();
        assert!(env.count(types::COMPONENT) > 5, "{kind:?}");
    }
}

#[test]
fn a_block_with_shops_gets_everything() {
    let env = Env::generate(BuildingType::Apartment, |b| {
        b.storeys = Some(3);
        b.shops = Some(true);
    });
    env.finish(None);
    env.check();
    // One surface of paving with one pavement for all shops, and the figures beside the plan.
    let snapshot = env.document.snapshot();
    let paving = spatial::objects(&snapshot, types::FLOOR)
        .iter()
        .filter(|f| {
            element_type::type_of(&snapshot, TypeKind::Floor, &f.values)
                .is_some_and(|t| element_type::name(&t) == "Paving")
        })
        .count();
    assert!(paving <= 3, "{paving} pieces of paving");
    let texts = |env: &Env| -> Vec<String> {
        let view = env.view_named("Site plan").id;
        annotation::of_view(&env.document.snapshot(), view)
            .into_iter()
            .filter_map(|a| a.annotation.text)
            .collect()
    };
    let written = texts(&env);
    for word in ["STREET", "PARKING", "Entrance", "Shop"] {
        assert!(written.iter().any(|t| t == word), "{word}: {written:?}");
    }
    let figures = |all: &[String]| {
        let mut own = all.iter().filter(|t| t.starts_with("Plot area"));
        let one = own.next().unwrap().clone();
        assert!(own.next().is_none());
        one
    };
    assert!(figures(&written).contains("Storeys: 3"), "{written:?}");
    // Figures that are out of date are brought up to date when the project is completed again.
    env.command(
        "archbuilder.annotation.replace_text",
        json!({"find": "Storeys: 3", "replace": "Storeys: 2"}),
    );
    env.command(
        "archbuilder.annotation.replace_text",
        json!({"find": "3 storeys", "replace": "2 storeys"}),
    );
    env.finish(None);
    let written = texts(&env);
    assert!(figures(&written).contains("Storeys: 3"));
    assert!(
        written.iter().any(|t| t.ends_with("\n3 storeys")),
        "{written:?}"
    );
}

#[test]
fn every_kind_of_an_estate_is_drawn_and_a_plan_shows_its_own_block() {
    let env = Env::generate(BuildingType::Estate, |b| {
        b.buildings = Some(3);
        b.storeys = Some(2);
    });
    env.finish(None);
    env.check();
    assert!(
        env.count(types::SCHEDULE) >= 6,
        "a list of each kind of block"
    );
    let site = env.view_named("Site plan");
    let ground = env.view_named("Ground floor");
    // The site plan is not marked on the plan it was made from.
    let marks = annotation::drawing(&env.document.snapshot(), ground.id, '.');
    assert!(marks.texts.iter().all(|t| !t.text.ends_with("A-1")));
    // The other blocks, their elevators and the site are not on the plan of one block.
    assert!(env.width_of(&ground) < env.width_of(&site) * 0.75);
}

#[test]
fn a_permit_set_has_a_front_sheet_with_the_figures_and_is_made_once() {
    use archbuilder_assist::agent::design::permit;
    use archbuilder_assist::agent::{ApplyOptions, apply};
    let env = Env::generate(BuildingType::House, |_| {});
    env.command(
        "archbuilder.project.set_targets",
        json!({"coverage": 0.3, "ratio": 0.6, "plot": 500.0, "block": "12", "parcel": "7"}),
    );
    let ask = || {
        let base = env.document.snapshot();
        permit(&env.registry, &base, "tr", 5, &Cancel::new(), None).unwrap()
    };
    let options = ApplyOptions {
        group: "permit",
        only: None,
        review_set: None,
        cancel: Cancel::new(),
    };
    let proposal = ask().unwrap();
    apply(
        &env.registry,
        &env.document,
        &env.session,
        &proposal,
        &options,
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let front = sheet::sheets(&snapshot)
        .into_iter()
        .find(|s| types::text(&s.values, types::sheet::NUMBER) == Some("A-000"))
        .unwrap();
    let paper = sheet::Sheet::from_values(&front.values).unwrap();
    let mut boxes = vec![sheet_layout::title_area(&snapshot, front.id, &paper)];
    let items = sheet::items(&snapshot, front.id);
    assert_eq!(
        items.iter().map(|(_, i)| i.kind).collect::<Vec<_>>(),
        [ItemKind::Figures, ItemKind::Schedule]
    );
    boxes.extend(
        items
            .iter()
            .map(|(_, i)| sheet_layout::item_box(&snapshot, i)),
    );
    for (i, a) in boxes.iter().enumerate() {
        assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[2] <= paper.width && a[3] <= paper.height);
        for b in &boxes[..i] {
            let apart = a[0] >= b[2] || b[0] >= a[2] || a[1] >= b[3] || b[1] >= a[3];
            assert!(apart, "{a:?} {b:?}");
        }
    }
    let drawn = archbuilder_model::figures::table(&snapshot, 0.0, "tr");
    let has = |text: &str| drawn.texts.iter().any(|t| t.2 == text);
    assert!(has("Ada") && has("12") && has("0,30") && has("500,00 m²"));
    // Nothing is made twice, and no sheet moves the front one.
    assert!(ask().is_none(), "{:?}", ask().map(|p| p.items));
}
