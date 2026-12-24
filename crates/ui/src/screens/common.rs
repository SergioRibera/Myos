//! Pieces every screen shares: the page frame, the body map from the
//! week's loads, and the failed state.

use freya::prelude::*;
use myos_app::UserError;
use myos_app::training::{MuscleLoad, RangeStatus};
use myos_core::muscle::Muscle;
use myos_uikit::{self as ui, BodyRegion, IconName, MuscleMapState, RegionState};

/// A message of the screens' catalog.
#[must_use]
pub fn t(id: &str) -> String {
    crate::CATALOG.text(id)
}

/// The body map region of a muscle.
#[must_use]
pub const fn region(muscle: Muscle) -> BodyRegion {
    match muscle {
        Muscle::Neck => BodyRegion::Neck,
        Muscle::Trapezius => BodyRegion::Trapezius,
        Muscle::FrontDeltoids => BodyRegion::FrontDeltoids,
        Muscle::RearDeltoids => BodyRegion::BackDeltoids,
        Muscle::LateralDeltoids => BodyRegion::LateralDeltoids,
        Muscle::Chest => BodyRegion::Chest,
        Muscle::Biceps => BodyRegion::Biceps,
        Muscle::Triceps => BodyRegion::Triceps,
        Muscle::Forearms => BodyRegion::Forearms,
        Muscle::Abs => BodyRegion::Abs,
        Muscle::Obliques => BodyRegion::Obliques,
        Muscle::UpperBack => BodyRegion::UpperBack,
        Muscle::LowerBack => BodyRegion::LowerBack,
        Muscle::Glutes => BodyRegion::Glutes,
        Muscle::Abductors => BodyRegion::Abductors,
        Muscle::Adductors => BodyRegion::Adductors,
        Muscle::Quadriceps => BodyRegion::Quadriceps,
        Muscle::Hamstrings => BodyRegion::Hamstrings,
        Muscle::Calves => BodyRegion::Calves,
        Muscle::Soleus => BodyRegion::Soleus,
    }
}

/// The muscle a pressed region stands for (`None` for the head and knees).
#[must_use]
pub fn muscle_of(pressed: BodyRegion) -> Option<Muscle> {
    Muscle::ALL
        .into_iter()
        .find(|muscle| region(*muscle) == pressed)
}

/// Fill step of `volume` on the ramp: 0 untrained, 3 at the range's
/// minimum or more (without a range, 3 at 10 set equivalents).
#[must_use]
pub fn level(volume: f64, range: Option<(f64, f64, f64)>) -> u8 {
    let full = range.map_or(10.0, |(min, _, _)| min.max(1.0));
    let ratio = volume / full;
    if volume <= 0.0 {
        0
    } else if ratio < 1.0 / 3.0 {
        1
    } else if ratio < 1.0 {
        2
    } else {
        3
    }
}

/// How a muscle draws: excess coral, a deficit dashed only once the week
/// is over (a week in progress shows progress), otherwise its fill step.
#[must_use]
pub fn region_state(load: &MuscleLoad, volume: f64, week_complete: bool) -> RegionState {
    let step = level(volume, load.range);
    match load.status {
        RangeStatus::Above => RegionState::Excess,
        RangeStatus::Below if week_complete => RegionState::Deficit(step),
        RangeStatus::Below | RangeStatus::Within | RangeStatus::NoRange => {
            if volume <= 0.0 && load.volume <= 0.0 {
                RegionState::Empty
            } else {
                RegionState::Load(step)
            }
        }
    }
}

/// The body map of a week, each side on its own volume.
#[must_use]
pub fn map_state(loads: &[MuscleLoad], week_complete: bool) -> MuscleMapState {
    loads
        .iter()
        .flat_map(|load| {
            let (left, right) = load.sides;
            [
                (
                    region(load.muscle),
                    ui::Side::Left,
                    region_state(load, left, week_complete),
                ),
                (
                    region(load.muscle),
                    ui::Side::Right,
                    region_state(load, right, week_complete),
                ),
            ]
        })
        .collect()
}

