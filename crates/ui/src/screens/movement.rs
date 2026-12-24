//! The exercise done by a 3D body: the figure at the top of the exercise
//! page and of the technique sheet, for the exercises that have a movement.
//!
//! A thread of its own draws the pictures; the interface only shows the
//! last one. Playing is driven by the painter: a picture is asked for once
//! the one before it was on screen, so nothing is drawn while the view is
//! scrolled away, covered or the app is in the background.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freya::engine::prelude::{
    AlphaType, ColorType, FilterMode, ISize, Image, ImageInfo, MipmapMode, Paint, SamplingOptions,
    SkData, SkRect, raster_from_data,
};
use freya::prelude::*;
use myos_app::training::ExerciseDetail;
use myos_core::muscle::MuscleRole;
use myos_core::profile::Sex;
use myos_motion::{BodyShape, FormatError, Movement, Paints, Renderer, Rgb, Scene, Timing, View};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::technique;
use crate::context::use_data;

/// Time between pictures while the movement plays: the rate it was made at.
const PLAYING: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// Time between pictures while a paused body turns.
const TURNING: Duration = Duration::from_millis(16);
/// The movement never jumps further than this after a stall.
const LONGEST_STEP: Duration = Duration::from_millis(100);
/// Degrees the body turns per logical pixel dragged.
const DEGREES_PER_PX: f32 = 0.6;
/// How fast the body reaches the side asked for, per second.
const TURN_RATE: f32 = 12.;
/// Closer than this, degrees, the turn is over.
const TURN_DONE: f32 = 0.4;
/// Pixels per logical pixel while playing, best first: a device that needs
/// more than [`FRAME_BUDGET`] per picture goes one down.
const SHARPNESS: [f32; 4] = [2., 1.5, 1.25, 1.];
/// Pixels per logical pixel of a still, at most.
const STILL_SHARPNESS: f32 = 3.;
/// Drawing time per picture that still shows it on time. Phones lower
/// their clock to the work they are given, so a picture takes most of its
/// turn whatever its size: only one about to miss it is too large.
const FRAME_BUDGET: Duration = Duration::from_millis(30);
/// Pictures averaged before the sharpness goes down.
const TRIAL: u32 = 30;
/// Time between two log lines with the cost of a picture.
const REPORT_EVERY: Duration = Duration::from_secs(4);
/// Room a horizontal drag has, so it never runs into an end.
const ENDLESS: f64 = 1e6;
/// Mouse travel before a press becomes a turn, logical pixels.
const MOUSE_SLOP: f64 = 4.;

/// The movement of `detail`'s exercise, when it has one and this device
/// knows which muscles it works.
#[must_use]
pub fn of(detail: &ExerciseDetail) -> Option<Movement> {
    detail.definition.as_ref()?;
    Movement::of(detail.exercise.id)
}

/// The figure of `detail`: its movement `height` tall when it has one, else
/// `still`. `covered` is whether something lies over the figure.
#[must_use]
pub fn figure(
    detail: &ExerciseDetail,
    height: f32,
    covered: bool,
    still: impl FnOnce() -> Element,
) -> Element {
    let Some(movement) = of(detail) else {
        return still();
    };
    MovementView {
        movement,
        detail: detail.clone(),
        height,
        covered,
    }
    .into_element()
}

fn rgb(color: Color) -> Rgb {
    [color.r(), color.g(), color.b()]
}

/// The body and the equipment in the colours of the theme, with the
/// exercise's own muscles lit.
fn paints(detail: &ExerciseDetail, dark: bool, palette: &ui::Palette) -> Paints {
    Paints {
        skin: [0xD4, 0xD9, 0xDF],
        fabric: [0x40, 0x4A, 0x58],
        primary: rgb(palette.accent),
        secondary: rgb(palette.map_levels[2]),
        equipment: [
            [0x46, 0x50, 0x5C],
            rgb(palette.accent),
            [0x56, 0x62, 0x71],
            [0x2B, 0x31, 0x3A],
            [0xC4, 0xD0, 0xDE],
        ],
        shadow: ([0, 0, 0], if dark { 120 } else { 60 }),
        primary_muscles: technique::muscles_of(detail, MuscleRole::Primary),
        secondary_muscles: technique::muscles_of(detail, MuscleRole::Secondary),
    }
}

