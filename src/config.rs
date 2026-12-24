//! What a build talks to: the public base URL (server and shared links)
//! and the sign-in client ids.
//!
//! Every value comes from the build environment (`MYOS_*`, read by
//! `option_env!`, `build.rs` rebuilds when one changes); debug builds also
//! read the same names at run time, so a developer points a debug build at
//! a local server without rebuilding. The public base and the Google client
//! ids, which are public, have defaults.
//!
//! | Variable | Meaning |
//! |---|---|
//! | `MYOS_PUBLIC_HOST` | Public host: the base `https://<host>` of shared links (`<base>/r/…`, `<base>/i/…`, `<base>/o/…`) and the server, unless `MYOS_SERVER_URL` is set. Default [`DEFAULT_PUBLIC_HOST`]. `istmo.toml` reads the same variable for the App Links / universal links of the host. |
//! | `MYOS_SERVER_URL` | The sync server when it is not at the public base (`http://127.0.0.1:8080` for a local one). |
//! | `MYOS_GOOGLE_SERVER_CLIENT_ID` | Google **Web** OAuth client id: the audience native Google sign-in (Android, iOS) asks for. One of the server's `MYOS_GOOGLE_CLIENT_IDS`. Default [`DEFAULT_GOOGLE_SERVER_CLIENT_ID`], except on iOS, which also needs an iOS client id in `istmo.toml`: there native Google sign-in is not offered without it. |
//! | `MYOS_GOOGLE_BROWSER_CLIENT_ID` | Google OAuth client for the desktop browser flow (loopback redirect); the server's `MYOS_GOOGLE_WEB_CLIENT_ID`. Default [`DEFAULT_GOOGLE_BROWSER_CLIENT_ID`]. |
//! | `MYOS_APPLE_SERVICES_ID` | Sign in with Apple services id for the browser flow (Android); the server's `MYOS_APPLE_SERVICES_ID`. Its return URL is `<public base>/auth/apple/callback`. Without it the browser flow is not offered, and a Mac does not offer native Sign in with Apple either; iOS offers it without a setting. |

use myos_app::links::{BaseUrlError, PublicLinks};

/// Public host used when the build names none.
pub const DEFAULT_PUBLIC_HOST: &str = "myos.sergioribera.rs";

/// Public base used when the build names no host.
pub const DEFAULT_PUBLIC_URL: &str = "https://myos.sergioribera.rs";

/// Google Web client used when the build names none.
pub const DEFAULT_GOOGLE_SERVER_CLIENT_ID: &str =
    "938835147023-r11ahqk64rc9oajo63h220r5ddash7bk.apps.googleusercontent.com";

/// Google desktop client used when the build names none.
pub const DEFAULT_GOOGLE_BROWSER_CLIENT_ID: &str =
    "938835147023-0r9tug26ekq7mckqntem8if0ouj3h67t.apps.googleusercontent.com";

/// Path of the Sign in with Apple return URL under the public base.
pub const APPLE_CALLBACK_PATH: &str = "/auth/apple/callback";
/// The Strava return path on the public host (an App Link) and on a
/// desktop's loopback address.
pub const STRAVA_CALLBACK_PATH: &str = "/strava/callback";

/// A build setting: the run-time environment first in debug builds, then
/// the build environment. Empty means unset.
macro_rules! setting {
    ($name:literal) => {{
        let runtime = if cfg!(debug_assertions) {
            std::env::var($name).ok()
        } else {
            None
        };
        runtime
            .or_else(|| option_env!($name).map(str::to_owned))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }};
}

/// What this build talks to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Shared links and the default server.
    pub links: PublicLinks,
    /// The sync server.
    pub server_url: String,
    /// Google Web client id for native Google sign-in.
    pub google_server_client_id: Option<String>,
    /// Google client id of the desktop browser flow.
    pub google_browser_client_id: Option<String>,
    /// Sign in with Apple services id of the browser flow.
    pub apple_services_id: Option<String>,
}

