# Responsive rules and the environment

## Width classes

`WidthClass` (`crates/uikit/src/responsive.rs`) is the only input
responsive layouts read. It comes from the window width, or from the
nearest `WidthScope` (previews, tests).

| Class | Width | Navigation | Panes | Gutter | Card radius |
| --- | --- | --- | --- | --- | --- |
| Compact | < 600 | floating `TabBar` (tabs marked `in_tab_bar` + register action) | one (`PaneFocus` picks list or detail) | 20 | 24 |
| Medium | 600–1023 | `NavRail` (all destinations, scrolls) | list + detail | 24 | 20 |
| Expanded | ≥ 1024 | `Sidebar` 248 (logo, context, destinations, footer) | list + detail + aside | 32 | 20 |

`AppShell` applies the navigation; `SplitView` the panes. Per class the
components also change: `LargeTitle` uses 30/800 on phones and 28/800 with
the subtitle under it wider up; `WeekStrip` days are 44 × 64 on phones and
64 × 76 on the desktop card; `Sheet` is a bottom sheet with a handle on
phones and a centered 560 px panel with a close button wider up; `Dialog`
stacks full-width buttons on phones and right-aligns them wider up.

## Environment (from istmo)

The kit never asks the operating system. The app reads istmo and provides
one `Environment` at the root with `use_provide_environment`, then writes
to it when istmo reports a change:

| Field | istmo source |
| --- | --- |
| `system_appearance` | `ThemePreference::color_scheme` (`Light`/`Dark`; `Auto` leaves it `None`) |
| `text_scale` | `ThemePreference::font_scale` |
| `reduced_motion` | `ThemePreference::reduce_motion` (or the app's own setting) |
| `high_contrast` | `ThemePreference::high_contrast` |
| `safe_area` | `SafeAreaInsets` |
| `pointer` | platform from `DeviceInfo`: Android `TouchAndroid`, iOS `TouchIos`, desktop `Fine` |
| `density` | the user's "Densidad del panel" setting |

`use_theme` resolves the user's `ThemeMode` (Sistema / Claro / Oscuro)
against `system_appearance`; until the app has read it, the window's own
preference stands in.

## Accessibility rules the kit enforces

- Hit targets: `IconButton` grows its hit area to `Pointer::min_target`
  (44 iOS and desktop, 48 Android) around the 44 px drawing; steppers,
  back buttons and rows are at least 44 tall.
- Visible keyboard focus: every pressable component draws a 2 px accent
  ring on keyboard focus (`Focus::Keyboard`), never on pointer focus. Tab
  order is document order.
- Icon-only controls require an accessible name (`IconButton::new(icon,
  name)`); charts, rings and maps take a summary sentence.
- States are never color only: deficit is a dashed outline on the map,
  tags keep their text, check rows use a mark.
- Reduced motion: slides, counts and spins stop; short fades stay
  (`motion.rs`).
- Text scale up to 200 %: rows grow, titles wrap to two lines, values
  shrink before titles (`tests/render.rs` renders every section at 200 %).
- Safe areas: `SafeArea` pads by the insets; `TabBar` and `Sheet` keep
  clear of the home indicator on their own.

## Strings

No component carries user copy. Components take already localized text;
the few fixed strings they own (accessible names such as "Back",
"Decrease", month navigation, the default suggestion actions, theme names)
come from the kit's catalog `crates/uikit/locales/<lang>/uikit.ftl`
through istmo-i18n in the interface language the app negotiated. Month
and weekday names, the first day of the week and the 12 / 24 h clock come
from istmo-i18n's CLDR data. `tests/catalog.rs` checks language parity
and that every id the kit uses exists.
