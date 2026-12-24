# App use-case layer (`crates/app`, `myos-app`)

Everything the screens of the mobile app, the desktop app and the
professional panel call. The UI renders state and dispatches intents; it
never touches the database, the server client or platform APIs itself.

## Shape

```text
App<B: Backend>
├── changes()      Observable<u64>        local data changed: re-read device screens
├── auth_state()   Observable<AuthState>  sign-in and account lifecycle
├── sync_status()  Observable<SyncStatus> sync phase, last sync, pending changes
├── perform(action, intent)               run a server intent on a worker
├── load(slot, call)                      run a server read into a Remote slot
└── training() insights() plan() diet() body() wellbeing() settings()
    sharing() consent() pro() orgs() account() health() reminders() catalog()
```

- **Reads of device data** return `Screen<T>` at once (SQLite reads take
  milliseconds): `Ready(T)`, `Empty(Empty)` with the reason, or
  `Failed(UserError)`. A screen subscribes to `App::changes()` and reads
  again when it moves (after local writes, after sync applied rows, after
  an erase, after a reference update or a language change).
- **Reads of server data** fill an `Observable<Remote<T>>` the screen owns,
  on the shell's `Executor`: `Idle`, `Loading { previous }`,
  `Ready { data, fetched_at_ms }`, `Offline { previous, fetched_at_ms }`,
  `Failed { error, previous }`, `SignInRequired`. The last answer stays on
  screen while loading, offline or failed.
- **Device writes** are methods that return at once with typed results.
  Each bumps `changes()` and asks sync to run (debounced).
- **Server intents** are blocking methods; the UI runs them through
  `App::perform(&action, |app| ...)`, which reports `Action::{Running,
  Done, Failed(UserError)}`.
- **Errors**: `AppError` keeps the cause for logs; `user_error()` gives a
  `UserError { id: ErrorId, params }`. `ErrorId::message_id()` is the key
  in the app's translation catalogs (`error-offline`, `error-no-grant`,
  ...), parameters are typed (`Count`, `Day`, `Instant`, `Key`). No
  user-facing text is built in the layer. `ErrorId::retryable()` tells the
  UI to offer "retry".
- **Quantities** stay metric in view models (`Mass`, `Distance`, kcal,
  body lengths in millimeters). `quantity::Units` (from the preferences:
  mass, distance, energy, effort, body lengths in centimeters or inches,
  swimming in meters or yards) converts to the user's unit and parses
  typed input back; formatting with the locale is the UI's
  (istmo-i18n).

## Platform services (implemented by the shell)

| Trait | Purpose | Shell implementation |
|---|---|---|
| `SecretStore` | refresh token, account key, follow tokens | istmo-secure-storage, namespace `myos` (`src/shell/secrets.rs`); secrets of earlier builds are moved over from the `myos_vault` credential store on first read |
| `KeyValue` | onboarding progress, health anchors, followed routines, device id | istmo-data-store, namespace `myos` (`src/shell/settings.rs`; the `settings.tsv` of earlier builds is moved in once) |
| `SignInProvider` | Google / Apple ID token or a browser flow's code bound to the server nonce | istmo-google-sign-in (Google, Android and iOS), istmo-apple-sign-in (Sign in with Apple, iOS and signed macOS bundles) and istmo-web-auth (Google on desktop, Sign in with Apple on Android over the App Link callback) (`src/shell/sign_in.rs`) |
| `Notifier` | reminders, weekly notices | istmo-notifications, channel `reminders` with translated texts by `platform::Topic` (`messages::notification`; the weekly ones say nothing of the week, the cycle reminder hides its content on the lock screen) (`src/shell/notifier.rs`) |
| `PushService` | remote push: availability, registration with the server's VAPID key, distributors to suggest | istmo-notifications feature `push-unifiedpush` (UnifiedPush, no Google services; `src/shell/push.rs`); the channels pushed messages show in (`professionals`, `client_alerts`, `account`) are created with the reminders' before the first registration. Desktop and iOS report it unsupported (`UnavailablePush` on desktop; APNs is not compiled in) |
| `health::HealthSource` | Health Connect / `HealthKit` records and change anchors | istmo-health, features `read-activity`, `read-body`, `write-body`, `read-sleep`, `read-cycle` (`src/shell/health.rs`) |
| `StoreOpener` | second connection for sync (catalog attached by `Database::open_secondary`, a catalog that does not attach only logged, region week start re-applied each round), erase-and-reopen, catalog attach for client copies, `open_primary` to retry a database that did not open at start | `src/storage.rs` + `src/reference.rs` |
| `Clock` | now and the user's UTC offset | `SystemClock` (offset from istmo system info) |
| `Executor` | worker threads | `ThreadExecutor` (`InlineExecutor` in tests) |
| `Backend` | every server call and a sync round | `HttpBackend` (`ApiClient` + `HttpTransport`) |

