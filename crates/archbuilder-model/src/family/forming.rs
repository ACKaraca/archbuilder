//! Forming a definition by hand: outlines drawn on any plane become forms, and the forms are
//! pulled, turned, copied, joined and cut. Every step is a function of a [`Definition`] that
//! leaves it valid or untouched, so that an editing session keeps nothing but definitions, and a
//! program makes the same bodies as a person.

use arc_base::math::Vector3;
use arc_base::{Error, Result};

use super::def::{
    Axis, Definition, FormDef, FormFrame, FormKind, ProfileDef, Vertex, Visibility, limits,
    origin_key,
};
use super::eval::{Outline, Reading};
use crate::error::codes;
use crate::expr::{DataType, Evaluated, Stored};

type P = [f64; 2];
type P3 = [f64; 3];

/// The most copies an array makes at once.
pub const MAX_COPIES: usize = 200;

/// Outlines drawn on a plane: `frame` is the plane with its two directions, its z axis the way
/// out of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawing {
    /// The plane.
    pub frame: FormFrame,
    /// The outlines in the coordinates of the plane. A closed one inside another is a hole in it.
    pub loops: Vec<Outline>,
}

/// What a drawing becomes.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// It is drawn out along the plane's z axis.
    Extrusion {
        /// Where it begins, from the plane.
        start: f64,
        /// Where it ends, from the plane.
        end: f64,
        /// The size of the far end against the drawing.
        taper: f64,
        /// The angle the far end is turned by.
        twist: f64,
    },
    /// It goes over into another outline.
    Blend {
        /// The other outline, in the coordinates of the plane.
        top: Outline,
        /// Where it begins.
        start: f64,
        /// Where it ends.
        end: f64,
        /// The angle the far end is turned by.
        twist: f64,
    },
    /// It is turned about a line of the plane.
    Revolve {
        /// Two points of the line.
        axis: [P; 2],
        /// The angle it begins at.
        from: f64,
        /// The angle it goes over; once around from a full turn on.
        angle: f64,
    },
    /// Its one outline is the path a section is carried along. The first coordinate of the section
    /// goes to the right of the path and the second out of the plane.
    Sweep {
        /// The section, with its holes.
        section: Vec<Outline>,
        /// The section at the end of an open path.
        end: Option<Outline>,
        /// How far the path climbs out of the plane.
        rise: f64,
    },
}

/// A number of a form that can be pulled or typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dial {
    /// Where an extrusion begins.
    Start,
    /// Where an extrusion ends.
    End,
    /// The size of its far end.
    Taper,
    /// The twist of its far end.
    Twist,
    /// The angle a turned form begins at.
    From,
    /// The angle a turned form goes over.
    Angle,
    /// How far a path climbs.
    Rise,
}

impl Dial {
    /// What the number measures.
    #[must_use]
    pub const fn data(self) -> DataType {
        match self {
            Self::Start | Self::End | Self::Rise => DataType::Length,
            Self::Taper => DataType::Number,
            Self::Twist | Self::From | Self::Angle => DataType::Angle,
        }
    }
}

fn refused(form: &str, reason: &str) -> Error {
    Error::new(codes::FAMILY_FORM)
        .with_arg("form", form)
        .with_arg("reason", reason)
}

fn number(v: f64) -> Stored {
    Stored::Literal(Evaluated::Number(v))
}

fn some(v: f64) -> Option<Stored> {
    (v != 0.0).then(|| number(v))
}

fn vector(v: P3) -> Vector3 {
    Vector3::new(v[0], v[1], v[2])
}

fn list(v: Vector3) -> P3 {
    [v.x, v.y, v.z]
}

/// The first of `base1`, `base2`, ... that no profile and no form has.
fn free(def: &Definition, base: &str) -> String {
    let taken =
        |k: &str| def.profiles.iter().any(|p| p.key == k) || def.forms.iter().any(|f| f.key == k);
    (1..=u32::MAX)
        .map(|n| format!("{base}{n}"))
        .find(|k| !taken(k))
        .unwrap_or_else(|| base.to_owned())
}

/// `outline` with a corner in the middle of an arc of it while it has less than three: a circle
/// of two arcs, or an arc and its chord.
fn cornered(outline: &Outline) -> Outline {
    let mut out = outline.clone();
    while !out.open && out.points.len() == 2 {
        let Some(k) = out.bulges.iter().position(|b| *b != 0.0) else {
            break;
        };
        let (a, b, bulge) = (out.points[k], out.points[1 - k], out.bulges[k]);
        let half = bulge / 2.0;
        let middle = [
            f64::midpoint(a[0], b[0]) + (b[1] - a[1]) * half,
            f64::midpoint(a[1], b[1]) - (b[0] - a[0]) * half,
        ];
        let part = bulge / (1.0 + bulge.hypot(1.0));
        out.points.insert(k + 1, middle);
        out.bulges[k] = part;
        out.bulges.insert(k + 1, part);
    }
    out
}

