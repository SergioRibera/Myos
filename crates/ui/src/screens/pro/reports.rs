//! DP4: reports.
//!
//! The report composer (client, period, template, sections from what
//! the client shares, the professional's comments) beside the document as
//! the client will see it, and the reports sent; D3's "Reportes" tab.
//!
//! The preview is composed from the client's shared data on demand; a
//! section whose category the client does not share shows "no
//! compartido" and cannot be picked. The report goes to the client's app
//! as a delivery; there they can share it as text or save it as CSV.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::GrantCategory;
use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::report::{Report, ReportComment};
use myos_app::pro::{ClientCard, ReportPart};
use myos_app::state::Remote;
use myos_app::{Action, Observable};
use myos_core::volume::DaySpan;
use myos_uikit::{self as ui, IconName};
use uuid::Uuid;

use super::client_name;
use crate::context::{use_observable, use_shell};
use crate::screens::common;
use crate::screens::report::{ReportDocument, summary_line};
use crate::screens::settings::{action_error, remote_status};

/// The period a report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Period {
    /// The last 30 days.
    Last30,
    /// The current month so far.
    ThisMonth,
    /// The month before.
    LastMonth,
    /// The last 90 days.
    Last90,
}

impl Period {
    const ALL: [Self; 4] = [Self::Last30, Self::ThisMonth, Self::LastMonth, Self::Last90];

    fn label(self) -> String {
        common::t(match self {
            Self::Last30 => "pro-report-period-30",
            Self::ThisMonth => "pro-report-period-month",
            Self::LastMonth => "pro-report-period-last-month",
            Self::Last90 => "pro-report-period-90",
        })
    }

    fn span(self, today: jiff::civil::Date) -> Option<DaySpan> {
        let back = |days: i64| today.checked_sub(jiff::Span::new().days(days)).ok();
        match self {
            Self::Last30 => DaySpan::new(back(29)?, today),
            Self::Last90 => DaySpan::new(back(89)?, today),
            Self::ThisMonth => DaySpan::new(today.first_of_month(), today),
            Self::LastMonth => {
                let last = today.first_of_month().yesterday().ok()?;
                DaySpan::new(last.first_of_month(), last)
            }
        }
    }
}

/// A preset of sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Template {
    /// Everything shared.
    Monthly,
    /// Training only.
    Training,
    /// Body and diet.
    BodyDiet,
}

impl Template {
    const ALL: [Self; 3] = [Self::Monthly, Self::Training, Self::BodyDiet];

    fn label(self) -> String {
        common::t(match self {
            Self::Monthly => "pro-report-template-monthly",
            Self::Training => "pro-report-template-training",
            Self::BodyDiet => "pro-report-template-body",
        })
    }

    fn parts(self) -> Vec<ReportPart> {
        match self {
            Self::Monthly => ReportPart::ALL.to_vec(),
            Self::Training => vec![ReportPart::Map, ReportPart::Strength, ReportPart::Adherence],
            Self::BodyDiet => vec![ReportPart::Body, ReportPart::Diet],
        }
    }
}

fn part_name(part: ReportPart) -> String {
    common::t(match part {
        ReportPart::Map => "pro-report-part-map",
        ReportPart::Strength => "pro-report-part-strength",
        ReportPart::Body => "pro-report-part-body",
        ReportPart::Diet => "pro-report-part-diet",
        ReportPart::Adherence => "pro-report-part-adherence",
    })
}

/// DP4's page.
#[derive(Clone, PartialEq)]
pub struct ReportsPage {
    /// The client picked beforehand (D3's "Nuevo reporte").
    pub client: Option<Uuid>,
}

