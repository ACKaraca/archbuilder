//! Letters that stand in the building: `archbuilder.lettering.place` puts a text of solid letters
//! on a wall or free on the floor, on a board and with an arrow when wanted,
//! `archbuilder.lettering.change` gives it another text or size, and `archbuilder.sign.rooms` hangs
//! a sign with the number and the name of its room beside each door. The letters are cut from the
//! bundled outline font and are an ordinary family.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{
    CommandSpec, Context, IdParam, Permission, QuantityParam, Registry, UndoBehavior,
};
use arc_doc::{FieldPath, Snapshot};
use archbuilder_model::family::def::{
    Axis, Definition, FormDef, FormKind, PlaneDef, PlaneRole, ProfileDef, Vertex, limits,
    origin_key,
};
use archbuilder_model::family::loaded::{Component, FamilyType, Loaded, families};
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::room;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, WALL};
use archbuilder_model::wall::{Wall, inside_outline};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

use crate::error::codes;
use crate::family_project::{CommitFamily, commit};
use crate::fire_water::{against, place as put};
use crate::in_place::{empty, form, load, meters, number, profile, vertices};
use crate::structure::ensure_valid;

/// The identifier of the command that places letters.
pub const LETTERING_PLACE: &str = "archbuilder.lettering.place";
/// The identifier of the command that changes them.
pub const LETTERING_CHANGE: &str = "archbuilder.lettering.change";
/// The identifier of the command that signs the rooms.
pub const SIGN_ROOMS: &str = "archbuilder.sign.rooms";
/// The identifier of the command that writes the list of the signs.
pub const SIGN_EXPORT: &str = "archbuilder.sign.export_list";

/// The height of a capital letter in the font, over its size.
const CAPITAL: f64 = 0.714;
/// How far a curve may lie off its chord, over the size of the font.
const CHORD: f64 = 0.004;
/// The most segments of one curve.
const SEGMENTS: f64 = 12.0;
/// From one line to the next, over the height of its capitals.
const PITCH: f64 = 1.7;
/// The most characters of a text.
const MOST: usize = 100;
/// The distance in which a wall takes the letters, in meters.
const NEAR: f64 = 0.6;
/// Where a text on a wall and a sign beside a door hang, in meters.
const ON_WALL: f64 = 1.5;
/// The free space between a door and its sign, in meters.
const BESIDE: f64 = 0.12;
/// What the source of a family of letters begins with.
const SOURCE: &str = "lettering ";

type P = [f64; 2];

/// An arrow before or after the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Arrow {
    /// To the left, before the text.
    Left,
    /// To the right, after the text.
    Right,
    /// Straight on, before the text.
    Up,
    /// Down, before the text.
    Down,
}

/// What a family of letters was made from; kept as its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Lettering {
    text: String,
    /// The height of a capital letter, in meters.
    height: f64,
    /// How far the letters stand out, in meters.
    depth: f64,
    board: bool,
    arrow: Option<Arrow>,
    /// The height of the lines after the first over that of the first.
    rest: f64,
}

/// Parameters of `archbuilder.lettering.place`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceLettering {
    /// The text; `\n` begins a new line.
    #[schemars(length(min = 1, max = 100))]
    pub text: String,
    /// The middle in plan, in meters. A wall within 0.6 m takes the text on the face toward the
    /// point; else it stands free.
    pub point: P,
    /// The storey; else the storey of the selection, else the lowest storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The height of a capital letter (a bare number is meters); 0.3 m when absent.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// How far the letters stand out (a bare number is meters); a tenth of their height when
    /// absent.
    #[serde(default)]
    pub depth: Option<QuantityParam>,
    /// Whether they stand on a board.
    #[serde(default)]
    pub board: bool,
    /// An arrow beside the text.
    #[serde(default)]
    pub arrow: Option<Arrow>,
    /// The lower edge above the storey's level (a bare number is meters); 1.5 m on a wall and 0
    /// for a free text when absent.
    #[serde(default)]
    pub offset: Option<QuantityParam>,
    /// The direction in which a free text reads, in degrees from the x axis.
    #[serde(default)]
    pub angle: f64,
}

