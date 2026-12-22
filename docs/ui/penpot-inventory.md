# Penpot inventory: "Myos - Workout"

What the design file contains, measured through the Penpot plugin API, and
where each piece lives in `crates/uikit`. Values are logical px. "Oscuro /
Claro" are the two appearances; every board and component exists in both.

## Pages

| Page | Content |
| --- | --- |
| `00 · Dirección` | Principles, palette, type roles, map scale, motion rules, base components. |
| `01 · Mobile (B2C)` | 390 × 844 boards, each in Oscuro and Claro (106 boards). |
| `02 · Desktop (B2C + B2B)` | 1440 × 900: D1 personal panel, D2 clients, D3 client view, D4 no clients, D5 partial / revoked access. |
| `02b · Desktop (vistas)` | 1440 × 900: DB1–DB9 (B2C) and DP1–DP6 (B2B). |
| `03 · Componentes` | 12 variant sets with the property `Tema`. |
| `04 · Decisiones` | Eight A/B/C decisions (volume metric, cardio, ranges, map view, diet, onboarding length, register button, estimates). |

### Mobile boards (`01`)

App: M1 Hoy, M2 Registrar (sheet), M3 Sesión en vivo, R7 Técnica durante la
sesión, M4 Resumen de sesión, M5 Mapa muscular, M6 Qué te falta, S1 ¿Por qué
esta sugerencia?, M7 Progreso, M8 Yo, M9 Ajustes, MD1 Detalle de músculo.
Onboarding: O1 Bienvenida, O2 Objetivo, O3 Qué entrenas, O3b Punto de
partida, O4 Equipo, O5 Tu cuerpo, O6 Conectar. Empty states: E1 Hoy primer
día, E2 Mapa semana 1, E3 Qué te falta sin datos, E4 Progreso sin historial,
E5 Yo sin dieta ni profesionales, E6 Ejercicio no encontrado. Routines: R1
Rutinas, R2 Editor, R3 Biblioteca, R4 Cómo se hace, R5 Compartir, R6 Rutina
recibida. Nutrition: N1 Alimentación de hoy, N2 Registrar comida, N3 Registro
rápido, N4 Plan nutricional, N5 Proyección. Plan: P1 Mi plan, P2 Agregar
evento, P3 Hoy calibración, P4 Test de calibración, P5 Hoy descarga, P6 Hoy
con rutina del entrenador. Settings: A1 Apariencia … A11 Revocar acceso.

### Desktop boards (`02`, `02b`)

B2C: D1, DB1 Hoy, DB2 Rutinas y editor, DB3 Ficha de ejercicio, DB4
Alimentación, DB5 Progreso, DB6 Mi plan, DB7 Ajustes, DB8 Onboarding, DB9
Primer uso. B2B: D2 Clientes, D3 Vista de cliente, D4 Sin clientes, D5 Acceso
parcial y revocado, DP1 Alertas, DP2 Editor de rutina y asignación, DP3 Plan
nutricional, DP4 Reportes, DP5 Métricas del gimnasio, DP6 Organización.

## Component sets (`03 · Componentes`)

| Set | Properties | Size | uikit |
| --- | --- | --- | --- |
| Botón | Tipo: Primario · Secundario · Fantasma · Destructivo × Estado: Normal · Presionado · Deshabilitado × Tema | 220 × 56 | `Button` |
| Chip | Tipo: Neutro · Seleccionado · Déficit · Exceso · En rango × Tema | h 32 | `Chip` |
| Fila de serie | Estado: Hecha · Activa · Pendiente × Tema | 334 × 44 | `SetRow` |
| Ítem de tab | Estado: Activo · Inactivo × Tema | 72 × 64 | `TabItem` |
| Switch | Valor: Activado · Desactivado × Tema | 48 × 28 | `Switch` |
| Banner de sincronización | Estado: Al día · Sin conexión · Sincronizando · Error × Tema | 350 × 44 | `SyncBanner` |
| Tarjeta de alerta | Tipo: Déficit · Exceso · Desequilibrio · Resuelta × Tema | 350 × 76 | `AlertCard` |
| Opción de selección | Estado: Seleccionada · No seleccionada · Deshabilitada × Tema | 350 × 74 | `SelectOption` |
| Stepper | Estado: Normal · En el mínimo × Tema | 224 × 56 | `Stepper` |
| Tarjeta de tema | Opción: Sistema · Claro · Oscuro × Tema | 110 × 156 | `ThemeCard` |
| Mapa muscular | Vista: Frente · Espalda · Vacío × Tema | 220 × 420 | `MuscleMap` |
| Tarjeta de sugerencia | Estado: Normal · Explicada · Descartada × Tema | 350 × 132 / 206 | `SuggestionCard` |

