//! Answering a suggestion: accept, not now, later (with the day it comes
//! back) and does not apply (with a reason). Every place a suggestion
//! shows answers through here.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::insights::Reply;
use myos_core::plan::SuggestionId;
use myos_uikit::{self as ui, IconName};

use super::{common, suggestion};
use crate::context::{Shell, use_data, use_nav, use_shell};
use crate::platform::Haptic;

/// Send `reply` for `id`: a success haptic, or the failure as a toast.
/// Whether it was saved.
#[must_use]
pub fn answer(shell: &Shell, id: SuggestionId, reply: Reply) -> bool {
    match shell.core().insights().answer(id, reply) {
        Ok(()) => {
            shell.haptic(Haptic::Success);
            true
        }
        Err(err) => {
            log::warn!("answer failed: {err}");
            shell.haptic(Haptic::Warning);
            common::toast(crate::messages::error_text(&err.user_error()));
            false
        }
    }
}

/// Days a "later" choice offers, from tomorrow.
const LATER: [(i64, &str); 3] = [
    (1, "answer-later-tomorrow"),
    (3, "answer-later-three-days"),
    (7, "answer-later-week"),
];

/// The title of the suggestion `id`, when it is still open.
fn open_title(id: SuggestionId) -> impl FnMut(&crate::Core) -> Option<String> {
    move |core| match core.insights().suggestions() {
        Read::Ready(cards) => cards
            .iter()
            .find(|card| card.id == id)
            .map(suggestion::title),
        Read::Empty(_) | Read::Failed(_) => None,
    }
}

/// "Más tarde": tomorrow, in three days, in a week, or a day from the
/// calendar; the suggestion comes back that morning.
#[derive(Clone, PartialEq)]
pub struct SnoozeSheet(pub SuggestionId);

impl Component for SnoozeSheet {
    fn render(&self) -> impl IntoElement {
        let id = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let title = use_data(open_title(id));
        let mut picking = use_state(|| false);
        let today = crate::context::today();
        let Some(subject) = title.read().clone() else {
            return gone(nav);
        };
        let snooze = move |shell: &Shell, day: Date| {
            let mut nav = nav;
            if answer(shell, id, Reply::SnoozeUntilDay(day)) {
                nav.write().close();
            }
        };
        let rows = LATER
            .iter()
            .map(|(days, label)| {
                let days = *days;
                let shell = shell.clone();
                let day = today
                    .checked_add(jiff::Span::new().days(days))
                    .unwrap_or(today);
                ui::ListRow::new(common::t(label))
                    .value(crate::format::day_overline(day))
                    .leading(ui::Leading::Icon(IconName::Clock))
                    .on_press(move || {
                        let today = shell.core().today();
                        let day = today
                            .checked_add(jiff::Span::new().days(days))
                            .unwrap_or(today);
                        snooze(&shell, day);
                    })
                    .into_element()
            })
            .collect::<Vec<_>>();
        let calendar_shell = shell;
        let picker = (picking()).then(|| {
            let tomorrow = today.tomorrow().unwrap_or(today);
            crate::format::cldr(today).map(|limit| {
                let mut picker = ui::DatePicker::new(crate::format::cldr(tomorrow), limit)
                    .first_day(crate::format::calendar_first_day());
                if let Some(min) = crate::format::cldr(tomorrow) {
                    picker = picker.min(min);
                }
                picker.on_select(move |picked: istmo_i18n::Date| {
                    if let Some(day) = crate::format::civil(picked) {
                        snooze(&calendar_shell, day);
                    }
                })
            })
        });
        ui::Sheet::new()
            .title(common::t("answer-later-title"))
            .subtitle(subject)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .child(ui::Card::new().width(Size::fill()).children(rows))
                    .child(
                        ui::ListRow::new(common::t("answer-later-pick"))
                            .leading(ui::Leading::Icon(IconName::Calendar))
                            .trailing(ui::Trailing::Chevron)
                            .on_press(move || picking.set(true)),
                    )
                    .maybe_child(picker.flatten())
                    .child(
                        ui::Text::new(common::t("answer-later-note"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Subtle),
                    ),
            )
            .into_element()
    }
}

