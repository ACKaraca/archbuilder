//! The bars for a bending machine: `archbuilder.file.export_bvbs` writes the bending schedule as
//! `BF2D` records of the BVBS guideline for the exchange of reinforcement data, version 3.1.
//!
//! Lengths are outer dimensions in whole millimeters and the length of a bar is the sum of them,
//! as the guideline has it, so it is a little more than the cut length of the schedule.

use std::fmt::Write as _;
use std::path::Path;

use arc_base::math::Vector3;
use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use archbuilder_model::rebar::{self, Bar, Position};
use archbuilder_model::spatial;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;

/// Writes the bending schedule for a bending machine.
pub const EXPORT_BVBS: &str = "archbuilder.file.export_bvbs";

/// The least turn that is a bend, in degrees; less is a step of a curved bar.
const BEND: f64 = 30.0;

/// Parameters of [`EXPORT_BVBS`].
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportBvbs {
    /// The file to write; its usual extension is `.abs`.
    pub path: String,
}

/// What was written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BvbsExported {
    /// How many positions.
    pub positions: usize,
    /// How many bars.
    pub bars: usize,
    /// The positions that are left out: spirals and hooks on curved bars.
    pub skipped: Vec<usize>,
}

/// The number that closes a record: over every character up to and with the `C` before it.
fn checksum(record: &str) -> u32 {
    96 - record.bytes().map(u32::from).sum::<u32>() % 32
}

/// Free text without the character that parts the fields.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'ç' => 'c',
            'Ç' => 'C',
            'ğ' => 'g',
            'Ğ' => 'G',
            'ı' => 'i',
            'İ' => 'I',
            'ö' => 'o',
            'Ö' => 'O',
            'ş' => 's',
            'Ş' => 'S',
            'ü' => 'u',
            'Ü' => 'U',
            '@' => '_',
            c if c.is_ascii_graphic() || c == ' ' => c,
            _ => '_',
        })
        .collect()
}

/// The geometry block of `bar` of the diameter `d`, and the sum of its lengths in millimeters.
fn geometry(bar: &Bar, d: f64) -> Option<(String, f64)> {
    let mm = |v: f64| (v * 1000.0).round();
    let round = match (bar.bend.code, bar.bend.sizes) {
        ("67", [_, Some(radius), _]) => Some(radius),
        ("75", [Some(outer), ..]) => Some((outer - d) / 2.0),
        ("77", _) => return None,
        _ => None,
    };
    if let Some(radius) = round.filter(|r| *r > d) {
        let turn = (bar.length / radius).to_degrees();
        return Some((
            format!("Gr{}@w{turn:.0}@w0@", mm(radius - d / 2.0)),
            mm(bar.length),
        ));
    }
    let steps: Vec<Vector3> = bar
        .path
        .windows(2)
        .filter_map(|w| match w {
            [a, b] => Some(b - a).filter(|v| v.norm() > 1.0e-6),
            _ => None,
        })
        .collect();
    // The legs with the turn after each.
    let mut legs: Vec<(f64, f64)> = Vec::new();
    let mut up: Option<Vector3> = None;
    for (k, step) in steps.iter().enumerate() {
        let turn = match steps.get(k + 1) {
            None => 0.0,
            Some(next) => {
                let cross = step.cross(next);
                let angle = cross.norm().atan2(step.dot(next)).to_degrees();
                if angle < 0.1 {
                    0.0
                } else if angle < BEND {
                    return None;
                } else {
                    let normal = cross.try_normalize(1.0e-12)?;
                    let side = normal.dot(up.get_or_insert(normal));
                    // Out of the plane of the first bend.
                    if side.abs() < 0.999 {
                        return None;
                    }
                    angle * side.signum()
                }
            }
        };
        match legs.last_mut() {
            Some((length, before)) if before.abs() < 0.1 => {
                *length += step.norm();
                *before = turn;
            }
            _ => legs.push((step.norm(), turn)),
        }
    }
    // Two square turns as close as the mandrel allows are one half circle.
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (length, turn) in legs {
        match out.last_mut() {
            Some((_, before)) if (*before - turn).abs() < 0.1 && length < 5.1 * d => {
                *before += turn;
            }
            _ => out.push((length, turn)),
        }
    }
    let (mut text, mut sum, mut bent) = (String::from("G"), 0.0, false);
    for (length, turn) in out {
        let turns = turn.abs() > 0.1;
        let half = d / 2.0;
        let outer = mm(length + if bent { half } else { 0.0 } + if turns { half } else { 0.0 });
        sum += outer;
        let _ = write!(text, "l{outer}@w{}@", turn.round() + 0.0);
        bent = turns;
    }
    Some((text, sum))
}

