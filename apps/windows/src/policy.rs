use std::net::Ipv4Addr;
use url::{Host, Url};

const MAX_URL: usize = 8192;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Navigation {
    Allow,
    Browser(String),
    Block,
}

#[derive(Debug, Clone)]
pub struct Origin {
    port: u16,
    text: String,
}

impl Origin {
    pub fn local(port: u16) -> Origin {
        Origin {
            port,
            text: format!("http://127.0.0.1:{port}"),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn enter_url(&self, token: &str) -> String {
        format!("{}/enter?k={}", self.text, token)
    }

    pub fn owns(&self, raw: &str) -> bool {
        let Ok(url) = Url::parse(raw) else {
            return false;
        };
        self.owns_url(&url)
    }

    fn owns_url(&self, url: &Url) -> bool {
        match url.origin() {
            url::Origin::Tuple(scheme, Host::Ipv4(ip), port) => {
                scheme == "http" && ip == Ipv4Addr::LOCALHOST && port == self.port
            }
            _ => false,
        }
    }
}

pub fn external(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.len() > MAX_URL
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return None;
    }
    Some(url.into())
}

#[derive(Debug)]
pub struct Policy {
    origin: Origin,
    entered: bool,
}

impl Policy {
    pub fn new(origin: Origin) -> Policy {
        Policy {
            origin,
            entered: false,
        }
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    pub fn navigation(&mut self, raw: &str, back_or_forward: bool) -> Navigation {
        match Url::parse(raw) {
            Ok(url) if self.origin.owns_url(&url) => {
                if back_or_forward {
                    Navigation::Block
                } else if url.path() == "/enter" {
                    if self.entered {
                        Navigation::Block
                    } else {
                        self.entered = true;
                        Navigation::Allow
                    }
                } else {
                    Navigation::Allow
                }
            }
            _ => self.outside(raw),
        }
    }

    pub fn new_window(&self, raw: &str) -> Navigation {
        if self.origin.owns(raw) {
            Navigation::Block
        } else {
            self.outside(raw)
        }
    }

    pub fn open(&self, raw: &str) -> Option<String> {
        match self.new_window(raw) {
            Navigation::Browser(url) => Some(url),
            _ => None,
        }
    }

    fn outside(&self, raw: &str) -> Navigation {
        match external(raw) {
            Some(url) if !self.origin.owns(&url) => Navigation::Browser(url),
            _ => Navigation::Block,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy::new(Origin::local(48123))
    }

    #[test]
    fn origin_matches_only_exact_loopback_and_port() {
        let o = Origin::local(48123);
        assert!(o.owns("http://127.0.0.1:48123/app/"));
        assert!(o.owns("http://127.0.0.1:48123/api/me?x=1#y"));
        assert!(!o.owns("https://127.0.0.1:48123/app/"));
        assert!(!o.owns("http://127.0.0.1:48124/app/"));
        assert!(!o.owns("http://localhost:48123/app/"));
        assert!(!o.owns("http://127.0.0.2:48123/app/"));
        assert!(!o.owns("http://127.0.0.1:48123@evil.example/"));
        assert!(!o.owns("http://evil.example/?http://127.0.0.1:48123/"));
        assert!(!o.owns("file:///C:/Windows/"));
        assert!(!o.owns("about:blank"));
        assert!(!o.owns("not a url"));
    }

    #[test]
    fn blob_urls_of_the_origin_are_its_own() {
        assert!(Origin::local(48123).owns("blob:http://127.0.0.1:48123/6f1c"));
        assert!(!Origin::local(48123).owns("blob:https://evil.example/6f1c"));
    }

    #[test]
    fn enter_url_has_the_token() {
        assert_eq!(
            Origin::local(5000).enter_url("abc_-"),
            "http://127.0.0.1:5000/enter?k=abc_-"
        );
    }

    #[test]
    fn external_accepts_only_http_and_https() {
        assert_eq!(external("https://example.com/a b"), None);
        assert_eq!(
            external("https://example.com/a%20b").as_deref(),
            Some("https://example.com/a%20b")
        );
        assert_eq!(
            external("HTTP://Example.COM").as_deref(),
            Some("http://example.com/")
        );
        assert_eq!(
            external("http://10.0.0.5:8080/x").as_deref(),
            Some("http://10.0.0.5:8080/x")
        );
        for bad in [
            "",
            "javascript:alert(1)",
            "file:///C:/x",
            "mailto:a@b.c",
            "ms-settings:",
            "data:text/html,x",
            "ftp://x/",
            "https://",
            "http://exa\nmple.com/",
            "\\\\server\\share",
            "C:\\Windows\\notepad.exe",
        ] {
            assert_eq!(external(bad), None, "{bad:?}");
        }
        assert_eq!(
            external("https://x.com/\u{202e}").as_deref(),
            Some("https://x.com/%E2%80%AE")
        );
        assert_eq!(
            external(&format!("https://x.com/{}", "a".repeat(9000))),
            None
        );
    }

    #[test]
    fn enter_is_allowed_once() {
        let mut p = policy();
        assert_eq!(
            p.navigation("http://127.0.0.1:48123/enter?k=t", false),
            Navigation::Allow
        );
        assert_eq!(
            p.navigation("http://127.0.0.1:48123/app/", false),
            Navigation::Allow
        );
        assert_eq!(
            p.navigation("http://127.0.0.1:48123/enter?k=t", false),
            Navigation::Block
        );
        assert_eq!(
            p.navigation("http://127.0.0.1:48123/app/settings", false),
            Navigation::Allow
        );
    }

    #[test]
    fn history_navigation_is_blocked() {
        let mut p = policy();
        assert_eq!(
            p.navigation("http://127.0.0.1:48123/app/", true),
            Navigation::Block
        );
    }

    #[test]
    fn other_origins_go_to_the_browser() {
        let mut p = policy();
        assert_eq!(
            p.navigation("https://github.com/x", false),
            Navigation::Browser("https://github.com/x".into())
        );
        assert_eq!(
            p.navigation("https://github.com/x", true),
            Navigation::Browser("https://github.com/x".into())
        );
        assert_eq!(p.navigation("file:///C:/", false), Navigation::Block);
        assert_eq!(p.navigation("about:blank", false), Navigation::Block);
        assert_eq!(
            p.navigation("http://127.0.0.1:9/x", false),
            Navigation::Browser("http://127.0.0.1:9/x".into())
        );
    }

    #[test]
    fn new_windows_never_open_inside() {
        let p = policy();
        assert_eq!(
            p.new_window("http://127.0.0.1:48123/app/"),
            Navigation::Block
        );
        assert_eq!(
            p.new_window("https://example.com/"),
            Navigation::Browser("https://example.com/".into())
        );
        assert_eq!(p.new_window("javascript:void(0)"), Navigation::Block);
    }

    #[test]
    fn open_refuses_the_own_origin() {
        let p = policy();
        assert_eq!(p.open("http://127.0.0.1:48123/api/me"), None);
        assert_eq!(
            p.open("https://example.com/docs").as_deref(),
            Some("https://example.com/docs")
        );
    }
}
