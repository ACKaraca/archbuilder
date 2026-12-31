//! Model views in the viewport: what a saved 3D view, a section or an elevation shows each frame,
//! how it is framed when it opens, the visual style, the camera and the section box of 3D views,
//! and the turn of a plan view oriented to true north. The settings are the view record's; only
//! the default 3D view's visual style is a setting of the session.

use arc_app::shell::{InteractionContext, ViewRequest};
use arc_base::math::{Point3, Vector3};
use arc_base::{Error, ObjectId, Result};
use arc_command::Invocation;
use arc_doc::Snapshot;
use arc_geom::view::{Projection, ViewFrame};
use arc_gpu::ShadingMode;
use arc_gpu::display::{Section, SectionBox};
use arc_ui::Intent;
use archbuilder_commands::error::codes;
use archbuilder_commands::graphics::SET_DISPLAY;
use archbuilder_commands::model_view::{
    VIEW_CREATE_3D, VIEW_PRESENT, VIEW_SET_CAMERA, VIEW_SET_SECTION_BOX,
};
use archbuilder_commands::sheet::SHEET_PLACE_3D_VIEW;
use archbuilder_model::model_view::{self as mv, ModelView, VisualStyle};
use archbuilder_model::phase::{Display, PhaseFilter, Phasing};
use archbuilder_model::spatial;
use archbuilder_model::types::{ELEMENTS, MODEL_VIEW, STOREY};
use archbuilder_model::view::Category;
use archbuilder_model::view_look::{self, Look};

use super::WallInteraction;
use crate::display_dialog::Shown;
use crate::shortcuts::ui;
use crate::visibility::Lists;

/// The objects that are drawings of views, which the default 3D view hides: plan views, storeys
/// (for their default views) and model views.
pub(super) fn drawings(snapshot: &Snapshot) -> Vec<ObjectId> {
    archbuilder_model::view::all(snapshot)
        .iter()
        .chain(spatial::objects(snapshot, STOREY).iter())
        .chain(spatial::objects(snapshot, MODEL_VIEW).iter())
        .map(|v| v.id)
        .collect()
}

/// The shading mode of a view. The edges drawn by hand are lines of their own, so the renderer
/// draws none; on white faces without light when only the edges matter.
pub(super) fn shading(style: VisualStyle, look: &Look) -> ShadingMode {
    if crate::view_tint::by_hand(style, look) > 0 {
        return match style {
            VisualStyle::Shaded | VisualStyle::ShadedEdges => ShadingMode::Shaded,
            VisualStyle::Realistic => ShadingMode::Realistic,
            _ => ShadingMode::ConsistentColors,
        };
    }
    match style {
        VisualStyle::Wireframe => ShadingMode::Wireframe,
        VisualStyle::HiddenLine => ShadingMode::HiddenLine,
        VisualStyle::Shaded => ShadingMode::Shaded,
        VisualStyle::ShadedEdges => ShadingMode::ShadedWithEdges,
        VisualStyle::ConsistentColors => ShadingMode::ConsistentColors,
        VisualStyle::Realistic => ShadingMode::Realistic,
    }
}

/// The look of a view as the viewport takes it. A line weight is as wide as in a drawing on the
/// screen, and at least one pixel; `scale` is the pixels of a screen point.
pub(super) fn look(style: VisualStyle, look: &Look, true_north: f64, scale: f32) -> arc_gpu::Look {
    #[allow(clippy::cast_possible_truncation, reason = "a width of a few pixels")]
    let contour = |mm: f64| {
        (mm as f32 * crate::extract_view::PX_PER_MM * scale).clamp(1.0, arc_gpu::MAX_CONTOUR_PX)
    };
    arc_gpu::Look {
        edges: style == VisualStyle::ConsistentColors
            && look.edges
            && crate::view_tint::by_hand(style, look) == 0,
        smooth: look.smooth,
        face_opacity: 1.0 - f32::from(look.transparency.min(100)) / 100.0,
        contour_px: look.silhouettes.map_or(0.0, contour),
        light: light(style, look, true_north),
        exposure: look.exposure.map(|e| f32::from(e) / 100.0),
        ..arc_gpu::Look::DEFAULT
    }
}