/// `degrees` between -180 and 180.
fn half_turn(degrees: f32) -> f32 {
    (degrees + 180.).rem_euclid(360.) - 180.
}

/// The sides offered, in the order of the control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Front,
    Profile,
    Back,
}

impl Side {
    const ALL: [Self; 3] = [Self::Front, Self::Profile, Self::Back];

    /// The side a body turned by `yaw` shows most of.
    fn facing(yaw: f32) -> Self {
        let turned = half_turn(yaw).abs();
        if turned < 45. {
            Self::Front
        } else if turned <= 135. {
            Self::Profile
        } else {
            Self::Back
        }
    }

    /// The angle that shows it, on the same flank as `best`.
    fn yaw(self, best: f32) -> f32 {
        match self {
            Self::Front => 0.,
            Self::Profile => 90_f32.copysign(half_turn(best)),
            Self::Back => 180.,
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Front => "movement-front",
            Self::Profile => "movement-side",
            Self::Back => "movement-back",
        }
    }
}

/// Where the body should be turned to.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Turn {
    yaw: f32,
    /// A finger holds it: follow at once instead of easing.
    held: bool,
}

/// A picture to draw.
#[derive(Debug, Clone, PartialEq)]
struct Shot {
    seconds: f32,
    view: View,
    paints: Rc<Paints>,
}

/// A [`Shot`] on its way to the drawing thread.
struct Order {
    seconds: f32,
    view: View,
    paints: Paints,
    /// When the picture is due on screen.
    due: Instant,
}

/// A picture drawn.
struct Drawn {
    image: Option<Image>,
    /// Top left corner in the view, pixels.
    corner: (f32, f32),
    /// Size of the view it was drawn for, pixels.
    view: (f32, f32),
    timing: Timing,
}

/// Draw every order until the view goes away.
fn draw_orders(
    movement: Movement,
    shape: BodyShape,
    orders: &flume::Receiver<Order>,
    pictures: &flume::Sender<Result<Drawn, FormatError>>,
) {
    let scene = match Scene::load(movement, shape) {
        Ok(scene) => scene,
        Err(error) => {
            // A view already gone needs no answer.
            let _ = pictures.send(Err(error));
            return;
        }
    };
    let mut renderer = Renderer::default();
    for order in orders {
        let (picture, timing) = renderer.draw(&scene, order.seconds, order.view, &order.paints);
        let info = ImageInfo::new(
            ISize::new(picture.width as i32, picture.height as i32),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None,
        );
        let row = picture.width * 4;
        let drawn = Drawn {
            image: raster_from_data(&info, SkData::new_with_owner(picture.pixels), row),
            corner: (picture.left as f32, picture.top as f32),
            view: (order.view.width as f32, order.view.height as f32),
            timing,
        };
        // Held back until it is due, so pictures come at an even pace
        // whatever each one cost.
        if let Some(early) = order.due.checked_duration_since(Instant::now()) {
            std::thread::sleep(early);
        }
        if pictures.send(Ok(drawn)).is_err() {
            return;
        }
    }
}

/// What the painter tells the player.
struct Stage {
    /// Logical size of the view and the pixels per logical pixel.
    area: Cell<Option<(Size2D, f32)>>,
    /// The last picture published was on screen.
    seen: Cell<bool>,
    wake: flume::Sender<()>,
}

impl Stage {
    /// Look at what changed. A wake already waiting is enough.
    fn wake(&self) {
        let _ = self.wake.try_send(());
    }
}

