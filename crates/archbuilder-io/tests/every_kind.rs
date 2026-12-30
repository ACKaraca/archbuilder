//! One document with every element kind, exported: the file reads back and passes
//! self-validation, and every kind not written is named in the loss report.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "test code"
)]

use std::sync::Arc;

use arc_base::id::Identifier;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_io::{ExportOptions, export_ifc};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ELEMENTS};
use serde_json::{Value as Json, json};

fn run(document: &Document, registry: &arc_command::Registry, command: &str, params: Json) -> Json {
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let invocation = Invocation {
        seed: 4_242,
        ..Invocation::new(command, params)
    };
    match Invoker::new(registry).invoke(document, &session, invocation) {
        Ok(o) => o.value,
        Err(e) => panic!("{command}: {e:?}"),
    }
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "one fixture for every kind and its checks"
)]
fn a_document_with_every_element_kind_exports_and_validates() {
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
    let registry = archbuilder_commands::registry().unwrap();
    let r = |c: &str, p: Json| run(&document, &registry, c, p);
    r("archbuilder.project.new", json!({}));
    let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let mut walls = Vec::new();
    for k in 0..4 {
        let made = r(
            "archbuilder.wall.create",
            json!({"start": corners[k], "end": corners[(k + 1) % 4]}),
        );
        walls.push(made["wall"].as_str().unwrap().to_owned());
    }
    r(
        "archbuilder.door.place",
        json!({"wall": walls[0], "distance": 2.0}),
    );
    r(
        "archbuilder.window.place",
        json!({"wall": walls[0], "distance": 6.0}),
    );
    r(
        "archbuilder.opening.place",
        json!({"wall": walls[2], "distance": 3.0, "width": 1.0, "height": 2.1}),
    );
    let cw = r(
        "archbuilder.curtain.type",
        json!({"name": "CW", "vertical": {"kind": "fixed_distance", "value": 1.0}}),
    );
    r(
        "archbuilder.wall.create",
        json!({"start": [10.0, 1.0], "end": [10.0, 4.0], "type": cw["type"], "height": 2.5}),
    );
    r(
        "archbuilder.wall.create",
        json!({"start": [20.0, 0.0], "end": [24.0, 0.0], "type": cw["type"]}),
    );
    // An arc wall, a slanted wall and a curved curtain wall.
    r(
        "archbuilder.wall.create",
        json!({"start": [20.0, 5.0], "end": [26.0, 5.0], "bulge": 0.4}),
    );
    let slanted = r(
        "archbuilder.wall.create",
        json!({"start": [20.0, 8.0], "end": [24.0, 8.0]}),
    );
    r(
        "archbuilder.wall.set_lean",
        json!({"walls": [slanted["wall"]], "degrees": 10.0}),
    );
    r(
        "archbuilder.wall.create",
        json!({"start": [20.0, 12.0], "end": [26.0, 12.0], "type": cw["type"], "bulge": 0.3}),
    );
    let floor = r(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]]}),
    );
    let floor_edge = r(
        "archbuilder.floor_edge.create",
        json!({"floor": floor["floor"]}),
    );
    // Railings hosted on a floor edge of the slab and on the edge element.
    r(
        "archbuilder.railing.create",
        json!({"host": floor["floor"], "host_edge": 0}),
    );
    r(
        "archbuilder.railing.create",
        json!({"host": floor_edge["floor_edge"]}),
    );
    let sloped = r(
        "archbuilder.floor.create",
        json!({"points": [[30.0, 0.0], [34.0, 0.0], [34.0, 4.0], [30.0, 4.0]]}),
    );
    r(
        "archbuilder.floor.set_slope",
        json!({"floor": sloped["floor"], "from": [30.0, 2.0], "to": [34.0, 2.0], "slope": 0.1}),
    );
    r(
        "archbuilder.vertical_opening.create",
        json!({"host": floor["floor"],
        "points": [[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]]}),
    );
    r("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}));
    r("archbuilder.ceiling.create", json!({"picks": [[5.0, 3.0]]}));
    r(
        "archbuilder.separation.create",
        json!({"points": [[120.0, 0.0], [124.0, 0.0]]}),
    );
    r("archbuilder.area.create", json!({"points": [[5.0, 3.0]]}));
    r(
        "archbuilder.mass.create",
        json!({"points": [[130.0, 0.0], [134.0, 0.0], [134.0, 4.0]]}),
    );
    r(
        "archbuilder.terrain.create",
        json!({"points": [[-30.0, -30.0], [30.0, -30.0, 1.0], [30.0, 30.0], [-30.0, 30.0]]}),
    );
    r(
        "archbuilder.pad.create",
        json!({"points": [[-25.0, -25.0], [-20.0, -25.0], [-20.0, -20.0]], "elevation": 0.5}),
    );
    r(
        "archbuilder.property_line.create",
        json!({"points": [[-35.0, -35.0], [35.0, -35.0], [35.0, 35.0]]}),
    );
    r(
        "archbuilder.site_region.create",
        json!({"points": [[-15.0, -25.0], [-10.0, -25.0], [-10.0, -20.0]]}),
    );
    let roof = r(
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 0.5}),
    );
    r(
        "archbuilder.dormer.create",
        json!({"roof": roof["roof"], "center": [5.0, 1.2], "depth": 0.8}),
    );
    r(
        "archbuilder.skylight.create",
        json!({"roof": roof["roof"], "center": [7.0, 1.2]}),
    );
    r(
        "archbuilder.roof_edge.create",
        json!({"roof": roof["roof"], "role": "fascia"}),
    );
    r(
        "archbuilder.roof_edge.create",
        json!({"roof": roof["roof"], "role": "gutter"}),
    );
    r(
        "archbuilder.elevator.create",
        json!({"center": [-8.0, 3.0]}),
    );
    let column = r("archbuilder.column.create", json!({"at": [30.0, 3.0]}))["member"].clone();
    r("archbuilder.rebar.cage", json!({"hosts": [column]}));
    let steel = r(
        "archbuilder.column.create",
        json!({"at": [70.0, 3.0], "section": "HEB200"}),
    )["member"]
        .clone();
    r(
        "archbuilder.connection.base_plate",
        json!({"hosts": [steel]}),
    );
    r(
        "archbuilder.connection.stiffener",
        json!({"hosts": [steel], "reach": 1.5}),
    );
    r(
        "archbuilder.pipe.create",
        json!({"points": [[60.0, 40.0], [66.0, 40.0]], "elevation": 2.0, "hanger_spacing": 2.0}),
    );
    r(
        "archbuilder.mass.create",
        json!({"points": [[60.0, 44.0], [66.0, 44.0], [66.0, 50.0], [60.0, 50.0]], "height": 6.0}),
    );
    r("archbuilder.pile_cap.create", json!({"at": [36.0, 3.0]}));
    r(
        "archbuilder.truss.create",
        json!({"start": [40.0, 20.0], "end": [52.0, 20.0]}),
    );
    r(
        "archbuilder.beam_system.create",
        json!({"points": [[60.0, 20.0], [66.0, 20.0], [66.0, 24.0], [60.0, 24.0]]}),
    );
    let framed = r(
        "archbuilder.wall.create",
        json!({"start": [60.0, 40.0], "end": [64.0, 40.0], "height": 3.0}),
    )["wall"]
        .clone();
    r("archbuilder.frame.set", json!({"hosts": [framed]}));
    r(
        "archbuilder.beam.create",
        json!({"start": [30.0, 3.0], "end": [34.0, 3.0]}),
    );
    r(
        "archbuilder.system.create",
        json!({"class": "cold_water", "name": "CW 1"}),
    );
    for (command, y) in [
        ("archbuilder.duct.create", 12.0),
        ("archbuilder.pipe.create", 13.0),
        ("archbuilder.tray.create", 14.0),
        ("archbuilder.conduit.create", 15.0),
    ] {
        let system = (command == "archbuilder.pipe.create").then_some("CW 1");
        r(
            command,
            json!({"points": [[0.0, y], [4.0, y], [4.0, y + 0.5]], "system": system}),
        );
    }
    r(
        "archbuilder.roof_extrusion.create",
        json!({"plane": [[40.0, 0.0], [41.0, 0.0]], "profile": [[0.0, 2.5], [6.0, 3.5]],
               "start": 0.0, "end": 5.0}),
    );
    r(
        "archbuilder.vault.create",
        json!({"span": [[50.0, 0.0], [56.0, 0.0]], "to": [50.0, 8.0]}),
    );
    r(
        "archbuilder.dome.create",
        json!({"center": [65.0, 5.0], "radius": 4.0}),
    );
    let leaning = r(
        "archbuilder.column.create",
        json!({"at": [75.0, 0.0], "section": "HEB200"}),
    );
    r(
        "archbuilder.column.lean",
        json!({"columns": [leaning["member"]], "by": [1.0, 0.5]}),
    );
    let bent = r(
        "archbuilder.beam.create",
        json!({"start": [75.0, 5.0], "end": [83.0, 5.0]}),
    );
    r(
        "archbuilder.beam.bend",
        json!({"beams": [bent["member"]], "rise": 1.5}),
    );
    r(
        "archbuilder.retaining_wall.create",
        json!({"points": [[75.0, 10.0], [83.0, 10.0], [83.0, 14.0]]}),
    );
    r(
        "archbuilder.column.capital",
        json!({"columns": [column], "drop_size": 1.0, "size": 0.7}),
    );
    r(
        "archbuilder.beam.hole",
        json!({"at": [32.0, 3.0], "width": 0.15}),
    );
    r(
        "archbuilder.beam_system.create",
        json!({"points": [[60.0, 30.0], [66.0, 30.0], [66.0, 34.0], [60.0, 34.0]]}),
    );
    let storey = {
        let s = document.snapshot();
        spatial::storeys(&s, spatial::buildings(&s)[0].id)[0]
            .storey
            .id
    };
    r(
        "archbuilder.shaft.create",
        json!({"storey": storey.to_string(),
        "points": [[7.0, 4.0], [8.0, 4.0], [8.0, 5.0], [7.0, 5.0]], "top_offset": 1.0}),
    );
    r(
        "archbuilder.stair.create",
        json!({"start": [50.0, 0.0], "direction": 0.0}),
    );
    r(
        "archbuilder.ramp.create",
        json!({"start": [60.0, 5.0], "to": [66.0, 5.0]}),
    );
    r(
        "archbuilder.railing.create",
        json!({"points": [[70.0, 0.0], [73.0, 0.0], [73.0, 2.0]]}),
    );
    // A ramp of three runs with two quarter turns the same way and landings at both ends, and a
    // ramp by sketch.
    r(
        "archbuilder.ramp.create",
        json!({"start": [80.0, 0.0], "to": [86.0, 0.0], "rise": 1.5, "landing_start": 1.0,
               "landing_end": 2.0, "runs": [
                   {"turn": "90", "length": 6.0, "landing": 2.0},
                   {"turn": "90", "length": 6.0, "landing": 1.5}]}),
    );
    r(
        "archbuilder.ramp.create",
        json!({"start": [100.0, 2.0], "to": [105.0, 2.0], "rise": 0.4, "landing_start": 0.5,
               "landing_end": 1.0,
               "boundary": [[100.0, 1.0], [106.5, 1.0], [106.5, 3.0], [100.0, 3.0]]}),
    );
    r(
        "archbuilder.grid.create",
        json!({"start": [-2.0, 0.0], "end": [-2.0, 10.0]}),
    );
    r(
        "archbuilder.grid.create",
        json!({"start": [-3.0, 8.0], "end": [14.0, 8.0]}),
    );
    r(
        "archbuilder.reference_plane.create",
        json!({"start": [0.0, -2.0], "end": [4.0, -2.0]}),
    );
    r(
        "archbuilder.work_plane.set",
        json!({"points": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]}),
    );
    r(
        "archbuilder.set.create",
        json!({"name": "All walls", "objects": walls}),
    );

    // A generic model that names no IFC entity: it is listed in the loss report, not a proxy.
    {
        use archbuilder_model::family::def::Category;
        use archbuilder_model::family::fixtures::table;
        use archbuilder_model::family::loaded::{Component, FamilyType, Loaded};
        use archbuilder_model::family::package::publish;
        let s = document.snapshot();
        let project = spatial::project(&s).unwrap().id;
        let storey = spatial::objects(&s, types::STOREY)[0].id;
        let mut definition = table();
        definition.header.category = Category::GenericModel;
        let published = publish(
            &definition,
            None,
            archbuilder_model::family::Version {
                major: 1,
                minor: 0,
                patch: 0,
            },
        )
        .unwrap();
        let values = definition.type_named("1400x800").unwrap().values.clone();
        document
            .submit(move |txn| {
                use arc_base::id::Identifier;
                let owned = |owner| arc_doc::Header {
                    owner: Some(owner),
                    ..Default::default()
                };
                let (f, t, c) = (
                    arc_base::ObjectId::from_u128(0xC1),
                    arc_base::ObjectId::from_u128(0xC2),
                    arc_base::ObjectId::from_u128(0xC3),
                );
                txn.create(
                    types::FAMILY,
                    f,
                    owned(project),
                    Loaded::values(&published, &definition),
                )?;
                txn.create(
                    types::FAMILY_TYPE,
                    t,
                    owned(project),
                    FamilyType::record("1400x800", f, &values),
                )?;
                let comp = Component {
                    work_plane: None,
                    id: c,
                    storey: Some(storey),
                    name: String::new(),
                    family_type: t,
                    offset: 0.0,
                    origin: [30.0, 30.0],
                    rotation: 0.0,
                    mirror: false,
                    values: Default::default(),
                };
                txn.create(types::COMPONENT, c, owned(storey), comp.record())
            })
            .wait()
            .unwrap();
    }
    // A group of the first wall with its door and window, placed beside the room: its instance is
    // an element of the document and an IFC group.
    let group = r(
        "archbuilder.group.create",
        json!({"name": "Unit", "ids": [walls[0].clone()]}),
    );
    let storey =
        archbuilder_model::spatial::objects(&document.snapshot(), archbuilder_model::types::STOREY)
            [0]
        .id
        .to_string();
    r(
        "archbuilder.group.place",
        json!({"group": group["group"], "storey": storey, "origin": [40.0, 20.0]}),
    );
    // A hosted family instance: a door family in the west wall, which has no opening yet.
    {
        use arc_base::id::Identifier;
        use archbuilder_model::family::fixtures::hosted_door;
        use archbuilder_model::family::loaded::{FamilyType, Loaded};
        use archbuilder_model::family::package::publish;
        let definition = hosted_door();
        let published = publish(
            &definition,
            None,
            archbuilder_model::family::Version {
                major: 1,
                minor: 0,
                patch: 0,
            },
        )
        .unwrap();
        let s = document.snapshot();
        let project = spatial::project(&s).unwrap().id;
        let (f, t) = (
            arc_base::ObjectId::from_u128(0xD1),
            arc_base::ObjectId::from_u128(0xD2),
        );
        let ty_name = definition.types[0].name.clone();
        let ty_values = definition.types[0].values.clone();
        document
            .submit(move |txn| {
                let owned = |owner| arc_doc::Header {
                    owner: Some(owner),
                    ..Default::default()
                };
                txn.create(
                    types::FAMILY,
                    f,
                    owned(project),
                    Loaded::values(&published, &definition),
                )?;
                txn.create(
                    types::FAMILY_TYPE,
                    t,
                    owned(project),
                    FamilyType::record(&ty_name, f, &ty_values),
                )
            })
            .wait()
            .unwrap();
        r(
            "archbuilder.family_insert.place",
            json!({"host": walls[3], "type": t.to_string(), "distance": 3.0}),
        );
    }
    // An imported element: a box in the storey, as the import writes one.
    let storey = spatial::objects(&document.snapshot(), types::STOREY)[0].id;
    let mut values: Vec<Option<arc_doc::Value>> = document
        .snapshot()
        .registry()
        .get(types::FOREIGN_ELEMENT)
        .map(|d| d.schema.fields.iter().map(|f| f.default.clone()).collect())
        .unwrap_or_default();
    if let Some(slot) = values.get_mut(types::foreign_element::NAME) {
        *slot = Some(arc_doc::Value::String("Column".to_owned()));
    }
    if let Some(slot) = values.get_mut(types::foreign_element::MESH) {
        *slot = archbuilder_model::foreign::box_value([30.0, 0.0, 0.0], [31.0, 1.0, 3.0]);
    }
    document
        .submit(move |txn| {
            txn.create(
                types::FOREIGN_ELEMENT,
                arc_base::ObjectId::from_u128(0xF0),
                arc_doc::Header {
                    owner: Some(storey),
                    ..Default::default()
                },
                values,
            )
        })
        .wait()
        .unwrap();
    // A link: a record under the site, as `archbuilder.link.add` writes one.
    let site = spatial::site(&document.snapshot()).unwrap().id;
    let mut values: Vec<Option<arc_doc::Value>> = vec![None; types::link::Y_UP + 1];
    values[types::link::NAME] = Some(arc_doc::Value::String("Neighbor".to_owned()));
    values[types::link::PATH] = Some(arc_doc::Value::String("neighbor.ifc".to_owned()));
    values[types::link::KIND] = Some(arc_doc::Value::String("ifc".to_owned()));
    values[types::link::HASH] = Some(arc_doc::Value::String("0".to_owned()));
    for at in [types::link::X, types::link::Y, types::link::Z] {
        values[at] = Some(types::length(0.0));
    }
    values[types::link::ROTATION] = Some(archbuilder_model::link::angle(0.0));
    values[types::link::MESH] =
        archbuilder_model::foreign::box_value([40.0, 0.0, 0.0], [41.0, 1.0, 3.0]);
    document
        .submit(move |txn| {
            txn.create(
                types::LINK,
                arc_base::ObjectId::from_u128(0xF1),
                arc_doc::Header {
                    owner: Some(site),
                    ..Default::default()
                },
                values,
            )
        })
        .wait()
        .unwrap();
    // An underlay, as `archbuilder.underlay.add` writes one.
    let text = |v: &str| Some(arc_doc::Value::String(v.to_owned()));
    let mut values: Vec<Option<arc_doc::Value>> = vec![None; types::underlay::PINNED + 1];
    values[types::underlay::NAME] = text("Site plan");
    values[types::underlay::PATH] = text("plan.dxf");
    values[types::underlay::KIND] = text("dxf");
    values[types::underlay::HASH] = text("0");
    for at in [types::underlay::X, types::underlay::Y] {
        values[at] = Some(types::length(0.0));
    }
    values[types::underlay::ROTATION] = Some(archbuilder_model::link::angle(0.0));
    values[types::underlay::SCALE] = Some(arc_doc::Value::F64(1.0));
    values[types::underlay::DRAWING] = Some(archbuilder_model::underlay::drawing_value(
        &archbuilder_model::underlay::Drawing {
            blocks: Vec::new(),
            base: [0.0; 2],
            layers: vec!["0".to_owned()],
            paths: vec![archbuilder_model::underlay::Path {
                layer: 0,
                color: [255; 3],
                weight: 0,
                filled: false,
                points: vec![[60.0, 0.0], [64.0, 0.0], [64.0, 3.0]],
            }],
            texts: Vec::new(),
            picture: None,
        },
    ));
    document
        .submit(move |txn| {
            txn.create(
                types::UNDERLAY,
                arc_base::ObjectId::from_u128(0xF2),
                arc_doc::Header {
                    owner: Some(site),
                    ..Default::default()
                },
                values,
            )
        })
        .wait()
        .unwrap();
    let s = document.snapshot();
    for key in ELEMENTS
        .iter()
        .chain(&[types::WORK_PLANE, types::SELECTION_SET])
    {
        assert!(!spatial::objects(&s, key).is_empty(), "no {key}");
    }
    let out = export_ifc(&s, &ExportOptions::default()).unwrap();
    assert!(out.valid, "{:#?}", out.report.items);
    let text = String::from_utf8_lossy(&out.bytes);
    let count = |entity: &str| text.matches(&format!("={entity}(")).count();
    // One flight per run: one each for the ramp of one run and the ramp by sketch, three for the
    // ramp of three runs; that one's landings are at the foot, at both turns and at the top.
    assert_eq!(count("IFCRAMPFLIGHT"), 5);
    assert!(
        text.contains(".TWO_QUARTER_TURN_RAMP."),
        "no two-quarter-turn ramp"
    );
    assert!(text.contains(".STRAIGHT_RUN_RAMP."), "no straight ramp");
    // Railings: the two sides of the stair, the one by path, two on each ramp and the two on the
    // floor.
    assert_eq!(count("IFCRAILING"), 11);
    if let Ok(path) = std::env::var("AB_EVERY_KIND_IFC") {
        std::fs::write(path, &out.bytes).unwrap();
    }
    // Only what has no IFC building element is named in the report.
    let mut reasons: Vec<&str> = out.report.items.iter().map(|i| i.reason.as_str()).collect();
    reasons.sort_unstable();
    reasons.dedup();
    assert!(
        !reasons.iter().any(|r| r.ends_with("_not_written")
            && !matches!(
                *r,
                "ab.io.ifc.datum_not_written" | "ab.io.ifc.family_not_written"
            )),
        "{reasons:?}"
    );
    for reason in [
        "ab.io.ifc.family_not_written",
        "ab.io.ifc.dormer_as_parts",
        "ab.io.ifc.fascia_as_covering",
    ] {
        assert!(reasons.contains(&reason), "{reason} not reported");
    }
    // A steel connection loses its bolts, a warning; its plate is in the file.
    assert!(
        reasons.contains(&"ab.io.ifc.bolts_not_exported"),
        "{reasons:?}"
    );
    let unread: Vec<_> = out
        .report
        .items
        .iter()
        .filter(|i| {
            i.reason == "ab.io.ifc.object_not_exported"
                && format!("{:?}", i.arguments).contains("Connection ")
        })
        .collect();
    assert!(unread.is_empty(), "{unread:?}");
    // The standard property sets of the kinds the model knows values for.
    for set in [
        "Pset_StairCommon",
        "Pset_StairFlightCommon",
        "Pset_RampCommon",
        "Pset_RampFlightCommon",
        "Pset_RailingCommon",
        "Pset_DoorCommon",
        "Pset_WindowCommon",
        "Pset_SlabCommon",
        "Pset_SpaceCommon",
        "Pset_TransportElementElevator",
    ] {
        assert!(text.contains(&format!("'{set}'")), "{set} not written");
    }
    // Conformance is checked only for a schema the build has tables of; IFC4 has none here, so
    // the export must not claim it.
    assert!(out.conformance.is_none() || out.valid);
    // An elevator is a transport element with its type, a gutter a pipe segment, a selection set and
    // a group instance each a group with the elements it names.
    assert_eq!(count("IFCTRANSPORTELEMENT"), 1);
    assert_eq!(count("IFCTRANSPORTELEMENTTYPE"), 1);
    assert!(text.contains(".ELEVATOR."));
    assert!(text.contains("IFCCOLUMN(") && text.contains("IFCBEAM("));
    assert!(text.contains("IFCRECTANGLEPROFILEDEF("));
    assert_eq!(count("IFCFOOTING"), 1);
    assert_eq!(count("IFCPILE"), 4);
    // The truss, the frame of a wall, the stiffeners on both sides of the column and a joint of
    // two plates.
    assert_eq!(count("IFCELEMENTASSEMBLY"), 4);
    assert!(text.contains(".STUD.") && text.contains(".PLATE."));
    // Masses and the hangers of a pipe say what they are; a family asked to be a proxy.
    assert_eq!(count("IFCBUILDINGELEMENTPROXY"), 3);
    assert!(text.contains("'MASS'") && text.contains("'HANGER'"));
    assert!(count("IFCPLATE") >= 1);
    assert!(count("IFCREINFORCINGBAR") > 8);
    // The gutter and the two pipe runs.
    assert_eq!(count("IFCPIPESEGMENT"), 3);
    assert!(text.contains(".GUTTER."));
    assert_eq!(count("IFCDUCTSEGMENT"), 1);
    assert_eq!(count("IFCCABLECARRIERSEGMENT"), 2);
    assert!(text.contains(".CONDUITSEGMENT."));
    assert_eq!(count("IFCDISTRIBUTIONSYSTEM"), 1);
    assert!(text.contains(".DOMESTICCOLDWATER."));
    assert_eq!(count("IFCGROUP"), 2);
    assert_eq!(count("IFCRELASSIGNSTOGROUP"), 3);
    assert!(text.contains("'Group instance'"));
    // A dormer is written as the opening in its roof, walls and a roof; a fascia as a molding.
    for written in [
        "Dormer 1 (front)",
        "Dormer 1 (cheek)",
        "Dormer 1 (roof)",
        "Fascia 1",
    ] {
        assert!(text.contains(written), "{written} not written");
    }
    // A skylight is a window that fills its opening.
    assert!(text.contains("'Skylight 2'") && text.contains(".SKYLIGHT."));
}
