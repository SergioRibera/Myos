//! Headers, bars, tabs and the adaptive app shell.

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

/// Large title, nav bar, icon buttons, tab bar and underline tabs.
pub fn bars() -> Element {
    column()
        .child(caption("LargeTitle"))
        .child(
            ui::LargeTitle::new(t("gallery-hello"))
                .overline(t("gallery-date"))
                .trailing(
                    ui::IconButton::new(IconName::Bell, t("gallery-notifications"))
                        .dot(ui::Signal::Excess)
                        .on_press(|| {}),
                ),
        )
        .child(caption("NavBar · back · trailing"))
        .child(
            ui::NavBar::new(t("gallery-new-event"))
                .on_back(|| {})
                .trailing(
                    ui::Button::primary(t("gallery-save"))
                        .size(ui::ButtonSize::Medium)
                        .on_press(|| {}),
                ),
        )
        .child(
            ui::NavBar::new(t("gallery-edit-routine-long"))
                .on_back(|| {})
                .trailing(
                    ui::IconButton::new(IconName::Share, t("gallery-share"))
                        .kind(ui::IconButtonKind::Raised)
                        .on_press(|| {}),
                ),
        )
        .child(caption(
            "IconButton · filled · raised · plain · outlined · selected · disabled",
        ))
        .child(
            row()
                .child(
                    ui::IconButton::new(IconName::Calendar, t("gallery-calendar")).on_press(|| {}),
                )
                .child(
                    ui::IconButton::new(IconName::Share, t("gallery-share"))
                        .kind(ui::IconButtonKind::Raised)
                        .on_press(|| {}),
                )
                .child(
                    ui::IconButton::new(IconName::More, t("gallery-more"))
                        .kind(ui::IconButtonKind::Plain)
                        .on_press(|| {}),
                )
                .child(
                    ui::IconButton::new(IconName::Filter, t("gallery-filters"))
                        .kind(ui::IconButtonKind::Outlined)
                        .on_press(|| {}),
                )
                .child(
                    ui::IconButton::new(IconName::Filter, t("gallery-filters"))
                        .selected(true)
                        .on_press(|| {}),
                )
                .child(ui::IconButton::new(IconName::Trash, t("gallery-delete")).enabled(false)),
        )
        .child(caption("UnderlineTabs · locked"))
        .child(
            ui::UnderlineTabs::new()
                .tab(ui::UnderlineTab::new(t("gallery-tab-summary")).on_press(|| {}))
                .tab(ui::UnderlineTab::new(t("gallery-tab-training")).on_press(|| {}))
                .tab(
                    ui::UnderlineTab::new(t("gallery-tab-diet"))
                        .active(true)
                        .on_press(|| {}),
                )
                .tab(
                    ui::UnderlineTab::new(t("gallery-tab-notes"))
                        .locked(true)
                        .on_press(|| {}),
                ),
        )
        .child(caption("TabBar"))
        .child(
            ui::TabBar::new()
                .tab(
                    ui::TabItem::new(IconName::Home, t("gallery-nav-today"))
                        .active(true)
                        .on_press(|| {}),
                )
                .tab(ui::TabItem::new(IconName::Body, t("gallery-nav-map")).on_press(|| {}))
                .tab(
                    ui::TabItem::new(IconName::Progress, t("gallery-nav-progress")).on_press(|| {}),
                )
                .tab(ui::TabItem::new(IconName::Profile, t("gallery-nav-me")).on_press(|| {}))
                .center_action(t("gallery-register"), || {}),
        )
        .into_element()
}

fn destinations() -> Vec<ui::Destination> {
    vec![
        ui::Destination::new(IconName::Home, t("gallery-nav-today"))
            .active(true)
            .in_tab_bar()
            .on_press(|| {}),
        ui::Destination::new(IconName::Body, t("gallery-nav-map"))
            .in_tab_bar()
            .on_press(|| {}),
        ui::Destination::new(IconName::Dumbbell, t("gallery-nav-routines")).on_press(|| {}),
        ui::Destination::new(IconName::Apple, t("gallery-nav-food")).on_press(|| {}),
        ui::Destination::new(IconName::Progress, t("gallery-nav-progress"))
            .in_tab_bar()
            .on_press(|| {}),
        ui::Destination::new(IconName::Calendar, t("gallery-nav-plan")).on_press(|| {}),
        ui::Destination::new(IconName::Users, t("gallery-nav-pros"))
            .badge(2)
            .on_press(|| {}),
        ui::Destination::new(IconName::Profile, t("gallery-nav-me"))
            .in_tab_bar()
            .on_press(|| {}),
        ui::Destination::new(IconName::Settings, t("gallery-nav-settings")).on_press(|| {}),
    ]
}

/// The app shell around a sample "Hoy" page: tab bar, rail or sidebar by
/// width class, and a list / detail split in the content.
pub fn shell() -> Element {
    let class = ui::use_width_class();
    let gutter = class.gutter();
    let list = ui::ListGroup::new()
        .row(
            ui::ListRow::new(t("gallery-exercise-pullups"))
                .subtitle(t("gallery-exercise-pullups-detail"))
                .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Positive))
                .selected(true)
                .on_press(|| {}),
        )
        .row(
            ui::ListRow::new(t("gallery-exercise-row"))
                .subtitle(t("gallery-exercise-row-detail"))
                .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
                .on_press(|| {}),
        )
        .row(
            ui::ListRow::new(t("gallery-exercise-rdl"))
                .subtitle(t("gallery-exercise-rdl-detail"))
                .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
                .on_press(|| {}),
        );
    let detail = ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(t("gallery-week-muscles")).role(ui::TextRole::CardTitle))
        .child(
            rect()
                .horizontal()
                .spacing(ui::Space::LG)
                .child(ui::ProgressRing::new(0.62, t("gallery-week-muscles")).center("62%"))
                .child(
                    ui::Text::new(t("gallery-week-goal"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                ),
        );
    let aside =
        ui::SuggestionCard::new(t("gallery-suggestion-title"), t("gallery-suggestion-body"))
            .on_accept(|| {})
            .on_explain(|| {})
            .on_dismiss(|| {});
    let content = rect()
        .expanded()
        .padding((ui::Space::XL, gutter))
        .spacing(ui::Space::LG)
        .child(
            ui::LargeTitle::new(t("gallery-hello"))
                .overline(t("gallery-date"))
                .subtitle(t("gallery-phase"))
                .trailing(
                    ui::IconButton::new(IconName::Bell, t("gallery-notifications"))
                        .dot(ui::Signal::Excess)
                        .on_press(|| {}),
                ),
        )
        .child(ui::SplitView::new(list, detail).aside(aside).list_width(
            if class == ui::WidthClass::Expanded {
                360.
            } else {
                300.
            },
        ));
    ui::AppShell::new(destinations(), content)
        .center_action(t("gallery-register"), || {})
        .footer(ui::SyncBanner::new(
            ui::SyncStatus::UpToDate,
            t("gallery-synced"),
        ))
        .into_element()
}
