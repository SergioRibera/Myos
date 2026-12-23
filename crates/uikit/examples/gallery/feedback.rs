//! Lists, cards, banners, states and overlays.

#![allow(
    clippy::too_many_lines,
    reason = "each section lists its samples flat, in reading order"
)]
#![expect(
    unreachable_pub,
    reason = "gallery modules are shared by the example and the render test through #[path]"
)]

use freya::prelude::*;
use myos_uikit::{self as ui, IconName};

use crate::view::{caption, column, row, t};

/// Section headers, grouped rows in every shape and state, stat cards.
pub fn lists() -> Element {
    column()
        .child(ui::SectionHeader::new(t("gallery-general")))
        .child(
            ui::ListGroup::new()
                .row(
                    ui::ListRow::new(t("gallery-appearance"))
                        .leading(ui::Leading::Icon(IconName::Sun))
                        .value(t("gallery-system"))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(|| {}),
                )
                .row(
                    ui::ListRow::new(t("gallery-reminders"))
                        .leading(ui::Leading::Icon(IconName::Bell))
                        .trailing(ui::Trailing::Switch(true))
                        .on_press(|| {}),
                )
                .row(
                    ui::ListRow::new(t("gallery-language"))
                        .leading(ui::Leading::Icon(IconName::Globe))
                        .value(t("gallery-language-value"))
                        .trailing(ui::Trailing::Chevron)
                        .enabled(false),
                )
                .row(
                    ui::ListRow::new(t("gallery-delete-account"))
                        .leading(ui::Leading::Icon(IconName::Alert))
                        .trailing(ui::Trailing::Chevron)
                        .destructive(true)
                        .on_press(|| {}),
                ),
        )
        .child(ui::SectionHeader::new(t("gallery-records")).action(t("gallery-see-all"), || {}))
        .child(
            ui::ListRow::new(t("gallery-record-best"))
                .subtitle(t("gallery-record-best-detail"))
                .leading(ui::Leading::Tile(IconName::Trophy, ui::Signal::Positive))
                .value(t("gallery-three-days-ago")),
        )
        .child(
            ui::ListRow::new(t("gallery-exercise-rdl"))
                .subtitle(t("gallery-exercise-rdl-detail"))
                .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
                .trailing(ui::Trailing::Check(true))
                .selected(true)
                .on_press(|| {}),
        )
        .child(
            ui::ListRow::new(t("gallery-exercise-nordic"))
                .subtitle(t("gallery-exercise-nordic-detail"))
                .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
                .trailing(ui::Trailing::Check(false))
                .on_press(|| {}),
        )
        .child(
            ui::ListRow::new("Sofía Acosta")
                .leading(ui::Leading::Check(true))
                .on_press(|| {}),
        )
        .child(
            ui::ListRow::new("Diego Martín")
                .subtitle_signal(t("gallery-no-share"), ui::Signal::Excess)
                .leading(ui::Leading::Check(false))
                .enabled(false)
                .on_press(|| {}),
        )
        .child(
            ui::ListRow::new("Ana López")
                .subtitle(t("gallery-pro-role"))
                .leading(ui::Leading::Avatar("Ana López".into()))
                .trailing(ui::Trailing::Switch(false))
                .on_press(|| {}),
        )
        .child(caption("StatCard · regular · outlined · small"))
        .child(
            row()
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::StatCard::new(t("gallery-adherence"), "78%")
                            .delta(t("gallery-adherence-delta"), ui::Signal::Positive),
                    ),
                )
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::StatCard::new(t("gallery-active-alerts"), "5")
                            .delta(t("gallery-new-today"), ui::Signal::Excess)
                            .outlined(),
                    ),
                )
                .content(Content::flex())
                .width(Size::fill()),
        )
        .child(
            row()
                .width(Size::fill())
                .content(Content::flex())
                .child(rect().width(Size::flex(1.)).child(
                    ui::StatCard::new(t("gallery-duration"), "48 min").size(ui::StatSize::Small),
                ))
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::StatCard::new(t("gallery-sets"), "18").size(ui::StatSize::Small),
                    ),
                )
                .child(rect().width(Size::flex(1.)).child(
                    ui::StatCard::new(t("gallery-volume"), "6.240 kg").size(ui::StatSize::Small),
                )),
        )
        .into_element()
}

