//! Every element kind is handled wherever the older kinds are: a document with one element of
//! each kind of `types::ELEMENTS`, and for each one its plan points (zoom to selection, the
//! clipboard's base point), its name in the property grid, the plan's picking, the statistics,
//! Delete (one undo step, never the storey) and the clipboard.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "tests"
)]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_base::id::Identifier;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::spatial;
use archbuilder_model::types::{self, ELEMENTS, STOREY};
use serde_json::{Value as Json, json};

struct Rig {
    document: Document,
    registry: arc_command::Registry,
    session: Session,
}

impl Rig {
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
        let rig = Self {
            document,
            registry: archbuilder_commands::registry().unwrap(),
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
        };
        rig.run("archbuilder.project.new", json!({}), &[]);
        rig
    }

    fn run(&self, command: &str, params: Json, selection: &[ObjectId]) -> Json {
        let invocation = Invocation {
            seed: 11,
            selection: selection.to_vec(),
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry)
            .invoke(&self.document, &self.session, invocation)
            .unwrap_or_else(|e| panic!("{command}: {e:?}"))
            .value
    }

    fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }

    fn first(&self, key: &str) -> ObjectId {
        spatial::objects(&self.snapshot(), key)[0].id
    }

    /// One element of every kind.
    fn every_kind(&self) {
        let c = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
        let walls: Vec<String> = (0..4)
            .map(|k| {
                let made = self.run(
                    "archbuilder.wall.create",
                    json!({"start": c[k], "end": c[(k + 1) % 4]}),
                    &[],
                );
                made["wall"].as_str().unwrap().to_owned()
            })
            .collect();
        self.run(
            "archbuilder.door.place",
            json!({"wall": walls[0], "distance": 1.5}),
            &[],
        );
        self.run(
            "archbuilder.window.place",
            json!({"wall": walls[2], "distance": 2.0}),
            &[],
        );
        self.run(
            "archbuilder.opening.place",
            json!({"wall": walls[1], "distance": 2.0, "width": 1.0, "height": 2.1}),
            &[],
        );
        self.run(
            "archbuilder.floor.create",
            json!({"picks": [[3.0, 2.0]]}),
            &[],
        );
        let floor = self.first(types::FLOOR);
        self.run(
            "archbuilder.room.place",
            json!({"points": [[3.0, 2.0]]}),
            &[],
        );
        self.run(
            "archbuilder.terrain.create",
            json!({"points": [[-30.0, -30.0], [30.0, -30.0, 1.0], [30.0, 30.0], [-30.0, 30.0]]}),
            &[],
        );
        self.run(
            "archbuilder.pad.create",
            json!({"points": [[-25.0, -25.0], [-20.0, -25.0], [-20.0, -20.0]], "elevation": 0.5}),
            &[],
        );
        self.run(
            "archbuilder.property_line.create",
            json!({"points": [[-35.0, -35.0], [35.0, -35.0], [35.0, 35.0]]}),
            &[],
        );
        self.run(
            "archbuilder.site_region.create",
            json!({"points": [[-15.0, -25.0], [-10.0, -25.0], [-10.0, -20.0]]}),
            &[],
        );
        self.run(
            "archbuilder.separation.create",
            json!({"points": [[-9.0, -9.0], [-6.0, -9.0]]}),
            &[],
        );
        self.run(
            "archbuilder.area.create",
            json!({"points": [[3.0, 2.0]]}),
            &[],
        );
        self.run(
            "archbuilder.mass.create",
            json!({"points": [[-20.0, -9.0], [-16.0, -9.0], [-16.0, -5.0]]}),
            &[],
        );
        self.run(
            "archbuilder.stair.create",
            json!({"start": [1.0, 1.0], "to": [4.0, 1.0]}),
            &[],
        );
        self.run(
            "archbuilder.railing.create",
            json!({"points": [[9.0, 0.0], [11.0, 0.0]]}),
            &[],
        );
        self.run(
            "archbuilder.ramp.create",
            json!({"start": [9.0, 3.0], "to": [15.0, 3.0]}),
            &[],
        );
        self.run(
            "archbuilder.roof.create",
            json!({"picks": [[3.0, 2.0]], "base_offset": 3.0}),
            &[],
        );
        let roof = self.first(types::ROOF);
        self.run(
            "archbuilder.dormer.create",
            json!({"roof": roof.to_string(), "center": [3.0, 0.8], "width": 1.0, "depth": 1.0}),
            &[],
        );
        self.run(
            "archbuilder.roof_edge.create",
            json!({"roof": roof.to_string()}),
            &[],
        );
        self.run(
            "archbuilder.elevator.create",
            json!({"center": [20.0, 8.0]}),
            &[],
        );
        self.run("archbuilder.column.create", json!({"at": [24.0, 8.0]}), &[]);
        self.run(
            "archbuilder.footing.create",
            json!({"at": [30.0, 8.0]}),
            &[],
        );
        self.run(
            "archbuilder.truss.create",
            json!({"start": [34.0, 8.0], "end": [44.0, 8.0]}),
            &[],
        );
        self.run(
            "archbuilder.beam_system.create",
            json!({"points": [[46.0, 8.0], [50.0, 8.0], [50.0, 12.0], [46.0, 12.0]]}),
            &[],
        );
        let column = archbuilder_model::spatial::objects(&self.snapshot(), "archbuilder.column")
            .first()
            .map(|o| o.id.to_string());
        self.run("archbuilder.rebar.cage", json!({"hosts": [column]}), &[]);
        self.run(
            "archbuilder.column.create",
            json!({"at": [56.0, 8.0], "section": "HEB200"}),
            &[],
        );
        let snapshot = self.snapshot();
        let steel = archbuilder_model::spatial::objects(&snapshot, "archbuilder.column")
            .iter()
            .find(|o| {
                archbuilder_model::structural::body(&snapshot, o)
                    .is_some_and(|b| b.section.name == "HEB200")
            })
            .map(|o| o.id.to_string());
        self.run(
            "archbuilder.connection.base_plate",
            json!({"hosts": [steel]}),
            &[],
        );
        self.run(
            "archbuilder.beam.create",
            json!({"start": [24.0, 8.0], "end": [28.0, 8.0]}),
            &[],
        );
        self.run(
            "archbuilder.pipe.create",
            json!({"points": [[24.0, 8.0], [27.0, 8.0], [27.0, 10.0]]}),
            &[],
        );
        self.run(
            "archbuilder.ceiling.create",
            json!({"picks": [[3.0, 2.0]]}),
            &[],
        );
        self.run(
            "archbuilder.shaft.create",
            json!({"points": [[20.0, 0.0], [21.0, 0.0], [21.0, 1.0], [20.0, 1.0]], "top_offset": 1.0}),
            &[],
        );
        self.run(
            "archbuilder.vertical_opening.create",
            json!({"host": floor.to_string(),
                   "points": [[4.5, 2.5], [5.5, 2.5], [5.5, 3.5], [4.5, 3.5]]}),
            &[],
        );
        self.run(
            "archbuilder.floor_edge.create",
            json!({"floor": floor.to_string()}),
            &[],
        );
        self.run(
            "archbuilder.roof_extrusion.create",
            json!({"plane": [[0.0, 10.0], [4.0, 10.0]], "profile": [[0.0, 3.0], [2.0, 4.0], [4.0, 3.0]],
                   "end": 3.0}),
            &[],
        );
        self.run(
            "archbuilder.grid.create",
            json!({"start": [-3.0, -3.0], "end": [-3.0, 12.0]}),
            &[],
        );
        self.run(
            "archbuilder.reference_plane.create",
            json!({"start": [-5.0, -3.0], "end": [16.0, -3.0]}),
            &[],
        );
        // A group of the walls of the first room, placed beside it: its instance is an element.
        let group = self.run(
            "archbuilder.group.create",
            json!({"name": "Unit", "ids": [walls[0].clone(), walls[1].clone()]}),
            &[],
        )["group"]
            .as_str()
            .unwrap()
            .to_owned();
        let storey = self.first(STOREY).to_string();
        self.run(
            "archbuilder.group.place",
            json!({"group": group, "storey": storey, "origin": [30.0, 0.0]}),
            &[],
        );
        self.component();
        self.hosted(&walls[3]);
        self.foreign();
        self.link();
        self.underlay();
    }

    /// An imported element: a box in the storey, as the import writes one.
    fn foreign(&self) {
        let storey = self.first(STOREY);
        let mut values = self.blank(types::FOREIGN_ELEMENT);
        if let Some(slot) = values.get_mut(types::foreign_element::NAME) {
            *slot = Some(arc_doc::Value::String("Column".to_owned()));
        }
        if let Some(slot) = values.get_mut(types::foreign_element::MESH) {
            *slot = archbuilder_model::foreign::box_value([25.0, 0.0, 0.0], [26.0, 1.0, 2.0]);
        }
        self.document
            .submit(move |txn| {
                txn.create(
                    types::FOREIGN_ELEMENT,
                    ObjectId::from_u128(0xD0),
                    arc_doc::Header {
                        owner: Some(storey),
                        ..Default::default()
                    },
                    values,
                )
            })
            .wait()
            .unwrap();
    }

    /// The default values of a record of `key`.
    /// A link: a record under the site, as `archbuilder.link.add` writes one.
    fn link(&self) {
        let site = spatial::site(&self.snapshot()).unwrap().id;
        let mut values = self.blank(types::LINK);
        let text = |v: &str| Some(arc_doc::Value::String(v.to_owned()));
        values[types::link::NAME] = text("Neighbor");
        values[types::link::PATH] = text("neighbor.ifc");
        values[types::link::KIND] = text("ifc");
        values[types::link::HASH] = text("0");
        for at in [types::link::X, types::link::Y, types::link::Z] {
            values[at] = Some(types::length(0.0));
        }
        values[types::link::ROTATION] = Some(archbuilder_model::link::angle(0.0));
        values[types::link::MESH] =
            archbuilder_model::foreign::box_value([40.0, 0.0, 0.0], [41.0, 1.0, 3.0]);
        self.document
            .submit(move |txn| {
                txn.create(
                    types::LINK,
                    ObjectId::from_u128(0xF1),
                    arc_doc::Header {
                        owner: Some(site),
                        ..Default::default()
                    },
                    values,
                )
            })
            .wait()
            .unwrap();
    }

    /// An underlay, as `archbuilder.underlay.add` writes one.
    fn underlay(&self) {
        let site = spatial::site(&self.snapshot()).unwrap().id;
        let mut values = self.blank(types::UNDERLAY);
        let text = |v: &str| Some(arc_doc::Value::String(v.to_owned()));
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
                base: [0.0; 2],
                layers: vec!["0".to_owned()],
                paths: vec![archbuilder_model::underlay::Path {
                    layer: 0,
                    color: [255; 3],
                    weight: 0,
                    filled: false,
                    points: vec![[60.0, 0.0], [64.0, 0.0], [64.0, 3.0]],
                }],
                ..archbuilder_model::underlay::Drawing::default()
            },
        ));
        self.document
            .submit(move |txn| {
                txn.create(
                    types::UNDERLAY,
                    ObjectId::from_u128(0xF2),
                    arc_doc::Header {
                        owner: Some(site),
                        ..Default::default()
                    },
                    values,
                )
            })
            .wait()
            .unwrap();
    }

    fn blank(&self, key: &str) -> Vec<Option<arc_doc::Value>> {
        self.snapshot()
            .registry()
            .get(key)
            .map(|d| d.schema.fields.iter().map(|f| f.default.clone()).collect())
            .unwrap_or_default()
    }

    /// A loaded family with one type and a component of it.
    fn component(&self) {
        use archbuilder_model::family::fixtures::table;
        use archbuilder_model::family::loaded::Component;
        let storey = self.first(STOREY);
        let ty = self.load_family(&table(), 0xB0);
        let comp = Component {
            work_plane: None,
            id: ObjectId::from_u128(0xB3),
            storey: Some(storey),
            name: String::new(),
            family_type: ty,
            offset: 0.0,
            origin: [20.0, 20.0],
            rotation: 0.0,
            mirror: false,
            values: Default::default(),
        };
        self.document
            .submit(move |txn| {
                txn.create(
                    types::COMPONENT,
                    ObjectId::from_u128(0xB3),
                    arc_doc::Header {
                        owner: Some(storey),
                        ..Default::default()
                    },
                    comp.record(),
                )
            })
            .wait()
            .unwrap();
    }

    /// A hosted instance of the hosted door family, in the wall `wall` (a wall without openings).
    fn hosted(&self, wall: &str) {
        use archbuilder_model::family::fixtures::hosted_door;
        let ty = self.load_family(&hosted_door(), 0xC0);
        self.run(
            "archbuilder.family_insert.place",
            json!({"host": wall, "type": ty.to_string(), "distance": 1.0}),
            &[],
        );
    }

    /// Loads `definition` with its family, one type, all identifiers from `base`; returns the
    /// family type.
    fn load_family(
        &self,
        definition: &archbuilder_model::family::def::Definition,
        base: u128,
    ) -> ObjectId {
        use archbuilder_model::family::loaded::{FamilyType, Loaded};
        use archbuilder_model::family::package::publish;
        let project = spatial::project(&self.snapshot()).unwrap().id;
        let published = publish(
            definition,
            None,
            archbuilder_model::family::Version {
                major: 1,
                minor: 0,
                patch: 0,
            },
        )
        .unwrap();
        let ty = definition.types.first().unwrap();
        let values = ty.values.clone();
        let name = ty.name.clone();
        let (f, t) = (ObjectId::from_u128(base + 1), ObjectId::from_u128(base + 2));
        let definition = definition.clone();
        self.document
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
                    FamilyType::record(&name, f, &values),
                )
            })
            .wait()
            .unwrap();
        t
    }
}

