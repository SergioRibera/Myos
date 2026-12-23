# Running the Myos server

`crates/server` (`myos-server`): sync, sign-in, accounts, consent and the
professional API ([`api.md`](api.md)). One binary; several instances may
run against one database.

## Database roles

- **Migration role** (`MYOS_MIGRATE_URL`, e.g. `myos_owner`): owns the
  database and the schema, runs the migrations (`myos-server migrate`, or
  at start when the variable is set; serialised by an advisory lock), owns
  the `SECURITY DEFINER` functions. Nothing else connects with it; in
  Kubernetes only the migration job gets it.
- **Runtime role** (`MYOS_DATABASE_URL`, e.g. `myos_app`): a login role
  that is a member of the group role `myos_runtime` (created by the
  deployment, `NOLOGIN`) and of nothing else. The server refuses to start
  as a superuser, a `BYPASSRLS` role, the tables' owner or a member of the
  owner's role (it could `SET ROLE` to it), or on a schema older or newer
  than the build.

Creating them by hand (`deploy/k3s/base/database/cluster.yaml` does the
same through CloudNativePG):

```sql
CREATE ROLE myos_owner LOGIN PASSWORD '…';
CREATE ROLE myos_runtime NOLOGIN;
CREATE ROLE myos_app LOGIN PASSWORD '…' IN ROLE myos_runtime;
CREATE DATABASE myos OWNER myos_owner;
\c myos
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
```

The first migration grants `myos_runtime` what it needs; the hardening
migration also revokes `CREATE` on the schema from everyone but the owner
and narrows the runtime's `UPDATE` / `INSERT` to the columns it writes.

## Migrations

Migrations only move forward and each must keep the previous server
release working (add columns and tables, never drop or rename what the
running release reads, in the same release). A server refuses a schema
newer than itself (`NewerSchema`), so rolling the image back across a
migration crash-loops: roll forward with a fix instead, or restore the
backup taken before migrating. The deployment order is: backup, migration
job, new server pods (their `myos-server wait-migrated` init container
holds them until the schema matches). After restoring a backup run
`myos-server rotate-epoch` (migration role) so devices send again what the
restore lost (`docs/api.md`, Sync).

Every table has row-level security forced (a test checks it). The runtime
reaches its own rows through `app.user_id`, sign-in material through
`app.scope = 'auth'`, anonymous share previews through
`app.scope = 'public'` (no table policy names it), jobs through
`app.maintenance = 'on'`. Anything that crosses accounts runs in a
`SECURITY DEFINER` function that checks the caller itself.

FORCE applies the policies to the tables' owner too, and no policy lets
the owner write, so a migration that rewrites existing rows (a backfill)
lifts it around the statement (`ALTER TABLE … NO FORCE ROW LEVEL
SECURITY`, the backfill, `… FORCE ROW LEVEL SECURITY`); the migration is
one transaction, so no other session sees the table without it.
`tests/upgrade.rs` checks every upgrade path with data: for each older
version it migrates a fresh database step by step, writing at each step
the rows a server of that version writes (accounts, sessions, sync rows,
links, grants, summaries, push targets), then migrates to the newest
version and checks the backfills and that the runtime still signs
requests, reads, writes and runs its jobs. A new migration adds the rows
of its own version to that test (`seed`).

Each applied migration keeps the SHA-256 of its text in `schema_version`;
a migration whose text changed after it was applied stops both the
migration run and the runtime check.

## Settings