/// Adds the profile of `outline`; its key.
fn profile(def: &mut Definition, base: &str, outline: &Outline, axis: Axis) -> Result<String> {
    let outline = &cornered(outline);
    let far = crate::types::COORDINATE_RANGE.1;
    let fine = outline.points.iter().flatten().chain(&outline.bulges);
    if outline.points.len() > limits::VERTICES
        || fine.clone().any(|v| !v.is_finite() || v.abs() > far)
    {
        return Err(refused(base, "outline"));
    }
    let key = free(def, base);
    let bulge = |k: usize| outline.bulges.get(k).copied().unwrap_or(0.0);
    def.profiles.push(ProfileDef {
        key: key.clone(),
        axis,
        open: outline.open,
        vertices: outline
            .points
            .iter()
            .enumerate()
            .map(|(k, [u, v])| Vertex {
                du: Some(number(*u)),
                dv: Some(number(*v)),
                bulge: some(bulge(k)),
                ..Vertex::default()
            })
            .collect(),
    });
    Ok(key)
}

/// The closed `loops` as bodies: each outline with the holes directly inside of it.
fn nested(loops: &[Outline]) -> Vec<(usize, Vec<usize>)> {
    let flat: Vec<Vec<P>> = loops.iter().map(Outline::flat).collect();
    let within = |a: usize, b: usize| {
        a != b
            && flat[a]
                .first()
                .is_some_and(|p| crate::wall::inside_outline(&flat[b], *p))
    };
    let depth: Vec<usize> = (0..loops.len())
        .map(|k| (0..loops.len()).filter(|j| within(k, *j)).count())
        .collect();
    (0..loops.len())
        .filter(|k| depth[*k].is_multiple_of(2))
        .map(|k| {
            let holes = (0..loops.len()).filter(|j| depth[*j] == depth[k] + 1 && within(*j, k));
            (k, holes.collect())
        })
        .collect()
}

/// `outline` with each corner taken through `to`; `flips` when that turns left into right.
fn mapped(outline: &Outline, flips: bool, to: impl Fn(P) -> P) -> Outline {
    Outline {
        points: outline.points.iter().map(|p| to(*p)).collect(),
        bulges: outline
            .bulges
            .iter()
            .map(|b| if flips { -b } else { *b })
            .collect(),
        open: outline.open,
    }
}

/// Adds what `shape` makes of `drawing` as solids or voids of `material`; the keys of the forms.
/// Outlines beside each other become a form each.
///
/// # Errors
/// `ab.family.form_failed` with what is wrong; `def` is then as it was.
pub fn add(
    def: &mut Definition,
    drawing: &Drawing,
    shape: &Shape,
    kind: FormKind,
    material: &str,
) -> Result<Vec<String>> {
    let mut new = def.clone();
    let keys = added(&mut new, drawing, shape, kind, material)?;
    accept(def, new)?;
    Ok(keys)
}

/// Takes `new` over when it is a definition with bodies that can be made.
fn accept(def: &mut Definition, new: Definition) -> Result<()> {
    new.validate()?;
    check(&new)?;
    *def = new;
    Ok(())
}

/// Whether every form of `def` can be made, each by itself, so that a void that takes a body away
/// can still be put right.
///
/// # Errors
/// `ab.family.form_failed` naming the first form that cannot.
pub fn check(def: &Definition) -> Result<()> {
    super::eval::bodies(def).map(|_| ())
}

