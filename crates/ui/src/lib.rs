//! Myos screens on Freya: navigation, every screen and its states, over
//! the use-case layer (`myos-app`) and the kit (`myos-uikit`).
//!
//! The shell (`src/` of the app crate) builds a [`ShellInit`] from istmo
//! (use cases, device services, the environment and the event feeds) and
//! launches a window whose root is [`Root`], with a [`Shell`] as root
//! context. The screens never talk to the operating system themselves.

pub mod back;
pub mod context;
pub mod format;
pub mod messages;
pub mod nav;
pub mod platform;
pub mod root;
pub mod screens;
pub mod shortcuts;

pub use context::{Core, Feeds, PushNotice, Shell, ShellInit};
pub use root::Root;

istmo_i18n::catalog!();

/// The screens' messages (`locales/<language>/*.ftl`): use-case errors,
/// empty states and every screen's copy.
#[must_use]
pub fn catalog() -> &'static istmo_i18n::Catalog {
    &CATALOG
}
