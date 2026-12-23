# UI kit components

`crates/uikit` (`myos-uikit`, Freya 0.6.0-alpha.5). Import it as `ui` and
qualify (`ui::Button`), since names overlap with `freya::prelude`. Every
component reads its colors from `use_theme` and its device state from
`use_environment`, so it renders in Claro and Oscuro without per-call
styling. Run `cargo run -p myos-uikit --example gallery` to see every
variant; `MYOS_UIKIT_SNAPSHOT=<dir> cargo test -p myos-uikit` writes one
PNG per gallery section (dark left, light right), the same sections at 200 %
text with insets, and the hover / keyboard-focus states.

Penpot set names are in parentheses. States listed are the ones the
component draws itself; "pressed" is the hover / touch-down fill, "focus"
the keyboard ring.

## Actions

| Component | Variants and states |
| --- | --- |
| `Button` (Botón) | kind: Primary, Secondary, Ghost, Destructive, Plain · size: Large 60, Regular 56, Medium 40, Small 28 (drawn at that height; sizes under the platform minimum take its height, 48 Android / 44 elsewhere, the drawing centered) · icon · pressed, focus, disabled, loading (spinner, busy, input blocked) |
| `IconButton` | kind: Filled, Raised, Plain, Outlined · selected · dot (`Signal`) · disabled · any diameter, hit area ≥ platform minimum |
| `Chip` (Chip) | Neutral, Selected, Status(Deficit / Excess / InRange) · icon (accent when pressable, muted as metadata) · count · outlined · disabled · a pressable chip takes the platform's minimum target height, the 32 px drawing centered |

## Navigation

| Component | Notes |
| --- | --- |
| `TabBar`, `TabItem` (Ítem de tab) | floating rounded bar with the register action in the middle; active / inactive / pressed / focus. Penpot's 68 px bar with 72 × 64 items at the default text size; above it items size to their labels (one or two lines, never cut), spread evenly, and the bar grows with them (`tests/tab_bar.rs`) |
| `NavBar` | back + title on one row, trailing elements; secondary screens |
| `LargeTitle` | overline (date), title, subtitle, trailing; tab roots and desktop pages |
| `Sidebar`, `NavRail`, `Destination` | desktop and medium navigation; badge counts, destructive item |
| `UnderlineTabs`, `UnderlineTab` | client view sections; active, locked |
| `SplitView`, `PaneFocus` | list / detail / aside by width class |
| `AppShell` | picks tab bar, rail or sidebar by width class |
| `Logo` | lockup or symbol in the appearance's colors |

## Inputs

