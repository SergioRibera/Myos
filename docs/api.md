# Myos server API

Every route of `crates/server`. Request and response types are in
`crates/api` (`myos_api`); the client is `myos_sync_http::api::ApiClient`
(and `HttpTransport` for sync). Server settings: [`server.md`](server.md).

## Conventions

- **Transport.** HTTPS only (plain HTTP only to a loopback address, for
  development). No browser client calls the API, so there is no CORS.
- **Bodies.** JSON ([`myos_api`]) except sync and professional row pages,
  which are TLV messages (`myos_sync_wire::message`,
  `application/octet-stream`). JSON bodies are at most 512 KiB, sync bodies
  8 MiB; a body must arrive within 10 s, a request finishes within 30 s.
- **Units.** Instants are Unix milliseconds (`*_ms`), local days are days
  since 1970-01-01 (`*_day`), binary values are standard base64, secrets
  (tokens, codes, nonces) are strings.
- **Authentication.** `Authorization: Bearer <access token>`. The token is
  checked before the body is read. An access token lives 15 minutes; the
  refresh token 60 days and rotates on every use.
- **Errors.** `{"error": "<code>"}` with the status below.

  | Code | Status | Meaning |
  |---|---|---|
  | `unauthorized` | 401 | no valid access token: refresh or sign in |
  | `invalid_token` | 401 | ID token, refresh token or invitation not valid |
  | `invalid_code` | 401 | mailed code wrong, expired or used up |
  | `invalid_nonce` | 401 | sign-in nonce unknown, expired or used |
  | `account_deleted` | 410 | the account was deleted: wipe local data |
  | `forbidden` | 403 | the caller may not do this |
  | `no_grant` | 403 | no live consent covers the data |
  | `not_found` | 404 | nothing with that id the caller may see |
  | `share_unavailable` | 404 | share link unknown, expired or revoked |
  | `conflict` | 409 | conflicts with the current state |
  | `identity_in_use` | 409 | the identity belongs to another account |
  | `last_identity` | 409 | the last identity cannot be removed |
  | `seat_limit` / `client_limit` | 409 | the organization is full |
  | `link_inactive` | 409 | the client link ended |
  | `share_exhausted` | 409 | the share reached its use limit |
  | `invalid_request` | 400 | a field is missing, malformed or out of range |
  | `too_large` | 413 | body too large |
  | `deletion_pending` | 423 | the account is scheduled for deletion: writes are frozen |
  | `rate_limited` | 429 | too many requests |
  | `provider_not_configured` | 501 | the server has no client id for that provider |
  | `provider_unavailable` | 503 | the provider (or the mail server) did not answer |
  | `internal` | 500 | server failure |

- **Limits.** Per client address: 240 requests in a burst, 600 a minute;
  sign-in, refresh and share previews: 20 in a burst, 10 a minute. Per
  account: 300 in a burst, 600 a minute, at most 4 requests in flight. 64
  requests run at once in total. Each response carries `x-request-id`.
- **Frozen accounts.** While a deletion is pending only reads, cancelling
  the deletion and signing out are accepted; other writes get `423`.

## Health

| Route | Auth | Answer |
|---|---|---|
| `GET /health` | none | `200 ok` while the process runs |
| `GET /ready` | none | `200` when the database answers, else `503` |
| `GET /.well-known/apple-app-site-association` | none | universal links of the app (`MYOS_APPLE_TEAM_ID`), else `404` |
| `GET /.well-known/assetlinks.json` | none | Android App Links of the app (`MYOS_ANDROID_CERT_SHA256`), else `404` |

## Sign-in (`/v1/auth`)

The app obtains an OpenID Connect ID token on the device and the server
verifies it (RS256 against the provider's JWKS; `iss`, `aud` = configured
client ids, `exp`, `iat`, `sub`, and a nonce the server issued, single use).

- **Google** (`istmo-google-sign-in`): put the nonce from `/v1/auth/nonce`
  in `SignInConfig::nonce`; send `SignInAccount::id_token`.
- **Sign in with Apple on Apple platforms:** give Apple the SHA-256 (hex)
  of the nonce (`myos_sync_http::api::apple_nonce`); send the identity
  token with the nonce as issued.
- **Browser flows** (`istmo-web-auth`: Apple on Android and desktop, Google
  on desktop): put the server nonce in the authorization URL with the
  flow's PKCE challenge; send the callback's code, the flow's verifier and
  redirect URI to `/v1/auth/oidc/code`; the server exchanges them.
- **Mail:** a 6-digit code, valid 10 minutes, 5 tries, 5 codes an hour per
  address. The server stores neither the address nor the code, only keyed
  hashes.

