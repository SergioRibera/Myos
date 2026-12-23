//! Myos UI kit for [Freya](https://freyaui.dev): design tokens, the
//! Claro / Oscuro / Sistema theme, the Figtree type scale, the icon set and
//! the base components of the Penpot proposal ("Myos - Workout", page
//! `03 · Componentes`).
//!
//! Every component reads its colors from [`use_theme`], so it renders in both
//! appearances without per-call styling. Provide the user's choice once at
//! the root:
//!
//! ```rust,no_run
//! use freya::prelude::*;
//! use myos_uikit::{self as ui, LaunchConfigExt, ThemeMode};
//!
//! fn main() {
//!     launch(LaunchConfig::new().with_myos_fonts().with_window(WindowConfig::new(app)));
//! }
//!
//! fn app() -> impl IntoElement {
//!     ui::use_provide_theme_mode(ThemeMode::System);
//!     ui::use_provide_environment(ui::Environment::default());
//!     ui::Screen::new().child(ui::Button::primary("Empezar sesión"))
//! }
//! ```
//!
//! Names overlap with `freya::prelude` (`Button`, `Chip`, `Switch`…): import
//! the crate as `ui` and qualify, instead of glob-importing both.

pub mod components;
pub mod environment;
pub mod fonts;
pub mod icon;
pub mod keyboard;
pub mod motion;
pub mod responsive;
#[cfg(feature = "winit")]
pub mod soft_keyboard;
pub mod theme;
pub mod tokens;

pub use components::*;
pub use environment::{
    Density, Edges, Environment, Insets, Pointer, SafeArea, ShortcutKeys, use_environment,
    use_provide_environment, use_row_density,
};
#[cfg(feature = "winit")]
pub use fonts::LaunchConfigExt;
pub use icon::{Icon, IconName};
pub use keyboard::{
    FieldArea, ScrollArea, TabStops, TextEntry, field_correction, use_active_field, use_text_entry,
};
pub use motion::use_reduced_motion;
pub use responsive::{WidthClass, WidthScope, use_width_class};
#[cfg(feature = "winit")]
pub use soft_keyboard::{KeyStroke, SoftKeyboardInput, SoftKeyboardPlugin};
pub use theme::{Appearance, Theme, ThemeMode, use_provide_theme_mode, use_theme};
pub use tokens::{
    Brand, DISABLED_OPACITY, Dimen, FONT_FAMILY, Motion, Palette, Radius, Space, Stroke, TextRole,
    TextRoleExt, TextStyle,
};

istmo_i18n::catalog!();

/// The kit's messages (`locales/<language>/*.ftl`): accessible names and
/// fixed copy of the components, and the gallery's sample copy. Apps
/// check its language parity next to their own catalog's.
#[must_use]
pub fn catalog() -> &'static istmo_i18n::Catalog {
    &CATALOG
}
