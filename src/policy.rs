use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::stream;
use governor::clock::{Clock, DefaultClock};
use governor::state::{InMemoryState, NotKeyed};
use governor::{Quota, RateLimiter};
use tokio::sync::RwLock;

use crate::models::VirtualTokenRecord;
use crate::net_info::matches_allowed_ips;

const MAX_STRUCTURED_BODY_BYTES: usize = 1_048_576;

type DirectLimiter = RateLimiter<NotKeyed, InMemoryState, DefaultClock>;

#[derive(Clone)]
struct CachedLimiter {
    rps: u32,
    burst: u32,
    limiter: Arc<DirectLimiter>,
}

/// Evaluates method ACLs, per-token rate limits, and chat_id restrictions.
#[derive(Default)]
pub struct PolicyEngine {
    limiters: RwLock<HashMap<i64, CachedLimiter>>,
}

impl PolicyEngine {
    /// Create a new empty policy engine.
    pub fn new() -> Self {
        Self {
            limiters: RwLock::new(HashMap::new()),
        }
    }

    /// Enforce per-token rate limit (`rate_limit_rps == 0` disables limiting).
    /// Returns `Err(retry_after_secs)` with `retry_after_secs >= 1` when throttled.
    pub async fn check_rate_limit(&self, token: &VirtualTokenRecord) -> Result<(), u64> {
        if token.rate_limit_rps == 0 {
            return Ok(());
        }

        let rps = token.rate_limit_rps;
        let burst = token.rate_limit_burst.max(1);
        let limiter = self.get_or_create_limiter(token.id, rps, burst).await;

        match limiter.check() {
            Ok(()) => Ok(()),
            Err(not_until) => {
                let wait = not_until.wait_time_from(DefaultClock::default().now());
                Err(wait.as_secs().max(1))
            }
        }
    }

    async fn get_or_create_limiter(
        &self,
        token_id: i64,
        rps: u32,
        burst: u32,
    ) -> Arc<DirectLimiter> {
        {
            let guard = self.limiters.read().await;
            if let Some(entry) = guard.get(&token_id) {
                if entry.rps == rps && entry.burst == burst {
                    return Arc::clone(&entry.limiter);
                }
            }
        }

        let mut guard = self.limiters.write().await;
        if let Some(entry) = guard.get(&token_id) {
            if entry.rps == rps && entry.burst == burst {
                return Arc::clone(&entry.limiter);
            }
        }

        let rps_nz =
            NonZeroU32::new(rps).expect("rate_limit_rps > 0 verified before limiter creation");
        let burst_nz = NonZeroU32::new(burst.max(1)).expect("burst.max(1) >= 1");
        let quota = Quota::per_second(rps_nz).allow_burst(burst_nz);
        let limiter = Arc::new(RateLimiter::direct(quota));

        guard.insert(
            token_id,
            CachedLimiter {
                rps,
                burst,
                limiter: Arc::clone(&limiter),
            },
        );

        limiter
    }
}

/// Classification of why a Bot API method was rejected by RBAC/blacklist policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodDenyKind {
    HardDeny,
    TokenBlacklist,
    SensitiveControlNotAllowed,
    NotInAllowlist,
}

#[derive(Debug, Clone)]
pub struct MethodPolicyRejection {
    pub reason: String,
    pub kind: MethodDenyKind,
}

impl MethodPolicyRejection {
    /// Returns true if the caller hit a blacklist / critical hijack method trigger
    /// (hard deny, explicit token deny_methods, or calling webhook control methods when unauthorized).
    pub fn is_blacklist_trigger(&self) -> bool {
        matches!(
            self.kind,
            MethodDenyKind::HardDeny
                | MethodDenyKind::TokenBlacklist
                | MethodDenyKind::SensitiveControlNotAllowed
        )
    }
}

