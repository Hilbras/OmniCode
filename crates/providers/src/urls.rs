//! Base-URL validation + provider id derivation (shared rules, old TUI parity).
//!
//! A custom provider is just a built-in whose endpoint was supplied by hand:
//! `http://` is accepted only for local hosts (loopback/RFC1918/link-local/
//! `.local`) unless `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1` is set.

use std::net::IpAddr;

/// Outcome of validating a user-entered base URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseUrlCheck {
    Ok(String),
    Err(String),
}

impl BaseUrlCheck {
    pub fn ok(self) -> Result<String, String> {
        match self {
            BaseUrlCheck::Ok(url) => Ok(url),
            BaseUrlCheck::Err(reason) => Err(reason),
        }
    }
}

/// Validate a base URL, returning the trimmed URL or a sentence fragment
/// (callers prefix it: `Base URL <reason>`).
pub fn parse_base_url(raw: &str) -> BaseUrlCheck {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return BaseUrlCheck::Err("cannot be empty.".into());
    }
    let Ok(parsed) = omnicode_egress::Url::parse(trimmed) else {
        return BaseUrlCheck::Err(format!("\"{trimmed}\" is not a valid URL."));
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return BaseUrlCheck::Err(format!("must be http(s), got \"{}:\".", parsed.scheme()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return BaseUrlCheck::Err("must not embed a username or password.".into());
    }
    if parsed.scheme() == "http"
        && !is_local_host(parsed.host_str().unwrap_or(""))
        && std::env::var("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP").unwrap_or_default() != "1"
    {
        let host = parsed.host_str().unwrap_or("");
        return BaseUrlCheck::Err(format!(
            "must be https, or http on a local host ({host} is neither). \
             Set OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1 to allow it anyway."
        ));
    }
    BaseUrlCheck::Ok(trimmed.to_string())
}

/// Whether a host can only be reached on the local machine / local network.
pub fn is_local_host(hostname: &str) -> bool {
    let host = hostname
        .to_ascii_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if host == "localhost" || host == "::1" || host == "0.0.0.0" || host == "::" {
        return true;
    }
    if host.ends_with(".localhost") || host.ends_with(".local") {
        return true;
    }
    if host.contains(':') {
        return is_private_ipv6(&host);
    }
    is_private_ipv4(&host)
}

fn is_private_ipv4(hostname: &str) -> bool {
    let octets: Vec<&str> = hostname.split('.').collect();
    if octets.len() != 4 {
        return false;
    }
    let mut values = [0u8; 4];
    for (i, part) in octets.iter().enumerate() {
        if part.is_empty() || part.len() > 3 || !part.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        let Ok(n) = part.parse::<u16>() else {
            return false;
        };
        if n > 255 {
            return false;
        }
        values[i] = n as u8;
    }
    let [a, b, _, _] = values;
    a == 127
        || a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 169 && b == 254)
}

fn is_private_ipv6(hostname: &str) -> bool {
    let bare = hostname.split('%').next().unwrap_or(hostname);
    let hextets: Vec<&str> = bare.split(':').collect();
    if hextets.len() < 2 {
        return false;
    }
    // `::ffff:a00:1` (URL-normalized IPv4-mapped) → dotted quad.
    if hextets.first() == Some(&"")
        && hextets.get(1) == Some(&"")
        && hextets.get(2) == Some(&"ffff")
    {
        let high = u32::from_str_radix(
            hextets
                .get(hextets.len().saturating_sub(2))
                .copied()
                .unwrap_or(""),
            16,
        );
        let low = u32::from_str_radix(hextets.last().copied().unwrap_or(""), 16);
        if let (Ok(high), Ok(low)) = (high, low) {
            return is_private_ipv4(&format!(
                "{}.{}.{}.{}",
                (high >> 8) & 0xff,
                high & 0xff,
                (low >> 8) & 0xff,
                low & 0xff
            ));
        }
    }
    let Some(first) = hextets.first().filter(|h| !h.is_empty()) else {
        return false;
    };
    let Ok(bits) = u32::from_str_radix(first, 16) else {
        return false;
    };
    (bits & 0xfe00) == 0xfc00 || (bits & 0xffc0) == 0xfe80
}

