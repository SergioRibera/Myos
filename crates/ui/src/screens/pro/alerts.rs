//! DP1's detail panel: one client's alert.
//!
//! What is behind it (the
//! week's muscles below their range for a training alert, on the body
//! map), suggestions for their plan from their own analysis to apply, and
//! the actions: open the client, write to them, mark it resolved.
//!
//! Applying a suggestion sends the client's routine with the exercise
//! added; the client accepts or dismisses it in their app.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::GrantCategory;
use myos_api::summary::Alert;
use myos_app::pro::{ClientAdvice, ClientDetail};
use myos_app::state::Remote;
use myos_app::training::RangeStatus;
use myos_app::{Action, Observable};
use myos_uikit::{self as ui, IconName};
use uuid::Uuid;

use super::{alert_signal, alert_text};
use crate::context::{use_observable, use_shell};
use crate::platform::Haptic;
use crate::screens::common;
use crate::screens::settings::{action_error, remote_status};

/// One suggestion in words: "Agregar peso muerto rumano al Día B".
fn advice_title(advice: &ClientAdvice) -> String {
    t!(
        "pro-advice-add",
        exercise = advice
            .exercise_name
            .clone()
            .unwrap_or_else(|| common::t("exercise-unnamed")),
        day = crate::screens::routines::day_title(advice.day, &advice.day_name)
    )
}

/// "+3 series de isquios".
fn advice_detail(advice: &ClientAdvice) -> String {
    match advice.muscle {
        Some(muscle) => t!(
            "pro-advice-sets-muscle",
            count = i64::from(advice.sets),
            muscle = crate::format::muscle(muscle)
        ),
        None => t!("pro-advice-sets", count = i64::from(advice.sets)),
    }
}

/// DP1's right panel for `client`'s `alert`.
#[derive(Clone, PartialEq)]
pub struct AlertDetail {
    /// The client.
    pub client: Uuid,
    /// How they show.
    pub name: String,
    /// The alert.
    pub alert: Alert,
    /// Already marked resolved.
    pub resolved: bool,
    /// Opens the client (D3).
    pub on_open: EventHandler<()>,
    /// After resolving.
    pub on_resolved: EventHandler<()>,
}