## Shell wiring (`src/`)

- **Configuration** (`src/config.rs`): `MYOS_PUBLIC_HOST` (default
  `myos.sergioribera.rs`) gives the public base `https://<host>` of shared
  links and, unless `MYOS_SERVER_URL` is set, the server. `istmo.toml`
  reads the same variable for `[[app.associated_domain]]` (App Links and
  universal links for `/r/`, `/i/`, `/o/` and the Apple return path); the
  server serves the `.well-known` files (`docs/server.md`). `MYOS_GOOGLE_SERVER_CLIENT_ID`,
  `MYOS_GOOGLE_BROWSER_CLIENT_ID` and `MYOS_APPLE_SERVICES_ID` enable the
  sign-in methods. Values are read at build time (`option_env!`, `build.rs`
  rebuilds when one changes); debug builds read the same names at run time
  first. The public base and the Google client ids have defaults; an
  unusable base falls back to its default with an error log.
- **Links** (`links`): `PublicLinks` builds `<base>/r|i|o` (routine share,
  client invitation, organization invitation; what `sharing::create`,
  `pro::invite_client` and `orgs::invite` take as `base`) and routes
  `myos://r|i|o/<token>` and `<base>/r|i|o/<token>` to a `Route { kind,
  token }`. The shell routes istmo deep links (`[[app.url_scheme]] myos`;
  desktop launch arguments and single-instance forwarding through
  `DocumentsPublisher`) and the UI takes them with `App::next_link`.
  Public `https` links open the app through App Links and universal links
  of the public host.
- **Screens** (`crates/ui`, `docs/ui/screens.md`): the window and every screen; `src/ui.rs` feeds them from istmo (environment, links, system back, on-screen keyboard) and implements their device services (haptics, back, rest notification, saved navigation, the share sheet through istmo-share, copying through istmo-clipboard, saving an export where the user chooses through istmo-file-picker's save dialog (a scratch file under istmo's cache directory, copied into the picked file and removed), the camera scanner through istmo-barcode-scanner: EAN / UPC for foods, QR for routine links; desktops have none and type the code).
- **Start**: the window opens first, on the loading screen (`myos-ui` `LaunchRoot`); `App::start` runs `App::new` on the `myos-start` thread (open the database with its key from the secret store, attach the catalog already installed, start the use cases), calls `App::refresh_caches` (the derived caches, so the first screens find them ready), hands the screens to the window, then copies a newer bundled catalog (`reference::bundled_catalog`, off the database lock) and swaps it in (`App::install_bundled_catalog`, the caches follow), and only then looks for published updates and keeps applying them. The log says `ready after N ms` (logcat tag `myos` on Android).
- **Products by region**: `App::new` attaches the Open Food Facts file of the system region (istmo `SystemInfo::current_locale`, ISO 3166-1 alpha-2) with `set_food_facts_country`, and catalog updates fetch it from then on.
- **Translations** (`crates/ui/locales/en`, `crates/ui/locales/es`, `myos.ftl`, `screens.ftl`): `build.rs`
  runs `istmo_i18n::build::emit()` (every language has exactly the
  messages of `en`); `src/messages.rs` maps every `ErrorId`, `Empty`,
  `HomeNotice`, `SyncPhase`, `AuthState`, `SignInStep`, `SignInMethod`,
  cycle state and reason, `HealthAvailability`, notification permission
  and reminder to a message id, tested against both catalogs. The
  interface language follows the system (`I18n::follow_system`); catalog
  names follow it (`App::set_language`).
