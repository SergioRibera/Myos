# Design tokens

`crates/uikit/src/tokens.rs` and `tokens/{palette,typography}.rs`. Source:
the Penpot file "Myos - Workout" (token sets `Tema/Oscuro`, `Tema/Claro`,
`Base`, and the colors used on the boards; see
[penpot-inventory.md](penpot-inventory.md)). Components read only these
names, never hex values.

## Color (`Palette`)

Two appearances, `Palette::DARK` and `Palette::LIGHT`. Fields are named by
role, not hue.

| Field | Role | Dark | Light |
| --- | --- | --- | --- |
| `ground` | screen background | #15171C | #F4F5F0 |
| `surface` | cards, bars, rows | #1D2027 | #FFFFFF |
| `surface_raised` | secondary buttons, selected rows, chips | #262A33 | #ECEEE7 |
| `surface_sunken` | pressed, tracks | #303542 | #DFE2D9 |
| `line` | borders, separators | #363B47 | #E3E5DD |
| `ink` / `ink_muted` / `ink_subtle` | text levels | #F4F5F0 / #A9AEB9 / #8D93A0 | #15171C / #565B66 / #5E636D |
| `accent` | data, active, in range | #C6F432 | #5E8000 |
| `cta` / `on_cta` / `cta_pressed` | primary action | #F4F5F0 / #15171C / #D9DBD3 | #15171C / #F4F5F0 / #3A3F4A |
| `deficit` / `deficit_surface` | below range | #6EC8FF / #1A2A38 | #256695 / #E3F0FA |
| `excess` / `excess_surface` | above range, destructive | #FF8A5B / #3A241A | #A54318 / #FCE9DF |
| `accent_surface` | "in range", "shared" pills | #2A3418 | #EEF5D6 |
| `partial` | D3's "Parcial" text | #E0CB54 | #6F620E |
| `partial_surface` | D3's "Parcial" cell | #33301C | #F3F0D8 |
| `sidebar` | desktop navigation | #111317 | #FFFFFF |
| `nav_selected` | selected nav item | #262A33 | #F4F5F0 |
| `scrim` | under sheets and dialogs | black 62 % | black 62 % |
| `map_levels[0..4]`, `map_silhouette` | body map ramp | Penpot `color.mapa.*` | |

Brand rule: lime is never a background. `Brand::{CARBON, LIME, LIME_DEEP,
CHALK}` are fixed for the logo and previews.

Elevation has no shadows: ground → surface → raised → sunken, a hairline
`line` on outlined cards, and the scrim.

## Spacing, radius, sizes

- `Space`: 4, 8, 12, 16, 20, 24, 32 (`espacio.*`). Phone gutter 20,
  tablet 24, desktop 32 (`WidthClass::gutter`).
- `Radius`: tile 12, row 14, chip 16, field 16, alert 18, control 20, card
  24 (20 on desktop: `WidthClass::card_radius`), button 28, sheet 32, nav
  item 12.
- `Dimen`: touch 48, icon 24, icon button 44, field 52, search 44,
  segmented 40, button 60 / 56 / 40 / 28, chip 32, tab bar 68, sidebar
  248, rail 88, nav item 40.
- `Stroke`: hairline 1, regular 1.5, strong 2 (focus rings).
- `Motion`: fast 120 ms (press, toggles), base 200 ms (swaps), slow
  320 ms (rings, bars, screens). Color fades ease in-out, movement eases
  out, nothing bounces.

## Type (`TextRole`, Figtree)

| Role | Size / weight | Use |
| --- | --- | --- |
| `BigNumber` | 64/800, tabular | 1RM, totals |
| `Display` | 40/800 | onboarding |
| `Title1` | 30/800 | phone tab roots |
| `PageTitle` | 28/800 | desktop pages |
| `Headline` | 24/800 | sheets |
| `Title2` | 20/800 | nav bar, dialogs |
| `CardTitle` | 17/800 | card headings |
| `Action` | 17/700 | buttons |
| `BodyStrong` | 15/700 | row titles, fields |
| `Body` | 14/500 | running text |
| `Tag` / `Detail` | 13/700, 13/500 | chips, secondary lines |
| `Caption` | 12/600 | meta |
| `ActionSmall` | 12/700 | small buttons |
| `Label` | 11/800 +1.4 | overlines, axes |

`TextRoleExt::text_role` multiplies every size by the user's text size
(`Environment::text_scale`, clamped to 0.85–2.0).

Light `ink_subtle`, `deficit`, `excess` and `partial` are darker than the
Penpot values (#6E747F, #2E7FB8, #D2561F, #8A7A12): those fell under WCAG
2.2 AA (4.5:1) on the ground, raised surfaces and their own tinted
surfaces. `tests/contrast.rs` holds every text color of both appearances
to 4.5:1 on the grounds text sits on.
