//! The lighter version of today's session on Hoy: in force because of what
//! the user reported, or offered, always one press from the other one.

use freya::prelude::*;
use istmo_i18n::t;
use myos_core::day_load::DayLoadReason;
use myos_uikit::{self as ui, IconName};

use super::common;
use super::plan::volume_percent;
use crate::context::{use_data, use_shell};
use crate::platform::Haptic;

/// The card; `None` on an ordinary day.
#[must_use]
pub fn day_load_card() -> Option<Element> {
    let shell = use_shell();
    let load = use_data(|core| core.plan().day_load().ok().flatten());
    let view = load()?;
    let share = volume_percent(view.load.volume);
    let (title, body, action) = if view.lighter {
        let body = match view.load.reason {
            DayLoadReason::CheckIn => t!("day-load-check-in", share = share),
            DayLoadReason::Cycle => t!("day-load-cycle", share = share),
        };
        ("day-load-title", body, "day-load-whole")
    } else {
        (
            "day-load-offer-title",
            t!("day-load-offer-body", share = share),
            "day-load-lighter",
        )
    };
    let lighter = view.lighter;
    Some(
        ui::Card::new()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Icon::new(IconName::Heart)
                            .size(20.)
                            .color(ui::use_theme().palette.ink),
                    )
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .child(ui::Text::new(common::t(title)).role(ui::TextRole::BodyStrong)),
                    ),
            )
            .child(
                ui::Text::new(body)
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .child(
                ui::Button::secondary(common::t(action))
                    .size(ui::ButtonSize::Medium)
                    .on_press(
                        move || match shell.core().plan().choose_day_load(!lighter) {
                            Ok(()) => shell.haptic(Haptic::Selection),
                            Err(err) => {
                                common::report(&shell, "cannot keep the day's choice", &err);
                            }
                        },
                    ),
            )
            .into_element(),
    )
}
