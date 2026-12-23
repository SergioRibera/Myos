//! Client invitations, links, consent grants, audited professional reads,
//! client summaries and deliveries.

use myos_api::deliveries::{CreateDelivery, DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::links::{
    AcceptLink, AccessRequest, AddGrant, AuditEntry, ClientEntry, CreateClientInvite, GrantInfo,
    GrantRequest, LinkInfo, LinkPreview, RequestAccess,
};
use myos_api::orgs::{Colleague, InviteCreated, ProfessionalKind};
use myos_api::summary::{Alert, AlertKind, ClientSummary, MapCell, PublishSummary};
use myos_api::{Bytes, CycleLevel, ErrorCode, GrantCategory};
use myos_sync_wire::protocol::{PullPage, RemoteRow};
use tokio_postgres::Transaction;
use uuid::Uuid;

use super::account::{audit_entry, categories, cycle_level};
use super::{Db, DbError, MAX_PAGE, PAGE_BYTES, act_as, now_ms};
use crate::secret::Token;

/// Which links of the caller to load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    /// Links where the caller is the client.
    Client,
    /// Links where the caller is the professional.
    Professional,
    /// Both.
    Both,
}

const fn level(level: CycleLevel) -> i16 {
    match level {
        CycleLevel::Limited => 1,
        CycleLevel::Full => 2,
    }
}

fn level_code(cycle: Option<CycleLevel>) -> Option<i16> {
    cycle.map(level)
}

fn category_code(category: GrantCategory) -> i16 {
    i16::try_from(category.code()).unwrap_or(i16::MAX)
}

fn grant_info(row: &tokio_postgres::Row) -> Result<GrantInfo, DbError> {
    let category: i16 = row.get(2);
    Ok(GrantInfo {
        id: row.get(0),
        category: u16::try_from(category)
            .ok()
            .and_then(GrantCategory::from_code)
            .ok_or(DbError::Corrupt)?,
        cycle_level: cycle_level(row.get(3)),
        data_from_day: row.get(4),
        expires_at_ms: row.get(5),
        granted_at_ms: row.get(6),
        revoked_at_ms: row.get(7),
    })
}