/// Parameters of `archbuilder.lettering.change`. What is left out stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ChangeLettering {
    /// The letters; else the selected ones.
    pub component: Option<IdParam>,
    /// The new text.
    #[schemars(length(min = 1, max = 100))]
    pub text: Option<String>,
    /// The new height of a capital letter (a bare number is meters).
    pub height: Option<QuantityParam>,
    /// How far the letters stand out (a bare number is meters).
    pub depth: Option<QuantityParam>,
    /// Whether they stand on a board.
    pub board: Option<bool>,
    /// The arrow beside it, or none.
    pub arrow: Option<ArrowChange>,
}

/// The arrow a text gets.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArrowChange {
    /// No arrow.
    None,
    /// To the left.
    Left,
    /// To the right.
    Right,
    /// Up, straight on.
    Up,
    /// Down.
    Down,
}

/// Parameters of `archbuilder.sign.export_list`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSigns {
    /// The file to write; its usual extension is `.csv`.
    pub path: String,
}

/// A text of letters and how often it stands in the building.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SignRow {
    /// The text.
    pub text: String,
    /// The height of a capital, in meters.
    pub height: f64,
    /// The width and the height of the whole, in meters.
    pub size: [f64; 2],
    /// Whether it is on a board.
    pub board: bool,
    /// Its arrow.
    pub arrow: Option<Arrow>,
    /// How many there are.
    pub count: usize,
    /// The storeys they stand on.
    pub storeys: Vec<String>,
}

/// The texts and signs of the building.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SignList {
    /// One row for each text and size.
    pub signs: Vec<SignRow>,
}

/// Parameters of `archbuilder.sign.rooms`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SignRooms {
    /// The storey; every storey when absent.
    pub storey: Option<IdParam>,
    /// The height of a digit of the number (a bare number is meters); 0.04 m when absent.
    pub height: Option<QuantityParam>,
}

/// What the commands that place letters return.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct LettersPlaced {
    /// The components.
    pub placed: Vec<IdParam>,
    /// The rooms without a door to sign.
    pub left_out: Vec<IdParam>,
}

/// Takes the outline of a glyph as closed loops of points, in units of the size of the font.
struct Pen {
    unit: f64,
    loops: Vec<Vec<P>>,
    now: Vec<P>,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> P {
        [f64::from(x) * self.unit, f64::from(y) * self.unit]
    }

