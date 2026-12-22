//! Tokens, buttons, chips, badges, tags and avatars.

#![allow(
    clippy::too_many_lines,
    reason = "each section lists its samples flat, in reading order"
)]
#![expect(
    unreachable_pub,
    reason = "gallery modules are shared by the example and the render test through #[path]"
)]

use freya::prelude::*;
use myos_uikit::{self as ui, IconName, TextRole, Tone};

use crate::view::{caption, column, row, t};

/// Palette swatches of the current appearance and the type scale.
pub fn tokens() -> Element {
    let palette = ui::use_theme().palette;
    let swatches = [
        ("ground", palette.ground),
        ("surface", palette.surface),
        ("raised", palette.surface_raised),
        ("sunken", palette.surface_sunken),
        ("line", palette.line),
        ("ink", palette.ink),
        ("muted", palette.ink_muted),
        ("subtle", palette.ink_subtle),
        ("accent", palette.accent),
        ("cta", palette.cta),
        ("deficit", palette.deficit),
        ("excess", palette.excess),
        ("def-bg", palette.deficit_surface),
        ("exc-bg", palette.excess_surface),
        ("acc-bg", palette.accent_surface),
        ("sidebar", palette.sidebar),
        ("map 0", palette.map_levels[0]),
        ("map 1", palette.map_levels[1]),
        ("map 2", palette.map_levels[2]),
        ("map 3", palette.map_levels[3]),
    ];
    let grid = rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::wrap_spacing(ui::Space::SM))
        .spacing(ui::Space::SM)
        .children(swatches.into_iter().map(|(name, color)| {
            rect()
                .spacing(ui::Space::XS)
                .child(
                    rect()
                        .width(Size::px(60.))
                        .height(Size::px(40.))
                        .corner_radius(10.)
                        .background(color)
                        .border(
                            Border::new()
                                .fill(palette.line)
                                .width(1.)
                                .alignment(BorderAlignment::Inner),
                        ),
                )
                .child(caption(name))
                .into_element()
        }));
    let roles = [
        (TextRole::BigNumber, "112 kg"),
        (TextRole::Title1, "Title 1 · 30/800"),
        (TextRole::Headline, "Headline · 24/800"),
        (TextRole::Title2, "Title 2 · 20/800"),
        (TextRole::CardTitle, "Card title · 17/800"),
        (TextRole::Action, "Action · 17/700"),
        (TextRole::BodyStrong, "Body strong · 15/700"),
        (TextRole::Body, "Body · 14/500"),
        (TextRole::Detail, "Detail · 13/500"),
        (TextRole::Caption, "Caption · 12/600"),
        (TextRole::Label, "LABEL · 11/800"),
    ];
    column()
        .child(grid)
        .children(
            roles
                .into_iter()
                .map(|(role, text)| ui::Text::new(text).role(role).max_lines(1).into_element()),
        )
        .into_element()
}