/// Average cost of the pictures of a stretch of playing.
#[derive(Default)]
struct Cost {
    pictures: u32,
    timing: Timing,
}

impl Cost {
    fn add(&mut self, timing: Timing) {
        self.pictures += 1;
        self.timing.skin += timing.skin;
        self.timing.raster += timing.raster;
        self.timing.resolve += timing.resolve;
    }

    fn mean(&self, total: Duration) -> Duration {
        total / self.pictures.max(1)
    }
}

/// The controls and the picture of one view.
#[derive(Clone, Copy, PartialEq)]
struct Controls {
    playing: State<bool>,
    turn: State<Turn>,
    covered: State<bool>,
    paints: State<Paints>,
    picture: State<Option<Rc<Drawn>>>,
    failed: State<bool>,
}

/// Keep the picture of `controls` up to date for as long as the view lives.
#[expect(
    clippy::future_not_send,
    reason = "runs on the interface thread, where the states live"
)]
async fn play(
    movement: Movement,
    shape: BodyShape,
    (pitch, start): (f32, f32),
    controls: Box<Controls>,
    stage: Rc<Stage>,
    woken: flume::Receiver<()>,
) {
    let mut controls = *controls;
    let (orders, inbox) = flume::unbounded();
    let (outbox, pictures) = flume::unbounded();
    let thread = std::thread::Builder::new()
        .name("movement".into())
        .spawn(move || draw_orders(movement, shape, &inbox, &outbox));
    if let Err(error) = thread {
        log::error!("no thread to draw {}: {error}", movement.slug());
        controls.failed.set(true);
        return;
    }
    let mut seconds = start;
    let mut yaw = controls.turn.peek().yaw;
    let mut last: Option<Shot> = None;
    let mut due = Instant::now();
    let mut level = 0;
    let mut trial = Cost::default();
    let mut report = (Cost::default(), Instant::now());
    loop {
        let playing = *controls.playing.peek() && !*controls.covered.peek();
        let Some((area, density)) = stage.area.get().filter(|_| stage.seen.get()) else {
            if woken.recv_async().await.is_err() {
                return;
            }
            continue;
        };
        let turn = *controls.turn.peek();
        let turning = (turn.yaw - yaw).abs() > 0.;
        let next = (due + if playing { PLAYING } else { TURNING }).max(Instant::now());
        let step = next.saturating_duration_since(due).min(LONGEST_STEP);
        if turning {
            let left = turn.yaw - yaw;
            yaw = if turn.held || left.abs() < TURN_DONE {
                turn.yaw
            } else {
                (left * (-TURN_RATE * step.as_secs_f32()).exp()).mul_add(-1., turn.yaw)
            };
        }
        if playing {
            seconds += step.as_secs_f32();
        }
        let sharpness = if playing || turning {
            density.min(SHARPNESS[level])
        } else {
            density.min(STILL_SHARPNESS)
        };
        let shot = Shot {
            seconds,
            view: View {
                yaw,
                pitch,
                width: (area.width * sharpness).round() as usize,
                height: (area.height * sharpness).round() as usize,
            },
            paints: match &last {
                Some(last) if *last.paints == *controls.paints.peek() => last.paints.clone(),
                _ => Rc::new(controls.paints.peek().clone()),
            },
        };
        if last.as_ref() == Some(&shot) {
            if woken.recv_async().await.is_err() {
                return;
            }
            continue;
        }
        due = next;
        let order = Order {
            seconds,
            view: shot.view,
            paints: Paints::clone(&shot.paints),
            due,
        };
        if orders.send(order).is_err() {
            return;
        }
        let drawn = match pictures.recv_async().await {
            Ok(Ok(drawn)) => drawn,
            Ok(Err(error)) => {
                log::error!("the movement {} cannot be read: {error}", movement.slug());
                controls.failed.set(true);
                return;
            }
            Err(flume::RecvError::Disconnected) => return,
        };
        if playing {
            trial.add(drawn.timing);
            report.0.add(drawn.timing);
        } else {
            trial = Cost::default();
            report = (Cost::default(), Instant::now());
        }
        if trial.pictures >= TRIAL {
            let mean = trial.mean(trial.timing.total());
            if mean > FRAME_BUDGET && level + 1 < SHARPNESS.len() {
                level += 1;
                log::debug!(
                    "movement {}: {mean:.1?} a picture, drawing at {}x from here",
                    movement.slug(),
                    SHARPNESS[level]
                );
            }
            trial = Cost::default();
        }
        if report.1.elapsed() >= REPORT_EVERY {
            let (cost, since) = &report;
            log::debug!(
                "movement {}: {:.1} pictures/s at {}x{}, {:.2?} each (skin {:.2?}, raster {:.2?}, resolve {:.2?})",
                movement.slug(),
                f64::from(cost.pictures) / since.elapsed().as_secs_f64(),
                shot.view.width,
                shot.view.height,
                cost.mean(cost.timing.total()),
                cost.mean(cost.timing.skin),
                cost.mean(cost.timing.raster),
                cost.mean(cost.timing.resolve),
            );
            report = (Cost::default(), Instant::now());
        }
        last = Some(shot);
        stage.seen.set(false);
        controls.picture.set(Some(Rc::new(drawn)));
    }
}