/// How far from a corner the darkening reaches, in meters.
const CORNER_REACH: f32 = 0.6;

/// The light of a view as the viewport takes it. While the sun is down there is only the sky, and
/// nothing casts a shadow.
fn light(style: VisualStyle, look: &Look, true_north: f64) -> arc_gpu::Light {
    let part = |percent: u8| f32::from(percent) / 100.0;
    let toward = archbuilder_model::sun::toward(true_north, &look.sun);
    let up = toward[2] > 0.0;
    let strengths = look.strengths;
    #[allow(clippy::cast_possible_truncation, reason = "a direction")]
    let toward = toward.map(|v| v as f32);
    arc_gpu::Light {
        toward,
        sunlight: (look.sunlight || style == VisualStyle::Realistic).then(|| arc_gpu::SunLight {
            sun: if up { part(strengths.sun) } else { 0.0 },
            sky: part(strengths.sky),
        }),
        shadows: if up && look.shadows {
            part(strengths.shadow)
        } else {
            0.0
        },
        corners: arc_gpu::Corners {
            strength: if look.corners { 0.6 } else { 0.0 },
            radius: CORNER_REACH,
        },
        fade: look
            .fade
            .map_or(arc_gpu::Light::DEFAULT.fade, |f| arc_gpu::Fade {
                start: part(f.start),
                end: part(f.end),
                strength: part(f.strength),
            }),
    }
}

/// The camera a saved 3D view keeps, as the viewport takes it.
pub(super) fn frame_of(camera: &mv::Camera) -> Option<ViewFrame> {
    let (eye, target) = (Point3::from(camera.eye), Point3::from(camera.target));
    let forward = target - eye;
    // Looking straight down or up, the screen's up is the plan's +y.
    let up = if forward.x.hypot(forward.y) < 1e-6 * forward.norm() {
        Vector3::y()
    } else {
        Vector3::z()
    };
    let projection = if camera.perspective {
        Projection::Perspective {
            vertical_fov: camera.fov,
        }
    } else {
        Projection::Orthographic {
            height: camera.height().max(0.01),
        }
    };
    let far = (forward.norm() * 100.0).max(100_000.0);
    ViewFrame::new(eye, target, up, projection, 0.05, far).ok()
}

/// The camera of the viewport, as a 3D view stores it: an orthographic camera keeps the height it
/// shows through the field of view at the target.
pub(super) fn camera_of(frame: &ViewFrame) -> mv::Camera {
    let (eye, target) = (frame.eye(), frame.target());
    let d = (target - eye).norm().max(1e-6);
    let (perspective, fov) = match frame.projection() {
        Projection::Perspective { vertical_fov } => (true, vertical_fov),
        Projection::Orthographic { height } => (false, 2.0 * (height / (2.0 * d)).atan()),
    };
    mv::Camera {
        eye: [eye.x, eye.y, eye.z],
        target: [target.x, target.y, target.z],
        perspective,
        fov: fov.clamp(mv::FOV_RANGE.0, mv::FOV_RANGE.1),
    }
}

/// The vertical range a section or elevation is framed on: its own crop range, else its
/// building's levels with a margin below and room for a storey above.
fn vertical_range(snapshot: &Snapshot, object: &arc_doc::Object, view: &ModelView) -> (f64, f64) {
    let levels: Vec<f64> = object
        .header
        .owner
        .map(|b| {
            spatial::storeys(snapshot, b)
                .iter()
                .map(spatial::StoreyLevel::elevation)
                .collect()
        })
        .unwrap_or_default();
    let lo = levels.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = levels.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (lo, hi) = if lo.is_finite() && hi.is_finite() {
        (lo - 1.0, hi + 4.0)
    } else {
        (-1.0, 10.0)
    };
    (view.bottom.unwrap_or(lo), view.top.unwrap_or(hi))
}

