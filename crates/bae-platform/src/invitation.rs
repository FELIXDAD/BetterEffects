//! A fragment is data, never a path, command, credential or request URL.
//! Parsing this type must not resolve a name, open a socket or read a file.
//! Before using it the caller shows all destinations and obtains consent.
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

#[cfg(any(windows, target_os = "macos"))]
pub mod host;
pub mod routes;
#[cfg(any(windows, target_os = "macos"))]
pub mod tls;

const WEB: &str = "https://rimlight.studio/join#";
const APP: &str = "bae://join#";
const LIMIT: usize = 1024;

#[derive(Clone)]
pub struct Invitation {
    pub project: String,
    pub addresses: Vec<String>,
    /// Hex-encoded SHA-256 of SubjectPublicKeyInfo, pinned before redemption.
    pub fingerprint: String,
    pub ticket: String,
}

impl std::fmt::Debug for Invitation {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Invitation").finish_non_exhaustive()
    }
}

pub(crate) fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// Recheck resolved names against this policy too, on the connection thread.
pub fn usable_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            !v.is_loopback()
                && !v.is_link_local()
                && !v.is_multicast()
                && !v.is_broadcast()
                && v.octets()[0] != 0
                && v.octets()[0] < 240
        }
        IpAddr::V6(v) => {
            !v.is_loopback()
                && !v.is_unspecified()
                && !v.is_multicast()
                && !v.is_unicast_link_local()
        }
    }
}

pub(crate) fn authority(s: &str) -> bool {
    if let Ok(addr) = s.parse::<SocketAddr>() {
        return addr.port() != 0 && usable_ip(addr.ip()) && addr.to_string() == s;
    }
    let Some((host, port)) = s.rsplit_once(':') else {
        return false;
    };
    // Reject abbreviated, octal and hexadecimal IP lookalikes. DNS names
    // must be fully qualified and end in a non-numeric label.
    host.len() <= 253
        && host
            .rsplit_once('.')
            .is_some_and(|(_, last)| last.as_bytes().first().is_some_and(u8::is_ascii_alphabetic))
        && !host.ends_with(".localhost")
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && !port.starts_with('0')
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok()
}

/// The first name is the server the owner trusts via system TLS. Every
/// additional route must present that same public key before use.
pub fn server_addresses(input: &str) -> Option<Vec<String>> {
    if input.len() > LIMIT {
        return None;
    }
    let mut result = Vec::new();
    for field in input.strip_prefix("wss://")?.split([',', '，']) {
        let field = field.trim().trim_end_matches('/');
        let address = if field.ends_with(']') || !field.contains(':') {
            format!("{field}:443")
        } else {
            field.to_owned()
        };
        if result.len() >= 3 || !authority(&address) || result.contains(&address) {
            return None;
        }
        result.push(address);
    }
    Some(result)
}

impl Invitation {
    /// One version, one field order. No userinfo, request query, escaping of
    /// separators, optional credentials, duplicate keys or implicit ports.
    pub fn parse(input: &str) -> Option<Self> {
        if input.len() > LIMIT || !input.is_ascii() {
            return None;
        }
        let fragment = input
            .strip_prefix(WEB)
            .or_else(|| input.strip_prefix(APP))?;
        let mut fields = fragment.strip_prefix("v=1&")?.split('&');
        let project = fields.next()?.strip_prefix("project=")?;
        let fingerprint = fields.next()?.strip_prefix("fp=")?;
        let ticket = fields.next()?.strip_prefix("ticket=")?;
        let via = fields.next()?.strip_prefix("via=")?;
        if fields.next().is_some()
            || !hex(fingerprint)
            || !hex(ticket)
            || !(1..=64).contains(&project.len())
            || !project
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
        let mut addresses = Vec::new();
        for address in via.split(',') {
            // Escape only the brackets of a canonical IPv6 literal.
            let value = address.replace("%5B", "[").replace("%5D", "]");
            if addresses.len() == 3 || !authority(&value) || addresses.contains(&value) {
                return None;
            }
            addresses.push(value)
        }
        Some(Self {
            project: project.into(),
            fingerprint: fingerprint.into(),
            ticket: ticket.into(),
            addresses,
        })
    }