#[allow(clippy::too_many_lines, reason = "one arm per shape")]
fn added(
    def: &mut Definition,
    drawing: &Drawing,
    shape: &Shape,
    kind: FormKind,
    material: &str,
) -> Result<Vec<String>> {
    if !drawing.frame.valid() {
        return Err(refused("body", "frame"));
    }
    let base = if kind == FormKind::Void {
        "void"
    } else {
        "body"
    };
    let form = |def: &Definition, profile: String| FormDef {
        key: free(def, base),
        kind,
        profile,
        from: origin_key(Axis::Z).to_owned(),
        material: material.to_owned(),
        visibility: Visibility::default(),
        frame: Some(drawing.frame),
        ..FormDef::default()
    };
    if let Shape::Sweep { section, end, rise } = shape {
        let [path] = drawing.loops.as_slice() else {
            return Err(refused(base, "path"));
        };
        let bodies = nested(section);
        if bodies.is_empty() || section.iter().any(|s| s.open) {
            return Err(refused(base, "section"));
        }
        let mut keys = Vec::new();
        for (outer, holes) in bodies {
            let path = profile(def, "path", path, Axis::Z)?;
            // A plane across the x axis has the right of the path first and then up.
            let own = profile(def, "section", &section[outer], Axis::X)?;
            let holes = holes
                .into_iter()
                .map(|h| profile(def, "section", &section[h], Axis::X))
                .collect::<Result<_>>()?;
            let end_profile = end
                .as_ref()
                .map(|e| profile(def, "section", e, Axis::X))
                .transpose()?;
            let one = FormDef {
                path: Some(path),
                holes,
                end_profile,
                rise: some(*rise),
                ..form(def, own)
            };
            keys.push(one.key.clone());
            def.forms.push(one);
        }
        return Ok(keys);
    }
    if drawing.loops.iter().any(|l| l.open) || drawing.loops.is_empty() {
        return Err(refused(base, "open"));
    }
    let mut keys = Vec::new();
    for (outer, holes) in nested(&drawing.loops) {
        let mut outlines: Vec<Outline> = std::iter::once(outer)
            .chain(holes)
            .map(|k| drawing.loops[k].clone())
            .collect();
        let mut frame = drawing.frame;
        let mut across = Axis::Z;
        if let Shape::Revolve { axis, .. } = shape {
            let (turned, loops) =
                about(&drawing.frame, *axis, &outlines).ok_or_else(|| refused(base, "axis"))?;
            (frame, outlines, across) = (turned, loops, Axis::Y);
        }
        let mut names = outlines
            .iter()
            .map(|o| profile(def, "outline", o, across))
            .collect::<Result<Vec<_>>>()?;
        let own = names.remove(0);
        let plain = FormDef {
            holes: names,
            frame: Some(frame),
            from: origin_key(across).to_owned(),
            ..form(def, own)
        };
        let one = match shape {
            Shape::Extrusion {
                start,
                end,
                taper,
                twist,
            } => FormDef {
                start: some(*start),
                depth: Some(number(end - start)),
                taper: (*taper != 1.0).then(|| number(*taper)),
                twist: some(*twist),
                ..plain
            },
            Shape::Blend {
                top,
                start,
                end,
                twist,
            } => FormDef {
                end_profile: Some(profile(def, "outline", top, across)?),
                start: some(*start),
                depth: Some(number(end - start)),
                twist: some(*twist),
                ..plain
            },
            Shape::Revolve { from, angle, .. } => FormDef {
                turned: true,
                angle_from: some(*from),
                angle: (angle.abs() < std::f64::consts::TAU).then(|| number(*angle)),
                ..plain
            },
            Shape::Sweep { .. } => plain,
        };
        keys.push(one.key.clone());
        def.forms.push(one);
    }
    Ok(keys)
}

/// The frame whose z axis is the line `axis` of the plane `frame` and whose x axis goes to where
/// the outlines lie, and the outlines in the coordinates of its plane across y (up, out). `None`
/// for a line without a direction.
fn about(frame: &FormFrame, axis: [P; 2], loops: &[Outline]) -> Option<(FormFrame, Vec<Outline>)> {
    let [a, b] = axis;
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length.is_nan() || length < 1.0e-6 {
        return None;
    }
    let up = [d[0] / length, d[1] / length];
    // Out is the side of the line on which the outlines reach further.
    let right = [up[1], -up[0]];
    let to = |way: P, p: &P| (p[0] - a[0]) * way[0] + (p[1] - a[1]) * way[1];
    let reach = loops
        .iter()
        .flat_map(Outline::flat)
        .map(|p| to(right, &p))
        .max_by(|x, y| x.abs().total_cmp(&y.abs()))?;
    let out = if reach < 0.0 {
        [-right[0], -right[1]]
    } else {
        right
    };
    let line = |way: P| [0, 1, 2].map(|k| frame.x[k] * way[0] + frame.y[k] * way[1]);
    let (x, z) = (line(out), line(up));
    let turned = FormFrame {
        at: frame.point([a[0], a[1], 0.0]),
        x,
        y: list(vector(z).cross(&vector(x))),
        z,
    };
    // Out and up go around one way, up and out the other.
    let flips = up[0] * out[1] - up[1] * out[0] < 0.0;
    let loops = loops
        .iter()
        .map(|l| mapped(l, flips, |p| [to(up, &p), to(out, &p)]))
        .collect();
    Some((turned, loops))
}

fn position(def: &Definition, key: &str) -> Result<usize> {
    def.forms
        .iter()
        .position(|f| f.key == key)
        .ok_or_else(|| refused(key, "form"))
}

fn changed(
    def: &mut Definition,
    key: &str,
    change: impl FnOnce(&mut Definition, usize) -> Result<()>,
) -> Result<()> {
    let mut new = def.clone();
    let k = position(&new, key)?;
    change(&mut new, k)?;
    accept(def, new)
}