## Tokens

Token sets `Tema/Oscuro`, `Tema/Claro`, `Base`; theme group `Apariencia`.

| Token | Oscuro | Claro | uikit `Palette` |
| --- | --- | --- | --- |
| color.fondo | #15171C | #F4F5F0 | `ground` |
| color.superficie | #1D2027 | #FFFFFF | `surface` |
| color.superficie-2 | #262A33 | #ECEEE7 | `surface_raised` |
| color.superficie-3 | #303542 | #DFE2D9 | `surface_sunken` |
| color.linea | #363B47 | #E3E5DD | `line` |
| color.texto | #F4F5F0 | #15171C | `ink` |
| color.texto-2 | #A9AEB9 | #565B66 | `ink_muted` |
| color.texto-3 | #8D93A0 | #6E747F | `ink_subtle` |
| color.acento | #C6F432 | #5E8000 | `accent` |
| color.cta.fondo | #F4F5F0 | #15171C | `cta` |
| color.cta.texto | #15171C | #F4F5F0 | `on_cta` |
| color.estado.deficit | #6EC8FF | #2E7FB8 | `deficit` |
| color.estado.exceso | #FF8A5B | #D2561F | `excess` |
| color.mapa.0 … 3 | #363C48 #46552A #7E9F22 #C6F432 | #E1E3DB #D6E8A4 #A8CC3A #5E8000 | `map_levels` |
| color.mapa.silueta | #2B2F38 | #D3D6CD | `map_silhouette` |

Colors used on boards without a token (now named in `Palette`):

| Use | Oscuro | Claro | uikit |
| --- | --- | --- | --- |
| Desktop sidebar | #111317 | #FFFFFF | `sidebar` |
| Excess / destructive tint (pills, destructive button) | #3A241A | #FCE9DF | `excess_surface` |
| Deficit tint (pills) | #1A2A38 | #E3F0FA | `deficit_surface` |
| In-range tint (shared / in range pills) | #2A3418 | #EEF5D6 | `accent_surface` |
| Brand lime on light (logo head) | #86B300 | #86B300 | `Brand::LIME_DEEP` |
| Sheet scrim | #000000 at 62 % | #000000 at 62 % | `scrim` |
| Projection band | accent at 16 % | accent at 16 % | `LineChart` band |
| Heatmap cells | accent at 35–90 % | accent at 35–90 % | `Heatmap` |

`Base` set: `espacio.1–8` = 4, 8, 12, 16, 20, 24, 32 (`Space`), `radio.chip` 15,
`radio.control` 20, `radio.tarjeta` 24, `radio.boton` 28 (`Radius`).

No shadows anywhere: elevation is a lighter surface step (ground → surface →
surface_raised → surface_sunken) plus a hairline `line` border on outlined
cards, and the 62 % scrim under sheets.

### Type roles (Figtree)

| Role | Size / weight | Where |
| --- | --- | --- |
| Número grande | 64/800, tabular | 1RM, totals |
| Display | 40/800 | onboarding headlines |
| Título 1 | 30/800 (28/800 on desktop) | tab roots, page titles |
| Sheet title | 24/800 | sheets |
| Título 2 | 20/800 | card titles, nav bar title |
| Card title | 17/800 | card headings ("Tu semana muscular") |
| Action | 17/700 | buttons |
| Body strong | 15/700 | list titles |
| Body | 14/500 | running text |
| Detail | 13/500–700 | secondary lines, legends |
| Caption | 12/600 | meta, small buttons |
| Etiqueta | 11/800, +1.4 tracking | overlines, section headers, axis labels |

Minimum body size on mobile 13 px; nothing under 11 px.

### Measurements

