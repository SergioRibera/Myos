# Screens

`crates/ui` (`myos-ui`): every screen of the app on the use-case layer
(`myos-app`) and the kit (`myos-uikit`). The shell (`src/ui.rs`) feeds it
from istmo and launches the window; the screens never call the operating
system themselves.

## Structure

| Piece | File | What it does |
| --- | --- | --- |
| Launch | `src/launch.rs` | The window's root (`LaunchRoot`, with a `Launch` as root context). The shell starts the use cases on a background thread (`src/app.rs` `App::start`: the database and its key, the installed catalog, the derived caches) and the window draws at once: the lockup centered on the ground of the appearance the user chose last time (`UiPlatform::remember_theme`, kept in the device settings as `ui-theme`, since the preference itself is in the database), else the system's, a slim progress line whose lime segment travels along its track (breathing in place under reduced motion) and "Getting your data ready", which fades in only when the start takes about a second. When the shell hands over the started app (`Starter::ready` with a `ShellInit` made on the UI thread) the screens replace it; no screen exists before, so none reads the database before it is open. A start that ends without the app (the thread panicked) says "Myos couldn't start" and that nothing was deleted. A newer bundled catalog is copied after the screens show and swapped in when ready (screens re-read). `tests/launch.rs`. |
| Root | `src/root.rs` | Provides the environment (istmo theme preference, safe area, keyboard), the appearance (the user's `Preferences::theme` over the system's), the data revision, the navigation; follows the shell's feeds (environment, links, system back) and the language; picks onboarding (with the sign-in sheet over it when a step opened it) or the app, or, when the database did not open (secret store locked or unreachable), one screen in its place: "Your data can't be opened on this device", the reason, "Nothing was deleted" and Try again (`App::reopen_database` on a worker thread; a failed retry says it is still locked). Back (`go_back`, the system back and Escape) goes innermost first: an open overlay (kit `Overlays`, tracked from the root: the system back dismisses it, Escape is answered by the innermost overlay alone and never also navigates), then a place of its own registered with `back::use_back` (the professional panel: the library or editor opened from it, else the page's parent (`Page::parent`), else the system's back, never the personal stack under it; onboarding: the previous step), then the navigation (sheet, stack), then the system's own back. The system back is enabled while any of them can take it. |
| Navigation | `src/nav.rs` | Four tab roots (Hoy, Mapa, Progreso, Yo), one back stack per tab (the routines, the plan and the diet open on Yo's stack, `open_routines` / `open_plan` / `open_diet`), the meal being logged (`MealDraft`: back, Escape or the tab root ask before foods, amounts, plate, protein, time or slot not saved yet are lost; never written down), one sheet at a time, the live session's planned exercises, the routine editor's draft (kept while exercises are picked; back, Escape or the tab root ask before unsaved changes are lost). `Nav::encode` / `decode` keep it across a process restart (the shell stores it in the device settings), the routine editor's draft with its unsaved changes included (the stored routine encoding in hex, a damaged line dropped alone); share tokens are never written down. Links (`myos://` and the public `https` host) open on Hoy. |
| Context | `src/context.rs` | `Shell` (use cases, device services, public links), `use_data` (a read that re-runs when local data changes), `use_observable` (a use-case observable as state). |
| Device services | `src/platform.rs` | `UiPlatform`: haptics (set logged, stepper steps and limits, sign-in), system back on/off and the default back, the rest timer's notification, the saved navigation, the camera scanner (`can_scan`, `scan(ScanKind, prompt)` → `ScanOutcome`: code, cancelled, unavailable, permission denied, failed; istmo-barcode-scanner on Android and iOS, none on desktop). `Recorder` records calls for tests and plays queued scan outcomes (`queue_scan`, `without_scanner`). |
| Shortcuts | `src/shortcuts.rs` | The sidebar's destinations in order (`Place`: icon, name, number key, how to open it, shared by the sidebar, the rail, the tab bar, the keys and the search) and the keys (`Shortcut::of`): `1`–`9` the destinations, `N` Registrar, `⌘K` / `Ctrl+K` the search, `⌘,` / `Ctrl+,` the settings, with the command key of the keyboard (`ShortcutKeys` in the environment, from istmo's `DeviceInfo` OS). `Main` acts on them unless a text field is typed in (kit `use_text_entry`), a sheet or a question is open, or the screen takes the whole window. |
| Formatting | `src/format.rs` | Numbers, loads in the user's unit, dates, durations, muscle / equipment / level / kind names through istmo-i18n. |
| Messages | `src/messages.rs`, `locales/{en,es}/{myos,screens}.ftl` | Use-case errors, empty states, notices; every screen string. The build refuses a language missing a message; `tests/catalog.rs` checks every id the sources use exists in every language. |

Actions the user starts never fail silently: `common::report` logs, plays
the warning haptic and shows the reason in the nearest toast host (the app
and onboarding each have one); work on a worker thread (the health import)
goes through `common::in_background`, which brings a failure back to the UI
thread's toast. A success haptic only follows a success.

Widths follow `docs/ui/responsive.md`: the floating tab bar under 600 px,
the rail to 1023 px, the sidebar (with the sync status in its footer)
from 1024 px. Pages keep a 760 px reading column on tablets and desktops;
Hoy on desktop is the two-column DB1 grid. At text scales above 130 %
side-by-side card content stacks. The live session and its summary take the
whole window (no tab bar, rail or sidebar).

## Map: screen → Penpot board → states

Penpot file "Myos - Workout": mobile boards on `01 · Mobile (B2C)`,
desktop on `02 · Desktop` / `02b · Desktop (vistas)`. Every state renders
in Oscuro and Claro at compact, medium and expanded widths and on the
phone at 200 % text (`tests/screens.rs`).