/// Alert, suggestion and sync cards, set rows and banners.
pub fn cards() -> Element {
    column()
        .child(caption("AlertCard"))
        .child(
            ui::AlertCard::new(
                ui::AlertKind::Deficit,
                t("gallery-alert-deficit"),
                t("gallery-alert-deficit-detail"),
            )
            .on_press(|| {}),
        )
        .child(
            ui::AlertCard::new(
                ui::AlertKind::Excess,
                t("gallery-alert-excess"),
                t("gallery-alert-excess-detail"),
            )
            .on_press(|| {}),
        )
        .child(
            ui::AlertCard::new(
                ui::AlertKind::Imbalance,
                t("gallery-alert-imbalance"),
                t("gallery-alert-imbalance-detail"),
            )
            .on_press(|| {}),
        )
        .child(
            ui::AlertCard::new(
                ui::AlertKind::Resolved,
                t("gallery-alert-resolved"),
                t("gallery-alert-resolved-detail"),
            )
            .on_press(|| {}),
        )
        .child(caption("SuggestionCard · normal · explained · dismissed"))
        .child(
            ui::SuggestionCard::new(t("gallery-suggestion-title"), t("gallery-suggestion-body"))
                .on_accept(|| {})
                .on_explain(|| {})
                .on_dismiss(|| {}),
        )
        .child(
            ui::SuggestionCard::new(t("gallery-suggestion-title"), t("gallery-suggestion-body"))
                .explanation(t("gallery-suggestion-explanation"))
                .state(ui::SuggestionState::Explained)
                .on_accept(|| {})
                .on_explain(|| {})
                .on_dismiss(|| {}),
        )
        .child(
            ui::SuggestionCard::new(t("gallery-suggestion-title"), t("gallery-suggestion-body"))
                .dismissal(t("gallery-suggestion-dismissed"))
                .state(ui::SuggestionState::Dismissed)
                .on_undo(|| {}),
        )
        .child(caption("SyncBanner"))
        .child(ui::SyncBanner::new(
            ui::SyncStatus::UpToDate,
            t("gallery-synced"),
        ))
        .child(ui::SyncBanner::new(
            ui::SyncStatus::Syncing {
                progress: Some(0.6),
            },
            t("gallery-syncing"),
        ))
        .child(ui::SyncBanner::new(
            ui::SyncStatus::Offline,
            t("gallery-offline"),
        ))
        .child(ui::SyncBanner::new(ui::SyncStatus::Error, t("gallery-sync-failed")).on_retry(|| {}))
        .child(caption("Banner · card · pill"))
        .child(ui::Banner::new(
            ui::Signal::Neutral,
            IconName::Info,
            t("gallery-grace"),
        ))
        .child(
            ui::Banner::new(
                ui::Signal::Deficit,
                IconName::Lock,
                t("gallery-partial-access"),
            )
            .action(t("gallery-ask-access"), || {}),
        )
        .child(ui::Banner::new(
            ui::Signal::Excess,
            IconName::Alert,
            t("gallery-revoked"),
        ))
        .child(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::WifiOff,
                t("gallery-offline-pill"),
            )
            .style(ui::BannerStyle::Pill),
        )
        .child(caption("SetTable · SetRow"))
        .child(
            ui::SetTable::new(
                ui::SetColumns::new(
                    t("gallery-col-set"),
                    t("gallery-col-previous"),
                    t("gallery-col-load"),
                    t("gallery-col-effort"),
                )
                .reps(t("gallery-col-reps")),
            )
            .row(
                ui::SetRow::new(1, "22")
                    .reps("10")
                    .previous("22 × 10")
                    .effort("7")
                    .state(ui::SetState::Done)
                    .on_toggle(|| {}),
            )
            .row(
                ui::SetRow::new(3, "24")
                    .reps("10")
                    .previous("22 × 9")
                    .state(ui::SetState::Active)
                    .on_toggle(|| {}),
            )
            .row(ui::SetRow::new(4, "24").reps("10").on_toggle(|| {})),
        )
        .into_element()
}