| Variable | Required | Meaning |
|---|---|---|
| `MYOS_DATABASE_URL` | yes | runtime connection (libpq style or URL) |
| `MYOS_MIGRATE_URL` | no | migration connection; migrations run at start when set |
| `MYOS_DATABASE_CA` | no | PEM file of a private certificate authority for the database |
| `MYOS_LISTEN` | no | listen address, default `127.0.0.1:8080` (the container image sets `0.0.0.0:8080`) |
| `MYOS_DB_POOL` | no | connections of the runtime pool, default 16; every wait for a connection, its opening and its check are bounded to 5 s |
| `MYOS_SHUTDOWN_GRACE_S` | no | seconds in-flight requests get after `SIGTERM`, default 25 |
| `MYOS_QUOTA_ROWS`, `MYOS_QUOTA_BYTES` | no | what one account may store: rows (default 250 000) and payload bytes (default 536 870 912) |
| `MYOS_LOG_FORMAT` | no | `text` (default; coloured only on a terminal) or `json` (one object per line, the image's default) |
| `MYOS_MIN_PROTO` | no | oldest sync protocol allowed to write, default 1 |
| `MYOS_AUTH_SECRET` | yes | base64 of at least 32 random bytes; keys the hashes of addresses and codes. Keep it across restarts: changing it makes every mailed-code identity unreachable |
| `MYOS_GOOGLE_CLIENT_IDS` | no | comma-separated Google client ids accepted as `aud` (Android, iOS, web) |
| `MYOS_APPLE_CLIENT_IDS` | no | comma-separated Apple ids accepted as `aud` (bundle id, services id) |
| `MYOS_GOOGLE_WEB_CLIENT_ID`, `MYOS_GOOGLE_CLIENT_SECRET` | no (both or none) | code exchange for Google browser flows |
| `MYOS_APPLE_SERVICES_ID`, `MYOS_APPLE_TEAM_ID`, `MYOS_APPLE_KEY_ID`, `MYOS_APPLE_KEY_FILE` | no (all when the key file is set) | code exchange for Sign in with Apple browser flows (the `.p8` key signs the client secret) |
| `MYOS_SMTP_URL`, `MYOS_MAIL_FROM` | no (both or none) | mail for sign-in codes: `smtps://user:password@host:465` or `smtp://user:password@host:587?tls=required`, sender `Myos <no-reply@example.com>`; without them sign-in by mail answers `provider_unavailable` and mailed client invitations are reported `not_sent` |
| `MYOS_TRUSTED_PROXIES` | no | comma-separated proxy addresses or ranges (`10.42.0.0/16`) whose `X-Forwarded-For` is believed for rate limits: the chain is read right to left and the first address outside these ranges is the client |
| `MYOS_ORG_SEATS`, `MYOS_ORG_CLIENTS` | no | members and client links of new organizations, default 10 and 200 |
| `MYOS_TOMBSTONE_DAYS` | no | days tombstones are kept before they are purged, default 400 |
| `MYOS_JOB_INTERVAL_S` | no | seconds between job runs, default 600 (at least 60) |
| `MYOS_APP_ID` | no | bundle id and Android package named by the `.well-known` files, default `rs.sergioribera.myos` |
| `MYOS_APPLE_TEAM_ID` | no | also enables `/.well-known/apple-app-site-association` (universal links for `/r/`, `/i/`, `/o/`, `/auth/apple/callback`) |
| `MYOS_ANDROID_CERT_SHA256` | no | comma-separated SHA-256 fingerprints of the Android signing certificates (`:` optional); enables `/.well-known/assetlinks.json` (App Links) |
| `MYOS_PUBLIC_URL` | no | public base `https://<host>`; the Strava webhook's callback is `<base>/strava/webhook`; mailed client invitations link to `<base>/i/<token>` (without it they are not mailed) |
| `MYOS_STRAVA_CLIENT_ID`, `MYOS_STRAVA_CLIENT_SECRET`, `MYOS_STRAVA_VERIFY_TOKEN`, `MYOS_STRAVA_TOKEN_KEY` | no (all or none) | the Strava application (`developers.strava.com`): its client id and secret, the token echoed by the webhook handshake (16 characters or more), and base64 of 32 random bytes that seals stored tokens (keep it: without it stored links are unusable and must be made again) |
| `MYOS_STRAVA_WEBHOOK_SECRET` | with Strava | the webhook's last path segment (`/strava/webhook/<secret>`), 24 or more of `A-Z a-z 0-9 - _`: events carry no signature, so only who knows the URL can post them |
| `MYOS_STRAVA_SUBSCRIPTION_ID` | no | the webhook subscription's id (shown by `strava-subscription create` / `show`); once set, events of any other subscription are refused |
| `MYOS_STRAVA_BASE` | no | Strava's address, default `https://www.strava.com` (`http` only to a loopback address, for tests) |
| `MYOS_PUSH_VAPID_KEY_FILE`, `MYOS_PUSH_CONTACT` | no (both or none) | remote push (`docs/api.md`, Push): the PKCS#8 PEM file of the server's VAPID key (P-256) and a `mailto:` or `https://` contact push services may reach. Keep the key: changing it makes every device subscribe again. Without them push is off and devices are told so |
| `RUST_LOG` | no | log filter (`tracing`), default `info` (one line per request) |

A database on another host is always reached over verified TLS (rustls with
the Mozilla roots plus `MYOS_DATABASE_CA`). With the `dev-auth` feature,
`MYOS_DEV_TOKENS` (`token=uuid,…`) adds static development tokens; release
builds never have it.

## Strava

With the Strava settings the server links accounts and reads their
activities (`docs/api.md`, Strava). A worker task runs at start, whenever a
webhook event or a link arrives, and every minute: it ends links of
accounts whose deletion is pending or done (revoking their tokens),
handles due events and reads first histories, holding reads while
Strava's read limits are spent. Only one instance works at a time: rounds
take a five-minute lease (`worker_lease`) renewed before every unlink,
event and page of a first read, and an instance that finds it taken stops
there, so token refreshes never race. The Strava application's callback domain
is the public host. The webhook subscription (one per application) is
managed with the same environment:

```sh
myos-server strava-subscription create   # Strava calls <MYOS_PUBLIC_URL>/strava/webhook/<secret> now
myos-server strava-subscription show
myos-server strava-subscription delete <id>
```

`create` needs a server already answering at `MYOS_PUBLIC_URL` (Strava
checks the handshake within two seconds). Put the id it prints in
`MYOS_STRAVA_SUBSCRIPTION_ID` and restart. Changing the path secret means
deleting and creating the subscription again.

## Push

UnifiedPush and Web Push carry the server's VAPID key (RFC 8292): some
UnifiedPush distributors refuse messages without it, and browsers always
do. Generate it once and keep the PEM as a secret:

```sh
myos-server vapid-key > vapid.pem        # the PEM, then "public key: …"
# or with OpenSSL:
openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt -out vapid.pem
```

Set `MYOS_PUSH_VAPID_KEY_FILE=vapid.pem` and `MYOS_PUSH_CONTACT=mailto:…`.
Account security notices (an identity linked or removed, deletion asked)
go to every session of the account with a target. The worker starts with
the server; each instance claims jobs under a
five-minute lease (`FOR UPDATE SKIP LOCKED`), so several instances never
send the same job twice at once. No Firebase or Apple account is
involved: UnifiedPush distributors (ntfy, Sunup; a self-hosted ntfy works
the same) deliver to Android, and the server posts to whatever endpoint
the device registered, only at public `https` addresses.

## Commands

```sh
myos-server                    # serve
myos-server migrate            # apply migrations (MYOS_MIGRATE_URL only) and exit
myos-server wait-migrated      # wait until the schema is this build's (MYOS_DATABASE_URL only; MYOS_WAIT_S, default 600)
myos-server rotate-epoch       # after restoring a backup (MYOS_MIGRATE_URL)
myos-server vapid-key          # a new VAPID key pair
myos-server strava-subscription create|show|delete <id>
```

On `SIGTERM` (or Ctrl-C) the server stops taking connections, `/ready`
answers `503`, and in-flight requests get `MYOS_SHUTDOWN_GRACE_S` seconds.
Start-up errors are logged as one line; database failures by SQLSTATE.

## Rate limits and proxies

Limits are in memory, per instance (the deployment runs one, see
`docs/deploy.md`). The table of buckets is bounded: when full, buckets that
refilled go first, then the least recently used tenth, so a flood of new
addresses never refuses known ones. IPv6 clients are keyed by their `/64`.
Behind Traefik set `MYOS_TRUSTED_PROXIES` to the pod network and give
Traefik's Service `externalTrafficPolicy: Local` so it sees, and forwards,
the real client address.

## Jobs

Every `MYOS_JOB_INTERVAL_S` seconds, each in its own transaction under a
transaction-scoped advisory lock (instances never do the same work twice;
every job is idempotent). Jobs are independent: a failing one is logged
and the others still run. Deletes go in batches of 5 000 rows.

1. Grants past their expiry are closed with an `expired` history entry.
2. Expired nonces, mailed codes older than a day, used refresh tokens,
   address blocks that last signed in with a code more than 90 days ago
   (`email_source`) and sessions ended or expired more than 90 days ago
   are deleted (the markers
   of deleted accounts stay).
3. Accounts whose deletion grace period ended are purged. A purge that
   fails is logged, and that account waits (one minute, doubling, at most
   a day, `purge_retry`) while the others are purged.
4. Tombstones older than `MYOS_TOMBSTONE_DAYS` are deleted and each
   account's horizon rises to the newest purged revision.
5. Push receipts older than 30 days are deleted.

Push targets of sessions past their refresh expiry go with the sign-in
leftovers (step 2); ended sessions take theirs at once.

## Logs

One span per request with the request id (`x-request-id`, always generated
by the server, a client-sent one is dropped, and echoed back), method and route template; the response logs
status and latency at `info`. Tokens, codes, addresses, bodies and query
strings are never logged; database failures are logged by SQLSTATE only,
since their messages may quote values. `MYOS_LOG_FORMAT=json` writes one
JSON object per line without colours.