/// Parse an IP string for tests/hosts.
pub fn is_local_ip(ip: IpAddr) -> bool {
    omnicode_egress::is_private_ip(ip)
}

/// `deriveProviderId`: hostname-derived slug (`api.example.com` → `api-example`,
/// non-default port kept, `www` dropped, public suffix dropped), with `-2`,
/// `-3` suffixing when already taken.
pub fn derive_provider_id(base_url: &str, taken: &[String]) -> String {
    let base = id_slug(base_url);
    if !taken.iter().any(|t| t == &base) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !taken.iter().any(|t| t == &candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn id_slug(base_url: &str) -> String {
    let Ok(parsed) = omnicode_egress::Url::parse(base_url) else {
        return "custom".into();
    };
    let hostname = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let labels: Vec<&str> = hostname
        .split('.')
        .filter(|l| !l.is_empty() && *l != "www")
        .collect();
    let keep_suffix = labels.len() <= 1
        || !labels
            .last()
            .map(|l| l.chars().all(|c| c.is_ascii_alphabetic()))
            .unwrap_or(false);
    let host: Vec<&str> = if keep_suffix {
        labels.clone()
    } else {
        labels[..labels.len() - 1].to_vec()
    };
    let mut parts: Vec<String> = host.iter().map(|s| s.to_string()).collect();
    if let Some(port) = parsed.port() {
        parts.push(port.to_string());
    }
    let joined = parts.join("-");
    let slug: String = joined
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-').to_string();
    let collapsed = collapse_dashes(&trimmed);
    if collapsed.is_empty() {
        "custom".into()
    } else {
        collapsed
    }
}

fn collapse_dashes(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in s.chars() {
        if c == '-' {
            if !last_dash {
                out.push(c);
            }
            last_dash = true;
        } else {
            out.push(c);
            last_dash = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_and_local_http() {
        assert_eq!(
            parse_base_url(" https://api.example.com/v1 ").ok().unwrap(),
            "https://api.example.com/v1"
        );
        assert!(parse_base_url("http://localhost:11434/v1").ok().is_ok());
        assert!(parse_base_url("http://127.0.0.1:8080/v1").ok().is_ok());
        assert!(parse_base_url("http://192.168.1.5:8080/v1").ok().is_ok());
        assert!(parse_base_url("http://mybox.local/v1").ok().is_ok());
    }

    #[test]
    fn rejects_bad_urls() {
        assert!(parse_base_url("").ok().is_err());
        assert!(parse_base_url("not a url").ok().is_err());
        assert!(parse_base_url("ftp://example.com").ok().is_err());
        assert!(
            parse_base_url("https://user:key@example.com/v1")
                .ok()
                .is_err()
        );
        let err = parse_base_url("http://example.com/v1").ok().unwrap_err();
        assert!(err.contains("https"), "{err}");
        assert!(
            err.contains("OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP"),
            "{err}"
        );
    }

    #[test]
    fn derives_ids_like_the_old_tui() {
        let none: Vec<String> = vec![];
        assert_eq!(
            derive_provider_id("https://api.example.com/v1", &none),
            "api-example"
        );
        assert_eq!(
            derive_provider_id("http://localhost:11434/v1", &none),
            "localhost-11434"
        );
        assert_eq!(
            derive_provider_id("https://127.0.0.1:8080/v1", &none),
            "127-0-0-1-8080"
        );
        assert_eq!(
            derive_provider_id("https://router.bynara.id/v1", &none),
            "router-bynara"
        );
        let taken = vec!["api-example".to_string(), "api-example-2".to_string()];
        assert_eq!(
            derive_provider_id("https://api.example.com/v1", &taken),
            "api-example-3"
        );
    }
}