/// The signal of a muscle's status in lists and legends.
#[must_use]
pub const fn signal(status: RangeStatus, week_complete: bool) -> ui::Signal {
    match status {
        RangeStatus::Above => ui::Signal::Excess,
        RangeStatus::Below if week_complete => ui::Signal::Deficit,
        RangeStatus::Within => ui::Signal::Positive,
        RangeStatus::Below | RangeStatus::NoRange => ui::Signal::Neutral,
    }
}

/// Short status of a muscle against its range (`en rango`, `−6`, `+3`);
/// below the range in a week still running it is what is left to do.
#[must_use]
pub fn status_text(load: &MuscleLoad, week_complete: bool) -> String {
    match (load.status, load.range) {
        (RangeStatus::Within, _) => t("range-within"),
        (RangeStatus::Below, Some(_)) if !week_complete => to_go(load),
        (RangeStatus::Below, Some((min, _, _))) => crate::format::signed_sets(load.volume - min),
        (RangeStatus::Above, Some((_, _, upper))) => {
            crate::format::signed_sets(load.volume - upper)
        }
        (RangeStatus::Below | RangeStatus::Above | RangeStatus::NoRange, _) => t("range-none"),
    }
}

/// Whole sets still missing to reach a muscle's range minimum.
#[must_use]
pub fn to_go(load: &MuscleLoad) -> String {
    let missing = load
        .range
        .map_or(0.0, |(min, _, _)| (min - load.volume).max(0.0));
    istmo_i18n::t!("range-to-go", count = missing.ceil() as i64)
}

/// [`to_go`] in its short form (`5 to go`), where the full one does not
/// fit beside the muscle's name.
#[must_use]
pub fn to_go_short(load: &MuscleLoad) -> String {
    let missing = load
        .range
        .map_or(0.0, |(min, _, _)| (min - load.volume).max(0.0));
    istmo_i18n::t!("range-to-go-short", count = missing.ceil() as i64)
}

/// A status pill: `text` in the tone of `signal`.
#[must_use]
pub fn tag(text: impl Into<String>, signal: ui::Signal) -> ui::Tag {
    ui::Tag::new(signal, text.into())
}

/// A vertical page with nothing fixed: scrolls whole, keeps the gutter of
/// the width class and the top inset. Screens with a header use
/// [`page_with`].
#[must_use]
pub fn page(children: Vec<Element>) -> Element {
    page_of(PAGE_WIDTH, children)
}

/// Widest reading column of a page on tablets and desktops.
pub const PAGE_WIDTH: f32 = 760.;
/// Widest dashboard grid (Hoy on desktop).
pub const GRID_WIDTH: f32 = 1180.;

/// [`page`] with its column at most `max` wide (phones use the whole
/// width).
#[must_use]
pub fn page_of(max: f32, children: Vec<Element>) -> Element {
    ui::PageFrame::new()
        .max_width(max)
        .children(children)
        .into_element()
}

/// A page whose `top` items (navigation bar, tabs, search, filters) stay
/// in view while `children` scroll.
///
/// The caller may add the primary action
/// with [`ui::PageFrame::bottom`], and name what the content is about with
/// [`ui::PageFrame::showing`].
#[must_use]
pub fn page_with(max: f32, top: Vec<Element>, children: Vec<Element>) -> ui::PageFrame {
    top.into_iter()
        .fold(ui::PageFrame::new().max_width(max), ui::PageFrame::top)
        .children(children)
}

