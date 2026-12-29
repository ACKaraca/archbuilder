//! Walks and pictures of the 3D view: adding cameras to a walk, playing it in the viewport, and
//! saving the view as a picture or the walk as a video. The viewport draws the pictures one after
//! the other between its own frames; a thread puts the background behind them and writes the file,
//! so work goes on while a video is saved.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Instant;

use arc_app::shell::{InteractionContext, PictureRequest, ViewRequest};
use arc_base::{Color, Error, ObjectId, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_geom::view::{Projection, ViewFrame};
use arc_ui::Intent;
use archbuilder_commands::error::codes;
use archbuilder_commands::walk::VIEW_SET_WALK;
use archbuilder_io::photo::{self as traced, Air, Backdrop, Paths, Progress};
use archbuilder_io::picture::{
    Background, Horizon, Rendering, SaveImage, SavePresentation, SaveVideo, Video, jpeg,
    lay_behind, write_image,
};
use archbuilder_io::presentation::{self, Way};
use archbuilder_model::model_view::{self as mv, Camera, ModelView};
use archbuilder_model::spatial;
use archbuilder_model::sun::{parse_date, parse_time};
use archbuilder_model::types::MODEL_VIEW;
use archbuilder_model::walk::Walk;

use super::WallInteraction;
use super::views::{camera_of, frame_of};
use crate::photo::{self, Shown};
use crate::shortcuts::ui;

struct Message {
    message_id: &'static str,
}

const CAMERA_ADDED: Message = Message {
    message_id: "ab-film-camera-added",
};
const NO_WALK: Message = Message {
    message_id: "ab-film-no-walk",
};
const NOT_3D: Message = Message {
    message_id: "ab-film-not-3d",
};
const SAVED: Message = Message {
    message_id: "ab-film-saved",
};
const STOPPED: Message = Message {
    message_id: "ab-film-stopped",
};
const PLAYING: Message = Message {
    message_id: "ab-film-playing",
};
const SAVING: Message = Message {
    message_id: "ab-film-saving",
};
const TRACING: Message = Message {
    message_id: "ab-film-tracing",
};

const TURNS: Message = Message {
    message_id: "ab-film-page-around",
};
const WALKS: Message = Message {
    message_id: "ab-film-page-walk",
};
const HOW: Message = Message {
    message_id: "ab-film-page-hint",
};

/// The pictures of a turn around the model, and of a walk through it, in a page.
const STOPS: usize = 36;
/// The pictures drawn ahead of the thread that writes them.
const AHEAD: usize = 3;

/// The cameras of a walk as the viewport takes them.
struct Route {
    walk: Walk,
    fov: f64,
}

impl Route {
    fn of(view: &ModelView) -> Option<Self> {
        Some(Self {
            walk: view.walk.clone()?,
            fov: view.camera.map_or(mv::DEFAULT_FOV, |c| c.fov),
        })
    }

    /// The cameras of `count` pictures from the start to the end of the way.
    fn stops(&self, count: usize) -> Vec<ViewFrame> {
        #[allow(clippy::cast_precision_loss, reason = "at most 36 000 frames")]
        let at = |k: usize| self.at(k as f64 / (count.max(2) - 1) as f64);
        (0..count).filter_map(at).collect()
    }

    /// The camera at `t` of the way, from 0 to 1.
    fn at(&self, t: f64) -> Option<ViewFrame> {
        let (eye, target) = self.walk.at(t)?;
        frame_of(&Camera {
            eye,
            target,
            perspective: true,
            fov: self.fov,
        })
    }
}

/// A walk that plays in the viewport.
struct Play {
    route: Route,
    started: Instant,
    /// The view it plays in, and the camera to return to.
    view: Option<ObjectId>,
    back: ViewFrame,
}

type Drawn = (Result<arc_gpu::Image>, Horizon);

/// A picture or a video that is being saved.
struct Film {
    /// The camera of each picture asked of the viewport; none for a photorealistic one.
    cameras: Vec<ViewFrame>,
    size: (u32, u32),
    /// The frames asked for, written and wanted.
    next: usize,
    written: Arc<Progress>,
    total: usize,
    /// The view the pictures are of: its elements and style are drawn.
    view: Option<ObjectId>,
    /// Goes when all are asked for, or the person stopped: the thread ends then.
    pictures: Option<Sender<Drawn>>,
    done: Receiver<Result<()>>,
    path: PathBuf,
}

impl Drop for Film {
    /// The thread of a film that is gone has nothing more to do.
    fn drop(&mut self) {
        self.written.stop.store(true, Ordering::Relaxed);
    }
}

/// What of a walk goes on in this tab.
#[derive(Default)]
pub(super) struct Filming {
    play: Option<Play>,
    film: Option<Film>,
    request: Option<PictureRequest>,
}

/// What the sky behind a picture of `frame` needs.
fn horizon(frame: &ViewFrame) -> Horizon {
    Horizon {
        up: frame.forward().z,
        half: match frame.projection() {
            Projection::Perspective { vertical_fov } => (vertical_fov / 2.0).tan(),
            Projection::Orthographic { .. } => 0.0,
        },
    }
}

/// Waits for the one picture and writes it.
fn write_picture(pictures: &Receiver<Drawn>, path: &Path, background: Background) -> Result<()> {
    let Ok((image, horizon)) = pictures.recv() else {
        return Err(stopped());
    };
    let mut image = image?;
    lay_behind(&mut image.rgba8, image.width, background, horizon);
    write_image(path, &image.rgba8, (image.width, image.height), false)
}

/// Waits for the pictures of `names`, [`STOPS`] for each, and writes them as a page.
fn write_presentation(
    pictures: &Receiver<Drawn>,
    p: &SavePresentation,
    (language, title, hint): (&str, &str, &str),
    names: Vec<String>,
    written: &Progress,
) -> Result<()> {
    let mut ways = Vec::new();
    for name in names {
        let mut way = Way {
            name,
            pictures: Vec::new(),
        };
        for _ in 0..STOPS {
            let Ok((image, horizon)) = pictures.recv() else {
                return Err(stopped());
            };
            let mut image = image?;
            lay_behind(&mut image.rgba8, image.width, p.background, horizon);
            way.pictures
                .push(jpeg(&image.rgba8, image.width, image.height)?);
            written.rows.fetch_add(1, Ordering::Relaxed);
        }
        ways.push(way);
    }
    let page = presentation::page((language, title, hint), (p.width, p.height), &ways);
    archbuilder_commands::export_file::write_path(Path::new(&p.path), page.as_bytes())
}

/// The cameras of a turn around what `camera` looks at, the first where it stands.
fn turn(camera: &Camera) -> Vec<ViewFrame> {
    let [x, y] = [0, 1].map(|k: usize| camera.eye[k] - camera.target[k]);
    (0..STOPS)
        .filter_map(|k| {
            #[allow(clippy::cast_precision_loss, reason = "a few dozen")]
            let (sin, cos) = (std::f64::consts::TAU * k as f64 / STOPS as f64).sin_cos();
            frame_of(&Camera {
                eye: [
                    camera.target[0] + x * cos - y * sin,
                    camera.target[1] + x * sin + y * cos,
                    camera.eye[2],
                ],
                ..*camera
            })
        })
        .collect()
}

/// Writes the pictures as they come as the frames of a video, beside the file first, so that a
/// video that is stopped leaves the one that was there.
fn write_video(
    pictures: &Receiver<Drawn>,
    path: &Path,
    p: &SaveVideo,
    (total, written): (usize, &Progress),
) -> Result<()> {
    let beside = path.with_extension("avi.part");
    let write = || {
        let file = archbuilder_commands::export_file::create_path(&beside)?;
        let mut video = Video::new(std::io::BufWriter::new(file), (p.width, p.height), p.rate)?;
        for _ in 0..total {
            let Ok((image, horizon)) = pictures.recv() else {
                return Err(stopped());
            };
            let mut image = image?;
            lay_behind(&mut image.rgba8, image.width, p.background, horizon);
            video.frame(&jpeg(&image.rgba8, image.width, image.height)?)?;
            written.rows.fetch_add(1, Ordering::Relaxed);
        }
        video.finish()?;
        archbuilder_commands::export_file::move_to(&beside, path)
    };
    let result = write();
    if result.is_err() {
        // Nothing is left of a video that has no end.
        let _ = std::fs::remove_file(&beside);
    }
    result
}

/// Puts white behind a plain, not premultiplied, picture.
fn on_white(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let a = u32::from(pixel[3]);
        for c in pixel.iter_mut() {
            *c = u8::try_from((u32::from(*c) * a + 255 * (255 - a)) / 255).unwrap_or(u8::MAX);
        }
        pixel[3] = 255;
    }
}

