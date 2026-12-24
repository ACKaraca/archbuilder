//! Every command that makes, removes or reshapes a wall or a column, against what the wall
//! carries: a join with a column, a region on a face and the arrangement of a corner. One table:
//! each row is a command and what must hold after it; every row ends undone, as it began.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::corner::{self, Kind};
use archbuilder_model::wall::Wall;
use archbuilder_model::{bodies, face_region, spatial, structural};
use common::Env;
use serde_json::{Value as Json, json};

fn id(v: &Json) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

/// The wall (0,0)-(6,0) with a tiled square meter 1 to 2 m along its exterior, a column joined
/// into it at (4.5, 0), and a second wall up from its end whose corner with it is a butt.
struct Scene {
    env: Env,
    wall: ObjectId,
    side: ObjectId,
    column: ObjectId,
}

impl Scene {
    fn new() -> Self {
        let env = Env::new();
        let make = |command: &str, params: Json, field: &str| {
            id(&env.run(command, params).unwrap().value[field])
        };
        let wall = make(
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "thickness": 0.2, "height": 3.0}),
            "wall",
        );
        let side = make(
            "archbuilder.wall.create",
            json!({"start": [6.0, 0.0], "end": [6.0, 4.0], "thickness": 0.2, "height": 3.0}),
            "wall",
        );
        let column = make(
            "archbuilder.column.create",
            json!({"at": [4.5, 0.0], "section": "40x40", "height": 3.0}),
            "member",
        );
        for (command, params) in [
            (
                "archbuilder.body.join",
                json!({"first": wall, "second": column}),
            ),
            (
                "archbuilder.face.region",
                json!({"host": wall, "material": "Tile",
                       "outline": [[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]]}),
            ),
            (
                "archbuilder.wall.corner",
                json!({"at": [6.0, 0.0], "arrangement": 1}),
            ),
        ] {
            env.run(command, params).unwrap();
        }
        Self {
            env,
            wall,
            side,
            column,
        }
    }

    /// The middle of every painted region in the plan, on the baseline of its wall, sorted; a
    /// region of which nothing is visible is not listed.
    fn tiles(&self) -> Vec<[i64; 2]> {
        let s = self.env.snapshot();
        let mut out = Vec::new();
        for wall in common::walls(&self.env) {
            let line = Wall::from_values(&wall.values).unwrap();
            let visible = face_region::painted(&s, &wall);
            for region in face_region::of_host(&s, wall.id) {
                let shown = visible
                    .iter()
                    .any(|p| p.region == region.id && p.area.is_some_and(|a| a > 1.0e-9));
                if !shown || region.outline.is_empty() {
                    continue;
                }
                let n = f64::from(u32::try_from(region.outline.len()).unwrap());
                let u = region.outline.iter().map(|p| p[0]).sum::<f64>() / n;
                let p = line.point_at(u.clamp(0.0, line.length()));
                // In millimeters, so that the rows can be written as whole numbers.
                let mm = |v: f64| {
                    let rounded = (v * 1000.0).round();
                    format!("{rounded}").parse::<i64>().unwrap()
                };
                out.push([mm(p[0]), mm(p[1])]);
            }
        }
        out.sort_unstable();
        out
    }

    /// How many joins have an effect, and how many overlaps are listed.
    fn joined(&self) -> (usize, usize) {
        let s = self.env.snapshot();
        let active = bodies::joins(&s)
            .iter()
            .filter(|j| bodies::is_active(&s, j))
            .count();
        (active, bodies::overlaps(&s).len())
    }

    /// The volume of every wall and column together.
    fn volume(&self) -> f64 {
        let s = self.env.snapshot();
        let walls: f64 = common::walls(&self.env)
            .iter()
            .map(|w| common::volume(&self.env, w.id))
            .sum();
        let columns: f64 = spatial::objects(&s, "archbuilder.column")
            .iter()
            .filter_map(|c| structural::body(&s, c))
            .map(|b| b.volume)
            .sum();
        walls + columns
    }

    /// The kind of the arrangement the corner at `at` has; `None` without a corner there.
    fn corner(&self, at: [f64; 2]) -> Option<Kind> {
        let s = self.env.snapshot();
        let storey = common::walls(&self.env)[0].header.owner.unwrap();
        let c = corner::corner_at(&s, storey, at, 0.05)?;
        let list = corner::arrangements(&s, &c);
        corner::current(&s, &c, &list).map(|k| list[k].kind)
    }
}