/// "No aplica": why it does not apply (or no reason); the rules read the
/// reason (an injury stops similar suggestions for a while).
#[derive(Clone, PartialEq)]
pub struct NotApplicableSheet(pub SuggestionId);

impl Component for NotApplicableSheet {
    fn render(&self) -> impl IntoElement {
        let id = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let title = use_data(open_title(id));
        let Some(subject) = title.read().clone() else {
            return gone(nav);
        };
        let rows = suggestion::DISMISS_REASONS
            .iter()
            .map(|(reason, label)| {
                let reason = *reason;
                let shell = shell.clone();
                ui::ListRow::new(common::t(label))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || {
                        if answer(&shell, id, Reply::NotApplicable(Some(reason))) {
                            nav.write().close();
                        }
                    })
                    .into_element()
            })
            .collect::<Vec<_>>();
        let plain = shell;
        ui::Sheet::new()
            .title(common::t("answer-not-applicable-title"))
            .subtitle(subject)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .child(ui::Card::new().width(Size::fill()).children(rows))
                    .child(
                        ui::Button::plain(common::t("answer-not-applicable-no-reason"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || {
                                if answer(&plain, id, Reply::NotApplicable(None)) {
                                    nav.write().close();
                                }
                            }),
                    ),
            )
            .into_element()
    }
}

/// The suggestion was answered meanwhile (on another device).
fn gone(mut nav: State<crate::nav::Nav>) -> Element {
    ui::Sheet::new()
        .title(common::t("why-title"))
        .on_dismiss(move || nav.write().close())
        .child(
            ui::Text::new(common::t("why-gone"))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// The answers under a suggestion on M6: why, will do, then later, not
/// now and does not apply. Side by side while they fit; stacked above
/// 130 % text.
#[must_use]
pub fn answers(shell: &Shell, nav: State<crate::nav::Nav>, id: SuggestionId) -> Element {
    let accept = shell.clone();
    let ignore = shell.clone();
    let mut why = nav;
    let mut later = nav;
    let mut not_applicable = nav;
    let stack = ui::use_environment().text_scale > 1.3;
    let half = |child: ui::Button| {
        rect()
            .width(if stack { Size::fill() } else { Size::flex(1.) })
            .child(child.expanded())
            .into_element()
    };
    rect()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(
            rect()
                .width(Size::fill())
                .maybe(!stack, |row| row.horizontal().content(Content::flex()))
                .spacing(ui::Space::SM)
                .child(half(
                    ui::Button::secondary(common::t("why-open"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Info)
                        .on_press(move || why.write().open(crate::nav::Sheet::Why(id))),
                ))
                .child(half(
                    ui::Button::primary(common::t("answer-accept"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Check)
                        .on_press(move || {
                            let _saved = answer(&accept, id, Reply::Accept);
                        }),
                )),
        )
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::XS))
                .spacing(ui::Space::XS)
                .main_align(Alignment::Center)
                .child(
                    ui::Button::plain(common::t("answer-later"))
                        .size(ui::ButtonSize::Small)
                        .icon(IconName::Clock)
                        .on_press(move || later.write().open(crate::nav::Sheet::Snooze(id))),
                )
                .child(
                    ui::Button::plain(common::t("answer-ignore"))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || {
                            let _saved = answer(&ignore, id, Reply::Ignore(None));
                        }),
                )
                .child(
                    ui::Button::plain(common::t("answer-not-applicable"))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || {
                            not_applicable
                                .write()
                                .open(crate::nav::Sheet::NotApplicable(id));
                        }),
                ),
        )
        .into_element()
}

/// How many suggestions are open, in words ("3 sugerencias").
#[must_use]
pub fn count_text(count: usize) -> String {
    t!("answer-see-all", count = count as i64)
}