fn stopped() -> Error {
    Error::new(arc_base::error::codes::CANCELLED)
}

/// The parameters of `intent`. The command line gives every value as text: numbers and yes or no
/// are read out of it.
fn read<T: serde::de::DeserializeOwned>(intent: &Intent) -> Result<T> {
    let mut params = intent.params.clone();
    for (key, value) in &mut params {
        let read = value
            .as_str()
            .filter(|_| !["path", "sky", "photo", "time", "date"].contains(&key.as_str()))
            .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
            .filter(|v| v.is_number() || v.is_boolean());
        if let Some(read) = read {
            *value = read;
        }
    }
    serde_json::from_value(params.into()).map_err(|e| Error::new(PARAMS_INVALID).with_source(e))
}

impl WallInteraction {
    /// The view of the 3D view of the viewport; a drawing says why there is no picture of it.
    fn view_3d(&mut self, cx: &InteractionContext<'_>) -> Option<Option<ObjectId>> {
        let shown = self.habits.shown_3d.map(|s| s.view);
        if shown.is_none() {
            self.say(cx, NOT_3D.message_id, &[]);
        }
        shown
    }

    /// Adds the camera of the viewport to the walk of the open 3D view. The default 3D view keeps
    /// none: the first camera makes a saved one.
    pub(super) fn add_camera(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        let Some(shown) = self.view_3d(cx) else {
            return Ok(());
        };
        let count = if let Some(view) = shown {
            let camera = camera_of(cx.camera());
            self.run(
                cx,
                VIEW_SET_WALK,
                serde_json::json!({
                    "view": view.to_string(), "eye": camera.eye, "target": camera.target,
                }),
            )?;
            mv::settings(&cx.document()?.snapshot(), view)
                .and_then(|v| v.walk)
                .map_or(1, |w| w.cameras.len())
        } else {
            self.new_view_3d(cx)?;
            1
        };
        let count = arc_base::error::Value::Int(i64::try_from(count).unwrap_or(0));
        self.say(cx, CAMERA_ADDED.message_id, &[("count", count)]);
        Ok(())
    }

