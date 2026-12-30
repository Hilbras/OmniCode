//! DNS pinning unit tests (spec 0031c).

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use omnicode_egress::{DnsPinner, EgressError, HostResolver, normalize_host};

struct FakeResolver {
    responses: Mutex<VecDeque<Result<Vec<IpAddr>, EgressError>>>,
    calls: Mutex<Vec<(String, u16)>>,
}

impl FakeResolver {
    fn new(responses: Vec<Result<Vec<IpAddr>, EgressError>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<(String, u16)> {
        self.calls.lock().unwrap().clone()
    }
}

impl HostResolver for FakeResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, EgressError> {
        self.calls.lock().unwrap().push((host.to_string(), port));
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(EgressError::Unresolved(host.to_string())))
    }
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn resolves_once_and_reuses_pinned_address() {
    let resolver = FakeResolver::new(vec![
        Ok(vec![ip("93.184.216.34")]),
        // A later DNS answer pointing at loopback (rebinding) is never consulted.
        Ok(vec![ip("127.0.0.1")]),
    ]);
    let pinner = DnsPinner::with_resolver(false, resolver.clone());
    let first = pinner.pin("Example.COM.", 443).unwrap();
    let second = pinner.pin("example.com", 443).unwrap();
    assert_eq!(first, second);
    assert_eq!(first[0].ip(), ip("93.184.216.34"));
    assert_eq!(first[0].port(), 443);
    assert_eq!(resolver.calls(), vec![("example.com".to_string(), 443)]);
    assert_eq!(
        pinner.cached("EXAMPLE.com"),
        Some(vec![ip("93.184.216.34")])
    );
    pinner.clear();
    assert!(pinner.cached("example.com").is_none());
}

#[test]
fn refuses_private_resolution_unless_allowed() {
    let resolver = FakeResolver::new(vec![Ok(vec![ip("10.0.0.7")])]);
    let strict = DnsPinner::with_resolver(false, resolver.clone());
    let err = strict.pin("internal.example.com", 80).unwrap_err();
    assert!(matches!(err, EgressError::PrivateNetwork(_)), "{err}");

    let resolver = FakeResolver::new(vec![Ok(vec![ip("10.0.0.7")])]);
    let local = DnsPinner::with_resolver(true, resolver);
    let pinned = local.pin("internal.example.com", 80).unwrap();
    assert_eq!(pinned[0].ip(), ip("10.0.0.7"));
}

#[test]
fn literal_ips_and_unresolved_hosts() {
    let pinner = DnsPinner::with_resolver(
        false,
        FakeResolver::new(vec![Ok(vec![ip("93.184.216.34")])]),
    );
    let public = pinner.pin("93.184.216.34", 443).unwrap();
    assert_eq!(public[0].ip(), ip("93.184.216.34"));
    let v6 = pinner
        .pin("[2606:2800:220:1:248:1893:25c8:1946]", 443)
        .unwrap();
    assert!(v6[0].is_ipv6());
    assert!(matches!(
        pinner.pin("127.0.0.1", 80),
        Err(EgressError::PrivateNetwork(_))
    ));
    assert!(matches!(
        pinner.pin("169.254.169.254", 80),
        Err(EgressError::PrivateNetwork(_))
    ));
    assert!(matches!(
        pinner.pin("::1", 80),
        Err(EgressError::PrivateNetwork(_))
    ));
    assert!(matches!(pinner.pin("", 80), Err(EgressError::NoHost(_))));
    let missing = DnsPinner::with_resolver(false, FakeResolver::new(Vec::new()));
    assert!(matches!(
        missing.pin("does-not-exist.example", 80),
        Err(EgressError::Unresolved(_))
    ));
}

#[test]
fn host_normalization_and_empty_resolution() {
    assert_eq!(normalize_host(" Example.COM. "), "example.com");
    assert_eq!(normalize_host("[::1]"), "::1");
    assert_eq!(normalize_host("127.0.0.1."), "127.0.0.1");
    let pinner = DnsPinner::with_resolver(false, FakeResolver::new(vec![Ok(Vec::new())]));
    assert!(matches!(
        pinner.pin("empty.example", 443),
        Err(EgressError::Unresolved(_))
    ));
}