| Element | Measure |
| --- | --- |
| Mobile gutter | 20 |
| Large title block | overline 12/700 at y 64, title 30/800, trailing 44 icon button |
| Week strip day | 44 × 64, radius 22; desktop 64 × 76, radius 18; today: surface_raised + 1.5 ink outline |
| Card | radius 24 (mobile), 20 (desktop), padding 20 / 24 |
| Primary CTA at screen bottom | 350 × 60, radius 30 |
| Floating tab bar | 358 × 68, radius 34, surface + 1 px line, inset 16; register action 52 round |
| Tab item | 72 × 68 hit area, icon 24, label 11/600 (active 11/700 ink, icon accent) |
| Icon button | 44 round, surface fill, badge dot 9 excess |
| Meta chip | h 30, radius 15, surface_raised, icon 16 |
| Segmented control | 350 × 40, radius 20, surface track, 32 px segments radius 16, selected surface_sunken |
| Search field | h 44, radius 22, surface, icon 22 at x 14 |
| Text field | h 52, radius 16, surface + 1.5 line border |
| Settings group | radius 20, rows 50, inset separator 16, icon 22, value 13/600 subtle, chevron 18 |
| Bottom sheet | top radius 32, handle 40 × 5 surface_sunken, padding 20 |
| Progress ring | 64: stroke 7 track surface_sunken; 120 (kcal) |
| Progress bar | h 6, radius 3, track surface_sunken |
| Line chart | line 3 accent, points 5, highlighted points 12 ring 2.5, grid 1 surface_sunken, axis 11/700 subtle, tooltip cta pill 30 |
| Projection | history 2.5 ink, projection 2 accent dashed, band accent 16 %, divider 1 line at "today" |
| Desktop sidebar | 248 wide, nav items 216 × 40 radius 12, icon 22, label 14/600 (active 14/700 on surface_raised) |
| Desktop page | content x 280 (32 from sidebar), title 28/800, header actions h 40 |
| Desktop KPI card | 272 × 108, radius 20, label 13/600, value 30/800, delta 12/700 tone |
| Desktop table row | h 64, radius 14, avatar 40 |
| Avatar | 40 round, initials 13/800 |

## Screen patterns and their uikit component

| Pattern | Boards | uikit |
| --- | --- | --- |
| Large title with overline and trailing icon button | M1, M5, M7, M8 | `LargeTitle`, `IconButton` |
| Compact bar: back + title (+ trailing) | secondary screens | `NavBar` |
| Floating tab bar with register action | tab roots | `TabBar` |
| Sidebar navigation, sync footer or user footer | all desktop | `Sidebar` |
| Underline tabs | D3, D5 | `UnderlineTabs` |
| List / detail and three panes | DP1, DB2, DB5, DB7 | `SplitView` |
| Week strip with day rings | M1, DB1 | `WeekStrip` |
| Progress ring with center value | M1, M3 rest, M8, N1 | `ProgressRing` |
| Macro bars | N1, DB1 | `ProgressBar` |
| Step progress | M3 exercises, O1–O6 | `StepProgress` |
| Segmented control | M5, DB5, DP5 | `SegmentedControl` |
| Filter chips with counts | D2, DP1, R3, M7 | `Chip` (`Selected`, `on_press`), `Badge` |
| Meta chips with icon | M1, R2 | `Chip::icon` |
| Status pill with dot | D2, D5, MD1 | `Tag` |
| Search field (with shortcut hint on desktop) | R3, D2 | `SearchField` |
| Text field with label, error | A10, P2 | `TextField` |
| Large number stepper with unit | M3 | `NumberStepper` |
| Feeling scale (Liviano … Al límite), RIR | M4, P4 | `ScaleSelector` |
| Date row and picker | P2 | `DateField`, `DatePicker` |
| Time of meals | N1, N2 | `TimePicker` |
| Settings groups | M9, A1–A11, DB7 | `ListGroup`, `ListRow`, `SectionHeader` |
| Exercise row with thumbnail and action | R2, R3, DB1 | `ListRow` (leading element) |
| KPI tiles | D2, DP5, M4 | `StatCard` |
| Records list | M7, DB5 | `ListRow` with icon tile |
| Bottom sheet | M2, S1, R7 | `Sheet` |
| "¿Por qué?" sheet | S1 | `WhySheet` |
| Destructive confirmation | A10, A11 | `Dialog`, `TextField` |
| Offline pill | M3 | `Banner` (compact) |
| Sync banner | sidebar footer, settings | `SyncBanner` |
| Empty states | E1–E6, D4 | `EmptyState` |
| Line trend, 1RM | M7, DB5 | `LineChart` |
| Weight projection with band | N5 | `LineChart::projection` |
| Weekly volume bars | MD1 | `BarChart` |
| Volume per muscle against its range | M5 | `RangeBars` |
| Cohort retention / calendar heat | DP5 | `Heatmap` |
| QR for sharing | R5 | `QrCode` |
| Initials avatar | D2, DP1, M8 | `Avatar` |
| Count badge on nav item | D2 sidebar | `Badge` |
| Timeline of phases | P1 | `ListRow` + `StepProgress` |

## Notes on drift inside the file

- Component `Botón` is 56 high; the bottom-of-screen CTAs on the boards are
  60 (radius 30). Both exist: `ButtonSize::Regular` (56) and
  `ButtonSize::Large` (60).
- Component `Ítem de tab` sits in a full-width bar on the components page;
  every screen uses the floating, rounded bar. `TabBar` follows the screens.
- Desktop light boards use #8A8F99 for tertiary text; the token is #6E747F,
  which reaches 4.5:1 on white. The token wins.
- `radio.chip` is 15 for 30 px meta chips; 32 px chips use 16. Chips use half
  their height.