/// The request that shows a view again with the camera it was left with; a `flat` one, a plan,
/// section or elevation, keeps facing its drawing.
pub(super) fn again(camera: &ViewFrame, flat: bool) -> ViewRequest {
    match camera.projection() {
        Projection::Orthographic { height } if flat => {
            let v = |v: Vector3| [v.x, v.y, v.z];
            ViewRequest::Facing {
                center: v(camera.target().coords),
                forward: v(camera.forward()),
                up: v(camera.up()),
                // The shell adds its margin to the height; without a width the height decides.
                size: [0.0, height / FACING_MARGIN],
            }
        }
        _ => ViewRequest::Camera(*camera),
    }
}

/// The margin the shell puts around a view it frames, as a factor on its height.
const FACING_MARGIN: f64 = arc_app::shell::FACING_MARGIN;

/// The room beside a section or elevation for the names of its levels, in millimeters on paper.
const NAMES_MM: f64 = 45.0;

/// How a model view opens: a 3D view with its camera (or framed on everything without one), a
/// section or elevation facing its drawing, which fills the viewport.
pub(super) fn framing(snapshot: &Snapshot, id: ObjectId) -> ViewRequest {
    let (Some(object), Some(view)) = (spatial::get(snapshot, id), mv::settings(snapshot, id))
    else {
        return ViewRequest::Extents;
    };
    if !view.is_drawing() {
        return view
            .camera
            .as_ref()
            .and_then(frame_of)
            .map_or(ViewRequest::Extents, ViewRequest::Camera);
    }
    let Some((a, b)) = view.line else {
        return ViewRequest::Extents;
    };
    let (lo, hi) = vertical_range(snapshot, &object, &view);
    let look = view.looking();
    ViewRequest::Facing {
        center: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (lo + hi) / 2.0],
        forward: [look[0], look[1], 0.0],
        up: [0.0, 0.0, 1.0],
        size: [view.width() + 2.0 * NAMES_MM * view.scale / 1000.0, hi - lo],
    }
}

/// A plan framed on the rectangle `a`–`b` at the height `z`, turned by `turn` (counterclockwise,
/// radians): the screen's up is the plan's +y turned the other way, so the drawing turns by
/// `turn` on the screen.
pub(super) fn turned_plan(a: [f64; 2], b: [f64; 2], z: f64, turn: f64) -> ViewRequest {
    let (s, c) = turn.sin_cos();
    let up = [s, c];
    let right = [c, -s];
    let corners = [a, [b[0], a[1]], b, [a[0], b[1]]];
    let span = |axis: [f64; 2]| {
        let along: Vec<f64> = corners
            .iter()
            .map(|p| p[0] * axis[0] + p[1] * axis[1])
            .collect();
        along.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - along.iter().copied().fold(f64::INFINITY, f64::min)
    };
    ViewRequest::Facing {
        center: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, z],
        forward: [0.0, 0.0, -1.0],
        up: [up[0], up[1], 0.0],
        size: [span(right), span(up)],
    }
}

/// The plan filter of the temporary hide state; while revealing, nothing is left out.
pub(super) fn filter(
    snapshot: &Snapshot,
    temporary: &crate::visibility::Lists,
    reveal: bool,
) -> archbuilder_model::plan::Filter {
    let hidden = temporary.hidden.iter().copied().collect();
    if reveal {
        return archbuilder_model::plan::Filter {
            reveal: Some(hidden),
            colors: crate::versions::colors(snapshot),
            ..Default::default()
        };
    }
    archbuilder_model::plan::Filter {
        hidden,
        only: temporary
            .isolated
            .as_ref()
            .map(|l| l.iter().copied().collect()),
        reveal: None,
        colors: crate::versions::colors(snapshot),
    }
}