/// The dials the form `key` has, with their numbers.
///
/// # Errors
/// `ab.family.form_failed` for a form that is not there or does not evaluate.
pub fn dials(def: &Definition, key: &str) -> Result<Vec<(Dial, f64)>> {
    let f = &def.forms[position(def, key)?];
    let mut read = Reading::of(def)?;
    let mut of = |dial: Dial, value: Option<&Stored>, or: f64| -> Result<(Dial, f64)> {
        Ok((dial, read.number(value, dial.data(), or)?))
    };
    if f.turned {
        return Ok(vec![
            of(Dial::From, f.angle_from.as_ref(), 0.0)?,
            of(Dial::Angle, f.angle.as_ref(), std::f64::consts::TAU)?,
        ]);
    }
    if f.path.is_some() {
        return Ok(vec![of(Dial::Rise, f.rise.as_ref(), 0.0)?]);
    }
    let (start, end) = extent(def, f)?;
    let mut out = vec![(Dial::Start, start), (Dial::End, end)];
    if f.end_profile.is_none() {
        out.push(of(Dial::Taper, f.taper.as_ref(), 1.0)?);
    }
    out.push(of(Dial::Twist, f.twist.as_ref(), 0.0)?);
    Ok(out)
}

/// Where the extrusion `f` begins and ends along the z axis of its frame.
fn extent(def: &Definition, f: &FormDef) -> Result<(f64, f64)> {
    let mut read = Reading::of(def)?;
    let start = read.plane(&f.from) + read.number(f.start.as_ref(), DataType::Length, 0.0)?;
    let end = match &f.to {
        Some(to) => read.plane(to),
        None => start + read.number(f.depth.as_ref(), DataType::Length, 0.0)?,
    };
    Ok((start, end))
}

/// Sets a number of the form `key`. A depth that is a parameter of the family stays one: the
/// parameter takes the number.
///
/// # Errors
/// `ab.family.form_failed` when the form does not have the number or cannot be made with it.
pub fn turn(def: &mut Definition, key: &str, dial: Dial, value: f64) -> Result<()> {
    if !value.is_finite() {
        return Err(refused(key, "value"));
    }
    if !dials(def, key)?.iter().any(|(d, _)| *d == dial) {
        return Err(refused(key, "value"));
    }
    changed(def, key, |def, k| {
        let old = def.forms[k].clone();
        let mut f = old.clone();
        match dial {
            Dial::Start | Dial::End => {
                let (start, end) = extent(def, &old)?;
                let (start, end) = if dial == Dial::Start {
                    (value, end)
                } else {
                    (start, value)
                };
                let depth = end - start;
                let from = Reading::of(def)?.plane(&f.from);
                f.start = some(start - from);
                f.to = None;
                let parameter = old.depth.as_ref().and_then(|d| match d {
                    Stored::Formula(text) => Some(text.text().trim().to_owned()),
                    Stored::Literal(_) => None,
                });
                let parameter = parameter.and_then(|name| {
                    def.parameters
                        .iter_mut()
                        .find(|p| p.key == name && depth > 0.0)
                });
                match parameter {
                    Some(p) => p.default = Some(number(depth)),
                    None => f.depth = Some(number(depth)),
                }
            }
            Dial::Taper => f.taper = (value != 1.0).then(|| number(value)),
            Dial::Twist => f.twist = some(value),
            Dial::From => f.angle_from = some(value),
            Dial::Angle => {
                f.angle = (value.abs() < std::f64::consts::TAU).then(|| number(value));
            }
            Dial::Rise => f.rise = some(value),
        }
        def.forms[k] = f;
        Ok(())
    })
}

/// Moves, turns or mirrors the forms `keys` by `motion`, which takes the family's own frame to
/// where it goes.
///
/// # Errors
/// `ab.family.form_failed` for a form that is not there or a motion that is none.
pub fn displace(def: &mut Definition, keys: &[String], motion: &FormFrame) -> Result<()> {
    if !motion.valid() {
        return Err(refused("body", "frame"));
    }
    let mut new = def.clone();
    for key in keys {
        let k = position(&new, key)?;
        let own = new.forms[k].frame.unwrap_or_default();
        new.forms[k].frame = Some(own.within(motion));
    }
    accept(def, new)
}

/// The motion by `by`.
#[must_use]
pub fn shift(by: P3) -> FormFrame {
    FormFrame {
        at: by,
        ..FormFrame::default()
    }
}

/// The turn by `angle` about the line through `at` along `way`; no motion for a way without a
/// direction.
#[must_use]
pub fn rotation(at: P3, way: P3, angle: f64) -> FormFrame {
    let length = vector(way).norm();
    if length.is_nan() || length < 1.0e-9 || !angle.is_finite() {
        return FormFrame::default();
    }
    let n = vector(way) / length;
    let (sin, cos) = angle.sin_cos();
    let turned = |v: Vector3| v * cos + n.cross(&v) * sin + n * (n.dot(&v) * (1.0 - cos));
    let p = vector(at);
    FormFrame {
        at: list(p - turned(p)),
        x: list(turned(Vector3::x())),
        y: list(turned(Vector3::y())),
        z: list(turned(Vector3::z())),
    }
}

