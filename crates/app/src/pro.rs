//! The professional panel: clients with their summaries and alerts,
//! invitations, a client's shared data, deliveries, private notes.
//!
//! A client's shared rows arrive as sync pages through the audited API.
//! They are applied to an in-memory database per client (the same payload
//! spec the device's own sync uses), so every read of the app works on a
//! client's data exactly as on the user's own; the copy is refreshed
//! incrementally and never written to disk.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use myos_api::deliveries::{CreateDelivery, DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::links::{ClientEntry, CreateClientInvite};
use myos_api::orgs::{InviteCreated, ProfessionalProfile};
use myos_api::summary::ClientSummary;
use myos_api::{Bytes, CycleLevel, GrantCategory};
use myos_core::cycle::{CycleStatus, Outlook};
use myos_core::exercise::ExerciseId;
use myos_core::nutrition::NutritionPlanId;
use myos_core::plan::Phase;
use myos_core::projection::TrendPoint;
use myos_core::routine::RoutineId;
use myos_core::volume::DaySpan;
use myos_core::wellbeing::DailyCheckIn;
use myos_store::{
    AttachmentOwner, ClientNote, ClientNoteId, DatabaseKey, PullPage, PushBatch, PushResponse,
    Store, Transport,
};
use uuid::Uuid;

use crate::Core;
use crate::auth::Session;
use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::state::Remote;
use crate::training::{MuscleLoad, SessionCard, card, muscle_loads};

pub mod advice;
pub mod grid;
pub mod invites;
pub mod report;

pub use advice::ClientAdvice;
pub use grid::{DayMark, PlanGrid};
pub use invites::{ImportError, ImportFile, ImportRow};
pub use report::ReportPart;

/// Days of a client's history shown.
const CLIENT_DAYS: i64 = 28;
/// Rows per page of a client's data.
const PAGE: u32 = 500;

/// A client in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientCard {
    /// The link (who, since when, what is shared).
    pub entry: ClientEntry,
    /// Categories shared now.
    pub shared: Vec<GrantCategory>,
    /// Alerts in the summary.
    pub alerts: u32,
}

/// A client invitation, shown once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInvite {
    /// Id, for withdrawing it.
    pub id: Uuid,
    /// The link to send.
    pub url: String,
    /// What the QR code encodes.
    pub qr_payload: String,
    /// The short code a client types instead (`K7QM-2XPA`).
    pub code: Option<String>,
    /// When it stops working (Unix ms).
    pub expires_at_ms: i64,
}

/// A client's shared data. Each part is `None` when the client does not
/// share its category (the UI shows "not shared").
#[derive(Debug, Clone, PartialEq)]
pub struct ClientDetail {
    /// The client.
    pub client: Uuid,
    /// The published summary (last session, adherence, alerts).
    pub summary: Option<ClientSummary>,
    /// Categories shared now.
    pub shared: Vec<GrantCategory>,
    /// The cycle level shared, if any.
    pub cycle_level: Option<CycleLevel>,
    /// This week's body map (training).
    pub week: Option<Vec<MuscleLoad>>,
    /// Sessions of the last 28 days, newest first (training).
    pub sessions: Option<Vec<SessionCard>>,
    /// Weight trend (body).
    pub weight: Option<Vec<TrendPoint>>,
    /// Check-ins of the last 28 days (wellbeing).
    pub check_ins: Option<Vec<DailyCheckIn>>,
    /// Day status of the cycle (cycle, either level).
    pub cycle: Option<Vec<CycleStatus>>,
    /// Next-period forecast with the estimated fertile window (cycle, full
    /// level only: a limited grant never reaches the dates it rests on).
    pub cycle_forecast: Option<Outlook>,
    /// The followed routine's plan against what was done, four weeks
    /// (training).
    pub grid: Option<PlanGrid>,
    /// Suggestions for the client's plan from their analysis (training).
    pub advice: Option<Vec<ClientAdvice>>,
    /// The professional's private notes about the client.
    pub notes: Vec<(ClientNoteId, ClientNote)>,
}