/// Paints `picture` over the whole view and tells the player it was seen.
fn painter(picture: Option<Rc<Drawn>>, stage: Rc<Stage>) -> RenderCallback {
    RenderCallback::new(move |ctx: &mut FillRenderContext| {
        if let RenderTarget::Background { canvas, .. } = &ctx.target
            && let Some(drawn) = &picture
            && let Some(image) = &drawn.image
        {
            let (x, y) = (
                ctx.size.width / drawn.view.0.max(1.),
                ctx.size.height / drawn.view.1.max(1.),
            );
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            canvas.draw_image_rect_with_sampling_options(
                image,
                None,
                SkRect::from_xywh(
                    drawn.corner.0 * x,
                    drawn.corner.1 * y,
                    image.width() as f32 * x,
                    image.height() as f32 * y,
                ),
                SamplingOptions::new(FilterMode::Linear, MipmapMode::None),
                &paint,
            );
        }
        stage.area.set(Some((ctx.size, ctx.scale_factor as f32)));
        stage.seen.set(true);
        stage.wake();
    })
}

/// A movement on the body of the user's profile.
#[derive(Clone, PartialEq)]
struct MovementView {
    movement: Movement,
    detail: ExerciseDetail,
    height: f32,
    covered: bool,
}

impl Component for MovementView {
    fn render(&self) -> impl IntoElement {
        let sex = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.profile.sex)
        });
        let shape = if sex() == Some(Sex::Female) {
            BodyShape::Female
        } else {
            BodyShape::Male
        };
        let framing = self.movement.clip().map(|clip| {
            let middle = clip.frames as f32 / f32::from(clip.fps.max(1)) / 2.;
            (clip.framing.yaw, clip.framing.pitch, middle)
        });
        // The key starts another exercise or body afresh.
        rect()
            .key((self.movement, shape))
            .width(Size::fill())
            .child(match framing {
                Ok((yaw, pitch, middle)) => Player {
                    movement: self.movement,
                    shape,
                    detail: self.detail.clone(),
                    height: self.height,
                    covered: self.covered,
                    yaw,
                    pitch,
                    middle,
                }
                .into_element(),
                Err(error) => {
                    log::error!(
                        "the movement {} cannot be read: {error}",
                        self.movement.slug()
                    );
                    flat(&self.detail, self.height)
                }
            })
    }
}

/// The flat figures, for a movement that cannot be shown.
fn flat(detail: &ExerciseDetail, height: f32) -> Element {
    technique::figures(detail, height * 0.52, height)
}

