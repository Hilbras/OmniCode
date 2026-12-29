//! Provider error taxonomy and failure encoding tests.

use omnicode_egress::policy::EgressError;
use omnicode_providers::StreamEvent;
use omnicode_providers::{ModelCallFailure, ProviderError, RetryClass};

#[test]
fn classifies_http_errors_and_retry_after() {
    let err = ProviderError::Http {
        status: 429,
        body: "{\"error\":\"rate limit\",\"retry_after\":3}".into(),
    };
    assert_eq!(err.retry_class(), RetryClass::RateLimit);
    assert_eq!(err.retry_after_ms(), Some(3));

    assert_eq!(
        ProviderError::Http {
            status: 401,
            body: "no".into()
        }
        .retry_class(),
        RetryClass::Auth
    );
    assert_eq!(
        ProviderError::Http {
            status: 400,
            body: "bad".into()
        }
        .retry_class(),
        RetryClass::InvalidRequest
    );
    assert_eq!(
        ProviderError::Http {
            status: 503,
            body: "down".into()
        }
        .retry_class(),
        RetryClass::ProviderInternal
    );
    assert_eq!(
        ProviderError::IncompleteStream.retry_class(),
        RetryClass::IncompleteStream
    );
    assert!(RetryClass::RateLimit.retryable());
    assert!(!RetryClass::Auth.retryable());
    assert!(!RetryClass::ContentFilter.retryable());
}

#[test]
fn encodes_and_decodes_structured_failures() {
    let failure = ModelCallFailure::new(RetryClass::IncompleteStream, "cut off")
        .with_retry_after_ms(Some(250))
        .with_partial(vec![StreamEvent::TextDelta {
            text: "half".into(),
        }]);
    let decoded = ModelCallFailure::decode(&failure.encode());
    assert_eq!(decoded, failure);
    let plain = ModelCallFailure::decode("something odd happened");
    assert_eq!(plain.class, RetryClass::Unknown);
    assert_eq!(plain.message, "something odd happened");
}

#[test]
fn egress_http_retry_after_header_is_parsed() {
    let err = ProviderError::Egress(EgressError::Http(
        "provider returned HTTP 429 [retry-after-seconds: 2]".into(),
    ));
    assert_eq!(err.retry_class(), RetryClass::RateLimit);
    assert_eq!(err.retry_after_ms(), Some(2000));
}

#[test]
fn stream_watchdog_error_is_incomplete_stream_and_redaction_scrubs_keys() {
    assert_eq!(
        ProviderError::StreamStalled { timeout_ms: 50 }.retry_class(),
        RetryClass::IncompleteStream
    );
    let exhausted = ProviderError::CredentialPoolExhausted {
        provider: "local".into(),
        attempts: 2,
        retry_after_ms: Some(500),
        last_error: "echo sk-secret-key".into(),
    };
    assert_eq!(exhausted.retry_class(), RetryClass::RateLimit);
    assert_eq!(exhausted.retry_after_ms(), Some(500));
    let redacted = exhausted.redact(&["sk-secret-key".into()]);
    assert!(!redacted.to_string().contains("sk-secret-key"));
    assert!(redacted.to_string().contains("[redacted]"));
}