/// The mirror across the plane through `at` with the normal `normal`; no motion for a normal
/// without a direction.
#[must_use]
pub fn mirror(at: P3, normal: P3) -> FormFrame {
    let length = vector(normal).norm();
    if length.is_nan() || length < 1.0e-9 {
        return FormFrame::default();
    }
    let n = vector(normal) / length;
    let over = |v: Vector3| v - n * (2.0 * n.dot(&v));
    FormFrame {
        at: list(n * (2.0 * n.dot(&vector(at)))),
        x: list(over(Vector3::x())),
        y: list(over(Vector3::y())),
        z: list(over(Vector3::z())),
    }
}

/// Copies the forms `keys` `count` times, each copy moved by `motion` against the one before; the
/// keys of the copies.
///
/// # Errors
/// `ab.family.form_failed` for no or too many copies and as [`displace`].
pub fn copy(
    def: &mut Definition,
    keys: &[String],
    motion: &FormFrame,
    count: usize,
) -> Result<Vec<String>> {
    if !(1..=MAX_COPIES).contains(&count) {
        return Err(refused("body", "count"));
    }
    if !motion.valid() {
        return Err(refused("body", "frame"));
    }
    // Refused before any copy is made: each one searches the definition for free names.
    if def
        .forms
        .len()
        .saturating_add(keys.len().saturating_mul(count))
        > limits::FORMS
    {
        return Err(refused("body", "too_large"));
    }
    let mut new = def.clone();
    let mut made = Vec::new();
    let mut before: Vec<String> = keys.to_vec();
    for _ in 0..count {
        let mut now = Vec::with_capacity(before.len());
        for key in &before {
            let mut f = new.forms[position(&new, key)?].clone();
            let mut again = |name: &String, base: &str| -> Result<String> {
                let mut p = new
                    .profiles
                    .iter()
                    .find(|p| p.key == *name)
                    .cloned()
                    .ok_or_else(|| refused(key, "profile"))?;
                p.key = free(&new, base);
                let key = p.key.clone();
                new.profiles.push(p);
                Ok(key)
            };
            f.profile = again(&f.profile, "outline")?;
            f.path = f.path.as_ref().map(|p| again(p, "path")).transpose()?;
            f.end_profile = f
                .end_profile
                .as_ref()
                .map(|p| again(p, "outline"))
                .transpose()?;
            f.holes = f
                .holes
                .iter()
                .map(|p| again(p, "outline"))
                .collect::<Result<_>>()?;
            f.key = free(
                &new,
                if f.kind == FormKind::Void {
                    "void"
                } else {
                    "body"
                },
            );
            f.frame = Some(f.frame.unwrap_or_default().within(motion));
            now.push(f.key.clone());
            new.forms.push(f);
        }
        made.extend(now.iter().cloned());
        before = now;
    }
    accept(def, new)?;
    Ok(made)
}

/// Takes the forms `keys` off, with the profiles and parameters only they read.
///
/// # Errors
/// `ab.family.form_failed` for a form that is not there.
pub fn remove(def: &mut Definition, keys: &[String]) -> Result<()> {
    let mut new = def.clone();
    for key in keys {
        let k = position(&new, key)?;
        new.forms.remove(k);
    }
    new.arrays.retain(|a| !keys.contains(&a.target));
    for f in &mut new.forms {
        f.spares.retain(|k| !keys.contains(k));
    }
    tidy(&mut new);
    accept(def, new)
}

/// Takes off what nothing reads any more: profiles without a form, planes and parameters without a
/// use. A profile family keeps its profiles.
pub fn tidy(def: &mut Definition) {
    let used: std::collections::BTreeSet<String> = def
        .forms
        .iter()
        .flat_map(|f| {
            std::iter::once(&f.profile)
                .chain(&f.path)
                .chain(&f.end_profile)
                .chain(&f.holes)
                .cloned()
        })
        .collect();
    def.profiles.retain(|p| used.contains(&p.key));
    // A parameter may be read by another: until nothing more goes.
    loop {
        let read = def.names_read();
        let before = def.parameters.len();
        def.parameters.retain(|p| read.contains(&p.key));
        if def.parameters.len() == before {
            break;
        }
        let left: Vec<String> = def.parameters.iter().map(|p| p.key.clone()).collect();
        for t in &mut def.types {
            t.values.retain(|k, _| left.contains(k));
        }
        for t in &mut def.tests {
            t.set.retain(|k, _| left.contains(k));
        }
    }
}

/// Makes the forms `keys` solids or voids.
///
/// # Errors
/// As [`remove`].
pub fn set_kind(def: &mut Definition, keys: &[String], kind: FormKind) -> Result<()> {
    let mut new = def.clone();
    for key in keys {
        let k = position(&new, key)?;
        new.forms[k].kind = kind;
        new.forms[k].joined = None;
        new.forms[k].spares.clear();
        new.forms[k].cut_host &= kind == FormKind::Void;
        for f in &mut new.forms {
            f.spares.retain(|s| s != key);
        }
    }
    accept(def, new)
}

