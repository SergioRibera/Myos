# Running the Myos server

`crates/server` (`myos-server`): sync, sign-in, accounts, consent and the
professional API ([`api.md`](api.md)). One binary; several instances may
run against one database.

## Database roles

- **Migration role** (`MYOS_MIGRATE_URL`): owns the schema, runs the
  migrations at start (serialised by an advisory lock), owns the
  `SECURITY DEFINER` functions. Nothing else connects with it.
- **Runtime role** (`MYOS_DATABASE_URL`): a login role that is a member of
  the group role `myos_runtime` (created by the deployment). The server
  refuses to start as a superuser, a `BYPASSRLS` role or the tables' owner,
  or on a schema older or newer than the build.

Every table has row-level security forced (a test checks it). The runtime
reaches its own rows through `app.user_id`, sign-in material through
`app.scope = 'auth'`, anonymous share previews through
`app.scope = 'public'` (no table policy names it), jobs through
`app.maintenance = 'on'`. Anything that crosses accounts runs in a
`SECURITY DEFINER` function that checks the caller itself.

Each applied migration keeps the SHA-256 of its text in `schema_version`;
a migration whose text changed after it was applied stops both the
migration run and the runtime check.

## Settings

| Variable | Required | Meaning |
|---|---|---|
| `MYOS_DATABASE_URL` | yes | runtime connection (libpq style or URL) |
| `MYOS_MIGRATE_URL` | no | migration connection; migrations run at start when set |
| `MYOS_DATABASE_CA` | no | PEM file of a private certificate authority for the database |
| `MYOS_LISTEN` | no | listen address, default `127.0.0.1:8080` |
| `MYOS_MIN_PROTO` | no | oldest sync protocol allowed to write, default 1 |
| `MYOS_AUTH_SECRET` | yes | base64 of at least 32 random bytes; keys the hashes of addresses and codes. Keep it across restarts: changing it makes every mailed-code identity unreachable |
| `MYOS_GOOGLE_CLIENT_IDS` | no | comma-separated Google client ids accepted as `aud` (Android, iOS, web) |
| `MYOS_APPLE_CLIENT_IDS` | no | comma-separated Apple ids accepted as `aud` (bundle id, services id) |
| `MYOS_GOOGLE_WEB_CLIENT_ID`, `MYOS_GOOGLE_CLIENT_SECRET` | no (both or none) | code exchange for Google browser flows |
| `MYOS_APPLE_SERVICES_ID`, `MYOS_APPLE_TEAM_ID`, `MYOS_APPLE_KEY_ID`, `MYOS_APPLE_KEY_FILE` | no (all when the key file is set) | code exchange for Sign in with Apple browser flows (the `.p8` key signs the client secret) |
| `MYOS_SMTP_URL`, `MYOS_MAIL_FROM` | no (both or none) | mail for sign-in codes: `smtps://user:password@host:465` or `smtp://user:password@host:587?tls=required`, sender `Myos <no-reply@example.com>`; without them sign-in by mail answers `provider_unavailable` and mailed client invitations are reported `not_sent` |
| `MYOS_TRUSTED_PROXIES` | no | comma-separated proxy addresses whose `X-Forwarded-For` is believed for rate limits |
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
| `RUST_LOG` | no | log filter (`tracing`), e.g. `info` |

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
Strava's read limits are spent. The Strava application's callback domain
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
The worker starts with the server; each instance claims jobs under a
five-minute lease (`FOR UPDATE SKIP LOCKED`), so several instances never
send the same job twice at once. No Firebase or Apple account is
involved: UnifiedPush distributors (ntfy, Sunup; a self-hosted ntfy works
the same) deliver to Android, and the server posts to whatever endpoint
the device registered, only at public `https` addresses.

## Jobs

Every `MYOS_JOB_INTERVAL_S` seconds, each in its own transaction under a
transaction-scoped advisory lock (instances never do the same work twice;
every job is idempotent):

1. Grants past their expiry are closed with an `expired` history entry.
2. Expired nonces, mailed codes older than a day, used refresh tokens and
   sessions ended or expired more than 90 days ago are deleted (the markers
   of deleted accounts stay).
3. Accounts whose deletion grace period ended are purged.
4. Tombstones older than `MYOS_TOMBSTONE_DAYS` are deleted and each
   account's horizon rises to the newest purged revision.
5. Push receipts older than 30 days are deleted.

Push targets of sessions past their refresh expiry go with the sign-in
leftovers (step 2); ended sessions take theirs at once.

## Logs

One span per request with the request id (`x-request-id`, always generated
by the server, a client-sent one is dropped, and echoed back), method and route template; the response logs
status and latency. Tokens, codes, addresses, bodies and query strings are
never logged; database failures are logged by SQLSTATE only, since their
messages may quote values.
