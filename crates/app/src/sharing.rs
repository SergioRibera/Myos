//! Routine share links: create one (link and QR code), revoke it, limit
//! and count its uses, preview and redeem a link someone sent, and keep
//! "follow" copies up to date.
//!
//! A link carries a 16-byte token as unpadded base64url; the device stores
//! only its hash, so the link is shown once, when created. A followed
//! routine keeps its token in the credential store to fetch new versions.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use myos_api::Secret;
use myos_api::shares::{ShareLimit, ShareMode as WireMode, SharePreview, ShareUses};
use myos_core::id::Id;
use myos_core::routine::{FollowMode, RoutineId, RoutineShare, RoutineShareId, ShareMode};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::platform::{KeyValue, SecretStore};
use crate::state::{Empty, Remote, Screen};

/// Device setting listing the followed routines (their tokens are secrets).
pub(crate) const FOLLOWED_KEY: &str = "followed-routines";
/// Credential-store prefix of a followed routine's token.
const FOLLOW_SECRET: &str = "follow:";
/// Length of a share token.
const TOKEN_BYTES: usize = 16;

/// A new share link, shown once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareLink {
    /// The share, for revoking and counting uses.
    pub share: RoutineShareId,
    /// The link to send.
    pub url: String,
    /// What the QR code encodes (the same link).
    pub qr_payload: String,
    /// When it stops working.
    pub expires_at: Option<Timestamp>,
}

/// A routine received through a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The new routine.
    pub routine: RoutineId,
    /// Whether it follows the sender's versions.
    pub follows: bool,
}

/// Share use cases.
#[derive(Debug)]
pub struct Sharing<B> {
    core: Arc<Core<B>>,
}

/// The token of a link (`<base>/<token>`, or the bare token); `None` when
/// it is not a share link.
#[must_use]
pub fn parse_link(text: &str) -> Option<Secret> {
    let token = text.trim().rsplit('/').next()?;
    let token = token.split(['?', '#']).next()?;
    let bytes = URL_SAFE_NO_PAD.decode(token).ok()?;
    (bytes.len() == TOKEN_BYTES).then(|| Secret(token.to_owned()))
}

