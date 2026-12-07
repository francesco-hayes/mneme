//! Which servers notes may go to, and how Settings names them.

use core::net::{Ipv4Addr, Ipv6Addr};
use std::fmt;

use ureq::http::Uri;

use crate::error::ChatError;

/// Where a host is, for the HTTPS rule and the approval rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostKind {
    /// This Mac: `localhost`, `127.0.0.0/8` or `::1`. Plain HTTP is allowed
    /// and no approval is needed, but before each request the server must
    /// turn out to be a program of the current user (see `peer`).
    Loopback,
    /// The local network: `10.*`, `172.16–31.*`, `192.168.*` or a `*.local`
    /// name. Plain HTTP is allowed; approval is needed.
    Private,
    /// Anything else, including names that merely look local and IPv6
    /// addresses other than `::1`. HTTPS is required; approval is needed.
    Public,
}

/// Classifies a host name or IP address literal (IPv6 with or without
/// brackets). Case and one trailing dot are ignored.
///
/// Only literal addresses count as private: a name such as `nas.home` is
/// public even if it resolves to `192.168.1.2`, because what it resolves to
/// can change without the user seeing it. `*.local` names are the one
/// exception, since multicast DNS answers them only on the local network.
pub fn host_kind(host: &str) -> HostKind {
    let host = normalize_host(host);
    if host == "localhost" {
        return HostKind::Loopback;
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        let [a, b, _, _] = ip.octets();
        return if ip.is_loopback() {
            HostKind::Loopback
        } else if a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168) {
            HostKind::Private
        } else {
            HostKind::Public
        };
    }
    if let Ok(ip) = host.parse::<Ipv6Addr>() {
        return if ip.is_loopback() {
            HostKind::Loopback
        } else {
            HostKind::Public
        };
    }
    match host.strip_suffix(".local") {
        Some(name) if !name.is_empty() && !name.ends_with('.') => HostKind::Private,
        _ => HostKind::Public,
    }
}

/// Lowercase, without IPv6 brackets and without one trailing dot.
pub(crate) fn normalize_host(host: &str) -> String {
    let host = host.trim();
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    let host = host.strip_suffix('.').unwrap_or(host);
    host.to_ascii_lowercase()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn as_str(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
        }
    }
}

/// A URL checked against the HTTPS rule: scheme, normalized host and port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    pub(crate) scheme: Scheme,
    /// Normalized with [`normalize_host`].
    pub(crate) host: String,
    /// The port if the URL names one.
    pub(crate) port: Option<u16>,
}

impl Origin {
    /// `host` or `host:port`, IPv6 in brackets.
    pub(crate) fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        match self.port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        }
    }
}

/// Parses an absolute `http` or `https` URL and applies the HTTPS rule.
/// Returns the origin and the path (without query).
pub(crate) fn parse_absolute(input: &str) -> Result<(Origin, String), ChatError> {
    let (origin, path) = parse_origin(input)?;
    check_https(&origin)?;
    Ok((origin, path))
}

/// Fails with [`ChatError::InsecureUrl`] for plain HTTP to a public host.
pub(crate) fn check_https(origin: &Origin) -> Result<(), ChatError> {
    if origin.scheme == Scheme::Http && host_kind(&origin.host) == HostKind::Public {
        return Err(ChatError::InsecureUrl {
            host: origin.host.clone(),
        });
    }
    Ok(())
}

/// Parses an absolute `http` or `https` URL without applying the HTTPS rule.
pub(crate) fn parse_origin(input: &str) -> Result<(Origin, String), ChatError> {
    let invalid = |reason: &str| ChatError::InvalidUrl {
        reason: reason.to_owned(),
    };
    let input = input.trim();
    if input.is_empty() {
        return Err(invalid("it is empty"));
    }
    let uri: Uri = input
        .parse()
        .map_err(|_| invalid("it is not a URL Mneme can read"))?;
    let scheme = match uri.scheme_str() {
        Some(s) if s.eq_ignore_ascii_case("https") => Scheme::Https,
        Some(s) if s.eq_ignore_ascii_case("http") => Scheme::Http,
        _ => return Err(invalid("it must start with http:// or https://")),
    };
    let authority = uri.authority().ok_or_else(|| invalid("it has no host"))?;
    if authority.as_str().contains('@') {
        return Err(invalid("it must not contain a user name or password"));
    }
    let host = normalize_host(authority.host());
    if host.is_empty() {
        return Err(invalid("it has no host"));
    }
    let port = match authority.port() {
        None => None,
        Some(port) => match port.as_u16() {
            0 => return Err(invalid("its port is not valid")),
            n => Some(n),
        },
    };
    let path = uri.path().to_owned();
    Ok((Origin { scheme, host, port }, path))
}