/// Evaluate method policy and distinguish blacklist violations from normal allowlist mismatches.
pub fn evaluate_method_policy(
    hard_deny_methods: &[String],
    token: &VirtualTokenRecord,
    method: &str,
) -> Result<(), MethodPolicyRejection> {
    let method_lower = method.trim().to_ascii_lowercase();
    if method_lower.is_empty() {
        return Err(MethodPolicyRejection {
            reason: "Empty Bot API method".to_string(),
            kind: MethodDenyKind::NotInAllowlist,
        });
    }

    if matches_any_glob(hard_deny_methods, &method_lower) {
        return Err(MethodPolicyRejection {
            reason: format!("Method '{method}' is hard-denied by gateway policy"),
            kind: MethodDenyKind::HardDeny,
        });
    }

    if matches_any_glob(&token.deny_methods, &method_lower) {
        return Err(MethodPolicyRejection {
            reason: format!("Method '{method}' is in token deny_methods blacklist"),
            kind: MethodDenyKind::TokenBlacklist,
        });
    }

    if token.allow_methods.is_empty() || !matches_any_glob(&token.allow_methods, &method_lower) {
        let kind = if matches!(
            method_lower.as_str(),
            "setwebhook" | "deletewebhook" | "getwebhookinfo" | "logout" | "close"
        ) {
            MethodDenyKind::SensitiveControlNotAllowed
        } else {
            MethodDenyKind::NotInAllowlist
        };
        return Err(MethodPolicyRejection {
            reason: format!("Method '{method}' is not in token allow_methods"),
            kind,
        });
    }

    Ok(())
}

/// Check whether `method` is permitted by `hard_deny_methods`, `token.deny_methods`,
/// and `token.allow_methods` using case-insensitive glob matching.
pub fn check_method_allowed(
    hard_deny_methods: &[String],
    token: &VirtualTokenRecord,
    method: &str,
) -> Result<(), String> {
    evaluate_method_policy(hard_deny_methods, token, method).map_err(|e| e.reason)
}

/// Verify caller IP / CIDR against `token.allowed_ips` (empty = allow all).
pub fn check_ip_allowed(
    token: &VirtualTokenRecord,
    client_ip: Option<IpAddr>,
) -> Result<(), String> {
    if matches_allowed_ips(&token.allowed_ips, client_ip) {
        Ok(())
    } else {
        let shown = client_ip
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        Err(format!("Client IP '{shown}' is not in token allowed_ips"))
    }
}

/// Verify caller ASN against `token.allowed_asns` (empty = allow all).
pub fn check_asn_allowed(
    token: &VirtualTokenRecord,
    client_asn: Option<u32>,
) -> Result<(), String> {
    if token.allowed_asns.is_empty() {
        return Ok(());
    }
    match client_asn {
        Some(asn) if token.allowed_asns.contains(&asn) => Ok(()),
        Some(asn) => Err(format!("Client AS{asn} is not in token allowed_asns")),
        None => Err("Client ASN could not be resolved for allowed_asns policy".to_string()),
    }
}

fn matches_any_glob(patterns: &[String], method_lower: &str) -> bool {
    patterns.iter().any(|pat| {
        let pat_lower = pat.trim().to_ascii_lowercase();
        !pat_lower.is_empty() && glob_match::glob_match(&pat_lower, method_lower)
    })
}

/// Extract numeric `chat_id` from URL query parameters alone (without reading request body).
pub fn extract_chat_id_from_query(query: Option<&str>) -> Option<i64> {
    let q = query?;
    extract_chat_id_from_urlencoded(q.as_bytes())
}