    pub fn web_link(&self) -> String {
        let via = self
            .addresses
            .join(",")
            .replace('[', "%5B")
            .replace(']', "%5D");
        format!(
            "{WEB}v=1&project={}&fp={}&ticket={}&via={via}",
            self.project, self.fingerprint, self.ticket
        )
    }
}

/// Keep even a malformed custom URL away from file import and recent items.
pub fn custom_url(path: &Path) -> bool {
    path.as_os_str()
        .as_encoded_bytes()
        .get(..4)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"bae:"))
}

/// None for ordinary launches. Some(None) is a rejected URL, not a file.
pub fn incoming(paths: &[PathBuf]) -> Option<Option<Invitation>> {
    if !paths.iter().any(|p| custom_url(p)) {
        return None;
    }
    Some(match paths {
        [p] => p.to_str().and_then(Invitation::parse),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fragment() -> String {
        format!(
            "v=1&project=film&fp={}&ticket={}&via=192.168.1.4:7341,100.64.1.4:7341,studio.test:443",
            "a".repeat(64),
            "f".repeat(64)
        )
    }

    #[test]
    fn invitation_never_places_a_ticket_before_the_fragment() {
        let link = format!("https://rimlight.studio/join#{}", fragment());
        let Some(value) = Invitation::parse(&link) else {
            panic!("unrecognized invitation")
        };
        assert!(value.web_link() == link);
        assert!(value.addresses.len() == 3 && value.project == "film");
        let from_app = Invitation::parse(&format!("bae://join#{}", fragment())).unwrap();
        assert!(from_app.web_link() == link);
        assert!(!format!("{from_app:?}").contains("studio.test"));
        assert!(!format!("{from_app:?}").contains(&"f".repeat(64)));
    }

    #[test]
    fn rejects_extra_fields_address_confusion_and_multiple_launch_arguments() {
        let good = format!("bae://join#{}", fragment());
        assert!(Invitation::parse(&good).is_some());
        for malformed in [
            good.replace("bae://join#", "https://rimlight.studio.fake/join#"),
            good.replace("bae://join#", "https://rimlight.studio/join?"),
            good.replace("bae://join#", "bae://join?"),
            good.replace("film", "../film"),
            good.replace("film", &"x".repeat(65)),
            good.replace("film", "film&project=extra"),
            good.replace("v=1", "v=2"),
            good.replace("ticket=", "ticket=g"),
            good.replace("fp=", "fp=%"),
            good.replace("studio.test:443", "studio.test:0"),
            good.replace("studio.test:443", "test@host:80"),
            good.replace("studio.test:443", "studio.test:443/path"),
            good.replace("studio.test:443", "studio.test:443,host:443"),
            good.replace("studio.test:443", "192.168.1.4:7341"),
            good.replace("studio.test:443", "127.0.0.1:22"),
            good.replace("studio.test:443", "[::ffff:127.0.0.1]:22"),
            good.replace("studio.test:443", "169.254.169.254:80"),
            good.replace("studio.test:443", "0x7f000001:80"),
            format!("{good}&token=hidden"),
            format!("{good}#another"),
            format!("{good}\n"),
            format!("{good}{}", "x".repeat(2048)),
        ] {
            assert!(Invitation::parse(&malformed).is_none())
        }
        assert!(matches!(
            incoming(&[PathBuf::from(&good), PathBuf::from("extra.bae")]),
            Some(None)
        ));
        assert!(incoming(&[PathBuf::from("ordinary.bae")]).is_none());
    }
}

#[cfg(test)]
mod server_tests {
    #[test]
    fn one_server_accepts_up_to_three_distinct_authorities() {
        let parse = super::server_addresses;
        let result = parse("wss://studio.test,192.168.20.2:8431，100.78.1.3:7341").unwrap();
        assert_eq!(
            result,
            ["studio.test:443", "192.168.20.2:8431", "100.78.1.3:7341"]
        );
        assert_eq!(parse("wss://[fd00::1]").unwrap(), ["[fd00::1]:443"]);
        for value in [
            "ws://studio.test",
            "wss://studio.test,studio.test:443",
            "wss://127.0.0.1",
            "wss://studio.test,",
            "wss://a.test,b.test,c.test,d.test",
            "wss://studio.test/?token=abc",
            "wss://studio.test,https://b.test",
            "wss://studio.test,192.168.1.4:0",
        ] {
            assert!(parse(value).is_none());
        }
    }
}
