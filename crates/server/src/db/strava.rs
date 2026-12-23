//! Strava links, webhook events and the activities read for devices.
//!
//! Tokens arrive and leave sealed ([`crate::strava::Sealed`]): this module
//! never sees them in the clear.

use myos_api::ErrorCode;
use myos_api::strava::{StravaActivity, StravaConnection};
use uuid::Uuid;

use super::{Db, DbError, Scope, act_as, act_in};

/// What a link holds, its tokens sealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLink {
    /// The account.
    pub user: Uuid,
    /// The Strava athlete.
    pub athlete_id: i64,
    /// Sealed access token.
    pub access: Vec<u8>,
    /// Sealed refresh token.
    pub refresh: Vec<u8>,
    /// When the access token expires (Unix seconds).
    pub expires_at_s: i64,
    /// Granted scopes.
    pub scope: String,
}

/// A webhook event to handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StravaEvent {
    /// Its row.
    pub id: i64,
    /// The athlete it is about.
    pub owner_id: i64,
    /// What happened.
    pub kind: EventKind,
    /// The activity (or athlete) id.
    pub object_id: i64,
    /// Tries so far.
    pub attempts: i16,
}

/// What an event says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// An activity was created.
    Created,
    /// An activity changed (title, type, privacy).
    Updated,
    /// An activity was deleted.
    Deleted,
    /// The athlete revoked the app.
    Deauthorized,
}

impl EventKind {
    const fn columns(self) -> (i16, i16) {
        match self {
            Self::Created => (1, 1),
            Self::Updated => (1, 2),
            Self::Deleted => (1, 3),
            Self::Deauthorized => (2, 4),
        }
    }

    const fn of(object_type: i16, aspect: i16) -> Option<Self> {
        match (object_type, aspect) {
            (1, 1) => Some(Self::Created),
            (1, 2) => Some(Self::Updated),
            (1, 3) => Some(Self::Deleted),
            (2, 4) => Some(Self::Deauthorized),
            _ => None,
        }
    }
}

fn link_of(row: &tokio_postgres::Row) -> StoredLink {
    StoredLink {
        user: row.get(0),
        athlete_id: row.get(1),
        access: row.get(2),
        refresh: row.get(3),
        expires_at_s: row.get(4),
        scope: row.get(5),
    }
}

const LINK_COLUMNS: &str = "user_id, athlete_id, access_token, refresh_token,
     (extract(epoch FROM expires_at))::bigint, scope";

