//! The client side of professional links.
//!
//! Invitations, what is shared with whom (per category, from a day, until a day; cycle at its own level and
//! never part of "share everything"), revoking, the read audit, and the
//! deliveries a professional sends (routines, nutrition plans,
//! periodizations, comments).

use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::Date;
use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::links::{AcceptLink, AddGrant, AuditEntry, GrantRequest, LinkInfo, LinkPreview};
use myos_api::{CycleLevel, GrantCategory, Secret};
use myos_core::id::Id;
use myos_core::nutrition::PlanHeader;

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::state::Remote;

/// Version of the consent terms the user accepts in the grant dialog.
pub const TERMS_VERSION: u32 = 1;

/// One category the user chooses to share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrantChoice {
    /// What.
    pub category: GrantCategory,
    /// For cycle data: the day's status only, or every cycle table.
    pub cycle_level: Option<CycleLevel>,
    /// Rows dated before this day stay hidden.
    pub data_from: Option<Date>,
    /// The grant ends then.
    pub expires_at: Option<Timestamp>,
}

impl GrantChoice {
    /// Share `category` from now on, without end (cycle needs
    /// [`GrantChoice::cycle`]).
    #[must_use]
    pub const fn of(category: GrantCategory) -> Self {
        Self {
            category,
            cycle_level: None,
            data_from: None,
            expires_at: None,
        }
    }

    /// Share cycle data at `level`.
    #[must_use]
    pub const fn cycle(level: CycleLevel) -> Self {
        Self {
            category: GrantCategory::Cycle,
            cycle_level: Some(level),
            data_from: None,
            expires_at: None,
        }
    }

    /// The categories "share everything" stands for: never cycle, which is
    /// always chosen on its own.
    #[must_use]
    pub fn everything() -> Vec<Self> {
        GrantCategory::ALL
            .into_iter()
            .filter(|category| *category != GrantCategory::Cycle)
            .map(Self::of)
            .collect()
    }

    /// The grant this choice asks the server for.
    pub fn request(self) -> Result<GrantRequest, AppError> {
        if (self.category == GrantCategory::Cycle) != self.cycle_level.is_some() {
            return Err(AppError::Invalid {
                field: "cycle_level",
            });
        }
        let data_from_day = self
            .data_from
            .map(|day| {
                day.since(jiff::civil::date(1970, 1, 1))
                    .ok()
                    .map(|span| span.get_days())
                    .filter(|days| (0..=73_000).contains(days))
                    .ok_or(AppError::Invalid { field: "data_from" })
            })
            .transpose()?;
        Ok(GrantRequest {
            category: self.category,
            cycle_level: self.cycle_level,
            data_from_day,
            expires_at_ms: self.expires_at.map(Timestamp::as_millisecond),
        })
    }
}

/// What accepting a delivery did on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// A routine was added.
    Routine(myos_core::routine::RoutineId),
    /// A nutrition plan was added.
    NutritionPlan(myos_core::nutrition::NutritionPlanId),
    /// Phases were added to the plan.
    Periodization(u32),
    /// A comment: nothing to store.
    Comment,
    /// A report: read on the server, nothing to store.
    Report,
}

/// The client's consent use cases.
#[derive(Debug)]
pub struct Consent<B> {
    core: Arc<Core<B>>,
}

/// The token of an invitation link (`…/<token>`, the token itself, or the
/// invitation's short code as typed).
fn invitation_token(link: &str) -> Result<Secret, AppError> {
    // A short code typed instead of the link (`K7QM-2XPA`).
    if let Some(code) = myos_api::links::InviteCode::parse(link) {
        return Ok(Secret(code.display()));
    }
    let token = link
        .trim()
        .rsplit('/')
        .next()
        .and_then(|last| last.split(['?', '#']).next())
        .filter(|token| !token.is_empty() && token.len() <= myos_api::auth::TOKEN_MAX)
        .ok_or(AppError::Invalid {
            field: "invitation",
        })?;
    Ok(Secret(token.to_owned()))
}