impl Component for ReportsPage {
    #[expect(clippy::too_many_lines, reason = "DP4's composer, preview and history")]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (slot, clients) = use_observable(|| Observable::new(Remote::<Vec<ClientCard>>::Idle));
        let (sent_slot, sent) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        let (compose, composing) = use_observable(|| Observable::new(Action::Idle));
        let (sender, sending) = use_observable(|| Observable::new(Action::Idle));
        let (preview_slot, preview) = use_observable(|| Observable::new(None::<Report>));
        let preset = self.client;
        let mut client = use_state(move || preset);
        let mut picking = use_state(|| false);
        let mut period = use_state(|| Period::Last30);
        let mut template = use_state(|| Template::Monthly);
        let mut parts = use_state(|| Template::Monthly.parts());
        let mut notes = use_state(|| true);
        let seen = use_state(String::new);
        let next = use_state(String::new);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            let sent_slot = sent_slot.clone();
            move || {
                core.pro().load_clients(&slot);
                core.pro().load_sent(&sent_slot);
            }
        });
        let today = core.today();
        let now = core.now().as_millisecond();
        let live: Vec<ClientCard> = clients
            .read()
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|card| card.entry.link.ended_at_ms.is_none())
            .collect();
        let chosen = client().and_then(|id| {
            live.iter()
                .find(|card| card.entry.link.client_id == id)
                .cloned()
        });
        let shared: Vec<GrantCategory> = chosen
            .as_ref()
            .map(|card| card.shared.clone())
            .unwrap_or_default();
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;

        // The composer.
        let mut config = vec![
            ui::Text::new(common::t("pro-report-configure"))
                .role(ui::TextRole::CardTitle)
                .into_element(),
            ui::SectionHeader::new(common::t("pro-report-client").to_uppercase()).into_element(),
            ui::PickerField::new(
                IconName::Users,
                chosen.as_ref().map_or_else(
                    || common::t("pro-report-pick-client"),
                    |card| client_name(&card.entry),
                ),
            )
            .placeholder(chosen.is_none())
            .on_press(move || picking.toggle())
            .into_element(),
        ];
        if picking() {
            let mut group = ui::ListGroup::new();
            for card in &live {
                let id = card.entry.link.client_id;
                let preview_slot = preview_slot.clone();
                group = group.row(
                    ui::ListRow::new(client_name(&card.entry))
                        .leading(ui::Leading::Avatar(client_name(&card.entry).into()))
                        .selected(client() == Some(id))
                        .on_press(move || {
                            client.set(Some(id));
                            picking.set(false);
                            preview_slot.set(None);
                        }),
                );
            }
            config.push(if live.is_empty() {
                ui::Text::new(common::t("pro-report-no-clients"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element()
            } else {
                group.into_element()
            });
        }
        config.push(
            ui::SectionHeader::new(common::t("pro-report-period").to_uppercase()).into_element(),
        );
        config.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(Period::ALL.into_iter().map(|choice| {
                    let preview_slot = preview_slot.clone();
                    ui::Chip::new(choice.label())
                        .kind(if period() == choice {
                            ui::ChipKind::Selected
                        } else {
                            ui::ChipKind::Neutral
                        })
                        .on_press(move || {
                            period.set(choice);
                            preview_slot.set(None);
                        })
                        .into_element()
                }))
                .into_element(),
        );
        if let Some(span) = period().span(today) {
            config.push(
                ui::Text::new(crate::format::day_span(span.first(), span.last()))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
        }
        config.push(
            ui::SectionHeader::new(common::t("pro-report-template").to_uppercase()).into_element(),
        );
        config.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(Template::ALL.into_iter().map(|choice| {
                    let preview_slot = preview_slot.clone();
                    ui::Chip::new(choice.label())
                        .kind(if template() == choice {
                            ui::ChipKind::Selected
                        } else {
                            ui::ChipKind::Neutral
                        })
                        .on_press(move || {
                            template.set(choice);
                            parts.set(choice.parts());
                            preview_slot.set(None);
                        })
                        .into_element()
                }))
                .into_element(),
        );
        config.push(
            ui::SectionHeader::new(common::t("pro-report-sections").to_uppercase()).into_element(),
        );
        let mut sections = ui::ListGroup::new();
        for part in ReportPart::ALL {
            let can = shared.contains(&part.category());
            let on = can && parts.read().contains(&part);
            let preview_slot = preview_slot.clone();
            let mut row = ui::ListRow::new(part_name(part))
                .leading(ui::Leading::Check(on))
                .enabled(can)
                .on_press(move || {
                    let mut parts = parts.write();
                    if let Some(at) = parts.iter().position(|item| *item == part) {
                        parts.remove(at);
                    } else {
                        parts.push(part);
                    }
                    preview_slot.set(None);
                });
            if chosen.is_some() && !can {
                row = row.value(common::t("pro-report-not-shared"));
            }
            sections = sections.row(row);
        }
        let notes_on = notes();
        let preview_for_notes = preview_slot.clone();
        sections = sections.row(
            ui::ListRow::new(common::t("pro-report-part-notes"))
                .leading(ui::Leading::Check(notes_on))
                .on_press(move || {
                    notes.toggle();
                    preview_for_notes.set(None);
                }),
        );
        config.push(sections.into_element());
        if notes_on {
            config.push(
                ui::TextField::new(seen)
                    .label(common::t("pro-report-seen"))
                    .placeholder(common::t("pro-report-seen-placeholder"))
                    .into_element(),
            );
            config.push(
                ui::TextField::new(next)
                    .label(common::t("pro-report-next"))
                    .placeholder(common::t("pro-report-next-placeholder"))
                    .into_element(),
            );
        }
        let picked: Vec<ReportPart> = ReportPart::ALL
            .into_iter()
            .filter(|part| shared.contains(&part.category()) && parts.read().contains(part))
            .collect();
        let comments = move || -> Vec<ReportComment> {
            if !notes() {
                return Vec::new();
            }
            [
                (common::t("pro-report-seen"), seen.peek().trim().to_owned()),
                (common::t("pro-report-next"), next.peek().trim().to_owned()),
            ]
            .into_iter()
            .filter(|(_, body)| !body.is_empty())
            .map(|(heading, body)| ReportComment { heading, body })
            .collect()
        };
        let span = period().span(today);
        let ready = chosen.is_some() && span.is_some() && (!picked.is_empty() || notes());
        let preview_core = core.clone();
        let preview_parts = picked;
        let preview_target = preview_slot;
        config.push(
            ui::Button::secondary(common::t("pro-report-preview"))
                .size(ui::ButtonSize::Medium)
                .icon(IconName::Eye)
                .enabled(ready)
                .loading(matches!(*composing.read(), Action::Running))
                .on_press(move || {
                    let (Some(id), Some(span)) = (*client.peek(), span) else {
                        return;
                    };
                    let parts = preview_parts.clone();
                    let target = preview_target.clone();
                    let comments = comments();
                    preview_core.perform(&compose, move |app| {
                        target.set(Some(app.pro().compose_report(id, &parts, span, comments)?));
                        Ok(())
                    });
                })
                .into_element(),
        );
        config.extend(action_error(&composing.read()));
        let send_name = chosen.as_ref().map_or_else(
            || common::t("pro-report-send-none"),
            |card| t!("pro-report-send", name = client_name(&card.entry)),
        );
        let send_core = core.clone();
        let sent_reload = sent_slot;
        let current = preview.read().clone();
        config.push(
            ui::Button::primary(send_name)
                .size(ui::ButtonSize::Large)
                .expanded()
                .enabled(current.is_some() && client().is_some())
                .loading(matches!(*sending.read(), Action::Running))
                .on_press(move || {
                    let (Some(id), Some(report)) = (*client.peek(), current.clone()) else {
                        return;
                    };
                    let title = common::t("pro-report-delivery-title");
                    let sent_reload = sent_reload.clone();
                    send_core.perform(&sender, move |app| {
                        app.pro().send_report(id, title, &report)?;
                        app.pro().load_sent(&sent_reload);
                        Ok(())
                    });
                })
                .into_element(),
        );
        if matches!(*sending.read(), Action::Done) {
            config.push(
                ui::Banner::new(
                    ui::Signal::Positive,
                    IconName::Check,
                    common::t("pro-report-sent"),
                )
                .into_element(),
            );
        }
        config.extend(action_error(&sending.read()));
        let composer = ui::Card::new()
            .width(Size::fill())
            .children(config)
            .into_element();

        // The document, as the client will see it.
        let document = match preview.read().clone() {
            Some(report) => ReportDocument(report).into_element(),
            None => ui::Card::new()
                .width(Size::fill())
                .child(
                    ui::EmptyState::new(
                        common::t("pro-report-preview-title"),
                        common::t("pro-report-preview-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Document)),
                )
                .into_element(),
        };

        let top = vec![
            ui::Text::new(common::t("pro-reports-title"))
                .role(ui::TextRole::PageTitle)
                .into_element(),
        ];
        let mut children = vec![
            ui::Text::new(common::t("pro-reports-subtitle"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        ];
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&clients.read(), now, move || {
            retry_core.pro().load_clients(&retry_slot);
        }) {
            children.push(status);
        }
        if wide {
            children.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::LG)
                    .child(rect().width(Size::px(360.)).child(composer))
                    .child(rect().width(Size::flex(1.)).child(document))
                    .into_element(),
            );
        } else {
            children.push(composer);
            children.push(document);
        }
        children.push(
            ui::SectionHeader::new(common::t("pro-reports-sent").to_uppercase()).into_element(),
        );
        children.push(
            SentReports {
                sent: sent.read().clone(),
                client: None,
                names: live
                    .iter()
                    .map(|card| (card.entry.link.client_id, client_name(&card.entry)))
                    .collect(),
            }
            .into_element(),
        );
        common::page_with(common::GRID_WIDTH, top, children)
    }
}

