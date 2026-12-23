//! Desktop entry point. Mobile targets get an empty `main` so the same
//! manifest builds the `cdylib`, the `staticlib` and this binary.

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use myos::{app::App, desktop};

    init_logging();

    // `None`: another instance runs and took this launch's links.
    let Some(desktop) = desktop::start()? else {
        return Ok(());
    };

    // The window opens at once; the app starts behind its loading screen.
    // `istmo::app_icon!()` holds the `[app.icon]` PNG for the window icon.
    App::run_desktop(std::sync::Arc::clone(&desktop.runtime));
    drop(desktop);
    Ok(())
}

/// Log to standard error: `RUST_LOG` filters (default: the app's own
/// crates at `info`, everything else at `warn`); istmo's tracing events
/// and the app's `log` records share the output.
#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
fn init_logging() {
    use std::io::IsTerminal as _;
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("warn,myos=info,myos_app=info,myos_ui=info,myos_store=info")
    });
    if let Err(err) = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .try_init()
    {
        eprintln!("logging unavailable: {err}");
    }
}

#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
))]
#[allow(
    clippy::missing_const_for_fn,
    reason = "fires only for the test harness build; `main` cannot be `const`"
)]
fn main() {}