/// Where a routine of the professional's library went (DP2's "usada por
/// 6 clientes").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RoutineReach {
    /// Clients who kept it or have it waiting.
    pub clients: u32,
    /// Of them, clients who follow its changes.
    pub following: u32,
}

/// The reach of `routine` among the deliveries `sent`.
#[must_use]
pub fn routine_reach(sent: &[DeliveryInfo], routine: RoutineId) -> RoutineReach {
    let mut clients: Vec<(Uuid, bool)> = sent
        .iter()
        .filter(|delivery| {
            delivery.kind == DeliveryKind::Routine
                && delivery.about_id == Some(routine.uuid())
                && matches!(
                    delivery.state,
                    DeliveryState::Pending | DeliveryState::Accepted
                )
        })
        .map(|delivery| (delivery.client_id, delivery.follow))
        .collect();
    clients.sort_unstable();
    clients.dedup_by_key(|(client, _)| *client);
    RoutineReach {
        clients: u32::try_from(clients.len()).unwrap_or(u32::MAX),
        following: u32::try_from(clients.iter().filter(|(_, follow)| *follow).count())
            .unwrap_or(u32::MAX),
    }
}

/// One client's answer to an assignment: the delivery, or why it was not
/// sent (no live training grant, offline).
pub type Assigned = (Uuid, Result<DeliveryInfo, AppError>);

/// How a routine reaches the clients it is assigned to (DP2's "Cómo
/// llega").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// "Seguir mis cambios": later versions reach them on their own.
    Follow,
    /// "Copia fija": theirs to change, never updated.
    Copy,
}

/// Mirrors of clients' shared data, per client.
#[derive(Default)]
pub(crate) struct Mirrors {
    stores: Mutex<HashMap<Uuid, Mirror>>,
}

impl Mirrors {
    /// Drop every client copy (sign-out, another account, erase).
    pub(crate) fn clear(&self) {
        self.stores
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// How many client copies are held.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.stores
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

/// A client's copy and the grants it was read under: when the grants
/// change (a category revoked, an earlier `data_from`), the copy is read
/// again from scratch so nothing outside the live grants stays.
struct Mirror {
    grants: Vec<(GrantCategory, Option<CycleLevel>, Option<i32>)>,
    store: Store,
}

fn grant_key(entry: &ClientEntry) -> Vec<(GrantCategory, Option<CycleLevel>, Option<i32>)> {
    let mut grants: Vec<_> = entry
        .link
        .grants
        .iter()
        .filter(|grant| grant.revoked_at_ms.is_none())
        .map(|grant| (grant.category, grant.cycle_level, grant.data_from_day))
        .collect();
    grants.sort_unstable_by_key(|(category, _, from)| (*category, *from));
    grants
}

impl std::fmt::Debug for Mirrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mirrors").finish_non_exhaustive()
    }
}

/// Pages of a client's rows as a sync feed.
struct ClientFeed<'a, B> {
    session: &'a Session<B>,
    client: Uuid,
}

impl<B: Backend> Transport for ClientFeed<'_, B> {
    type Error = AppError;

    fn push(&mut self, _batch: &PushBatch) -> Result<PushResponse, AppError> {
        // A mirror is never written: nothing is ever queued to push.
        Err(AppError::Invalid {
            field: "client mirror push",
        })
    }

    fn pull(&mut self, _stream: u16, after: i64, limit: u32) -> Result<PullPage, AppError> {
        let client = self.client;
        self.session.call("read client rows", |api| {
            api.pro_client_rows(client, after, limit.min(PAGE))
        })
    }
}

fn shared(entry: &ClientEntry) -> Vec<GrantCategory> {
    let mut categories: Vec<GrantCategory> = entry
        .link
        .grants
        .iter()
        .filter(|grant| grant.revoked_at_ms.is_none())
        .map(|grant| grant.category)
        .collect();
    categories.sort_unstable();
    categories.dedup();
    categories
}

