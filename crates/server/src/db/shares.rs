//! Routine share links, resolved from the owner's synced rows.

use myos_api::ErrorCode;
use myos_api::shares::{ShareLimit, ShareUses};
use myos_sync_wire::protocol::op;
use myos_sync_wire::share::{self, ShareMode, entity, routine_tag, share_tag, version_tag};
use myos_sync_wire::tlv::Tlv;
use tokio_postgres::Transaction;
use uuid::Uuid;

use super::{Db, DbError, PAYLOAD_LIMIT, Scope, act_as, act_in, now_ms};

/// A share that is live, with its current content.
#[derive(Clone)]
pub struct ResolvedShare {
    /// Who shared it.
    pub owner: Uuid,
    /// The share row.
    pub share_id: Uuid,
    /// Copy or follow.
    pub mode: ShareMode,
    /// Whether loads travel.
    pub include_loads: bool,
    /// Routine name.
    pub name: String,
    /// Current version.
    pub version_id: Uuid,
    /// Content, loads already stripped unless included.
    pub content: Vec<u8>,
}

impl std::fmt::Debug for ResolvedShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedShare")
            .field("share_id", &self.share_id)
            .finish_non_exhaustive()
    }
}

struct Fetched {
    entity: i16,
    row_id: Uuid,
    op: i16,
    payload: Tlv,
}

fn live(row: &Fetched) -> bool {
    u16::try_from(row.op).is_ok_and(|code| code != op::DELETE)
        && !row.payload.contains(myos_sync_wire::merge::TAG_DELETED_AT)
}

/// Resolve `hash` inside `tx`; `None` when the share does not exist, was
/// deleted, revoked or expired, or its routine has no readable content.
async fn resolve(tx: &Transaction<'_>, hash: &[u8; 32]) -> Result<Option<ResolvedShare>, DbError> {
    let rows = tx
        .query(
            "SELECT owner_id, entity, row_id, op, payload FROM share_resolve($1)",
            &[&hash.as_slice()],
        )
        .await?;
    let Some(owner) = rows.first().map(|row| row.get::<_, Uuid>(0)) else {
        return Ok(None);
    };
    let fetched: Vec<Fetched> = rows
        .iter()
        .filter_map(|row| {
            let bytes: Vec<u8> = row.get(4);
            Some(Fetched {
                entity: row.get(1),
                row_id: row.get(2),
                op: row.get(3),
                payload: Tlv::decode(&bytes, PAYLOAD_LIMIT).ok()?,
            })
        })
        .collect();
    let code = |value: u16| i16::try_from(value).unwrap_or(i16::MAX);
    let Some(share_row) = fetched
        .iter()
        .find(|row| row.entity == code(entity::ROUTINE_SHARE) && live(row))
    else {
        return Ok(None);
    };
    let read_int = |tag| share_row.payload.int(tag).ok().flatten();
    let now = now_ms();
    let revoked = read_int(share_tag::REVOKED_AT).is_some();
    let expired = read_int(share_tag::EXPIRES_AT).is_some_and(|at| at <= now);
    let mode = read_int(share_tag::MODE)
        .and_then(|value| u16::try_from(value).ok())
        .and_then(ShareMode::from_code);
    let (Some(mode), false, false) = (mode, revoked, expired) else {
        return Ok(None);
    };
    let include_loads = read_int(share_tag::INCLUDE_LOADS).is_some_and(|value| value != 0);
    let Some(routine) = fetched
        .iter()
        .find(|row| row.entity == code(entity::ROUTINE) && live(row))
    else {
        return Ok(None);
    };
    let name = routine
        .payload
        .text(routine_tag::NAME)
        .ok()
        .flatten()
        .unwrap_or_default()
        .to_owned();
    let Some(version_id) = routine
        .payload
        .bytes(routine_tag::CURRENT_VERSION)
        .and_then(|bytes| Uuid::from_slice(bytes).ok())
    else {
        return Ok(None);
    };
    let Some(content) = fetched
        .iter()
        .find(|row| {
            row.entity == code(entity::ROUTINE_VERSION) && row.row_id == version_id && live(row)
        })
        .and_then(|row| row.payload.bytes(version_tag::CONTENT))
    else {
        return Ok(None);
    };
    let content = if include_loads {
        // Still parsed, so a malformed content is never handed out.
        share::content_size(content).map_err(|_| DbError::Corrupt)?;
        content.to_vec()
    } else {
        share::strip_loads(content).map_err(|_| DbError::Corrupt)?
    };
    Ok(Some(ResolvedShare {
        owner,
        share_id: share_row.row_id,
        mode,
        include_loads,
        name,
        version_id,
        content,
    }))
}

impl Db {
    /// A live share by the hash of its token, for an anonymous preview.
    pub(crate) async fn preview_share(&self, hash: &[u8; 32]) -> Result<ResolvedShare, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Public).await?;
        let found = resolve(&tx, hash).await?;
        tx.commit().await?;
        found.ok_or(DbError::Refused(ErrorCode::ShareUnavailable))
    }

    /// `user` redeems a share: one use per account, within its limit.
    pub(crate) async fn redeem_share(
        &self,
        user: Uuid,
        hash: &[u8; 32],
    ) -> Result<ResolvedShare, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let found = resolve(&tx, hash)
            .await?
            .ok_or(DbError::Refused(ErrorCode::ShareUnavailable))?;
        let allowed: bool = tx
            .query_one(
                "SELECT share_redeem($1, $2)",
                &[&found.share_id, &found.owner],
            )
            .await?
            .get(0);
        if !allowed {
            return Err(DbError::Refused(ErrorCode::ShareExhausted));
        }
        tx.commit().await?;
        Ok(found)
    }

    /// The owner sets how many accounts may redeem a share.
    pub(crate) async fn set_share_limit(
        &self,
        user: Uuid,
        share_id: Uuid,
        limit: ShareLimit,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let owned = tx
            .query_opt(
                "SELECT 1 FROM share_index WHERE user_id = $1 AND share_id = $2",
                &[&user, &share_id],
            )
            .await?
            .is_some();
        if !owned {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        let max = limit
            .max_uses
            .map(|uses| i32::try_from(uses).unwrap_or(i32::MAX));
        tx.execute(
            "INSERT INTO share_use (share_id, owner_id, max_uses) VALUES ($1, $2, $3)
             ON CONFLICT (share_id) DO UPDATE SET max_uses = excluded.max_uses",
            &[&share_id, &user, &max],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Redemptions and limit of the caller's share.
    pub(crate) async fn share_uses(
        &self,
        user: Uuid,
        share_id: Uuid,
    ) -> Result<ShareUses, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let owned = tx
            .query_opt(
                "SELECT 1 FROM share_index WHERE user_id = $1 AND share_id = $2",
                &[&user, &share_id],
            )
            .await?
            .is_some();
        if !owned {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        let redeemed: i32 = tx
            .query_one("SELECT share_uses($1)", &[&share_id])
            .await?
            .get(0);
        let max: Option<i32> = tx
            .query_opt(
                "SELECT max_uses FROM share_use WHERE share_id = $1 AND owner_id = $2",
                &[&share_id, &user],
            )
            .await?
            .and_then(|row| row.get(0));
        tx.commit().await?;
        Ok(ShareUses {
            uses: u32::try_from(redeemed).unwrap_or(0),
            max_uses: max.and_then(|max| u32::try_from(max).ok()),
        })
    }
}
