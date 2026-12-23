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
  8 MiB; a JSON body must arrive within 10 s and the request finish
  within 30 s, a sync body within 60 s and the request within 120 s.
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
  | `reauth_required` | 403 | the action needs a recent sign-in: re-check with `POST /v1/auth/reauth/*`, then retry |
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
  authenticated requests run at once in total (more wait); 64 anonymous
  ones (sign-in, share previews), more are refused with `429` at once; an
  anonymous request's body (at most 512 KiB, within 10 s) is read before
  it takes one of those slots.
  Behind the reverse proxy the client address is the last
  `X-Forwarded-For` entry not in `MYOS_TRUSTED_PROXIES`; IPv6 clients
  share a bucket per `/64`. Each response carries `x-request-id`.
- **Pending deliveries.** The client sees a pending delivery only while the
  sender keeps a live link with a live grant of the delivery's category;
  answered ones stay listed. The app takes a new version of a followed
  routine without asking only under the same condition.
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
- **Mail:** `email/start` answers `202` with `EmailStarted`: an `attempt`
  secret and the code's lifetime. The mailed code is 8 characters of
  Crockford base 32 shown as `K7QM-2XPA` (case, blanks and dashes ignored,
  O reads as 0, I and L as 1; `EmailCode::parse`), valid 10 minutes, and
  it is accepted only together with the `attempt` of the request that
  asked for it (`EmailVerify.attempt`, `LinkEmail.attempt`,
  `ReauthEmail.attempt`; a missing one answers `invalid_code`): someone
  who asks a code for another person's address can only guess at their
  own. Each code takes 5 tries. Per address: 5 codes an hour and 10 a day
  from one client address block. After 10 codes in a day from any block, a
  block that never signed in to the address waits after the address's
  last code (1 minute, doubling, at most an hour; `rate_limited` until
  then); blocks that signed in to it with a code in the last 90 days skip
  the wait, so a flood from many blocks slows strangers down without
  locking the owner out. Ten wrong
  codes in a day lock the address for 15 minutes, doubling up to 4 hours;
  while it is locked only an attempt with no wrong try yet is checked, so
  the owner typing the code they just received is never locked out by
  someone else's guesses (a locked attempt answers `rate_limited`). The
  server stores neither the address, the code nor the attempt, only keyed
  hashes.
- **Step-up.** Linking an identity, removing one and asking for the
  account's deletion need the session to have proved its owner within the
  last 10 minutes: its own sign-in, or a re-check (`/v1/auth/reauth/oidc`
  with a fresh ID token, `/v1/auth/reauth/code` with a browser flow's
  authorization code (exchanged once, as for sign-in: Apple on Android and
  desktop), or `/v1/auth/reauth/email` with a mailed code, of an identity
  of this account; anything else answers `forbidden`).
  Otherwise they answer `reauth_required` (403). A stolen access token
  alone cannot add the thief's identity or delete the account. Every such
  change also sends an account security push to the account's devices
  (Push, below).

| Route | Auth | Body | Answer |
|---|---|---|---|
| `POST /v1/auth/nonce` | none | — | `NonceResponse` |
| `POST /v1/auth/oidc` | none | `IdTokenSignIn` | `SignedIn` |
| `POST /v1/auth/oidc/code` | none | `CodeSignIn` | `SignedIn` |
| `POST /v1/auth/email/start` | none | `EmailStart` | `202` `EmailStarted` (also for unknown addresses) |
| `POST /v1/auth/email/verify` | none | `EmailVerify` | `SignedIn` |
| `POST /v1/auth/refresh` | none | `RefreshRequest` | `TokenPair` |
| `POST /v1/auth/sign-out` | bearer | — | `204`, this session ends |
| `POST /v1/auth/sign-out-all` | bearer | — | `204`, every session ends |
| `GET /v1/auth/sessions` | bearer | — | `[SessionInfo]` |
| `DELETE /v1/auth/sessions/{id}` | bearer | — | `204` |
| `GET /v1/auth/identities` | bearer | — | `[IdentityInfo]` |
| `POST /v1/auth/identities/oidc` | bearer, step-up | `LinkIdToken` | `[IdentityInfo]` |
| `POST /v1/auth/identities/email` | bearer, step-up | `LinkEmail` (after `email/start`) | `[IdentityInfo]` |
| `DELETE /v1/auth/identities/{id}` | bearer, step-up | — | `204` (never the last one) |
| `POST /v1/auth/reauth/oidc` | bearer (a session) | `ReauthIdToken` | `Reauthenticated` (`valid_for_s`) |
| `POST /v1/auth/reauth/code` | bearer (a session) | `ReauthCode` (fresh nonce in the authorization URL) | `Reauthenticated` |
| `POST /v1/auth/reauth/email` | bearer (a session) | `ReauthEmail` (after `email/start`) | `Reauthenticated` |