/// Joins the solids `keys` and what they were joined to into one body, or takes them out of it.
///
/// # Errors
/// `ab.family.form_failed` for less than two solids to join, and for a void.
pub fn join(def: &mut Definition, keys: &[String], together: bool) -> Result<()> {
    let mut new = def.clone();
    let mut words = Vec::new();
    for key in keys {
        let f = &new.forms[position(&new, key)?];
        if f.kind == FormKind::Void {
            return Err(refused(key, "joined"));
        }
        words.extend(f.joined.clone());
    }
    if together {
        if keys.len() < 2 {
            return Err(refused("body", "joined"));
        }
        let taken = |w: &str| new.forms.iter().any(|f| f.joined.as_deref() == Some(w));
        let word = (1..=u32::MAX)
            .map(|n| format!("join{n}"))
            .find(|w| !taken(w));
        for f in &mut new.forms {
            if keys.contains(&f.key) || f.joined.as_ref().is_some_and(|w| words.contains(w)) {
                f.joined.clone_from(&word);
            }
        }
    } else {
        for f in new.forms.iter_mut().filter(|f| keys.contains(&f.key)) {
            f.joined = None;
        }
        // One left of a body is by itself.
        for word in words {
            let mut left = new
                .forms
                .iter_mut()
                .filter(|f| f.joined.as_ref() == Some(&word));
            if let (Some(one), None) = (left.next(), left.next()) {
                one.joined = None;
            }
        }
    }
    accept(def, new)
}

/// Whether the void `void` cuts the solid `solid`.
#[must_use]
pub fn cuts(def: &Definition, void: &str, solid: &str) -> bool {
    def.forms
        .iter()
        .find(|f| f.key == void)
        .is_some_and(|f| !f.spares.iter().any(|k| k == solid))
}

/// Lets the void `void` cut the solid `solid`, with all it is joined to, or leave it whole.
///
/// # Errors
/// `ab.family.form_failed` when they are not a void and a solid.
pub fn set_cut(def: &mut Definition, void: &str, solid: &str, cut: bool) -> Result<()> {
    changed(def, void, |def, k| {
        let other = def.forms[position(def, solid)?].clone();
        if def.forms[k].kind != FormKind::Void || other.kind != FormKind::Solid {
            return Err(refused(void, "spares"));
        }
        let all: Vec<String> = def
            .forms
            .iter()
            .filter(|f| f.key == solid || (f.joined.is_some() && f.joined == other.joined))
            .map(|f| f.key.clone())
            .collect();
        let spares = &mut def.forms[k].spares;
        spares.retain(|s| !all.contains(s));
        if !cut {
            spares.extend(all);
        }
        Ok(())
    })
}

/// The closed body of all the solids of `def` together, its voids taken out, without normals.
///
/// # Errors
/// The errors of the evaluation, `ab.family.form_failed` without a solid, and those of the
/// arrangement.
pub fn mesh(def: &Definition) -> Result<arc_mesh::TriMesh> {
    let solids = super::eval::solids(def)?;
    let mut all: Option<arc_geom::Polyhedron> = None;
    for one in solids {
        let whole = match all {
            None => one.solid,
            Some(before) => {
                super::combine::combined(&before, &one.solid, arc_mesh::boolean::BooleanOp::Union)?
                    .ok_or_else(|| refused(&one.form, "no_material"))?
            }
        };
        all = Some(whole);
    }
    let all = all.ok_or_else(|| refused("body", "no_material"))?;
    // With one corner at one place, so that its sections find the way from face to face.
    let mut triangles = Vec::new();
    for k in 0..all.faces().len() {
        triangles.extend(all.triangulate_face(k, &arc_base::Tolerance::DEFAULT)?);
    }
    arc_mesh::TriMesh::new(
        all.vertices().to_vec(),
        triangles,
        &arc_base::Limits::DEFAULT,
    )
}

/// The text of a definition drawn in the coordinates of the project, moved, turned or mirrored in
/// plan; `None` where it does not read.
#[must_use]
pub fn carried(text: &str, xf: &crate::transform::Xform) -> Option<String> {
    let mut def = Definition::from_text(text).ok()?;
    let zero = xf.point([0.0; 2]);
    let way = |p: P| {
        let q = xf.point(p);
        [q[0] - zero[0], q[1] - zero[1], 0.0]
    };
    let motion = FormFrame {
        at: [zero[0], zero[1], 0.0],
        x: way([1.0, 0.0]),
        y: way([0.0, 1.0]),
        z: [0.0, 0.0, 1.0],
    };
    let keys: Vec<String> = def.forms.iter().map(|f| f.key.clone()).collect();
    displace(&mut def, &keys, &motion).ok()?;
    def.to_text().ok()
}