/// A notes server's base URL that passed the HTTPS rule.
///
/// Accepts the forms servers print, with or without `/v1` and a trailing
/// slash: `http://localhost:1234`, `http://localhost:1234/v1/`,
/// `https://api.example.com/v1`. The API paths are added after `/v1`.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerUrl {
    origin: Origin,
    /// The path before `/v1`, without a trailing slash: usually empty.
    base_path: String,
}

impl ServerUrl {
    /// Parses a base URL as typed in Settings.
    ///
    /// Fails with [`ChatError::InsecureUrl`] for plain HTTP to a host that is
    /// neither this Mac nor on the local network (see [`HostKind`]), and with
    /// [`ChatError::InvalidUrl`] for anything that is not an `http` or
    /// `https` URL with a host, or that has a user name, password or query.
    pub fn parse(input: &str) -> Result<ServerUrl, ChatError> {
        if input.contains(['?', '#']) {
            return Err(ChatError::InvalidUrl {
                reason: "a server URL has no query or fragment".to_owned(),
            });
        }
        let (origin, path) = parse_absolute(input)?;
        let path = path.trim_end_matches('/');
        let path = path.strip_suffix("/v1").unwrap_or(path);
        let base_path = path.trim_end_matches('/').to_owned();
        Ok(ServerUrl { origin, base_path })
    }

    /// The host, lowercase, without brackets or port. API keys and approvals
    /// are keyed by this.
    pub fn host(&self) -> &str {
        &self.origin.host
    }

    /// Where the host is.
    pub fn kind(&self) -> HostKind {
        host_kind(&self.origin.host)
    }

    /// The full URL of an API path under `/v1`, e.g. `endpoint("models")`.
    pub(crate) fn endpoint(&self, path: &str) -> String {
        format!(
            "{}://{}{}/v1/{path}",
            self.origin.scheme.as_str(),
            self.origin.authority(),
            self.base_path
        )
    }
}

impl fmt::Debug for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ServerUrl({self})")
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}://{}{}",
            self.origin.scheme.as_str(),
            self.origin.authority(),
            self.base_path
        )
    }
}

/// The line Settings shows for a server: "Stays on this Mac (localhost:1234)"
/// for loopback, otherwise "Sent to api.example.com" (with the port when the
/// URL names one).
pub fn describe_destination(base_url: &str) -> Result<String, ChatError> {
    let url = ServerUrl::parse(base_url)?;
    let authority = url.origin.authority();
    Ok(match url.kind() {
        HostKind::Loopback => format!("Stays on this Mac ({authority})"),
        HostKind::Private | HostKind::Public => format!("Sent to {authority}"),
    })
}

