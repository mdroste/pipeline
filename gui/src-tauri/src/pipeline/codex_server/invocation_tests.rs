use super::*;
#[test]
fn request_peaks_ignore_repeated_snapshots_and_missing_last() {
    let mut usage = crate::models::CallUsage::default();
    for (total, last) in [(125, 125), (125, 125), (200, 75)] {
        update_usage(
            &mut usage,
            &Default::default(),
            &json!({"total":{"inputTokens":total},"last":{"inputTokens":last}}),
        );
    }
    update_usage(
        &mut usage,
        &Default::default(),
        &json!({"total":{"inputTokens":250}}),
    );
    assert_eq!(
        (
            usage.input_tokens,
            usage.peak_input_tokens,
            usage.model_round_trips
        ),
        (250, Some(125), 2)
    );
}
#[test]
fn typed_provider_failures_preserve_retry_and_fallback_policy() {
    let quota = native_error(
        Some(&json!({"codexErrorInfo":"usageLimitExceeded","message":"Unavailable"})),
        "failed",
    );
    assert!(crate::pipeline::provider_error::is_usage_limit_error(
        &quota
    ));
    assert!(!crate::pipeline::provider_error::is_non_retryable_error(
        &quota
    ));
    let auth = native_error(
        Some(&json!({"codexErrorInfo":"unauthorized","message":"Sign in"})),
        "failed",
    );
    assert!(crate::pipeline::provider_error::is_non_retryable_error(
        &auth
    ));
    let transient = native_error(
        Some(&json!({"codexErrorInfo":"serverOverloaded","message":"Busy"})),
        "failed",
    );
    assert!(!crate::pipeline::provider_error::is_usage_limit_error(
        &transient
    ));
    assert!(!crate::pipeline::provider_error::is_non_retryable_error(
        &transient
    ));
}
#[test]
fn commentary_is_never_a_report_and_cumulative_usage_is_not_added() {
    let items = [
        json!({"type":"agentMessage","phase":"commentary","text":"Working"}),
        json!({"type":"agentMessage","phase":"final_answer","text":"{\"content\":\"Report\"}"}),
    ];
    assert_eq!(
        final_answer(items.iter()).unwrap(),
        "{\"content\":\"Report\"}"
    );
    assert!(final_answer(items[..1].iter()).is_err());
    assert!(final_answer([json!({"type":"agentMessage","text":"Unmarked"})].iter()).is_err());
    let usage = parse_usage(
        &json!({"inputTokens":120,"cachedInputTokens":100,"cacheWriteInputTokens":15,"outputTokens":20}),
    );
    assert_eq!(usage.input_tokens, 120);
    assert_eq!(usage.cached_input_tokens, 100);
    assert_eq!(usage.cache_write_input_tokens, 15);
    // The field is optional in the protocol and defaults to zero.
    assert_eq!(
        parse_usage(&json!({"inputTokens":1})).cache_write_input_tokens,
        0
    );
}