/// Why the configured public base was not used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("MYOS_PUBLIC_HOST {value:?} is not usable ({source}); using {DEFAULT_PUBLIC_HOST}")]
pub struct ConfigWarning {
    /// What was configured.
    pub value: String,
    /// Why it was refused.
    #[source]
    pub source: BaseUrlError,
}

impl Config {
    /// The configuration of this build (and, in debug builds, of this
    /// process's environment). An unusable public base falls back to
    /// [`DEFAULT_PUBLIC_URL`] and is reported.
    #[must_use]
    pub fn load() -> (Self, Option<ConfigWarning>) {
        Self::from_values(
            setting!("MYOS_PUBLIC_HOST"),
            setting!("MYOS_SERVER_URL"),
            setting!("MYOS_GOOGLE_SERVER_CLIENT_ID").or_else(|| {
                (!cfg!(target_os = "ios")).then(|| DEFAULT_GOOGLE_SERVER_CLIENT_ID.to_owned())
            }),
            setting!("MYOS_GOOGLE_BROWSER_CLIENT_ID")
                .or_else(|| Some(DEFAULT_GOOGLE_BROWSER_CLIENT_ID.to_owned())),
            setting!("MYOS_APPLE_SERVICES_ID"),
        )
    }

    fn from_values(
        host: Option<String>,
        server: Option<String>,
        google_server_client_id: Option<String>,
        google_browser_client_id: Option<String>,
        apple_services_id: Option<String>,
    ) -> (Self, Option<ConfigWarning>) {
        let default =
            || PublicLinks::new(DEFAULT_PUBLIC_URL).expect("invariant: the default base is valid");
        let (links, warning) = host.map_or_else(
            || (default(), None),
            |value| match PublicLinks::new(&format!("https://{value}")) {
                Ok(links) => (links, None),
                Err(source) => (default(), Some(ConfigWarning { value, source })),
            },
        );
        let server_url = server.unwrap_or_else(|| links.origin().to_owned());
        (
            Self {
                links,
                server_url,
                google_server_client_id,
                google_browser_client_id,
                apple_services_id,
            },
            warning,
        )
    }

    /// The Sign in with Apple return URL's host and path.
    #[must_use]
    pub fn apple_callback(&self) -> (&str, &'static str) {
        (self.links.authority(), APPLE_CALLBACK_PATH)
    }

    /// Host and path of the Strava return App Link.
    #[must_use]
    pub fn strava_callback(&self) -> (&str, &'static str) {
        (self.links.authority(), STRAVA_CALLBACK_PATH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_base_defaults_and_drives_the_server() {
        let (config, warning) = Config::from_values(None, None, None, None, None);
        assert_eq!(warning, None);
        assert_eq!(config.links.origin(), DEFAULT_PUBLIC_URL);
        assert_eq!(config.server_url, DEFAULT_PUBLIC_URL);

        let (config, _) = Config::from_values(
            Some("fit.example".into()),
            None,
            None,
            None,
            Some("rs.example.web".into()),
        );
        assert_eq!(config.server_url, "https://fit.example");
        assert_eq!(
            config.apple_callback(),
            ("fit.example", APPLE_CALLBACK_PATH)
        );

        let (config, _) = Config::from_values(
            Some("fit.example".into()),
            Some("http://127.0.0.1:8080".into()),
            None,
            None,
            None,
        );
        assert_eq!(config.server_url, "http://127.0.0.1:8080");
        assert_eq!(config.links.origin(), "https://fit.example");
    }

    #[test]
    fn an_unusable_base_falls_back_and_is_reported() {
        let (config, warning) =
            Config::from_values(Some("fit.example/path".into()), None, None, None, None);
        assert_eq!(config.links.origin(), DEFAULT_PUBLIC_URL);
        assert_eq!(
            warning.map(|warning| warning.source),
            Some(BaseUrlError::Shape)
        );
    }
}