/// True when the user must be asked before notes go to `base_url`: for any
/// host that is not this Mac and not in `approved_hosts`. Hosts are compared
/// as [`ServerUrl::host`] gives them (case and port ignored). A URL that does
/// not parse needs approval.
pub fn needs_approval(base_url: &str, approved_hosts: &[String]) -> bool {
    let Ok(url) = ServerUrl::parse(base_url) else {
        return true;
    };
    if url.kind() == HostKind::Loopback {
        return false;
    }
    !approved_hosts
        .iter()
        .any(|approved| normalize_host(approved) == url.origin.host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(host: &str) -> HostKind {
        host_kind(host)
    }

    #[test]
    fn loopback_hosts() {
        for host in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "127.0.0.1",
            "127.255.255.254",
            "::1",
            "[::1]",
        ] {
            assert_eq!(kind(host), HostKind::Loopback, "{host}");
        }
    }

    #[test]
    fn private_ranges_and_their_edges() {
        for host in [
            "10.0.0.0",
            "10.255.255.255",
            "172.16.0.0",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.0.0",
            "192.168.255.255",
            "nas.local",
            "Studio-Mac.LOCAL",
            "a.b.local.",
        ] {
            assert_eq!(kind(host), HostKind::Private, "{host}");
        }
        for host in [
            "172.15.255.255",
            "172.32.0.0",
            "11.0.0.1",
            "9.255.255.255",
            "192.167.1.1",
            "192.169.0.1",
            "169.254.1.1",
            "8.8.8.8",
            "0.0.0.0",
            // Names that only look private or local.
            "10.example.com",
            "192.168.1.1.nip.io",
            "local",
            ".local",
            "notlocal",
            "nas.local.example.com",
            "localhost.example.com",
            // Short and odd IPv4 forms are names, not addresses, so public.
            "10.1",
            "010.0.0.1",
            // IPv6 other than loopback.
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "api.example.com",
        ] {
            assert_eq!(kind(host), HostKind::Public, "{host}");
        }
    }

    #[test]
    fn https_rule() {
        for ok in [
            "http://localhost:1234",
            "http://127.0.0.1:8080/v1",
            "http://[::1]:11434",
            "http://10.0.0.5:8000",
            "http://172.16.0.1",
            "http://172.31.255.255:1234",
            "http://192.168.1.20:1234/v1/",
            "http://studio.local:1234",
            "https://api.example.com/v1",
            "https://8.8.8.8",
            "HTTPS://API.EXAMPLE.COM",
        ] {
            assert!(ServerUrl::parse(ok).is_ok(), "{ok}");
        }
        for (url, host) in [
            ("http://api.example.com/v1", "api.example.com"),
            ("http://172.15.0.1:1234", "172.15.0.1"),
            ("http://172.32.0.1:1234", "172.32.0.1"),
            ("http://8.8.8.8", "8.8.8.8"),
            ("http://10.example.com", "10.example.com"),
            ("http://[fd00::1]:8080", "fd00::1"),
            ("HTTP://Example.COM", "example.com"),
        ] {
            assert_eq!(
                ServerUrl::parse(url),
                Err(ChatError::InsecureUrl {
                    host: host.to_owned()
                }),
                "{url}"
            );
        }
    }

    #[test]
    fn malformed_urls_are_refused() {
        for url in [
            "",
            "   ",
            "localhost:1234",
            "ftp://localhost",
            "file:///etc/hosts",
            "https://",
            "http://user:secret@localhost:1234",
            "https://user@api.example.com",
            "http://localhost:1234/v1?x=1",
            "http://localhost:1234/#frag",
            "http://localhost:0",
            "not a url",
        ] {
            assert!(
                matches!(ServerUrl::parse(url), Err(ChatError::InvalidUrl { .. })),
                "{url}: {:?}",
                ServerUrl::parse(url)
            );
        }
    }

    #[test]
    fn endpoints_with_and_without_v1() {
        for input in [
            "http://localhost:1234",
            "http://localhost:1234/",
            "http://localhost:1234/v1",
            "http://localhost:1234/v1/",
            " http://LOCALHOST:1234/v1 ",
        ] {
            let url = ServerUrl::parse(input).unwrap();
            assert_eq!(url.endpoint("models"), "http://localhost:1234/v1/models");
            assert_eq!(url.host(), "localhost");
        }
        let url = ServerUrl::parse("https://example.com/proxy/v1").unwrap();
        assert_eq!(
            url.endpoint("chat/completions"),
            "https://example.com/proxy/v1/chat/completions"
        );
        let url = ServerUrl::parse("http://[::1]:8080").unwrap();
        assert_eq!(url.endpoint("models"), "http://[::1]:8080/v1/models");
        assert_eq!(url.host(), "::1");
    }

    #[test]
    fn destination_lines() {
        let d = |u: &str| describe_destination(u).unwrap();
        assert_eq!(
            d("http://localhost:1234/v1"),
            "Stays on this Mac (localhost:1234)"
        );
        assert_eq!(
            d("http://127.0.0.1:8080"),
            "Stays on this Mac (127.0.0.1:8080)"
        );
        assert_eq!(d("http://[::1]:11434"), "Stays on this Mac ([::1]:11434)");
        assert_eq!(d("http://localhost"), "Stays on this Mac (localhost)");
        assert_eq!(d("https://api.example.com/v1"), "Sent to api.example.com");
        assert_eq!(
            d("https://API.example.com:8443"),
            "Sent to api.example.com:8443"
        );
        assert_eq!(d("http://192.168.1.20:1234"), "Sent to 192.168.1.20:1234");
        assert_eq!(d("http://studio.local:1234"), "Sent to studio.local:1234");
        assert!(matches!(
            describe_destination("http://api.example.com"),
            Err(ChatError::InsecureUrl { .. })
        ));
    }

    #[test]
    fn approval() {
        let approved = vec!["API.example.com".to_owned(), "192.168.1.20".to_owned()];
        assert!(!needs_approval("http://localhost:1234", &[]));
        assert!(!needs_approval("http://127.0.0.1:1", &[]));
        assert!(!needs_approval("http://[::1]:1", &[]));
        // Private hosts are not this Mac: they need approval too.
        assert!(needs_approval("http://192.168.1.21:1234", &approved));
        assert!(!needs_approval("http://192.168.1.20:9999", &approved));
        assert!(needs_approval("http://studio.local:1234", &approved));
        assert!(!needs_approval("https://api.example.com/v1", &approved));
        assert!(!needs_approval("https://api.example.com:8443", &approved));
        // A new host asks again, including one that only starts or ends the same.
        assert!(needs_approval(
            "https://api.example.com.evil.test",
            &approved
        ));
        assert!(needs_approval("https://evilapi.example.com", &approved));
        assert!(needs_approval("https://other.example.com", &approved));
        // A URL that does not parse needs approval (and will be refused anyway).
        assert!(needs_approval("http://api.example.com", &approved));
        assert!(needs_approval("nonsense", &approved));
    }
}