- **Remote push** (`src/shell/push.rs`): `follow` watches the plugin's
  streams. A new endpoint calls `push().endpoint_changed()`; a message
  that arrives while the app is in the foreground is taken off the shade
  (`IstmoNotifier::cancel`) and handed to the screens as a `PushNotice`
  (a toast with "Ver"). Tapping a pushed notification opens its
  `myos://open/...` link: `open_links` routes `PushDestination`s to the
  screens apart from shared links (A8, a report, a client's card in the
  professional panel, A10).
- **The week's first day** (`src/app.rs`): the region's comes from
  istmo-i18n's formats (`Formatter::first_day_of_week`) and goes to
  `App::set_region_week_start` at start and on every format change; the
  user's choice (`Preferences::week_start`) wins over it
  (`App::week_start`, `App::week_of`). Changing it moves the weekly notices
  at once (`settings().set_preferences`).
- **System** (istmo built-ins): time zone → `SystemClock` offset, device
  name → `DeviceInfo::name`, theme → `App::theme_preference`, lifecycle →
  `set_foreground`, network state → `set_online`. Desktop publishes them
  itself (`SystemInfoPublisher`, `ThemePreferencePublisher`,
  `NetworkStatePublisher`, `DeviceInfoPublisher`, sampled every 5 s).
- **Desktop hosts** (`src/desktop.rs`): data store, notifications (push
  answered `UnavailablePush`), the opener (`DesktopOpener`, store pages),
  web-auth, haptics (`DesktopHaptics`), health (`UnavailableHealth`),
  share, clipboard (`DesktopClipboard`), file picker (`DesktopFilePicker`, the system save dialog) and the barcode scanner
  (`DesktopBarcodeScanner`, always unavailable) run in-process; anything else (native Google sign-in) is answered
  with an error by the emulator.
- The database opens under a directory lock and never deletes files on a key signal: unreadable files move to `database/lost-<ms>/` (`docs/db/schema.md` §10). When it does not open (locked or unreachable secret store) the app starts with it closed: `App::database_open` is false, the UI shows one retry screen, `App::reopen_database` opens it and starts syncing.
- Secrets and the database key live in istmo-secure-storage; where it reports itself unavailable (an unsigned macOS build, a Linux session without a Secret Service collection) the `myos_vault` credential store keeps serving.

## Session (`auth`)

- `AuthState`: `SignedOut`, `SigningIn(Starting | WaitingForProvider |
  Verifying)`, `CodeSent`, `SignedIn(AccountView)`, `AccountMismatch`,
  `SignInRequired`, `AccountDeleted`.
- Provider sign-in: server nonce, then `SignInProvider::credential` with the
  nonce (and its SHA-256 hex for native Apple), then `/v1/auth/oidc` or
  `/v1/auth/oidc/code`. The provider dialog runs without holding the
  client. Mailed code: `start_email` then `verify_email`; a wrong code keeps
  `CodeSent`.
- Tokens: the refresh token and the 32-byte account key are stored before
  use; the access token lives in memory and is renewed 30 s before it
  expires. A refresh rotates the refresh token and stores the new one
  before anything else uses it. A call refused with `401` refreshes once
  and retries; a refused refresh ends in `SignInRequired` with local data
  kept. `410` from any call or the sync feed forgets the account, erases
  local data (`StoreOpener::reset`, account device settings, follow tokens)
  and ends in `AccountDeleted`.