/// Links of `user` on `side` (ended ones too with `all`), with their
/// grants.
pub(super) async fn load_links(
    tx: &Transaction<'_>,
    user: Uuid,
    side: Side,
    all: bool,
) -> Result<Vec<LinkInfo>, DbError> {
    let (as_client, as_professional) = match side {
        Side::Client => (true, false),
        Side::Professional => (false, true),
        Side::Both => (true, true),
    };
    let rows = tx
        .query(
            "SELECT l.id, l.client_id, l.professional_id, p.display_name, l.org_id, o.name,
                    epoch_ms(l.created_at), epoch_ms(l.ended_at), l.client_name,
                    l.pro_archived_at IS NOT NULL
             FROM client_link l
             LEFT JOIN professional p ON p.user_id = l.professional_id
             LEFT JOIN organization o ON o.id = l.org_id
             WHERE (($2 AND l.client_id = $1) OR ($3 AND l.professional_id = $1))
               AND ($4 OR l.ended_at IS NULL)
             ORDER BY l.created_at",
            &[&user, &as_client, &as_professional, &all],
        )
        .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.get(0)).collect();
    let grants = tx
        .query(
            "SELECT id, link_id, category, access, data_from - date '1970-01-01',
                    epoch_ms(expires_at), epoch_ms(granted_at), epoch_ms(revoked_at)
             FROM consent_grant WHERE link_id = ANY ($1) ORDER BY granted_at, id",
            &[&ids],
        )
        .await?;
    let requests = tx
        .query(
            "SELECT id, link_id, category, cycle_access, epoch_ms(created_at), accepted
             FROM access_request WHERE link_id = ANY ($1) ORDER BY created_at",
            &[&ids],
        )
        .await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.get(0);
            Ok(LinkInfo {
                client_name: row.get(8),
                archived: row.get(9),
                requests: requests
                    .iter()
                    .filter(|request| request.get::<_, Uuid>(1) == id)
                    .map(|request| {
                        let category: i16 = request.get(2);
                        Ok(AccessRequest {
                            id: request.get(0),
                            link_id: id,
                            category: u16::try_from(category)
                                .ok()
                                .and_then(GrantCategory::from_code)
                                .ok_or(DbError::Corrupt)?,
                            cycle_level: cycle_level(request.get(3)),
                            created_at_ms: request.get(4),
                            answer: request.get(5),
                        })
                    })
                    .collect::<Result<_, DbError>>()?,
                id,
                client_id: row.get(1),
                professional_id: row.get(2),
                professional_name: row.get(3),
                org_id: row.get(4),
                org_name: row.get(5),
                created_at_ms: row.get(6),
                ended_at_ms: row.get(7),
                grants: grants
                    .iter()
                    .filter(|grant| grant.get::<_, Uuid>(1) == id)
                    .map(grant_info)
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect()
}

/// Reads of the caller's data, and reads the caller made, newest first
/// (at most 1000).
pub(super) async fn load_audit(
    tx: &Transaction<'_>,
    user: Uuid,
) -> Result<Vec<AuditEntry>, DbError> {
    tx.query(
        "SELECT actor_id, client_id, categories, action, rows, epoch_ms(at) FROM access_audit
         WHERE client_id = $1 OR actor_id = $1 ORDER BY at DESC, id DESC LIMIT 1000",
        &[&user],
    )
    .await?
    .iter()
    .map(audit_entry)
    .collect()
}

fn delivery_info(row: &tokio_postgres::Row) -> Result<DeliveryInfo, DbError> {
    let about: Option<i16> = row.get(6);
    Ok(DeliveryInfo {
        follow: row.get(11),
        deliver_at_ms: row.get(12),
        id: row.get(0),
        professional_id: row.get(1),
        client_id: row.get(2),
        kind: DeliveryKind::from_code(row.get(3)).ok_or(DbError::Corrupt)?,
        title: row.get(4),
        content: Bytes(row.get(5)),
        about_entity: about.and_then(|code| u16::try_from(code).ok()),
        about_id: row.get(7),
        state: DeliveryState::from_code(row.get(8)).ok_or(DbError::Corrupt)?,
        created_at_ms: row.get(9),
        answered_at_ms: row.get(10),
    })
}

const DELIVERY_COLUMNS: &str = "id, professional_id, client_id, kind, title, content, \
     about_entity, about_id, state, epoch_ms(created_at), epoch_ms(answered_at), follow, \
     epoch_ms(deliver_at)";

/// Deliveries the caller sent or received (one with `id`), newest first.
pub(super) async fn load_deliveries(
    tx: &Transaction<'_>,
    user: Uuid,
    id: Option<Uuid>,
) -> Result<Vec<DeliveryInfo>, DbError> {
    tx.query(
        &format!(
            "SELECT {DELIVERY_COLUMNS} FROM delivery
             WHERE (professional_id = $1
                    OR client_id = $1 AND (deliver_at IS NULL OR deliver_at <= now())
                       -- Pending ones only while the sender may still send
                       -- them: a live link with a live grant of their
                       -- category.
                       AND (state <> 1 OR EXISTS (
                         SELECT 1 FROM consent_grant g
                         JOIN client_link l ON l.id = g.link_id AND l.ended_at IS NULL
                         WHERE g.client_id = delivery.client_id
                           AND g.professional_id = delivery.professional_id
                           AND g.category = delivery_category(delivery.kind)
                           AND grant_live(g))))
               AND ($2::uuid IS NULL OR id = $2)
             ORDER BY created_at DESC LIMIT 500"
        ),
        &[&user, &id],
    )
    .await?
    .iter()
    .map(delivery_info)
    .collect()
}

fn summary(row: &tokio_postgres::Row) -> ClientSummary {
    let kinds: Vec<i16> = row.get(3);
    let values: Vec<i64> = row.get(4);
    let bp: Option<i32> = row.get(2);
    let weeks: Vec<Option<i32>> = row.get(7);
    let muscles: Vec<i16> = row.get(8);
    let levels: Vec<i16> = row.get(9);
    let trained: Vec<i16> = row.get(10);
    let goal: Option<i16> = row.get(6);
    let details: Vec<Option<i16>> = row.get(11);
    let since: Vec<Option<i64>> = row.get(12);
    ClientSummary {
        week_first_day: row.get(13),
        goal: goal.and_then(|code| u16::try_from(code).ok()),
        adherence_weeks: weeks
            .into_iter()
            .map(|bp| bp.and_then(|bp| u32::try_from(bp).ok()))
            .collect(),
        map: muscles
            .iter()
            .zip(&levels)
            .filter_map(|(&muscle, &level)| {
                Some(MapCell {
                    muscle: u16::try_from(muscle).ok()?,
                    level: u8::try_from(level).ok()?,
                })
            })
            .collect(),
        kinds: trained
            .iter()
            .filter_map(|&kind| u16::try_from(kind).ok())
            .collect(),
        client_id: row.get(0),
        last_session_day: row.get(1),
        week_adherence_bp: bp.and_then(|bp| u32::try_from(bp).ok()),
        alerts: kinds
            .iter()
            .zip(&values)
            .enumerate()
            .filter_map(|(at, (&kind, &value))| {
                Some(Alert {
                    kind: AlertKind::from_code(kind)?,
                    value,
                    detail: details
                        .get(at)
                        .copied()
                        .flatten()
                        .and_then(|code| u16::try_from(code).ok()),
                    since_ms: since.get(at).copied().flatten(),
                })
            })
            .collect(),
        updated_at_ms: row.get(5),
    }
}

async fn add_grant(
    tx: &Transaction<'_>,
    link: Uuid,
    grant: &GrantRequest,
    terms_version: u32,
) -> Result<Uuid, DbError> {
    let terms =
        i32::try_from(terms_version).map_err(|_| DbError::Refused(ErrorCode::InvalidRequest))?;
    Ok(tx
        .query_one(
            "SELECT consent_grant_create($1, $2, $3, date '1970-01-01' + $4::integer,
                                         to_timestamp($5::bigint / 1000.0), $6)",
            &[
                &link,
                &category_code(grant.category),
                &level_code(grant.cycle_level),
                &grant.data_from_day,
                &grant.expires_at_ms,
                &terms,
            ],
        )
        .await?
        .get(0))
}