    /// Plays the walk of the open 3D view, else the newest walk of the project, which it opens;
    /// a walk that plays stops.
    pub(super) fn play(&mut self, cx: &InteractionContext<'_>) -> Result<()> {
        if self.stop_play() {
            return Ok(());
        }
        let snapshot = cx.document()?.snapshot();
        let open = self
            .habits
            .shown_3d
            .and_then(|s| s.view)
            .and_then(|id| Some((id, Route::of(&mv::settings(&snapshot, id)?)?)));
        let found = open.or_else(|| {
            spatial::objects(&snapshot, MODEL_VIEW)
                .iter()
                .filter_map(|o| Some((o.id, Route::of(&ModelView::from_values(&o.values)?)?)))
                .max_by_key(|(id, _)| *id)
        });
        let Some((view, route)) = found else {
            self.say(cx, NO_WALK.message_id, &[]);
            return Ok(());
        };
        let back = if self.habits.model == Some(view) {
            *cx.camera()
        } else {
            let intent = Intent::new(ui::OPEN_VIEW).with("view", view.to_string());
            self.open_view(cx, &intent)?;
            route
                .at(0.0)
                .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?
        };
        self.habits.filming.play = Some(Play {
            route,
            started: Instant::now(),
            view: Some(view),
            back,
        });
        Ok(())
    }