impl WallInteraction {
    /// The frame of a model view: a section or elevation shows only its drawing (filtered by the
    /// temporary display state); a 3D view shows the model without the view drawings, the
    /// elements and categories it hides, in its visual style and cropped by its section box.
    pub(super) fn model_frame(
        &mut self,
        cx: &InteractionContext<'_>,
        snapshot: &Snapshot,
        view: ObjectId,
    ) {
        self.habits.shown_plan = Some(view);
        let Some(settings) = spatial::get(snapshot, view)
            .filter(|_| mv::is_model_view(snapshot, view))
            .and_then(|o| mv::effective(snapshot, &o))
        else {
            return;
        };
        if settings.is_drawing() {
            let temporary = &self.habits.temporary;
            let filter = filter(snapshot, temporary, self.habits.reveal);
            if crate::plan_state::set_filter(view, filter) {
                cx.ask_extraction(&[view]);
            }
            self.habits.lists = Lists {
                hidden: Vec::new(),
                isolated: Some(vec![view]),
            };
            return;
        }
        let mut hidden = drawings(snapshot);
        hidden.extend(settings.hidden.iter().copied());
        // The alternatives the model does not show.
        hidden.extend(archbuilder_model::design_option::hidden_elements(snapshot));
        let record = spatial::get(snapshot, view);
        for key in ELEMENTS {
            hidden.extend(
                spatial::objects(snapshot, key)
                    .iter()
                    .filter(|o| {
                        Category::of_element(key, &o.values).is_some_and(|c| {
                            !settings.shows(c)
                                || record.as_ref().is_some_and(|v| {
                                    c.hidden_by_setting(
                                        archbuilder_model::types::MODEL_VIEW,
                                        &v.values,
                                    )
                                })
                        })
                    })
                    .map(|o| o.id),
            );
        }
        let display = crate::display_dialog::preview(cx.tab(), Some(view))
            .or_else(|| view_look::of_view(snapshot, record.as_deref()?))
            .unwrap_or((VisualStyle::Shaded, Look::default()));
        let (changed, filtered) = crate::view_tint::refresh(
            snapshot,
            Some(view),
            display,
            archbuilder_model::ground_map::of_view(snapshot, view),
        );
        cx.ask_extraction(&changed);
        hidden.extend(filtered);
        // What the view's phase does not show, and what is demolished unless the view shows the
        // state before the work. shortcut: 3D draws existing work like new work and joins walls
        // as in the finished state; plans and elevations grey, dash and join by phase.
        if let Some(object) = spatial::get(snapshot, view)
            && let Some(phasing) = Phasing::of_view(snapshot, &object)
        {
            let before = phasing.filter == PhaseFilter::Demolition;
            for key in ELEMENTS {
                hidden.extend(
                    spatial::objects(snapshot, key)
                        .iter()
                        .map(|o| o.id)
                        .filter(|id| match phasing.display(snapshot, *id) {
                            Display::Hidden => true,
                            Display::Dashed => !before,
                            _ => false,
                        }),
                );
            }
        }
        self.habits.lists.hidden.extend(hidden);
        self.habits.shown_3d = record.as_deref().and_then(|object| {
            let (style, look) = view_look::of_view(snapshot, object)?;
            Some(Shown {
                tab: cx.tab(),
                view: Some(view),
                style,
                look,
                locked: archbuilder_model::graphics::controls(snapshot, object, "style"),
            })
        });
        self.habits.section = settings
            .section_box
            .then(|| settings.corners.or_else(|| mv::bounds(snapshot, None)))
            .flatten()
            .map(|(lo, hi)| Section {
                volume: Some(SectionBox {
                    min: Point3::from(lo),
                    max: Point3::from(hi),
                }),
                cap_color: Some(arc_base::Color::new(0.55, 0.53, 0.5, 1.0)),
                ..Section::default()
            });
    }

    /// The saved 3D view that is open.
    fn open_3d(&self, cx: &InteractionContext<'_>) -> Option<ObjectId> {
        let snapshot = cx.document().ok()?.snapshot();
        self.habits
            .model
            .filter(|id| mv::settings(&snapshot, *id).is_some_and(|v| !v.is_drawing()))
    }

    pub(super) fn run(
        &mut self,
        cx: &InteractionContext<'_>,
        command: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let mut invocation = Invocation::new(command, params);
        invocation.seed = self.next_seed();
        cx.invoke(invocation).map(|o| o.value)
    }