impl Db {
    /// Client invitations the professional mailed in the last 24 hours.
    pub(crate) async fn mailed_invites_today(&self, professional: Uuid) -> Result<u32, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let count: i64 = tx
            .query_one(
                "SELECT count(*) FROM client_invite
                 WHERE professional_id = $1 AND emailed AND created_at > now() - interval '1 day'",
                &[&professional],
            )
            .await?
            .get(0);
        tx.commit().await?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    /// A professional invites a client (single use), openable with the
    /// token or the short code whose keyed hash is `code_hash`;
    /// `suggested_name` and `emailed` for invitations sent by mail.
    pub(crate) async fn create_client_invite(
        &self,
        professional: Uuid,
        request: &CreateClientInvite,
        code_hash: &[u8; 32],
        suggested_name: Option<&str>,
        emailed: bool,
    ) -> Result<InviteCreated, DbError> {
        let token = Token::generate()?;
        let codes: Vec<i16> = request
            .categories
            .iter()
            .copied()
            .map(category_code)
            .collect();
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let exists = tx
            .query_opt(
                "SELECT 1 FROM professional WHERE user_id = $1",
                &[&professional],
            )
            .await?
            .is_some();
        if !exists {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        let id = Uuid::now_v7();
        let row = tx
            .query_one(
                "INSERT INTO client_invite
                   (id, professional_id, org_id, token_hash, categories, cycle_access, expires_at,
                    code_hash, suggested_name, emailed)
                 VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(hours => $7), $8, $9, $10)
                 RETURNING epoch_ms(expires_at)",
                &[
                    &id,
                    &professional,
                    &request.org_id,
                    &token.hash.as_slice(),
                    &codes,
                    &level_code(request.cycle_level),
                    &i32::try_from(request.expires_in_hours).unwrap_or(i32::MAX),
                    &code_hash.as_slice(),
                    &suggested_name,
                    &emailed,
                ],
            )
            .await
            // The policy refuses an organization the caller is not in.
            .map_err(|error| match DbError::from(error) {
                DbError::Refused(ErrorCode::Forbidden) | DbError::Postgres(_) => {
                    DbError::Refused(ErrorCode::Forbidden)
                }
                other => other,
            })?;
        tx.commit().await?;
        Ok(InviteCreated {
            id,
            token: myos_api::Secret(token.text),
            expires_at_ms: row.get(0),
            code: None,
        })
    }