/// A big number with its unit ("78,4 kg"), under it at large text so
/// neither is ever split.
#[must_use]
pub fn figure(value: String, unit: String) -> Element {
    rect()
        .maybe(!super::today::large_text(), |row| {
            row.horizontal()
                .cross_align(Alignment::End)
                .spacing(ui::Space::SM)
        })
        .child(ui::Text::new(value).role(ui::TextRole::BigNumber))
        .child(
            ui::Text::new(unit)
                .role(ui::TextRole::Title2)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// A failed read: the error and, when it can pass, retry.
#[must_use]
pub fn failed(error: &UserError, retry: Option<ui::Action>) -> Element {
    let state = ui::ErrorState::new(t("state-failed-title"), crate::messages::error_text(error));
    let state = match retry {
        Some(retry) if error.id.retryable() => state.retry(t("action-retry"), retry),
        _ => state,
    };
    ui::Card::new().child(state).into_element()
}

/// Show `text` in the nearest toast host (a failure the user should know
/// about without leaving the screen).
pub fn toast(text: impl Into<String>) {
    show_toast(text.into(), IconName::Alert);
}

/// Something the user did went through: `text` with a check in the
/// nearest toast host.
pub fn done(text: impl Into<String>) {
    show_toast(text.into(), IconName::Check);
}

/// Something to know that is neither a success nor a failure ("already
/// running"): `text` with the information icon.
pub fn note(text: impl Into<String>) {
    show_toast(text.into(), IconName::Info);
}

fn show_toast(text: String, icon: IconName) {
    if let Some(toaster) = ui::use_toaster() {
        toaster.show(ui::Toast::new(text).icon(icon));
    }
}

/// A failed action the user started: logged, a warning haptic, and the
/// reason in the nearest toast host.
pub fn report(shell: &crate::context::Shell, what: &str, error: &myos_app::AppError) {
    log::warn!("{what}: {error}");
    shell.haptic(crate::platform::Haptic::Warning);
    toast(crate::messages::error_text(&error.user_error()));
}

/// Run `job` on a worker thread named `name`; a failure reaches the
/// nearest toast host from the UI thread. Call from an event handler.
pub fn in_background(
    name: &'static str,
    what: &'static str,
    job: impl FnOnce() -> Result<(), myos_app::AppError> + Send + 'static,
) {
    let toaster = ui::use_toaster();
    let (done, failed) = flume::bounded::<UserError>(1);
    let spawned = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if let Err(error) = job() {
                log::warn!("{what}: {error}");
                let _gone = done.send(error.user_error());
            }
        });
    if let Err(error) = spawned {
        log::warn!("{what}: cannot start: {error}");
        toast(t("error-unexpected"));
        return;
    }
    spawn(async move {
        if let Ok(error) = failed.recv_async().await
            && let Some(toaster) = toaster
        {
            toaster.show(ui::Toast::new(crate::messages::error_text(&error)).icon(IconName::Alert));
        }
    });
}

/// A back bar for a secondary screen.
#[must_use]
pub fn nav_bar(title: impl Into<String>) -> ui::NavBar {
    let mut nav = crate::context::use_nav();
    ui::NavBar::new(title.into())
        .back_label(t("action-back"))
        .on_back(move || {
            nav.write().back();
        })
}

/// Narrowest window with room for two controls, or a figure and its list,
/// side by side.
const SIDE_BY_SIDE: f32 = 372.;

/// Whether what goes side by side must be stacked for lack of width.
#[must_use]
pub fn narrow() -> bool {
    Platform::get().current_window().root_size.read().width < SIDE_BY_SIDE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_muscle_has_its_own_region_and_back() {
        for muscle in Muscle::ALL {
            assert_eq!(muscle_of(region(muscle)), Some(muscle));
        }
        assert_eq!(muscle_of(BodyRegion::Head), None);
    }

    #[test]
    fn the_ramp_fills_toward_the_range_minimum() {
        let range = Some((10.0, 14.0, 20.0));
        assert_eq!(level(0.0, range), 0);
        assert_eq!(level(2.0, range), 1);
        assert_eq!(level(6.0, range), 2);
        assert_eq!(level(12.0, range), 3);
    }

    #[test]
    fn deficits_show_only_once_the_week_is_over() {
        let load = MuscleLoad {
            muscle: Muscle::Hamstrings,
            volume: 2.0,
            estimated: 0.0,
            sides: (2.0, 2.0),
            range: Some((10.0, 14.0, 18.0)),
            status: RangeStatus::Below,
        };
        assert_eq!(region_state(&load, 2.0, false), RegionState::Load(1));
        assert_eq!(region_state(&load, 2.0, true), RegionState::Deficit(1));
        let excess = MuscleLoad {
            status: RangeStatus::Above,
            ..load
        };
        assert_eq!(region_state(&excess, 20.0, false), RegionState::Excess);
    }
}