/// Empty, error and loading states, and a toast.
pub fn states() -> Element {
    let map = ui::MuscleMap::new(ui::BodyView::Front)
        .width(Size::px(90.))
        .height(Size::px(172.));
    column()
        .child(caption("EmptyState · horizontal with art"))
        .child(
            ui::Card::new().child(
                ui::EmptyState::new(t("gallery-empty-map"), t("gallery-empty-map-body"))
                    .art(ui::EmptyArt::Element(map.into_element()))
                    .action(t("gallery-import-history"), Some(IconName::Sync), || {})
                    .note(t("gallery-import-sources"))
                    .horizontal(),
            ),
        )
        .child(caption("EmptyState · icon"))
        .child(
            ui::Card::new().child(
                ui::EmptyState::new(t("gallery-empty-search"), t("gallery-empty-search-body"))
                    .art(ui::EmptyArt::Icon(IconName::Search))
                    .action(t("gallery-create-exercise"), Some(IconName::Plus), || {})
                    .secondary(t("gallery-clear-filters"), || {}),
            ),
        )
        .child(caption("ErrorState"))
        .child(
            ui::Card::new().child(
                ui::ErrorState::new(t("gallery-error-title"), t("gallery-error-body"))
                    .retry(t("gallery-retry"), || {}),
            ),
        )
        .child(caption("Skeleton · Spinner"))
        .child(
            ui::Card::new()
                .child(
                    row().child(ui::Skeleton::circle(40.)).child(
                        rect()
                            .spacing(6.)
                            .child(ui::Skeleton::text(Size::px(180.), ui::TextRole::BodyStrong))
                            .child(ui::Skeleton::text(Size::px(120.), ui::TextRole::Caption)),
                    ),
                )
                .child(ui::Skeleton::new(Size::fill(), 120.).radius(16.))
                .child(
                    row().child(ui::Spinner::new()).child(
                        ui::Spinner::new()
                            .size(40.)
                            .color(ui::use_theme().palette.accent),
                    ),
                ),
        )
        .into_element()
}

/// Shows a toast as soon as it mounts, and another one on press.
#[derive(Clone, PartialEq)]
struct ToastDemo;

impl Component for ToastDemo {
    fn render(&self) -> impl IntoElement {
        let toaster = ui::use_toaster();
        use_hook(move || {
            if let Some(toaster) = toaster {
                toaster.show(
                    ui::Toast::new(t("gallery-toast-dismissed"))
                        .action(t("gallery-undo"), || {})
                        .duration(std::time::Duration::from_secs(3600)),
                );
            }
        });
        rect()
            .expanded()
            .padding(ui::Space::XL)
            .spacing(ui::Space::LG)
            .child(ui::LargeTitle::new(t("gallery-hello")).overline(t("gallery-date")))
            .child(
                ui::Button::secondary(t("gallery-toast-show")).on_press(move || {
                    if let Some(toaster) = toaster {
                        toaster
                            .show(ui::Toast::new(t("gallery-toast-saved")).icon(IconName::Check));
                    }
                }),
            )
    }
}

/// A toast over a screen, at the bottom above the safe area, with an
/// action.
pub fn toast() -> Element {
    ui::ToastHost::new().child(ToastDemo).into_element()
}