    /// Sets the visual style (the `style` parameter, a style's record name): the open saved 3D
    /// view's, as one undo step, else the default 3D view's for the session.
    pub(super) fn set_style(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let name = intent
            .params
            .get("style")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let style = VisualStyle::ALL
            .into_iter()
            .find(|s| s.name() == name)
            .ok_or_else(|| Error::new(codes::VALUE_INVALID))?;
        match self.open_3d(cx) {
            Some(view) => self
                .run(
                    cx,
                    archbuilder_commands::view::VIEW_SET,
                    serde_json::json!({"view": view.to_string(), "field": "style", "value": name}),
                )
                .map(drop),
            None => {
                if style == VisualStyle::Realistic && self.habits.style_3d != style {
                    self.habits.look_3d.shadows = true;
                    self.habits.look_3d.corners = true;
                }
                self.habits.style_3d = style;
                Ok(())
            }
        }
    }

    /// Sets the display of the open 3D view from the parameters of `intent`: a saved view's as one
    /// undo step, else the default 3D view's for the session. Without parameters opens the window
    /// with the options.
    pub(super) fn set_display(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Result<()> {
        if intent.params.is_empty() {
            let shown = self
                .habits
                .shown_3d
                .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
            crate::display_dialog::open(shown);
            return Ok(());
        }
        let mut params = intent.params.clone();
        if let Some(view) = self.open_3d(cx) {
            params.insert("view".to_owned(), view.to_string().into());
            return self.run(cx, SET_DISPLAY, params.into()).map(drop);
        }
        // The default 3D view is no record: the parameters are read as the command reads them.
        params.insert(
            "view".to_owned(),
            "00000000-0000-7000-8000-000000000000".into(),
        );
        let params: archbuilder_commands::graphics::SetDisplay =
            serde_json::from_value(params.into()).map_err(|_| Error::new(codes::VALUE_INVALID))?;
        let habits = &mut self.habits;
        (habits.style_3d, habits.look_3d) = params.apply(habits.style_3d, habits.look_3d)?;
        Ok(())
    }

    /// Makes a saved 3D view of the viewport's camera and opens it.
    pub(super) fn new_view_3d(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let camera = camera_of(cx.camera());
        let made = self.run(
            cx,
            VIEW_CREATE_3D,
            serde_json::json!({
                "eye": camera.eye,
                "target": camera.target,
                "perspective": camera.perspective,
                "fov": camera.fov,
            }),
        )?;
        self.open_made(cx, &made)
    }

    /// The default 3D view as `archbuilder.view.create_3d` takes it: its style and display
    /// settings, and the camera while it is the view shown.
    fn default_3d(&self, cx: &InteractionContext<'_>, shown: bool) -> serde_json::Value {
        let look: std::collections::BTreeMap<_, _> = self
            .habits
            .look_3d
            .changes_as(self.habits.style_3d)
            .into_iter()
            .filter_map(|(key, value)| value.map(|v| (key.to_string(), v)))
            .collect();
        let mut out = serde_json::json!({"style": self.habits.style_3d.name(), "look": look});
        if shown {
            let camera = camera_of(cx.camera());
            out["eye"] = serde_json::json!(camera.eye);
            out["target"] = serde_json::json!(camera.target);
            out["perspective"] = serde_json::json!(camera.perspective);
            out["fov"] = serde_json::json!(camera.fov);
        }
        out
    }

    /// Saves a copy of the default 3D view and opens it.
    pub(super) fn duplicate_default_3d(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Result<()> {
        let shown = intent.params.get("shown") == Some(&true.into());
        let params = self.default_3d(cx, shown);
        let made = self.run(cx, VIEW_CREATE_3D, params)?;
        self.open_made(cx, &made)
    }

    /// Saves a copy of the default 3D view and places it on a sheet, in one step. The camera is
    /// taken while that view is the one shown; else the copy frames the whole model.
    pub(super) fn place_default_3d(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Result<()> {
        let shown = self.habits.model.is_none() && self.habits.shown_plan.is_none();
        let mut params = intent.params.clone();
        params.insert("view".to_owned(), self.default_3d(cx, shown));
        self.run(cx, SHEET_PLACE_3D_VIEW, params.into()).map(drop)
    }

    /// Makes the presentation view `intent` asks for and opens it.
    pub(super) fn present(&mut self, cx: &InteractionContext<'_>, intent: &Intent) -> Result<()> {
        let params = intent.params.clone().into();
        let made = self.run(cx, VIEW_PRESENT, params)?;
        self.open_made(cx, &made)
    }

    fn open_made(&mut self, cx: &InteractionContext<'_>, made: &serde_json::Value) -> Result<()> {
        let id = made
            .get("view")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        self.open_view(cx, &Intent::new(ui::OPEN_VIEW).with("view", id))
    }

    /// Stores the viewport's camera in the open saved 3D view; from any other view, makes a new
    /// saved 3D view of it.
    pub(super) fn save_camera(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let Some(view) = self.open_3d(cx) else {
            return self.new_view_3d(cx);
        };
        let camera = camera_of(cx.camera());
        self.run(
            cx,
            VIEW_SET_CAMERA,
            serde_json::json!({
                "view": view.to_string(),
                "eye": camera.eye,
                "target": camera.target,
                "perspective": camera.perspective,
                "fov": camera.fov,
            }),
        )
        .map(drop)
    }

    /// The edges of the section box of the view shown, so what it cuts away has a visible border.
    pub(super) fn section_box_edges(&self) -> Vec<arc_ui::ProductOverlay> {
        let Some(SectionBox { min, max }) = self.habits.section.as_ref().and_then(|s| s.volume)
        else {
            return Vec::new();
        };
        let at = |i: usize| {
            let pick = |bit: usize, lo: f64, hi: f64| if i & bit == 0 { lo } else { hi };
            Point3::new(
                pick(1, min.x, max.x),
                pick(2, min.y, max.y),
                pick(4, min.z, max.z),
            )
        };
        (0..8)
            .flat_map(|i| [1, 2, 4].map(|bit| (i, i | bit)))
            .filter(|(i, j)| i != j)
            .map(|(i, j)| arc_ui::ProductOverlay::Path {
                points: vec![at(i), at(j)],
                dashed: true,
            })
            .collect()
    }

    /// Switches the section box of the open saved 3D view on (around the whole model) or off;
    /// from the default 3D view, makes a saved 3D view of its camera with the box on.
    pub(super) fn toggle_section_box(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        if self.open_3d(cx).is_none() {
            self.new_view_3d(cx)?;
        }
        let view = self
            .open_3d(cx)
            .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let snapshot = cx.document()?.snapshot();
        let on = !mv::settings(&snapshot, view).is_some_and(|v| v.section_box);
        self.run(
            cx,
            VIEW_SET_SECTION_BOX,
            serde_json::json!({"view": view.to_string(), "on": on}),
        )
        .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_round_trips_through_a_saved_view() {
        let camera = mv::Camera {
            eye: [10.0, -8.0, 6.0],
            target: [1.0, 2.0, 0.5],
            perspective: false,
            fov: 0.6,
        };
        let frame = frame_of(&camera).unwrap_or_else(|| panic!("no frame"));
        let again = camera_of(&frame);
        assert!((again.fov - camera.fov).abs() < 1e-9 && !again.perspective);
        assert_eq!(again.eye, camera.eye);
    }

    #[test]
    fn a_plan_turned_to_true_north_looks_down_with_true_north_up() {
        let ViewRequest::Facing { forward, up, .. } =
            turned_plan([0.0, 0.0], [10.0, 5.0], 3.0, -0.3)
        else {
            panic!("not facing");
        };
        assert_eq!(forward, [0.0, 0.0, -1.0]);
        // True north, 0.3 rad counterclockwise from +y, points up.
        let north = [-(0.3_f64).sin(), 0.3_f64.cos()];
        assert!((up[0] - north[0]).abs() < 1e-12 && (up[1] - north[1]).abs() < 1e-12);
    }
}
