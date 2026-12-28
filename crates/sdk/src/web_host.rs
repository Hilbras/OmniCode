//! Egress-backed host implementations for host-provided network tools (0021f).
//!
//! `EgressFetchUrlPort` fetches through `omnicode-egress` (policy-checked
//! redirects, SSRF/private-network refusal, response-size cap) and converts
//! HTML to plain text; the tool itself never makes network requests.

use async_trait::async_trait;
use omnicode_egress::{EgressClient, EgressPolicy, HeaderMap};
use omnicode_tools::builtins::{html_to_text, validate_url};
use omnicode_tools::limits::{FETCH_URL_DEFAULT_MAX_CHARS, FETCH_URL_MAX_CHARS};
use omnicode_tools::{FetchUrlPort, FetchUrlRequest, FetchUrlResponse};

pub struct EgressFetchUrlPort {
    client: EgressClient,
    max_chars: usize,
}

impl EgressFetchUrlPort {
    /// Build a fetch port over the given egress policy (strict by default).
    pub fn new(policy: EgressPolicy) -> Result<Self, String> {
        let client = EgressClient::new(policy).map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            max_chars: FETCH_URL_DEFAULT_MAX_CHARS,
        })
    }

    /// Override the extracted-text character budget (clamped to the maximum).
    pub fn with_max_chars(mut self, max_chars: usize) -> Self {
        self.max_chars = max_chars.clamp(1, FETCH_URL_MAX_CHARS);
        self
    }
}

#[async_trait]
impl FetchUrlPort for EgressFetchUrlPort {
    async fn fetch(&self, request: FetchUrlRequest) -> Result<FetchUrlResponse, String> {
        validate_url(&request.url)?;
        let response = self
            .client
            .get_json(&request.url, &HeaderMap::new())
            .await
            .map_err(|e| e.to_string())?;
        let content_type = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map(|(_, value)| value.clone());
        let looks_html = content_type
            .as_deref()
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("html"))
            || response.body.trim_start().starts_with('<');
        let (text, extracted) = if looks_html {
            (html_to_text(&response.body), true)
        } else {
            (response.body, false)
        };
        let chars = text.chars().count();
        let truncated = chars > self.max_chars;
        let text = if truncated {
            text.chars().take(self.max_chars).collect()
        } else {
            text
        };
        Ok(FetchUrlResponse {
            url: request.url,
            status: response.status,
            content_type,
            text,
            extracted,
            truncated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html_server(body: &str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = body.to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/page")
    }

    #[tokio::test]
    async fn extracts_html_caps_text_and_respects_strict_policy() {
        let url = html_server(
            "<html><script>bad()</script><body><h1>Hello</h1><p>World &amp; friends</p></body></html>",
        );
        let port = EgressFetchUrlPort::new(EgressPolicy::local())
            .unwrap()
            .with_max_chars(11);
        let response = port.fetch(FetchUrlRequest { url }).await.unwrap();
        assert_eq!(response.status, 200);
        assert!(response.extracted);
        assert!(response.truncated);
        assert_eq!(response.text.chars().count(), 11);
        assert!(response.text.starts_with("Hello"), "{:?}", response.text);

        let strict = EgressFetchUrlPort::new(EgressPolicy::strict()).unwrap();
        let err = strict
            .fetch(FetchUrlRequest {
                url: "https://127.0.0.1/private".into(),
            })
            .await
            .unwrap_err();
        assert!(err.contains("private network"), "{err}");
        let bad = port
            .fetch(FetchUrlRequest {
                url: "ftp://example.com".into(),
            })
            .await
            .unwrap_err();
        assert!(bad.contains("http"), "{bad}");
    }
}