`SignedIn` = `TokenPair` + `AccountInfo` + `created`. A sign-in with an
identity nobody has creates the account. A refresh token used a second
time (a stolen copy) ends its whole session; the legitimate device then
signs in again. Refreshing a token of a deleted account answers `410`.

## Account (`/v1/account`)

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/account` | bearer | — | `AccountInfo`: user id, 32-byte account key (natural-id rewrite, `Store::attach_account`), `id_epoch`, pending deletion |
| `GET /v1/account/export` | bearer | — | `AccountExport`: identities, sessions, profile, memberships, links and grants, consent history, read audit, deliveries, synced row count, push targets (provider, topics, language, times; never the endpoint or its keys) |
| `POST /v1/account/deletion` | bearer, step-up | — | `DeletionScheduled`: due in 30 days; every link and grant ends now, writes freeze |
| `DELETE /v1/account/deletion` | bearer | — | `204`; ended links stay ended |
| `PUT /v1/summary` | bearer | `PublishSummary` | `204`: the device's last session day, week adherence and alerts, and the first day of the client's current week (`week_first_day`: weekly figures are the client's own weeks), for professionals |

After the grace period a job purges the account: synced rows category by
category, receipts, summary, deliveries, shares, invitations, profile and
identities, and what others keep about it: its name on links and
invitations, alert history, requests on its links, the device ids of its
sessions; an organization it leaves without an owner passes to its
longest-serving admin (else trainer), one nobody else is in loses its name
and sites. Every request with a token of the account then answers `410`.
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

**Quota.** An account stores at most `MYOS_QUOTA_ROWS` rows (default
250 000) and `MYOS_QUOTA_BYTES` payload bytes (default 512 MiB),
tombstones included. An op that would add a row or grow the payload past
them is rejected with code 6 (`reject::QUOTA`) and not remembered, so the
same op passes once space is freed; ops that shrink or keep the size
always pass.

**Restores.** Push and pull answers carry the server's data epoch in
`x-myos-epoch` (`myos_api::EPOCH_HEADER`), a UUID that changes when the
operator restores the database from a backup (`myos-server rotate-epoch`).
A pull whose `after` is above the account's revision also carries
`x-myos-cursor-ahead: <revision>` (`myos_api::CURSOR_AHEAD_HEADER`). Either
one means the server lost writes the device had seen: the device sends its
rows again (as unsynced) and pulls from 0.

## Client side of links and consent

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/links` | bearer | — | `[LinkInfo]` live links with their grants |
| `POST /v1/links/preview` | bearer | `TokenRequest` | `LinkPreview`: who invites, what they ask for, the name a mailed invitation offers (`suggested_name`). The token may be the link's or the invitation's short code as typed (`K7QM-2XPA`, `myos_api::links::InviteCode`: case, blanks and dashes ignored, O as 0, I and L as 1); codes are limited to 10 in a burst, 5 a minute per account |
| `POST /v1/links/accept` | bearer | `AcceptLink` | `LinkInfo`: link and grants, all or nothing (token or short code, as for the preview) |
| `DELETE /v1/links/{id}` | bearer (client or professional) | — | `204`: the link and its grants end |
| `POST /v1/links/{id}/grants` | bearer (client) | `AddGrant` | `GrantInfo` |
| `PATCH /v1/grants/{id}` | bearer (client) | `SetCycleLevel` | `204` |
| `DELETE /v1/grants/{id}` | bearer (client or professional) | — | `204` |
| `GET /v1/audit` | bearer | — | `[AuditEntry]`: reads of the caller's data and reads the caller made |
| `GET /v1/deliveries` | bearer | — | `[DeliveryInfo]` sent and received |
| `POST /v1/deliveries/{id}/accept` | bearer (client) | — | `204` |
| `POST /v1/deliveries/{id}/dismiss` | bearer (client) | — | `204` |
| `POST /v1/deliveries/{id}/withdraw` | bearer (professional) | — | `204` |
| `PUT /v1/links/{id}/name` | bearer (client) | `SetClientName` | `204`: how the professional sees the client (also `AcceptLink.client_name`) |
| `POST /v1/requests/{id}` | bearer (client) | `AnswerRequest` | `204`: the answer to a professional's request for one more category (sharing it is the grant added with it). For the cycle, `cycle_level` is the level the client chose: wider than the one asked for is `invalid_request`, a level on another category too; a cycle request without a level asks for the day's state only |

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
| `POST /v1/pro/client-invites` | professional | `CreateClientInvite` | `InviteCreated` (single use): the token for the link and `code`, the short code to type instead (stored as a keyed hash) |
| `POST /v1/pro/client-invites/email` | professional | `EmailInvites` (at most 50 recipients: name and address) | `EmailInvitesSent`: per recipient the invitation mailed (link `<MYOS_PUBLIC_URL>/i/<token>` and code, in the asked language) or why not (`invalid_address`, `not_sent`, `daily_limit`: 100 mailed invitations a day per professional). Addresses are handed to the mail server only, never stored or logged; an invitation whose mail failed is withdrawn. `provider_not_configured` without `MYOS_PUBLIC_URL` |
| `DELETE /v1/pro/client-invites/{id}` | professional | — | `204` |
| `GET /v1/pro/clients` | professional | — | `[ClientEntry]`: live links and summaries (audited) |
| `GET /v1/pro/clients/{client}/rows?after=<rev>&limit=<n>` | professional | — | `PullPage` (TLV) of the client's rows the live grants cover; page until empty (audited) |
| `GET /v1/pro/clients/{client}/summary` | professional | — | `ClientSummary` (audited) |
| `POST /v1/pro/clients/{client}/deliveries` | professional | `CreateDelivery` | `DeliveryInfo` |
| `GET /v1/pro/alerts` | professional | — | `[ClientSummary]` with alerts (audited) |
| `POST /v1/pro/clients/{client}/requests` | professional | `RequestAccess` | the request's id; `conflict` when the category is shared or was asked before on this link (a declined one is not asked again) |
| `POST /v1/pro/clients/{client}/archive` | professional | — | `204`: the client's ended links leave the list |
| `POST` / `DELETE /v1/pro/clients/{client}/alerts/{kind}` | professional (live link) | — | `204`: the alert is marked resolved (listed in `ClientEntry.resolved`) or open again; a resolution goes when the client's device publishes a summary without that alert |

