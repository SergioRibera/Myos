//! Links the app hands out and opens: routine shares, client invitations
//! and organization invitations.
//!
//! Every link exists twice, as `https://<public base>/<kind>/<token>` (what
//! is shared: it works in any browser) and as `myos://<kind>/<token>` (the
//! app's own scheme). The public base is configurable (the shell reads it
//! from the build and, in debug builds, the environment), so nothing here
//! names a domain.

use myos_api::Secret;

/// The app's URL scheme.
pub const SCHEME: &str = "myos";

/// What a link opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// A shared routine ([`crate::sharing`]).
    RoutineShare,
    /// A professional's invitation to share data ([`crate::consent`]).
    ClientInvitation,
    /// An organization's invitation to join it ([`crate::orgs`]).
    MemberInvitation,
}

impl LinkKind {
    /// Every kind.
    pub const ALL: [Self; 3] = [
        Self::RoutineShare,
        Self::ClientInvitation,
        Self::MemberInvitation,
    ];

    /// The path segment of the kind.
    #[must_use]
    pub const fn segment(self) -> &'static str {
        match self {
            Self::RoutineShare => "r",
            Self::ClientInvitation => "i",
            Self::MemberInvitation => "o",
        }
    }

    fn from_segment(segment: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.segment() == segment)
    }
}

/// A link the app was opened with, ready for its screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// What it opens.
    pub kind: LinkKind,
    /// The token the use case takes.
    pub token: Secret,
}

/// Why a public base URL is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BaseUrlError {
    /// Not `https://host[:port]` (plain `http` only on a loopback host).
    #[error("public base URL must be https://host[:port] (http only on a loopback host)")]
    Scheme,
    /// No host, or a path, query or fragment after it.
    #[error("public base URL must be a bare origin, without path, query or fragment")]
    Shape,
}

/// The public base and what is built on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicLinks {
    /// `scheme://authority`, no trailing slash.
    origin: String,
    /// The authority, lowercased.
    authority: String,
}

/// Longest token accepted from a link.
const TOKEN_MAX: usize = 512;

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host == "[::1]"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

impl PublicLinks {
    /// Links on `base` (`https://myos.example`).
    ///
    /// # Errors
    /// [`BaseUrlError`] when `base` is not a bare `https` origin (or
    /// `http` on a loopback host, for development).
    pub fn new(base: &str) -> Result<Self, BaseUrlError> {
        let (scheme, authority) = base.trim().split_once("://").ok_or(BaseUrlError::Scheme)?;
        let authority = authority.strip_suffix('/').unwrap_or(authority);
        let scheme = scheme.to_ascii_lowercase();
        if authority.is_empty() || authority.contains(['/', '?', '#', '@', ' ']) {
            return Err(BaseUrlError::Shape);
        }
        let authority = authority.to_ascii_lowercase();
        let host = authority
            .rsplit_once(':')
            .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty())
            .map_or(authority.as_str(), |(host, _)| host);
        match scheme.as_str() {
            "https" => {}
            "http" if is_loopback(host) => {}
            _ => return Err(BaseUrlError::Scheme),
        }
        Ok(Self {
            origin: format!("{scheme}://{authority}"),
            authority,
        })
    }

    /// The base, `scheme://authority`.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The host (with its port, if any).
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// The prefix links of `kind` start with; the token follows it (what
    /// the share and invitation use cases take as `base`).
    #[must_use]
    pub fn base_for(&self, kind: LinkKind) -> String {
        format!("{}/{}", self.origin, kind.segment())
    }

    /// The app-scheme form of a link of `kind`.
    #[must_use]
    pub fn app_link(kind: LinkKind, token: &Secret) -> String {
        format!("{SCHEME}://{}/{}", kind.segment(), token.expose())
    }

    /// What `uri` opens: `myos://<kind>/<token>` or
    /// `<public base>/<kind>/<token>`; `None` for anything else (another
    /// host, an unknown kind, a malformed token).
    #[must_use]
    pub fn route(&self, uri: &str) -> Option<Route> {
        let uri = uri.trim();
        let uri = uri.split(['?', '#']).next()?;
        let (scheme, rest) = uri.split_once("://")?;
        let path = if scheme.eq_ignore_ascii_case(SCHEME) {
            rest
        } else if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") {
            let (authority, path) = rest.split_once('/')?;
            let ours = self.origin.split_once("://").map(|(ours, _)| ours);
            if !authority.eq_ignore_ascii_case(&self.authority)
                || ours != Some(scheme.to_ascii_lowercase().as_str())
            {
                return None;
            }
            path
        } else {
            return None;
        };
        let mut segments = path.split('/').filter(|segment| !segment.is_empty());
        let kind = LinkKind::from_segment(segments.next()?)?;
        let token = segments.next()?;
        if segments.next().is_some()
            || token.len() > TOKEN_MAX
            || !token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return None;
        }
        let token = Secret(token.to_owned());
        if kind == LinkKind::RoutineShare && crate::sharing::parse_link(token.expose()).is_none() {
            return None;
        }
        Some(Route { kind, token })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHARE: &str = "AAECAwQFBgcICQoLDA0ODw";

    #[test]
    fn bases_must_be_bare_https_origins() {
        let links = PublicLinks::new("https://Myos.Example/").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(links.origin(), "https://myos.example");
        assert_eq!(
            links.base_for(LinkKind::ClientInvitation),
            "https://myos.example/i"
        );
        assert!(PublicLinks::new("http://127.0.0.1:8080").is_ok());
        assert!(PublicLinks::new("http://localhost:8080").is_ok());
        assert_eq!(
            PublicLinks::new("http://myos.example"),
            Err(BaseUrlError::Scheme)
        );
        assert_eq!(
            PublicLinks::new("https://myos.example/app"),
            Err(BaseUrlError::Shape)
        );
        assert_eq!(PublicLinks::new("myos.example"), Err(BaseUrlError::Scheme));
        assert_eq!(PublicLinks::new("https://"), Err(BaseUrlError::Shape));
    }

    #[test]
    fn links_route_from_both_forms_and_nowhere_else() {
        let links = PublicLinks::new("https://myos.example").unwrap_or_else(|e| panic!("{e}"));
        let route = |uri: &str| links.route(uri).map(|route| (route.kind, route.token.0));
        assert_eq!(
            route(&format!("https://myos.example/r/{SHARE}?utm=x")),
            Some((LinkKind::RoutineShare, SHARE.to_owned()))
        );
        assert_eq!(
            route("myos://i/abc123"),
            Some((LinkKind::ClientInvitation, "abc123".to_owned()))
        );
        assert_eq!(
            route("MYOS://o/team-1#x"),
            Some((LinkKind::MemberInvitation, "team-1".to_owned()))
        );
        let app = PublicLinks::app_link(LinkKind::ClientInvitation, &Secret("tok".into()));
        assert_eq!(app, "myos://i/tok");
        assert!(route(&app).is_some());
        // Another host, another scheme, an unknown kind, extra segments,
        // a share token of the wrong length, odd characters.
        for uri in [
            "https://evil.example/i/abc",
            "http://myos.example/i/abc",
            "ftp://myos.example/i/abc",
            "myos://x/abc",
            "myos://i/abc/def",
            "myos://i/",
            "myos://r/short",
            "myos://i/a%20b",
            "https://myos.example/auth/apple/callback",
        ] {
            assert_eq!(route(uri), None, "{uri}");
        }
    }
}