/// The record of a position.
fn record(p: &Position, bar: &Bar, project: &str) -> Option<String> {
    let (shape, length) = geometry(bar, p.diameter)?;
    let d = (p.diameter * 1000.0).round();
    let mandrel = if d > 16.0 { 7.0 * d } else { 4.0 * d };
    let mass = std::f64::consts::PI * (p.diameter / 2.0).powi(2) * 7850.0 * length / 1000.0;
    let mut out = format!(
        "BF2D@Hj{project}@r@i@p{}@l{length}@n{}@e{mass:.3}@d{d}@g{}@s{mandrel}@v@{shape}C",
        p.number,
        p.bars,
        p.grade.name().to_uppercase(),
    );
    let _ = write!(out, "{}@\r\n", checksum(&out));
    Some(out)
}

fn export(ctx: &mut Context<'_>, p: ExportBvbs) -> Result<BvbsExported> {
    let snapshot = ctx.snapshot();
    let project = Path::new(&p.path)
        .file_stem()
        .map_or_else(String::new, |s| plain(&s.to_string_lossy()));
    let (mut text, mut skipped) = (String::new(), Vec::new());
    let (mut positions, mut bars) = (0, 0);
    for position in rebar::positions(snapshot) {
        let bar = position
            .sets
            .first()
            .and_then(|id| spatial::get(snapshot, *id))
            .and_then(|set| {
                let all = rebar::bars(snapshot, &set);
                all.into_iter().find(|b| b.bend == position.bend)
            });
        let line = bar.and_then(|bar| record(&position, &bar, &project));
        if let Some(line) = line {
            text.push_str(&line);
            positions += 1;
            bars += position.bars;
        } else {
            skipped.push(position.number);
        }
    }
    if text.is_empty() {
        return Err(Error::new(codes::BVBS_NONE));
    }
    crate::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
    Ok(BvbsExported {
        positions,
        bars,
        skipped,
    })
}

struct Msg {
    message_id: &'static str,
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when the identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    let label = Msg {
        message_id: "ab-cmd-export-bvbs-label",
    };
    let description = Msg {
        message_id: "ab-cmd-export-bvbs-description",
    };
    registry.register(
        CommandSpec::new(
            EXPORT_BVBS,
            label.message_id,
            description.message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )
}

#[cfg(test)]
mod tests {
    use arc_base::math::Point3;
    use archbuilder_model::rebar::Bend;

    use super::*;

    fn bar(path: &[[f64; 3]], code: &'static str) -> Bar {
        Bar {
            path: path.iter().map(|p| Point3::new(p[0], p[1], p[2])).collect(),
            length: 1.0,
            bend: Bend {
                code,
                sizes: [Some(1.0), Some(5.0), None],
            },
        }
    }

    #[test]
    fn records_agree_with_the_examples_of_the_guideline() {
        assert_eq!(checksum("abcde@C"), 78);
        let head = "BF2D@HjTestPDF@r417@ia@p1@l1000@n10@e0.888@d12@gB500A@s48@v@";
        assert_eq!(checksum(&format!("{head}Gl400@w90@l600@w0@C")), 72);
        // Outer dimensions of 400 and 600 mm, by the center line of a bar of 12 mm.
        let bent = bar(&[[0.0, 0.0, 0.394], [0.0; 3], [0.594, 0.0, 0.0]], "11");
        let (text, sum) = geometry(&bent, 0.012).unwrap_or_default();
        assert_eq!((text.as_str(), sum), ("Gl400@w90@l600@w0@", 1000.0));
        let hooked = bar(
            &[
                [0.1, 0.06, 0.0],
                [0.0, 0.06, 0.0],
                [0.0; 3],
                [0.4, 0.0, 0.0],
                [0.8, 0.0, 0.0],
            ],
            "13",
        );
        let (text, _) = geometry(&hooked, 0.012).unwrap_or_default();
        assert_eq!(text, "Gl106@w180@l806@w0@");
        assert!(geometry(&bar(&[], "77"), 0.012).is_none());
    }
}