    /// A curve by its control points; the first is the last point drawn.
    fn curve(&mut self, controls: &[P]) {
        let Some(from) = self.now.last().copied() else {
            return;
        };
        let mut all = vec![from];
        all.extend_from_slice(controls);
        let bend = all.windows(3).map(|w| {
            let second = [0, 1].map(|i| w[0][i] - 2.0 * w[1][i] + w[2][i]);
            second[0].hypot(second[1])
        });
        let count = (bend.fold(0.0, f64::max) / CHORD / 2.0).sqrt().ceil();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between one and the most"
        )]
        let count = count.clamp(1.0, SEGMENTS) as u32;
        for k in 1..=count {
            let t = f64::from(k) / f64::from(count);
            // De Casteljau.
            let mut row = all.clone();
            while row.len() > 1 {
                row = row
                    .windows(2)
                    .map(|w| [0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t))
                    .collect();
            }
            self.now.extend(row);
        }
    }

    fn finish(&mut self) {
        let mut points = std::mem::take(&mut self.now);
        let same = |a: &P, b: &P| (a[0] - b[0]).hypot(a[1] - b[1]) < CHORD / 8.0;
        points.dedup_by(|a, b| same(a, b));
        while points.len() > 1
            && points
                .first()
                .zip(points.last())
                .is_some_and(|(a, b)| same(a, b))
        {
            points.pop();
        }
        if points.len() >= 3 {
            self.loops.push(points);
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.now.push(self.at(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.now.push(self.at(x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.curve(&[self.at(cx, cy), self.at(x, y)]);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.curve(&[self.at(ax, ay), self.at(bx, by), self.at(x, y)]);
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// A line of text as loops in units of the size of the font, with its width.
fn line(text: &str) -> Result<(Vec<Vec<P>>, f64)> {
    let bytes = arc_draft::fonts::bundled_outline();
    let failed = |_| Error::new(codes::KIND_MISMATCH);
    let font = FontRef::from_index(&bytes.data, bytes.index).map_err(failed)?;
    let (size, location) = (Size::unscaled(), LocationRef::default());
    let metrics = font.glyph_metrics(size, location);
    let unit = 1.0 / f64::from(font.metrics(size, location).units_per_em.max(1));
    let (map, outlines) = (font.charmap(), font.outline_glyphs());
    let (mut out, mut at) = (Vec::new(), 0.0);
    for c in text.chars() {
        let glyph = map
            .map(c)
            .ok_or_else(|| Error::new(codes::LETTER_UNKNOWN).with_arg("letter", c.to_string()))?;
        let mut pen = Pen {
            unit,
            loops: Vec::new(),
            now: Vec::new(),
        };
        if let Some(outline) = outlines.get(glyph) {
            outline
                .draw(DrawSettings::unhinted(size, location), &mut pen)
                .map_err(|_| Error::new(codes::KIND_MISMATCH))?;
            pen.finish();
        }
        for points in pen.loops {
            out.push(points.into_iter().map(|p| [p[0] + at, p[1]]).collect());
        }
        at += f64::from(metrics.advance_width(glyph).unwrap_or(0.0)) * unit;
    }
    Ok((out, at))
}

/// How far the hole in a letter is cut past its faces, and how far behind the letters their board
/// stands so that it is not cut, in meters.
const PAST: f64 = 0.0002;
const GAP: f64 = 2.0 * PAST;

/// The arrow in a square of the side one, pointing right.
const ARROW: [P; 7] = [
    [0.0, 0.4],
    [0.55, 0.4],
    [0.55, 0.12],
    [1.0, 0.5],
    [0.55, 0.88],
    [0.55, 0.6],
    [0.0, 0.6],
];

/// The loops of a text in meters from its lower left corner, with its size.
fn letters(of: &Lettering) -> Result<(Vec<Vec<P>>, P)> {
    let mut lines = Vec::new();
    for (k, text) in of.text.lines().enumerate() {
        let tall = if k == 0 {
            of.height
        } else {
            of.height * of.rest
        };
        let (loops, wide) = line(text.trim_end())?;
        lines.push((loops, wide * tall / CAPITAL, tall));
    }
    let wide = lines.iter().map(|l| l.1).fold(0.0, f64::max);
    let last = lines.len().saturating_sub(1);
    // The capitals of the last line stand on the lower edge.
    let gaps = lines.iter().skip(1).map(|l| l.2 * PITCH).sum::<f64>();
    let high = gaps + lines.first().map_or(0.0, |l| l.2);
    let room = match of.arrow {
        Some(_) => high.min(of.height * 2.0),
        None => 0.0,
    };
    let gap = if room > 0.0 { of.height * 0.6 } else { 0.0 };
    let before = if of.arrow == Some(Arrow::Right) {
        0.0
    } else {
        room + gap
    };
    let mut out = Vec::new();
    let mut base = high;
    for (k, (loops, long, tall)) in lines.into_iter().enumerate() {
        base = if k == 0 {
            base - tall
        } else {
            base - tall * PITCH
        };
        let base = if k == last { 0.0 } else { base };
        // Lines beside an arrow begin together; else they are centered.
        let from = before + if room > 0.0 { 0.0 } else { (wide - long) / 2.0 };
        let size = tall / CAPITAL;
        out.extend(loops.into_iter().map(|l| {
            l.into_iter()
                .map(|p| [from + p[0] * size, base + p[1] * size])
                .collect::<Vec<P>>()
        }));
    }
    if let Some(arrow) = of.arrow {
        let left = if arrow == Arrow::Right {
            wide + gap
        } else {
            0.0
        };
        out.push(
            ARROW
                .iter()
                .map(|[x, y]| {
                    let [x, y] = match arrow {
                        Arrow::Right => [*x, *y],
                        Arrow::Left => [1.0 - x, *y],
                        Arrow::Up => [*y, *x],
                        Arrow::Down => [*y, 1.0 - x],
                    };
                    [left + x * room, (high - room) / 2.0 + y * room]
                })
                .collect(),
        );
    }
    Ok((out, [wide + room + gap, high]))
}

impl Lettering {
    fn checked(self) -> Result<Self> {
        let count = self.text.chars().count();
        let fits = count <= MOST
            && !self.text.trim().is_empty()
            && (0.01..=20.0).contains(&self.height)
            && (0.0005..=10.0).contains(&self.depth);
        if fits {
            Ok(self)
        } else {
            Err(Error::new(PARAMS_INVALID))
        }
    }

    /// The space around the text on its board.
    fn margin(&self) -> f64 {
        if self.board { self.height * 0.6 } else { 0.0 }
    }

    /// The thickness of the board.
    fn board_depth(&self) -> f64 {
        if self.board {
            (self.height * 0.15).clamp(0.003, 0.05)
        } else {
            0.0
        }
    }

    /// Fills the shape of `def`: the letters from the front to their depth and the board behind
    /// them. Gives its width, depth and height.
    fn shape(&self, def: &mut Definition) -> Result<[f64; 3]> {
        let (loops, [wide, high]) = letters(self)?;
        let margin = self.margin();
        let (depth, thick) = (self.depth, self.board_depth());
        def.header.source = format!(
            "{SOURCE}{}",
            serde_json::to_string(self).map_err(|_| Error::new(PARAMS_INVALID))?
        );
        def.profiles.clear();
        def.forms.clear();
        def.planes.clear();
        // The first coordinate of a plane across the depth goes up.
        let stand = |points: &[P]| -> Vec<Vertex> {
            let up = points.iter().map(|p| [p[1] + margin, p[0] + margin]);
            let mut up: Vec<P> = up.collect();
            if archbuilder_model::floor::signed_area(&up) < 0.0 {
                up.reverse();
            }
            vertices(up, None)
        };
        let mut plane = |key: &str, offset: f64| {
            def.planes.push(PlaneDef {
                key: key.to_owned(),
                name: key.to_owned(),
                axis: Axis::Y,
                offset: number(offset),
                role: PlaneRole::None,
                strong: false,
            });
        };
        plane("before", -PAST);
        if self.board {
            plane("back", depth + GAP);
        }
        let mut add = |k: usize, points: &[P], kind, from: &str, depth: f64, slot: &str| {
            let outline = format!("outline{k}");
            def.profiles.push(ProfileDef {
                vertices: stand(points),
                ..profile(outline.clone(), Axis::Y, Vec::new())
            });
            def.forms.push(FormDef {
                kind,
                depth: Some(number(depth)),
                material: slot.to_owned(),
                ..form(format!("body{k}"), outline, from)
            });
        };
        let front = origin_key(Axis::Y);
        for (k, points) in loops.iter().enumerate() {
            let within = |l: &Vec<P>| points.first().is_some_and(|p| inside_outline(l, *p));
            let around = loops
                .iter()
                .enumerate()
                .filter(|(j, l)| *j != k && within(l));
            let kind = if around.count() % 2 == 1 {
                FormKind::Void
            } else {
                FormKind::Solid
            };
            let (from, deep) = if kind == FormKind::Void {
                ("before", depth + 2.0 * PAST)
            } else {
                (front, depth)
            };
            add(k + 1, points, kind, from, deep, "Metal");
        }
        if self.board {
            let [a, b, c, d] = [-margin, wide + margin, -margin, high + margin];
            let board = [[a, c], [b, c], [b, d], [a, d]];
            add(
                loops.len() + 1,
                &board,
                FormKind::Solid,
                "back",
                thick,
                "Board",
            );
        }
        if def.profiles.len() > limits::PROFILES {
            return Err(Error::new(PARAMS_INVALID));
        }
        Ok([
            wide + 2.0 * margin,
            depth + if self.board { GAP + thick } else { 0.0 },
            high + 2.0 * margin,
        ])
    }

    /// What the family of a component of letters was made from.
    fn of(family: &Loaded) -> Option<Self> {
        let def = family.definition().ok()?;
        serde_json::from_str(def.header.source.strip_prefix(SOURCE)?).ok()
    }

    /// Loads its family; the family of the same letters is used again.
    fn load(&self, ctx: &mut Context<'_>) -> Result<(ObjectId, [f64; 3])> {
        let name = self.text.lines().collect::<Vec<_>>().join(" ");
        let taken = families(ctx.snapshot());
        let name = (1..=u32::MAX)
            .map(|n| {
                if n == 1 {
                    name.clone()
                } else {
                    format!("{name} {n}")
                }
            })
            .find(|n| taken.iter().all(|f| f.name != *n));
        let mut def = empty(ctx, None, name)?;
        let size = self.shape(&mut def)?;
        Ok((load(ctx, &def)?.1, size))
    }
}

/// The face of the wall near `p`: the point on it and the direction out of the wall.
pub(crate) fn face(snapshot: &Snapshot, storey: ObjectId, p: P) -> Option<(P, P)> {
    let of_storey = spatial::children(snapshot, WALL, storey);
    let walls = of_storey.iter().filter_map(|o| Wall::of(snapshot, o));
    let near = walls.filter_map(|w| {
        let (q, along, _) = w.nearest(p);
        let t = w.tangent_at(along);
        let across = (p[0] - q[0]) * -t[1] + (p[1] - q[1]) * t[0];
        // Past its ends a wall takes nothing.
        let past = (p[0] - q[0]) * t[0] + (p[1] - q[1]) * t[1];
        let (low, high) = w.extent();
        let (out, side) = if across > f64::midpoint(low, high) {
            (high, 1.0)
        } else {
            (low, -1.0)
        };
        let away = (across - out) * side;
        let normal = [-t[1] * side, t[0] * side];
        let at = [q[0] - t[1] * out, q[1] + t[0] * out];
        (away < NEAR && past.abs() < 1.0e-6).then_some((away.abs(), at, normal))
    });
    let best = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some((best.1, best.2))
}

fn place(ctx: &mut Context<'_>, p: PlaceLettering) -> Result<LettersPlaced> {
    let storey = crate::wall::storey_for(ctx, p.storey)?.id;
    let height = meters(ctx, p.height.as_ref(), 0.3)?;
    let of = Lettering {
        text: p.text.replace("\\n", "\n"),
        height,
        depth: meters(ctx, p.depth.as_ref(), height / 10.0)?,
        board: p.board,
        arrow: p.arrow,
        rest: 1.0,
    }
    .checked()?;
    if !(p.angle.is_finite() && p.point.iter().all(|v| v.is_finite())) {
        return Err(Error::new(PARAMS_INVALID));
    }
    let on = face(ctx.snapshot(), storey, p.point);
    let usual = if on.is_some() { ON_WALL } else { 0.0 };
    let offset = meters(ctx, p.offset.as_ref(), usual)?;
    let (kind, [w, d, _]) = of.load(ctx)?;
    let (middle, turn) = match on {
        Some((at, out)) => against(at, out, d),
        None => (p.point, p.angle.to_radians()),
    };
    let id = put(
        ctx,
        storey,
        kind,
        (middle, turn, offset),
        [w, d],
        BTreeMap::new(),
    )?;
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![id]);
    Ok(LettersPlaced {
        placed: vec![IdParam(id)],
        left_out: Vec::new(),
    })
}

fn change(ctx: &mut Context<'_>, p: ChangeLettering) -> Result<LettersPlaced> {
    let snapshot = ctx.snapshot().clone();
    let ids: Vec<ObjectId> = match p.component {
        Some(IdParam(id)) => vec![id],
        None => ctx.selection().to_vec(),
    };
    let found = ids.iter().find_map(|id| {
        let component = Component::of(&*spatial::get(&snapshot, *id)?)?;
        let ty = FamilyType::of(&*spatial::get(&snapshot, component.family_type)?)?;
        let family = Loaded::of(&*spatial::get(&snapshot, ty.family)?)?;
        let of = Lettering::of(&family)?;
        Some((component, family, of))
    });
    let (component, family, old) = found.ok_or_else(|| Error::new(codes::NO_LETTERS))?;
    let height = meters(ctx, p.height.as_ref(), old.height)?;
    let new = Lettering {
        text: p
            .text
            .map_or_else(|| old.text.clone(), |t| t.replace("\\n", "\n")),
        height,
        // They keep their proportion unless it is given.
        depth: meters(ctx, p.depth.as_ref(), old.depth * height / old.height)?,
        board: p.board.unwrap_or(old.board),
        arrow: p.arrow.map_or(old.arrow, |a| match a {
            ArrowChange::None => None,
            ArrowChange::Left => Some(Arrow::Left),
            ArrowChange::Right => Some(Arrow::Right),
            ArrowChange::Up => Some(Arrow::Up),
            ArrowChange::Down => Some(Arrow::Down),
        }),
        ..old.clone()
    }
    .checked()?;
    let mut def = family.definition()?.as_ref().clone();
    let [was, was_deep, _] = old.shape(&mut def)?;
    let [now, now_deep, _] = new.shape(&mut def)?;
    commit(
        ctx,
        CommitFamily {
            family: Some(family.record.to_string()),
            text: def.to_text()?,
            mapping: BTreeMap::new(),
            preview: false,
        },
    )?;
    // The middle of the text and its back stay where they were.
    let all = archbuilder_model::family::loaded::components_of(&snapshot, family.record);
    for c in all {
        let (s, co) = c.rotation.sin_cos();
        let by = [(was - now) / 2.0, was_deep - now_deep];
        let by = if c.mirror { [-by[0], by[1]] } else { by };
        let to = [
            c.origin[0] + co * by[0] - s * by[1],
            c.origin[1] + s * by[0] + co * by[1],
        ];
        for (field, v) in ["x", "y"].into_iter().zip(to) {
            ctx.txn()?
                .modify(c.id, FieldPath::new(field), Some(types::length(v)))?;
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(vec![component.id]);
    Ok(LettersPlaced {
        placed: vec![IdParam(component.id)],
        left_out: Vec::new(),
    })
}

/// A door of a room: its wall, the opening, and on which side of the wall the room lies.
struct Way {
    other: Option<ObjectId>,
    wall: Wall,
    item: Insert,
    /// Whether the room lies on the exterior side of the wall.
    outside: bool,
}

fn sign(ctx: &mut Context<'_>, p: SignRooms) -> Result<LettersPlaced> {
    let snapshot = ctx.snapshot().clone();
    let height = meters(ctx, p.height.as_ref(), 0.04)?;
    let storeys: Vec<ObjectId> = match p.storey {
        Some(IdParam(id)) => vec![id],
        None => spatial::objects(&snapshot, types::STOREY)
            .iter()
            .map(|o| o.id)
            .collect(),
    };
    let mut out = LettersPlaced::default();
    for storey in storeys {
        let ways = ways(&snapshot, storey);
        let doors = |id: ObjectId| ways.get(&id).map_or(0, Vec::len);
        let rooms = room::of_storey(&snapshot, storey);
        let area = |id: ObjectId| {
            let room = rooms.iter().find(|r| r.id == id);
            room.and_then(room::Entry::area).unwrap_or(0.0)
        };
        for room in &rooms {
            // People come from the room with more doors, else from the larger one, else from
            // outside.
            let rank = |w: &&Way| {
                w.other.map_or((0, 0.0), |o| {
                    let comes = (doors(o), area(o)) > (doors(room.id), area(room.id));
                    if comes { (2, 0.0) } else { (1, 0.0) }
                })
            };
            let best = ways
                .get(&room.id)
                .and_then(|w| w.iter().max_by_key(|w| rank(w).0))
                .filter(|w| rank(w).0 != 1);
            let Some(way) = best else {
                out.left_out.push(IdParam(room.id));
                continue;
            };
            let text = [
                room.room.number.as_deref().unwrap_or("").trim(),
                room.room.name.trim(),
            ];
            let text: Vec<&str> = text.into_iter().filter(|t| !t.is_empty()).collect();
            let of = Lettering {
                text: text.join("\n").chars().take(MOST).collect(),
                height,
                depth: (height / 20.0).max(0.001),
                board: true,
                arrow: None,
                rest: 0.5,
            };
            let Ok(of) = of.checked() else {
                out.left_out.push(IdParam(room.id));
                continue;
            };
            let (kind, [w, d, h]) = of.load(ctx)?;
            // Beside the latch, or beside the hinge where the wall ends there.
            let away = way.item.width / 2.0 + BESIDE + w / 2.0;
            let latch = -way.item.hinge_direction();
            let fits = |at: &f64| *at > w / 2.0 && *at < way.wall.length() - w / 2.0;
            let along = [latch, -latch]
                .map(|side| way.item.distance + side * away)
                .into_iter()
                .find(fits);
            let Some(along) = along else {
                out.left_out.push(IdParam(room.id));
                continue;
            };
            let (q, t) = (way.wall.point_at(along), way.wall.tangent_at(along));
            let (low, high) = way.wall.extent();
            // On the side people come from.
            let (off, side) = if way.outside {
                (low, -1.0)
            } else {
                (high, 1.0)
            };
            let at = [q[0] - t[1] * off, q[1] + t[0] * off];
            let (middle, turn) = against(at, [-t[1] * side, t[0] * side], d);
            let base = ON_WALL - h / 2.0;
            let id = put(
                ctx,
                storey,
                kind,
                (middle, turn, base),
                [w, d],
                BTreeMap::new(),
            )?;
            out.placed.push(IdParam(id));
        }
    }
    ensure_valid(ctx)?;
    ctx.set_selection_after(out.placed.iter().map(|p| p.0).collect());
    Ok(out)
}

/// The doors of each room of a storey.
fn ways(snapshot: &Snapshot, storey: ObjectId) -> BTreeMap<ObjectId, Vec<Way>> {
    let mut out: BTreeMap<ObjectId, Vec<Way>> = BTreeMap::new();
    for host in spatial::children(snapshot, WALL, storey) {
        let Some(wall) = Wall::of(snapshot, &host) else {
            continue;
        };
        for (object, item) in insert::hosted(snapshot, host.id) {
            if item.kind != insert::Kind::Door {
                continue;
            }
            let Some(relation) = insert::relation(snapshot, &object) else {
                continue;
            };
            let toward = item.facing == insert::Facing::Exterior;
            let sides = [
                (relation.to, relation.from, toward),
                (relation.from, relation.to, !toward),
            ];
            for (room, other, outside) in sides {
                let Some(room) = room else { continue };
                out.entry(room).or_default().push(Way {
                    other,
                    wall,
                    item,
                    outside,
                });
            }
        }
    }
    out
}

/// The texts and signs of the building, by text.
#[must_use]
pub fn signs(snapshot: &Snapshot) -> Vec<SignRow> {
    let mut out: Vec<SignRow> = Vec::new();
    for family in families(snapshot) {
        let Some(of) = Lettering::of(&family) else {
            continue;
        };
        let components = archbuilder_model::family::loaded::components_of(snapshot, family.record);
        let Ok((_, [wide, high])) = letters(&of) else {
            continue;
        };
        let size = [wide, high].map(|v| v + 2.0 * of.margin());
        for c in components {
            let storey = c
                .storey
                .and_then(|id| spatial::get(snapshot, id))
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                .unwrap_or_default();
            // A sign is written as one line.
            let text = of.text.lines().collect::<Vec<_>>().join(" ");
            let same = out.iter_mut().find(|r| {
                r.text == text
                    && r.height.to_bits() == of.height.to_bits()
                    && (r.board, r.arrow) == (of.board, of.arrow)
            });
            let row = if let Some(row) = same {
                row
            } else {
                out.push(SignRow {
                    text,
                    height: of.height,
                    size,
                    board: of.board,
                    arrow: of.arrow,
                    count: 0,
                    storeys: Vec::new(),
                });
                let Some(row) = out.last_mut() else { continue };
                row
            };
            row.count += 1;
            if !row.storeys.contains(&storey) {
                row.storeys.push(storey);
            }
        }
    }
    out.sort_by(|a, b| a.text.cmp(&b.text).then(a.height.total_cmp(&b.height)));
    out
}

/// The table of the signs, its sizes in millimeters.
fn table(signs: &[SignRow], turkish: bool) -> String {
    use crate::loads::quoted;
    // The mark tells spreadsheets that the text is Unicode.
    let mut out = String::from("\u{feff}");
    out.push_str(if turkish {
        "Yazı;Harf yüksekliği;Genişlik;Yükseklik;Pano;Ok;Adet;Katlar\n"
    } else {
        "Text;Letter height;Width;Height;Board;Arrow;Count;Storeys\n"
    });
    let pick = |en, tr| if turkish { tr } else { en };
    for s in signs {
        let [letter, wide, high] = [s.height, s.size[0], s.size[1]].map(|v| (v * 1000.0).round());
        let arrow = match s.arrow {
            None => "",
            Some(Arrow::Left) => pick("left", "sola"),
            Some(Arrow::Right) => pick("right", "sağa"),
            Some(Arrow::Up) => pick("straight on", "düz"),
            Some(Arrow::Down) => pick("down", "aşağı"),
        };
        let board = if s.board { pick("yes", "var") } else { "" };
        let _ = writeln!(
            out,
            "{};{letter};{wide};{high};{board};{arrow};{};{}",
            quoted(&s.text),
            s.count,
            quoted(&s.storeys.join(", ")),
        );
    }
    out
}

struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-lettering-place-label",
    };
    let description = Msg {
        message_id: "ab-cmd-lettering-place-description",
    };
    registry.register(CommandSpec::new(
        LETTERING_PLACE,
        label.message_id,
        description.message_id,
        place,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-lettering-change-label",
    };
    let description = Msg {
        message_id: "ab-cmd-lettering-change-description",
    };
    registry.register(CommandSpec::new(
        LETTERING_CHANGE,
        label.message_id,
        description.message_id,
        change,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-sign-rooms-label",
    };
    let description = Msg {
        message_id: "ab-cmd-sign-rooms-description",
    };
    registry.register(CommandSpec::new(
        SIGN_ROOMS,
        label.message_id,
        description.message_id,
        sign,
    ))?;
    let label = Msg {
        message_id: "ab-cmd-sign-export-list-label",
    };
    let description = Msg {
        message_id: "ab-cmd-sign-export-list-description",
    };
    registry.register(
        CommandSpec::new(
            SIGN_EXPORT,
            label.message_id,
            description.message_id,
            |ctx: &mut Context<'_>, p: ExportSigns| {
                let signs = signs(ctx.snapshot());
                if signs.is_empty() {
                    return Err(Error::new(codes::NO_LETTERS));
                }
                let text = table(&signs, crate::in_place::turkish(ctx));
                crate::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
                Ok(SignList { signs })
            },
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}