/// The plane through `at` whose way out is `normal`, of length one: its x axis is level and its y
/// axis goes up; a level plane has the x axis of the project.
#[must_use]
pub fn plane_at(at: P3, normal: P3) -> FormFrame {
    let n = vector(normal);
    let x = if n.x.hypot(n.y) < 1.0e-6 {
        Vector3::x()
    } else {
        Vector3::z().cross(&n).normalize()
    };
    FormFrame {
        at,
        x: list(x),
        y: list(n.cross(&x)),
        z: normal,
    }
}

/// The flat face of `mesh` that the triangle `at` belongs to: a plane on it, whose x axis is level
/// and whose y axis goes up, or the axes of the project for a level face, and its outlines there.
/// `None` for a triangle without an area.
#[must_use]
pub fn face_of(mesh: &arc_mesh::TriMesh, at: usize) -> Option<Drawing> {
    super::combine::face_of(mesh, at).map(|(points, normal)| {
        let level = normal.x.hypot(normal.y) < 1.0e-6;
        let first = points
            .first()
            .and_then(|l| l.first())
            .copied()
            .unwrap_or_default();
        let mut frame = plane_at(first, list(normal));
        // A level plane keeps the coordinates of the project; another begins at its lowest
        // corner on the left, so that what is read on it are its own measures.
        let all: Vec<P3> = points.iter().flatten().map(|p| frame.inverse(*p)).collect();
        let low = |k: usize| all.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
        frame.at = if level {
            [0.0, 0.0, first[2]]
        } else {
            frame.point([low(0), low(1), 0.0])
        };
        let loops = points
            .iter()
            .map(|ring| {
                let points: Vec<P> = ring
                    .iter()
                    .map(|p| {
                        let q = frame.inverse(*p);
                        [q[0], q[1]]
                    })
                    .collect();
                Outline {
                    bulges: vec![0.0; points.len()],
                    points,
                    open: false,
                }
            })
            .collect();
        Drawing { frame, loops }
    })
}

/// Which outline of a form is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The form's own outline and its holes; the path of a form that has one.
    Base,
    /// The outline at the far end.
    End,
    /// The section carried along a path, and its holes.
    Section,
}

/// The outlines of a part of the form `key`, in the plane they were drawn on.
///
/// # Errors
/// `ab.family.form_failed` when the form has no such part.
pub fn drawing(def: &Definition, key: &str, part: Part) -> Result<Drawing> {
    let f = &def.forms[position(def, key)?];
    let own = f.frame.unwrap_or_default();
    let mut read = Reading::of(def)?;
    let section = || -> Vec<&String> { std::iter::once(&f.profile).chain(&f.holes).collect() };
    let keys: Vec<&String> = match (part, &f.path) {
        (Part::Base, Some(path)) => vec![path],
        (Part::Base, None) | (Part::Section, Some(_)) => section(),
        (Part::End, _) => vec![f.end_profile.as_ref().ok_or_else(|| refused(key, "part"))?],
        (Part::Section, None) => return Err(refused(key, "part")),
    };
    let axis = keys
        .first()
        .and_then(|k| def.profiles.iter().find(|p| p.key == **k))
        .map(|p| p.axis)
        .ok_or_else(|| refused(key, "profile"))?;
    let loops = keys
        .into_iter()
        .map(|k| read.outline(k))
        .collect::<Result<Vec<_>>>()?;
    let level = if f.path.is_none() && !f.turned {
        let (start, end) = extent(def, f)?;
        if part == Part::End { end } else { start }
    } else {
        read.plane(&f.from)
    };
    let along_path = f.path.is_some() && part != Part::Base;
    let frame = if along_path {
        let path = f.path.as_ref().map(|p| read.outline(p)).transpose()?;
        let rise = read.number(f.rise.as_ref(), DataType::Length, 0.0)?;
        let path = path.ok_or_else(|| refused(key, "part"))?;
        section_frame(&path, level, rise, part == Part::End).ok_or_else(|| refused(key, "path"))?
    } else {
        plane_of(axis, level)
    };
    Ok(Drawing {
        frame: frame.within(&own),
        loops,
    })
}

/// The plane across `axis` at `level` with the directions of its outlines.
fn plane_of(axis: Axis, level: f64) -> FormFrame {
    let way = |a: Axis| match a {
        Axis::X => [1.0, 0.0, 0.0],
        Axis::Y => [0.0, 1.0, 0.0],
        Axis::Z => [0.0, 0.0, 1.0],
    };
    let (u, v) = axis.plane_axes();
    let z = way(axis);
    FormFrame {
        at: z.map(|c| c * level),
        x: way(u),
        y: way(v),
        z,
    }
}