    /// Ends the walk that plays, with the camera there was before. Whether one played.
    fn stop_play(&mut self) -> bool {
        let Some(play) = self.habits.filming.play.take() else {
            return false;
        };
        if self.habits.model == play.view {
            self.habits.view = Some(ViewRequest::Follow(play.back));
        }
        true
    }

    /// Escape ends the walk that plays, else the video that is being saved. Whether one of them
    /// went on.
    pub(super) fn stop_filming(&mut self, cx: &InteractionContext<'_>) -> bool {
        if self.stop_play() {
            return true;
        }
        if self.habits.filming.film.take().is_none() {
            return false;
        }
        self.say(cx, STOPPED.message_id, &[]);
        true
    }

    /// Saves the 3D view as the picture `intent` names.
    pub(super) fn save_image(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Result<()> {
        let mut p: SaveImage = read(intent)?;
        if p.around {
            p.height = p.width / 2;
            if p.rendering == Rendering::View {
                p.rendering = Rendering::Draft;
            }
        }
        // A photograph is no drawing: the model in it is photorealistic too.
        if p.photo.is_some() && p.rendering == Rendering::View {
            p.rendering = Rendering::Draft;
        }
        p.check()?;
        let height = p.height;
        let shown = if p.camera.is_some() {
            Some(self.habits.shown_3d.and_then(|s| s.view))
        } else {
            self.view_3d(cx)
        };
        let Some(view) = shown else {
            return Ok(());
        };
        let path = PathBuf::from(&p.path);
        let to = path.clone();
        if let Some(paths) = p.rendering.paths() {
            let write = self.traced(cx, p, paths)?;
            // Rows of the picture take the place of frames; the viewport draws none of them.
            self.film(
                Vec::new(),
                ((0, 0), usize::try_from(height).unwrap_or(1), view),
                path,
                write,
            );
            if let Some(film) = &mut self.habits.filming.film {
                film.pictures = None;
            }
            return Ok(());
        }
        self.film(
            vec![*cx.camera()],
            ((p.width, p.height), 1, view),
            path,
            move |pictures, _| write_picture(pictures, &to, p.background),
        );
        Ok(())
    }

    /// What puts the photorealistic picture `p` of the open 3D view together and writes it.
    fn traced(
        &self,
        cx: &InteractionContext<'_>,
        p: SaveImage,
        paths: Paths,
    ) -> Result<impl FnOnce(&Receiver<Drawn>, &Progress) -> Result<()> + Send + 'static> {
        let snapshot = cx.document()?.snapshot();
        let look = self.habits.shown_3d.map(|s| s.look).unwrap_or_default();
        let lists = &self.habits.lists;
        let mut sun = look.sun;
        if let Some(time) = p.time.as_deref().and_then(parse_time) {
            sun.time = time;
        }
        if let Some(date) = p.date.as_deref().and_then(parse_date) {
            sun.date = date;
        }
        let mut shown = Shown {
            hidden: lists.hidden.iter().copied().collect(),
            isolated: lists.isolated.as_ref().map(|l| l.iter().copied().collect()),
            sun: archbuilder_model::sun::toward(self.habits.true_north, &sun),
            section: (self.habits.section.as_ref())
                .and_then(|s| s.volume.as_ref())
                .map(|b| [[b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]]),
            sky: p.background == Background::Sky && p.photo.is_none(),
            air: Air {
                clouds: p.clouds,
                picture: None,
                turn: p.sky_turn.to_radians(),
            },
        };
        if p.photo.is_some() {
            // The ground is that of the photograph.
            let terrain = spatial::objects(&snapshot, archbuilder_model::types::TERRAIN);
            shown.hidden.extend(terrain.iter().map(|o| o.id));
        }
        let frame = match &p.camera {
            Some(c) => frame_of(&Camera {
                eye: c.eye,
                target: c.target,
                perspective: true,
                fov: c.fov,
            })
            .ok_or_else(|| Error::new(PARAMS_INVALID))?,
            None => *cx.camera(),
        };
        let camera = traced::View {
            around: p.around,
            ..photo::view(&frame)
        };
        Ok(move |_: &Receiver<Drawn>, progress: &Progress| {
            if let Some(sky) = &p.sky {
                shown.air.picture = Some(Arc::new(Backdrop::read(Path::new(sky))?));
            }
            let behind = (p.photo.as_ref())
                .map(|f| traced::Photograph::read(Path::new(f), p.width.max(p.height)))
                .transpose()?;
            let mut scene = photo::scene(&snapshot, &shown, &progress.stop)?;
            if look.entourage {
                let [_, right, _] = camera.axes;
                archbuilder_io::entourage::people(&snapshot, &mut scene, right);
            }
            let size = (behind.as_ref()).map_or((p.width, p.height), |b| (b.width, b.height));
            let mut rgba = traced::render(&scene, &camera, size, paths, progress)?;
            if let Some(behind) = behind {
                rgba = behind.behind(&rgba, &scene, &camera, p.ground);
            }
            if p.background == Background::White {
                on_white(&mut rgba);
            }
            write_image(Path::new(&p.path), &rgba, size, p.around)
        })
    }