    /// The professional withdraws an unused invitation.
    pub(crate) async fn revoke_client_invite(
        &self,
        professional: Uuid,
        id: Uuid,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let changed = tx
            .execute(
                "UPDATE client_invite SET revoked_at = now()
                 WHERE id = $1 AND professional_id = $2 AND used_at IS NULL AND revoked_at IS NULL",
                &[&id, &professional],
            )
            .await?;
        tx.commit().await?;
        if changed == 0 {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        Ok(())
    }

    /// What a client sees of an invitation.
    pub(crate) async fn preview_link(
        &self,
        user: Uuid,
        hash: &[u8; 32],
    ) -> Result<LinkPreview, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_one(
                "SELECT professional_id, display_name, kind, org_name, categories, cycle_access,
                        epoch_ms(expires_at), suggested_name
                 FROM client_invite_preview($1)",
                &[&hash.as_slice()],
            )
            .await?;
        tx.commit().await?;
        let codes: Vec<i16> = row.get(4);
        Ok(LinkPreview {
            professional_id: row.get(0),
            professional_name: row.get(1),
            professional_kind: ProfessionalKind::from_code(row.get(2)).ok_or(DbError::Corrupt)?,
            org_name: row.get(3),
            categories: categories(&codes),
            cycle_level: cycle_level(row.get(5)),
            expires_at_ms: row.get(6),
            suggested_name: row.get(7),
        })
    }

    /// The client accepts an invitation with the grants it chose; all or
    /// nothing.
    pub(crate) async fn accept_link(
        &self,
        user: Uuid,
        hash: &[u8; 32],
        request: &AcceptLink,
    ) -> Result<LinkInfo, DbError> {
        let mut client = self.client().await?;
        let mut tx = client.transaction().await?;
        act_as(&tx, user).await?;
        // What the invitation asked for, read before accepting consumes it,
        // under a savepoint so a refusal leaves the transaction usable: the
        // acceptance's own refusals (expired, own invitation) answer first.
        let asked = {
            let savepoint = tx.savepoint("invite_preview").await?;
            let read = savepoint
                .query_one(
                    "SELECT categories, cycle_access FROM client_invite_preview($1)",
                    &[&hash.as_slice()],
                )
                .await;
            if read.is_ok() {
                savepoint.commit().await?;
            } else {
                savepoint.rollback().await?;
            }
            read
        };
        let link: Uuid = tx
            .query_one("SELECT client_invite_accept($1)", &[&hash.as_slice()])
            .await?
            .get(0);
        let asked = asked?;
        let codes: Vec<i16> = asked.get(0);
        let offer = LinkPreview {
            professional_id: Uuid::nil(),
            professional_name: String::new(),
            professional_kind: ProfessionalKind::Other,
            org_name: None,
            categories: categories(&codes),
            cycle_level: cycle_level(asked.get(1)),
            expires_at_ms: 0,
            suggested_name: None,
        };
        // Granting more than was asked for is refused; nothing is kept.
        if !request.grants.iter().all(|grant| offer.offers(grant)) {
            return Err(DbError::Refused(ErrorCode::InvalidRequest));
        }
        for grant in &request.grants {
            add_grant(&tx, link, grant, request.terms_version).await?;
        }
        if let Some(name) = &request.client_name {
            tx.execute("SELECT client_link_set_name($1, $2)", &[&link, name])
                .await?;
        }
        let info = load_links(&tx, user, Side::Client, false)
            .await?
            .into_iter()
            .find(|info| info.id == link)
            .ok_or(DbError::Corrupt)?;
        tx.commit().await?;
        Ok(info)
    }

