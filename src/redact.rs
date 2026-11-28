use crate::models::GatewayCache;

const REDACTED: &str = "[REDACTED]";

/// Replace every non-empty token in `real_tokens` (and percent-encoded `:` variants)
/// with `[REDACTED]`.
pub fn redact_tokens(input: &str, real_tokens: &[String]) -> String {
    if input.is_empty() || real_tokens.is_empty() {
        return input.to_string();
    }

    let mut needles: Vec<String> = Vec::new();
    for token in real_tokens {
        if token.is_empty() {
            continue;
        }
        needles.push(token.clone());
        if token.contains(':') {
            needles.push(token.replace(':', "%3A"));
            needles.push(token.replace(':', "%3a"));
        }
    }

    if needles.is_empty() {
        return input.to_string();
    }

    // Replace longest tokens first to prevent partial prefix matches.
    needles.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    needles.dedup();

    let mut out = input.to_string();
    for needle in &needles {
        if out.contains(needle.as_str()) {
            out = out.replace(needle.as_str(), REDACTED);
        }
    }
    out
}

/// Redact all real bot tokens present in `cache` from `input`.
pub fn redact_with_cache(input: &str, cache: &GatewayCache) -> String {
    let real_tokens = cache.all_real_tokens();
    redact_tokens(input, &real_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BotRuntime, IngressMode};

    #[test]
    fn test_redact_tokens_plain_and_encoded() {
        let tokens = vec![
            "".to_string(),
            "123456:ABC_def-123".to_string(),
            "999:XYZ".to_string(),
        ];
        let line = "POST https://api.telegram.org/bot123456:ABC_def-123/getMe \
                    url=bot123456%3AABC_def-123/sendMessage lower=bot123456%3aABC_def-123/ok other=999:XYZ";
        let redacted = redact_tokens(line, &tokens);
        assert!(!redacted.contains("ABC_def-123"));
        assert!(!redacted.contains("999:XYZ"));
        assert_eq!(
            redacted,
            "POST https://api.telegram.org/bot[REDACTED]/getMe \
             url=bot[REDACTED]/sendMessage lower=bot[REDACTED]/ok other=[REDACTED]"
        );
    }

    #[test]
    fn test_redact_empty_and_no_tokens() {
        assert_eq!(redact_tokens("", &["123:abc".into()]), "");
        assert_eq!(redact_tokens("hello world", &[]), "hello world");
        assert_eq!(redact_tokens("hello world", &["".into()]), "hello world");
    }

    #[test]
    fn test_redact_with_cache() {
        let mut cache = GatewayCache::default();
        cache.bots_by_id.insert(
            1,
            BotRuntime {
                id: 1,
                tg_bot_id: 42,
                name: "TestBot".into(),
                username: "test_bot".into(),
                real_token: "42:REAL_SECRET_TOKEN".into(),
                real_token_masked: "42:****KEN".into(),
                ingress_mode: IngressMode::ManagedPolling,
                webhook_secret: "sec".into(),
                last_update_offset: 0,
                enabled: true,
                created_at: String::new(),
                updated_at: String::new(),
            },
        );
        let msg = "failed calling /bot42:REAL_SECRET_TOKEN/getUpdates";
        assert_eq!(
            redact_with_cache(msg, &cache),
            "failed calling /bot[REDACTED]/getUpdates"
        );
    }
}