/// Forget every followed routine's token (sign-out with erase).
pub(crate) fn forget_follow_tokens(secrets: &dyn SecretStore, settings: &dyn KeyValue) {
    let list = settings
        .get(FOLLOWED_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    for routine in list.split(',').filter(|id| !id.is_empty()) {
        if let Err(error) = secrets.remove(&format!("{FOLLOW_SECRET}{routine}")) {
            log::warn!("cannot forget a follow token: {error}");
        }
    }
    if let Err(error) = settings.remove(FOLLOWED_KEY) {
        log::warn!("cannot forget followed routines: {error}");
    }
}

impl<B: Backend> Sharing<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Share a routine. `base` is the link prefix the app answers
    /// (`https://…/r`); the token follows it.
    pub fn create(
        &self,
        routine: RoutineId,
        mode: ShareMode,
        include_loads: bool,
        expires_at: Option<Timestamp>,
        base: &str,
    ) -> Result<ShareLink, AppError> {
        if expires_at.is_some_and(|at| at <= self.core.clock().now()) {
            return Err(AppError::Invalid {
                field: "expires_at",
            });
        }
        let (share, token) = self.core.db.write("share routine", |store| {
            store.share_routine(routine, mode, include_loads, expires_at)
        })?;
        let url = format!(
            "{}/{}",
            base.trim_end_matches('/'),
            URL_SAFE_NO_PAD.encode(token.as_bytes())
        );
        Ok(ShareLink {
            share,
            qr_payload: url.clone(),
            url,
            expires_at,
        })
    }

    /// Shares of a routine.
    #[must_use]
    pub fn shares(&self, routine: RoutineId) -> Screen<Vec<(RoutineShareId, RoutineShare)>> {
        let result = self
            .core
            .db
            .read("read shares", |store| store.routine_shares(routine));
        Screen::from_result_or_empty(result, |rows: &Vec<_>| {
            rows.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Revoke a share (the link stops working once synced).
    pub fn revoke(&self, share: RoutineShareId) -> Result<(), AppError> {
        self.core
            .db
            .write("revoke share", |store| store.revoke_share(share))
    }

    /// Limit how many accounts may redeem a share (`None`: no limit).
    pub fn set_limit(&self, share: RoutineShareId, max_uses: Option<u32>) -> Result<(), AppError> {
        self.core.session.call("limit share", |api| {
            api.set_share_limit(share.uuid(), &ShareLimit { max_uses })
        })
    }

    /// Fetch a share's uses into `slot`.
    pub fn load_uses(&self, share: RoutineShareId, slot: &Observable<Remote<ShareUses>>) {
        self.core.fetch(slot, move |core| {
            core.session
                .call("share uses", |api| api.share_uses(share.uuid()))
        });
    }

    /// What a link holds (no account needed).
    pub fn preview(&self, link: &str) -> Result<SharePreview, AppError> {
        let token = parse_link(link).ok_or(AppError::Invalid {
            field: "share_link",
        })?;
        self.core
            .session
            .call_public("preview share", |api| api.preview_share(&token))
    }

    /// Redeem a link into a new routine; a "follow" share keeps its token to
    /// receive new versions.
    pub fn redeem(&self, link: &str) -> Result<Received, AppError> {
        let token = parse_link(link).ok_or(AppError::Invalid {
            field: "share_link",
        })?;
        let share = self
            .core
            .session
            .call("redeem share", |api| api.redeem_share(&token))?;
        let content = myos_store::transfer::routine_from_bytes(&share.content.0).map_err(|_| {
            AppError::Unreadable {
                what: "shared routine",
            }
        })?;
        let follows = share.mode == WireMode::Follow;
        let mode = if follows {
            FollowMode::Follow
        } else {
            FollowMode::Copy
        };
        let routine = self.core.db.write("receive routine", |store| {
            store.receive_routine(
                &share.routine_name,
                mode,
                Id::from(share.version_id),
                &content,
            )
        })?;
        if follows {
            self.remember(routine, &token)?;
        }
        Ok(Received { routine, follows })
    }

    fn remember(&self, routine: RoutineId, token: &Secret) -> Result<(), AppError> {
        let id = routine.uuid().to_string();
        self.core
            .platform
            .secrets
            .set(&format!("{FOLLOW_SECRET}{id}"), token.expose())?;
        let settings = &self.core.platform.settings;
        let mut list = settings.get(FOLLOWED_KEY)?.unwrap_or_default();
        if !list.split(',').any(|known| known == id) {
            if !list.is_empty() {
                list.push(',');
            }
            list.push_str(&id);
            settings.set(FOLLOWED_KEY, &list)?;
        }
        Ok(())
    }

    /// Take new versions of followed routines; returns how many changed.
    /// A share that stopped working (revoked, expired) is let go: the
    /// routine stays as the user's copy.
    pub fn update_followed(&self) -> Result<u32, AppError> {
        let settings = &self.core.platform.settings;
        let list = settings.get(FOLLOWED_KEY)?.unwrap_or_default();
        let mut kept = Vec::new();
        let mut updated = 0_u32;
        for id in list.split(',').filter(|id| !id.is_empty()) {
            let Ok(uuid) = id.parse::<uuid::Uuid>() else {
                continue;
            };
            let routine: RoutineId = Id::from(uuid);
            let secret_key = format!("{FOLLOW_SECRET}{id}");
            let Some(token) = self.core.platform.secrets.get(&secret_key)? else {
                continue;
            };
            let token = Secret(token.as_str().to_owned());
            let current = match self
                .core
                .db
                .read("read routine", |store| store.routine(routine))
            {
                Ok(current) => current,
                Err(AppError::Store {
                    source: myos_store::Error::NotFound(_),
                    ..
                }) => {
                    self.core.platform.secrets.remove(&secret_key)?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let share = match self
                .core
                .session
                .call("follow share", |api| api.redeem_share(&token))
            {
                Ok(share) => share,
                Err(error) if error.user_error().id == crate::ErrorId::ShareUnavailable => {
                    self.core.platform.secrets.remove(&secret_key)?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            kept.push(id.to_owned());
            let version = Id::from(share.version_id);
            if current.followed_version == Some(version) {
                continue;
            }
            let content =
                myos_store::transfer::routine_from_bytes(&share.content.0).map_err(|_| {
                    AppError::Unreadable {
                        what: "shared routine",
                    }
                })?;
            self.core.db.write("follow routine", |store| {
                store.follow_routine_version(routine, version, &content)
            })?;
            updated += 1;
        }
        settings.set(FOLLOWED_KEY, &kept.join(","))?;
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_parse_from_urls_and_bare_tokens() {
        let token = URL_SAFE_NO_PAD.encode([7_u8; 16]);
        let url = format!("https://myos.example/r/{token}?utm=x");
        assert_eq!(parse_link(&url).map(|secret| secret.0), Some(token.clone()));
        assert_eq!(parse_link(&token).map(|secret| secret.0), Some(token));
        assert!(parse_link("https://myos.example/r/short").is_none());
        assert!(parse_link("").is_none());
    }
}