/// The plane across the first or the last leg of a path in the plane z = `level`: x to its right,
/// y up.
#[must_use]
pub fn section_frame(path: &Outline, level: f64, rise: f64, end: bool) -> Option<FormFrame> {
    let mut flat = path.flat();
    if !path.open {
        flat.push(*flat.first()?);
    }
    let (at, a, b, z) = if end {
        let n = flat.len();
        let (a, b) = (*flat.get(n.checked_sub(2)?)?, *flat.last()?);
        (b, a, b, level + rise)
    } else {
        let (a, b) = (*flat.first()?, *flat.get(1)?);
        (a, a, b, level)
    };
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    (length > 1.0e-9).then(|| FormFrame {
        at: [at[0], at[1], z],
        x: [d[1] / length, -d[0] / length, 0.0],
        y: [0.0, 0.0, 1.0],
        // Back along the path, as x and y give it.
        z: [-d[0] / length, -d[1] / length, 0.0],
    })
}

/// Gives a part of the form `key` other outlines, in the coordinates [`drawing`] gave them in.
///
/// # Errors
/// `ab.family.form_failed` when the form has no such part or cannot be made with them; `def` is
/// then as it was.
pub fn redraw(def: &mut Definition, key: &str, part: Part, loops: &[Outline]) -> Result<()> {
    changed(def, key, |def, k| {
        let mut f = def.forms[k].clone();
        let axis = |def: &Definition, key: &String| {
            def.profiles
                .iter()
                .find(|p| p.key == *key)
                .map_or(Axis::Z, |p| p.axis)
        };
        let one = |loops: &[Outline]| match loops {
            [one] => Ok(one.clone()),
            _ => Err(refused(key, "outline")),
        };
        match (part, f.path.clone()) {
            (Part::Base, Some(old)) => {
                let across = axis(def, &old);
                f.path = Some(profile(def, "path", &one(loops)?, across)?);
            }
            (Part::Base, None) | (Part::Section, Some(_)) => {
                let bodies = nested(loops);
                let [(outer, holes)] = bodies.as_slice() else {
                    return Err(refused(key, "outline"));
                };
                let across = axis(def, &f.profile);
                f.holes = holes
                    .iter()
                    .map(|h| profile(def, "outline", &loops[*h], across))
                    .collect::<Result<_>>()?;
                f.profile = profile(def, "outline", &loops[*outer], across)?;
            }
            (Part::End, _) if f.end_profile.is_some() => {
                let across = axis(def, &f.profile);
                f.end_profile = Some(profile(def, "outline", &one(loops)?, across)?);
            }
            _ => return Err(refused(key, "part")),
        }
        def.forms[k] = f;
        tidy(def);
        Ok(())
    })
}

/// Moves the straight side `edge` of the outline `ring` of a drawing by `by` outward; its
/// neighbors go on to meet it. `None` where that leaves no outline.
#[must_use]
pub fn pushed(outline: &Outline, edge: usize, by: f64) -> Option<Outline> {
    let n = outline.points.len();
    if outline.open || n < 3 || edge >= n || outline.bulges.get(edge).is_some_and(|b| *b != 0.0) {
        return None;
    }
    let at = |k: usize| outline.points[k % n];
    let curved = |k: usize| outline.bulges.get(k % n).is_some_and(|b| *b != 0.0);
    let (a, b) = (at(edge), at(edge + 1));
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length < 1.0e-9 {
        return None;
    }
    let side = crate::floor::signed_area(&outline.flat()).signum();
    let out = [d[1] / length * side, -d[0] / length * side];
    let moved = |p: P| [p[0] + out[0] * by, p[1] + out[1] * by];
    // Where the neighbor from `far` through `near` meets the moved side.
    let meet = |near: P, far: P, curved: bool| -> P {
        let w = [near[0] - far[0], near[1] - far[1]];
        let across = w[0] * out[0] + w[1] * out[1];
        if curved || across.abs() < 1.0e-6 * w[0].hypot(w[1]) {
            return moved(near);
        }
        [near[0] + w[0] * by / across, near[1] + w[1] * by / across]
    };
    let mut new = outline.clone();
    new.points[edge] = meet(a, at(edge + n - 1), curved(edge + n - 1));
    new.points[(edge + 1) % n] = meet(b, at(edge + 2), curved(edge + 1));
    let (p, q) = (new.points[edge], new.points[(edge + 1) % n]);
    // The side keeps its direction and the outline its way around.
    let kept = (q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1] > 0.0
        && crate::floor::signed_area(&new.flat()) * side > 1.0e-9;
    kept.then_some(new)
}

/// Gives the forms `keys` a material slot or name.
///
/// # Errors
/// As [`remove`].
pub fn set_material(def: &mut Definition, keys: &[String], material: &str) -> Result<()> {
    let mut new = def.clone();
    for key in keys {
        let k = position(&new, key)?;
        material.trim().clone_into(&mut new.forms[k].material);
    }
    accept(def, new)
}

/// Says where the forms `keys` show.
///
/// # Errors
/// As [`remove`].
pub fn set_visibility(def: &mut Definition, keys: &[String], v: &Visibility) -> Result<()> {
    let mut new = def.clone();
    for key in keys {
        let k = position(&new, key)?;
        new.forms[k].visibility = v.clone();
    }
    accept(def, new)
}
