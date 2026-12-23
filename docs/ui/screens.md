# Screens

`crates/ui` (`myos-ui`): every screen of the app on the use-case layer
(`myos-app`) and the kit (`myos-uikit`). The shell (`src/ui.rs`) feeds it
from istmo and launches the window; the screens never call the operating
system themselves.

## Structure

| Piece | File | What it does |
| --- | --- | --- |
| Root | `src/root.rs` | Provides the environment (istmo theme preference, safe area, keyboard), the appearance (the user's `Preferences::theme` over the system's), the data revision, the navigation; follows the shell's feeds (environment, links, system back) and the language; picks onboarding or the app; Escape and the back keys go back. |
| Navigation | `src/nav.rs` | Four tab roots (Hoy, Mapa, Progreso, Yo), one back stack per tab, one sheet at a time, the live session's planned exercises, the routine editor's draft (kept while exercises are picked; back, Escape or the tab root ask before unsaved changes are lost). `Nav::encode` / `decode` keep it across a process restart (the shell stores it in the device settings); share tokens are never written down. Links (`myos://` and the public `https` host) open on Hoy. |
| Context | `src/context.rs` | `Shell` (use cases, device services, public links), `use_data` (a read that re-runs when local data changes), `use_observable` (a use-case observable as state). |
| Device services | `src/platform.rs` | `UiPlatform`: haptics (set logged, stepper steps and limits, sign-in), system back on/off and the default back, the rest timer's notification, the saved navigation. `Recorder` records calls for tests. |
| Formatting | `src/format.rs` | Numbers, loads in the user's unit, dates, durations, muscle / equipment / level / kind names through istmo-i18n. |
| Messages | `src/messages.rs`, `locales/{en,es}/{myos,screens}.ftl` | Use-case errors, empty states, notices; every screen string. The build refuses a language missing a message; `tests/catalog.rs` checks every id the sources use exists in every language. |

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
| Bienvenida | onboarding `Welcome` | O1, DB8 | ready; sign-in sheet over it ("Ya tengo cuenta") |
| Objetivo | `Goal` | O2 | nothing chosen (continue disabled), chosen; options in Penpot's order with strength and endurance beside their closest goal; Recomposición chosen shows its energy and protein guidance (estimates, `myos_core::guidance`) |
| Qué entrenas | `Training` | O3 | kinds, days per week (kit `NumberPicker`, Penpot's 56 px track with 48 px circles), level; continue needs a kind and a level; kinds and days saved in the synced preferences (another device's answer shows here) |
| Punto de partida | `StartingPoint` | O3b | chosen; calibration note (and the injury note) when it calibrates — a restart adds a two-week calibration phase |
| Equipo | `Equipment` | O4 | pieces chosen or "sin equipo"; saved as the default equipment profile |
| Tu cuerpo | `Body` | O5 | optional (skip); year refused under 16 with the field's error |
| Conectar | `Connect` | O6 | health available / unavailable (its availability message), allowed; notifications asked, granted; each explained before the system asks; failures as banners |
| Hoy | tab root | M1, DB1 | with a routine being followed the main action starts its next day ("Empezar B · Tirón"); ready (week strip, muscle week with goal ring and legend, suggestion, start or resume session); first day (E1: empty map, import when the health store is available; the "Para empezar" card with the starter routine's split, level, ≈ minutes, exercises per session and equipment, opening its preview; once saved, "Tu rutina" and the main button starts its day 1 with the day's exercises planned; a banner when nothing in the catalog fits the equipment; no card without a goal or a catalog, or after the user deleted it); notices (no catalog, no goal); failed |
| Rutina para empezar | `Sheet::Starter` | E1 (follows "Para empezar") | offer: days with their exercises, sets × reps and rest, slots nothing fits for (named), assumed three days, estimate note, Crear rutina (a failed save as a banner); created: the saved days and Empezar día 1; nothing to show (`docs/science/starter-routine.md`) |
| Registrar | `Sheet::Register` | M2 | kinds (kit `KindTile`, 102 px at 100 %, two a row; one a row above 130 % text; each opens the live session and the library for that kind), recent sessions with repeat, import from the health store when available |
| ¿Por qué? | `Sheet::Why` | S1 | explanation, logged volume (estimated part), range, the goal's energy and protein guidance when it has one (Recomposición), basis, confidence, dismiss reasons; answered elsewhere |
| Mapa | tab root | M5 | week / month / three months; single view with "Girar"; deficits chip; legend; ranges; empty period (E2); failed |
| Qué te falta | `Route::Missing` | M6 | suggestion cards with exercises, why, not for me; nothing to compare (E3) |
| Detalle de músculo | `Route::Muscle` | MD1 | this week against the range (deficit only once the week is over), estimated part, left / right, last eight weeks, exercises behind it; failed |
| Rutinas | `Route::Routines` (Yo's "Rutinas" chip, the rail and sidebar, R6's "Ver mis rutinas") | R1, DB2 | tabs Mías / Asignadas / Guardadas (own, a professional's accepted routines, saved from a link); the active routine (trained last in four weeks: its week, its days with the next one chosen, "Empezar B · Tirón", or "Volver a la sesión" while one is logged); rows with the routine's prime movers on a small body map, where it came from and its days; routines a professional sent waiting for an answer (signed in: loading, offline, failed, add / dismiss); Agregar (desde cero, desde enlace o QR, para empezar while the starter routine is offered); empty (what a routine is, create, the starter routine); failed. On medium and expanded widths DB2: list, the editor of the chosen routine and the exercises pane, asking before unsaved changes are left for another routine |
| Acciones de rutina | `Sheet::RoutineActions` | (follows R1) | start any day, edit, duplicate, rename (inline field, name refused empty), share, delete (confirm dialog) |
| Abrir enlace | `Sheet::RoutineLink` | (follows R1 "Desde enlace o QR") | paste a link (public or `myos://`, or a bare token): opens R6; refused with the field's error; a QR code opens Myos from the camera |
| Editor de rutina | `Route::RoutineEditor` | R2, DB2 | name (inline error), day chips ("B · Tirón", "+ Día"), the day's name and its sheet, exercise rows (drag handle, prime movers, sets × reps · RPE / RIR · rest), supersets (accent bar, "Superserie" between), add exercise (R3 pick mode; on desktop the exercises pane), the day's progression in words, the estimated impact per muscle (≈ estimate); problems shown in place after a refused save (no name, no days, empty day, long names / notes); saving makes the next version (rename alone keeps it); back, Escape or the tab with unsaved changes asks "¿Descartar los cambios?" |
| Ejercicio en la rutina | `Sheet::RoutineItem` | (follows R2) | sets, reps from / up to, rest (none or 15 s steps), effort target (none, RIR 0–4, RPE 6–10), progression (none, double, load, effort), note (inline error when long), move up / down (out of and past supersets), superset with the next / split, remove |
| Día de la rutina | `Sheet::RoutineDay` | (follows R2) | name (inline error when long), remove the day |
| Compartir rutina | `Route::RoutineShare` | R5 | sign-in required (signed out); what they get (copy or follow) and the loads switch; offline banner (the link works once synced); created: the QR code, the link shown once with Copiar (istmo-clipboard) and Compartir enlace (istmo-share's sheet), create another; links made before with active / turned off / expired, uses (loading, offline, failed, read), a limit (none, 1, 5, 20) and turning one off (confirm); failed creation as a banner |
| Sesión en vivo | `Route::Live` | M3, R7 | following a routine day: the day's name as the title, its items in order (with the sets done, it resumes at the first item with sets left), "Objetivo: 4 × 6–8 · RPE 8 · 2 min" and the item's note, the planned sets still to do as pending rows, sets tied to the item, the rest timer starting at the item's rest; strength (steppers, sides, RIR / RPE, superset), cardio and swimming (time, distance, stroke), set rows (previous session, edit, delete), rest timer with its notification, offline pill, finish dialog; no exercise yet; no session (finished elsewhere) |
| Biblioteca | `Route::Library` | R3, E6 | browse, for a muscle, pick for the session (multi-select, add N); filters (muscle, my equipment, kind); no match (E6); no catalog |
| Ficha de ejercicio | `Route::Exercise` | R4 (Cómo se hace), DB3 | tabs Cómo se hace / Músculos / Tu historial (stacked one a row above 150 % text); how: numbered steps in the interface language, steps only in English (note above them), no steps for the exercise, catalog from before steps (they come with an update), unknown exercise; the source line says when the steps are translated by Myos; muscles on the body map, kind / equipment / level, your history (1RM, chart, records), variants for your equipment; never done; gone |
| Técnica | `Sheet::Technique` | R7 | opened by "Cómo" on the live session: body map, steps as dotted lines (same states as R4), your last time, Cambiar (variants for your equipment in place of the steps; the chosen one takes a planned exercise's place, or comes next after one with sets) and Ver ficha (R4); unknown exercise (no body map) |
| Resumen | `Route::Summary` | M4 | muscles it added with status, duration / sets / tonnage, the routine day it followed with its planned sets done ("B · Tirón · 10 de 12 series"), the most notable record highlighted as in Penpot ("Nuevo récord": an improvement before a first record, loads before reps and session volume; value with its reps, "+5 kg vs." the record it beat) above the feeling, the other records listed after it so the feeling stays on a 390 × 844 phone's first screen, "¿Cómo te sentiste?" (Liviano / Bien / Duro / Al límite: saved on press, the same answer again clears it; unanswered, answered; a failed save as a toast) |
| Progreso | tab root | M7, DB5 | exercise chips, estimated 1RM and chart, records, latest sessions; no history (E4) |
| Historial | `Route::History` | (follows M7) | by week, each session with how it felt once answered; empty |
| Sesión | `Route::Session` | (follows M3) | how it felt (answer or change it later, same scale as M4), sets by exercise, edit sheet (steppers, effort, delete), delete session dialog; gone |
| Yo | tab root | M8, E5 | the "Rutinas" chip under the title; weight (weigh-in sheet, trend after three weigh-ins), account (sign in / sync status), shared with (E5) |
| Cuenta | `Sheet::SignIn` | — | providers offered by the device, mailed code (send, verify), progress, failure, another account's data (erase and continue), signed in |
| Pesaje | `Sheet::WeighIn` | — | stepper in the user's unit; save failure |
| Apariencia | `Sheet::Appearance` | A1 | Sistema / Claro / Oscuro |
| Enlace | `Route::Link` | R6 | routine share preview (copy or follow, save; saved, "Ver mis rutinas" opens R1 where it is listed under Guardadas), professional invitation (only the categories asked for, cycle as its own switch, accept), organization invitation (join); loading, offline, failed, sign-in required, done |

## Tests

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
  that order); back with unsaved changes asks, "Seguir editando" stays,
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
- `tests/catalog.rs`: language parity and every id used exists.
