//! "¿Por qué esta sugerencia?" (S1).
//!
//! The explanation, the numbers behind it, where the rule comes from, how
//! sure it is, and the ways to say it does not apply; for an answered
//! suggestion, the answer given instead.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::insights::Reply;
use myos_core::analysis::{Input, InputKey};
use myos_core::code::Code as _;
use myos_core::load::SetEquivalents;
use myos_core::plan::SuggestionId;
use myos_core::profile::Goal;
use myos_uikit as ui;

use super::common;
use super::suggestion;
use crate::context::{use_data, use_nav, use_shell};
use crate::platform::Haptic;

/// The sheet of one suggestion.
#[derive(Clone, PartialEq)]
pub struct Why(pub SuggestionId);

fn input(inputs: &[Input], key: InputKey) -> Option<f64> {
    inputs
        .iter()
        .find(|input| input.key == key)
        .map(|input| SetEquivalents::from_milli(input.value).get())
}

/// What was logged and the range it was compared with, when the rule
/// recorded them.
fn numbers(card: &[Input]) -> Vec<(String, String)> {
    let mut reasons = Vec::new();
    if let Some(volume) = input(card, InputKey::WeekVolume) {
        let estimated = input(card, InputKey::EstimatedVolume).unwrap_or(0.0);
        let text = if estimated > 0.0 {
            t!(
                "why-logged-estimated",
                volume = crate::format::sets(volume),
                estimated = crate::format::sets(estimated)
            )
        } else {
            t!("why-logged", volume = crate::format::sets(volume))
        };
        reasons.push((common::t("why-logged-title"), text));
    }
    if let (Some(min), Some(upper)) = (
        input(card, InputKey::RangeMin),
        input(card, InputKey::RangeUpper),
    ) {
        reasons.push((
            common::t("why-range-title"),
            t!(
                "why-range",
                min = crate::format::sets(min),
                upper = crate::format::sets(upper)
            ),
        ));
    }
    reasons
}

impl Component for Why {
    fn render(&self) -> impl IntoElement {
        let id = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let cards = use_data(|core| core.insights().suggestions());
        let answered = use_data(|core| core.insights().answered());
        let open = match &*cards.read() {
            Read::Ready(cards) => cards.iter().find(|card| card.id == id).cloned(),
            Read::Empty(_) | Read::Failed(_) => None,
        };
        let done = match &*answered.read() {
            Read::Ready(cards) => cards.iter().find(|card| card.id == id).cloned(),
            Read::Empty(_) | Read::Failed(_) => None,
        };
        let (title, body, inputs, basis, confidence) = match (&open, &done) {
            (Some(card), _) => (
                suggestion::title(card),
                suggestion::body(card),
                card.inputs.clone(),
                card.basis,
                suggestion::confidence(card),
            ),
            (None, Some(card)) => (
                suggestion::title(card),
                suggestion::body(card),
                card.inputs.clone(),
                card.basis,
                suggestion::confidence(card),
            ),
            (None, None) => {
                // Gone (an answer older than the history, or deleted on
                // another device): nothing to show.
                return ui::Sheet::new()
                    .title(common::t("why-title"))
                    .on_dismiss(move || nav.write().close())
                    .child(
                        ui::Text::new(common::t("why-gone"))
                            .role(ui::TextRole::Body)
                            .tone(ui::Tone::Muted),
                    )
                    .into_element();
            }
        };
        let mut sheet = ui::WhySheet::new(
            title,
            common::t("why-disclaimer"),
            common::t("why-understood"),
        )
        .reason(common::t("why-explanation-title"), body);
        for (title, text) in numbers(&inputs) {
            sheet = sheet.reason(title, text);
        }
        let goal = inputs
            .iter()
            .find(|input| input.key == InputKey::Goal)
            .and_then(|input| u16::try_from(input.value).ok())
            .and_then(Goal::from_code);
        if let Some(goal) = goal
            && let Some(guidance) = suggestion::goal_guidance(goal)
        {
            sheet = sheet.reason(suggestion::goal_name(goal), guidance);
        }
        sheet = sheet
            .reason(common::t("why-basis-title"), suggestion::basis(basis))
            .reason(common::t("why-confidence-title"), confidence);
        match (&open, &done) {
            (None, Some(card)) => {
                sheet = sheet.reason(
                    common::t("why-answer-title"),
                    suggestion::answer_text(&card.answer, shell.core().offset_min()),
                );
            }
            _ => {
                sheet = sheet.dismiss_heading(common::t("why-not-for-me"));
                for (reason, label) in suggestion::DISMISS_REASONS {
                    let shell = shell.clone();
                    sheet = sheet.dismissal(common::t(label), move || {
                        match shell
                            .core()
                            .insights()
                            .answer(id, Reply::NotApplicable(Some(reason)))
                        {
                            Ok(()) => shell.haptic(Haptic::Success),
                            Err(err) => common::report(&shell, "answer failed", &err),
                        }
                        nav.write().close();
                    });
                }
            }
        }
        sheet.on_close(move || nav.write().close()).into_element()
    }
}