impl Db {
    /// The link of `user` as its status shows it.
    pub async fn strava_status(&self, user: Uuid) -> Result<Option<StravaConnection>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_opt(
                "SELECT epoch_ms(l.connected_at), l.scope, l.backfilled_at IS NOT NULL,
                        epoch_ms(l.last_read_at),
                        (SELECT count(*) FROM strava_activity a
                          WHERE a.user_id = l.user_id AND NOT a.deleted)
                 FROM strava_link l WHERE l.user_id = $1",
                &[&user],
            )
            .await?;
        tx.commit().await?;
        Ok(row.map(|row| {
            let scope: String = row.get(1);
            StravaConnection {
                connected_at_ms: row.get(0),
                can_read: crate::strava::can_read(&scope),
                backfilled: row.get(2),
                last_read_at_ms: row.get(3),
                activities: u32::try_from(row.get::<_, i64>(4)).unwrap_or(u32::MAX),
            }
        }))
    }

    /// Link `link.user` to its athlete (replacing an earlier link of the
    /// account). An athlete already linked to another account is refused.
    pub async fn save_strava_link(&self, link: &StoredLink) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let other: Option<Uuid> = tx
            .query_opt(
                "SELECT user_id FROM strava_link WHERE athlete_id = $1 AND user_id <> $2",
                &[&link.athlete_id, &link.user],
            )
            .await?
            .map(|row| row.get(0));
        if other.is_some() {
            return Err(DbError::Refused(ErrorCode::IdentityInUse));
        }
        let previous: Option<i64> = tx
            .query_opt(
                "SELECT athlete_id FROM strava_link WHERE user_id = $1",
                &[&link.user],
            )
            .await?
            .map(|row| row.get(0));
        if previous.is_some_and(|athlete| athlete != link.athlete_id) {
            // Another athlete: what the first one sent is not this one's.
            tx.execute(
                "DELETE FROM strava_activity WHERE user_id = $1",
                &[&link.user],
            )
            .await?;
        }
        tx.execute(
            "INSERT INTO strava_link (user_id, athlete_id, access_token, refresh_token,
                                      expires_at, scope)
             VALUES ($1, $2, $3, $4, to_timestamp($5::bigint), $6)
             ON CONFLICT (user_id) DO UPDATE SET
               athlete_id = excluded.athlete_id, access_token = excluded.access_token,
               refresh_token = excluded.refresh_token, expires_at = excluded.expires_at,
               scope = excluded.scope,
               connected_at = CASE WHEN strava_link.athlete_id = excluded.athlete_id
                                   THEN strava_link.connected_at ELSE now() END,
               backfilled_at = CASE WHEN strava_link.athlete_id = excluded.athlete_id
                                    THEN strava_link.backfilled_at END",
            &[
                &link.user,
                &link.athlete_id,
                &link.access,
                &link.refresh,
                &link.expires_at_s,
                &link.scope,
            ],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The link of `user`, sealed.
    pub async fn strava_link(&self, user: Uuid) -> Result<Option<StoredLink>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let row = tx
            .query_opt(
                &format!("SELECT {LINK_COLUMNS} FROM strava_link WHERE user_id = $1"),
                &[&user],
            )
            .await?;
        tx.commit().await?;
        Ok(row.as_ref().map(link_of))
    }

    /// The link of `athlete`, sealed.
    pub async fn strava_link_of_athlete(
        &self,
        athlete: i64,
    ) -> Result<Option<StoredLink>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let row = tx
            .query_opt(
                &format!("SELECT {LINK_COLUMNS} FROM strava_link WHERE athlete_id = $1"),
                &[&athlete],
            )
            .await?;
        tx.commit().await?;
        Ok(row.as_ref().map(link_of))
    }

    /// Keep refreshed tokens of `user`.
    pub async fn update_strava_tokens(
        &self,
        user: Uuid,
        access: &[u8],
        refresh: &[u8],
        expires_at_s: i64,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute(
            "UPDATE strava_link SET access_token = $2, refresh_token = $3,
               expires_at = to_timestamp($4::bigint)
             WHERE user_id = $1",
            &[&user, &access, &refresh, &expires_at_s],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remove the link of `user` with every activity read for it; returns
    /// what was removed (its tokens are revoked at Strava by the caller).
    pub async fn delete_strava_link(&self, user: Uuid) -> Result<Option<StoredLink>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let row = tx
            .query_opt(
                &format!("DELETE FROM strava_link WHERE user_id = $1 RETURNING {LINK_COLUMNS}"),
                &[&user],
            )
            .await?;
        tx.execute("DELETE FROM strava_activity WHERE user_id = $1", &[&user])
            .await?;
        tx.commit().await?;
        Ok(row.as_ref().map(link_of))
    }

    /// Accounts whose link must end: their deletion is pending or done.
    pub async fn strava_links_to_end(&self) -> Result<Vec<Uuid>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let rows = tx
            .query(
                "SELECT l.user_id FROM strava_link l JOIN account a USING (user_id)
                 WHERE a.deletion_due_at IS NOT NULL OR a.deleted_at IS NOT NULL",
                &[],
            )
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(|row| row.get(0)).collect())
    }

    /// Keep a webhook event; the same event again is ignored. Returns
    /// whether it was new.
    pub async fn record_strava_event(
        &self,
        owner_id: i64,
        kind: EventKind,
        object_id: i64,
        event_time: i64,
    ) -> Result<bool, DbError> {
        let (object_type, aspect) = kind.columns();
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let inserted = tx
            .execute(
                "INSERT INTO strava_event (owner_id, object_type, object_id, aspect, event_time)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT DO NOTHING",
                &[&owner_id, &object_type, &object_id, &aspect, &event_time],
            )
            .await?;
        tx.commit().await?;
        Ok(inserted == 1)
    }

    /// Events due now, oldest first.
    pub async fn due_strava_events(&self, limit: i64) -> Result<Vec<StravaEvent>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let rows = tx
            .query(
                "SELECT id, owner_id, object_type, aspect, object_id, attempts
                 FROM strava_event WHERE next_try_at <= now()
                 ORDER BY id LIMIT $1",
                &[&limit],
            )
            .await?;
        tx.commit().await?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                Some(StravaEvent {
                    id: row.get(0),
                    owner_id: row.get(1),
                    kind: EventKind::of(row.get(2), row.get(3))?,
                    object_id: row.get(4),
                    attempts: row.get(5),
                })
            })
            .collect())
    }

    /// An event is handled.
    pub async fn finish_strava_event(&self, id: i64) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute("DELETE FROM strava_event WHERE id = $1", &[&id])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Try an event again in `after_s` seconds.
    pub async fn retry_strava_event(&self, id: i64, after_s: i64) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute(
            "UPDATE strava_event SET attempts = attempts + 1,
               next_try_at = now() + make_interval(secs => $2::bigint)
             WHERE id = $1",
            &[&id, &after_s],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Keep an activity read from Strava (newer reads replace it and move
    /// it to the end of the feed).
    pub async fn save_strava_activity(
        &self,
        user: Uuid,
        activity: &StravaActivity,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let average = activity.average_bpm.and_then(|bpm| i16::try_from(bpm).ok());
        let max = activity.max_bpm.and_then(|bpm| i16::try_from(bpm).ok());
        let elapsed = i32::try_from(activity.elapsed_s).unwrap_or(i32::MAX);
        tx.execute(
            "INSERT INTO strava_activity (user_id, activity_id, rev, sport, start_ms,
                 utc_offset_s, elapsed_s, distance_m, average_bpm, max_bpm, deleted)
             VALUES ($1, $2, nextval('strava_rev'), $3, $4, $5, $6, $7, $8, $9, false)
             ON CONFLICT (user_id, activity_id) DO UPDATE SET
               rev = excluded.rev, sport = excluded.sport, start_ms = excluded.start_ms,
               utc_offset_s = excluded.utc_offset_s, elapsed_s = excluded.elapsed_s,
               distance_m = excluded.distance_m, average_bpm = excluded.average_bpm,
               max_bpm = excluded.max_bpm, deleted = false, read_at = now()",
            &[
                &user,
                &activity.id,
                &activity.sport,
                &activity.start_ms,
                &activity.utc_offset_s,
                &elapsed,
                &activity.distance_m,
                &average,
                &max,
            ],
        )
        .await?;
        tx.execute(
            "UPDATE strava_link SET last_read_at = now() WHERE user_id = $1",
            &[&user],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// An activity was deleted on Strava: the feed says so (devices keep
    /// what they imported, as with the health stores).
    pub async fn delete_strava_activity(&self, user: Uuid, activity: i64) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute(
            "UPDATE strava_activity SET deleted = true, rev = nextval('strava_rev')
             WHERE user_id = $1 AND activity_id = $2 AND NOT deleted",
            &[&user, &activity],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The account's activities after `after`, oldest first.
    pub async fn strava_activities(
        &self,
        user: Uuid,
        after: i64,
        limit: u32,
    ) -> Result<Vec<StravaActivity>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let rows = tx
            .query(
                "SELECT activity_id, rev, sport, start_ms, utc_offset_s, elapsed_s, distance_m,
                        average_bpm, max_bpm, deleted
                 FROM strava_activity WHERE user_id = $1 AND rev > $2
                 ORDER BY rev LIMIT $3",
                &[&user, &after, &i64::from(limit)],
            )
            .await?;
        tx.commit().await?;
        Ok(rows
            .iter()
            .map(|row| StravaActivity {
                id: row.get(0),
                rev: row.get(1),
                sport: row.get(2),
                start_ms: row.get(3),
                utc_offset_s: row.get(4),
                elapsed_s: u32::try_from(row.get::<_, i32>(5)).unwrap_or(0),
                distance_m: row.get(6),
                average_bpm: row
                    .get::<_, Option<i16>>(7)
                    .and_then(|bpm| u16::try_from(bpm).ok()),
                max_bpm: row
                    .get::<_, Option<i16>>(8)
                    .and_then(|bpm| u16::try_from(bpm).ok()),
                deleted: row.get(9),
            })
            .collect())
    }

    /// Accounts whose first [`myos_api::strava::BACKFILL_DAYS`] are not
    /// read yet.
    pub async fn strava_backfills(&self) -> Result<Vec<Uuid>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let rows = tx
            .query(
                "SELECT user_id FROM strava_link WHERE backfilled_at IS NULL ORDER BY connected_at",
                &[],
            )
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(|row| row.get(0)).collect())
    }

    /// The first days of `user` were read.
    pub async fn finish_strava_backfill(&self, user: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute(
            "UPDATE strava_link SET backfilled_at = now() WHERE user_id = $1",
            &[&user],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
