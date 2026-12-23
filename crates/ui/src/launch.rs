//! The window while the app starts.
//!
//! Opening the database (its key comes from the platform's secret store),
//! attaching the reference files and bringing the derived caches up to
//! date take long enough on a phone to keep the first frame waiting, so the
//! shell does them on a background thread. The window opens at once on
//! [`LaunchRoot`]: the brand on the ground with a slim progress line
//! (Penpot's brand: the lockup, lime only in the mark), and the screens
//! ([`crate::Root`]) replace it once the shell hands over a [`ShellInit`]
//! through the [`Starter`]. No screen exists before that, so none can read
//! the database before it is open.

use std::cell::RefCell;
use std::rc::Rc;

use freya::animation::{AnimNum, Ease, Function, OnCreation, OnFinish, use_animation};
use freya::prelude::*;
use myos_uikit::{self as ui, Environment, ThemeMode};

use crate::context::{Shell, ShellInit};
use crate::screens::common::t;

/// Builds the screens' [`ShellInit`] on the UI thread (device services
/// that belong to it are made there); everything it captures was prepared
/// on the starting thread.
pub type Started = Box<dyn FnOnce() -> ShellInit + Send>;

/// The window's root context while the app starts: the environment the
/// loading screen is drawn in and where the started shell arrives.
#[derive(Clone)]
pub struct Launch(Rc<LaunchParts>);

struct LaunchParts {
    environment: Environment,
    theme: ThemeMode,
    started: RefCell<Option<flume::Receiver<Started>>>,
}

impl PartialEq for Launch {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Where the starting thread hands the shell over.
#[derive(Debug, Clone)]
pub struct Starter(flume::Sender<Started>);

impl Starter {
    /// The app is ready: the window builds the screens with `started`.
    pub fn ready(self, started: Started) {
        if self.0.send(started).is_err() {
            log::debug!("the window closed before the app was ready");
        }
    }
}

impl Launch {
    /// A launch drawn in `environment` (the system's appearance, text
    /// scale and insets) with the appearance `theme` the user chose last
    /// time, and the [`Starter`] that ends it. Dropping the starter
    /// without [`Starter::ready`] shows that the app could not start.
    #[must_use]
    pub fn new(environment: Environment, theme: ThemeMode) -> (Self, Starter) {
        let (tell, started) = flume::bounded(1);
        let launch = Self(Rc::new(LaunchParts {
            environment,
            theme,
            started: RefCell::new(Some(started)),
        }));
        (launch, Starter(tell))
    }