/// The element of `key`, and the elements it needs beside it in a selection to be copied (its
/// host).
fn with_host(s: &Snapshot, key: &str) -> (ObjectId, Vec<ObjectId>) {
    let object = spatial::objects(s, key)
        .into_iter()
        .find(|o| {
            // A hosted railing is the ramp's; the railing by path stands alone.
            key != types::RAILING
                || archbuilder_model::railing::Railing::from_values(&o.values)
                    .is_some_and(|r| r.host.is_none())
        })
        .unwrap();
    let host = object
        .header
        .owner
        .filter(|h| spatial::type_of(s, *h).as_deref() != Some(STOREY))
        .filter(|h| spatial::type_of(s, *h).as_deref() != Some(types::BUILDING));
    let mut ids = vec![object.id];
    ids.extend(host);
    // Reinforcement names its host in a field.
    // Connections likewise.
    if (key == types::REBAR || key == types::CONNECTION)
        && let Some(Some(arc_doc::Value::Reference(host))) = object.values.get(1)
    {
        ids.push(*host);
    }
    (object.id, ids)
}

#[test]
fn every_element_kind_has_plan_points_a_name_a_pick_a_count_a_delete_and_a_copy() {
    let rig = Rig::new();
    rig.every_kind();
    let s = rig.snapshot();
    let rooms = archbuilder_model::pick::all_rooms(&s);
    let stats = archbuilder_commands::stats::statistics(&s);
    let storeys = spatial::objects(&s, STOREY).len();
    for key in ELEMENTS {
        assert!(!spatial::objects(&s, key).is_empty(), "no {key} made");
        let (id, copied) = with_host(&s, key);
        let points = archbuilder::selection::plan_points(&s, id);
        assert!(!points.is_empty(), "{key}: no plan points");
        assert!(
            archbuilder::properties::kind_message(key).is_some(),
            "{key}: no name"
        );
        let n = points.len() as f64;
        let center = points
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let picked = points
            .iter()
            .chain([&center])
            .any(|at| archbuilder_model::pick::stack(&s, &rooms, *at, 0.3, None).contains(&id));
        assert!(picked, "{key}: not picked in plan");
        assert!(
            stats.by_kind.iter().any(|k| k.kind == key && k.count > 0),
            "{key}: not counted"
        );
        let content = archbuilder_commands::clip::capture(&s, &copied).unwrap();
        let items = content["items"].as_array().unwrap();
        assert!(items.iter().any(|i| i["key"] == key), "{key}: not copied");
        // Delete takes the element, never the storey, in one undo step.
        rig.run("archbuilder.object.delete", json!({}), &[id]);
        let after = rig.snapshot();
        assert!(spatial::get(&after, id).is_none(), "{key}: not deleted");
        assert_eq!(spatial::objects(&after, STOREY).len(), storeys);
        rig.document.undo().wait().unwrap();
        assert!(spatial::get(&rig.snapshot(), id).is_some());
    }
}

