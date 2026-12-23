//! Myos screens on Freya: navigation, every screen and its states, over
//! the use-case layer (`myos-app`) and the kit (`myos-uikit`).
//!
//! The shell (`src/` of the app crate) opens a window whose root is
//! [`LaunchRoot`] with a [`Launch`] as root context, starts the use cases
//! on a background thread and hands the window a [`ShellInit`] (use cases,
//! device services, the environment and the event feeds) through the
//! [`Starter`]; the window then shows [`Root`] with a [`Shell`]. The
//! screens never talk to the operating system themselves.

pub mod back;
pub mod context;
pub mod format;
pub mod launch;
pub mod messages;
pub mod nav;
pub mod platform;
pub mod root;
pub mod screens;
pub mod shortcuts;

pub use context::{Core, Feeds, PushNotice, Shell, ShellInit};
pub use launch::{Launch, LaunchRoot, Started, Starter};
pub use root::Root;

istmo_i18n::catalog!();

/// The screens' messages (`locales/<language>/*.ftl`): use-case errors,
/// empty states and every screen's copy.
#[must_use]
pub fn catalog() -> &'static istmo_i18n::Catalog {
    &CATALOG
}