    fn take_started(&self) -> Option<flume::Receiver<Started>> {
        self.0.started.borrow_mut().take()
    }
}

/// How the start is going.
#[derive(Clone, PartialEq)]
enum Phase {
    Starting,
    Ready(Shell),
    /// The starting thread ended without handing the shell over.
    Failed,
}

/// The window's root: the loading screen until the app is ready, then
/// the screens.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct LaunchRoot;

impl Component for LaunchRoot {
    fn render(&self) -> impl IntoElement {
        let launch = try_consume_context::<Launch>()
            .expect("invariant: the window root provides the launch");
        let mut phase = use_state(|| Phase::Starting);
        use_hook({
            let launch = launch.clone();
            move || {
                let Some(started) = launch.take_started() else {
                    return;
                };
                spawn(async move {
                    match started.recv_async().await {
                        Ok(make) => phase.set(Phase::Ready(Shell::from(make()))),
                        Err(_) => phase.set(Phase::Failed),
                    }
                });
            }
        });
        let current = phase.read().clone();
        match current {
            Phase::Ready(shell) => WithShell(shell).into_element(),
            Phase::Starting => Loading {
                environment: launch.0.environment,
                theme: launch.0.theme,
                failed: false,
            }
            .into_element(),
            Phase::Failed => Loading {
                environment: launch.0.environment,
                theme: launch.0.theme,
                failed: true,
            }
            .into_element(),
        }
    }
}

/// Provides the started shell to the screens.
#[derive(Clone, PartialEq)]
struct WithShell(Shell);

impl Component for WithShell {
    fn render(&self) -> impl IntoElement {
        let shell = self.0.clone();
        use_provide_context(move || shell);
        crate::Root
    }
}

/// The brand while the app starts; what went wrong when it could not.
#[derive(Clone, PartialEq)]
struct Loading {
    environment: Environment,
    theme: ThemeMode,
    failed: bool,
}

impl Component for Loading {
    fn render(&self) -> impl IntoElement {
        ui::use_provide_environment(self.environment);
        // The user's appearance lives in the database: the one remembered
        // from the last run stands in until it is open.
        ui::use_provide_theme_mode(self.theme);
        BrandScreen {
            failed: self.failed,
        }
    }
}

/// Lockup, progress line and, when the start takes a while, what is
/// happening.
#[derive(Clone, Copy, PartialEq, Eq)]
struct BrandScreen {
    failed: bool,
}

impl Component for BrandScreen {
    fn render(&self) -> impl IntoElement {
        let palette = ui::use_theme().palette;
        let body = if self.failed {
            rect()
                .width(Size::fill())
                .max_width(Size::px(420.))
                .child(ui::ErrorState::new(
                    t("launch-failed-title"),
                    t("launch-failed-body"),
                ))
                .into_element()
        } else {
            rect()
                .spacing(ui::Space::XL)
                .cross_align(Alignment::Center)
                .child(ProgressLine)
                .child(LateCaption)
                .into_element()
        };
        rect()
            .expanded()
            .background(palette.ground)
            .padding(ui::Space::XXL)
            .center()
            .spacing(ui::Space::XXXL)
            .child(ui::Logo::new(LOGO_HEIGHT))
            .child(body)
    }
}

/// Height of the lockup on the loading screen.
const LOGO_HEIGHT: f32 = 48.;
/// The progress line: its track and the segment that travels along it.
const TRACK_WIDTH: f32 = 112.;
const SEGMENT_WIDTH: f32 = 36.;
const LINE_HEIGHT: f32 = 4.;

/// A slim line with a segment going back and forth: something is
/// happening, without a number nobody knows. Under reduced motion the
/// segment stands in the middle and breathes.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ProgressLine;

impl Component for ProgressLine {
    fn render(&self) -> impl IntoElement {
        let palette = ui::use_theme().palette;
        let reduced = ui::use_reduced_motion();
        let travel = use_animation(move |conf| {
            conf.on_creation(OnCreation::Run);
            conf.on_finish(OnFinish::reverse());
            if reduced {
                AnimNum::new(0.35, 1.).time(900).function(Function::Sine)
            } else {
                AnimNum::new(0., TRACK_WIDTH - SEGMENT_WIDTH)
                    .time(800)
                    .function(Function::Sine)
                    .ease(Ease::InOut)
            }
        });
        let value = travel.get().value();
        let (offset, opacity) = if reduced {
            ((TRACK_WIDTH - SEGMENT_WIDTH) / 2., value)
        } else {
            (value, 1.)
        };
        rect()
            .width(Size::px(TRACK_WIDTH))
            .height(Size::px(LINE_HEIGHT))
            .corner_radius(LINE_HEIGHT / 2.)
            .background(palette.surface_sunken)
            .child(
                rect()
                    .width(Size::px(SEGMENT_WIDTH))
                    .height(Size::fill())
                    .offset_x(offset)
                    .opacity(opacity)
                    .corner_radius(LINE_HEIGHT / 2.)
                    .background(palette.accent),
            )
            .a11y_role(AccessibilityRole::ProgressIndicator)
            .a11y_alt(t("launch-preparing"))
    }
}

/// "Preparing your data": invisible on a quick start, it fades in when
/// the start takes more than about a second.
#[derive(Clone, Copy, PartialEq, Eq)]
struct LateCaption;

impl Component for LateCaption {
    fn render(&self) -> impl IntoElement {
        let fade = use_animation(|conf| {
            conf.on_creation(OnCreation::Run);
            // Exponential ease-in: still nearly transparent at 900 ms.
            AnimNum::new(0., 1.)
                .time(1_400)
                .function(Function::Expo)
                .ease(Ease::In)
        });
        rect().opacity(fade.get().value()).child(
            ui::Text::new(t("launch-preparing"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
    }
}