/// The register sheet (M2) over a dimmed screen.
pub fn sheet() -> Element {
    let palette = ui::use_theme().palette;
    let tile = |icon: IconName, title: &str, detail: &str| {
        rect()
            .width(Size::flex(1.))
            .height(Size::px(102.))
            .padding(14.)
            .spacing(ui::Space::XS)
            .corner_radius(22.)
            .background(palette.surface_raised)
            .child(
                rect()
                    .margin((0., 0., 6., 0.))
                    .width(Size::px(40.))
                    .height(Size::px(40.))
                    .center()
                    .corner_radius(12.)
                    .background(palette.ground)
                    .child(ui::Icon::new(icon).color(palette.accent)),
            )
            .child(ui::Text::new(t(title)).role(ui::TextRole::BodyStrong))
            .child(
                ui::Text::new(t(detail))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle),
            )
            .into_element()
    };
    let mut open = use_state(|| true);
    let sheet = open().then(|| {
        ui::Sheet::new()
            .title(t("gallery-sheet-title"))
            .subtitle(t("gallery-sheet-subtitle"))
            .presentation(ui::Presentation::Inline)
            .detents(vec![ui::Detent::Fit, ui::Detent::Expanded], 0)
            .on_dismiss(move || open.set(false))
            .child(
                row()
                    .width(Size::fill())
                    .content(Content::flex())
                    .child(tile(
                        IconName::Dumbbell,
                        "gallery-kind-strength",
                        "gallery-kind-strength-detail",
                    ))
                    .child(tile(
                        IconName::Run,
                        "gallery-kind-cardio",
                        "gallery-kind-cardio-detail",
                    )),
            )
            .child(
                row()
                    .width(Size::fill())
                    .content(Content::flex())
                    .child(tile(
                        IconName::Calibration,
                        "gallery-kind-calisthenics",
                        "gallery-kind-calisthenics-detail",
                    ))
                    .child(tile(
                        IconName::Swim,
                        "gallery-kind-swim",
                        "gallery-kind-swim-detail",
                    )),
            )
            .child(
                row()
                    .child(
                        ui::Chip::new(t("gallery-food"))
                            .icon(IconName::Apple)
                            .on_press(|| {}),
                    )
                    .child(
                        ui::Chip::new(t("gallery-weight-measures"))
                            .icon(IconName::Scale)
                            .on_press(|| {}),
                    ),
            )
            .child(ui::SectionHeader::new(t("gallery-recent")))
            .child(
                ui::ListRow::new(t("gallery-recent-push"))
                    .subtitle(t("gallery-recent-push-detail"))
                    .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
                    .trailing(ui::Trailing::Element(
                        ui::Button::ghost(t("gallery-repeat"))
                            .size(ui::ButtonSize::Medium)
                            .on_press(|| {})
                            .into_element(),
                    )),
            )
    });
    rect()
        .expanded()
        .child(
            rect()
                .expanded()
                .padding(ui::Space::XL)
                .spacing(ui::Space::LG)
                .child(ui::LargeTitle::new(t("gallery-hello")).overline(t("gallery-date")))
                .maybe_child((!open()).then(|| {
                    ui::Button::secondary(t("gallery-sheet-open")).on_press(move || open.set(true))
                })),
        )
        .maybe_child(sheet)
        .into_element()
}

/// The "¿por qué?" sheet (S1).
pub fn why() -> Element {
    rect()
        .expanded()
        .child(
            rect()
                .expanded()
                .padding(ui::Space::XL)
                .child(ui::NavBar::new(t("gallery-missing")).on_back(|| {})),
        )
        .child(
            ui::WhySheet::new(
                t("gallery-why-title"),
                t("gallery-why-disclaimer"),
                t("gallery-understood"),
            )
            .reason(t("gallery-why-log"), t("gallery-why-log-text"))
            .reason(t("gallery-why-range"), t("gallery-why-range-text"))
            .reason(t("gallery-why-balance"), t("gallery-why-balance-text"))
            .reason(
                t("gallery-why-confidence"),
                t("gallery-why-confidence-text"),
            )
            .dismiss_heading(t("gallery-why-not-for-me"))
            .dismissal(t("gallery-why-injury"), || {})
            .dismissal(t("gallery-why-elsewhere"), || {})
            .dismissal(t("gallery-why-not-goal"), || {})
            .presentation(ui::Presentation::Inline)
            .on_close(|| {}),
        )
        .into_element()
}

/// A destructive dialog with a confirmation field.
pub fn dialog() -> Element {
    let typed = use_state(|| t("gallery-confirm-word").into_owned());
    rect()
        .expanded()
        .child(
            rect()
                .expanded()
                .padding(ui::Space::XL)
                .child(ui::NavBar::new(t("gallery-delete-account")).on_back(|| {})),
        )
        .child(
            ui::Dialog::new(
                t("gallery-dialog-title"),
                t("gallery-dialog-body"),
                t("gallery-delete-account"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Alert)
            .content(ui::TextField::new(typed).label(t("gallery-field-confirm")))
            .on_confirm(|| {})
            .cancel(t("gallery-cancel"), || {})
            .presentation(ui::Presentation::Inline),
        )
        .into_element()
}