| Route | Auth | Body | Answer |
|---|---|---|---|
| `POST /v1/auth/nonce` | none | — | `NonceResponse` |
| `POST /v1/auth/oidc` | none | `IdTokenSignIn` | `SignedIn` |
| `POST /v1/auth/oidc/code` | none | `CodeSignIn` | `SignedIn` |
| `POST /v1/auth/email/start` | none | `EmailStart` | `202` (also for unknown addresses) |
| `POST /v1/auth/email/verify` | none | `EmailVerify` | `SignedIn` |
| `POST /v1/auth/refresh` | none | `RefreshRequest` | `TokenPair` |
| `POST /v1/auth/sign-out` | bearer | — | `204`, this session ends |
| `POST /v1/auth/sign-out-all` | bearer | — | `204`, every session ends |
| `GET /v1/auth/sessions` | bearer | — | `[SessionInfo]` |
| `DELETE /v1/auth/sessions/{id}` | bearer | — | `204` |
| `GET /v1/auth/identities` | bearer | — | `[IdentityInfo]` |
| `POST /v1/auth/identities/oidc` | bearer | `LinkIdToken` | `[IdentityInfo]` |
| `POST /v1/auth/identities/email` | bearer | `LinkEmail` (after `email/start`) | `[IdentityInfo]` |
| `DELETE /v1/auth/identities/{id}` | bearer | — | `204` (never the last one) |

`SignedIn` = `TokenPair` + `AccountInfo` + `created`. A sign-in with an
identity nobody has creates the account. A refresh token used a second
time (a stolen copy) ends its whole session; the legitimate device then
signs in again. Refreshing a token of a deleted account answers `410`.

## Account (`/v1/account`)

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/account` | bearer | — | `AccountInfo`: user id, 32-byte account key (natural-id rewrite, `Store::attach_account`), `id_epoch`, pending deletion |
| `GET /v1/account/export` | bearer | — | `AccountExport`: identities, sessions, profile, memberships, links and grants, consent history, read audit, deliveries, synced row count |
| `POST /v1/account/deletion` | bearer | — | `DeletionScheduled`: due in 30 days; every link and grant ends now, writes freeze |
| `DELETE /v1/account/deletion` | bearer | — | `204`; ended links stay ended |
| `PUT /v1/summary` | bearer | `PublishSummary` | `204`: the device's last session day, week adherence and alerts, for professionals |

After the grace period a job purges the account: synced rows category by
category, receipts, summary, deliveries, shares, invitations, profile and
identities. Every request with a token of the account then answers `410`.
Consent grants, their history and the read audit stay as the record of
consent (ids and times).

## Sync (`/v1`)

| Route | Auth | Body | Answer |
|---|---|---|---|
| `POST /v1/push` | bearer | `PushBatch` (TLV) | `PushResponse` (TLV) |
| `GET /v1/pull?stream=1&after=<rev>&limit=<n>` | bearer | — | `PullPage` (TLV) |
| `POST /v1/erase?category=<code>` | bearer | — | `204`: every row of the category becomes a tombstone without data |

`PullPage.horizon`: tombstones older than the retention are purged and the
horizon is the newest purged revision. A device whose cursor is above 0 and
below it gets an empty page with the horizon and starts over from 0,
erasing synced rows that do not come back (`myos_store` does this).

## Client side of links and consent

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/links` | bearer | — | `[LinkInfo]` live links with their grants |
| `POST /v1/links/preview` | bearer | `TokenRequest` | `LinkPreview`: who invites, what they ask for |
| `POST /v1/links/accept` | bearer | `AcceptLink` | `LinkInfo`: link and grants, all or nothing |
| `DELETE /v1/links/{id}` | bearer (client or professional) | — | `204`: the link and its grants end |
| `POST /v1/links/{id}/grants` | bearer (client) | `AddGrant` | `GrantInfo` |
| `PATCH /v1/grants/{id}` | bearer (client) | `SetCycleLevel` | `204` |
| `DELETE /v1/grants/{id}` | bearer (client or professional) | — | `204` |
| `GET /v1/audit` | bearer | — | `[AuditEntry]`: reads of the caller's data and reads the caller made |
| `GET /v1/deliveries` | bearer | — | `[DeliveryInfo]` sent and received |
| `POST /v1/deliveries/{id}/accept` | bearer (client) | — | `204` |
| `POST /v1/deliveries/{id}/dismiss` | bearer (client) | — | `204` |
| `POST /v1/deliveries/{id}/withdraw` | bearer (professional) | — | `204` |

Grants: one per category (training, body, diet, wellbeing, cycle); cycle
needs a level (`limited`: the day's status only; `full`: every cycle
table) and is never part of a "share everything" choice; settings and a
professional's notes are never granted. `data_from_day` hides rows dated
before it (rows of entities without a day, like the profile or routines,
are the present and stay visible); `expires_at_ms` ends the grant.

