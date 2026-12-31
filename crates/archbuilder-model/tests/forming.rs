//! Forms made by hand on any plane: their volumes against the exact ones, solid and void, the
//! edits of an in-place session, and what is refused.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use archbuilder_model::family::def::{
    Category, Definition, FormFrame, FormKind, Header, Hosting, TypeDef, Version,
};
use archbuilder_model::family::eval::{Inputs, Outline, evaluate};
use archbuilder_model::family::forming::{self, Dial, Drawing, Part, Shape};

fn id(n: u128) -> arc_base::ObjectId {
    use arc_base::id::Identifier as _;
    arc_base::ObjectId::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0000 + n)
}

fn empty() -> Definition {
    Definition {
        header: Header {
            id: id(1),
            version: Version {
                major: 1,
                minor: 0,
                patch: 0,
            },
            name: "Free".into(),
            category: Category::Wall,
            hosting: Hosting::None,
            flags: BTreeSet::new(),
            ifc_entity: String::new(),
            ifc_type: String::new(),
            functions: (1, 0),
            source: String::new(),
            license: String::new(),
        },
        parameters: Vec::new(),
        types: vec![TypeDef {
            id: id(2),
            name: "Standard".into(),
            values: BTreeMap::new(),
        }],
        planes: Vec::new(),
        profiles: Vec::new(),
        forms: Vec::new(),
        symbols: Vec::new(),
        tables: Vec::new(),
        arrays: Vec::new(),
        nested: Vec::new(),
        connectors: Vec::new(),
        tests: Vec::new(),
    }
}

fn outline(points: &[[f64; 2]]) -> Outline {
    Outline {
        points: points.to_vec(),
        bulges: vec![0.0; points.len()],
        open: false,
    }
}