/// Reports sent (to one client, or to everyone), newest first.
#[derive(Clone, PartialEq)]
struct SentReports {
    sent: Remote<Vec<DeliveryInfo>>,
    client: Option<Uuid>,
    names: Vec<(Uuid, String)>,
}

impl Component for SentReports {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let mut reports: Vec<DeliveryInfo> = self
            .sent
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|delivery| {
                delivery.kind == DeliveryKind::Report
                    && self
                        .client
                        .is_none_or(|client| delivery.client_id == client)
            })
            .collect();
        reports.sort_by_key(|delivery| std::cmp::Reverse(delivery.created_at_ms));
        if self.sent.data().is_none() {
            return ui::Spinner::new().into_element();
        }
        if reports.is_empty() {
            return ui::Text::new(common::t("pro-reports-none"))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted)
                .into_element();
        }
        let mut group = ui::ListGroup::new();
        for delivery in reports {
            let state = common::t(match delivery.state {
                DeliveryState::Pending => "pro-report-unread",
                DeliveryState::Accepted => "pro-report-read",
                DeliveryState::Dismissed => "pro-report-dismissed",
                DeliveryState::Withdrawn => "pro-report-withdrawn",
            });
            let who = self
                .names
                .iter()
                .find(|(id, _)| *id == delivery.client_id)
                .map(|(_, name)| name.clone());
            let day = crate::screens::settings::day_of(delivery.created_at_ms, &core);
            let mut subtitle = vec![summary_line(&delivery), day];
            if let Some(who) = who.filter(|_| self.client.is_none()) {
                subtitle.insert(0, who);
            }
            group = group.row(
                ui::ListRow::new(delivery.title)
                    .subtitle(subtitle.join(" \u{00B7} "))
                    .leading(ui::Leading::Icon(IconName::Document))
                    .value(state),
            );
        }
        group.into_element()
    }
}

/// D3's "Reportes": the reports sent to this client, and a new one.
#[derive(Clone, PartialEq)]
pub struct ClientReports {
    /// The client.
    pub client: Uuid,
    /// Opens DP4 for this client.
    pub on_new: EventHandler<()>,
}

impl Component for ClientReports {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (sent_slot, sent) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        use_hook({
            let core = core.clone();
            let sent_slot = sent_slot.clone();
            move || core.pro().load_sent(&sent_slot)
        });
        let now = core.now().as_millisecond();
        let on_new = self.on_new.clone();
        let mut children = vec![
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Text::new(common::t("pro-reports-client-title"))
                            .role(ui::TextRole::CardTitle),
                    ),
                )
                .child(
                    ui::Button::primary(common::t("pro-report-new"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Plus)
                        .on_press(move || on_new.call(())),
                )
                .into_element(),
        ];
        if let Some(status) = remote_status(&sent.read(), now, move || {
            core.pro().load_sent(&sent_slot);
        }) {
            children.push(status);
        }
        children.push(
            SentReports {
                sent: sent.read().clone(),
                client: Some(self.client),
                names: Vec::new(),
            }
            .into_element(),
        );
        ui::Card::new()
            .width(Size::fill())
            .children(children)
            .into_element()
    }
}
