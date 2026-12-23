//! D4's "Importar": a CSV of clients.
//!
//! Name and e-mail read on the device,
//! then one invitation mailed to each by the server, asking for the
//! categories chosen above. The addresses go to the server only to be
//! mailed; it keeps none.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::links::{EmailInviteFailure, EmailInvitesSent};
use myos_api::{CycleLevel, GrantCategory};
use myos_app::pro::{ImportError, ImportFile};
use myos_app::{Action, Observable};
use myos_uikit::{self as ui, IconName};
use uuid::Uuid;

use crate::context::{use_observable, use_shell};
use crate::platform::{OpenKind, OpenOutcome};
use crate::screens::common;
use crate::screens::settings::action_error;

/// What reading the file gave.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Picked {
    Nothing,
    File(ImportFile),
    Refused(&'static str),
}

/// The import card.
#[derive(Clone, PartialEq)]
pub struct ImportInvites {
    /// Categories every invitation asks for.
    pub categories: Vec<GrantCategory>,
    /// Cycle level asked for.
    pub cycle: Option<CycleLevel>,
    /// The organization the links belong to.
    pub org: Option<Uuid>,
}

impl Component for ImportInvites {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut picked = use_state(|| Picked::Nothing);
        let (sender, sending) = use_observable(|| Observable::new(Action::Idle));
        let (result_slot, result) = use_observable(|| Observable::new(None::<EmailInvitesSent>));
        let mut children = vec![
            ui::Text::new(common::t("pro-import-title"))
                .role(ui::TextRole::CardTitle)
                .into_element(),
            ui::Text::new(common::t("pro-import-body"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        ];
        let open = shell.clone();
        let reset = result_slot.clone();
        children.push(
            ui::Button::secondary(common::t("pro-import-pick"))
                .size(ui::ButtonSize::Medium)
                .icon(IconName::Upload)
                .on_press(move || {
                    let outcome = open.platform().open_file(OpenKind::Csv);
                    let result_slot = reset.clone();
                    spawn(async move {
                        let outcome = outcome.recv_async().await.unwrap_or(OpenOutcome::Failed);
                        result_slot.set(None);
                        picked.set(match outcome {
                            OpenOutcome::Opened(bytes) => {
                                match myos_app::pro::invites::parse(&bytes) {
                                    Ok(file) => Picked::File(file),
                                    Err(ImportError::NotText) => {
                                        Picked::Refused("pro-import-not-text")
                                    }
                                    Err(ImportError::Empty) => Picked::Refused("pro-import-empty"),
                                }
                            }
                            OpenOutcome::Cancelled => Picked::Nothing,
                            OpenOutcome::Unavailable => Picked::Refused("pro-import-unavailable"),
                            OpenOutcome::TooLarge => Picked::Refused("pro-import-too-large"),
                            OpenOutcome::Failed => Picked::Refused("pro-import-failed"),
                        });
                    });
                })
                .into_element(),
        );
        match picked.read().clone() {
            Picked::Nothing => {}
            Picked::Refused(id) => children.push(
                ui::Banner::new(ui::Signal::Excess, IconName::Alert, common::t(id)).into_element(),
            ),
            Picked::File(file) => {
                let mut list = ui::ListGroup::new();
                for row in file.rows.iter().take(5) {
                    list = list.row(
                        ui::ListRow::new(row.name.clone().unwrap_or_else(|| row.email.clone()))
                            .subtitle(row.email.clone())
                            .leading(ui::Leading::Icon(IconName::Users)),
                    );
                }
                children.push(
                    ui::Text::new(t!("pro-import-read", count = file.rows.len() as i64))
                        .role(ui::TextRole::BodyStrong)
                        .into_element(),
                );
                if !file.rejected.is_empty() {
                    children.push(
                        ui::Text::new(t!(
                            "pro-import-rejected",
                            count = file.rejected.len() as i64
                        ))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                    );
                }
                children.push(list.into_element());
                if file.rows.len() > 5 {
                    children.push(
                        ui::Text::new(t!("pro-import-more", count = (file.rows.len() - 5) as i64))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Muted)
                            .into_element(),
                    );
                }
                if file.over_limit > 0 {
                    children.push(
                        ui::Banner::new(
                            ui::Signal::Neutral,
                            IconName::Info,
                            t!("pro-import-over", count = file.over_limit as i64),
                        )
                        .into_element(),
                    );
                }
                let mail = shell;
                let categories = self.categories.clone();
                let cycle = self.cycle;
                let org = self.org;
                let result_slot = result_slot;
                children.push(
                    ui::Button::primary(t!("pro-import-send", count = file.rows.len() as i64))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .enabled(!categories.is_empty() && result.read().is_none())
                        .loading(matches!(*sending.read(), Action::Running))
                        .on_press(move || {
                            let rows = file.rows.clone();
                            let categories = categories.clone();
                            let result_slot = result_slot.clone();
                            mail.core().perform(&sender, move |app| {
                                let sent =
                                    app.pro().email_invites(&rows, categories, cycle, org)?;
                                result_slot.set(Some(sent));
                                Ok(())
                            });
                        })
                        .into_element(),
                );
            }
        }
        if let Some(sent) = result.read().clone() {
            let count = |want: Option<EmailInviteFailure>| {
                sent.results
                    .iter()
                    .filter(|result| match (result, want) {
                        (Ok(_), None) => true,
                        (Err(failure), Some(want)) => *failure == want,
                        _ => false,
                    })
                    .count() as i64
            };
            children.push(
                ui::Banner::new(
                    ui::Signal::Positive,
                    IconName::Check,
                    t!("pro-import-sent", count = count(None)),
                )
                .into_element(),
            );
            for (failure, id) in [
                (EmailInviteFailure::InvalidAddress, "pro-import-invalid"),
                (EmailInviteFailure::NotSent, "pro-import-not-sent"),
                (EmailInviteFailure::DailyLimit, "pro-import-daily-limit"),
            ] {
                let n = count(Some(failure));
                if n > 0 {
                    children.push(
                        ui::Banner::new(
                            ui::Signal::Excess,
                            IconName::Alert,
                            crate::CATALOG.text_with(id, &[("count", istmo_i18n::Arg::from(n))]),
                        )
                        .into_element(),
                    );
                }
            }
        }
        children.extend(action_error(&sending.read()));
        children.push(
            ui::Text::new(common::t("pro-import-privacy"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
            .into_element()
    }
}