fn open(points: &[[f64; 2]]) -> Outline {
    Outline {
        open: true,
        ..outline(points)
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Outline {
    outline(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
}

fn circle(x: f64, y: f64, r: f64) -> Outline {
    Outline {
        points: vec![[x - r, y], [x + r, y]],
        bulges: vec![1.0, 1.0],
        open: false,
    }
}

fn on(frame: FormFrame, loops: Vec<Outline>) -> Drawing {
    Drawing { frame, loops }
}

fn straight(start: f64, end: f64) -> Shape {
    Shape::Extrusion {
        start,
        end,
        taper: 1.0,
        twist: 0.0,
    }
}

fn put(def: &mut Definition, d: &Drawing, shape: &Shape, kind: FormKind) -> Vec<String> {
    forming::add(def, d, shape, kind, "body").unwrap()
}

/// The volume of all of it; the text of the definition reads back the same first.
fn volume(def: &Definition) -> f64 {
    let text = def.to_text().unwrap();
    let read = Definition::from_text(&text).unwrap();
    assert_eq!(read.to_text().unwrap(), text);
    measured(&read).unwrap()
}

fn measured(def: &Definition) -> arc_base::Result<f64> {
    evaluate(
        def,
        &Inputs {
            type_name: None,
            instance: &BTreeMap::new(),
            variables: &|_| None,
            children: &|_, _| None,
        },
    )
    .map(|e| e.volume)
}

#[track_caller]
fn near(found: f64, want: f64, by: f64) {
    assert!((found - want).abs() <= by, "{found} instead of {want}");
}

fn reason(e: &arc_base::Error) -> String {
    format!("{:?}", e.arguments().get("reason"))
}

/// A plane leaning by 30 degrees, away from the origin.
fn leaning() -> FormFrame {
    let (s, c) = (PI / 6.0).sin_cos();
    FormFrame {
        at: [3.0, -2.0, 1.0],
        x: [1.0, 0.0, 0.0],
        y: [0.0, s, c],
        z: [0.0, -c, s],
    }
}

/// Every shape over a 2 x 1 outline or path with its exact volume and how far facets may be off.
fn shapes() -> Vec<(Vec<Outline>, Shape, f64, f64)> {
    let square = rect(1.0, 0.0, 2.0, 1.0);
    let blend = |top, twist| Shape::Blend {
        top,
        start: 0.0,
        end: 3.0,
        twist,
    };
    let revolve = |angle| Shape::Revolve {
        axis: [[0.0, 0.0], [0.0, 1.0]],
        from: 0.0,
        angle,
    };
    let section = rect(-0.1, 0.0, 0.2, 0.3);
    let sweep = |section: Vec<Outline>, end, rise| Shape::Sweep { section, end, rise };
    let path = open(&[[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]]);
    // The volume of a full ring by Pappus, less what 48 flat sectors leave out.
    let ring = TAU * 2.0 * 2.0 * (48.0 / TAU) * (TAU / 48.0).sin();
    vec![
        (vec![square.clone()], straight(0.5, 3.0), 5.0, 1e-9),
        // Drawn backward from the plane.
        (vec![square.clone()], straight(0.0, -3.0), 6.0, 1e-9),
        (
            vec![square.clone(), rect(1.5, 0.25, 0.5, 0.5)],
            straight(0.0, 2.0),
            3.5,
            1e-9,
        ),
        (
            vec![square.clone()],
            Shape::Extrusion {
                start: 0.0,
                end: 3.0,
                taper: 0.5,
                twist: 0.0,
            },
            3.0 * 2.0 * (1.0 + 0.5 + 0.25) / 3.0,
            1e-9,
        ),
        (
            vec![square.clone()],
            Shape::Extrusion {
                start: 0.0,
                end: 3.0,
                taper: 1.0,
                twist: FRAC_PI_2,
            },
            6.0,
            0.04,
        ),
        // A frustum between two rectangles of other proportions: the prism formula.
        (
            vec![square.clone()],
            blend(rect(1.0, 0.0, 1.0, 1.0), 0.0),
            3.0 / 6.0 * (2.0 + 4.0 * 1.5 + 1.0),
            1e-9,
        ),
        (vec![square.clone()], revolve(TAU), ring, 1e-9),
        (vec![square.clone()], revolve(FRAC_PI_2), ring / 4.0, 1e-9),
        (vec![square], revolve(-FRAC_PI_2), ring / 4.0, 1e-9),
        (
            vec![path.clone()],
            sweep(vec![section.clone()], None, 0.0),
            7.0 * 0.06,
            1e-9,
        ),
        (
            vec![path.clone()],
            sweep(vec![section.clone(), rect(-0.05, 0.1, 0.1, 0.1)], None, 0.0),
            7.0 * 0.05,
            1e-9,
        ),
        // Climbing shears the body and keeps its volume.
        (
            vec![open(&[[0.0, 0.0], [4.0, 0.0]])],
            sweep(vec![section.clone()], None, 2.0),
            4.0 * 0.06,
            1e-9,
        ),
        (
            vec![open(&[[0.0, 0.0], [6.0, 0.0]])],
            sweep(vec![section], Some(rect(-0.2, 0.0, 0.4, 0.6)), 0.0),
            6.0 / 3.0 * (0.06 + 0.12 + 0.24),
            1e-9,
        ),
    ]
}

#[test]
fn every_shape_has_its_volume_on_a_level_and_on_a_leaning_plane() {
    for frame in [FormFrame::default(), leaning()] {
        for (loops, shape, want, off) in shapes() {
            let mut def = empty();
            put(&mut def, &on(frame, loops), &shape, FormKind::Solid);
            near(volume(&def), want, off);
        }
    }
}

#[test]
fn every_shape_cuts_its_volume_out_of_a_block() {
    for (loops, shape, want, off) in shapes() {
        let mut def = empty();
        put(
            &mut def,
            &on(FormFrame::default(), vec![rect(-10.0, -10.0, 20.0, 20.0)]),
            &straight(-5.0, 5.0),
            FormKind::Solid,
        );
        put(
            &mut def,
            &on(FormFrame::default(), loops),
            &shape,
            FormKind::Void,
        );
        near(volume(&def), 4000.0 - want, off + 1e-6);
    }
}

#[test]
fn a_round_niche_and_an_opening_leave_a_leaning_wall() {
    let mut def = empty();
    // 4 m long, 0.3 m thick, drawn on a leaning plane and 3 m high along it.
    let frame = leaning();
    put(
        &mut def,
        &on(frame, vec![rect(0.0, 0.0, 4.0, 3.0)]),
        &straight(0.0, 0.3),
        FormKind::Solid,
    );
    put(
        &mut def,
        &on(frame, vec![rect(0.5, 0.5, 1.0, 2.0)]),
        &straight(-0.5, 1.0),
        FormKind::Void,
    );
    let round = circle(3.0, 1.5, 0.4);
    let flat = round.flat();
    put(
        &mut def,
        &on(frame, vec![round]),
        &straight(0.2, 0.5),
        FormKind::Void,
    );
    let area = archbuilder_model::floor::signed_area(&flat).abs();
    near(area, PI * 0.16, 0.01);
    near(volume(&def), 12.0 * 0.3 - 2.0 * 0.3 - area * 0.1, 1e-6);
}

#[test]
fn joined_bodies_are_one_and_a_void_leaves_what_it_spares() {
    let mut def = empty();
    let level = FormFrame::default();
    let block = |def: &mut Definition, x: f64| {
        put(
            def,
            &on(level, vec![rect(x, 0.0, 2.0, 1.0)]),
            &straight(0.0, 1.0),
            FormKind::Solid,
        )
        .remove(0)
    };
    let (a, b) = (block(&mut def, 0.0), block(&mut def, 1.0));
    near(volume(&def), 4.0, 1e-9);
    forming::join(&mut def, &[a.clone(), b.clone()], true).unwrap();
    near(volume(&def), 3.0, 1e-9);
    forming::join(&mut def, std::slice::from_ref(&a), false).unwrap();
    assert!(def.forms.iter().all(|f| f.joined.is_none()));
    let cut = put(
        &mut def,
        &on(level, vec![rect(1.2, 0.2, 0.5, 0.5)]),
        &straight(-1.0, 2.0),
        FormKind::Void,
    )
    .remove(0);
    near(volume(&def), 3.5, 1e-9);
    forming::set_cut(&mut def, &cut, &b, false).unwrap();
    assert!(!forming::cuts(&def, &cut, &b) && forming::cuts(&def, &cut, &a));
    near(volume(&def), 3.75, 1e-9);
    // A void that takes all there is says so.
    forming::set_kind(&mut def, std::slice::from_ref(&b), FormKind::Void).unwrap();
    forming::turn(&mut def, &b, Dial::Start, -1.0).unwrap();
    forming::redraw(&mut def, &b, Part::Base, &[rect(-1.0, -1.0, 9.0, 9.0)]).unwrap();
    let error = measured(&def).unwrap_err();
    assert!(reason(&error).contains("no_material"), "{error:?}");
}

#[test]
fn a_form_is_pulled_turned_copied_mirrored_and_drawn_again() {
    let mut def = empty();
    let frame = leaning();
    let key = put(
        &mut def,
        &on(frame, vec![rect(0.0, 0.0, 2.0, 1.0)]),
        &straight(0.0, 1.0),
        FormKind::Solid,
    );
    let one = key[0].clone();
    forming::turn(&mut def, &one, Dial::End, 1.5).unwrap();
    forming::turn(&mut def, &one, Dial::Start, 0.5).unwrap();
    assert_eq!(
        forming::dials(&def, &one).unwrap()[..2],
        [(Dial::Start, 0.5), (Dial::End, 1.5)]
    );
    // The outline is found where it lies, a side goes out and comes back as drawn.
    let drawn = forming::drawing(&def, &one, Part::Base).unwrap();
    let at = drawn.frame.point([2.0, 1.0, 0.0]);
    let want = frame.point([2.0, 1.0, 0.5]);
    assert!((0..3).all(|k| (at[k] - want[k]).abs() < 1e-9));
    let wider = forming::pushed(&drawn.loops[0], 1, 1.0).unwrap();
    forming::redraw(&mut def, &one, Part::Base, &[wider]).unwrap();
    near(volume(&def), 3.0, 1e-9);
    assert_eq!(def.profiles.len(), 1);
    assert!(forming::pushed(&drawn.loops[0], 1, -2.0).is_none());
    let turned = forming::rotation([1.0, 2.0, 3.0], [0.0, 0.0, 1.0], 1.0);
    forming::displace(&mut def, &key, &turned).unwrap();
    let mirrored = forming::mirror([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
    let copies = forming::copy(&mut def, &key, &mirrored, 1).unwrap();
    let row = forming::copy(&mut def, &copies, &forming::shift([5.0, 0.0, 0.0]), 3).unwrap();
    assert_eq!(row.len(), 3);
    near(volume(&def), 15.0, 1e-8);
    forming::remove(&mut def, &row).unwrap();
    near(volume(&def), 6.0, 1e-9);
    // A line of the plane that a body is turned about lies anywhere in it.
    let mut ring = empty();
    let turned = Shape::Revolve {
        axis: [[0.0, 5.0], [3.0, 5.0]],
        from: 0.4,
        angle: PI,
    };
    put(
        &mut ring,
        &on(leaning(), vec![rect(0.0, 1.0, 1.0, 2.0)]),
        &turned,
        FormKind::Solid,
    );
    let sector = TAU / 48.0;
    near(volume(&ring), 3.0 * 2.0 * 24.0 * sector.sin(), 1e-8);
}

#[test]
fn a_curved_path_and_a_round_section_come_close_to_the_exact_body() {
    let mut def = empty();
    let quarter = Outline {
        points: vec![[0.0, 0.0], [3.0, 3.0]],
        bulges: vec![(PI / 8.0).tan(), 0.0],
        open: true,
    };
    let shape = Shape::Sweep {
        section: vec![circle(0.0, 0.0, 0.25)],
        end: None,
        rise: 1.0,
    };
    put(
        &mut def,
        &on(FormFrame::default(), vec![quarter]),
        &shape,
        FormKind::Solid,
    );
    let exact = PI * 0.0625 * 3.0 * FRAC_PI_2;
    near(volume(&def), exact, exact * 0.02);
    // A square that becomes a circle.
    let mut def = empty();
    let shape = Shape::Blend {
        top: circle(0.0, 0.0, 1.0),
        start: 0.0,
        end: 1.0,
        twist: 0.0,
    };
    put(
        &mut def,
        &on(FormFrame::default(), vec![rect(-1.0, -1.0, 2.0, 2.0)]),
        &shape,
        FormKind::Solid,
    );
    let v = volume(&def);
    assert!((PI..4.0).contains(&v), "{v}");
}

#[test]
fn what_cannot_be_a_body_is_refused_and_leaves_the_definition() {
    let mut def = empty();
    let level = FormFrame::default();
    let bow = outline(&[[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]]);
    let good = rect(1.0, 0.0, 1.0, 1.0);
    let section = vec![rect(-0.3, 0.0, 0.6, 0.6)];
    let sweep = |section: &Vec<Outline>, rise| Shape::Sweep {
        section: section.clone(),
        end: None,
        rise,
    };
    let eight = open(&[[0.0, 0.0], [5.0, 0.0], [5.0, 3.0], [2.0, 3.0], [2.0, -3.0]]);
    let revolve = |axis| Shape::Revolve {
        axis,
        from: 0.0,
        angle: 1.0,
    };
    let twisted = |twist| Shape::Extrusion {
        start: 0.0,
        end: 1.0,
        taper: 1.0,
        twist,
    };
    let cases = [
        // An outline that crosses itself, drawn out, as the other end and as a section.
        (bow.clone(), straight(0.0, 1.0)),
        (
            good.clone(),
            Shape::Blend {
                top: bow.clone(),
                start: 0.0,
                end: 1.0,
                twist: 0.0,
            },
        ),
        (open(&[[0.0, 0.0], [4.0, 0.0]]), sweep(&vec![bow], 0.0)),
        // Nothing between start and end, an axis through the outline or without a direction.
        (good.clone(), straight(1.0, 1.0)),
        (good.clone(), revolve([[1.5, 0.0], [1.5, 1.0]])),
        (good.clone(), revolve([[1.5, 0.0], [1.5, 0.0]])),
        (good.clone(), twisted(1.0e6)),
        (good.clone(), twisted(f64::NAN)),
        // A path that turns back, crosses itself or bends within its section.
        (
            open(&[[0.0, 0.0], [4.0, 0.0], [0.0, 0.0]]),
            sweep(&section, 0.0),
        ),
        (eight.clone(), sweep(&section, 0.0)),
        (
            open(&[[0.0, 0.0], [4.0, 0.0], [4.0, 0.1], [0.0, 0.1]]),
            sweep(&section, 0.0),
        ),
        (good, sweep(&Vec::new(), 0.0)),
    ];
    for (k, (drawn, shape)) in cases.into_iter().enumerate() {
        let before = def.clone();
        let made = forming::add(
            &mut def,
            &on(level, vec![drawn]),
            &shape,
            FormKind::Solid,
            "body",
        );
        assert!(made.is_err(), "case {k}");
        assert_eq!(def, before, "case {k}");
    }
    // The same path that climbs passes over itself.
    put(
        &mut def,
        &on(level, vec![eight]),
        &sweep(&section, 6.0),
        FormKind::Solid,
    );
}

#[test]
fn every_ready_start_makes_its_body_and_edits_like_any_other() {
    use archbuilder_model::family::starts::{self, STARTS};
    for start in &STARTS {
        let mut def = empty();
        let usual = starts::usual(start);
        let keys = starts::put(&mut def, start.id, &usual, &leaning()).unwrap();
        assert!(!keys.is_empty(), "{}", start.id);
        let v = volume(&def);
        assert!(v > 0.001, "{} {v}", start.id);
        let too_much: Vec<f64> = usual.iter().map(|_| 1.0e9).collect();
        assert!(starts::put(&mut def, start.id, &too_much, &leaning()).is_err());
    }
    let of = |id: &str, values: &[f64]| {
        let mut def = empty();
        starts::put(&mut def, id, values, &FormFrame::default()).unwrap();
        volume(&def)
    };
    near(of("leaning_wall", &[4.0, 3.0, 0.25, 0.3]), 3.0, 1e-9);
    near(of("tapered_wall", &[4.0, 3.0, 0.6, 0.2]), 4.8, 1e-9);
    let solid = 6.0 * 3.0 * 0.25;
    let holes = 3.0 * 1.0 * 1.2;
    let wall = |depth| of("opening_wall", &[6.0, 3.0, 0.25, 3.0, 0.5, 0.9, 1.2, depth]);
    near(wall(1.0), solid - holes * 0.25, 1e-6);
    near(wall(0.4), solid - holes * 0.1, 1e-6);
    // An opening of the wall leaves what stood there before whole.
    let mut def = empty();
    put(
        &mut def,
        &on(FormFrame::default(), vec![rect(0.0, 0.0, 6.0, 0.25)]),
        &straight(0.0, 3.0),
        FormKind::Solid,
    );
    let numbers = [6.0, 3.0, 0.25, 3.0, 0.5, 0.9, 1.2, 1.0];
    starts::put(&mut def, "opening_wall", &numbers, &FormFrame::default()).unwrap();
    near(volume(&def), 2.0 * solid - holes * 0.25, 1e-6);
}

#[test]
fn a_void_that_ends_at_the_faces_of_a_solid_takes_all_of_its_part() {
    let level = FormFrame::default();
    for (outline, start, end, want) in [
        // Flush with the top and the bottom, past both sides.
        (rect(1.0, -0.5, 1.0, 2.0), 0.0, 3.0, 9.0),
        // Flush with a side too, and a corner.
        (rect(1.0, 0.0, 1.0, 1.0), 0.0, 3.0, 9.0),
        (rect(0.0, 0.0, 1.0, 1.0), 0.0, 3.0, 9.0),
        (rect(0.0, 0.0, 1.0, 0.5), 1.0, 3.0, 11.0),
    ] {
        let mut def = empty();
        let block = on(level, vec![rect(0.0, 0.0, 4.0, 1.0)]);
        put(&mut def, &block, &straight(0.0, 3.0), FormKind::Solid);
        put(
            &mut def,
            &on(level, vec![outline]),
            &straight(start, end),
            FormKind::Void,
        );
        near(volume(&def), want, 1e-6);
    }
}

#[test]
fn a_void_through_the_second_of_two_joined_bodies_cuts_them() {
    let mut def = empty();
    let level = FormFrame::default();
    let block = |def: &mut Definition, x: f64| {
        put(
            def,
            &on(level, vec![rect(x, 0.0, 2.0, 1.0)]),
            &straight(0.0, 1.0),
            FormKind::Solid,
        )
        .remove(0)
    };
    let (a, b) = (block(&mut def, 0.0), block(&mut def, 2.0));
    forming::join(&mut def, &[a, b], true).unwrap();
    put(
        &mut def,
        &on(level, vec![rect(3.0, 0.25, 0.5, 0.5)]),
        &straight(-1.0, 2.0),
        FormKind::Void,
    );
    // As families from before the frames were stored.
    for form in &mut def.forms {
        form.frame = None;
    }
    near(volume(&def), 3.75, 1e-9);
}

#[test]
fn copies_and_twists_that_would_be_too_large_are_refused_before_they_are_made() {
    let mut def = empty();
    let key = put(
        &mut def,
        &on(FormFrame::default(), vec![rect(0.0, 0.0, 1.0, 1.0)]),
        &straight(0.0, 1.0),
        FormKind::Solid,
    );
    let many: Vec<String> = std::iter::repeat_n(key[0].clone(), 10).collect();
    let by = forming::shift([2.0, 0.0, 0.0]);
    let error = forming::copy(&mut def, &many, &by, 200).unwrap_err();
    assert!(reason(&error).contains("too_large"), "{error:?}");
    assert_eq!(def.forms.len(), 1);
}