    /// Saves the walk of the open 3D view as the video `intent` names.
    pub(super) fn save_video(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Result<()> {
        let p: SaveVideo = read(intent)?;
        p.check()?;
        let Some(view) = self.view_3d(cx) else {
            return Ok(());
        };
        let snapshot = cx.document()?.snapshot();
        let Some(route) = view
            .and_then(|id| mv::settings(&snapshot, id))
            .and_then(|v| Route::of(&v))
        else {
            self.say(cx, NO_WALK.message_id, &[]);
            return Ok(());
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most 600 seconds of 60 frames"
        )]
        let total = (route.walk.seconds * f64::from(p.rate)).round().max(2.0) as usize;
        let path = PathBuf::from(&p.path);
        let to = path.clone();
        self.film(
            route.stops(total),
            ((p.width, p.height), total, view),
            path,
            move |pictures, written| write_video(pictures, &to, &p, (total, written)),
        );
        Ok(())
    }

    /// Saves the open 3D view as a page for the browser, with its walk when it has one.
    pub(super) fn save_presentation(
        &mut self,
        cx: &InteractionContext<'_>,
        intent: &Intent,
    ) -> Result<()> {
        let p: SavePresentation = read(intent)?;
        p.check()?;
        let Some(view) = self.view_3d(cx) else {
            return Ok(());
        };
        let snapshot = cx.document()?.snapshot();
        let route = view
            .and_then(|id| mv::settings(&snapshot, id))
            .and_then(|v| Route::of(&v));
        let language = cx.language().to_owned();
        let mut say = |m: &Message| {
            self.localizer(&language)
                .map_or_else(String::new, |l| l.format(m.message_id, &[]).text)
        };
        let hint = say(&HOW);
        let mut names = vec![say(&TURNS)];
        let mut cameras = turn(&camera_of(cx.camera()));
        if let Some(route) = route {
            names.push(say(&WALKS));
            cameras.extend(route.stops(STOPS));
        }
        let path = PathBuf::from(&p.path);
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.film(
            cameras,
            ((p.width, p.height), names.len() * STOPS, view),
            path,
            move |pictures, written| {
                write_presentation(pictures, &p, (&language, &title, &hint), names, written)
            },
        );
        Ok(())
    }