#[test]
fn a_component_moves_mirrors_and_copies_like_any_element() {
    use archbuilder_model::family::loaded::Component;
    let rig = Rig::new();
    rig.component();
    let id = rig.first(types::COMPONENT);
    let read = |rig: &Rig, id| Component::of(&spatial::get(&rig.snapshot(), id).unwrap()).unwrap();
    rig.run(
        "archbuilder.modify.move",
        json!({"displacement": [1.0, 2.0]}),
        &[id],
    );
    assert_eq!(read(&rig, id).origin, [21.0, 22.0]);
    // A mirror across the x axis keeps the point's x, flips y and the handedness.
    rig.run(
        "archbuilder.modify.mirror",
        json!({"axis": [[0.0, 0.0], [1.0, 0.0]], "keep": false}),
        &[id],
    );
    let m = read(&rig, id);
    assert!(m.mirror);
    assert!((m.origin[0] - 21.0).abs() < 1e-9 && (m.origin[1] + 22.0).abs() < 1e-9);
    let made = rig.run(
        "archbuilder.modify.copy",
        json!({"displacement": [5.0, 0.0]}),
        &[id],
    );
    let copy = made["created"][0].as_str().unwrap().parse().unwrap();
    assert_eq!(read(&rig, copy).origin[0], 26.0);
    assert_eq!(spatial::objects(&rig.snapshot(), types::COMPONENT).len(), 2);
}