Summaries carry eight ISO weeks of adherence (the panel compares four
with the four before), and each alert carries `since_ms` (when the server
first saw it; kept while it stays in later summaries) and `detail` (for an
imbalance, the analysis rule behind it). A report (kind 5) is
`myos_api::report::Report`: its sections (body map, strength, adherence:
training; body: body; diet: diet) each need a live grant of their category,
checked by the server and again by the insert policy; the professional's
comments need none.

`GET /v1/pro/clients` also lists links that ended in the last 180 days
until the professional archives them (no summary: D5's "dejó de
compartir"), each with `client_name`, the requests made on it and `team`:
colleagues of the caller's organizations with a live link to the same
client (names and kinds). Summaries carry, under the training grant, the
goal, four ISO weeks of routine adherence, the week's body map
(`MapCell`: muscle and level) and the kinds trained. Deliveries may be a
`report` (kind 5, JSON `myos_api::report::Report`), a routine may
`follow` its source (`about_id` = the professional's routine: later
versions reach the client on their own) and any delivery may wait until
`deliver_at_ms` before the client sees it.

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
| `GET /v1/orgs/{org}/dashboard?site=<id>&days=<n>` | owner, admin | — | `OrgDashboard` (DP5) over `days` (30, 90 by default, 180 or 365; others `invalid_request`): active clients now and `days` ago, clients whose training a member may read, imbalances by the rule behind them, each member's mean time from an alert showing to marking it resolved within the period, 90-day retention now and a month before, adherence this week and last, clients without a session in 7 days, five monthly cohorts, kinds trained, each member's clients, adherence, open alerts and deliveries of 30 days, clients per site; counts and rates only: adherence, last sessions and kinds only where a member holds a live training grant for the client, each alert only where the member holds a live grant of its own category |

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

## Strava (`/v1/integrations/strava`, `/strava/*`)

The device runs the browser part of the OAuth flow and the server the
rest: Strava documents no PKCE, so the code is exchanged with the client
secret on the server; the device's flow checks `state`. Mobile devices
return through the App Link `https://<public host>/strava/callback`,
desktops through a loopback address (Strava accepts `localhost` and
`127.0.0.1` redirects). The authorization URL is
`https://www.strava.com/oauth/mobile/authorize?client_id=…&redirect_uri=…&response_type=code&approval_prompt=auto&scope=activity:read_all&state=…`
(`myos_api::strava::SCOPE`: every activity of the athlete, private ones
included, nothing else). Tokens are kept sealed (ChaCha20-Poly1305 under
`MYOS_STRAVA_TOKEN_KEY`, the account id as associated data); access tokens
are refreshed two minutes before they expire and the newest refresh token
is always kept.

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/integrations/strava/available` | none | — | `StravaAvailability`: whether the server has a Strava client (`MYOS_STRAVA_*`); the app offers Strava nowhere while it has none |
| `GET /v1/integrations/strava` | bearer | — | `StravaStatus`: whether the server can link Strava, the client id, the link (linked at, activities readable, first 90 days read, activities held, last read) |
| `POST /v1/integrations/strava` | bearer | `StravaLink` (code, redirect URI, granted scope) | `StravaStatus`; `invalid_token` for a used or bad code, `identity_in_use` when the athlete is linked to another account (its tokens are revoked), `provider_not_configured` without a Strava client |
| `DELETE /v1/integrations/strava` | bearer | — | `204`: tokens revoked at Strava (`POST /oauth/revoke`), the link and the activities read for it removed |
| `GET /v1/integrations/strava/activities?after=<rev>&limit=<n>` | bearer | — | `StravaActivities`: activities after the cursor, oldest first (at most 200), and the next cursor |
| `GET /strava/webhook/<secret>?hub.mode=subscribe&hub.challenge=…&hub.verify_token=…` | none | — | `{"hub.challenge": …}` when the path secret is `MYOS_STRAVA_WEBHOOK_SECRET` and the verify token `MYOS_STRAVA_VERIFY_TOKEN`, else `403` |
| `POST /strava/webhook/<secret>` | none | a Strava event | `200` at once; the event is kept once (`owner_id`, object, aspect, `event_time`) and handled by the worker. Another path secret: `404`; another `subscription_id` than `MYOS_STRAVA_SUBSCRIPTION_ID` (when set): `403`; more than 300 in a burst or 600 a minute (all senders): `429`, which Strava retries |
| `GET /strava/callback` | none | — | a short page asking to finish in the app (the browser lands here when the app did not take the return link); the code is never read |

- **First read.** Once linked, the worker reads the athlete's activities of
  the last 90 days (`GET /api/v3/athlete/activities`, 100 a page).
- **Events.** Strava's events are unsigned, so they are only a hint of
  what to read: nothing in an event's body but the athlete and the object
  id is used, and every change comes from Strava itself with the account's
  token. `create` / `update` read the activity (`GET
  /api/v3/activities/{id}`) with the account's token and keep it at the end
  of the feed; `delete` reads it too and marks it deleted only when Strava
  answers that it is gone (still there: a forged or stale event, the fresh
  copy is kept; devices keep what they imported, as with the health
  stores); an athlete `update` with `authorized:
  "false"` ends the link only when Strava refuses its refresh token, so a
  forged event changes nothing. Unknown athletes and objects are dropped.
  Failures are retried with a doubling wait (one minute first, eight tries).
- **Rate limits.** Reads stop once `X-ReadRateLimit-Usage` comes within 5
  requests of the 15-minute limit or 20 of the daily one, and after a `429`,
  until the window resets (0/15/30/45 past the hour, midnight UTC); held
  events wait for it.
- **Deletion.** Scheduling the account's deletion ends its Strava link
  (tokens revoked); the purge removes the activities read for it.
- **Activities.** `StravaActivity`: Strava's id, the feed position, the
  `sport_type`, start, the athlete's UTC offset, elapsed seconds, distance in
  meters, average and highest heart rate, deleted. Nothing else of the
  athlete is read or kept (no names, routes, photos).

## Push (`/v1/push`)

A signed-in session registers where the server may wake it while the app
is closed: a UnifiedPush endpoint (a distributor app on Android: ntfy,
Sunup) or a browser's Web Push subscription. One target per session;
signing out, ending the session (from any device, a reused refresh token,
an identity removed), its refresh expiry and the account's purge remove
it. An endpoint registered by another session (another account on the
same device) leaves the session that had it.

| Route | Auth | Body | Answer |
|---|---|---|---|
| `GET /v1/push/config` | bearer | — | `PushConfig`: whether the server sends push (`MYOS_PUSH_*`) and its VAPID public key (base64url), which distributors and browsers subscribe with |
| `PUT /v1/push/target` | bearer (a session; development tokens: `forbidden`) | `RegisterPush`: provider (`unified_push`, `web_push`), endpoint (`http(s)`, at most 2048 characters), `p256dh` (65-byte P-256 point) and `auth` (16 bytes), both base64url, topics (`professionals`, `client_alerts`), language (`en`, `es`) | `204`; `provider_not_configured` without push; allowed while a deletion is pending (its reminders reach the device) |
| `DELETE /v1/push/target` | bearer (a session) | — | `204`; `not_found` without one |

What is sent, to whom and when:

| Event | Recipient | Topic | When | Tap opens |
|---|---|---|---|---|
| A delivery (routine, plan, phases, comment, report) | the client | `professionals` | its `deliver_at`, else at once | `myos://open/professionals` |
| A request for more data | the client | `professionals` | at once | `myos://open/professionals` |
| An alert new in a client's summary | each professional with a live grant of the alert's category | `client_alerts` | at once, once a day at most per professional, client and alert | `myos://open/client/<client id>` |
| The account's deletion | the account | none (always) | 7 days and 1 day before the purge | `myos://open/account-deletion` |
| Account security: an identity linked, an identity removed, deletion asked | the account (every session with a target) | none (always) | at once | `myos://open/account-security` (`myos_api::push::SECURITY_URL`) |

- **Checked again before sending.** An event fans out to the targets
  present when it is due and is checked again before every attempt: a
  delivery answered or withdrawn, a grant revoked or expired, a link
  ended, a request answered, an alert resolved or gone, a deletion
  cancelled sends nothing.
- **Content.** Neutral, lock-screen safe texts in the target's language
  ("Tu profesional te envió algo · Ábrelo en Myos para verlo.", "Un
  cliente tiene una alerta nueva"): no names, no titles, no health data.
  The body is encrypted to the device (RFC 8291) and marked private, so
  the lock screen shows the app's name only; the app reads the details
  from the server when it opens. One notification id per event, so a
  retry replaces rather than repeats it. Channels: `professionals`,
  `client_alerts`, `account`.
- **Delivery.** A worker sends due jobs (woken by deliveries, requests and
  summaries, else every minute). `429` / `5xx` / network failures are
  retried after the service's `Retry-After` or 30 s doubling (at most 6 h,
  eight tries); `404` / `410` and endpoints this server never posts to
  delete the target; anything else gives the send up. Endpoints are only
  posted to over `https`, at public addresses (checked again after DNS
  resolution), without following redirects. Neither endpoints, keys nor
  texts are logged.