/// Extract numeric `chat_id` from query parameters or supported request body formats.
pub async fn extract_chat_id(
    query: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
    max_multipart_bytes: usize,
) -> Option<i64> {
    if let Some(id) = extract_chat_id_from_query(query) {
        return Some(id);
    }

    if body.is_empty() {
        return None;
    }

    let ct = content_type?;
    let mime = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    match mime.as_str() {
        "application/json" => {
            if body.len() > MAX_STRUCTURED_BODY_BYTES {
                return None;
            }
            let val: serde_json::Value = serde_json::from_slice(body).ok()?;
            parse_json_i64(val.get("chat_id")?)
        }
        "application/x-www-form-urlencoded" => {
            if body.len() > MAX_STRUCTURED_BODY_BYTES {
                return None;
            }
            extract_chat_id_from_urlencoded(body)
        }
        "multipart/form-data" => {
            if body.len() > max_multipart_bytes {
                return None;
            }
            let boundary = multer::parse_boundary(ct).ok()?;
            let owned = Bytes::copy_from_slice(body);
            let body_stream = stream::once(async move { Ok::<_, std::convert::Infallible>(owned) });
            let mut multipart = multer::Multipart::new(body_stream, boundary);
            while let Ok(Some(field)) = multipart.next_field().await {
                if field.name() == Some("chat_id") {
                    if let Ok(text) = field.text().await {
                        if let Ok(id) = text.trim().parse::<i64>() {
                            return Some(id);
                        }
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_chat_id_from_urlencoded(bytes: &[u8]) -> Option<i64> {
    for (k, v) in url::form_urlencoded::parse(bytes) {
        if k == "chat_id" {
            if let Ok(id) = v.trim().parse::<i64>() {
                return Some(id);
            }
        }
    }
    None
}

fn parse_json_i64(val: &serde_json::Value) -> Option<i64> {
    match val {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Return `true` if a Bot API method operates on a target chat and must supply `chat_id`
/// when `allowed_chat_ids` is restricted.
pub fn method_requires_chat_id(method: &str) -> bool {
    let m = method.trim().to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "send", "forward", "copy", "edit", "delete", "ban", "unban", "kick", "pin", "unpin",
        "getchat", "setchat",
    ];
    if PREFIXES.iter().any(|p| m.starts_with(p)) {
        return true;
    }
    matches!(
        m.as_str(),
        "leavechat"
            | "restrictchatmember"
            | "promotechatmember"
            | "exportchatinvitelink"
            | "createchatinvitelink"
            | "editchatinvitelink"
            | "revokechatinvitelink"
            | "approvechatjoinrequest"
            | "declinechatjoinrequest"
            | "stoppoll"
            | "stopmessagelivelocation"
    )
}

/// Check whether `chat_id` satisfies `token.allowed_chat_ids`.
/// Methods that do not operate on chats (e.g., `getMe`, `getFile`, `answerCallbackQuery`)
/// are allowed when `chat_id` is omitted, while any explicitly supplied `chat_id` is always checked.
pub fn check_chat_id_allowed(
    token: &VirtualTokenRecord,
    method: &str,
    chat_id: Option<i64>,
) -> Result<(), String> {
    if token.allowed_chat_ids.is_empty() {
        return Ok(());
    }

    match chat_id {
        Some(id) if token.allowed_chat_ids.contains(&id) => Ok(()),
        Some(id) => Err(format!("chat_id {id} is not in token allowed_chat_ids")),
        None if !method_requires_chat_id(method) => Ok(()),
        None => Err(format!(
            "chat_id is required for '{method}' when token restricts allowed_chat_ids"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::UpdateMode;

    fn sample_token() -> VirtualTokenRecord {
        VirtualTokenRecord {
            id: 1,
            bot_id: 10,
            name: "test".to_string(),
            comment: String::new(),
            token_hash: "hash".to_string(),
            token_prefix: "vtok_abc".to_string(),
            allow_methods: vec!["send*".to_string(), "getMe".to_string()],
            deny_methods: vec!["sendDice".to_string()],
            allowed_chat_ids: Vec::new(),
            allowed_ips: Vec::new(),
            allowed_asns: Vec::new(),
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 1,
            allow_updates: true,
            update_mode: UpdateMode::Fanout,
            routing_group: String::new(),
            filter_update_types: Vec::new(),
            filter_chat_ids: Vec::new(),
            filter_user_ids: Vec::new(),
            filter_command_prefixes: Vec::new(),
            filter_callback_prefixes: Vec::new(),
            virtual_webhook_url: String::new(),
            virtual_webhook_secret: String::new(),
            virtual_webhook_allowed_updates: Vec::new(),
            last_webhook_error: String::new(),
            last_webhook_error_at: None,
            enabled: true,
            last_used_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn test_method_glob_and_hard_deny() {
        let mut token = sample_token();
        let hard_deny = vec!["logOut".to_string(), "close".to_string()];

        assert!(check_method_allowed(&hard_deny, &token, "sendMessage").is_ok());
        assert!(check_method_allowed(&hard_deny, &token, "GETME").is_ok());
        assert!(check_method_allowed(&hard_deny, &token, "sendDice").is_err());
        assert!(check_method_allowed(&hard_deny, &token, "deleteMessage").is_err());

        // Hard deny must override even wildcard allow_methods
        token.allow_methods = vec!["*".to_string()];
        assert!(check_method_allowed(&hard_deny, &token, "logout").is_err());
        assert!(check_method_allowed(&hard_deny, &token, "Close").is_err());
        assert!(check_method_allowed(&hard_deny, &token, "deleteMessage").is_ok());

        // Empty allow_methods denies everything
        token.allow_methods.clear();
        assert!(check_method_allowed(&hard_deny, &token, "getMe").is_err());
    }

    #[tokio::test]
    async fn test_rate_limiting_and_config_reload() {
        let engine = PolicyEngine::new();
        let mut token = sample_token();

        // Disabled rate limit allows arbitrary bursts
        token.rate_limit_rps = 0;
        for _ in 0..10 {
            assert!(engine.check_rate_limit(&token).await.is_ok());
        }

        // Enable 1 rps with burst 2 -> 2 allowed, 3rd limited
        token.rate_limit_rps = 1;
        token.rate_limit_burst = 2;
        assert!(engine.check_rate_limit(&token).await.is_ok());
        assert!(engine.check_rate_limit(&token).await.is_ok());
        let limited = engine.check_rate_limit(&token).await;
        assert!(limited.is_err());
        assert!(limited.unwrap_err() >= 1);

        // Increasing burst recreates limiter and allows immediately
        token.rate_limit_burst = 3;
        assert!(engine.check_rate_limit(&token).await.is_ok());
    }

    #[tokio::test]
    async fn test_extract_chat_id_all_sources() {
        // 1. Query string
        assert_eq!(
            extract_chat_id(Some("text=hi&chat_id=-10012345"), None, b"", 1024).await,
            Some(-10012345)
        );

        // 2. JSON (number and numeric string)
        assert_eq!(
            extract_chat_id(
                None,
                Some("application/json; charset=utf-8"),
                br#"{"chat_id": 424242, "text": "hello"}"#,
                1024
            )
            .await,
            Some(424242)
        );
        assert_eq!(
            extract_chat_id(
                None,
                Some("application/json"),
                br#"{"chat_id": "-100999"}"#,
                1024
            )
            .await,
            Some(-100999)
        );

        // 3. Form urlencoded
        assert_eq!(
            extract_chat_id(
                None,
                Some("application/x-www-form-urlencoded"),
                b"text=hello&chat_id=987654321",
                1024
            )
            .await,
            Some(987654321)
        );

        // 4. Multipart form-data
        let boundary = "----MangoBoundary123";
        let multipart_body = format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\nhi\r\n\
             --{b}\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n-100777888\r\n\
             --{b}--\r\n",
            b = boundary
        );
        let ct = format!("multipart/form-data; boundary={boundary}");
        assert_eq!(
            extract_chat_id(None, Some(&ct), multipart_body.as_bytes(), 10_000).await,
            Some(-100777888)
        );

        // Respects max_multipart_bytes limit
        assert_eq!(
            extract_chat_id(None, Some(&ct), multipart_body.as_bytes(), 10).await,
            None
        );
    }

    #[test]
    fn test_check_chat_id_allowed() {
        let mut token = sample_token();
        assert!(check_chat_id_allowed(&token, "sendMessage", None).is_ok());

        token.allowed_chat_ids = vec![100, -200];
        assert!(check_chat_id_allowed(&token, "sendMessage", Some(100)).is_ok());
        assert!(check_chat_id_allowed(&token, "sendMessage", Some(-200)).is_ok());
        assert!(check_chat_id_allowed(&token, "sendMessage", Some(300)).is_err());
        assert!(check_chat_id_allowed(&token, "sendMessage", None).is_err());

        // Non-chat methods pass when chat_id is omitted, but reject disallowed explicit chat_id.
        assert!(check_chat_id_allowed(&token, "getMe", None).is_ok());
        assert!(check_chat_id_allowed(&token, "getFile", None).is_ok());
        assert!(check_chat_id_allowed(&token, "answerCallbackQuery", None).is_ok());
        assert!(check_chat_id_allowed(&token, "getMe", Some(300)).is_err());
    }
}