/// What must hold after the commands of a row.
struct After {
    /// The middles of the painted regions, in millimeters.
    tiles: &'static [[i64; 2]],
    /// The joins with an effect.
    active: usize,
    /// The volume of the walls and columns together.
    volume: f64,
    /// Where the butt corner is now; `None` when the row opens or removes it.
    corner: Option<[f64; 2]>,
}

/// A row of the table: its name, its commands with their parameters, and what must hold.
type Row = (&'static str, Vec<(&'static str, Json)>, After);

// Two walls 6 x 0.2 x 3 and 4 x 0.2 x 3 with a butt corner, less the column's 0.4 x 0.2 x 3 in
// the first, and the column 0.4 x 0.4 x 3.
const WALLS: f64 = 6.0 * 0.6 + 4.0 * 0.6 - 0.24;
const COLUMN: f64 = 0.48;

#[test]
#[allow(clippy::too_many_lines, reason = "one table")]
fn every_command_on_a_wall_keeps_its_join_its_region_and_its_corner() {
    let probe = Scene::new();
    let (wall, side, column) = (probe.wall, probe.side, probe.column);
    assert_eq!(probe.tiles(), [[1500, 0]]);
    assert_eq!(probe.joined(), (1, 0));
    assert!((probe.volume() - (WALLS + COLUMN)).abs() < 1e-6);
    assert_eq!(probe.corner([6.0, 0.0]), Some(Kind::Butt));
    let all = json!([wall, side, column]);
    let whole = WALLS + COLUMN;
    let rows: Vec<Row> = vec![
        (
            "the start dragged along the wall",
            vec![(
                "archbuilder.wall.move_end",
                json!({"wall": wall, "end": "start", "to": [0.5, 0.0]}),
            )],
            After {
                tiles: &[[1500, 0]],
                active: 1,
                volume: whole - 0.5 * 0.6,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "a typed length, the end staying",
            vec![(
                "archbuilder.wall.set_length",
                json!({"wall": wall, "length": 5.0, "fixed": "end"}),
            )],
            After {
                tiles: &[[1500, 0]],
                active: 1,
                volume: whole - 0.6,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "a split",
            vec![("archbuilder.wall.split", json!({"at": [3.0, 0.0]}))],
            After {
                tiles: &[[1500, 0]],
                active: 1,
                volume: whole,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "a split and a merge",
            vec![
                ("archbuilder.wall.split", json!({"at": [3.0, 0.0]})),
                (
                    "archbuilder.wall.merge",
                    json!({"first": [1.0, 0.0], "other": [5.0, 0.0]}),
                ),
            ],
            After {
                tiles: &[[1500, 0]],
                active: 1,
                volume: whole,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "a split and a merge into the second piece",
            vec![
                ("archbuilder.wall.split", json!({"at": [3.0, 0.0]})),
                (
                    "archbuilder.wall.merge",
                    json!({"first": [5.0, 0.0], "other": [1.0, 0.0]}),
                ),
            ],
            After {
                tiles: &[[1500, 0]],
                active: 1,
                volume: whole,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "a flip",
            vec![("archbuilder.wall.flip", json!({"walls": [wall]}))],
            After {
                tiles: &[[1500, 0]],
                active: 1,
                volume: whole,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "a move of everything",
            vec![(
                "archbuilder.modify.move",
                json!({"objects": all, "displacement": [2.0, 3.0]}),
            )],
            After {
                tiles: &[[3500, 3000]],
                active: 1,
                volume: whole,
                corner: Some([8.0, 3.0]),
            },
        ),
        (
            "a move of the wall away from its column",
            vec![(
                "archbuilder.modify.move",
                json!({"objects": [wall], "displacement": [0.0, -2.0]}),
            )],
            After {
                tiles: &[[1500, -2000]],
                active: 0,
                // The wall is whole again, and the side wall followed 2 m longer.
                volume: whole + 0.24 + 2.0 * 0.6,
                corner: Some([6.0, -2.0]),
            },
        ),
        (
            "a rotation of everything",
            vec![(
                "archbuilder.modify.rotate",
                json!({"objects": all, "base": [0.0, 0.0], "angle": "90 deg"}),
            )],
            After {
                tiles: &[[0, 1500]],
                active: 1,
                volume: whole,
                corner: Some([0.0, 6.0]),
            },
        ),
        (
            "a reflection of everything",
            vec![(
                "archbuilder.modify.mirror",
                json!({"objects": all, "axis": [[10.0, 0.0], [10.0, 1.0]], "keep": false}),
            )],
            After {
                tiles: &[[18500, 0]],
                active: 1,
                volume: whole,
                corner: Some([14.0, 0.0]),
            },
        ),
        (
            "a copy of everything",
            vec![(
                "archbuilder.modify.copy",
                json!({"objects": all, "displacement": [0.0, 10.0]}),
            )],
            After {
                tiles: &[[1500, 0], [1500, 10000]],
                active: 2,
                volume: 2.0 * whole,
                corner: Some([6.0, 10.0]),
            },
        ),
        (
            "a paste of everything",
            vec![(
                "archbuilder.clipboard.paste",
                json!({"objects": all, "displacement": [0.0, 10.0]}),
            )],
            After {
                tiles: &[[1500, 0], [1500, 10000]],
                active: 2,
                volume: 2.0 * whole,
                corner: Some([6.0, 10.0]),
            },
        ),
        (
            "the column deleted",
            // The general delete works on the selection: `select` is taken out of the parameters.
            vec![("archbuilder.object.delete", json!({"select": [column]}))],
            After {
                tiles: &[[1500, 0]],
                active: 0,
                volume: WALLS + 0.24,
                corner: Some([6.0, 0.0]),
            },
        ),
        (
            "the wall deleted",
            vec![("archbuilder.wall.delete", json!({"walls": [wall]}))],
            After {
                tiles: &[],
                active: 0,
                volume: 4.0 * 0.6 + COLUMN,
                corner: None,
            },
        ),
    ];
    for (name, commands, after) in rows {
        let scene = Scene::new();
        let before = scene.env.dump();
        for (command, params) in &commands {
            let mut params = params.clone();
            let selection: Vec<ObjectId> = params
                .as_object_mut()
                .and_then(|p| p.remove("select"))
                .and_then(|s| s.as_array().map(|ids| ids.iter().map(id).collect()))
                .unwrap_or_default();
            let invocation = arc_command::Invocation {
                seed: 7,
                selection,
                ..arc_command::Invocation::new(*command, params)
            };
            arc_command::Invoker::new(&scene.env.registry)
                .invoke(&scene.env.document, &scene.env.session, invocation)
                .unwrap_or_else(|e| panic!("{name}: {command}: {e:?}"));
        }
        assert_eq!(scene.tiles(), after.tiles, "{name}: regions");
        assert_eq!(scene.joined(), (after.active, 0), "{name}: joins, overlaps");
        let volume = scene.volume();
        assert!(
            (volume - after.volume).abs() < 1e-6,
            "{name}: volume {volume} for {}",
            after.volume
        );
        match after.corner {
            Some(at) => assert_eq!(scene.corner(at), Some(Kind::Butt), "{name}: corner"),
            None => assert_eq!(scene.corner([6.0, 0.0]), None, "{name}: corner"),
        }
        // No record is left that names nothing, and none is doubled.
        let s = scene.env.snapshot();
        for join in bodies::joins(&s) {
            assert!(
                spatial::get(&s, join.first).is_some() && spatial::get(&s, join.second).is_some(),
                "{name}: a join of a body that is gone"
            );
        }
        for _ in &commands {
            scene.env.document.undo().wait().unwrap();
        }
        assert_eq!(scene.env.dump(), before, "{name}: undone");
    }
}