/// Professional use cases.
#[derive(Debug)]
pub struct Pro<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Pro<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// The caller's professional profile; `None` before becoming one.
    pub fn profile(&self) -> Result<Option<ProfessionalProfile>, AppError> {
        match self
            .core
            .session
            .call("read professional profile", Backend::professional_profile)
        {
            Ok(profile) => Ok(Some(profile)),
            Err(error) if error.user_error().id == crate::ErrorId::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Fetch the caller's professional profile into `slot` (`None` before
    /// becoming one).
    pub fn load_profile(&self, slot: &Observable<Remote<Option<ProfessionalProfile>>>) {
        self.core.fetch(slot, |core| {
            Self {
                core: Arc::clone(core),
            }
            .profile()
        });
    }

    /// Become a professional, or edit the profile.
    pub fn set_profile(
        &self,
        profile: &ProfessionalProfile,
    ) -> Result<ProfessionalProfile, AppError> {
        if !myos_api::common::valid_text(&profile.display_name, myos_api::orgs::DISPLAY_NAME_MAX) {
            return Err(AppError::Invalid {
                field: "display_name",
            });
        }
        self.core.session.call("save professional profile", |api| {
            api.set_professional_profile(profile)
        })
    }

    /// Fetch the clients into `slot`, those with alerts first.
    pub fn load_clients(&self, slot: &Observable<Remote<Vec<ClientCard>>>) {
        self.core.fetch(slot, |core| {
            let mut cards: Vec<ClientCard> = core
                .session
                .call("read clients", Backend::pro_clients)?
                .into_iter()
                .map(|entry| ClientCard {
                    shared: shared(&entry),
                    alerts: entry.summary.as_ref().map_or(0, |summary| {
                        u32::try_from(summary.alerts.len()).unwrap_or(u32::MAX)
                    }),
                    entry,
                })
                .collect();
            cards.sort_by_key(|card| std::cmp::Reverse(card.alerts));
            Ok(cards)
        });
    }

    /// Fetch the summaries with alerts into `slot`.
    pub fn load_alerts(&self, slot: &Observable<Remote<Vec<ClientSummary>>>) {
        self.core.fetch(slot, |core| {
            core.session.call("read alerts", Backend::pro_alerts)
        });
    }

    /// Invite a client to share `categories` (cycle needs `cycle_level`).
    /// `base` is the link prefix the app answers.
    pub fn invite_client(
        &self,
        categories: Vec<GrantCategory>,
        cycle_level: Option<CycleLevel>,
        org: Option<Uuid>,
        expires_in_hours: u32,
        base: &str,
    ) -> Result<ClientInvite, AppError> {
        let request = CreateClientInvite {
            org_id: org,
            categories,
            cycle_level,
            expires_in_hours,
        };
        request.validate().map_err(|_| AppError::Invalid {
            field: "invitation",
        })?;
        let created: InviteCreated = self
            .core
            .session
            .call("invite client", |api| api.create_client_invite(&request))?;
        let url = format!("{}/{}", base.trim_end_matches('/'), created.token.expose());
        Ok(ClientInvite {
            id: created.id,
            code: created.code.map(|code| code.expose().to_owned()),
            qr_payload: url.clone(),
            url,
            expires_at_ms: created.expires_at_ms,
        })
    }

    /// Put a client who stopped sharing away (D5 "Archivar al cliente").
    pub fn archive(&self, client: Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("archive client", |api| api.archive_client(client))
    }

    /// Ask a client for one more category (D5 "Pedir acceso"); once per
    /// category and link.
    pub fn request_access(
        &self,
        client: Uuid,
        category: GrantCategory,
        cycle_level: Option<CycleLevel>,
    ) -> Result<Uuid, AppError> {
        let request = myos_api::links::RequestAccess {
            category,
            cycle_level,
        };
        request
            .validate()
            .map_err(|_| AppError::Invalid { field: "request" })?;
        self.core
            .session
            .call("request access", |api| api.request_access(client, &request))
    }

    /// Mark a client's alert resolved (DP1 "Marcar resuelta") or open it
    /// again.
    pub fn resolve_alert(
        &self,
        client: Uuid,
        kind: myos_api::summary::AlertKind,
        resolved: bool,
    ) -> Result<(), AppError> {
        self.core.session.call("resolve alert", |api| {
            api.resolve_alert(client, kind, resolved)
        })
    }

    /// Export the private notes about `client` as CSV at `dest` (D5
    /// "Exportar tus notas"): written, body.
    pub fn export_notes(&self, client: Uuid, dest: &std::path::Path) -> Result<u32, AppError> {
        let notes = self
            .core
            .db
            .read("read notes", |store| store.client_notes(client))?;
        let mut csv = String::from("written_at_ms,note\n");
        for (_, note) in &notes {
            myos_core::csv::push_number_cell(&mut csv, note.created_at.as_millisecond());
            csv.push(',');
            myos_core::csv::push_text_cell(&mut csv, &note.body);
            csv.push('\n');
        }
        std::fs::write(dest, csv).map_err(|source| AppError::File {
            operation: "write the notes",
            source,
        })?;
        Ok(u32::try_from(notes.len()).unwrap_or(u32::MAX))
    }

    /// Withdraw an unused invitation.
    pub fn revoke_invite(&self, invite: Uuid) -> Result<(), AppError> {
        self.core.session.call("withdraw invitation", |api| {
            api.revoke_client_invite(invite)
        })
    }

    /// Fetch a client's shared data into `slot`.
    pub fn load_client(&self, client: Uuid, slot: &Observable<Remote<ClientDetail>>) {
        self.core
            .fetch(slot, move |core| client_detail(core, client));
    }

    /// Forget the in-memory copies of clients' data (sign-out).
    pub fn forget_clients(&self) {
        self.core.mirrors.clear();
    }

    /// Send one of the professional's routines.
    pub fn send_routine(&self, client: Uuid, routine: RoutineId) -> Result<DeliveryInfo, AppError> {
        let stored = self
            .core
            .db
            .read("read routine", |store| store.routine(routine))?;
        let content = myos_store::transfer::routine_to_bytes(&stored.content)
            .map_err(|source| AppError::store("encode routine", source))?;
        self.send(client, DeliveryKind::Routine, stored.name, content)
    }

    /// Send one of the professional's nutrition plans.
    pub fn send_plan(&self, client: Uuid, plan: NutritionPlanId) -> Result<DeliveryInfo, AppError> {
        let stored = self
            .core
            .db
            .read("read nutrition plans", Store::nutrition_plans)?
            .into_iter()
            .find(|candidate| candidate.id == plan)
            .ok_or(AppError::store(
                "read nutrition plan",
                myos_store::Error::NotFound("nutrition plan"),
            ))?;
        let content = myos_store::transfer::plan_to_bytes(&stored.content)
            .map_err(|source| AppError::store("encode plan", source))?;
        self.send(
            client,
            DeliveryKind::NutritionPlan,
            stored.header.name,
            content,
        )
    }

    /// Send a nutrition plan written for `client` (DP3's "Guardar y
    /// enviar"): it never becomes a plan of the professional's own.
    pub fn send_nutrition_plan(
        &self,
        client: Uuid,
        name: String,
        content: &myos_core::nutrition::PlanContent,
    ) -> Result<DeliveryInfo, AppError> {
        content
            .validate()
            .map_err(|_| AppError::Invalid { field: "plan" })?;
        let bytes = myos_store::transfer::plan_to_bytes(content)
            .map_err(|source| AppError::store("encode plan", source))?;
        self.send(client, DeliveryKind::NutritionPlan, name, bytes)
    }

    /// Propose a periodization.
    pub fn send_periodization(
        &self,
        client: Uuid,
        title: String,
        phases: &[Phase],
    ) -> Result<DeliveryInfo, AppError> {
        let content = myos_store::transfer::phases_to_bytes(phases)
            .map_err(|source| AppError::store("encode periodization", source))?;
        self.send(client, DeliveryKind::Periodization, title, content)
    }

    /// Send a comment.
    pub fn send_comment(
        &self,
        client: Uuid,
        title: String,
        text: &str,
    ) -> Result<DeliveryInfo, AppError> {
        if !myos_api::common::valid_text(text, myos_api::deliveries::COMMENT_MAX) {
            return Err(AppError::Invalid { field: "comment" });
        }
        self.send(
            client,
            DeliveryKind::Comment,
            title,
            text.as_bytes().to_vec(),
        )
    }

    /// Assign one of the professional's routines to `clients` (DP2), as
    /// a copy or following its changes, seen from the start of `start` on
    /// the professional's clock (now when `None`). One delivery per
    /// client; each answer is the client's own.
    pub fn assign_routine(
        &self,
        routine: RoutineId,
        clients: &[Uuid],
        delivery: Delivery,
        start: Option<jiff::civil::Date>,
    ) -> Result<Vec<Assigned>, AppError> {
        if clients.is_empty() {
            return Err(AppError::Invalid { field: "clients" });
        }
        let stored = self
            .core
            .db
            .read("read routine", |store| store.routine(routine))?;
        let content = myos_store::transfer::routine_to_bytes(&stored.content)
            .map_err(|source| AppError::store("encode routine", source))?;
        let deliver_at_ms = match start {
            Some(day) if day > self.core.clock().today() => {
                let offset =
                    jiff::tz::Offset::from_seconds(i32::from(self.core.clock().offset_min()) * 60)
                        .unwrap_or(jiff::tz::Offset::UTC);
                Some(
                    offset
                        .to_timestamp(day.to_datetime(jiff::civil::Time::midnight()))
                        .map_err(|_| AppError::Invalid { field: "start" })?
                        .as_millisecond(),
                )
            }
            Some(_) | None => None,
        };
        Ok(clients
            .iter()
            .map(|client| {
                let request = CreateDelivery {
                    deliver_at_ms,
                    follow: delivery == Delivery::Follow,
                    kind: DeliveryKind::Routine,
                    title: stored.name.clone(),
                    content: Bytes(content.clone()),
                    about_entity: None,
                    about_id: Some(routine.uuid()),
                };
                (*client, self.deliver(*client, &request))
            })
            .collect())
    }

    /// Send a client's routine with a suggestion of DP1 applied: the
    /// client accepts it (their routine stays as it is until they do).
    pub fn apply_advice(
        &self,
        client: Uuid,
        advice: &ClientAdvice,
    ) -> Result<DeliveryInfo, AppError> {
        let content = with_mirror(&self.core, client, |store, _| {
            let routine = store
                .routine(advice.routine)
                .map_err(|error| AppError::store("read client routine", error))?;
            advice::applied(&routine.content, advice).ok_or(AppError::Invalid { field: "day" })
        })?;
        let bytes = myos_store::transfer::routine_to_bytes(&content)
            .map_err(|source| AppError::store("encode routine", source))?;
        self.send(
            client,
            DeliveryKind::Routine,
            advice.routine_name.clone(),
            bytes,
        )
    }

    /// Compose DP4's report of `client` over `period` with `parts`, from
    /// the client's shared data; parts whose category the client does not
    /// share are refused.
    pub fn compose_report(
        &self,
        client: Uuid,
        parts: &[ReportPart],
        period: DaySpan,
        comments: Vec<myos_api::report::ReportComment>,
    ) -> Result<myos_api::report::Report, AppError> {
        let profile = self
            .profile()?
            .ok_or(AppError::Invalid { field: "profile" })?;
        let today = self.core.clock().today();
        let language = self.core.language();
        let (sections, entry) = with_mirror(&self.core, client, |store, entry| {
            let shared = shared(entry);
            if parts.iter().any(|part| !shared.contains(&part.category())) {
                return Err(AppError::Invalid { field: "sections" });
            }
            let sections = report::compose(store, parts, period, today, &language)
                .map_err(|error| AppError::store("compose report", error))?;
            Ok((sections, entry.clone()))
        })?;
        // The organization's name is a courtesy line: without it the
        // report still goes.
        let org_name = entry.link.org_id.and_then(|org| {
            self.core
                .session
                .call("read organization", |api| api.org(org))
                .ok()
                .map(|org| org.name)
        });
        let report = myos_api::report::Report {
            version: myos_api::report::REPORT_VERSION,
            first_day: crate::account::day_number(period.first())
                .ok_or(AppError::Invalid { field: "period" })?,
            last_day: crate::account::day_number(period.last())
                .ok_or(AppError::Invalid { field: "period" })?,
            professional_name: profile.display_name,
            org_name,
            client_name: entry.link.client_name,
            sections,
            comments,
        };
        report
            .validate()
            .map_err(|_| AppError::Invalid { field: "report" })?;
        Ok(report)
    }

    /// Send a composed report (DP4's "Enviar a Sofía").
    pub fn send_report(
        &self,
        client: Uuid,
        title: String,
        report: &myos_api::report::Report,
    ) -> Result<DeliveryInfo, AppError> {
        let bytes = report
            .to_bytes()
            .map_err(|_| AppError::Invalid { field: "report" })?;
        self.send(client, DeliveryKind::Report, title, bytes)
    }

    /// Mail one invitation per row of an imported file (D4's "Importar"),
    /// each asking for `categories`; the server mails the link and code in
    /// the app's language and keeps no address.
    pub fn email_invites(
        &self,
        rows: &[ImportRow],
        categories: Vec<GrantCategory>,
        cycle_level: Option<CycleLevel>,
        org: Option<Uuid>,
    ) -> Result<myos_api::links::EmailInvitesSent, AppError> {
        let request = myos_api::links::EmailInvites {
            invite: CreateClientInvite {
                org_id: org,
                categories,
                cycle_level,
                expires_in_hours: myos_api::orgs::INVITE_HOURS_MAX.min(7 * 24),
            },
            language: Some(self.core.language()),
            recipients: rows
                .iter()
                .map(|row| myos_api::links::EmailRecipient {
                    name: row.name.clone(),
                    email: myos_api::Secret(row.email.clone()),
                })
                .collect(),
        };
        request
            .validate()
            .map_err(|_| AppError::Invalid { field: "import" })?;
        self.core
            .session
            .call("mail invitations", |api| api.email_client_invites(&request))
    }

    fn send(
        &self,
        client: Uuid,
        kind: DeliveryKind,
        title: String,
        content: Vec<u8>,
    ) -> Result<DeliveryInfo, AppError> {
        let request = CreateDelivery {
            deliver_at_ms: None,
            follow: false,
            kind,
            title,
            content: Bytes(content),
            about_entity: None,
            about_id: None,
        };
        self.deliver(client, &request)
    }

    fn deliver(&self, client: Uuid, request: &CreateDelivery) -> Result<DeliveryInfo, AppError> {
        request
            .validate()
            .map_err(|_| AppError::Invalid { field: "delivery" })?;
        self.core
            .session
            .call("send delivery", |api| api.send_delivery(client, request))
    }

    /// Withdraw a pending delivery.
    pub fn withdraw(&self, delivery: Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("withdraw delivery", |api| api.withdraw_delivery(delivery))
    }

    /// Fetch the deliveries sent into `slot`, pending first.
    pub fn load_sent(&self, slot: &Observable<Remote<Vec<DeliveryInfo>>>) {
        self.core.fetch(slot, |core| {
            let me = core.session.user().ok_or(AppError::SignedOut)?;
            let mut sent: Vec<DeliveryInfo> = core
                .session
                .call("read deliveries", Backend::deliveries)?
                .into_iter()
                .filter(|delivery| delivery.professional_id == me)
                .collect();
            sent.sort_by_key(|delivery| {
                (
                    delivery.state != DeliveryState::Pending,
                    std::cmp::Reverse(delivery.created_at_ms),
                )
            });
            Ok(sent)
        });
    }

    /// Add a private note about a client.
    pub fn add_note(
        &self,
        client: Uuid,
        about: Option<AttachmentOwner>,
        body: &str,
    ) -> Result<ClientNoteId, AppError> {
        self.core.db.write("add note", |store| {
            store.add_client_note(client, about, body)
        })
    }

    /// Change a note.
    pub fn update_note(&self, note: ClientNoteId, body: &str) -> Result<(), AppError> {
        self.core
            .db
            .write("edit note", |store| store.update_client_note(note, body))
    }

    /// Delete a note.
    pub fn delete_note(&self, note: ClientNoteId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete note", |store| store.delete_client_note(note))
    }
}

/// The parts of a client's detail read from their copy.
struct Parts {
    grid: Option<PlanGrid>,
    advice: Option<Vec<ClientAdvice>>,
    week: Option<Vec<MuscleLoad>>,
    sessions: Option<Vec<SessionCard>>,
    weight: Option<Vec<TrendPoint>>,
    check_ins: Option<Vec<DailyCheckIn>>,
    cycle: Option<Vec<CycleStatus>>,
    cycle_forecast: Option<Outlook>,
}

/// The client's live entry (link, grants, summary).
fn client_entry<B: Backend>(core: &Core<B>, client: Uuid) -> Result<ClientEntry, AppError> {
    core.session
        .call("read clients", Backend::pro_clients)?
        .into_iter()
        .find(|entry| entry.link.client_id == client)
        .ok_or(AppError::store(
            "read client",
            myos_store::Error::NotFound("client"),
        ))
}

/// Bring `client`'s copy up to date with the live grants and run `read`
/// on it. A copy read under other grants is dropped and read again from
/// scratch; one that failed half way too.
fn with_mirror<B: Backend, T>(
    core: &Core<B>,
    client: Uuid,
    read: impl FnOnce(&mut Store, &ClientEntry) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let entry = client_entry(core, client)?;
    let mut mirrors = core
        .mirrors
        .stores
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let grants = grant_key(&entry);
    if mirrors
        .get(&client)
        .is_some_and(|mirror| mirror.grants != grants)
    {
        mirrors.remove(&client);
    }
    if let std::collections::hash_map::Entry::Vacant(slot) = mirrors.entry(client) {
        slot.insert(Mirror {
            grants,
            store: new_mirror(core, client)?,
        });
    }
    let result = match mirrors.get_mut(&client) {
        Some(mirror) => {
            // The client's weeks start where their summary says; without one
            // the professional's own week stands in.
            let start = entry
                .summary
                .as_ref()
                .and_then(|summary| summary.week_first_day)
                .and_then(|day| {
                    jiff::civil::date(1970, 1, 1)
                        .checked_add(jiff::Span::new().days(i64::from(day)))
                        .ok()
                })
                .map(jiff::civil::Date::weekday);
            match start.map_or_else(|| core.week_start(), Ok) {
                Ok(start) => mirror.store.set_region_week_start(start),
                Err(error) => log::warn!("client week start unknown: {error}"),
            }
            pull(core, client, &mut mirror.store).and_then(|()| read(&mut mirror.store, &entry))
        }
        None => Err(AppError::Invalid {
            field: "client mirror",
        }),
    };
    if result.is_err() {
        mirrors.remove(&client);
    }
    result
}

/// Pull a client's new rows into their mirror and read the detail.
fn client_detail<B: Backend>(core: &Arc<Core<B>>, client: Uuid) -> Result<ClientDetail, AppError> {
    let (entry, parts) = with_mirror(core, client, |store, entry| {
        let categories = shared(entry);
        let cycle_level = cycle_level_of(entry);
        Ok((
            entry.clone(),
            read_parts(core, store, &categories, cycle_level)?,
        ))
    })?;
    let categories = shared(&entry);
    let notes = core
        .db
        .read("read notes", |store| store.client_notes(client))?;
    Ok(ClientDetail {
        client,
        cycle_level: cycle_level_of(&entry),
        summary: entry.summary,
        shared: categories,
        week: parts.week,
        sessions: parts.sessions,
        weight: parts.weight,
        check_ins: parts.check_ins,
        cycle: parts.cycle,
        cycle_forecast: parts.cycle_forecast,
        grid: parts.grid,
        advice: parts.advice,
        notes,
    })
}

/// The cycle level a live grant shares.
fn cycle_level_of(entry: &ClientEntry) -> Option<CycleLevel> {
    entry
        .link
        .grants
        .iter()
        .find(|grant| grant.category == GrantCategory::Cycle && grant.revoked_at_ms.is_none())
        .and_then(|grant| grant.cycle_level)
}

/// Apply the client's rows the copy has not seen.
fn pull<B: Backend>(core: &Core<B>, client: Uuid, mirror: &mut Store) -> Result<(), AppError> {
    let mut feed = ClientFeed {
        session: &core.session,
        client,
    };
    match mirror.sync_once(&mut feed) {
        Ok(_) => Ok(()),
        Err(myos_store::Error::Transport(inner)) => Err(match inner.downcast::<AppError>() {
            Ok(app) => *app,
            Err(other) => AppError::store("read client rows", myos_store::Error::Transport(other)),
        }),
        Err(other) => Err(AppError::store("read client rows", other)),
    }
}

/// Read what each shared category shows.
fn read_parts<B: Backend>(
    core: &Core<B>,
    mirror: &mut Store,
    categories: &[GrantCategory],
    cycle_level: Option<CycleLevel>,
) -> Result<Parts, AppError> {
    let has = |category| categories.contains(&category);
    let read = |error| AppError::store("read client data", error);
    let today = core.clock().today();
    let first = today
        .checked_sub(jiff::Span::new().days(CLIENT_DAYS))
        .unwrap_or(today);
    let span = DaySpan::new(first, today).ok_or(AppError::Invalid { field: "span" })?;
    let catalog = mirror.catalog().map_err(read)?;
    mirror
        .refresh_derived(&catalog, catalog.version)
        .map_err(read)?;
    let (grid, advice) = if has(GrantCategory::Training) {
        (
            Some(grid::plan_grid(mirror, today).map_err(read)?),
            Some(advice::advice(mirror, today, &core.language()).map_err(read)?),
        )
    } else {
        (None, None)
    };
    let (week, sessions) = if has(GrantCategory::Training) {
        let analysis = mirror.analyze_week(today, today, &catalog).map_err(read)?;
        let report = mirror.cached_week(today).map_err(read)?;
        let sessions_read = mirror.sessions_in(span).map_err(read)?;
        let mut sessions = sessions_read.sessions;
        sessions.sort_by_key(|session| std::cmp::Reverse(session.started_at));
        let ids: Vec<ExerciseId> = sessions
            .iter()
            .flat_map(|session| session.sets.iter().map(|set| set.exercise))
            .collect();
        let names = mirror
            .exercise_names(&ids, &core.language())
            .map_err(read)?;
        (
            Some(muscle_loads(report.as_ref(), &analysis)),
            Some(
                sessions
                    .iter()
                    .map(|session| card(session, &names, &sessions_read.feelings))
                    .collect(),
            ),
        )
    } else {
        (None, None)
    };
    let weight = if has(GrantCategory::Body) {
        Some(mirror.weight_trend(span).map_err(read)?)
    } else {
        None
    };
    let check_ins = if has(GrantCategory::Wellbeing) {
        Some(mirror.check_ins(span).map_err(read)?.rows)
    } else {
        None
    };
    let cycle = if has(GrantCategory::Cycle) {
        let ahead = today
            .checked_add(jiff::Span::new().days(7))
            .unwrap_or(today);
        let window = DaySpan::new(first, ahead).ok_or(AppError::Invalid { field: "span" })?;
        Some(mirror.published_cycle_status(window).map_err(read)?)
    } else {
        None
    };
    let cycle_forecast = match cycle_level {
        Some(CycleLevel::Full) if has(GrantCategory::Cycle) => {
            Some(mirror.shared_cycle_outlook(today).map_err(read)?)
        }
        Some(CycleLevel::Full | CycleLevel::Limited) | None => None,
    };
    Ok(Parts {
        grid,
        advice,
        week,
        sessions,
        weight,
        check_ins,
        cycle,
        cycle_forecast,
    })
}

fn new_mirror<B: Backend>(core: &Core<B>, client: Uuid) -> Result<Store, AppError> {
    let failed = |source| AppError::store("open client copy", source);
    let key = DatabaseKey::generate().map_err(failed)?;
    let mut store = Store::open_in_memory(&key).map_err(failed)?;
    // The account key only rewrites ids minted on this copy, and it mints
    // none.
    store
        .attach_account(client, &[0; 32], myos_store::AccountOrigin::Existing)
        .map_err(failed)?;
    core.platform
        .stores
        .attach_references(&mut store)
        .map_err(failed)?;
    Ok(store)
}