- Bootstrap: after sign-in the database is attached to the account
  (`Store::attach_account` rewrites natural-key ids under the account key
  once; the device's profile and preferences yield to an existing
  account's and stay as they are for an account this sign-in created). A database holding another account's data stops at
  `AccountMismatch`; `erase_and_continue` erases it and attaches.
- Signing in (provider or mailed code) stops the sync thread before the
  session's tokens change; a failed attempt with the previous account still
  stored starts its sync again. Each sync thread is bound to the account it
  started for and ends, without sending anything, at the first round where
  the session or the database (`Store::attached_account`) belongs to
  another account.
- Sign-out ends this session (or every one) on the server; offline it
  simply expires. `LocalData` says what happens to the device's data:
  `Keep`, `EraseIfSynced` (a last sync round runs on the caller's worker;
  changes still off the server fail the action with
  `ErrorId::UnsyncedChanges`, `pending` / `failed` counts, nothing signed
  out or erased) or `Erase` (confirmed loss). `App::local_changes` counts
  them for the UI. Erasing also cancels every scheduled notification
  (`reminder:`, `weekly:`, before and again after the reset; a platform
  without a notification backend only logs it, the erase goes ahead) and
  drops the professional panel's client copies; signing out or switching accounts drops those copies too.
- `AuthState::CodeSent { email }` keeps the address the code went to;
  `cancel_email_sign_in` leaves the code screen. Mailed codes go through
  `email_start_attempt`: the session keeps each address's attempt secret
  (never in an observable) and sends it with the code (`EmailVerify`,
  `LinkEmail`, `ReauthEmail`). Codes are read with
  `myos_api::auth::EmailCode::parse` (8 Crockford base-32 characters; case,
  blanks and dashes ignored) and refused locally otherwise. A wrong code
  and a code locked after too many tries (`rate_limited`) keep the code
  screen, which offers a new one.
- Step-up: linking or removing a way to sign in and asking for deletion
  answer `ErrorId::ReauthRequired` when the server wants a fresh
  confirmation; `Account::reauthenticate_provider` (a native Google / Apple
  ID token with a fresh nonce, or a browser method's authorization code the
  server exchanges: Apple on Android and desktop) or `start_reauth_email` +
  `reauthenticate_email` confirm it for ten minutes, and the UI runs the
  change again. An identity of another account is
  `ErrorId::NotThisAccount`.
- Pushed account security notices (`myos://open/account-security`,
  `PushDestination::AccountSecurity`) open the account's ways to sign in
  and devices.

## Sync scheduling (`sync`)

A `myos-sync` thread with its own connection and server client. It syncs
at start, on `set_foreground(true)`, when the network comes back
(`set_online`), 2 s after the last of a burst of writes, every 5 minutes in
the foreground, and after a failure with backoff from 30 s doubling to 30
minutes. Offline it waits for the network. `SyncPhase`: `NotSignedIn`,
`Idle`, `Syncing`, `Offline`, `Failing { error, retry_at_ms }`,
`UpdateRequired` (the server needs a newer app; writes are refused),
`SignInRequired`. `pending_changes` counts the outbox (capped at 1000),
`failed_changes` the entries the server refused for good or that wait for
an app update, `storage_full` whether changes wait because the account's
storage on the server is full. A round that finds the server restored from
a backup sends every row again (`docs/db/schema.md` §10).

## Services and view models

| Service | Reads | Intents |
|---|---|---|
| `training` | `home()` → `HomeView` (ISO week, body map `MuscleLoad` per muscle with volume, estimated part, sides, range and `RangeStatus`, last session, open suggestions, `notices`: `NoCatalog`, `NoGoal`, `NothingRecent`); `history(span)`; `session(id, day)` → `SessionView` (sets by exercise with best 1RM, records, and the routine day the session follows with its progress); `exercise(id)` → `ExerciseDetail` (1RM, records, progress, substitutes for the user's equipment, `technique`: `Technique::Steps { steps, in_english }` in the interface language with English fallback, `NoSteps`, or `CatalogWithoutSteps` for a catalog from before steps or none; primary / secondary muscles come from `definition`); `routines()`, `routine(id)`; `routine_list()` → `RoutinesView` (every live routine as a `RoutineCard`: origin `Own` / `Professional` / `Saved { follows }`, current version, days, exercise count, prime movers, sessions and last day; `active`: the routine trained last in the last 28 days, the day planned for today's weekday (unless trained today) or else the day after the one last trained, and its week; each `DayHead` carries its `weekdays`, `RoutinesView::active_weekdays()` their union); `exercise_heads(ids)` (names and definitions of the exercises the editor shows); `live_session()` (the session being logged: started in the last 12 h, no end); `muscle(m)` → `MuscleDetail` (this week, last 8 weeks, exercises behind it); `library(filter)` (catalog and custom exercises by text, muscle, the default equipment, kind); `map(weeks)` (mean weekly volume over 1–13 weeks against the weekly ranges); `summary(session, day)` (volume added per muscle, tonnage, records as `RecordLine` with the record each beat, most notable first, end time); `previous_sets(exercise, session)`; `starter()` → `StarterView` (`Offer` with the plan from goal, level, habits and default equipment and the exercise names, `Created` with the saved routine's days and estimated minutes, `Dismissed` once the user deleted it, `NothingFits`; empty without a catalog or a goal; `docs/science/starter-routine.md`). `SessionCard.feeling` is how the session felt once answered | start / end / delete session, `start_routine_day(version, day)` (a session that follows that day: `session` then returns its `PlannedDay` with each item's targets, rest, superset group and sets done, `item_for(exercise)`, planned and done sets; the summary carries it), `set_feeling(session, Option<Feeling>)` (synced, history only), log / edit / delete set (tied to a routine item), create / save / rename / duplicate / delete routine, `save_routine_edit(routine, name, content)` (the editor: refuses content with `RoutineContent::problems`, creates a new routine or renames and saves the next version only when each changed), `create_starter(name, day_name)` (once per user: returns the routine already made) |
| `insights` | `suggestions()` → `SuggestionCard` (suggestion, explanation template and parameters, basis, inputs, proposed exercises: the "why?" sheet); `answered()` → `AnsweredCard` (the latest of each rule and subject answered in the last `ANSWERED_DAYS` = 56 days, newest first, with its answer, explanation, basis and inputs; a snooze still running is listed with its date, one that ended is open again; `Empty::NothingYet` without any) | `evaluate_week()`, `answer(id, Reply)` (accept, ignore, not applicable with reason, snooze until an instant, `SnoozeUntilDay(day)`: from midnight of that day on the user's clock; a time already past is refused) |
| `plan` | `plan(span)` → phases, events, current phase; `overview()` → `PlanOverview` (phases from 12 weeks back as `PhaseRow` with volume share, weeks and `PhaseTime`, events as `EventRow` with days until and past, `current`: the phase in force from the plan, an event's taper or trip, or ordinary training, with its week and weeks, `next`, `target`: the next high-priority event, `proposals`: upcoming events whose taper or trip the plan does not cover; empty without phases or events); `phase(id)`, `event(id)`; `calibrations(exercise)`; `calibration_week()` (the calibration phase in force: week, the tests from the followed routine, today's tests, `docs/science/calibration.md`); `calibration_test(exercise)` → today's attempts and test order; `today_focus()` → `TodayFocus`: `Calibration`, else `Reduced` (deload or taper with the next routine day's reduced sets), else `Professional` (the next day of a professional's routine, or one accepted and not started), else `Own` (the next day of the routine the user follows, their own or saved from a link), else `Normal`; each `DayPlan` carries `planned`, the weekdays its routine plans (the week strip's dashed days); `event_problems(event, today, new)` | add / update / delete phase, `save_event(id, event, phases)` (refused while `event_problems` finds one; adds the accepted phases with it), delete event, `propose(id, event, taper_days)` / `propose_toward(event)` (from today or after the phases already planned), `accept_proposal`, `skip_calibration`, `record_attempt(exercise, protocol, attempt)` (a set in the live session, one is started if needed, plus its calibration result), `finish_calibration` (ends the session when it only holds attempts), record calibration. `training::session` reduces a followed day's sets in a deload or taper week (`PlannedItem::full_sets` keeps the routine's) |
| `diet` | `day(date)` → meals, plan in force, adherence; `day_view(date)` → `DietDayView` (N1: logged meals and the plan's meals still to eat by time, each with foods, kcal, protein, the planned meal's outcome; totals against the day type's targets, quick logs counted with their estimate and marked `estimated`; the plan with `PlanOwner::Own` or `Professional { name }`; empty without meals and plan); `meal(id, day)`; `choice(food)` (what a food is now, with its portions); `search_foods(query)` → `FoodChoice` (own foods, saved meals, catalog, Open Food Facts products by name; portions, source); `recent_foods()` (last 60 days, most used first, last amount and portion, the food's portions as it is now); `barcode(code)` → `BarcodeLookup` (`Own`, `Product`, `NotFound`, `NoProducts` without a products file for the region, `Invalid`; a UPC-A and its EAN-13 spelling are the same product); `food_facts()` (country, license, attribution); `quick_guess(day, slot)` (quartiles of the own detailed meals of the slot, the planned meal's energy; `docs/science/nutrition-adherence.md`); `frequent_meals(slot)` (saved meals, then meals repeated twice or more, the slot's first); `plan_view()` → `PlanView` (N4: day types with targets and planned meals with foods, time and energy, today's day type, swap groups, the goal's cited guidance and protein for the latest weigh-in); `planned_energy(foods)` | log / edit / delete meal, `eat_planned(day, planned, at)` ("Lo comí": the planned foods with the nutrients known now), `save_meal(name, items)` (a saved meal is a recipe whose yield is the sum of its amounts), custom foods, nutrition plans, recipes |
| `imports` | `review(bytes)` → `ImportReview` (the app that wrote it by its header, `core::import::detect_source`; the preview read with the user's mass and distance units; each name with its sets and up to five `NamedExercise` candidates; the days and sets; the file kept by its SHA-256, `ImportFile::id`); not UTF-8, unreadable, too large or without a date / exercise column fail as `AppError::ImportFile` (`ImportUnreadable`, `ImportTooLarge`, `ImportUnknownFormat`); `ImportReview::suggested()` (each name's first candidate) | `commit(review, matches)` → `myos_store::ImportReport` (sessions with origin import; workouts starting when a session does are skipped as duplicates; the same file twice is `AlreadyImported`), `revert(batch)` |
| `body` (Yo) | `summary()` → `BodySummary` (latest of each measurement and side over a year, smoothed weight change over 30 days) | `record_all(measurements)` (a weigh-in with tape measurements; all checked before any is saved) |
| `body` | `weight()` → trend, outlook, goal; `measurements(kind, span)` | record / delete measurement, body goals |
| `wellbeing` | `check_in(day)` with availability; `check_in_history(days)` (earlier days with a check-in, newest first, today left out, each with its availability; `Empty::NothingYet` without any); `cycle_settings()` (also while tracking is off, to turn it on); `cycle()` (`Empty::NotEnabled` when the profile does not track it; `CycleView::fertile` = estimated ovulation and fertile window, shown with its `explanation` template as an estimate, never a contraception method; day logs of the last `CYCLE_LOG_DAYS` = 120 days for the calendar; `context`: contraception, regularity and life stage in force today); `cycle_day(day)` | check-in (save, delete), cycle settings and context, periods (`record_period`, `change_period(start, period)`: another first day replaces the period in one write, `delete_period`), day logs (`log_day`, `delete_cycle_day`), erase cycle data; the day status shared with professionals is republished after each change |
| `settings` | `view()` → profile, preferences, units, goal, equipment; `getting_started()` → `GettingStarted` (DB9's first steps: body = year of birth and height or a weigh-in in the last year, routine = any routine, health = the health store imported from (anchors kept), diet = a nutrition plan or a meal in the last year; `done()` out of four); `onboarding()` → next step (welcome, goal, training, starting point, equipment, body, connect); `adopt_account_onboarding()` finishes it for a signed-in account whose goal synced down (onboarded before on another device or before an erase; the onboarding screens call it whenever data changes); `habits()`, `starting_point()`; `ranges()` → `RangesView` (A6: the goal and level in force, every muscle's weekly range before any phase, the model's reference beside it, where it comes from — the model, the user or a professional by account — and its `RangeNote`s; `set_by_user()`, `professionals()`; empty without a goal); `toggle(DeviceToggle)` (`Haptics`, `RestAlarm`: device settings, not synced, on when absent); `panel_density()` → `PanelDensity` (`Comfortable` / `Compact`: DB7's "Densidad del panel", a device setting under `panel-density` with the codes `comfortable` / `compact`, comfortable when absent or unknown) | profile (checked: minimum age), preferences, goal, equipment, `pass_step`, `set_habits` (kinds trained, days per week; synced in the preferences, `TrainingHabits` from `myos_core::profile`; the setting older builds kept on the device moves there once at start), `set_starting_point` (a restart opens one two-week calibration phase), `set_range(muscle, range)` / `reset_range(muscle)` (the user's own range for the goal and level in force, replacing the reference and a professional's until reset), `reset_ranges()` (the user's ranges only; returns how many), `recalibrate()` (a two-week calibration phase from today unless one is in force; `false` then), `set_toggle(DeviceToggle, on)`, `set_panel_density(PanelDensity)` |
| `sharing` | `shares(routine)`, `load_uses` | `create` → link and QR payload (shown once), revoke, limit, `preview(link)` (no account), `redeem(link)` (follow mode keeps the token), `update_followed()` |
| `consent` | `load_links`, `load_audit`, `load_deliveries` (pending first) | `preview(invitation)` (a link, a token or the invitation's short code as typed), `accept(invitation, preview, choices)` (all or nothing; only what the preview asked for, cycle no wider than asked — the server checks the same; cycle is never part of `GrantChoice::everything()`), add grant, change cycle level, revoke, end link, accept delivery (routine — kept as a copy owned by the professional with the professional's name from the links, listed under "Asignadas" —, nutrition plan or periodization added here, then the server is told) or dismiss |
| `pro` | `load_clients` (alerts first, shared categories), `load_alerts`, `load_client(id)` → `ClientDetail` (with training shared also `grid`: `PlanGrid`, D3's "Plan vs. realizado" — the routine trained last, four ISO weeks Monday first of `DayMark` `Done` / `Partial` / `Missed` / `Planned` / `Rest`, sets done over planned on the planned days that passed; and `advice`: DP1's `ClientAdvice`, an exercise from the client's own suggestion ranking added to the lightest day of that routine for each deficit or imbalance of the week), `load_sent`; `routine_reach(sent, routine)` (DP2's "usada por N clientes": clients holding or waiting for it, those following) ; `invites::parse(bytes)` (D4's CSV: header or not, `,` `;` or tab, quotes, repeated addresses once, at most 50 rows) | profile, invite client (link, QR payload and the short code), `email_invites(rows, categories, cycle, org)` (the server mails link and code; addresses are never kept), withdraw invitation, `assign_routine(routine, clients, Delivery::Follow / Copy, start)` (one delivery per client, seen from the start of `start` on the professional's clock), `apply_advice(client, advice)` (the client's routine with the exercise added, as a delivery the client accepts), `compose_report(client, parts, period, comments)` → `myos_api::report::Report` (sections of `ReportPart` from the client's copy; a part whose category is not shared is refused) and `send_report`, send routine / plan / periodization / comment, withdraw delivery, private notes |
| `orgs` | `load_list`, `load(org)` → `OrgView` (members, sites, invitations and metrics for owners and admins, seat and client limits reached) | create, rename, sites, member role and site, remove or leave, invite, revoke invitation, join; `Permissions::of(role)` |
| `account` | `load_sessions`, `load_identities`, `load_server_export`; `summary()`; `App::account_id()` (the signed-in account, to leave an organization) | end session, link provider or address, unlink, `export_local(path, passphrase)`, `export_csv(categories, since, path)` (a `.zip` with a folder per category, `data_export::folder`, holding a CSV per table and the attached files; dated rows from `since` on, definitions whole; `CsvSummary` with tables, rows, files and size; an empty choice refused) and `history_start(categories)` (first logged day, `data_export::PERSONAL` in A9), schedule / cancel deletion (the date shows in `AccountView`), `publish_summary()` |
| `health` | `availability()` | `request_access()`, `import()`, `export_weights()` |
| `strava` | `load(slot)` → `StravaView` (the server's `StravaStatus` and what this device imported: last import, sessions); `imported()`, `linked_here()` | `connect()` (the server's client id, the browser through `SignInProvider::authorize` with `AuthorizeProvider::Strava`, the code to the server, then `import()`), `import()` (the server's feed after the device's cursor, `record_external_activity` with source Strava; deleted activities skipped), `disconnect()` (the server revokes the tokens; what was imported stays); imports also run when the app comes to the foreground on a device that imported before |
| `push` | `state()` → `PushState` (`SignedOut`, `Checking`, `ServerOff`, `Unsupported`, `NoDistributor`, `ActionRequired`, `PermissionNeeded`, `Registered`, `Failed`); `distributors()` | `refresh()` (on sign-in, the foreground, a language change, a preferences save; coalesced, one run at a time), `endpoint_changed()` (the distributor rotated it). A round asks the server's `PushConfig`, registers with the VAPID key and `PUT`s the session's target with the topics the synced switches allow (`NotificationKind::Professionals`, `ClientAlerts`) and the interface language; what was sent is kept hashed in the device setting `push-sent` (account, digest, time) and sent again only when it changes or after 12 h. Sign-out forgets it (the server drops the target with the session) |
| `reminders` | `view()` with the notification permission; `permission()` (also without reminders) | add / update / delete (each reschedules), `request_permission`, `reschedule()`: two weeks of the reminders that are on (when `NotificationKind::Reminders` is allowed) and of the weekly notices the preferences allow (`Topic::WeeklySuggestions` Monday 8:00, `Topic::WeeklySummary` Sunday 20:00, ids `weekly:<kind>:<second>`); with `Preferences::gym_mode` nothing fires in the first `GYM_QUIET_HOURS` (3) of a session being logged. Starting, ending or deleting a session reschedules |
| `catalog` | `state()` (`Empty::NoCatalog`), search exercises and foods, products; `sources()` (the catalog's `source` rows: name, license, attribution, url, version), `food_facts()` (the products file's license and attribution) | `update(…)` for the shell's installer |

## Professional reads

`pro::load_client` reads a client's granted rows page by page through
`GET /v1/pro/clients/{id}/rows` (audited) and applies them to an in-memory
SQLCipher database per client with the same payload spec and sync code as
the device's own data, so every read of the app works on the client's data
unchanged (body map, sessions, weight trend, check-ins, published cycle
status; under a *full* cycle grant also `cycle_forecast`, the next-period
forecast with the estimated fertile window, which a *limited* grant never
gets). The copy is refreshed incrementally; when the live grants change
(a category revoked, another `data_from`, another cycle level) it is
discarded and read again from scratch, so nothing outside the live grants
stays. It never touches disk and is forgotten with `forget_clients`.
Categories the client does not share are `None` in `ClientDetail`.

## Health import

Shaped after istmo-health (Health Connect, `HealthKit`): units in grams,
millimeters, basis points and Unix milliseconds; a change feed per kind
with an opaque anchor kept in the device settings.

| Record | Becomes | Dedupe |
|---|---|---|
| Workout (running, walking, hiking, cycling, rowing, elliptical, stairs, swimming) | a session with one cardio set of the catalog's exercise for that activity: duration, distance, average and max heart rate | platform id, and overlap with another platform's copy (`record_external_activity`) |
| Strength, HIIT, yoga and other workouts | skipped: they carry no sets | — |
| Body mass, body fat | measurements (source Health Connect / `HealthKit`) | same kind, instant and value |
| Sleep | the check-in of the wake-up day: time asleep (stages that are sleep, else the session) | a check-in that already has sleep |
| Menstrual period, flow | periods (source import, the record id as reference) and day logs; only while cycle tracking is on | same start day; a day log that already has flow |
| Records the app wrote, deletions | skipped (the user's log keeps its copy) | — |

An expired anchor reads the kind from the start; dedupe keeps that
idempotent. Weigh-ins entered by hand in the last 30 days are written back
with stable ids (`myos-weight-<id>`), so writing again replaces them.

## Reminders

Every change cancels the app's notifications and schedules the next 14
days of each enabled reminder on the user's clock (daily, weekdays, or a
number of days before the forecast period start). Without permission
nothing is scheduled.

## Tests

- `src/tests.rs` over `src/fakes.rs` (a fake of every platform trait and a
  fake server with token rotation, scripted sync failures and a small sync
  feed): sign-in and restore, cancel, mailed code, refresh rotation and
  retry, ended session, deleted account erase, account mismatch, sync
  rounds and the sync thread, logging and history, routine progress,
  consent and deliveries, followed shares, the professional's client copy
  and grant changes, health import with anchors and expiry, reminders,
  onboarding, offline reads, deletion and summary.
- `src/tests.rs` also covers the ranges screen (reference, the user's
  own, reset one and all), device toggles, the panel density (pinned codes), recalibration once, cycle
  settings while off and catalog sources without a catalog.
- `tests/e2e.rs` against the real server over a throwaway PostgreSQL
  cluster: Google sign-in with a signed ID token, logging and sync,
  invitation, consent, audited professional reads, a routine delivery,
  revocation, sign-out with erase.