| Component | Variants and states |
| --- | --- |
| `TextField` | label, placeholder, helper, error, leading icon, secret with show / hide, focused (accent outline), disabled |
| `TitleField` | a title that is its own field (DB2's routine name): Title2 text with no chrome at rest, a soft fill on hover, accent outline while typing, excess outline and message under it on error |
| `SearchField` | placeholder, shortcut hint while empty (a `KeyCap`, inset like the magnifier), clear button once typed, outlined, focused, focused on show (`auto_focus`, the search sheet) |
| `KeyCap` | a key or shortcut as printed on the keys (`⌘K`, `Ctrl+K`, `Esc`, `1 – 9`): small text in a hairline box |
| `NumberPicker` (dias-semana) | a count on a round track (days per week): Penpot's 56 px track, 4 px inset, 48 px circles, the chosen one in the ink color; circles grow with the text and flow into balanced rows when they no longer fit (`tests/number_picker.rs`); pressed, focus, radio-group semantics |
| `SegmentedControl` | Soft (mobile) and Strong (B2B site filter); three or more options stack one a row above 150 % text ; `disabled(index)` shows an option not offered yet (N2's "Foto · pronto": dimmed, never pressed or focused) |
| `NumberStepper` | set logging (PESO / REPS): value, unit, at min / at max |
| `Stepper` (Stepper) | compact − value +, at min / max |
| `ScaleSelector` | how a session felt, RIR; none or one selected. One row of equal pills (Penpot `sensacion / …`, 82 px at 390 px); it measures its width and its widest label (an invisible probe) and flows into the fewest balanced rows where every label fits its pill, never an ellipsis (`tests/scale_selector.rs`) |
| `Slider` | continuous or stepped; drag, click, arrow keys, Home / End; disabled |
| `Switch` (Switch) | on, off, disabled |
| `SelectOption` (Opción de selección) | selected, not selected, disabled |
| `KindTile` (tipo / Fuerza) | icon tile, title 16/800, detail 12/500; Penpot's 102 px at the default text size, taller only with larger text (no fixed or minimum height: `min_height` plus padding stretched it in Freya); pressed, focus (`tests/kind_tile.rs`) |
| `ThemeCard` (Tarjeta de tema) | Sistema, Claro, Oscuro; selected |
| `PickerField` | value, placeholder, hint, disabled |
| `DatePicker` | month grid, locale first weekday, today, selected, min / max, marks |
| `CycleCalendar` | month grid like `DatePicker`; logged period days filled coral, the expected period as a dashed coral ring, the estimated fertile window tinted blue and the estimated ovulation day with a dashed blue ring, today outlined, the chosen day ringed in the accent, logged days dotted; days after `max` keep their marks but cannot be pressed; each day is named for screen readers (day, today, what it is, logged) (`tests/cycle_calendar.rs`) |
| `TimePicker` | hours / minutes steps, 12 h with AM / PM where the language uses it |

## Layout and keyboard

| Component | Notes |
| --- | --- |
| `SafeArea` | pads by the safe area on the chosen edges; the bottom edge clears the keyboard; skips what `AppShell` already covers |
| `ScrollArea` | vertical scroll that keeps the focused text field 16 px clear of the keyboard and the edges |
| `SoftKeyboardPlugin`, `SoftKeyboardInput`, `KeyStroke` | replays on-screen keyboard edits (istmo `SoftKeyboard`) as key presses on the focused field |

Row-like components center their content against a minimum height with a
zero-width strut, never `min_height` alone (Freya centers an auto-height
row against its tallest child and applies the minimum afterwards). Text
controls grow with the text size (`TextRole::control_height`).

## Lists and summaries

| Component | Variants and states |
| --- | --- |
| `SectionHeader` | overline with optional action |
| `ListGroup` | rows on one surface with inset separators |
| `ListRow` | leading Icon / Tile / Avatar / Element / Check (a square checkbox the row toggles, DP2 and DP4) · subtitle · value · trailing Chevron / Switch / Check / Element · selected · destructive · disabled · pressed, focus · compact density ; `subtitle_signal` colors the subtitle (a reason the row is disabled: "no comparte entreno") |
| `StatCard` | Regular (KPI) and Small (session summary); delta with `Signal`; outlined |
| `Card` | filled or outlined; `on_press` makes the whole card a button (pressed fill, focus ring, button role): a card that opens what it summarizes |
| `SetTable`, `SetColumns`, `SetRow` (tabla-series, Fila de serie) | Hecha, Activa, Pendiente · with reps, or one result column spanning load and reps. See below |
| `AlertCard` (Tarjeta de alerta) | Déficit, Exceso, Desequilibrio, Resuelta |
| `SuggestionCard` (Tarjeta de sugerencia) | Normal, Explicada, Descartada |
| `Badge`, `Tag`, `Avatar` | `Signal`: Neutral, Positive, Deficit, Excess; avatar sizes and strong fill |

### Set table columns

Penpot's `tabla-series` (390 px phone): left-aligned columns starting at
8 / 62 / 142 / 194 / 248 px of the row (set 54, previous flex = 80 there,
load 52, reps 54, effort 48, check 28, 10 px trailing inset), header in
the label role (11/800, tracked, capitals). The fixed columns grow with the
text size. Rule for larger text: the table measures its width and keeps the
columns while the previous column is at least 72 px × text scale (the width
of the widest shipped header, "PREVIOUS" / "ANTERIOR"); otherwise it drops
the header and every row stacks as labelled lines ("SERIE 3", "KG 24 REPS
10 RPE 7", "ANTERIOR 22 × 9") that wrap between words. Labels are never
abbreviated or cut with an ellipsis. `tests/set_table.rs` checks whole
headers and Penpot's column starts at 390 px (es and en), columns at 820 px
and 200 %, and the stacked rows at 390 px and 200 %.

## Feedback and overlays

| Component | Notes |
| --- | --- |
| `Sheet` | bottom sheet on phones, centered 560 px panel wider up; title, subtitle, pinned footer. Phones: `Detent`s Fit / Collapsed(px) / Half / Expanded, handle, header and body drag it with touch or mouse, fling to the next detent, drag below the lowest to dismiss, rubber-band past the ends, body scrolls only once expanded (dragging down from its top moves the sheet again), sits on the keyboard. Escape (only the innermost open overlay answers it: a dialog over a sheet closes alone) and scrim dismiss after the exit slide; reduced motion settles in place; `Presentation::Inline` previews start settled |
| `WhySheet` | the "¿por qué?" sheet: evidence blocks, disclaimer, dismiss reasons, confirm |
| `Dialog` | Neutral and Destructive; icon, extra content (confirm field), cancel. Centered from measured sizes in the room the safe area and the keyboard leave; a body taller than the room scrolls and the actions stay pinned |
| `Toast` | message, icon, one action; stays 4 s (8 s with an action) or `duration` |
| `ToastHost`, `Toaster` | hosts toasts over the app content: `use_toaster().show(toast)`, bottom center above the tab bar, safe area and keyboard, rises and fades in and out (fade only with reduced motion), replaces the one on screen, action press dismisses |
| `SyncBanner` (Banner de sincronización) | Al día, Sincronizando (a bar for a known fraction, a spinner when unknown: the app never reports a made-up one), Sin conexión, Error with retry |
| `Banner` | Card and Pill styles, any `Signal`, optional action |
| `EmptyState` | icon or element art, vertical or horizontal, action, secondary, note |
| `ErrorState` | message and retry |
| `Skeleton`, `Spinner` | loading; still under reduced motion |

## Data

| Component | Notes |
| --- | --- |
| `ProgressRing` | any size, `Meter` color, center value and caption, eases to new values |
| `ProgressBar` | label row, `Meter`, height |
| `StepProgress` | done / current / pending segments |
| `WeekStrip` | Done, Partial, Planned, Empty, Rest; today, selected |
| `LineChart` | trend with records, tooltip, shaded spans; projection with a band and dashed estimate |
| `Sparkline` | small trend without axes (Yo's weight card): ink line, last value as an accent dot, 62 px high |
| `BarChart` | per-period bars with a dashed target band |
| `RangeBars` | volume per muscle against its range with status |
| `Heatmap` | cohort grid with values, or compact calendar |
| `MuscleMap` (Mapa muscular) | Front, Back, empty; per-side `RegionState` Load 0–3, Deficit (dashed), Excess, Custom; 22 regions including `LateralDeltoids`; press reports region and side |
| `QrCode` | share links: carbón on chalk in both themes, symbol in the middle |

## Body map regions

`BodyRegion` covers every `myos_core::Muscle` plus the head and knees
(silhouette). `LateralDeltoids` is cut out of the outer third of each
deltoid polygon in both views (see `muscle_map/outlines.rs`), so the front
and rear heads keep the inner part.

## Surfaces

`Card` is the surface on the ground; inside an `OnSurface` (a pane or a
card of cards: DB2, DP2, DB4's day) cards, text fields, search fields,
segmented controls, list groups and picker fields take the ground color,
so they stay apart from the surface they sit on.
