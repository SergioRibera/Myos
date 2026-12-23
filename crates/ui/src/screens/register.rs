//! "¿Qué hiciste?" (M2): start logging by kind, repeat a recent session,
//! or import from the health store.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::training::SessionCard;
use myos_core::exercise::Modality;
use myos_core::volume::DaySpan;
use myos_uikit::{self as ui, IconName};

use super::common;
use crate::context::{Shell, use_data, use_nav, use_shell};
use crate::nav::{LibraryPurpose, Nav, Route, Sheet};
use crate::platform::Haptic;

/// The register sheet.
#[derive(Clone, PartialEq)]
pub struct Register;

/// Recent sessions offered for repeating.
const RECENT: usize = 2;
/// Days searched for recent sessions.
const RECENT_DAYS: i64 = 30;

/// Open (or resume) the live session with `exercises` planned, then the
/// library when nothing is planned.
pub fn begin(
    shell: &Shell,
    mut nav: State<Nav>,
    exercises: &[myos_core::exercise::ExerciseId],
    modality: Option<Modality>,
) {
    let training = shell.core().training();
    let live = training.live_session().ok().flatten();
    if live.is_none()
        && let Err(err) = training.start_session()
    {
        log::warn!("cannot start a session: {err}");
        shell.haptic(Haptic::Warning);
        return;
    }
    let mut nav = nav.write();
    for exercise in exercises {
        nav.plan(*exercise);
    }
    nav.push(Route::Live);
    if exercises.is_empty() {
        nav.push(Route::Library(LibraryPurpose::AddToSession(modality)));
    }
}

fn tile(icon: IconName, title: &str, detail: &str, on_press: impl FnMut() + 'static) -> Element {
    ui::KindTile::new(icon, common::t(title), common::t(detail))
        .on_press(on_press)
        .into_element()
}

fn recent_row(card: &SessionCard, today: jiff::civil::Date) -> Element {
    let shell = use_shell();
    let nav = use_nav();
    let name = card
        .exercises
        .first()
        .and_then(|exercise| exercise.name.clone())
        .unwrap_or_else(|| common::t("exercise-unnamed"));
    let exercises: Vec<_> = card.exercises.iter().map(|exercise| exercise.id).collect();
    ui::ListRow::new(name)
        .subtitle(t!(
            "register-recent-detail",
            day = crate::format::relative_day(card.day, today),
            count = card.exercises.len() as i64
        ))
        .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
        .trailing(ui::Trailing::Element(
            ui::Button::ghost(common::t("register-repeat"))
                .size(ui::ButtonSize::Medium)
                .on_press(move || begin(&shell, nav, &exercises, None))
                .into_element(),
        ))
        .into_element()
}

impl Component for Register {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let today = crate::context::today();
        let recent = use_data(move |core| {
            let first = today
                .checked_sub(jiff::Span::new().days(RECENT_DAYS))
                .unwrap_or(today);
            DaySpan::new(first, today).map_or(Read::Ready(Vec::new()), |span| {
                core.training().history(span)
            })
        });
        let health = use_data(|core| core.health().availability());
        let start = |modality: Modality| {
            let shell = shell.clone();
            move || begin(&shell, nav, &[], Some(modality))
        };
        let tiles = [
            tile(
                IconName::Dumbbell,
                "kind-strength",
                "kind-strength-detail",
                start(Modality::Strength),
            ),
            tile(
                IconName::Run,
                "kind-cardio",
                "kind-cardio-detail",
                start(Modality::Cardio),
            ),
            tile(
                IconName::Calibration,
                "kind-calisthenics",
                "kind-calisthenics-detail",
                start(Modality::Calisthenics),
            ),
            tile(
                IconName::Swim,
                "kind-swim",
                "kind-swim-detail",
                start(Modality::Swimming),
            ),
        ];
        let per_row = if ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT {
            1
        } else {
            2
        };
        let mut sheet =
            ui::Sheet::new()
                .title(common::t("register-title"))
                .subtitle(common::t("register-subtitle"))
                .on_dismiss(move || nav.write().close())
                // Penpot: 8 px between the tiles of a row, 10 px between rows.
                // Above 130 % text the tiles stack, one a row, like other
                // side-by-side content, so a long kind name never breaks.
                .child(rect().width(Size::fill()).spacing(10.).children(
                    tiles.chunks(per_row).map(|line| {
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .spacing(ui::Space::SM)
                            .children(line.to_vec())
                            .into_element()
                    }),
                ));
        // Penpot M2: food and body logging under the training kinds.
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let food_shell = shell.clone();
        sheet = sheet.child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .child(
                    ui::Chip::new(common::t("register-food"))
                        .icon(IconName::Apple)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || {
                            let shell = &food_shell;
                            let draft = super::diet::new_meal(
                                shell,
                                today,
                                super::diet::default_mode(shell),
                            );
                            nav.write().close();
                            super::meal::open(nav, draft, wide);
                        }),
                )
                .child(
                    ui::Chip::new(common::t("register-body"))
                        .icon(IconName::Scale)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || nav.write().open(Sheet::WeighIn)),
                ),
        );
        if let Read::Ready(sessions) = &*recent.read()
            && !sessions.is_empty()
        {
            sheet = sheet.child(ui::SectionHeader::new(common::t("register-recent")));
            for card in sessions.iter().take(RECENT) {
                sheet = sheet.child(recent_row(card, today));
            }
        }
        if matches!(health(), myos_app::health::HealthAvailability::Available) {
            let shell = shell.clone();
            sheet = sheet.child(
                ui::ListRow::new(common::t("register-import"))
                    .leading(ui::Leading::Icon(IconName::Sync))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || {
                        let core = shell.core().clone();
                        let spawned = std::thread::Builder::new()
                            .name("myos-health-import".into())
                            .spawn(move || {
                                if let Err(err) = core
                                    .health()
                                    .request_access()
                                    .and_then(|_| core.health().import())
                                {
                                    log::warn!("health import failed: {err}");
                                }
                            });
                        if let Err(err) = spawned {
                            log::warn!("cannot start the health import: {err}");
                        }
                        nav.write().close();
                    }),
            );
        }
        sheet
    }
}