#[test]
fn a_foreign_element_is_hidden_and_isolated_by_kind() {
    let rig = Rig::new();
    rig.every_kind();
    let s = rig.snapshot();
    let id = rig.first(types::FOREIGN_ELEMENT);
    let wall = rig.first(types::WALL);
    let mut vis = archbuilder::visibility::Visibility::default();
    vis.hide_kinds(&[types::FOREIGN_ELEMENT]);
    assert!(!vis.shows(&s, id), "hidden by kind");
    assert!(vis.shows(&s, wall));
    vis.reset();
    vis.isolate_kinds(&[types::FOREIGN_ELEMENT]);
    assert!(vis.shows(&s, id), "isolated by kind");
    assert!(!vis.shows(&s, wall));
}

#[test]
fn the_rows_of_an_underlay_set_its_layers_its_plans_and_its_factor() {
    use arc_ui::Intent;
    let rig = Rig::new();
    rig.underlay();
    let id = spatial::objects(&rig.snapshot(), types::UNDERLAY)[0].id;
    let storey = spatial::objects(&rig.snapshot(), STOREY)[0].id;
    let edit = |field: &str, value: Json| {
        let intent = Intent::new("archbuilder.property.set")
            .with("objects", json!([id.to_string()]))
            .with("field", field)
            .with("value", value);
        archbuilder::properties::underlay_edits(&intent, &rig.snapshot(), Some(storey))
    };
    for (field, value, sent, expected) in [
        ("underlay_layer:0", json!(false), "hidden", json!(["0"])),
        ("underlay_layer:0", json!(true), "hidden", json!([])),
        (
            "underlay_everywhere",
            json!(true),
            "everywhere",
            json!(true),
        ),
        (
            "underlay_everywhere",
            json!(false),
            "storey",
            json!(storey.to_string()),
        ),
        ("underlay_scale", json!(2.0), "field", json!("scale")),
        ("underlay_page", json!(3), "page", json!(3)),
    ] {
        let calls = edit(field, value);
        assert_eq!(calls.len(), 1, "{field}");
        assert_eq!(calls[0].params.get(sent), Some(&expected), "{field}");
    }
}

#[test]
fn every_row_of_the_properties_panel_has_a_label() {
    let rig = Rig::new();
    rig.every_kind();
    let s = rig.snapshot();
    let bare: std::collections::BTreeSet<String> = s
        .iter()
        .flat_map(|(_, o)| {
            let kind = spatial::type_of(&s, o.id).unwrap_or_default();
            // Types and materials have panels of their own.
            let own = kind.ends_with("_type") || kind == types::MATERIAL;
            archbuilder::properties::rows_without_label(&s, o.id)
                .into_iter()
                .filter(move |_| !own)
                .map(move |row| format!("{kind}.{row}"))
        })
        .collect();
    assert!(bare.is_empty(), "{bare:#?}");
}