    fn film(
        &mut self,
        cameras: Vec<ViewFrame>,
        (size, total, view): ((u32, u32), usize, Option<ObjectId>),
        path: PathBuf,
        write: impl FnOnce(&Receiver<Drawn>, &Progress) -> Result<()> + Send + 'static,
    ) {
        self.stop_play();
        let (pictures, drawn) = channel();
        let (finished, done) = channel();
        let written = Arc::new(Progress::default());
        let count = Arc::clone(&written);
        std::thread::spawn(move || {
            // Nobody waits for the end of a film the person stopped.
            let _ = finished.send(write(&drawn, &count));
        });
        self.habits.filming.film = Some(Film {
            cameras,
            size,
            next: 0,
            written,
            total,
            view,
            pictures: Some(pictures),
            done,
            path,
        });
    }

    /// The step of a frame: the next camera of the walk that plays, the next picture of a film
    /// and the end of either.
    pub(super) fn film_frame(&mut self, cx: &InteractionContext<'_>) {
        if let Some(play) = &self.habits.filming.play {
            let t = play.started.elapsed().as_secs_f64() / play.route.walk.seconds;
            let next = play.route.at(t).filter(|_| self.habits.model == play.view);
            match next {
                Some(frame) if t <= 1.0 => self.habits.view = Some(ViewRequest::Follow(frame)),
                _ => {
                    self.stop_play();
                }
            }
        }
        crate::film_window::set_playing(self.habits.filming.play.is_some());
        let Some(film) = &mut self.habits.filming.film else {
            return;
        };
        match film.done.try_recv() {
            Ok(result) => {
                let path = film.path.display().to_string();
                self.habits.filming.film = None;
                match result {
                    Ok(()) => self.say(cx, SAVED.message_id, &[("path", path.into())]),
                    Err(e) => self.notice_error(cx, &e),
                }
                return;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.habits.filming.film = None;
                self.notice_error(cx, &stopped());
                return;
            }
        }
        // Another view would draw other elements into the rest of the video.
        if self.habits.shown_3d.map(|s| s.view) != Some(film.view) {
            if film.pictures.is_some() {
                self.stop_filming(cx);
            }
            return;
        }
        if film.next >= film.written.rows.load(Ordering::Relaxed) + AHEAD {
            return;
        }
        let Some(pictures) = film.pictures.clone() else {
            return;
        };
        let Some(frame) = film.cameras.get(film.next).copied() else {
            self.habits.filming.film = None;
            return;
        };
        film.next += 1;
        if film.next >= film.total {
            film.pictures = None;
        }
        self.habits.filming.request = Some(PictureRequest {
            frame,
            width: film.size.0,
            height: film.size.1,
            background: Color::new(1.0, 1.0, 1.0, 0.0),
            done: Box::new(move |image| {
                let _ = pictures.send((image, horizon(&frame)));
            }),
        });
    }

    /// The picture the viewport draws next.
    pub(super) fn next_picture(&mut self) -> Option<PictureRequest> {
        self.habits.filming.request.take()
    }

    /// Whether frames follow each other without input.
    pub(super) fn filming(&self) -> bool {
        self.habits.filming.play.is_some() || self.habits.filming.film.is_some()
    }

    /// What the banner says while a walk plays or a video is saved.
    pub(super) fn film_banner(&mut self, cx: &InteractionContext<'_>) -> Option<String> {
        let filming = &self.habits.filming;
        let number = |n: usize| arc_base::error::Value::Int(i64::try_from(n).unwrap_or(0));
        let (message, args) = if filming.play.is_some() {
            (&PLAYING, Vec::new())
        } else {
            let film = filming.film.as_ref().filter(|f| f.total > 1)?;
            let written = film.written.rows.load(Ordering::Relaxed);
            // No picture is asked of the viewport for a photorealistic one: its size is none.
            if film.size.0 == 0 {
                let percent = 100 * written / film.total.max(1);
                (&TRACING, vec![("percent", number(percent))])
            } else {
                (
                    &SAVING,
                    vec![("done", number(written)), ("total", number(film.total))],
                )
            }
        };
        let localizer = self.localizer(cx.language())?;
        Some(localizer.format(message.message_id, &args).text)
    }
}
