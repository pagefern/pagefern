//! Fetching pictures by URL, for hosts the operator allowed.

use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub struct Net {
    /// Allowed hosts, lower case. "*.example.com" allows its subdomains.
    hosts: Vec<String>,
    agent: ureq::Agent,
}

impl Net {
    pub fn new(hosts: Vec<String>) -> Net {
        let config = ureq::Agent::config_builder()
            .tls_config(tls_config())
            .timeout_global(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .user_agent("pagefern-render")
            .build();
        let agent = ureq::Agent::with_parts(config, DefaultConnector::new(), PublicOnly);
        Net { hosts: hosts.into_iter().map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase()).collect(), agent }
    }

    pub fn allows(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.hosts.iter().any(|h| match h.strip_prefix("*.") {
            Some(base) => host.ends_with(&format!(".{base}")),
            None => *h == host,
        })
    }

    /// The body at `url`, at most `limit` bytes.
    pub fn fetch(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        let uri: Uri = url.parse().map_err(|_| "is not a valid web address".to_string())?;
        if uri.scheme_str() != Some("https") {
            return Err("is not an https:// address".into());
        }
        let host = uri.host().unwrap_or_default();
        if !self.allows(host) {
            return Err(format!("is on {host}, which is not allowed (use --allow-net {host})"));
        }
        let resp = self.agent.get(url).call().map_err(|e| format!("could not be fetched: {e}"))?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Err(format!("could not be fetched: the server answered {status}"));
        }
        let mut body = Vec::new();
        resp.into_body().into_reader().take(limit as u64 + 1).read_to_end(&mut body).map_err(|e| format!("could not be fetched: {e}"))?;
        if body.len() > limit {
            return Err(format!("is larger than {} MB", limit >> 20));
        }
        Ok(body)
    }
}

/// Resolves names as usual, then drops every address that isn't on the
/// public internet, so an allowed name can't be pointed at the server's
/// own network.
#[derive(Debug)]
struct PublicOnly;

impl Resolver for PublicOnly {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let all = DefaultResolver::default().resolve(uri, config, timeout)?;
        let mut out = self.empty();
        for a in all.iter().filter(|a| public(a)) {
            out.push(*a);
        }
        if out.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(out) }
    }
}

pub fn public(a: &SocketAddr) -> bool {
    match a.ip() {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_documentation()
                || v.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // shared (CGNAT)
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF
                || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
                || o[0] >= 240)
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return public(&SocketAddr::new(IpAddr::V4(v4), a.port()));
            }
            let s = v.segments();
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link local
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x64 && s[1] == 0xff9b) // NAT64
                || s[0] == 0)
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build()
}

/// rustls marks ring's provider deprecated only because it lacks
/// post-quantum key exchange, which fetching pictures doesn't need.
#[cfg(not(any(windows, target_os = "macos")))]
#[allow(deprecated)]
fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowed_hosts() {
        let n = Net::new(vec!["images.example.com".into(), "*.cdn.example.org".into()]);
        assert!(n.allows("images.example.com"));
        assert!(n.allows("IMAGES.example.com."));
        assert!(!n.allows("example.com"));
        assert!(!n.allows("evil-images.example.com"));
        assert!(n.allows("a.cdn.example.org"));
        assert!(!n.allows("cdn.example.org"));
        assert!(n.fetch("http://images.example.com/x.png", 10).unwrap_err().contains("https"));
        assert!(n.fetch("https://other.example.com/x.png", 10).unwrap_err().contains("not allowed"));
    }

    #[test]
    fn private_addresses_are_refused() {
        for a in ["127.0.0.1:443", "10.1.2.3:443", "192.168.1.1:443", "172.16.0.1:443", "169.254.169.254:80", "100.64.0.1:443", "0.0.0.0:443", "[::1]:443", "[fd00::1]:443", "[fe80::1]:443", "[::ffff:127.0.0.1]:443"] {
            assert!(!public(&a.parse().unwrap()), "{a}");
        }
        for a in ["93.184.216.34:443", "[2606:2800:220:1::]:443"] {
            assert!(public(&a.parse().unwrap()), "{a}");
        }
    }
}
