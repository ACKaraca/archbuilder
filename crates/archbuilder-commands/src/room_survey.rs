//! `archbuilder.survey.draw_room`: draws a room measured by tape. The shape that fits the
//! measures best is found ([`archbuilder_model::room_survey`]) and gets walls outside its sides,
//! the doors and windows measured along them, and the room itself.

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use archbuilder_model::insert::Kind;
use archbuilder_model::room;
use archbuilder_model::room_survey::{Diagonal, Place, Side, Survey};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::insert::PlaceInsert;
use crate::room::PlaceRoom;
use crate::structure::ensure_valid;
use crate::wall::{CreateWall, create_wall};

/// The identifier of the command.
pub const SURVEY_DRAW: &str = "archbuilder.survey.draw_room";

/// What is in an opening of a wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpeningKind {
    /// A door.
    Door,
    /// A window.
    Window,
    /// Nothing: a bare opening.
    Opening,
}

/// A door, window or opening measured along a side; lengths in meters.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurveyOpening {
    /// What it is.
    pub kind: OpeningKind,
    /// From the start of the side to the nearer edge.
    pub distance: f64,
    /// Its width.
    pub width: f64,
    /// Its height; that of the first type of the project when absent.
    #[serde(default)]
    pub height: Option<f64>,
    /// How high above the floor it starts; that of the type when absent.
    #[serde(default)]
    pub sill: Option<f64>,
}

/// A side of the room, in the order they are met going around it; lengths in meters.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurveySide {
    /// The length of the inner face.
    pub length: f64,
    /// The angle inside the room at the end of the side, in radians; a right angle when absent.
    #[serde(default)]
    pub angle: Option<f64>,
    /// The thickness of its wall; that of the call when absent.
    #[serde(default)]
    pub thickness: Option<f64>,
    /// Whether the wall stands in the model already and is not drawn again.
    #[serde(default)]
    pub drawn: bool,
    /// The doors, windows and openings in it.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub openings: Vec<SurveyOpening>,
}

/// A length measured between two corners. Corner 1 is where the first side starts, corner 2
/// where the second one does.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurveyDiagonal {
    /// One corner.
    pub from: usize,
    /// The other one.
    pub to: usize,
    /// The length in meters.
    pub length: f64,
}

/// Parameters of [`SURVEY_DRAW`].
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawSurvey {
    /// The sides of the room in order.
    #[schemars(length(min = 3, max = 60))]
    pub sides: Vec<SurveySide>,
    /// The diagonals.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub diagonals: Vec<SurveyDiagonal>,
    /// Where the first corner is in the plan, in meters; the origin when absent.
    #[serde(default)]
    pub start: [f64; 2],
    /// The direction of the first side, in radians counterclockwise from the x axis.
    #[serde(default)]
    pub direction: f64,
    /// Whether the room is gone around clockwise.
    #[serde(default)]
    pub clockwise: bool,
    /// The storey; else that of the selection, else the lowest.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The thickness of the walls, in meters; 0.2 when absent.
    #[serde(default)]
    pub thickness: Option<f64>,
    /// The height of the walls, in meters; up to the next storey when absent.
    #[serde(default)]
    pub height: Option<f64>,
    /// The name of the room.
    #[serde(default)]
    pub name: Option<String>,
}

/// What [`SURVEY_DRAW`] returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SurveyDrawn {
    /// The new walls.
    pub walls: Vec<IdParam>,
    /// The new doors, windows and openings.
    pub inserts: Vec<IdParam>,
    /// The new room; absent when existing walls leave its outline open or a room is there.
    pub room: Option<IdParam>,
    /// The area of the shape, in square meters.
    pub area: f64,
    /// The largest difference between a measure and the shape, in meters.
    pub worst: f64,
    /// How many more diagonals the shape needs to stand on measures alone.
    pub missing: usize,
}

impl DrawSurvey {
    /// The measures; `None` when a corner of a diagonal is 0.
    #[must_use]
    pub fn survey(&self) -> Option<Survey> {
        let side = |s: &SurveySide| Side {
            length: s.length,
            angle: s.angle.unwrap_or(std::f64::consts::FRAC_PI_2),
        };
        let diagonal = |d: &SurveyDiagonal| {
            Some(Diagonal {
                from: d.from.checked_sub(1)?,
                to: d.to.checked_sub(1)?,
                length: d.length,
            })
        };
        Some(Survey {
            sides: self.sides.iter().map(side).collect(),
            diagonals: self.diagonals.iter().map(diagonal).collect::<Option<_>>()?,
        })
    }
}

