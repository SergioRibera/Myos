//! Professional profiles and organizations.

use myos_api::ErrorCode;
use myos_api::orgs::{
    CreateInvite, Entitlements, InviteCreated, InviteInfo, Member, OrgMetrics, OrgRole,
    Organization, ProfessionalKind, ProfessionalProfile, Site, UpdateMember,
};
use tokio_postgres::Transaction;
use uuid::Uuid;

use super::{Db, DbError, act_as};
use crate::secret::Token;

/// Seats and client links a new organization gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrgDefaults {
    /// Members.
    pub seats: u32,
    /// Live client links.
    pub clients: u32,
}

impl Default for OrgDefaults {
    fn default() -> Self {
        Self {
            seats: 10,
            clients: 200,
        }
    }
}

fn count(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

async fn organization(
    tx: &Transaction<'_>,
    user: Uuid,
    org: Uuid,
) -> Result<Organization, DbError> {
    let row = tx
        .query_opt(
            "SELECT o.id, o.name, m.role, o.seat_limit, o.client_limit, u.seats, u.clients,
                    epoch_ms(o.created_at)
             FROM organization o
             JOIN org_member m ON m.org_id = o.id AND m.user_id = $1 AND m.removed_at IS NULL
             CROSS JOIN LATERAL org_usage(o.id) u
             WHERE o.id = $2",
            &[&user, &org],
        )
        .await?
        .ok_or(DbError::Refused(ErrorCode::NotFound))?;
    Ok(Organization {
        id: row.get(0),
        name: row.get(1),
        role: OrgRole::from_code(row.get(2)).ok_or(DbError::Corrupt)?,
        entitlements: Entitlements {
            seat_limit: count(row.get(3)),
            client_limit: count(row.get(4)),
            seats_used: count(row.get(5)),
            clients_used: count(row.get(6)),
        },
        created_at_ms: row.get(7),
    })
}

/// Rank of `user` in `org`; members only.
async fn role(tx: &Transaction<'_>, org: Uuid) -> Result<OrgRole, DbError> {
    let code: i16 = tx
        .query_one("SELECT org_caller_role($1)", &[&org])
        .await?
        .get(0);
    OrgRole::from_code(code).ok_or(DbError::Corrupt)
}

impl Db {
    /// The caller's professional profile.
    pub(crate) async fn professional(&self, user: Uuid) -> Result<ProfessionalProfile, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_opt(
                "SELECT display_name, kind FROM professional WHERE user_id = $1",
                &[&user],
            )
            .await?
            .ok_or(DbError::Refused(ErrorCode::NotFound))?;
        tx.commit().await?;
        Ok(ProfessionalProfile {
            display_name: row.get(0),
            kind: ProfessionalKind::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
        })
    }

    /// Create or edit the caller's professional profile.
    pub(crate) async fn set_professional(
        &self,
        user: Uuid,
        profile: &ProfessionalProfile,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute(
            "INSERT INTO professional (user_id, display_name, kind) VALUES ($1, $2, $3)
             ON CONFLICT (user_id) DO UPDATE SET display_name = excluded.display_name,
               kind = excluded.kind",
            &[&user, &profile.display_name, &profile.kind.code()],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Create an organization owned by the caller.
    pub(crate) async fn create_org(
        &self,
        user: Uuid,
        name: &str,
        defaults: OrgDefaults,
    ) -> Result<Organization, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let id: Uuid = tx
            .query_one(
                "SELECT org_create($1, $2, $3)",
                &[
                    &name,
                    &i32::try_from(defaults.seats).unwrap_or(i32::MAX),
                    &i32::try_from(defaults.clients).unwrap_or(i32::MAX),
                ],
            )
            .await?
            .get(0);
        let org = organization(&tx, user, id).await?;
        tx.commit().await?;
        Ok(org)
    }

    /// Organizations the caller belongs to.
    pub(crate) async fn orgs(&self, user: Uuid) -> Result<Vec<Organization>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let ids: Vec<Uuid> = tx
            .query(
                "SELECT org_id FROM org_member WHERE user_id = $1 AND removed_at IS NULL
                 ORDER BY joined_at",
                &[&user],
            )
            .await?
            .iter()
            .map(|row| row.get(0))
            .collect();
        let mut orgs = Vec::with_capacity(ids.len());
        for id in ids {
            orgs.push(organization(&tx, user, id).await?);
        }
        tx.commit().await?;
        Ok(orgs)
    }

    /// One organization of the caller.
    pub(crate) async fn org(&self, user: Uuid, org: Uuid) -> Result<Organization, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let found = organization(&tx, user, org).await?;
        tx.commit().await?;
        Ok(found)
    }

    /// Owners and admins rename it.
    pub(crate) async fn rename_org(
        &self,
        user: Uuid,
        org: Uuid,
        name: &str,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        if role(&tx, org).await? == OrgRole::Trainer {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        tx.execute(
            "UPDATE organization SET name = $2 WHERE id = $1",
            &[&org, &name],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Owners and admins add a site.
    pub(crate) async fn create_site(
        &self,
        user: Uuid,
        org: Uuid,
        name: &str,
    ) -> Result<Site, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        if role(&tx, org).await? == OrgRole::Trainer {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        let id = Uuid::now_v7();
        tx.execute(
            "INSERT INTO org_site (id, org_id, name) VALUES ($1, $2, $3)",
            &[&id, &org, &name],
        )
        .await?;
        tx.commit().await?;
        Ok(Site {
            id,
            name: name.to_owned(),
        })
    }

    /// Sites of an organization of the caller.
    pub(crate) async fn sites(&self, user: Uuid, org: Uuid) -> Result<Vec<Site>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        role(&tx, org).await?;
        let sites = tx
            .query(
                "SELECT id, name FROM org_site WHERE org_id = $1 AND deleted_at IS NULL
                 ORDER BY created_at",
                &[&org],
            )
            .await?
            .iter()
            .map(|row| Site {
                id: row.get(0),
                name: row.get(1),
            })
            .collect();
        tx.commit().await?;
        Ok(sites)
    }

    /// Owners and admins close a site (members there keep working, without
    /// a site).
    pub(crate) async fn delete_site(
        &self,
        user: Uuid,
        org: Uuid,
        site: Uuid,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute("SELECT org_site_delete($1, $2)", &[&org, &site])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Members of an organization of the caller.
    pub(crate) async fn members(&self, user: Uuid, org: Uuid) -> Result<Vec<Member>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        role(&tx, org).await?;
        let members = tx
            .query(
                "SELECT m.user_id, p.display_name, m.role, m.site_id, epoch_ms(m.joined_at)
                 FROM org_member m LEFT JOIN professional p ON p.user_id = m.user_id
                 WHERE m.org_id = $1 AND m.removed_at IS NULL ORDER BY m.role, m.joined_at",
                &[&org],
            )
            .await?
            .iter()
            .map(|row| {
                Ok(Member {
                    user_id: row.get(0),
                    display_name: row.get(1),
                    role: OrgRole::from_code(row.get(2)).ok_or(DbError::Corrupt)?,
                    site_id: row.get(3),
                    joined_at_ms: row.get(4),
                })
            })
            .collect::<Result<_, DbError>>()?;
        tx.commit().await?;
        Ok(members)
    }

    /// Change a member's role or site (rules in `org_member_update`).
    pub(crate) async fn update_member(
        &self,
        user: Uuid,
        org: Uuid,
        member: Uuid,
        update: UpdateMember,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute(
            "SELECT org_member_update($1, $2, $3, $4)",
            &[&org, &member, &update.role.code(), &update.site_id],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remove a member, or leave (rules in `org_member_remove`).
    pub(crate) async fn remove_member(
        &self,
        user: Uuid,
        org: Uuid,
        member: Uuid,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute("SELECT org_member_remove($1, $2)", &[&org, &member])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Owners and admins invite members (admins only trainers).
    pub(crate) async fn create_org_invite(
        &self,
        user: Uuid,
        org: Uuid,
        request: CreateInvite,
    ) -> Result<InviteCreated, DbError> {
        let token = Token::generate()?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let caller = role(&tx, org).await?;
        let allowed = match request.role {
            OrgRole::Admin => caller == OrgRole::Owner,
            OrgRole::Trainer => caller != OrgRole::Trainer,
            OrgRole::Owner => false,
        };
        if !allowed {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        let id = Uuid::now_v7();
        let row = tx
            .query_one(
                "INSERT INTO org_invite (id, org_id, role, token_hash, created_by, expires_at, max_uses)
                 VALUES ($1, $2, $3, $4, $5, now() + make_interval(hours => $6), $7)
                 RETURNING epoch_ms(expires_at)",
                &[
                    &id,
                    &org,
                    &request.role.code(),
                    &token.hash.as_slice(),
                    &user,
                    &i32::try_from(request.expires_in_hours).unwrap_or(i32::MAX),
                    &i32::try_from(request.max_uses).unwrap_or(i32::MAX),
                ],
            )
            .await?;
        tx.commit().await?;
        Ok(InviteCreated {
            id,
            token: myos_api::Secret(token.text),
            expires_at_ms: row.get(0),
        })
    }

    /// Invitations of an organization (owners and admins).
    pub(crate) async fn org_invites(
        &self,
        user: Uuid,
        org: Uuid,
    ) -> Result<Vec<InviteInfo>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        if role(&tx, org).await? == OrgRole::Trainer {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        let invites = tx
            .query(
                "SELECT id, role, max_uses, uses, epoch_ms(expires_at), revoked_at IS NOT NULL
                 FROM org_invite WHERE org_id = $1 ORDER BY created_at DESC",
                &[&org],
            )
            .await?
            .iter()
            .map(|row| {
                Ok(InviteInfo {
                    id: row.get(0),
                    role: OrgRole::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
                    max_uses: count(row.get(2)),
                    uses: count(row.get(3)),
                    expires_at_ms: row.get(4),
                    revoked: row.get(5),
                })
            })
            .collect::<Result<_, DbError>>()?;
        tx.commit().await?;
        Ok(invites)
    }

    /// Revoke an invitation (owners and admins).
    pub(crate) async fn revoke_org_invite(
        &self,
        user: Uuid,
        org: Uuid,
        invite: Uuid,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let changed = tx
            .execute(
                "UPDATE org_invite SET revoked_at = now()
                 WHERE id = $1 AND org_id = $2 AND revoked_at IS NULL",
                &[&invite, &org],
            )
            .await?;
        tx.commit().await?;
        if changed == 0 {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        Ok(())
    }

    /// The caller joins through an invitation.
    pub(crate) async fn accept_org_invite(
        &self,
        user: Uuid,
        hash: &[u8; 32],
    ) -> Result<Organization, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let org: Uuid = tx
            .query_one("SELECT org_invite_accept($1)", &[&hash.as_slice()])
            .await?
            .get(0);
        let found = organization(&tx, user, org).await?;
        tx.commit().await?;
        Ok(found)
    }

    /// Aggregates for owners and admins.
    pub(crate) async fn org_metrics(&self, user: Uuid, org: Uuid) -> Result<OrgMetrics, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_one(
                "SELECT members, clients, active_7d, active_30d, mean_adherence_bp, retention_bp
                 FROM org_metrics($1)",
                &[&org],
            )
            .await?;
        tx.commit().await?;
        let optional = |value: Option<i32>| value.and_then(|value| u32::try_from(value).ok());
        Ok(OrgMetrics {
            members: count(row.get(0)),
            clients: count(row.get(1)),
            active_7d: count(row.get(2)),
            active_30d: count(row.get(3)),
            mean_adherence_bp: optional(row.get(4)),
            retention_bp: optional(row.get(5)),
        })
    }
}
