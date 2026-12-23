//! The files that let the apps open `https` links of the public host:
//! `/.well-known/apple-app-site-association` (universal links) and
//! `/.well-known/assetlinks.json` (Android App Links). The paths are the
//! ones the app declares in `istmo.toml` `[[app.associated_domain]]`.

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use super::AppState;

/// Path prefixes the app opens: routine shares, client and organization
/// invitations, the Sign in with Apple and Strava return URLs.
pub const APP_PATHS: [&str; 5] = [
    "/r/",
    "/i/",
    "/o/",
    "/auth/apple/callback",
    "/strava/callback",
];

/// Who may open the public host's links.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteAssociation {
    /// Bundle id and Android package (`MYOS_APP_ID`).
    pub app_id: String,
    /// Apple Team ID (`MYOS_APPLE_TEAM_ID`); no universal links without it.
    pub apple_team_id: Option<String>,
    /// SHA-256 fingerprints of the Android signing certificates
    /// (`MYOS_ANDROID_CERT_SHA256`), `AB:CD:…` uppercase; no App Links
    /// without one.
    pub android_sha256: Vec<String>,
}

/// A setting of [`SiteAssociation`] that does not parse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    /// Not 10 characters of `A-Z` and `0-9`.
    #[error("not an Apple Team ID: {0:?}")]
    TeamId(String),
    /// Not 32 hex bytes (`:` optional).
    #[error("not a SHA-256 certificate fingerprint: {0:?}")]
    Fingerprint(String),
    /// Not a reverse-DNS application id.
    #[error("not an application id: {0:?}")]
    AppId(String),
}

impl SiteAssociation {
    /// Check and normalize the settings.
    ///
    /// # Errors
    ///
    /// The first value that does not parse.
    pub fn new(
        app_id: &str,
        apple_team_id: Option<&str>,
        android_sha256: &[String],
    ) -> Result<Self, SiteError> {
        let valid_id = app_id.split('.').count() >= 2
            && app_id.split('.').all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            });
        if !valid_id {
            return Err(SiteError::AppId(app_id.to_owned()));
        }
        let apple_team_id = apple_team_id
            .map(|id| {
                let valid = id.len() == 10
                    && id
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
                if valid {
                    Ok(id.to_owned())
                } else {
                    Err(SiteError::TeamId(id.to_owned()))
                }
            })
            .transpose()?;
        let android_sha256 = android_sha256
            .iter()
            .map(|print| normalize_fingerprint(print))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            app_id: app_id.to_owned(),
            apple_team_id,
            android_sha256,
        })
    }

    /// The `apple-app-site-association` document, when a team is set.
    #[must_use]
    pub fn apple(&self) -> Option<serde_json::Value> {
        let team = self.apple_team_id.as_ref()?;
        let app = format!("{team}.{}", self.app_id);
        let components: Vec<_> = APP_PATHS
            .iter()
            .map(|path| serde_json::json!({ "/": format!("{path}*") }))
            .collect();
        Some(serde_json::json!({
            "applinks": {
                "details": [{ "appIDs": [app], "components": components }]
            }
        }))
    }

    /// The `assetlinks.json` document, when a fingerprint is set.
    #[must_use]
    pub fn android(&self) -> Option<serde_json::Value> {
        if self.android_sha256.is_empty() {
            return None;
        }
        Some(serde_json::json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": self.app_id,
                "sha256_cert_fingerprints": self.android_sha256,
            }
        }]))
    }
}

/// `AB:CD:…` (uppercase, 32 bytes) from a fingerprint with or without
/// colons.
fn normalize_fingerprint(text: &str) -> Result<String, SiteError> {
    let digits: String = text.chars().filter(|c| *c != ':').collect();
    if digits.len() != 64 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(SiteError::Fingerprint(text.to_owned()));
    }
    let upper = digits.to_ascii_uppercase();
    let pairs: Vec<&str> = upper
        .as_bytes()
        .chunks(2)
        .filter_map(|pair| std::str::from_utf8(pair).ok())
        .collect();
    Ok(pairs.join(":"))
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/.well-known/apple-app-site-association", get(apple))
        .route("/.well-known/assetlinks.json", get(android))
}

fn document(value: Option<serde_json::Value>) -> Response {
    value.map_or_else(
        || StatusCode::NOT_FOUND.into_response(),
        |value| {
            (
                [(header::CONTENT_TYPE, "application/json")],
                value.to_string(),
            )
                .into_response()
        },
    )
}

async fn apple(State(state): State<AppState>) -> Response {
    document(state.config.site.apple())
}

async fn android(State(state): State<AppState>) -> Response {
    document(state.config.site.android())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINT: &str = "14:6D:E9:83:C5:73:06:50:D8:EE:B9:95:2F:34:FC:64:16:A0:83:42:E6:1D:BE:A8:8A:04:96:B2:3F:CF:44:E5";

    #[test]
    fn documents_name_the_app_and_its_paths() {
        let site = SiteAssociation::new(
            "rs.sergioribera.myos",
            Some("ABCDE12345"),
            &[PRINT.replace(':', "").to_ascii_lowercase()],
        )
        .expect("valid settings");
        let apple = site.apple().expect("a team is set");
        assert_eq!(
            apple["applinks"]["details"][0]["appIDs"][0],
            "ABCDE12345.rs.sergioribera.myos"
        );
        assert_eq!(
            apple["applinks"]["details"][0]["components"][3]["/"],
            "/auth/apple/callback*"
        );
        let android = site.android().expect("a fingerprint is set");
        assert_eq!(android[0]["target"]["sha256_cert_fingerprints"][0], PRINT);
        assert_eq!(android[0]["target"]["package_name"], "rs.sergioribera.myos");
    }

    #[test]
    fn missing_settings_serve_nothing_and_bad_ones_are_refused() {
        let site = SiteAssociation::new("rs.sergioribera.myos", None, &[]).expect("valid settings");
        assert_eq!(site.apple(), None);
        assert_eq!(site.android(), None);
        assert!(matches!(
            SiteAssociation::new("rs.sergioribera.myos", Some("abc"), &[]),
            Err(SiteError::TeamId(_))
        ));
        assert!(matches!(
            SiteAssociation::new("rs.sergioribera.myos", None, &["AB".into()]),
            Err(SiteError::Fingerprint(_))
        ));
        assert!(matches!(
            SiteAssociation::new("myos", None, &[]),
            Err(SiteError::AppId(_))
        ));
    }
}