## Professional (`/v1/pro`)

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/pro/profile` | bearer | — | `ProfessionalProfile` |
| `PUT /v1/pro/profile` | bearer | `ProfessionalProfile` | `ProfessionalProfile` |
| `POST /v1/pro/client-invites` | professional | `CreateClientInvite` | `InviteCreated` (single use) |
| `DELETE /v1/pro/client-invites/{id}` | professional | — | `204` |
| `GET /v1/pro/clients` | professional | — | `[ClientEntry]`: live links and summaries (audited) |
| `GET /v1/pro/clients/{client}/rows?after=<rev>&limit=<n>` | professional | — | `PullPage` (TLV) of the client's rows the live grants cover; page until empty (audited) |
| `GET /v1/pro/clients/{client}/summary` | professional | — | `ClientSummary` (audited) |
| `POST /v1/pro/clients/{client}/deliveries` | professional | `CreateDelivery` | `DeliveryInfo` |
| `GET /v1/pro/alerts` | professional | — | `[ClientSummary]` with alerts (audited) |

Reads go through `SECURITY DEFINER` functions that check a live grant on a
live link, skip tombstones and rows outside `data_from`, and log one
`access_audit` row per call (actor, client, categories, rows). Summaries
show the session day and adherence with a training grant and each alert
only with its category's grant. A delivery needs a live grant of its
category (routine, periodization, comment: training; nutrition plan: diet).

## Organizations (`/v1/orgs`)

| Route | Auth | Body | Answer |
|---|---|---|---|
| `POST /v1/orgs` | professional | `CreateOrganization` | `Organization` (caller is owner) |
| `GET /v1/orgs` | bearer | — | `[Organization]` |
| `GET /v1/orgs/{org}` | member | — | `Organization` with `Entitlements` |
| `PATCH /v1/orgs/{org}` | owner, admin | `CreateOrganization` | `Organization` |
| `GET /v1/orgs/{org}/sites` | member | — | `[Site]` |
| `POST /v1/orgs/{org}/sites` | owner, admin | `CreateSite` | `Site` |
| `DELETE /v1/orgs/{org}/sites/{site}` | owner, admin | — | `204` (members stay, without a site) |
| `GET /v1/orgs/{org}/members` | member | — | `[Member]` |
| `PATCH /v1/orgs/{org}/members/{user}` | owner, admin | `UpdateMember` | `204` |
| `DELETE /v1/orgs/{org}/members/{user}` | owner, admin, or the member leaving | — | `204`; the member's links through the organization end |
| `GET /v1/orgs/{org}/invites` | owner, admin | — | `[InviteInfo]` |
| `POST /v1/orgs/{org}/invites` | owner (admin invites), owner or admin (trainer invites) | `CreateInvite` | `InviteCreated` |
| `DELETE /v1/orgs/{org}/invites/{invite}` | owner, admin | — | `204` |
| `POST /v1/orgs/invites/accept` | professional | `TokenRequest` | `Organization` |
| `GET /v1/orgs/{org}/metrics` | owner, admin | — | `OrgMetrics` (counts only) |

Rules: only the owner manages admins; nobody becomes or stops being the
owner through the API; admins remove trainers; the owner never leaves. An
invitation works only while its maker is still a member allowed to give
its role; demoting or removing a member revokes their invitations; a
removed member rejoins only through an invitation made after the removal.
Seats (members) and client links per organization are data set by the
operator (`MYOS_ORG_SEATS`, `MYOS_ORG_CLIENTS` for new organizations); there
is no billing provider.

## Routine shares (`/v1/shares`)

The device creates the link (`Store::share_routine`) and syncs the share
row with the SHA-256 of its 16-byte token; the link carries the token as
unpadded base64url. The server finds the share by that hash in the synced
rows, follows it to the routine's current version and strips loads unless
the share includes them.

| Route | Auth | Body | Answer |
|---|---|---|---|
| `POST /v1/shares/preview` | none | `ShareToken` | `SharePreview`: name, mode, whether loads travel, days and exercises |
| `POST /v1/shares/redeem` | bearer | `ShareToken` | `RedeemedShare`: content of the current version |
| `PUT /v1/shares/{id}/limit` | owner | `ShareLimit` | `204` |
| `GET /v1/shares/{id}/uses` | owner | — | `ShareUses` |

A redemption counts once per account; follow-mode receivers redeem again to
get newer versions. Revoked (on the device, synced), expired or deleted
shares answer `share_unavailable`; past the owner's limit, new accounts get
`share_exhausted`.