impl<B: Backend> Consent<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Fetch the live links and their grants into `slot`.
    pub fn load_links(&self, slot: &Observable<Remote<Vec<LinkInfo>>>) {
        self.core
            .fetch(slot, |core| core.session.call("read links", Backend::links));
    }

    /// What an invitation asks for.
    pub fn preview(&self, link: &str) -> Result<LinkPreview, AppError> {
        let token = invitation_token(link)?;
        self.core
            .session
            .call("preview invitation", |api| api.preview_link(&token))
    }

    /// Accept an invitation sharing `choices` (all or nothing). Every
    /// choice must be one `preview` (the invitation's own preview) asked
    /// for: accepting grants less than asked, never more.
    pub fn accept(
        &self,
        link: &str,
        preview: &LinkPreview,
        choices: &[GrantChoice],
    ) -> Result<LinkInfo, AppError> {
        self.accept_named(link, preview, choices, None)
    }

    /// [`Consent::accept`] with the name the professional will see
    /// (blank: none; accounts carry no names).
    pub fn accept_named(
        &self,
        link: &str,
        preview: &LinkPreview,
        choices: &[GrantChoice],
        client_name: Option<&str>,
    ) -> Result<LinkInfo, AppError> {
        let client_name = client_name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        if client_name.as_deref().is_some_and(|name| {
            !myos_api::common::valid_text(name, myos_api::links::CLIENT_NAME_MAX)
        }) {
            return Err(AppError::Invalid {
                field: "client_name",
            });
        }
        if choices.is_empty() {
            return Err(AppError::Invalid { field: "grants" });
        }
        let token = invitation_token(link)?;
        let grants = choices
            .iter()
            .map(|choice| choice.request())
            .collect::<Result<Vec<_>, _>>()?;
        if !grants.iter().all(|grant| preview.offers(grant)) {
            return Err(AppError::Invalid { field: "grants" });
        }
        let request = AcceptLink {
            client_name,
            token,
            grants,
            terms_version: TERMS_VERSION,
        };
        let link = self
            .core
            .session
            .call("accept invitation", |api| api.accept_link(&request))?;
        self.publish_cycle_status_if_shared(&link);
        Ok(link)
    }

    /// Share one more category on a link.
    pub fn add_grant(&self, link: uuid::Uuid, choice: GrantChoice) -> Result<(), AppError> {
        let request = AddGrant {
            grant: choice.request()?,
            terms_version: TERMS_VERSION,
        };
        self.core
            .session
            .call("add grant", |api| api.add_grant(link, &request))
            .map(drop)
    }

    /// Change what a cycle grant shows.
    pub fn set_cycle_level(&self, grant: uuid::Uuid, level: CycleLevel) -> Result<(), AppError> {
        self.core.session.call("change cycle level", |api| {
            api.set_cycle_level(grant, level)
        })
    }

    /// Stop sharing one category.
    pub fn revoke(&self, grant: uuid::Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("revoke grant", |api| api.revoke_grant(grant))
    }

    /// End a link and every grant on it.
    pub fn end_link(&self, link: uuid::Uuid) -> Result<(), AppError> {
        self.core.session.call("end link", |api| api.end_link(link))
    }

    /// Fetch who read the user's data into `slot`.
    pub fn load_audit(&self, slot: &Observable<Remote<Vec<AuditEntry>>>) {
        self.core
            .fetch(slot, |core| core.session.call("read audit", Backend::audit));
    }

    /// Fetch the deliveries received into `slot`, pending first.
    ///
    /// A new version of a routine the user follows ("Seguir mis cambios")
    /// is taken at once, without asking again.
    pub fn load_deliveries(&self, slot: &Observable<Remote<Vec<DeliveryInfo>>>) {
        self.core.fetch(slot, |core| {
            let me = core.session.user().ok_or(AppError::SignedOut)?;
            let mut received: Vec<DeliveryInfo> = core
                .session
                .call("read deliveries", Backend::deliveries)?
                .into_iter()
                .filter(|delivery| delivery.client_id == me)
                .collect();
            let consent = Self {
                core: Arc::clone(core),
            };
            // Taken without asking only while the professional still has a
            // live link with a live grant of the delivery's category; else it
            // waits for the user.
            // Without the links (an older server, offline in between),
            // nothing is taken on its own.
            let links = core
                .session
                .call("read links", Backend::links)
                .unwrap_or_default();
            let sendable = |delivery: &DeliveryInfo| {
                links.iter().any(|link| {
                    link.professional_id == delivery.professional_id
                        && link.ended_at_ms.is_none()
                        && link.grants.iter().any(|grant| {
                            grant.category == delivery.kind.category()
                                && grant.revoked_at_ms.is_none()
                                && grant
                                    .expires_at_ms
                                    .is_none_or(|at| at > core.clock().now_ms())
                        })
                })
            };
            for delivery in &mut received {
                if !sendable(delivery) {
                    continue;
                }
                let followed = match (delivery.follow, delivery.about_id, delivery.state) {
                    (true, Some(upstream), DeliveryState::Pending) => core
                        .db
                        .read("read followed routine", |store| {
                            store.followed_routine_of(delivery.professional_id, upstream)
                        })?
                        .is_some(),
                    _ => false,
                };
                if followed {
                    consent.accept_delivery(delivery)?;
                    delivery.state = DeliveryState::Accepted;
                }
            }
            received.sort_by_key(|delivery| {
                (
                    delivery.state != DeliveryState::Pending,
                    std::cmp::Reverse(delivery.created_at_ms),
                )
            });
            Ok(received)
        });
    }

    /// Keep a delivery: its content is added to this device, then the
    /// server is told.
    pub fn accept_delivery(&self, delivery: &DeliveryInfo) -> Result<Applied, AppError> {
        let applied = self.apply(delivery)?;
        self.core
            .session
            .call("accept delivery", |api| api.accept_delivery(delivery.id))?;
        Ok(applied)
    }

    /// Answer a professional's request for one more category: sharing it
    /// adds the grant, then the request is answered.
    ///
    /// For the cycle the user picks the level (`cycle_level`), never wider
    /// than asked for; a request without a level counts as the day's state
    /// only.
    pub fn answer_request(
        &self,
        link: &LinkInfo,
        request: &myos_api::links::AccessRequest,
        share: bool,
        cycle_level: Option<CycleLevel>,
    ) -> Result<(), AppError> {
        let level = if request.category == GrantCategory::Cycle {
            let asked = request.cycle_level.unwrap_or(CycleLevel::Limited);
            let chosen = cycle_level.unwrap_or(CycleLevel::Limited);
            if chosen == CycleLevel::Full && asked == CycleLevel::Limited {
                return Err(AppError::Invalid {
                    field: "cycle_level",
                });
            }
            Some(chosen)
        } else {
            None
        };
        // The answer first: the server refuses a level wider than asked,
        // and then nothing is shared.
        self.core.session.call("answer request", |api| {
            api.answer_request(request.id, share, level.filter(|_| share))
        })?;
        if share {
            self.add_grant(
                link.id,
                GrantChoice {
                    category: request.category,
                    cycle_level: level,
                    data_from: None,
                    expires_at: None,
                },
            )?;
        }
        Ok(())
    }

    /// Dismiss a delivery.
    pub fn dismiss_delivery(&self, delivery: uuid::Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("dismiss delivery", |api| api.dismiss_delivery(delivery))
    }

    /// The professional's name as the links know it now; a delivery is kept
    /// without one when they cannot be read.
    fn professional_name(&self, professional: uuid::Uuid) -> Option<String> {
        self.core
            .session
            .call("read links", Backend::links)
            .ok()
            .and_then(|links| {
                links
                    .into_iter()
                    .find(|link| link.professional_id == professional)
                    .and_then(|link| link.professional_name)
            })
    }

    fn apply(&self, delivery: &DeliveryInfo) -> Result<Applied, AppError> {
        let bytes = &delivery.content.0;
        match delivery.kind {
            DeliveryKind::Routine => {
                let content = myos_store::transfer::routine_from_bytes(bytes).map_err(|_| {
                    AppError::Unreadable {
                        what: "routine delivery",
                    }
                })?;
                let professional_name = self.professional_name(delivery.professional_id);
                let routine = self.core.db.write("receive routine", |store| {
                    match (delivery.follow, delivery.about_id) {
                        (true, Some(upstream)) => store.receive_followed_routine(
                            &delivery.title,
                            delivery.professional_id,
                            professional_name.as_deref(),
                            Id::from(delivery.id),
                            upstream,
                            &content,
                        ),
                        _ => store.receive_delivered_routine(
                            &delivery.title,
                            delivery.professional_id,
                            professional_name.as_deref(),
                            Id::from(delivery.id),
                            &content,
                        ),
                    }
                })?;
                Ok(Applied::Routine(routine))
            }
            DeliveryKind::NutritionPlan => {
                let content = myos_store::transfer::plan_from_bytes(bytes).map_err(|_| {
                    AppError::Unreadable {
                        what: "plan delivery",
                    }
                })?;
                let professional_name = self.professional_name(delivery.professional_id);
                let header = PlanHeader {
                    name: delivery.title.clone(),
                    starts_on: None,
                    ends_on: None,
                    default_mode: None,
                };
                let plan = self.core.db.write("receive nutrition plan", |store| {
                    store.create_nutrition_plan(
                        &header,
                        Some((delivery.professional_id, professional_name.as_deref())),
                        &content,
                    )
                })?;
                Ok(Applied::NutritionPlan(plan))
            }
            DeliveryKind::Periodization => {
                let phases = myos_store::transfer::phases_from_bytes(bytes).map_err(|_| {
                    AppError::Unreadable {
                        what: "periodization delivery",
                    }
                })?;
                let count = u32::try_from(phases.len()).unwrap_or(u32::MAX);
                self.core.db.write("receive periodization", |store| {
                    phases
                        .into_iter()
                        .try_for_each(|phase| store.add_phase(phase).map(drop))
                })?;
                Ok(Applied::Periodization(count))
            }
            DeliveryKind::Comment => Ok(Applied::Comment),
            DeliveryKind::Report => Ok(Applied::Report),
        }
    }

    /// A new cycle grant reads the published day status: publish it now.
    fn publish_cycle_status_if_shared(&self, link: &LinkInfo) {
        let shared = link
            .grants
            .iter()
            .any(|grant| grant.category == GrantCategory::Cycle && grant.revoked_at_ms.is_none());
        if !shared {
            return;
        }
        let today = self.core.clock().today();
        let result = self.core.db.write("publish cycle status", |store| {
            if store.cycle_unavailable()?.is_some() {
                Ok(0)
            } else {
                store.publish_cycle_status(today, 7)
            }
        });
        if let Err(error) = result {
            log::warn!("{error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_never_includes_cycle() {
        let all = GrantChoice::everything();
        assert_eq!(all.len(), 4);
        assert!(
            all.iter()
                .all(|choice| choice.category != GrantCategory::Cycle)
        );
        assert!(GrantChoice::of(GrantCategory::Cycle).request().is_err());
        let cycle = GrantChoice::cycle(CycleLevel::Limited)
            .request()
            .expect("valid");
        assert_eq!(cycle.cycle_level, Some(CycleLevel::Limited));
        let dated = GrantChoice {
            data_from: Some(jiff::civil::date(1970, 1, 11)),
            ..GrantChoice::of(GrantCategory::Body)
        };
        assert_eq!(dated.request().expect("valid").data_from_day, Some(10));
    }

    #[test]
    fn invitation_links_yield_their_token() {
        assert_eq!(
            invitation_token("https://myos.example/i/abc123?x=1")
                .expect("token")
                .0,
            "abc123"
        );
        assert!(invitation_token("https://myos.example/i/").is_err());
    }
}