| Screen | Route / sheet | Boards | States |
| --- | --- | --- | --- |
| Bienvenida | onboarding `Welcome` | O1, DB8 | ready; sign-in sheet over it ("Ya tengo cuenta"). Expanded (DB8, every onboarding step): the brand panel on the left (logo, the body map, "Mira qué músculos estás trabajando.", works offline) and the step on the right ("PASO 1 DE 6", title, options, Continuar inline, "Enter para continuar · Esc para volver" under it) |
| Objetivo | `Goal` | O2 | nothing chosen (continue disabled), chosen; options in Penpot's order with strength and endurance beside their closest goal; Recomposición chosen shows its energy and protein guidance (estimates, `myos_core::guidance`) |
| Qué entrenas | `Training` | O3 | kinds, days per week (kit `NumberPicker`, Penpot's 56 px track with 48 px circles), level; continue needs a kind and a level; kinds and days saved in the synced preferences (another device's answer shows here) |
| Punto de partida | `StartingPoint` | O3b | chosen; calibration note (and the injury note) when it calibrates — a restart adds a two-week calibration phase |
| Equipo | `Equipment` | O4 | pieces chosen or "sin equipo"; saved as the default equipment profile |
| Tu cuerpo | `Body` | O5 | optional (skip); year refused under 16 with the field's error |
| Conectar | `Connect` | O6 | health: missing ("Instalar"), needs an update ("Actualizar"), both open the store's page; not on this device; "Conectar", connecting, connected, nothing allowed ("Reintentar" and "Abrir Health Connect"), failed (the reason, "Reintentar"); reminders: the morning check-in at 8:00, asking for the permission on "Permitir", on, refused; Strava (the row with "Conectar", "Conectado", needs the account when signed out, not offered by the server) and, once linked, "IMPORTANDO DE STRAVA · 38 actividades · últimos 90 días" with its bar (the server's first read, then what this device imported); notifications asked, granted; each explained before the system asks; failures as banners |
| Hoy | tab root | M1, DB1, DB9, P3, P5, P6 | leads with the plan, in this order (`plan().today_focus()`, deterministic): a calibration phase in force (P3: "Calibración · semana 1 de 2", the strength and bodyweight test counts, today's tests from the followed routine or the first listed, "Empezar test" opens P4, "Saltar calibración" ends the phase yesterday; without a routine "Elige qué medir" opens the library to pick one; all of today's done), else a deload or taper week (P5: from a plan phase or an event's taper window; the volume share and its bar, the next routine day with today's sets "2 × 6–8 (antes 4)", "¿Cómo amaneciste hoy?" with the day's check-in, the main button starts that day with the reduced sets), else the next day of a professional's routine (P6: the routine being followed when it came from a professional, or one accepted and not started; the professional's name kept when the routine was accepted, else "De tu profesional"; 32 px thumbnails, the suggestion under it, "Empezar Día B · Tirón", no starter card next to it), else the next day of the routine the user follows (their own or one saved from a link: P6's card without the professional's chip, "TU RUTINA · …", "Empezar Día B · Tirón"; a day planned for today's weekday comes next unless it was trained today), else the ordinary screen. The map card gives way to the plan's cards in P3 and P5 (and the suggestion too) and to the day's card in P6 and with a followed routine. The week strip draws the days the followed routine plans from today on as dashed rings (kit `DayState::Planned`), trained days full, the rest a dot. Ordinary: ready (week strip, muscle week with goal ring and legend, suggestion, start or resume session); first day (E1: empty map, import when the health store is available; the "Para empezar" card with the starter routine's split, level, ≈ minutes, exercises per session and equipment, opening its preview; once saved, "Tu rutina" and the main button starts its day 1 with the day's exercises planned; a banner when nothing in the catalog fits the equipment; no card without a goal or a catalog, or after the user deleted it); notices (no catalog, no goal); failed. Below the suggestion (phones) or beside it (DB1), the day's check-in card (not on the first day; P5 carries its own; once answered it says so and offers the morning reminder at 8:00, "Recordármelo" asking for the permission, "Ahora no" for good); more than one open suggestion adds "Ver las N sugerencias" (M6). DB1 shows today's eating (the diet card) under the map. DB9 (expanded, first day): the empty map at full height with the health import where available, the plan's lead (P3) or the starter routine, and "Para sacarle provecho" (body, a routine, the health store, the diet; each checked once done, "1 de 4"; each row opens where it is done) |
| Rutina para empezar | `Sheet::Starter` | E1 (follows "Para empezar") | offer: days with their exercises, sets × reps and rest, slots nothing fits for (named), assumed three days, estimate note, Crear rutina (a failed save as a banner); created: the saved days and Empezar día 1; nothing to show (`docs/science/starter-routine.md`) |
| Registrar | `Sheet::Register` | M2 | kinds (kit `KindTile`, 102 px at 100 %, two a row; one a row above 130 % text; each opens the live session and the library for that kind), the "Comida" chip (a new meal in the user's logging mode: N3 / N2, on desktop DB4's card) and the "Peso y medidas" chip (the weigh-in sheet), recent sessions with repeat, import from the health store when available |
| ¿Por qué? | `Sheet::Why` | S1 | explanation, logged volume (estimated part), range, the goal's energy and protein guidance when it has one (Recomposición), basis, confidence, dismiss reasons (injury, trained elsewhere, not my goal, another reason); an answered suggestion shows "Tu respuesta" instead of the reasons; gone (answered past the history or deleted elsewhere). Opens from Hoy's card, M6's cards and its answered list, MD1's card and D1's list |
| Más tarde | `Sheet::Snooze(id)` | (follows M6) | tomorrow, in three days, in a week (each with its date), a day from the kit calendar (from tomorrow); it comes back at midnight of that day on the user's clock; answered elsewhere |
| No aplica | `Sheet::NotApplicable(id)` | (follows M6) | the four reasons, or none; answered elsewhere |
| Mapa | tab root | M5, D1 | week / month / three months; single view with "Girar"; deficits chip; legend; ranges; empty period (E2); failed. Expanded (D1): title with the period's days, the period control and "Registrar sesión"; both figures with the vertical legend (sin trabajo, bajo, medio, en rango, exceso, déficit), a muscle opens MD1; "Qué te falta" with the alert count, the first three open suggestions (each opens S1) or nothing missing, and M6; "Series por semana" (push, pull and legs stacked for eight weeks with their legend) above the weekly ranges; the latest sessions; the pointer over a muscle shows its popover (name, sets against the range, a track, what is left) |
| Qué te falta | `Route::Missing` | M6 | tabs Abiertas · N / Respondidas. Open: "N sugerencias para tu semana · tú decides", each card (keyed by suggestion) with its kind, title, explanation, exercises, "¿Por qué esto?" and "Lo hago" side by side (stacked above 130 % text), then Más tarde (sheet), Ahora no, No aplica (sheet), exercises for its muscle; everything answered (to the history); nothing to compare (E3); failed. Answered: the last 56 days with the answer ("Lo harás · mié 18 nov", "Ahora no", "Vuelve el jue 19 nov", "No aplica · lesión"), each opening S1; empty; failed |
| Detalle de músculo | `Route::Muscle` | MD1 | this week against the range (deficit only once the week is over), estimated part, left / right, the muscle's open suggestion (as on Hoy: add, why, not now), last eight weeks, exercises behind it; failed |
| Rutinas | `Route::Routines` (Yo's "Rutinas" chip, the rail and sidebar, R6's "Ver mis rutinas") | R1, DB2 | tabs Mías / Asignadas / Guardadas (own, a professional's accepted routines, saved from a link); the active routine (trained last in four weeks: its week, its days with the next one chosen, "Empezar B · Tirón", or "Volver a la sesión" while one is logged); rows with the routine's prime movers on a small body map, where it came from and its days; routines a professional sent waiting for an answer (signed in: loading, offline, failed, add / dismiss); Agregar (desde cero, desde enlace o QR, para empezar while the starter routine is offered); empty (what a routine is, create, the starter routine); failed. On medium and expanded widths DB2: list, the editor of the chosen routine and the exercises pane, asking before unsaved changes are left for another routine |
| Acciones de rutina | `Sheet::RoutineActions` | (follows R1) | start any day, edit, duplicate, rename (inline field, name refused empty), share, delete (confirm dialog) |
| Abrir enlace | `Sheet::RoutineLink` | (follows R1 "Desde enlace o QR") | "Escanear QR" on phones (istmo-barcode-scanner; the code is routed like a pasted link and opens R6; camera refused, no scanner, failed as banners), paste a link (public or `myos://`, or a bare token): opens R6; refused with the field's error; on desktop the note that a phone's camera opens the link |
| Editor de rutina | `Route::RoutineEditor` | R2, DB2 | name (inline error; on DB2 the title itself, renamed in place), day chips ("B · Tirón", "+ Día"), the day's name and its sheet, the weekdays the day is planned for (seven chips, Monday first; none means the days follow in order), exercise rows (drag handle, prime movers, sets × reps · RPE / RIR · rest), supersets (accent bar, "Superserie" between), add exercise (R3 pick mode; on desktop the exercises pane), the day's progression in words, the estimated impact per muscle (≈ estimate); problems shown in place after a refused save (no name, no days, empty day, long names / notes); saving makes the next version (rename alone keeps it); back, Escape or the tab with unsaved changes asks "¿Descartar los cambios?" |
| Ejercicio en la rutina | `Sheet::RoutineItem` | (follows R2) | sets, reps from / up to, rest (none or 15 s steps), effort target (none, RIR 0–4, RPE 6–10), progression (none, double, load, effort), note (inline error when long), move up / down (out of and past supersets), superset with the next / split, remove |
| Día de la rutina | `Sheet::RoutineDay` | (follows R2) | name (inline error when long), remove the day |
| Compartir rutina | `Route::RoutineShare` | R5 | sign-in required (signed out); what they get (copy or follow) and the loads switch; offline banner (the link works once synced); created: the QR code, the link shown once with Copiar (istmo-clipboard) and Compartir enlace (istmo-share's sheet), create another; links made before with active / turned off / expired, uses (loading, offline, failed, read), a limit (none, 1, 5, 20) and turning one off (confirm); failed creation as a banner |
| Sesión en vivo | `Route::Live` | M3, R7 | following a routine day: the day's name as the title, its items in order (with the sets done, it resumes at the first item with sets left), "Objetivo: 4 × 6–8 · RPE 8 · 2 min" and the item's note (in a deload or taper week the reduced sets with the routine's own, "2 × 6–8 · RPE 8 · 2 min (antes 4)"), the planned sets still to do as pending rows, sets tied to the item, the rest timer starting at the item's rest; strength (steppers, sides, RIR / RPE, superset), cardio and swimming (time, distance, stroke), set rows (previous session, edit, delete), rest timer with its notification, offline pill, finish dialog; no exercise yet; no session (finished elsewhere) |
| Biblioteca | `Route::Library` | R3, E6 | browse, for a muscle, pick for the session (multi-select, add N), pick the exercise to test in a calibration phase (strength first, a row opens P4); filters (muscle, my equipment, kind); no match (E6); no catalog |
| Ficha de ejercicio | `Route::Exercise` | R4 (Cómo se hace), DB3 (expanded: title with the muscles, equipment and level, the main action; the body map and the steps on the left; the muscles with role and share of a set and what it needs, then the history with the 1RM, chart, records and variants on the right) | tabs Cómo se hace / Músculos / Tu historial (stacked one a row above 150 % text); how: numbered steps in the interface language, steps only in English (note above them), no steps for the exercise, catalog from before steps (they come with an update), unknown exercise; the source line says when the steps are translated by Myos; muscles on the body map, kind / equipment / level, your history (1RM, chart, records), variants for your equipment; never done; gone |
| Agregar a rutina | `Sheet::AddToRoutine(exercise)` | DB3 ("Agregar a rutina") | the days of the user's own routines and saved copies, each adding the exercise at the day's end (3 × 8–12, 90 s) as the next version with a toast; none (a new routine holding it, in the editor); failed read |
| Técnica | `Sheet::Technique` | R7 | opened by "Cómo" on the live session: body map, steps as dotted lines (same states as R4), your last time, Cambiar (variants for your equipment in place of the steps; the chosen one takes a planned exercise's place, or comes next after one with sets) and Ver ficha (R4); unknown exercise (no body map) |
| Resumen | `Route::Summary` | M4 | muscles it added with status, duration / sets / tonnage, the routine day it followed with its planned sets done ("B · Tirón · 10 de 12 series"), the most notable record highlighted as in Penpot ("Nuevo récord": an improvement before a first record, loads before reps and session volume; value with its reps, "+5 kg vs." the record it beat) above the feeling, the other records listed after it so the feeling stays on a 390 × 844 phone's first screen, "¿Cómo te sentiste?" (Liviano / Bien / Duro / Al límite: saved on press, the same answer again clears it; unanswered, answered; a failed save as a toast) |
| Progreso | tab root | M7, DB5 | exercise chips, estimated 1RM and chart, records, latest sessions; no history (E4). Expanded (DB5): "Fuerza, cuerpo y récords"; the exercises with their best 1RM and the change over the window, the chosen one outlined; its trend card (1RM, the change pill, 8 sem / 6 meses / Todo, the chart over the window or a note when it holds fewer than two estimates); its records beside the body card (Yo's); the latest sessions |
| Historial | `Route::History` | (follows M7) | by week, each session with how it felt once answered; empty |
| Sesión | `Route::Session` | (follows M3) | how it felt (answer or change it later, same scale as M4), sets by exercise, edit sheet (steppers, effort, delete), delete session dialog; gone |
| Yo | tab root | M8, E5 | the gear opens Ajustes; the "Mi plan", "Rutinas" and "Alimentación" chips under the title; the body card (weight with the smoothed change over 30 days and the trend as a sparkline after three weigh-ins, else "Pesar"; % grasa, cintura and the goal; opens N5); the diet card ("Dieta de hoy": energy against the day type's target, "≈" with quick logs, protein / carbs / fat rings, + logs a meal, opens N1) or, with nothing logged and no plan, E5's two ways to log (Rápido / Detallado, kept as the default mode); account (sign in / sync status), shared with (E5: "Tengo un código" and the professionals) |
| Cuenta | `Sheet::SignIn` | — | providers offered by the device (Google only with the build's Google client ids; Sign in with Apple on iOS, elsewhere only with `MYOS_APPLE_SERVICES_ID`; with none of them the mailed code alone), mailed code (send; the code screen keeps the address in `AuthState::CodeSent { email }`, says where the code went, sends it again, "Use another email" goes back; reopening the sheet keeps it), progress, failure, another account's data ("Sign out and keep the data", "Export a copy first" (the encrypted copy opens in the sheet itself: settings are out of reach while signing in during onboarding), "Erase and continue" behind a destructive confirmation that counts the changes never synced), signed in |
| Pesaje | `Sheet::WeighIn` | (M2 "Peso y medidas") | weight stepper in the user's unit; measurement chips (% grasa, cintura, cadera, pecho, cuello, brazo, antebrazo, muslo, pantorrilla) each adding its stepper in cm or in (body fat in %), arm / forearm / thigh / calf with left / right, starting from the last value; saved together (`body().record_all`); save failure |
| Mi plan | `Route::Plan` (Yo's "Mi plan" chip, the rail and sidebar) | P1, DB6 | the "Ahora" card (the phase in force from the plan, an event's taper or a trip, or ordinary training; "Acumulación · semana 3 de 4", volume share and intensity in words, how far the phase went); the timeline of phases and events by day (milestone circles on a line measured to each block, past ones checked and dimmed, the current outlined; a phase opens its sheet, an event opens P2); open proposals for upcoming events whose taper or trip is not planned (Aceptar adds the phases, Ajustar opens the event, ¿Por qué? the taper sheet); no events ahead; rows from a newer app (banner); empty plan (what a plan is, add an event or a phase); failed; the effort note. Expanded (DB6): title with the event it builds toward and "Agregar evento", the timeline as bars per week with the planned volume as dashed steps and today's line, the "Ahora" facts (volume, intensity, map ranges, alerts) with the next phase, the events with the proposals |
| Opciones del plan | `Sheet::PlanActions` | (follows P1's gear) | add a phase, add an event, skip the calibration while one is in force |
| Fase | `Sheet::Phase` | (follows P1) | new or saved phase: kind chips, from / to with the kit calendar, its length, volume 50–150 % (5 % steps), the kind's explanation; ends before it starts (inline, save off); delete with a confirm; gone |
| Puesta a punto: ¿por qué? | `Sheet::TaperWhy` | (follows P2, DB6) | the taper windows from the ranges (14 / 7 days), trips at maintenance, the source (Bosquet et al. 2007) |
| Evento | `Route::Event` | P2 | new or saved: name (falls back to the kind's name; too long inline), kind chips (Pelea, Carrera, Competencia de fuerza, Partido, Prueba, Viaje / vacaciones, Otro), date with "en 9 semanas" and the kit calendar (a new event cannot be in the past), a trip's last day and its days, priority (Principal, Secundario, Sin cambios; not for trips), the proposal before it (the taper and the phases from today or after the ones planned, "Ajustar semanas" 1–3, "Agregar estas fases a mi plan" on by default) or a note when the plan already reaches the date; errors after a refused save (in the past, ends before it starts, trip longer than 60 days); delete with a confirm; gone |
| Test de calibración | `Route::Calibration` (no tab bar) | P4 | "Test de fuerza" / "Test con tu peso" and "1 de 4", the exercise, the protocol (10 reps leaving 2 in reserve), "Cómo se hace" (R7 sheet), today's attempts with how each went ("Muy fácil (podías 14+)"), the next attempt (load and reps steppers in the user's unit, starting from the last attempt's next load or the best 1RM), "¿Cuántas más podrías haber hecho?" (kit `ScaleSelector` 0–4+), save attempt, the estimate ("20 kg · 1RM ≈ 28 kg", "≈ estimado", a hint when too easy or at the limit), next exercise / finish (ends the session when it only holds attempts), skip this exercise; unknown exercise |
| ¿Cómo amaneciste hoy? | `Sheet::CheckIn(day)` (Hoy's card, P5's card, the earlier days) | (follows P5) | energy, the night's sleep (30-minute steps from 7 h, cleared below zero), how you slept, mood, stress and muscle soreness on kit `ScaleSelector`s (the same answer again clears it), a note (inline error past 500 characters); every answer optional; not yet; done (answers kept, the day's capacity with its reasons and the note that a lighter day is never a deficit, "Borrar este día" with a confirm); imported sleep from the health store (banner, the night editable); an earlier day ("¿Cómo amaneciste? · ayer"); failed. Saving with nothing answered clears the day |
| Cómo estuviste | `Route::CheckIns` (Hoy's "Días anteriores") | — (follows P5's line) | today's card, the last 30 days with what was answered, an icon for imported sleep and the capacity pill (Día normal / Día más liviano / Día para ir suave), each opening its sheet; no earlier days; failed |
| Alimentación | `Route::Diet(day)` (Yo's chip and cards, the sidebar) | N1, DB4 | the day (‹ day ›, the calendar sheet, no future days): the ring of energy against the day type's target (training day when a session was logged, else rest day) and protein / carbs / fat bars, "≈" when quick logs or foods without a value count; the plan chip ("Plan de Ana López · nutricionista", "Tu plan") opening N4; logged meals by time with their foods and "· del plan" / "· intercambio permitido" / "· cambiaste el plan" and a check or swap mark (a meal opens N2 / N3 to edit it); planned meals not eaten yet, outlined, with "Lo comí" (logs the planned foods as known now) or opening the editor prefilled; "Registrar otra comida"; meals from a newer app (banner); no plan (banner to N4); empty day (E5's two ways to log and the plan card); failed; the projection row (N5). Expanded (DB4): title with the plan, goal and energy, "Registrar comida", the day on the left, on the right the meal being logged (the next planned meal or a new one, the same editor inline), the plan's day types ("Plan de la semana") and "Si sigues así" (N5's band) |
| Día | `Sheet::DietDay` | (N1's calendar) | kit `DatePicker` up to today |
| Registrar comida / Registro rápido | `Route::Meal` (no tab bar; DB4's card) | N2, N3 | title (the planned meal, the slot or "Comida"), "Listo"; back with something not saved asks "¿Descartar esta comida?" (Descartar / Seguir registrando); "Merienda · 17:00" chip (meal time sheet); Rápido / Detallado (the choice becomes the default mode). Rápido (N3): plate size tiles (Liviano / Normal / Abundante), "≈ 450 kcal" from the user's detailed meals of the slot or the plan's meal (or "todavía sin estimación"), protein (Poca / Media / Mucha, asked for on save), the tip, "Frecuentes" (saved meals, then meals repeated twice; + logs one at once). Detallado (N2): food search (own foods, saved meals, the catalog, Open Food Facts by name), the scan button (the barcode sheet; on desktop it types the code), no match (create the food), the meal's foods, the portion card (portion or grams, − / +, energy and P / C / G), "Esta comida" with the plan's energy, "Guardar como comida frecuente", recent foods with their last amount, the Open Food Facts attribution when a product shows; nothing added (inline); editing: delete with a confirm |
| Hora de la comida | `Sheet::MealTime` | (follows N2 / N3) | kit `TimePicker`, which meal (slot chips) |
| Código de barras | `Sheet::Barcode` | (follows N2) | "Escanear código" (phones) or the no-scanner note (desktop), the code field (8 to 14 digits, inline error), "Buscar"; found (product with brand and energy per 100 g, "Agregar a la comida", ODbL attribution), one of the user's foods, not found (create it), no products for the region (create it), camera refused, no scanner, scanner failed; opens tall |
| Crear alimento | `Sheet::CustomFood(barcode)` | (follows N2) | name and energy per 100 g required (inline), brand, barcode (prefilled from a scan, checked), protein / carbs / fat per 100 g, one household portion; saved as the user's food and added to the meal |
| Plan nutricional | `Route::NutritionPlan` | N4 | who wrote it (avatar, "Plan de … · nutricionista" or "Tu plan", goal · energy · protein), weekday pills with a week schedule ("MARTES · DÍA DE ENTRENO", a free day), else day type pills (Día de entreno / Día de descanso with "2,4k"; today's first), "HOY · DÍA DE DESCANSO", the day type's targets, planned meals with time, foods and energy, the swap note naming the professional and the swap groups, the goal's cited guidance with protein for the last weigh-in (Recomposición, `myos_core::guidance`), the note that only the professional changes it; own plan: edit; no plan (create mine, a professional's plan shows here); failed |
| Mi plan nutricional | `Route::NutritionPlanEditor` | (follows N4) | name (inline error), one plan every day or training and rest, "Por día de la semana" (each weekday a day type or "Día libre"), each day type's targets (whole numbers, inline error), meals with time (15-minute steps), slot and foods (search inline, grams in 10 g steps), add / remove meals and foods, delete the plan (confirm) |
| Proyección | `Route::Projection` | N5 | "SI SIGUES ASÍ": the band 8 weeks ahead and its date, the chart (12 weeks of trend by week and the dashed band ahead, "hoy"), the energy balance behind it, the goal card (target and date, when it is reached with its earliest and latest days, reached, stalled, wrong direction, out of reach, after the chosen day; set / change), "Lo que vemos en tus datos" (intake and expenditure from fully logged days or how to get them, the pace against the goal's guidance, confidence), the disclaimer; not enough weigh-ins (how many and over how many days, progress, Pesar), stale, no weigh-ins, failed |
| Peso objetivo | `Sheet::WeightGoal` | (follows N5) | target in the user's unit, by a date (calendar), remove |
| Ajustes | `Route::Settings(None)` (Yo's gear, the sidebar's "Ajustes") | M9, DB7 | groups Cuenta / General / Entrenamiento / Conexiones y datos / Acerca de, each row with its value (theme, language, "kg · km", reminders on, goal, profiles, by goal or custom, cycle on / off for a female profile only, health availability, deletion date when scheduled), destructive "Borrar cuenta y datos", the footer "Myos 0.1.0 · Sincronizado hace 2 min" (or local only, or the sync phase); failed read. Medium and expanded (DB7): the title, the index beside the chosen section (Apariencia when none), a row replaces the section in place |
| Cuenta | `Route::Settings(Some(Account))` | (follows M9) | signed in: sync (status, last sync, changes waiting, "Sincronizar ahora", update required, sign in again), the deletion date when scheduled, ways to sign in (remove with a confirm, never the last; add Google / Apple where the device signs in natively; add an email address with a mailed code; each of these and asking for deletion open "Confirm it's you" (`screens/reauth.rs`: only the account's own ways to sign in, read from the server: an address and its mailed code first, with "Send another code" and "Use another address" once sent, then the device's Google / Apple methods, native or in the browser; when none of the account's ways works on this device a banner names them and says to confirm on a device that has one) when the server asks for a fresh confirmation, then the change runs again), devices (this one marked, sign another out), sign out here or everywhere with "also delete this device's data" (read when confirmed; a last sync round runs first, and changes still off the server open "Delete changes that aren't synced?" with their counts, "Export a copy first" and "Delete anyway"); signed out, session ended or account deleted: sign in, and delete this device's data (confirm); server reads loading, offline (with the last answer or nothing), failed, sign-in required |
| Apariencia | `Route::Settings(Some(Appearance))` | A1, DB7 | the three theme cards and what the choice means, text size and reduce motion from the system (with their current value), vibration on this device; with a mouse on a wide window, "Densidad del panel" with the density in force (its sheet: Cómoda / Compacta, checked), "Atajos de teclado · Ver lista" (its sheet) and the board's line under the details ("Atajos: 1 – 9 secciones · N registrar · Ctrl+K buscar · Ctrl+, ajustes", ⌘ on Apple keyboards) |
| Atajos de teclado | `Sheet::Shortcuts` | DB7 | every shortcut with its keys in kit `KeyCap`s: anywhere (1 – 9, N, ⌘K / Ctrl+K, ⌘, / Ctrl+,, Esc) and in the search (↑ ↓, Enter) |
| Buscar | `Sheet::Search` (⌘K / Ctrl+K) | (follows DB7's "⌘K buscar") | the field takes the focus; nothing typed: the destinations with their number keys; typed: screens (destinations and settings sections by name, accents aside), exercises (the library's search) and the user's routines, five each, in groups; the chosen row outlined, ↑ ↓ move it, Enter or a click opens it (an exercise's R4 / DB3, a routine beside the list on DB2 or its actions on phones, a section of the settings); nothing found |
| Idioma y región | `Route::Settings(Some(Language))` | (follows M9) | follow the system or English / Español (`Preferences::locale`, synced; the interface switches at once through istmo-i18n, catalog names follow); "Primer día de la semana": the region's (named, from istmo-i18n's formats), Monday, Sunday or Saturday (`Preferences::week_start`, synced), with what follows it. The week strip, the map and its weekly chart, the history's week headers, the plan's timeline, the routine editor's weekday chips, the nutrition plan's weekday pills and schedule, every calendar (kit `DatePicker` / `CycleCalendar` `first_day`), the weekly notices (A3: "Domingo a las 8:00" / "Sábado a las 20:00") and, in the panel, the client's grid and plans follow it; a client's grid runs the client's own week (their summary's `week_first_day`) |
| Unidades | `Route::Settings(Some(Units))` | A2 | weight kg / lb, distance km / mi, measurements cm / in, energy kcal / kJ, swimming m / yd, effort RIR / RPE (stacked above 130 % text); the note that history is kept metric; unreadable settings |
| Notificaciones | `Route::Settings(Some(Notifications))` | A3 | permission not asked (allow), granted, denied, unsupported; "Mensajes" with its switches and the push status (`screens/push.rs`, every state in `tests/push.rs`); the morning check-in suggested at 8:00 while there is none, the question about a session left unanswered (on by default, an hour after it ends, 9:00 the next day when that is at night), reminders with their schedule ("Mar, Jue, Sáb · 18:30", paused), edit and switch each, add one; nothing yet; "Avisos de la semana": the week's suggestions (lunes a las 8:00) and the weekly summary (domingo a las 20:00), synced switches; "Durante la sesión": gym mode (during a session only the rest timer sounds) and the rest alarm of this device |
| Recordatorio | `Sheet::Reminder(id)` | (follows A3) | new: what (train, check-in, meals, weigh-in, before the period for tracked cycles); every day or some days (at least one, inline), days before the period (0–14), the time; saved: edit, delete with a confirm |
| Objetivo y nivel | `Route::Settings(Some(Goal))` | A4 | the goal (O2's options, Recomposición's guidance), level, the note that ranges change from today, what is trained and days per week (synced habits), "Volver a calibrar" (started or already running) |
| Tu cuerpo | `Route::Settings(Some(Body))` | (follows A4) | year of birth (refused under 16, inline), height in the user's length unit (inline error), sex (the cycle settings follow it), saved |
| Equipo | `Route::Settings(Some(Equipment))` | A5 | profiles with their pieces and "Predeterminado", "Nuevo" in the bar, the chosen one edited below: name (rename, inline error), pieces, "Mancuernas hasta 24 kg" steppers for dumbbells, barbell and kettlebell (no limit), use by default, delete with a confirm (not the only one); none yet |
| Nuevo perfil de equipo | `Sheet::NewEquipment` | (follows A5) | name, refused empty or long |
| Rangos de volumen | `Route::Settings(Some(Ranges))` | A6 | Según objetivo / Personalizado (going back asks, the user's ranges only), the professionals who adjusted ranges (by name when the links say), every muscle with its range and track, "Tú" / the professional's chip, the estimate note and what a set equivalent is, the sources (expandable, the model's version); no goal; failed |
| Rango de un músculo | `Sheet::Range(muscle)` | (follows A6) | the reference for the goal and level (estimate), minimum / target / upper in half sets kept in order, the range's notes, save, back to the reference |
| Ciclo (ajustes) | `Route::Settings(Some(Cycle))` | (follows M9) | female profile only (else what turns it on, to Tu cuerpo): tracking on / off, usual cycle and period lengths, adjust the day's training, "Ver mi ciclo" (`Route::Cycle`), the privacy note, delete every cycle record with a confirm |
| Ciclo | `Route::Cycle` | — (follows S1 / A-series line) | today ("Día 16 de tu ciclo", "Día 2 · menstruación", days past the window in neutral words) with "Empezó la menstruación hoy" / "Terminó la menstruación hoy" / "Ver la menstruación" and "Registrar hoy"; the kit `CycleCalendar` (logged periods filled, the expected period dashed, the estimated fertile window tinted and ovulation dashed, logged days dotted, a past day opens its log) with its legend; the next period's window as an estimate with what it rests on and its confidence (low under three cycles, seeded from the usual length, with why); the fertile window card always tagged "Estimación", its dates, the estimated ovulation day, the explanation template and the notice "Es una estimación, no un método anticonceptivo"; or why there is no estimate (with the same notice); the periods (span and length or "En curso", add an earlier one); "Tu situación" and the cycle settings; the privacy note. States: off (to the settings), first cycle (no forecast: log the first period), forecast, low confidence, no forecast (hormonal contraception, life stage, no cycles), failed. Medium and expanded: the calendar and periods beside today and the estimates |
| Registro del día | `Sheet::CycleDay(day)` | (follows Ciclo) | start, end or open the period on that day; bleeding chips (none, spotting, light, medium, heavy), pain 1–5, symptoms (twelve chips), a note (inline error past 500); clear the log with a confirm; saving an empty log deletes it; failed |
| Menstruación | `Sheet::Period(start)` | (follows Ciclo) | first and last day with the kit calendar (up to today), still going; refused in place (ends before it starts, longer than 60 days, starts after today); delete with a confirm; gone |
| Tu situación | `Sheet::CycleContext` | (follows Ciclo) | contraception (ten methods), regularity, stage; each optional; applies from today |
| Integraciones | `Route::Settings(Some(Health))` | A7 | the health store's availability (available, not installed, update required, unsupported, restricted), access, import now, write weigh-ins (done or failed); Strava (`screens/strava.rs`): signed out (Conectar opens the sign-in sheet), not offered by the server, not connected (Conectar: the browser, then the code to the server and the first import), connected with "Última sincronización hace 1 h" or nothing imported yet, the first 90 days coming in, activities not readable (connect again), "Importar ahora" (done banner), "Desconectar Strava" with its question (tokens given back, what was imported stays), loading, offline, failed; the dedupe note |
| Profesionales | `Route::Settings(Some(Professionals))` (the sidebar's "Mis profesionales") | A8, A11 | "Tengo un código" (a link, a QR code or an invitation's short code, `K7QM-2XPA`; a mailed invitation fills the name with the one the professional gave), "Reportes" received (new ones tagged, each opening the report), what professionals sent waiting (add, dismiss), a professional's request for one more category on their card ("Pide ver también dieta": share, not now; answered once; for the cycle each level says what it exposes — the day's state only, or the dates, day logs with symptoms and the forecast with the fertile estimate — the day's state chosen by default, "everything" offered only when asked for, the level chosen is the one sent), each professional with since when, a switch per category, the cycle as its own control (no / today only / everything, female profiles or when shared), "Revocar todo" (A11's confirm), who read what, organizations (leave with a confirm, not the owner); signed out; loading, offline with the last answer or nothing, failed |
| Reporte | `Route::Report(id)` (A8's "Reportes") | (DP4's document) | the lockup, the title with the client, period, organization and professional, the body map beside the figures (lifts with their change, adherence, sessions against planned days, weight change, days logged, energy against the plan, days within it), the comments, the estimate and not-medical-advice note; "Compartir" (text through the share sheet), "Guardar como CSV" (the save dialog, saved / not saved / unavailable / failed); opening it marks it read; a report from a newer app; withdrawn; loading, offline, failed |
| Tengo un código | `Sheet::Code` (A8, Yo's "Compartes con") | (follows E5) | scan the QR (phones; camera refused, no scanner, failed as banners), paste or type a link of any kind or a share code: it opens R6 like the link; refused in place |
| Agregar un correo | `Sheet::LinkEmail` | (follows Cuenta) | address, the mailed code, failures as banners |
| Exportar mis datos | `Route::Settings(Some(Export))` | A9 | the format (CSV (planilla), the default, or Copia cifrada). CSV: "Qué incluir" (training with routines and plans, body, eating, the daily check-ins, cycle, settings; the first four on), nothing chosen refused in place, the period (todo el historial "desde sep 2026" or nothing logged yet, the last 12 months, 3 months, the last month "Desde el 18 oct", where routines, foods and settings go whole), "Preparar archivo" (a `myos-<day>.zip` through the save dialog). Encrypted: what the `.myos` holds, the passphrase twice (8 characters or more, mismatch, inline), "Preparar archivo"; both with the save dialog's outcome (saved, cancelled, no dialog, failed), what the server keeps (signed in: load, the counts, loading, offline, failed) |
| Borrar cuenta | `Route::Settings(Some(DeleteAccount))` | A10 | what goes, the grace period, export first, the typed word ("BORRAR"), scheduled with its date and "Conservar mi cuenta", deleted; no account (to delete this device's data) |
| Acerca de | `Route::Settings(Some(About))` | (follows M9) | version, not medical advice, the catalog's sources with license and attribution (`catalog.source`), free-exercise-db's images not used, the products file's license and attribution or none, the open-source licenses of every linked package by license (`assets/licenses.tsv`, written by `cargo run -p licenses`) |
| Importar historial | `Route::Import` (R1's "Importar archivo" tile, A7's "Importar historial desde un archivo") | R1 (AGREGAR) | start: what can be imported (Strong, Hevy, a spreadsheet as CSV, where each app exports it), "Elegir archivo" (istmo-file-picker, CSV and text types, up to 64 MiB), the file read on the device; picker closed (nothing), no picker, too large, failed, not text, no date or exercise column (as banners). Review: "DESDE STRONG" / HEVY / PLANILLA, workouts and sets, the days it covers, rows that cannot be read with their line and why (five, then how many more), "EJERCICIOS · N DE M ASIGNADOS" with each name, its sets and what it imports as ("Como Press de banca") or "Sin asignar"; a name opens its sheet; "Importar N entrenamientos" (off with nothing matched), the duplicates note; the same file again refused in place. Done: sessions and sets written, workouts already here skipped, sets left out unmatched or out of range, the unreadable rows; "Ver historial", "Deshacer importación" (confirm) |
| Asignar ejercicio | `Sheet::ImportMatch(name)` | (follows the import) | the candidates (the user's own exercise of that name, then catalog matches of the name and of the name without "(Barbell)", in the interface language and in English), the chosen one checked; none; "Buscar en la biblioteca" (R3 `LibraryPurpose::MatchImport`, searching the name without qualifiers; a row assigns it and goes back); "No importar este ejercicio" |
| Enlace | `Route::Link` | R6 | routine share preview (copy or follow, save; saved, "Ver mis rutinas" opens R1 where it is listed under Guardadas), professional invitation (how the professional will see the user, optional; only the categories asked for, cycle as its own switch, accept), organization invitation (join); loading, offline, failed, sign-in required, done |

| Panel profesional | `screens/pro.rs` `ProPanel` (the device's `PanelMode::Professional`; "Panel profesional" / "Mi entrenamiento" in the sidebar footer) | D2, D3, D4, D5, DP1–DP6 | its own destinations (Clientes, Alertas, Rutinas, Planes nutricionales, Reportes, Métricas del gimnasio for owners and admins, Organización; the tab bar on phones, the rail on medium widths), "PRO · <organización>". Signed out (sign in). D4: no professional profile (name, kind, "Crear perfil profesional", the consent steps), no clients ("Invita a tu primer cliente", the consent steps). D2: the figures (average adherence of the last four weeks with the points against the four before, trained this week, active alerts with those new today, access ending in 7 days), filters (all, with alerts, not training for 7 days, sharing diet) with counts, search, each client with the name they gave on the link, the colleagues around them ("Equipo: …"), goal, last session, first alert, four weeks of adherence bars and the week's body map on wide windows; nobody matches; "Invitar cliente": categories and cycle level asked for, then "Enlace y código" (the QR code, the link with copy and share and the short code with copy, shown once) or "Importar" (a CSV of names and addresses read, a few rows shown, the rest counted, lines without an address and rows past 50 said; the invitations mailed with what went and what did not). D3: goal and "cliente desde", what is shared, "Asignar rutina" with training shared, tabs Resumen (the week's map with the muscles against their ranges, "Plan vs. realizado" of the routine followed (Hecho, Parcial in its own tint, Faltó, Plan, a dot for a day without plan; columns from the client's first day of the week; drawn over a client's real synced rows in `tests/pro.rs`) — or four weeks of sessions by weekday without one —, alerts with "Marcar resuelta"), Entrenamiento (sessions of 28 days), Cuerpo (weight trend), Ciclo (limited: the day's state; full: the next period and the estimated fertile window tagged "Estimación" with "no es un método anticonceptivo"), Notas (private notes, add), Reportes (reports sent with read or not, "Nuevo reporte"). D5: a category not shared (its name, "Pedir acceso a …" once, "Pedido" after), a client who stopped sharing ("Acceso revocado", the date, archive, a new invitation, export the notes as CSV through the save dialog). DP1: alerts across clients by category and resolved with "N nuevas hoy" and when each first showed, the alert open beside the list (the muscles behind a training alert on the map, "Sugerencias para su plan" with "Aplicar", "Abrir cliente", "Escribir a …", "Marcar resuelta"); none. DP2: `pro/routines.rs` — the professional's library (DB2's list); a routine open takes the page as on the board (back to the library from the header, asking first with unsaved changes), its targets as a table from the medium width on, the side pane beside it on wide windows ("Asignar a clientes" shows the assignment in its place below that), panes white with the rows, cards and fields in them on the ground (kit `OnSurface`); "Plantilla de … · usada por N clientes · vN", the side pane "Asignar" (search, clients with checkboxes, "no comparte entreno" disabled, "ya la tiene", "Seguir mis cambios" / "Copia fija", "Empieza" with the calendar, "Asignar a N clientes", what was assigned and to whom it was not) or "Ejercicios"; with unsaved changes it asks to save first. DP3: `pro/plans.rs` — the client (diet shared), the targets, the week grid by weekday with free days, the meal picked with its foods, swap groups, N4's editor (name, day types, weekdays, targets), "Guardar y enviar"; no client yet. DP4: `pro/reports.rs` — client, period, template, sections ("no compartido"), comments, "Vista previa" (the document), "Enviar a …", the reports sent. DP5: `pro/metrics.rs` — site and period, the four figures against the period before, cohorts, what they train with the most common imbalance, the trainers' table (a list on phones). DP6: no organization (create one, join with a link), sites with addresses and a new site, the team with role and site, "Invitar profesional" (link once), what each role may do. Loading, failed and offline through the server reads |

## Tests

- `tests/screens.rs` (search): the search sheet with nothing typed and
  over a database that cannot open, DB7's shortcuts sheet.
- `tests/shortcuts.rs`: the number keys go to the sidebar's
  destinations (3 Rutinas, 4 Alimentación, 2 Mapa, 9 Ajustes, 8 Mis
  profesionales, 1 Hoy) and not with a modifier; N opens Registrar and the
  keys do nothing under its sheet; Ctrl+, the settings; Ctrl+K the search
  (⌘ does nothing on a PC keyboard, Control does nothing on a Mac, ⌘K
  opens it there); digits and N typed in DB2's exercise search stay text;
  the search finds an exercise and Enter opens it, a routine chosen with
  the arrows opens beside the list, a settings section, nothing found;
  DB7's summary line and the list with Ctrl or ⌘, and phones without them.
- `tests/screens.rs` (density): DB1 and DB7 at the expanded width in both
  themes with the comfortable and the compact density (`density-*`), the
  compact rows measured tighter (sidebar and DB7's index), a phone that
  keeps comfortable rows with the setting on compact, and the density
  sheet.
- `tests/screens.rs` (settings): the index (and failed), A1, language, the
  add-an-email sheet,
  A2 (metric, imperial, failed), A3 in each permission with reminders and
  the reminder sheet new and saved, A4 (and Recomposición), body, A5 with
  two profiles and the new-profile sheet, A6 by goal, custom, its muscle
  sheet and failed, the cycle settings for a female profile off and on and
  the cycle screen, every connections-and-data section signed out, A7 in
  each availability, the code sheet with and without a scanner.
- `tests/settings.rs`: units changed in A2 re-render Yo's weight (172.8
  lb); on desktop "Panel density" opens its sheet, "Compact" is kept on
  the device and tightens the sidebar at once, and phones do not offer it; against a loopback server, a grant revoked by its switch and the
  link ended through A11's confirm (the calls sent), the deletion refused
  until the word is typed, scheduled and cancelled, the account's ways to
  sign in and devices with one signed out, a failing server (failed), the
  server's export; the links loaded, then offline with what they showed
  and offline with nothing; loading while the server answers (worker
  threads); an export saved where the user chose (a recorded save dialog)
  that opens with its passphrase and not with another, a cancelled dialog;
  a reminder added after allowing notifications.
- `tests/settings.rs` (A9 CSV): with every category unticked the export is
  refused in place; training over the last month is saved as
  `myos-<day>.zip` (`application/zip`) whose `training/workout_session.csv`
  holds that month's sessions only and no body folder.
- `tests/language.rs`: choosing Español in Idioma switches the interface at
  once and keeps the choice in the preferences; following the system clears
  it.

- `tests/screens.rs`: the table above over a real SQLCipher database in a
  temporary directory with a small catalog file, a fixed clock and
  in-memory device services; fails on a panic or an untranslated message.
  `MYOS_UI_SNAPSHOT=<dir> cargo test -p myos-ui --test screens` writes
  `<screen>-<theme>-<width>.png` (and `-compact-200` at 200 % text).
  Sheets that rise are drawn at rest (reduced motion). The harness picks
  the catalog language (`support::start_in`) and the catalog flavor
  (`CatalogFile::Current` with steps, `WithoutSteps` = schema 3).
- `tests/screens_es.rs`: the interface in Spanish (process-wide, so a
  binary of its own, `support::interface_language`): R4 with Spanish
  steps, R4 with English-only steps, R7, O2 with Recomposición chosen,
  E1 with the starter card and its preview,
  phone width in both themes and 200 % text, as
  `<screen>-es-<theme>-compact[-200].png`.
- `tests/flow.rs`: start a session from Hoy, add an exercise from the
  library, log a set (haptic, rest alarm, rest timer), edit it, finish into
  the summary, answer how it felt (saved, changed, cleared by pressing the
  same answer); back closes the sheet, pops the stack, then hands back to
  the system; the technique sheet opens from the live session, closes,
  logging goes on, and a swap from it adds the variant to the session.
  Onboarding at desktop width: Enter does nothing until a goal is chosen,
  then saves it and moves on; Escape goes back a step.
- `tests/flow.rs` (starter routine): on the first day the "Para empezar"
  card opens the preview, Crear rutina saves it as one of the user's
  routines (asking again returns the same one), and Empezar día 1 starts a
  session that follows it with the first day's exercises planned.
- `tests/links.rs`: a link delivered while another link's screen is open
  (shared routine, professional invitation, organization invitation)
  replaces the whole body; a loopback HTTP server answers the previews per
  token and records that saving, accepting and joining send the link on
  screen. The link body is keyed by kind and token, and each preview is
  stored with the token it was read for.
- `tests/routines.rs`: a routine built in the editor (name refused empty
  in place, three exercises picked in R3, a second day, a superset made
  from the item sheet, an exercise moved past it, saved as one routine with
  that order); on desktop (DB2) the routine is renamed in the editor's
  title (no separate name field, "Share" beside it), an emptied title is
  refused on save with the error under it, and the new name is saved;
  back with unsaved changes asks, "Seguir editando" stays,
  "Descartar" leaves nothing saved; the active routine's next day started
  from R1 follows that day (title, three exercises, targets, note), a set
  is tied to its item and the rest alarm uses the item's two minutes, and
  the summary shows "1 of 10 sets"; sharing needs an account; against a
  loopback server: a link created as "follow", copied and handed to the
  share sheet (recorded), its uses read, a limit sent, turned off with a
  confirm; a professional's pending routine added from "Asignadas" (the
  server told, the routine listed as the professional's).
- `tests/screens.rs` (routines): R1 list, its actions and link sheets,
  DB2 with a routine chosen, empty, failed; the editor, its item and day
  sheets, the discard question, a refused new routine with its problems,
  R3 picking for a routine; R5 signed out; M3 following a routine day, the
  summary with its routine day, Hoy with the active routine. Snapshots of
  R5 created / with its links and of "Asignadas" with a pending routine
  are written by `tests/routines.rs` (dark, phone).
- `tests/screens_es.rs` (routines): R1, R2 and its item sheet, the actions
  sheet, R5 signed out and M3 with a routine day in Spanish.
- `tests/plan.rs`: an event added from the empty plan (a name past 120
  characters refused in place, nothing saved), its proposed two-week taper
  adjusted to three weeks and saved with its phases (the taper ends on the
  event, nothing left to propose); a calibration test started from Hoy
  (P4 opens on the first test, an attempt at RIR 2 is a logged set and a
  calibration result, the estimate shows, next and skipped exercises up to
  "4 of 4", the session with only attempts ends); Hoy switching from the
  own routine to a deload week (reduced sets, the check-in saved from its
  sheet), to the calibration week, back to the deload week when it is
  skipped and to the ordinary week, and a professional's routine starting
  its day.
- `tests/screens.rs` (plan): P1 / DB6 empty, without events, full (past
  phase and event, current, upcoming, a trip, a proposal), its sheets,
  failed; P2 new (covered by the plan and with a proposal), saved, a past
  event, gone; Hoy in calibration (with and without a routine), deload
  (with and without a routine, checked in), a taper from an event, a
  professional's routine with and without the name; P4 fresh, with
  attempts, bodyweight, unknown; the library picking what to test.
- `tests/screens_es.rs` (plan): P1, P2 saved and new with its proposal,
  the taper sheet, P3, P4, P5 and its check-in sheet, P6 in Spanish.
- `tests/diet.rs`: a quick meal (protein asked for, plate and protein saved, the day's total an estimate); a detailed meal found by search ("huevo"), one egg as its portion stepped to two, saved with the portion; a scanned product (fake scanner) found in the products file and added (Open Food Facts item with its brand); an unknown barcode created as the user's food with its barcode (a name required); the camera refused, no products file for the region, no scanner on desktop; a weigh-in with a waist measurement (tape); a scanned QR code opening the shared routine's screen. On desktop (DB4) the meal card's "Save breakfast" sits between the meal's total and "Save as a frequent meal" and saves the meal.
- `tests/screens.rs` (diet): N1 / DB4 with a professional's plan (logged, changed and planned meals), another day, the day sheet, without a plan, empty, failed; N2 with foods and the portion card, with recent foods, nothing added, editing (time and barcode sheets, the create food sheet), N3 with and without an estimate; N4 from a professional, empty, own, the editor new and editing, failed; N5 projected, the goal sheet, not enough weigh-ins, no weigh-ins, stale, failed; Yo with the body and diet cards, the weigh-in sheet, M2 with its chips. The test catalog carries ten foods with portions (`support::FOODS`) and `Harness::attach_food_facts` a products file; `Seed::Diet` adds Ana López's plan, today's meals, six weeks of weigh-ins, body fat, waist and a weight goal.
- `tests/screens_es.rs` (diet): N1, N3, N2, the barcode sheet, N4, N5, Yo and E5, the weigh-in sheet and M2 in Spanish.
- `tests/diet.rs`: the own plan set by weekday with Saturday free in the
  editor is saved with that schedule; `tests/screens.rs` draws N4 by
  weekday (today a training day, today free) and the editor by weekday.
- `tests/diet.rs`: back from a meal with a scanned product asks, "Seguir
  registrando" stays, "Descartar" leaves with nothing saved.
- `tests/routines.rs`: weekdays toggled in the editor are saved with the
  routine and Hoy leads with the day planned for today; the editor comes
  back from a saved navigation with its unsaved name and days and still
  asks before they are lost.
- `tests/imports.rs`: a Strong export (`crates/app/tests/fixtures`) picked
  through a recorded file picker, reviewed (source, workouts, the rest timer
  and bad rows skipped with their lines), a name matched from the library,
  one left out, one workout imported, the same file refused, the import
  undone with its confirm; a Hevy export imported, then a file holding the
  same workout skipped as a duplicate; an unknown file, a binary file and a
  closed picker.
- `tests/screens.rs` (import): start, review, the match sheet, done.
- `tests/routines.rs`: on desktop DB3's "Add to routine" lists the own
  routine's days, "A · Empuje" adds the exercise at the day's end with
  3 × 8–12 and closes; `tests/screens.rs` draws the sheet with routines
  and without any.
- `tests/flow.rs` (D1): the weekly groups card with its legend; the
  pointer over the front figure shows a muscle's sets and range, and the
  popover leaves with it.
- `tests/loading.rs`: the loading state of every screen that reads the
  server, drawn while the read is held back (`support::Deferred`, an
  executor that queues jobs until released, after a sign-in against
  `support::server::TestServer`): the account and professionals settings,
  R1's pending routines, R5's link uses, R6's routine and invitation
  previews (an organization's invitation reads nothing until joined);
  both themes, three widths and 200 % text, as
  `<screen>-loading-<theme>-<width>.png`. Device reads are synchronous and
  have no loading state.
- `tests/strava.rs` (loopback server): A7's "Connect" sends the browser's
  code (a recorded grant) and imports both runs as sessions; "Import"
  reads the feed again; "Disconnect Strava" asks, unlinks and says so;
  every state of the card on A7 (signed out, not offered, not connected,
  the first import, connected, not readable, failed, offline) and O6 (not
  connected, the first import) in both themes, three widths and 200 %
  text.
- `tests/pro.rs` (loopback server): the professional profile created
  (name required in place, kind sent) and the first invitation shown; D2
  lists a live client and one who stopped sharing; D3 opens, D5 asks for
  body once (the request sent), an alert resolved (sent), the grant
  revoked while the client is open turns into D5's stopped card on the
  next read and the client is archived (sent); DP1 and DP6; the client
  side's expired invitation refused; DP2 assigns a routine of the library
  to a client as a fixed copy (one delivery sent, naming the routine);
  D3's "Asignar rutina" and "Reportes" (the report sent last month), DP4
  for that client with body "no compartido"; DP5's figures, response time
  and imbalance, the period asked for; D4's import of a CSV mailed (the
  rows sent, what went and what did not); a client reads a report on a
  phone and a desktop and shares it as text; every state (D4 without
  profile, without clients, the invitation with its code and the import,
  D2, D3, D5 both, DP1 with the alert open, DP2, DP3 before and after
  picking the client, DP4, DP5, DP6 with and without an organization,
  failed, loading with held-back server work) in both themes, three
  widths and 200 % text.
- `tests/settings.rs`: a professional's request for diet declined from A8
  (the answer sent, the request gone); a cycle request shows what each
  level exposes and shares the day's state unless more is picked.
- `tests/catalog.rs`: language parity and every id used exists.
- `tests/screens.rs` (check-in, cycle, suggestions): Hoy with the check-in
  not yet, imported sleep only, done; the sheet in each of those, an
  earlier day and failed; the earlier days empty, with days, failed. The
  cycle off, first cycle, low confidence with a day log, the forecast with
  the fertile window, no forecast (hormonal contraception), failed; the
  day log, period (new, saved) and situation sheets. Hoy with suggestions
  and "Ver las N", M6 open, MD1 with its suggestion, the later and does
  not apply sheets, S1 of an answered one, the answered tab (pressed),
  empty and failed, everything answered, M6 failed. `Seed::Suggestions`
  records last week's findings as open suggestions.
- `tests/screens_es.rs`: the check-in sheet, Hoy with a lighter day, the
  earlier days, the cycle with the fertile window and its notice, the day
  log, period and situation sheets; M6 with its answers, the later and
  does not apply sheets, Hoy with "Ver las N sugerencias", in Spanish.
- `tests/wellbeing.rs`: the check-in answered from Hoy (energy, how you
  slept), shown with "Día para ir suave", the earlier days, cleared with
  its confirm; the first period logged from the cycle screen gives a
  seeded forecast with low confidence and no fertile window, three
  logged cycles give the window with "Estimación" and both notices, a day
  log from "Registrar hoy" saves its flow and symptom.
- `tests/suggestions.rs`: M6 answers each way (accept, not now, later in
  three days = that day's midnight, does not apply with an injury), each
  leaves the open list and shows in the answered tab, which opens S1 with
  "Tu respuesta"; S1 opens from Hoy, M6 and MD1; Hoy's accept answers the
  first and the card in its place answers for itself, "Ver las N"
  opens M6.

## Plan screens: decisions

- What Hoy leads with is one use case (`Planning::today_focus`), in a fixed
  order: calibration, then a deload or taper week, then a professional's
  routine, then the routine the user follows (`TodayFocus::Own`), then the
  ordinary screen. A calibration week asks for tests, so
  it comes first; a reduced week changes the sets of whatever routine is
  followed, a professional's one included.
- The professional's name is stored with the routine when the delivery is
  accepted (`routine.owner_name`, from the links the client can read);
  routines accepted before, or while the links cannot be read, show "De tu
  profesional".
- DB6's "Adelantar descarga" switch (also on P1, and on the empty plan) is
  the synced `Preferences::effort_deload`: on (the default), the
  `EffortRising` rule proposes an earlier deload as a suggestion; off, the
  analysis does not raise it and its open suggestions stop waiting
  (`docs/science/volume-ranges.md`). It never notifies either way (a
  conventional rule with low confidence). The title says "el esfuerzo"
  instead of the board's "el RPE": the rule reads reps in reserve, shown
  as RIR or RPE by the user's scale, and compares this week with the three
  before, not "two weeks in a row".
- Intensity is described in words per phase ("intensidad moderada", "más
  peso, menos series"): no RPE targets per phase are cited in
  `docs/science`, so the boards' "RPE 7–8" is not shown. Volume shares come
  from the range model's phase factors (taper 50 %, the boards' 40 % is
  inside Bosquet's 41–60 % cut but not the model's number).
- DB6's "armado con Martina" needs the professional behind a phase
  (`plan_phase.set_by_user_id`), which periodization deliveries do not set
  yet; the subtitle names the event the plan builds toward.
- Mobility and endurance tests (P3's "Resistencia" and "Movilidad" tiles)
  are not offered: the calibration model only has a validated way to read
  strength tests (`docs/science/calibration.md`), so the tiles show
  strength and bodyweight counts.
- Trips are events (`EventKind::Travel`, with a last day): the plan keeps
  them at maintenance, never tapers for them.

## Diet screens: decisions

- N4's pills are the weekdays (L … D, the day type's energy or "libre",
  today first selected) when the plan has a week schedule
  (`PlanContent::schedule`: each weekday a day type or free, synced in the
  plan's version, edited under "Semana · Por día de la semana" with a chip
  per day type and "Día libre"); a free day says the plan asks for nothing
  that day. Without a schedule the pills are the plan's day types (Día de
  entreno / Día de descanso) and a day uses the training-day plan when a
  session was logged.
- N2 and N3 show the board's third segment, "Foto · pronto", dimmed and
  never selectable (kit `SegmentedControl::disabled`): photo logging is not
  built, and the segment says it is coming without offering it.
- "Guardar como comida frecuente" saves a recipe whose yield is the sum of
  its amounts; saved meals show first under "Frecuentes" and in the search.
- N5 shows no "1RM went up in weeks with ≥ 140 g of protein" observation:
  no model in `docs/science` relates protein to strength, so the
  observations are the energy balance, the pace against the goal's cited
  guidance and the confidence. Suggestions about diet need analysis rules
  that do not exist yet.
- Quick logs carry no amounts: the day's energy counts them with the
  estimate in `docs/science/nutrition-adherence.md` ("Quick logs") and
  shows "≈".
- The barcode lookup reads the user's own foods first, then the Open Food
  Facts file of the system region (istmo `SystemInfo::current_locale`); a
  UPC-A and its EAN-13 spelling are the same product.

## Check-in, cycle and suggestions: decisions

- No Penpot board draws the check-in, the cycle or a suggestions list:
  the check-in follows P5's "¿Cómo amaneciste hoy?" card and grows into a sheet
  with every rating the core stores; the cycle follows the cards and
  sheets of the S1 / A-series; the list is M6 itself ("3 sugerencias para
  tu semana · tú decides"), with Abiertas / Respondidas tabs.
- The check-in card leads Hoy's lower half (above the main button) except
  on the first day, so E1 stays as drawn.
- Cards that take another's place after an answer are keyed by suggestion:
  Freya keeps a no-argument press handler from the first render, so an
  unkeyed card would answer for the one that left.
- Plan proposals (P1, DB6) are not suggestions: they are an event's taper
  or trip, with their own "¿Por qué?" (the taper sheet).
- The cycle never diagnoses and never names a cycle in what a
  notification could show; the fertile window is always tagged as an
  estimate and carries "no es un método anticonceptivo" with the core's
  explanation template (`docs/science/cycle.md` §4). Confidence is the
  forecast's own (`CycleRules`); the fertile window's is never high.
- DB3's video is not shown: no exercise has a video (free-exercise-db's
  images are not used). "Agregar a rutina" is the main action, as drawn: a
  sheet lists the days of the user's own routines and of copies saved
  from links (a professional's routine, or one followed from a link,
  changes only when its author changes it), and a day takes the exercise
  at its end with the usual targets (3 × 8–12, 90 s) as the routine's next
  version; without such a routine it offers a new one holding the
  exercise. Starting a session with it (or adding it to the one being
  logged) sits beside it.
- DB5's "descarga" band over the chart is not drawn: the trend shows
  estimates per day, and the plan's phases are on DB6.
- D1's "Series por semana" stacks push, pull and legs per week for the
  last eight (`Training::group_weeks`, `myos_core::muscle::MuscleGroup`):
  the sides the balance rules compare (chest / upper back, front / rear
  deltoids, quadriceps / hamstrings) with the muscles that work with them;
  trunk and neck belong to none. It is a display grouping (documented in
  `docs/science/volume-ranges.md` §5), not a model. The weekly ranges stay
  under it. D1's "Sugerido para hoy" session is Hoy's (DB1).
- D1's popover follows the pointer over a muscle (kit
  `MuscleMap::on_region_hover`, mouse only): the muscle, its sets against
  the range, a track with the value and the range, and what is left; it
  sits under the legend (where the board draws it) and leaves with the
  pointer. A click still opens MD1.
- DB8's "Enter para continuar · Esc para volver": Enter presses a step's
  main button while it is enabled, Escape goes to the step before. A control
  reached with the keyboard (Tab) keeps Enter and Space for itself; one
  focused by a click does not take them (kit `keys_free_for_screen`), so
  Enter after choosing an option continues instead of pressing it again.

## Desktop boards: decisions

- DB2: beside the list and the exercises pane the editor shows each day
  as a table (Ejercicio, Series, Reps, Esfuerzo, Desc.); the effort column
  shows RPE or RIR as the item was set, so its title is "Esfuerzo" rather
  than the board's "RPE". The drop zone is dashed; "Agregar" is outlined
  rows (Importar CSV, Desde enlace o QR, Para empezar while offered) and
  "Desde cero" is the "Nueva" button. The editor's header is the board's:
  the routine's name is the title, renamed in place (kit `TitleField`:
  no chrome at rest, a fill on hover, an outline while typing), with
  "Compartir" and "Guardar" beside it; an empty name is refused on save
  with the error under the title. Phones (R2) keep the name field under
  the bar.
- DB4: the day is one card holding the totals and the meals (kit
  `OnSurface` makes the cards inside it wells). In the meal card on the
  right, a detailed meal with foods puts "Guardar merienda" right after
  the total, as the board does; "Guardar como comida frecuente" and the
  recent foods follow it. A quick meal, or one with no foods yet, keeps
  the button at the end. Phones (N2) keep "Listo" in the bar.
- DB6: phases are tinted pills (the current one with a stronger outline),
  the planned volume line carries its label, and a "hoy" chip marks
  today's line.
- DB7: the index is plain rows with the chosen one filled; the section
  sits on a filled panel. "Densidad del panel" (Cómoda / Compacta) is a
  setting of the device (`PanelDensity`, under `panel-density`), offered
  where it applies: a mouse on a medium or expanded window. It opens a
  sheet with the two choices and applies at once, app-wide: list rows
  (kit `ListRow`), the sidebar's destinations, DB7's index, and the
  routine and library rows with their body-map thumbnails and target
  cells. Touch screens and phones keep comfortable rows whatever it says.
  "Atajos de teclado" lists the shortcuts the app answers (they never
  fire while a text field is typed in, a sheet or a question is open, or
  on a full-window screen). The board says "1–8 secciones" for its eight
  destinations; the sidebar has nine (Yo is one), so the keys are 1 – 9 in
  its order. "N nueva sesión" opens Registrar (M2), where a session, a
  meal or the weight is chosen, so the list says "N registrar". "⌘K
  buscar ejercicio" opens a search over screens, exercises and routines.
  The modifier is named as the keyboard prints it (⌘ on Apple systems,
  Ctrl elsewhere) from the OS istmo's `DeviceInfo` reports; a phone does
  not show either row.

## Professional panel: decisions

- The panel is the same app: a device setting (`panel-mode`) switches the
  window between "Mi entrenamiento" and "Panel profesional", from the
  sidebar footer and from Apariencia ("Panel profesional", a switch); on
  phones and tablets (no sidebar footer) "Mi entrenamiento" also sits on
  the panel's root pages (signed out, setting up, loading, Organización),
  whose bars carry no back arrow; the panel has its own destinations and keeps nothing of clients on the
  device (reads are the server's audited reads, copies stay in memory).
- Destinations follow 02b: Clientes, Alertas, Rutinas, Planes
  nutricionales, Reportes, Métricas del gimnasio (owners and admins only:
  the dashboard is theirs), Organización. Phones keep five tabs; plans and
  metrics open from the organization's page there.
- Clients name themselves on the link (`AcceptLink.client_name`, `PUT
  /v1/links/{id}/name`): accounts have no names, and the professional
  needs one. Without it the list says "Cliente". A mailed invitation
  offers the name of the imported row, which the client may change.
- D2's "Planes vencen pronto" is "Accesos vencen pronto": nothing in a plan
  expires, grants do (`expires_at`). "+4 pts vs. mes anterior" compares the
  mean adherence of the last four ISO weeks with the four before
  (summaries carry eight); "2 nuevas hoy" counts alerts the server first
  saw today (`Alert::since_ms`); with none new it says how many clients
  need attention.
- D3's "Plan vs. realizado" is the routine trained last against its
  weekday plan over four ISO weeks (`PlanGrid`): Hecho (every planned
  working set, or a day trained that the routine does not plan), Parcial,
  Faltó (a planned day that passed without sets), Plan (today or later), a
  dot otherwise, with sets done over planned on the days that passed. A
  routine followed in order (no weekdays) plans no day: then only the days
  trained show, and the card says why. Without any routine followed the
  session grid of the last four weeks shows instead. D3's "Asignar rutina"
  opens DP2 with the client picked; "Reportes" lists the reports sent to
  the client and starts a new one in DP4.
- DP1 is a list with the open alert beside it (on phones the alert
  replaces the list): the week's muscles below or above their range on the
  map for a training alert, "Sugerencias para su plan" — for each deficit
  or imbalance of the client's own analysis, the first exercise of the
  same ranking the client's suggestions use that the routine does not
  have, added to its lightest day — and "Abrir cliente", "Escribir a …" (a
  comment delivery) and "Marcar resuelta". "Aplicar" sends the changed
  routine as a delivery the client accepts or dismisses; the board's
  "Abrir rutina" opens the client (their routine is theirs, not an editor
  of the professional's).
- DP2 is DB2's editor on the professional's own routines with the
  assignment beside it ("Asignar" / "Ejercicios" in the side pane; on
  narrow windows "Asignar a clientes" shows the assignment in place of the
  editor). Clients who do not share their training cannot be picked ("no
  comparte entreno"); those who hold the routine say "ya la tiene". A
  routine is assigned as saved: with unsaved changes the pane asks to save
  first. "Empieza" is a day: from its start on the professional's clock
  the clients see it (`deliver_at_ms`); today means now. The header's
  "usada por N clientes" counts clients holding or waiting for a delivery
  of that routine; "vN" is its version. The board's "Arrastra desde la
  biblioteca o presiona ⌘K" is "Elige ejercicios a la derecha…": the
  exercises are the side pane's other tab.
- DP3 writes a plan for one client in memory and sends it ("Guardar y
  enviar"): a plan of the professional's own would be their own plan in
  force. It starts from the last plan sent to that client ("plan v2 desde
  4 nov" counts those). The week grid shows each weekday's day type's
  meals (a free day is "libre"); pressing a cell opens its meal beside the
  grid with its foods; the same editor as N4 sets day types, weekdays and
  targets; swap groups are edited here (N4 keeps them). The board's
  "Registro · Detallado" is not shown: a delivered plan carries its
  content, not the header where the logging mode lives, and the client's
  own logging mode applies. The board's note "no hace falta aprobarlo" is
  "lo acepta en su app": every delivery is the client's to accept.
- DP4 composes a report from the client's shared data (`myos_api::report`):
  period chips, a template that presets sections, sections whose category
  is not shared shown "no compartido" and not offered, and the comments
  ("Lo que vimos", "Próximo mes"). The preview is the document the client
  sees. The board's "se envía como PDF o enlace" is "le llega a su app":
  istmo has no printing or PDF writer, so the client reads it in the app
  and shares it as text (istmo's share sheet) or saves it as a CSV of its
  figures (the save dialog).
- DP5 adds the period (30, 90, 180, 365 days) and the site filter; the
  board's "+12 vs. agosto" is "vs. hace 90 días" (the period chosen), "+5
  pts" compares retention with the cohort a month before, adherence
  compares with last week (summaries carry this week's and last week's for
  every client). "Respuesta media" is the mean time from an alert showing
  to the trainer marking it resolved within the period; "Desbalance más
  común" counts clients by the analysis rule behind their imbalance alert.
- D4 offers the link with its QR code and the short code (typed in A8's
  "Tengo un código"), and "Importar": a CSV read on the device, one
  invitation mailed per address by the server (link and code in the app's
  language), at most 50 per import and 100 a day; the server keeps no
  address.
- A category not shared is asked for once per link (the server refuses a
  second request whatever the answer); the client answers in A8.
- An alert marked resolved stays resolved until the client's device
  publishes a summary without it (server `alert_resolution`, only for
  alerts a live grant of their category shows).
- Clients read reports in A8 ("Reportes", new ones tagged) and on their
  own screen (`Route::Report`); opening one marks it read.

## Strava: decisions

- Strava shows only where the server can link it: A7 and O6 ask
  `GET /v1/integrations/strava/available` (no account needed) and place
  the card only when the answer is yes. Without the server's Strava client
  (`MYOS_STRAVA_*`), without an answer or while the answer is pending,
  nothing about Strava shows; there is no "coming soon".

- Garmin Connect (A7 and O6 on the boards) is not shown anywhere: there is
  no Garmin developer access yet, and a row that cannot work is not
  offered.
- Strava needs the account: the server keeps the tokens (sealed) and
  receives the webhook; signed out, "Conectar" opens the sign-in sheet.
- Activities become sessions like the health stores' workouts (one cardio
  set of the catalog's exercise for the sport, distance and heart rate),
  with the same dedupe: a run that came from Health Connect and Strava is
  kept once. Strength, yoga and other sports carry no sets and are skipped.
  An activity deleted on Strava stays in the log, as with the health
  stores.
- Imports run right after linking, from "Importar ahora", and when the app
  comes to the foreground on a device that imported before.

## Settings: decisions

- A3's "Mensajes de profesionales" sits in its own "Mensajes" group under
  the weekly notices: "Rutinas, planes, comentarios, reportes y
  solicitudes" (`NotificationKind::Professionals`, synced; the server is
  told at once). Professionals also get "Alertas de clientes"
  (`ClientAlerts`). Under them, where push stands on this device:
  registered ("Te avisamos aunque Myos esté cerrada."), needs the
  permission, the distributor wants the user ("Reintentar"), not offered
  on this device or by the server, signed out, failed (retry when the
  error is), and without a UnifiedPush distributor a card that says why
  (Myos does not use Google services), lists each distributor with its
  store pages (Google Play, F-Droid; opened with istmo-opener, `https`
  only) and "Ya la instalé" (registers again; coming back to the app does
  too). A message that arrives with the app on screen shows as a toast
  "título · cuerpo" with "Ver"; tapping it, or the notification, opens A8,
  a report, a client's card in the professional panel (switching the
  panel) or A10. Routines sent wait in R1's "Asignadas". A3's "Recordatorio de comidas · Solo si tienes plan" is the
  meals reminder of the reminders list.
- Gym mode follows A3's line ("Durante una sesión solo suena el
  descanso"): while a session is logged (its first three hours, or until
  it ends) no reminder or weekly notice is scheduled; ending the session
  schedules them again. Keeping the screen on while logging is not done:
  istmo has no screen wake lock yet (`istmo-plugins` only holds CPU wake
  locks for services).
- The weekly notices are scheduled ahead like the reminders, so their
  text says nothing about the week (it is not known yet and shows on the
  lock screen): "Tu semana en Myos · Mira qué le puede faltar…" and "Tu
  resumen semanal · Mira cómo te fue en la semana.".

- The import keeps the file and what each name was matched to in the
  navigation (`Nav::import`, shared, never written down), so matching a
  name in the library comes back to the review. The match sheet reads the
  name it is about from the open sheet when a button is pressed (the kit
  keeps a button's first handler).
- A9 puts the format first (the board shows it between "Qué incluir" and
  the period): the categories and the period only apply to the CSV, so the
  choice that changes the rest of the screen leads. The board's "JSON
  (completo)" is the encrypted `.myos` copy, the complete export that
  imports back. "Notas de profesionales" is not offered: what a
  professional writes about a client stays on the professional's side
  (category `Practice`, never exported to the client). The board's "Último
  export: 2 nov · 3,4 MB" is the last file the save dialog saved on this
  device (`Account::last_export`, a device setting under `last-export`:
  kind, instant, size; never synced, the file lives here).