#[derive(Clone, PartialEq)]
struct Player {
    movement: Movement,
    shape: BodyShape,
    detail: ExerciseDetail,
    height: f32,
    covered: bool,
    /// Angles it is best seen from, degrees.
    yaw: f32,
    pitch: f32,
    /// Its middle, seconds: the instant a still shows, since the ends are
    /// the starting position.
    middle: f32,
}

impl Component for Player {
    fn render(&self) -> impl IntoElement {
        let theme = ui::use_theme();
        let palette = theme.palette;
        let calm = ui::use_reduced_motion();
        let wanted = paints(
            &self.detail,
            theme.appearance == ui::Appearance::Dark,
            palette,
        );
        let covered = use_reactive(&self.covered);
        let colours = use_reactive(&wanted);
        let start = Turn {
            yaw: self.yaw,
            held: false,
        };
        let mut controls = Controls {
            playing: use_state(|| !calm),
            turn: use_state(|| start),
            covered,
            paints: colours,
            picture: use_state(|| None),
            failed: use_state(|| false),
        };
        let (movement, shape, pitch) = (self.movement, self.shape, self.pitch);
        let from = if calm { self.middle } else { 0. };
        let stage = use_hook(move || {
            let (wake, woken) = flume::bounded(1);
            let stage = Rc::new(Stage {
                area: Cell::new(None),
                seen: Cell::new(false),
                wake,
            });
            spawn(play(
                movement,
                shape,
                (pitch, from),
                Box::new(controls),
                stage.clone(),
                woken,
            ));
            stage
        });
        let changed = stage.clone();
        use_side_effect(move || {
            let _ = (
                *controls.playing.read(),
                *controls.turn.read(),
                *controls.covered.read(),
            );
            let _ = controls.paints.read();
            changed.wake();
        });
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let mut touch = use_touch_drag(a11y_id);
        // Where the mouse went down or was last, and whether it turns the
        // body already.
        let mut mouse = use_state(|| None::<(f64, bool)>);
        let (width, height) = stage.area.get().map_or_else(
            || (1., f64::from(self.height)),
            |(area, _)| (f64::from(area.width), f64::from(area.height)),
        );
        let mut drag = move |dx: f64| {
            let turn = *controls.turn.peek();
            controls.turn.set(Turn {
                // What faces the viewer follows the finger.
                yaw: (dx as f32).mul_add(-DEGREES_PER_PX, turn.yaw),
                held: true,
            });
        };

        if (controls.failed)() {
            return flat(&self.detail, self.height);
        }

        let playing = (controls.playing)();
        let name = self
            .detail
            .exercise
            .name
            .clone()
            .unwrap_or_else(|| common::t("exercise-unnamed"));
        let label = if playing {
            istmo_i18n::t!("movement-pause", name = name)
        } else {
            istmo_i18n::t!("movement-play", name = name)
        };
        let view = rect()
            .width(Size::fill())
            .height(Size::px(self.height))
            .background(painter(controls.picture.read().clone(), stage))
            .corner_radius(16.)
            .cursor(CursorIcon::Pointer)
            .a11y_id(a11y_id)
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .a11y_alt(label)
            .maybe(focus() == Focus::Keyboard, |el| {
                el.border(
                    Border::new()
                        .fill(palette.accent)
                        .width(ui::Stroke::STRONG)
                        .alignment(BorderAlignment::Inner),
                )
            })
            .on_pointer_down(move |e: Event<PointerEventData>| match e.data() {
                // Room sideways only: a vertical drag goes to the page.
                PointerEventData::Touch(finger) => {
                    touch.press(
                        finger.finger_id,
                        finger.global_location,
                        ScrollPoint::new(ENDLESS, 0.),
                        ScrollSize::new(2_f64.mul_add(ENDLESS, width), height),
                        ScrollSize::new(width, height),
                    );
                }
                PointerEventData::Mouse(data) if data.button == Some(MouseButton::Left) => {
                    mouse.set(Some((data.global_location.x, false)));
                }
                PointerEventData::Mouse(_) => {}
            })
            .on_capture_global_pointer_move(move |e: Event<PointerEventData>| match e.data() {
                PointerEventData::Touch(finger) => {
                    if let Some(delta) = touch.movement(finger.finger_id, finger.global_location) {
                        e.prevent_default();
                        drag(-delta.x);
                    }
                }
                PointerEventData::Mouse(data) => {
                    let Some((from, turning)) = *mouse.peek() else {
                        return;
                    };
                    let dx = data.global_location.x - from;
                    if turning || dx.abs() >= MOUSE_SLOP {
                        mouse.set(Some((data.global_location.x, true)));
                        drag(dx);
                    }
                }
            })
            .on_capture_global_pointer_up(move |e: Event<PointerEventData>| {
                // The end of a turn is not a tap.
                let turned = match e.data() {
                    PointerEventData::Touch(finger) => touch.release(finger.finger_id),
                    PointerEventData::Mouse(_) => {
                        let turned = mouse.peek().is_some_and(|(_, turning)| turning);
                        mouse.set_if_modified(None);
                        turned
                    }
                };
                if turned {
                    e.prevent_default();
                }
            })
            .on_touch_cancel(move |e: Event<TouchEventData>| touch.cancel(e.finger_id))
            .on_all_press(move |e: Event<PressEventData>| {
                let meant = match e.data() {
                    PressEventData::Mouse(data) => data.button == Some(MouseButton::Left),
                    PressEventData::Keyboard(_) => ui::keyboard_navigation(),
                    PressEventData::Touch(_) | PressEventData::Accessibility(_) => true,
                };
                if meant {
                    controls.playing.toggle();
                }
            })
            .maybe_child((!playing).then(|| {
                rect()
                    .position(Position::new_absolute().right(0.).top(0.))
                    .width(Size::px(ui::Dimen::ICON_BUTTON))
                    .height(Size::px(ui::Dimen::ICON_BUTTON))
                    .corner_radius(ui::Dimen::ICON_BUTTON / 2.)
                    .background(palette.surface_raised)
                    .center()
                    .child(ui::Icon::new(IconName::Play).size(20.).color(palette.ink))
            }));
        let best = self.yaw;
        let shown = Side::facing((controls.turn)().yaw);
        let sides = ui::SegmentedControl::new(
            Side::ALL
                .iter()
                .map(|side| common::t(side.message()).into())
                .collect(),
            Side::ALL
                .iter()
                .position(|side| *side == shown)
                .unwrap_or_default(),
        )
        .on_select(move |index: usize| {
            if let Some(side) = Side::ALL.get(index) {
                let yaw = controls.turn.peek().yaw;
                controls.turn.set(Turn {
                    // The short way round.
                    yaw: yaw + half_turn(side.yaw(best) - yaw),
                    held: calm,
                });
            }
        });
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .child(view)
            .child(sides)
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Side, half_turn};

    #[test]
    fn a_side_is_the_nearest_quarter() {
        for (yaw, side) in [
            (0., Side::Front),
            (-35., Side::Front),
            (60., Side::Profile),
            (-90., Side::Profile),
            (270., Side::Profile),
            (180., Side::Back),
            (-540., Side::Back),
            (725., Side::Front),
        ] {
            assert_eq!(Side::facing(yaw), side, "{yaw}");
        }
    }

    #[test]
    fn every_side_faces_itself_from_either_flank() {
        for best in [-40., 0., 35., 100.] {
            for side in Side::ALL {
                assert_eq!(Side::facing(side.yaw(best)), side);
            }
        }
        assert!((half_turn(side_from(-40.)) + 90.).abs() < f32::EPSILON);
    }

    fn side_from(best: f32) -> f32 {
        Side::Profile.yaw(best)
    }
}
