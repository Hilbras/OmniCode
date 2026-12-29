//! Pooled streaming retry loop (spec 0046b): key rotation, cooldown-aware
//! retries, rate-limit backoff and redaction. Kept out of `adapter.rs` for
//! the file-size rule.

use std::time::Duration;

use crate::adapter::Provider;
use crate::credential_pool::{self, CredentialPool, PoolKey, Selection};
use crate::error::{ProviderError, RetryClass};
use crate::types::{ModelRequest, StreamEvent, Usage};

pub(crate) async fn stream_with_pool<F>(
    provider: &Provider,
    request: &ModelRequest,
    mut on_event: F,
) -> Result<Usage, ProviderError>
where
    F: FnMut(StreamEvent),
{
    let keys = provider.config.effective_api_keys();
    if keys.is_empty() {
        let mut emitted = false;
        let active = provider
            .config
            .api_key
            .as_deref()
            .filter(|key| !key.trim().is_empty());
        return provider
            .stream_once(request, active, &mut emitted, &mut on_event)
            .await;
    }
    let pool: &CredentialPool = credential_pool::global_pool();
    pool.sync_keys(provider.pool_scope(), &keys);
    let policy = pool.policy();
    let max_attempts = keys
        .len()
        .saturating_add(policy.max_rate_limit_retries as usize)
        .max(1);
    let mut attempts = 0usize;
    let mut rate_limit_retries = 0u32;
    let mut last_error: Option<ProviderError> = None;
    let mut forced_key: Option<PoolKey> = None;
    while attempts < max_attempts {
        let now = credential_pool::now_ms();
        let selected = match forced_key.take() {
            Some(key) => key,
            None => match pool.select_for(provider.pool_scope(), provider.call_scope(), now) {
                Selection::Key(key) => key,
                Selection::NoKeys => {
                    let mut emitted = false;
                    let active = provider
                        .config
                        .api_key
                        .as_deref()
                        .filter(|key| !key.trim().is_empty());
                    return provider
                        .stream_once(request, active, &mut emitted, &mut on_event)
                        .await;
                }
                Selection::Exhausted { retry_after_ms } => {
                    let last = last_error
                        .take()
                        .map(|error| error.redact(&keys).to_string())
                        .unwrap_or_else(|| "all credentials are cooling down".into());
                    return Err(ProviderError::CredentialPoolExhausted {
                        provider: provider.config.id.clone(),
                        attempts,
                        retry_after_ms: retry_after_ms
                            .or_else(|| pool.min_cooldown_remaining(provider.pool_scope(), now)),
                        last_error: last,
                    });
                }
            },
        };
        attempts += 1;
        let mut emitted = false;
        let result = provider
            .stream_once(request, Some(selected.key()), &mut emitted, &mut on_event)
            .await;
        match result {
            Ok(usage) => {
                let now = credential_pool::now_ms();
                pool.record_success(provider.pool_scope(), &selected.id, now);
                pool.mark_provider_success(provider.pool_scope(), now);
                return Ok(usage);
            }
            Err(error) => {
                let error = error.redact(&keys);
                let class = error.retry_class();
                let now = credential_pool::now_ms();
                if emitted {
                    if matches!(
                        class,
                        RetryClass::RateLimit | RetryClass::ProviderInternal | RetryClass::Auth
                    ) {
                        pool.record_failure(
                            provider.pool_scope(),
                            &selected.id,
                            class,
                            error.retry_after_ms(),
                            now,
                        );
                        pool.mark_provider_failure(provider.pool_scope(), error.to_string(), now);
                    }
                    return Err(error);
                }
                match class {
                    RetryClass::RateLimit => {
                        let retry_after = error.retry_after_ms();
                        pool.record_failure(
                            provider.pool_scope(),
                            &selected.id,
                            class,
                            retry_after,
                            now,
                        );
                        if pool.available_count(provider.pool_scope(), now) > 0 {
                            last_error = Some(error);
                            continue;
                        }
                        let retry_number = rate_limit_retries + 1;
                        if rate_limit_retries < policy.max_rate_limit_retries
                            && attempts < max_attempts
                            && let Some(wait) = policy.rate_limit_wait_ms(retry_after, retry_number)
                            && wait <= policy.retry_after_cap_ms
                        {
                            rate_limit_retries += 1;
                            if wait > 0 {
                                tokio::time::sleep(Duration::from_millis(wait)).await;
                            }
                            forced_key = Some(selected);
                            last_error = Some(error);
                            continue;
                        }
                        let until = pool.min_cooldown_remaining(
                            provider.pool_scope(),
                            credential_pool::now_ms(),
                        );
                        return Err(ProviderError::CredentialPoolExhausted {
                            provider: provider.config.id.clone(),
                            attempts,
                            retry_after_ms: until,
                            last_error: error.to_string(),
                        });
                    }
                    RetryClass::ProviderInternal | RetryClass::Auth => {
                        pool.record_failure(
                            provider.pool_scope(),
                            &selected.id,
                            class,
                            error.retry_after_ms(),
                            now,
                        );
                        pool.mark_provider_failure(provider.pool_scope(), error.to_string(), now);
                        if pool.available_count(provider.pool_scope(), now) > 0 {
                            last_error = Some(error);
                            continue;
                        }
                        let until = pool.min_cooldown_remaining(
                            provider.pool_scope(),
                            credential_pool::now_ms(),
                        );
                        return Err(ProviderError::CredentialPoolExhausted {
                            provider: provider.config.id.clone(),
                            attempts,
                            retry_after_ms: until,
                            last_error: error.to_string(),
                        });
                    }
                    RetryClass::IncompleteStream
                    | RetryClass::TransportUnsent
                    | RetryClass::TransportUnknownDelivery => {
                        pool.mark_provider_failure(provider.pool_scope(), error.to_string(), now);
                        return Err(error);
                    }
                    _ => return Err(error),
                }
            }
        }
    }
    let last = last_error
        .take()
        .map(|error| error.redact(&keys).to_string())
        .unwrap_or_else(|| "credential attempts exhausted".into());
    Err(ProviderError::CredentialPoolExhausted {
        provider: provider.config.id.clone(),
        attempts,
        retry_after_ms: pool
            .min_cooldown_remaining(provider.pool_scope(), credential_pool::now_ms()),
        last_error: last,
    })
}