    /// The client shares one more category on a live link.
    pub(crate) async fn add_grant(
        &self,
        user: Uuid,
        link: Uuid,
        request: &AddGrant,
    ) -> Result<GrantInfo, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let id = add_grant(&tx, link, &request.grant, request.terms_version).await?;
        let row = tx
            .query_one(
                "SELECT id, link_id, category, access, data_from - date '1970-01-01',
                        epoch_ms(expires_at), epoch_ms(granted_at), epoch_ms(revoked_at)
                 FROM consent_grant WHERE id = $1",
                &[&id],
            )
            .await?;
        tx.commit().await?;
        grant_info(&row)
    }

    /// The client changes the level of a live cycle grant.
    pub(crate) async fn set_cycle_level(
        &self,
        user: Uuid,
        grant: Uuid,
        level: CycleLevel,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute(
            "SELECT consent_grant_set_access($1, $2)",
            &[&grant, &level_code(Some(level))],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The client or the professional ends one grant.
    pub(crate) async fn revoke_grant(&self, user: Uuid, grant: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute("SELECT consent_grant_revoke($1)", &[&grant])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Either party ends a link and every grant on it.
    pub(crate) async fn end_link(&self, user: Uuid, link: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute("SELECT link_end($1)", &[&link]).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The caller's live links as a client.
    pub(crate) async fn client_links(&self, user: Uuid) -> Result<Vec<LinkInfo>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let links = load_links(&tx, user, Side::Client, false).await?;
        tx.commit().await?;
        Ok(links)
    }

    /// Reads of the caller's data (and reads the caller made).
    pub(crate) async fn audit(&self, user: Uuid) -> Result<Vec<AuditEntry>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let audit = load_audit(&tx, user).await?;
        tx.commit().await?;
        Ok(audit)
    }

    /// The professional's live clients with what each summary may show
    /// (every summary read is audited).
    pub(crate) async fn pro_clients(
        &self,
        professional: Uuid,
    ) -> Result<Vec<ClientEntry>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        // Live links, and ended ones of the last 180 days not put away
        // (D5: the client stopped sharing).
        let cutoff = now_ms() - 180 * 86_400_000;
        let links: Vec<LinkInfo> = load_links(&tx, professional, Side::Professional, true)
            .await?
            .into_iter()
            .filter(|link| {
                link.ended_at_ms
                    .is_none_or(|ended| ended >= cutoff && !link.archived)
            })
            .collect();
        let resolutions = tx
            .query(
                "SELECT client_id, kind FROM alert_resolution
                 WHERE professional_id = $1 AND alert_resolution_allowed(client_id, kind)",
                &[&professional],
            )
            .await?;
        let mut teams = Vec::with_capacity(links.len());
        for link in &links {
            let team: Vec<Colleague> = tx
                .query(
                    "SELECT user_id, display_name, kind FROM client_team($1)",
                    &[&link.client_id],
                )
                .await?
                .iter()
                .filter_map(|row| {
                    Some(Colleague {
                        user_id: row.get(0),
                        display_name: row.get(1),
                        kind: ProfessionalKind::from_code(row.get(2))?,
                    })
                })
                .collect();
            teams.push(team);
        }
        let summaries: Vec<ClientSummary> = tx
            .query(
                "SELECT client_id, last_session_day, week_adherence_bp, alert_kinds, alert_values,
                        epoch_ms(updated_at), goal, adherence_weeks, map_muscles, map_levels, kinds,
                        alert_details, alert_since, week_first_day
                 FROM pro_client_summaries(NULL)",
                &[],
            )
            .await?
            .iter()
            .map(summary)
            .collect();
        tx.commit().await?;
        Ok(links
            .into_iter()
            .zip(teams)
            .map(|(link, team)| {
                let summary = summaries
                    .iter()
                    .find(|summary| {
                        summary.client_id == link.client_id && link.ended_at_ms.is_none()
                    })
                    .cloned();
                let resolved = resolutions
                    .iter()
                    .filter(|row| row.get::<_, Uuid>(0) == link.client_id)
                    .filter_map(|row| AlertKind::from_code(row.get(1)))
                    .collect();
                ClientEntry {
                    link,
                    summary,
                    team,
                    resolved,
                }
            })
            .collect())
    }

    /// The summary of one client, cut to the professional's grants.
    pub(crate) async fn pro_client_summary(
        &self,
        professional: Uuid,
        client_id: Uuid,
    ) -> Result<ClientSummary, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let found: Option<ClientSummary> = tx
            .query_opt(
                "SELECT client_id, last_session_day, week_adherence_bp, alert_kinds, alert_values,
                        epoch_ms(updated_at), goal, adherence_weeks, map_muscles, map_levels, kinds,
                        alert_details, alert_since, week_first_day
                 FROM pro_client_summaries($1)",
                &[&client_id],
            )
            .await?
            .as_ref()
            .map(summary);
        tx.commit().await?;
        found.ok_or(DbError::Refused(ErrorCode::NoGrant))
    }

    /// A page of a client's rows the professional may read (audited).
    /// Page until an empty page.
    pub(crate) async fn pro_client_rows(
        &self,
        professional: Uuid,
        client_id: Uuid,
        after: i64,
        limit: u32,
    ) -> Result<PullPage, DbError> {
        let limit = i32::try_from(limit.clamp(1, MAX_PAGE)).unwrap_or(1);
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let rows = tx
            .query(
                "SELECT entity, row_id, op, hlc, node, rev, payload_ver, payload
                 FROM pro_client_rows($1, $2, $3, $4)",
                &[&client_id, &after, &limit, &PAGE_BYTES],
            )
            .await?;
        tx.commit().await?;
        let mut page = Vec::with_capacity(rows.len());
        for row in &rows {
            let entity: i16 = row.get(0);
            let op: i16 = row.get(2);
            let hlc: i64 = row.get(3);
            let payload_ver: i16 = row.get(6);
            page.push(RemoteRow {
                entity: u16::try_from(entity).map_err(|_| DbError::Corrupt)?,
                row_id: row.get(1),
                op: u16::try_from(op).map_err(|_| DbError::Corrupt)?,
                hlc: u64::try_from(hlc).map_err(|_| DbError::Corrupt)?,
                node: row.get(4),
                server_rev: row.get(5),
                payload_ver: u16::try_from(payload_ver).map_err(|_| DbError::Corrupt)?,
                payload: row.get(7),
            });
        }
        Ok(PullPage {
            next: page.last().map_or(after, |row| row.server_rev),
            more: !page.is_empty(),
            rows: page,
            server_time_ms: now_ms(),
            min_proto: 0,
            horizon: 0,
        })
    }

    /// The client's device publishes its summary.
    pub(crate) async fn publish_summary(
        &self,
        user: Uuid,
        summary: &PublishSummary,
    ) -> Result<(), DbError> {
        let kinds: Vec<i16> = summary
            .alerts
            .iter()
            .map(|alert| alert.kind.code())
            .collect();
        let values: Vec<i64> = summary.alerts.iter().map(|alert| alert.value).collect();
        let details: Vec<Option<i16>> = summary
            .alerts
            .iter()
            .map(|alert| alert.detail.and_then(|code| i16::try_from(code).ok()))
            .collect();
        let bp = summary
            .week_adherence_bp
            .map(|bp| i32::try_from(bp).unwrap_or(i32::MAX));
        let goal = summary.goal.and_then(|code| i16::try_from(code).ok());
        let weeks: Vec<Option<i32>> = summary
            .adherence_weeks
            .iter()
            .map(|bp| bp.and_then(|bp| i32::try_from(bp).ok()))
            .collect();
        let muscles: Vec<i16> = summary
            .map
            .iter()
            .map(|cell| i16::try_from(cell.muscle).unwrap_or(i16::MAX))
            .collect();
        let levels: Vec<i16> = summary
            .map
            .iter()
            .map(|cell| i16::from(cell.level))
            .collect();
        let trained: Vec<i16> = summary
            .kinds
            .iter()
            .map(|kind| i16::try_from(*kind).unwrap_or(i16::MAX))
            .collect();
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute(
            // An alert already in the last summary keeps the time it was
            // first seen; a new one starts now.
            "INSERT INTO client_summary
               (client_id, last_session_day, week_adherence_bp, alert_kinds, alert_values,
                goal, adherence_weeks, map_muscles, map_levels, kinds, alert_details, alert_since,
                week_first_day)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                     array_fill(now(), ARRAY[cardinality($4::smallint[])]), $12)
             ON CONFLICT (client_id) DO UPDATE SET
               last_session_day = excluded.last_session_day,
               week_adherence_bp = excluded.week_adherence_bp,
               alert_since = ARRAY(
                 SELECT coalesce(
                          (SELECT old.t FROM unnest(client_summary.alert_kinds,
                                                    client_summary.alert_since) AS old (k, t)
                           WHERE old.k = fresh.k LIMIT 1),
                          now())
                 FROM unnest(excluded.alert_kinds) WITH ORDINALITY AS fresh (k, n)
                 ORDER BY fresh.n),
               alert_kinds = excluded.alert_kinds, alert_values = excluded.alert_values,
               alert_details = excluded.alert_details,
               goal = excluded.goal, adherence_weeks = excluded.adherence_weeks,
               map_muscles = excluded.map_muscles, map_levels = excluded.map_levels,
               kinds = excluded.kinds, week_first_day = excluded.week_first_day,
               updated_at = now()",
            &[
                &user,
                &summary.last_session_day,
                &bp,
                &kinds,
                &values,
                &goal,
                &weeks,
                &muscles,
                &levels,
                &trained,
                &details,
                &summary.week_first_day,
            ],
        )
        .await?;
        tx.execute("SELECT alert_resolution_clear($1)", &[&kinds])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// A professional sends a linked client something; needs a live grant
    /// of the kind's category.
    pub(crate) async fn create_delivery(
        &self,
        professional: Uuid,
        client_id: Uuid,
        request: &CreateDelivery,
    ) -> Result<DeliveryInfo, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let granted: Option<Vec<i16>> = tx
            .query_one("SELECT professional_categories($1)", &[&client_id])
            .await?
            .get(0);
        let granted = granted.unwrap_or_default();
        if !granted.contains(&category_code(request.kind.category())) {
            return Err(DbError::Refused(ErrorCode::NoGrant));
        }
        // A report needs a live grant of every section's category (the
        // insert policy checks it again).
        let report_categories: Option<Vec<i16>> = match request.kind {
            DeliveryKind::Report => {
                let report = myos_api::report::Report::from_bytes(&request.content.0)
                    .map_err(DbError::Refused)?;
                let needed: Vec<i16> = report.categories().into_iter().map(category_code).collect();
                if !needed.iter().all(|code| granted.contains(code)) {
                    return Err(DbError::Refused(ErrorCode::NoGrant));
                }
                Some(needed)
            }
            DeliveryKind::Routine
            | DeliveryKind::NutritionPlan
            | DeliveryKind::Periodization
            | DeliveryKind::Comment => None,
        };
        let id = Uuid::now_v7();
        let about = request
            .about_entity
            .map(|entity| i16::try_from(entity).unwrap_or(i16::MAX));
        tx.execute(
            "INSERT INTO delivery
               (id, professional_id, client_id, kind, title, content, about_entity, about_id,
                follow, deliver_at, report_categories)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, to_timestamp($10::bigint / 1000.0), $11)",
            &[
                &id,
                &professional,
                &client_id,
                &request.kind.code(),
                &request.title,
                &request.content.0,
                &about,
                &request.about_id,
                &request.follow,
                &request.deliver_at_ms,
                &report_categories,
            ],
        )
        .await?;
        let info = load_deliveries(&tx, professional, Some(id))
            .await?
            .into_iter()
            .next()
            .ok_or(DbError::Corrupt)?;
        tx.commit().await?;
        Ok(info)
    }

    /// Deliveries the caller sent or received.
    pub(crate) async fn deliveries(&self, user: Uuid) -> Result<Vec<DeliveryInfo>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let list = load_deliveries(&tx, user, None).await?;
        tx.commit().await?;
        Ok(list)
    }

    /// The client names themselves on a live link.
    pub(crate) async fn set_client_name(
        &self,
        user: Uuid,
        link: Uuid,
        name: &str,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute("SELECT client_link_set_name($1, $2)", &[&link, &name])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The professional puts a client's ended links away.
    pub(crate) async fn archive_client(
        &self,
        professional: Uuid,
        client_id: Uuid,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        tx.execute("SELECT client_link_archive($1)", &[&client_id])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The professional asks a client for one more category (once).
    pub(crate) async fn request_access(
        &self,
        professional: Uuid,
        client_id: Uuid,
        request: &RequestAccess,
    ) -> Result<Uuid, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        let id: Uuid = tx
            .query_one(
                "SELECT access_request_create($1, $2, $3)",
                &[
                    &client_id,
                    &category_code(request.category),
                    &level_code(request.cycle_level),
                ],
            )
            .await?
            .get(0);
        tx.commit().await?;
        Ok(id)
    }

    /// The professional marks a client's alert resolved, or opens it again.
    pub(crate) async fn resolve_alert(
        &self,
        professional: Uuid,
        client_id: Uuid,
        kind: AlertKind,
        resolved: bool,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, professional).await?;
        // Only alerts the professional may see: a live grant of the
        // alert's category on a live link (the policy checks it too).
        let allowed: bool = tx
            .query_one(
                "SELECT alert_resolution_allowed($1, $2)",
                &[&client_id, &kind.code()],
            )
            .await?
            .get(0);
        if !allowed {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        if resolved {
            tx.execute(
                "INSERT INTO alert_resolution (professional_id, client_id, kind)
                 SELECT $1, $2, $3 WHERE alert_resolution_allowed($2, $3)
                 ON CONFLICT DO NOTHING",
                &[&professional, &client_id, &kind.code()],
            )
            .await?;
        } else {
            tx.execute(
                "DELETE FROM alert_resolution
                 WHERE professional_id = $1 AND client_id = $2 AND kind = $3",
                &[&professional, &client_id, &kind.code()],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The client answers a request for more data; for the cycle, with the
    /// level shared (never wider than asked for).
    pub(crate) async fn answer_request(
        &self,
        user: Uuid,
        request: Uuid,
        accepted: bool,
        cycle: Option<CycleLevel>,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute(
            "SELECT access_request_answer($1, $2, $3)",
            &[&request, &accepted, &level_code(cycle)],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Answer a pending delivery: the client accepts or dismisses, the
    /// professional withdraws.
    pub(crate) async fn answer_delivery(
        &self,
        user: Uuid,
        id: Uuid,
        state: DeliveryState,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let changed = tx
            .execute(
                "UPDATE delivery SET state = $2, answered_at = now() WHERE id = $1 AND state = 1",
                &[&id, &state.code()],
            )
            .await?;
        tx.commit().await?;
        if changed == 0 {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        Ok(())
    }
}