fn si(v: f64) -> Option<QuantityParam> {
    Some(QuantityParam::Si(v))
}

#[allow(
    clippy::too_many_lines,
    reason = "the walls, openings and room of one survey in the order they are made"
)]
fn draw(ctx: &mut Context<'_>, p: DrawSurvey) -> Result<SurveyDrawn> {
    let invalid = || Error::new(PARAMS_INVALID);
    let survey = p.survey().filter(Survey::valid).ok_or_else(invalid)?;
    let numbers = [p.start[0], p.start[1], p.direction];
    if !numbers.iter().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    let fitted = survey
        .fit()
        .ok_or_else(|| Error::new(codes::SURVEY_NO_ROOM))?;
    let storey = IdParam(crate::wall::storey_for(ctx, p.storey)?.id);
    let place = Place {
        start: p.start,
        direction: p.direction,
        clockwise: p.clockwise,
    };
    let usual = p.thickness.unwrap_or(0.2);
    let thickness: Vec<f64> = p
        .sides
        .iter()
        .map(|s| s.thickness.unwrap_or(usual))
        .collect();
    let lines = fitted.center_lines(&thickness);
    let (mut walls, mut inserts) = (Vec::new(), Vec::new());
    for (i, side) in p.sides.iter().enumerate().filter(|(_, s)| !s.drawn) {
        ctx.checkpoint()?;
        let [a, b] = lines[i];
        let made = create_wall(
            ctx,
            CreateWall {
                start: place.put(a),
                end: place.put(b),
                storey: Some(storey),
                wall_type: None,
                thickness: si(thickness[i]),
                height: p.height.and_then(si),
                top_level: None,
                base_offset: None,
                location_line: None,
                name: None,
                flip: None,
                close_to: None,
                arc: None,
                bulge: None,
                through: None,
                join: None,
                top_offset: None,
                room_bounding: None,
            },
        )?;
        walls.push(made.wall);
        // The distances are measured from the inner corner, not from the end of the wall.
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        let corner = fitted.corners[i];
        let before =
            ((corner[0] - a[0]) * (b[0] - a[0]) + (corner[1] - a[1]) * (b[1] - a[1])) / long;
        for opening in &side.openings {
            let kind = match opening.kind {
                OpeningKind::Door => Kind::Door,
                OpeningKind::Window => Kind::Window,
                OpeningKind::Opening => Kind::Opening,
            };
            let placed = crate::insert::place(
                ctx,
                kind,
                PlaceInsert {
                    wall: Some(made.wall),
                    distance: si(before + opening.distance + opening.width / 2.0),
                    insert_type: None,
                    width: si(opening.width),
                    height: opening.height.and_then(si),
                    sill: opening.sill.and_then(si),
                    operation: None,
                    flip_hand: None,
                    flip_facing: None,
                    rise: None,
                    profile: None,
                    name: None,
                },
            )?;
            inserts.push(placed.insert);
        }
    }
    let inside = room::interior_point(&fitted.corners).ok_or_else(invalid)?;
    let room = match crate::room::place(
        ctx,
        PlaceRoom {
            storey: Some(storey),
            points: vec![place.put(inside)],
            name: p.name.clone(),
            number: None,
            department: None,
        },
    ) {
        Ok(placed) => placed.rooms.first().copied(),
        // Refused before anything is made.
        Err(e)
            if [codes::ROOM_NO_REGION.code, codes::ROOM_REGION_TAKEN.code].contains(&e.code()) =>
        {
            None
        }
        Err(e) => return Err(e),
    };
    ensure_valid(ctx)?;
    ctx.set_selection_after(walls.iter().map(|w| w.0).collect());
    Ok(SurveyDrawn {
        walls,
        inserts,
        room,
        area: fitted.area(),
        worst: fitted.worst(),
        missing: fitted.missing,
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(CommandSpec::new(
        SURVEY_DRAW,
        Msg {
            message_id: "ab-cmd-survey-draw-room-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-survey-draw-room-description",
        }
        .message_id,
        draw,
    ))
}
