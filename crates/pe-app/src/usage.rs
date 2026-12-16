//! Anonymous usage counts, sent to Google Analytics 4 with its Measurement
//! Protocol. TERMS.md (section 6) tells users exactly what is sent; keep the
//! two in step.
//!
//! What goes out: a random install number, that the app started, the app
//! version, the operating system and processor type, and the name of a tool
//! or page action (at most once per name in a session). Never file names,
//! paths, document contents, typed text, pictures or certificate details.
//!
//! The measurement ID and API secret are read at build time from the
//! `PAGEFERN_GA_MEASUREMENT_ID` and `PAGEFERN_GA_API_SECRET` environment
//! variables (the release workflow fills them from repository secrets). A
//! build without them, such as a local build or a fork, sends nothing.
//!
//! Sending happens on a background thread with a short timeout and fails
//! silently, so it never slows the window and the app works offline.

use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MEASUREMENT_ID: Option<&str> = option_env!("PAGEFERN_GA_MEASUREMENT_ID");
const API_SECRET: Option<&str> = option_env!("PAGEFERN_GA_API_SECRET");
const ENDPOINT: &str = "https://www.google-analytics.com/mp/collect";

/// The measurement ID and API secret this build sends with, or `None` when
/// the build has none (or still has the placeholders).
pub(crate) fn keys() -> Option<(&'static str, &'static str)> {
    let id = MEASUREMENT_ID?.trim();
    let secret = API_SECRET?.trim();
    real_keys(id, secret).then_some((id, secret))
}

fn real_keys(id: &str, secret: &str) -> bool {
    id.starts_with("G-") && id.len() > 2 && !id.contains("XXXX") && !secret.is_empty() && !secret.contains("XXXX")
}

/// A new random install number: 32 hex digits, not derived from anything
/// about the computer or the person.
pub(crate) fn new_install_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    (0..2u64)
        .map(|i| {
            // RandomState is seeded from the operating system's random source.
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i);
            h.write_u128(nanos);
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// One count to send.
#[derive(Debug, Clone, PartialEq)]
struct Event {
    name: &'static str,
    param: Option<(&'static str, String)>,
}

/// Queues counts for the background sender. Does nothing in a build without
/// analytics keys.
pub(crate) struct Usage {
    tx: Option<Sender<Event>>,
    /// What has been counted this session, so each is sent once.
    sent: HashSet<(&'static str, &'static str)>,
}

impl Usage {
    /// A counter that sends nothing (used until the terms are accepted, and
    /// in builds without analytics keys).
    pub(crate) fn off() -> Self {
        Self { tx: None, sent: HashSet::new() }
    }

    /// Starts the background sender for this install number, if the build has
    /// analytics keys.
    pub(crate) fn start(install_id: &str) -> Self {
        let Some((id, secret)) = keys() else { return Self::off() };
        if install_id.is_empty() {
            return Self::off();
        }
        let (tx, rx) = mpsc::channel();
        let client = install_id.to_owned();
        let spawned = std::thread::Builder::new()
            .name("usage-counts".into())
            .spawn(move || send_loop(rx, id, secret, client))
            .is_ok();
        Self { tx: spawned.then_some(tx), sent: HashSet::new() }
    }

    /// Called every frame for what is open, so it allocates nothing unless
    /// the count is new.
    fn queue(&mut self, name: &'static str, param: Option<(&'static str, &'static str)>) {
        let Some(tx) = &self.tx else { return };
        if !self.sent.insert((name, param.map_or("", |(_, v)| v))) {
            return;
        }
        // A closed channel only means the sender thread is gone; the count is dropped.
        let _ = tx.send(Event { name, param: param.map(|(k, v)| (k, v.to_owned())) });
    }

    /// The app started (sent once a session).
    pub(crate) fn app_start(&mut self) {
        self.queue("app_start", None);
    }

    /// A tool in the edit pane was picked, by its label, such as "Smart text".
    pub(crate) fn tool(&mut self, label: &'static str) {
        self.queue("tool_used", Some(("tool", label)));
    }

    /// A page or document action was used, by its label, such as "Rotate".
    pub(crate) fn action(&mut self, label: &'static str) {
        self.queue("page_action", Some(("action", label)));
    }
}

fn send_loop(rx: Receiver<Event>, id: &str, secret: &str, client: String) {
    let session = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let agent = agent();
    let url = format!("{ENDPOINT}?measurement_id={id}&api_secret={secret}");
    for event in rx {
        let body = body(&client, session, &event);
        // Offline, blocked or refused: drop the count and carry on.
        let _ = agent.post(&url).content_type("application/json").send(body.as_str());
    }
}

/// An HTTPS client with a short timeout. Windows and macOS use the system's
/// TLS and root certificates; Linux uses rustls with ring and the Mozilla
/// roots (see Cargo.toml).
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(tls_config())
        .timeout_global(Some(Duration::from_secs(8)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

#[cfg(any(windows, target_os = "macos"))]
fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

/// rustls marks ring's provider deprecated only because it lacks
/// post-quantum key exchange, which anonymous counts don't need.
#[cfg(not(any(windows, target_os = "macos")))]
#[allow(deprecated)]
fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .build()
}

/// The Measurement Protocol body for one event.
fn body(client: &str, session: u64, event: &Event) -> String {
    let mut params = format!(
        r#""app_version":{},"os":{},"arch":{},"session_id":"{session}","engagement_time_msec":100"#,
        json(env!("CARGO_PKG_VERSION")),
        json(std::env::consts::OS),
        json(std::env::consts::ARCH),
    );
    if let Some((k, v)) = &event.param {
        params.push_str(&format!(",{}:{}", json(k), json(v)));
    }
    format!(r#"{{"client_id":{},"non_personalized_ads":true,"events":[{{"name":{},"params":{{{params}}}}}]}}"#, json(client), json(event.name))
}

/// A JSON string literal.
fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_send_nothing() {
        assert!(!real_keys("G-XXXXXXXXXX", "secret"));
        assert!(!real_keys("G-ABC123", ""));
        assert!(!real_keys("G-ABC123", "XXXXXXXX"));
        assert!(!real_keys("UA-1", "secret"));
        assert!(real_keys("G-ABC123", "s3cr3t"));
    }

    #[test]
    fn install_ids_are_random_hex() {
        let a = new_install_id();
        let b = new_install_id();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn body_holds_only_the_listed_fields() {
        let e = Event { name: "tool_used", param: Some(("tool", "Smart \"text\"".into())) };
        let b = body("abc", 42, &e);
        assert!(b.starts_with(r#"{"client_id":"abc","#));
        assert!(b.contains(r#""name":"tool_used""#));
        assert!(b.contains(r#""tool":"Smart \"text\"""#));
        assert!(b.contains(r#""session_id":"42""#));
        assert!(b.contains(&format!(r#""os":"{}""#, std::env::consts::OS)));
        assert!(b.ends_with("}}]}"));
    }

    #[test]
    fn each_name_counts_once_a_session() {
        let (tx, rx) = mpsc::channel();
        let mut u = Usage { tx: Some(tx), sent: HashSet::new() };
        u.app_start();
        u.app_start();
        u.tool("Smart text");
        u.tool("Smart text");
        u.tool("Picture");
        u.action("Rotate");
        let got: Vec<Event> = rx.try_iter().collect();
        assert_eq!(got.len(), 4);
        assert_eq!(got[0], Event { name: "app_start", param: None });
    }

    #[test]
    fn off_sends_nothing() {
        let mut u = Usage::off();
        u.app_start();
        u.tool("Smart text");
        assert!(u.sent.is_empty());
    }
}
