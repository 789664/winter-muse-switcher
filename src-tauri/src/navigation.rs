//! Navigation policy for account webviews.
//!
//! Enumerated https hosts only, no wildcards: a wildcard like *.meta.ai
//! would let any compromised or lookalike subdomain into a window that
//! holds a logged-in session. Hosts beyond muse.ai exist only because
//! the login flows need them; trim after real-device verification.
// Navigation allowlist, enumerated hosts only, no wildcards (Karina P1).
use url::Url;

pub const ALLOWED_HOSTS: &[&str] = &[
    "muse.ai",
    "accounts.google.com",
    "appleid.apple.com",
    "www.facebook.com",
    "www.instagram.com",
    "auth.meta.com",
    "www.meta.com",
];

pub fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str().map(|h| ALLOWED_HOSTS.contains(&h)).unwrap_or(false)
}

/// open-external scheme check (Karina P0): http/https only.
pub fn external_ok(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowlist() {
        assert!(allowed(&Url::parse("https://muse.ai/").unwrap()));
        assert!(!allowed(&Url::parse("https://evil.meta.ai/").unwrap()));
        assert!(!allowed(&Url::parse("https://muse.ai.evil.com/").unwrap()));
        assert!(!allowed(&Url::parse("http://muse.ai/").unwrap()));
    }
    #[test]
    fn external_schemes() {
        assert!(external_ok(&Url::parse("https://example.com").unwrap()));
        assert!(!external_ok(&Url::parse("file:///etc/passwd").unwrap()));
        // "&" in query is a legitimate URL; safety comes from never passing
        // it through a shell (Windows uses ShellExecuteW via open crate).
        assert!(external_ok(&Url::parse("https://example.com/?a=1&b=2").unwrap()));
    }
}