impl Component for AlertDetail {
    #[expect(
        clippy::too_many_lines,
        reason = "DP1's panel: alert, muscles, suggestions, actions"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let client = self.client;
        let (slot, detail) = use_observable(|| Observable::new(Remote::<ClientDetail>::Idle));
        let (apply, applying) = use_observable(|| Observable::new(Action::Idle));
        let (write, writing) = use_observable(|| Observable::new(Action::Idle));
        let (resolve, resolving) = use_observable(|| Observable::new(Action::Idle));
        let mut applied = use_state(Vec::<usize>::new);
        let mut composing = use_state(|| false);
        let message = use_state(String::new);
        let mut told = use_state(|| false);
        // The list reads again once the resolution is saved.
        use_side_effect({
            let on_resolved = self.on_resolved.clone();
            move || {
                if matches!(*resolving.read(), Action::Done) && !*told.peek() {
                    told.set(true);
                    on_resolved.call(());
                }
            }
        });
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.pro().load_client(client, &slot)
        });
        let now = core.now().as_millisecond();
        let kind = self.alert.kind;
        let mut children = vec![
            ui::Text::new(self.name.clone())
                .role(ui::TextRole::Title2)
                .into_element(),
            ui::Tag::new(alert_signal(kind), alert_text(kind, self.alert.value))
                .dot(true)
                .into_element(),
        ];
        let retry_core = core.clone();
        let retry_slot = slot;
        if let Some(status) = remote_status(&detail.read(), now, move || {
            retry_core.pro().load_client(client, &retry_slot);
        }) {
            children.push(status);
        }
        let data = detail.read().data().cloned();
        if kind.category() == GrantCategory::Training
            && let Some(week) = data.as_ref().and_then(|data| data.week.clone())
        {
            let state = common::map_state(&week, false);
            let mut below: Vec<&myos_app::training::MuscleLoad> = week
                .iter()
                .filter(|load| {
                    load.status == RangeStatus::Below || load.status == RangeStatus::Above
                })
                .collect();
            below.sort_by(|a, b| a.volume.total_cmp(&b.volume));
            let mut rows = rect().width(Size::flex(1.)).spacing(ui::Space::SM);
            for load in below.into_iter().take(5) {
                let range = load.range.map_or_else(String::new, |(min, _, upper)| {
                    t!(
                        "pro-alert-range",
                        min = crate::format::sets(min),
                        upper = crate::format::sets(upper)
                    )
                });
                rows = rows.child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .spacing(ui::Space::MD)
                        .child(
                            rect().width(Size::flex(1.)).child(
                                ui::Text::new(crate::format::muscle(load.muscle))
                                    .role(ui::TextRole::BodyStrong),
                            ),
                        )
                        .child(
                            ui::Text::new(t!(
                                "pro-alert-volume",
                                sets = crate::format::sets(load.volume),
                                range = range
                            ))
                            .role(ui::TextRole::Detail)
                            .tone(
                                if load.status == RangeStatus::Below {
                                    ui::Tone::Deficit
                                } else {
                                    ui::Tone::Excess
                                },
                            ),
                        ),
                );
            }
            children.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::LG)
                    .child(
                        ui::MuscleMap::new(ui::BodyView::Back)
                            .state(state)
                            .width(Size::px(120.))
                            .height(Size::px(240.)),
                    )
                    .child(rows)
                    .into_element(),
            );
        }
        if kind.category() == GrantCategory::Training
            && let Some(advice) = data.as_ref().and_then(|data| data.advice.clone())
        {
            children.push(
                ui::SectionHeader::new(common::t("pro-advice-title").to_uppercase()).into_element(),
            );
            if advice.is_empty() {
                children.push(
                    ui::Text::new(common::t("pro-advice-none"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
            }
            for (at, item) in advice.into_iter().enumerate() {
                let done = applied.read().contains(&at);
                let apply_core = core.clone();
                let apply = apply.clone();
                let send = item.clone();
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            rect()
                                .width(Size::fill())
                                .horizontal()
                                .content(Content::flex())
                                .cross_align(Alignment::Center)
                                .spacing(ui::Space::MD)
                                .child(
                                    rect()
                                        .width(Size::flex(1.))
                                        .spacing(ui::Space::XS)
                                        .child(
                                            ui::Text::new(advice_title(&item))
                                                .role(ui::TextRole::BodyStrong),
                                        )
                                        .child(
                                            ui::Text::new(advice_detail(&item))
                                                .role(ui::TextRole::Caption)
                                                .tone(ui::Tone::Muted),
                                        ),
                                )
                                .child(if done {
                                    ui::Tag::new(ui::Signal::Positive, common::t("pro-advice-sent"))
                                        .into_element()
                                } else {
                                    ui::Button::primary(common::t("pro-advice-apply"))
                                        .size(ui::ButtonSize::Small)
                                        .loading(matches!(*applying.read(), Action::Running))
                                        .on_press(move || {
                                            applied.write().push(at);
                                            let send = send.clone();
                                            apply_core.perform(&apply, move |app| {
                                                app.pro().apply_advice(client, &send).map(drop)
                                            });
                                        })
                                        .into_element()
                                }),
                        )
                        .into_element(),
                );
            }
            children.push(
                ui::Text::new(common::t("pro-advice-note"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
            children.extend(action_error(&applying.read()));
        }
        let on_open = self.on_open.clone();
        let resolve_core = core;
        let resolved = self.resolved || matches!(*resolving.read(), Action::Done);
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .child(
                    ui::Button::secondary(common::t("pro-alert-open"))
                        .size(ui::ButtonSize::Medium)
                        .on_press(move || on_open.call(())),
                )
                .child(
                    ui::Button::secondary(t!("pro-alert-write", name = self.name.clone()))
                        .size(ui::ButtonSize::Medium)
                        .on_press(move || composing.toggle()),
                )
                .child(if resolved {
                    ui::Tag::new(ui::Signal::Positive, common::t("pro-resolved")).into_element()
                } else {
                    ui::Button::secondary(common::t("pro-resolve"))
                        .size(ui::ButtonSize::Medium)
                        .loading(matches!(*resolving.read(), Action::Running))
                        .on_press(move || {
                            resolve_core.perform(&resolve, move |app| {
                                app.pro().resolve_alert(client, kind, true)
                            });
                        })
                        .into_element()
                })
                .into_element(),
        );
        children.extend(action_error(&resolving.read()));
        if composing() {
            let send = shell;
            let mut message = message;
            let title = alert_text(kind, self.alert.value);
            children.push(
                ui::TextField::new(message)
                    .placeholder(t!("pro-alert-write-placeholder", name = self.name.clone()))
                    .into_element(),
            );
            children.push(
                ui::Button::primary(common::t("pro-alert-send"))
                    .size(ui::ButtonSize::Medium)
                    .loading(matches!(*writing.read(), Action::Running))
                    .on_press(move || {
                        let text = message.peek().trim().to_owned();
                        if text.is_empty() {
                            send.haptic(Haptic::Warning);
                            return;
                        }
                        let title = title.clone();
                        send.core().perform(&write, move |app| {
                            app.pro().send_comment(client, title, &text).map(drop)
                        });
                        message.set(String::new());
                    })
                    .into_element(),
            );
            if matches!(*writing.read(), Action::Done) {
                children.push(
                    ui::Banner::new(
                        ui::Signal::Positive,
                        IconName::Check,
                        common::t("pro-alert-sent"),
                    )
                    .into_element(),
                );
            }
            children.extend(action_error(&writing.read()));
        }
        ui::Card::new()
            .width(Size::fill())
            .children(children)
            .into_element()
    }
}