/// Every button kind, size and state.
pub fn buttons() -> Element {
    let start = t("gallery-start-session");
    column()
        .child(caption("Large · primary · icon"))
        .child(
            ui::Button::primary(start.clone())
                .size(ui::ButtonSize::Large)
                .icon(IconName::Play)
                .expanded()
                .on_press(|| {}),
        )
        .child(caption("Regular · kinds"))
        .child(
            ui::Button::primary(t("gallery-continue"))
                .expanded()
                .on_press(|| {}),
        )
        .child(
            ui::Button::secondary(t("gallery-repeat"))
                .expanded()
                .on_press(|| {}),
        )
        .child(
            ui::Button::ghost(t("gallery-export-first"))
                .expanded()
                .on_press(|| {}),
        )
        .child(
            ui::Button::destructive(t("gallery-delete-account"))
                .expanded()
                .on_press(|| {}),
        )
        .child(caption("Disabled · loading"))
        .child(
            row()
                .child(ui::Button::primary(t("gallery-save")).enabled(false))
                .child(ui::Button::secondary(t("gallery-save")).enabled(false))
                .child(ui::Button::primary(t("gallery-save")).loading(true)),
        )
        .child(
            ui::Button::destructive(t("gallery-delete-account"))
                .expanded()
                .enabled(false),
        )
        .child(caption("Medium · small · plain"))
        .child(
            row()
                .child(
                    ui::Button::primary(t("gallery-invite"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Plus)
                        .on_press(|| {}),
                )
                .child(
                    ui::Button::ghost(t("gallery-why"))
                        .size(ui::ButtonSize::Medium)
                        .on_press(|| {}),
                ),
        )
        .child(
            row()
                .child(
                    ui::Button::secondary(t("gallery-ate-it"))
                        .small()
                        .on_press(|| {}),
                )
                .child(ui::Button::ghost(t("gallery-why")).small().on_press(|| {}))
                .child(ui::Button::plain(t("gallery-undo")).small().on_press(|| {})),
        )
        .into_element()
}

/// Chips, badges, tags and avatars.
pub fn chips() -> Element {
    column()
        .child(caption("Chip · neutral · selected · status"))
        .child(
            row()
                .child(ui::Chip::new(t("gallery-chip-dumbbells")))
                .child(
                    ui::Chip::new(t("gallery-chip-dumbbells"))
                        .selected(true)
                        .on_press(|| {}),
                )
                .child(ui::Chip::new(t("gallery-in-range")).status(ui::Status::InRange)),
        )
        .child(
            row()
                .child(ui::Chip::new(t("gallery-deficit-two-weeks")).status(ui::Status::Deficit))
                .child(ui::Chip::new(t("gallery-excess")).status(ui::Status::Excess)),
        )
        .child(caption("Meta · action · filter · disabled"))
        .child(
            row()
                .child(ui::Chip::new(t("gallery-minutes")).icon(IconName::Timer))
                .child(ui::Chip::new(t("gallery-exercises")).icon(IconName::Dumbbell))
                .child(
                    ui::Chip::new(t("gallery-food"))
                        .icon(IconName::Apple)
                        .on_press(|| {}),
                ),
        )
        .child(
            row()
                .child(
                    ui::Chip::new(t("gallery-filter-all"))
                        .count(42)
                        .selected(true)
                        .on_press(|| {}),
                )
                .child(
                    ui::Chip::new(t("gallery-filter-alerts"))
                        .count(5)
                        .outlined()
                        .on_press(|| {}),
                )
                .child(
                    ui::Chip::new(t("gallery-filter-all"))
                        .enabled(false)
                        .on_press(|| {}),
                ),
        )
        .child(caption("Badge · tag · avatar"))
        .child(
            row()
                .child(ui::Badge::new(5))
                .child(ui::Badge::new(120).signal(ui::Signal::Deficit))
                .child(ui::Badge::new(3).signal(ui::Signal::Neutral))
                .child(ui::Badge::new(1).signal(ui::Signal::Positive)),
        )
        .child(
            row()
                .child(ui::Tag::new(ui::Signal::Positive, t("gallery-shared")))
                .child(ui::Tag::new(ui::Signal::Neutral, t("gallery-not-shared"))),
        )
        .child(
            row()
                .child(ui::Tag::new(ui::Signal::Excess, t("gallery-no-training")))
                .child(ui::Tag::new(ui::Signal::Deficit, t("gallery-legs-deficit"))),
        )
        .child(
            row()
                .child(ui::Avatar::new("Martina Ruiz").size(ui::AvatarSize::Small))
                .child(ui::Avatar::new("Lucía Fernández"))
                .child(ui::Avatar::new("Pablo Gómez").strong(true))
                .child(ui::Avatar::new("FitBox Centro").size(ui::AvatarSize::Large))
                .child(
                    ui::Text::new(t("gallery-avatar-note"))
                        .role(TextRole::Caption)
                        .tone(Tone::Subtle),
                ),
        )
        .into_element()
}
