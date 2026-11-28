use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use async_trait::async_trait;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, Notify, RwLock};

use crate::config::AppConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngressMode {
    ManagedPolling,
    ManagedWebhook,
    Passthrough,
}

impl IngressMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ManagedPolling => "managed_polling",
            Self::ManagedWebhook => "managed_webhook",
            Self::Passthrough => "passthrough",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "managed_polling" => Some(Self::ManagedPolling),
            "managed_webhook" => Some(Self::ManagedWebhook),
            "passthrough" => Some(Self::Passthrough),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    None,
    Fanout,
    RoundRobin,
    StickyChat,
}

impl UpdateMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Fanout => "fanout",
            Self::RoundRobin => "round_robin",
            Self::StickyChat => "sticky_chat",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "none" => Some(Self::None),
            "fanout" => Some(Self::Fanout),
            "round_robin" => Some(Self::RoundRobin),
            "sticky_chat" => Some(Self::StickyChat),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BotRuntime {
    pub id: i64,
    pub tg_bot_id: i64,
    pub name: String,
    pub username: String,
    pub real_token: String,
    pub real_token_masked: String,
    pub ingress_mode: IngressMode,
    pub webhook_secret: String,
    pub last_update_offset: i64,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualTokenRecord {
    pub id: i64,
    pub bot_id: i64,
    pub name: String,
    #[serde(default)]
    pub comment: String,
    pub token_hash: String,
    pub token_prefix: String,
    pub allow_methods: Vec<String>,
    pub deny_methods: Vec<String>,
    pub allowed_chat_ids: Vec<i64>,
    #[serde(default)]
    pub allowed_ips: Vec<String>,
    #[serde(default)]
    pub allowed_asns: Vec<u32>,
    #[serde(default)]
    pub auto_block_on_blacklist: bool,
    pub allow_file_download: bool,
    pub rate_limit_rps: u32,
    pub rate_limit_burst: u32,
    pub allow_updates: bool,
    pub update_mode: UpdateMode,
    pub routing_group: String,
    pub filter_update_types: Vec<String>,
    pub filter_chat_ids: Vec<i64>,
    pub filter_user_ids: Vec<i64>,
    pub filter_command_prefixes: Vec<String>,
    pub filter_callback_prefixes: Vec<String>,
    pub virtual_webhook_url: String,
    pub virtual_webhook_secret: String,
    pub virtual_webhook_allowed_updates: Vec<String>,
    pub last_webhook_error: String,
    pub last_webhook_error_at: Option<String>,
    pub enabled: bool,
    pub last_used_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Default, Clone)]
pub struct GatewayCache {
    pub bots_by_id: HashMap<i64, BotRuntime>,
    pub bot_id_by_tg_id: HashMap<i64, i64>,
    pub tokens_by_id: HashMap<i64, VirtualTokenRecord>,
    pub token_id_by_hash: HashMap<String, i64>,
    pub tokens_by_bot: HashMap<i64, Vec<i64>>,
}

impl GatewayCache {
    pub fn lookup_token_by_raw(
        &self,
        raw_vtoken: &str,
    ) -> Option<(&VirtualTokenRecord, &BotRuntime)> {
        let hash = sha256_hex(raw_vtoken);
        let token_id = self.token_id_by_hash.get(&hash)?;
        let token = self.tokens_by_id.get(token_id)?;
        let bot = self.bots_by_id.get(&token.bot_id)?;
        Some((token, bot))
    }

    pub fn bot_tokens(&self, bot_id: i64) -> Vec<&VirtualTokenRecord> {
        self.tokens_by_bot
            .get(&bot_id)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| self.tokens_by_id.get(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn all_real_tokens(&self) -> Vec<String> {
        self.bots_by_id
            .values()
            .map(|b| b.real_token.clone())
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateMetadata {
    pub update_id: i64,
    pub update_type: String,
    pub chat_id: Option<i64>,
    pub user_id: Option<i64>,
    pub command: Option<String>,
    pub callback_data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentUpdateEntry {
    pub update_id: i64,
    pub received_at: String,
    pub update_type: String,
    pub chat_id: Option<i64>,
    pub user_id: Option<i64>,
    pub command: Option<String>,
    pub callback_data: Option<String>,
    pub delivered_to_token_ids: Vec<i64>,
    pub raw_update: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualWebhookPatch {
    pub url: String,
    pub secret_token: String,
    pub allowed_updates: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetUpdatesParams {
    pub offset: Option<i64>,
    pub limit: usize,
    pub timeout: u64,
    pub allowed_updates: Vec<String>,
}

impl Default for GetUpdatesParams {
    fn default() -> Self {
        Self {
            offset: None,
            limit: 100,
            timeout: 0,
            allowed_updates: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CreateBotInput {
    pub tg_bot_id: i64,
    pub name: String,
    pub username: String,
    pub real_token: String,
    pub ingress_mode: IngressMode,
    pub webhook_secret: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateBotPatch {
    pub name: Option<String>,
    pub username: Option<String>,
    pub real_token: Option<String>,
    pub ingress_mode: Option<IngressMode>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CreateTokenInput {
    pub bot_id: i64,
    pub name: String,
    pub comment: String,
    pub allow_methods: Vec<String>,
    pub deny_methods: Vec<String>,
    pub allowed_chat_ids: Vec<i64>,
    pub allowed_ips: Vec<String>,
    pub allowed_asns: Vec<u32>,
    pub auto_block_on_blacklist: bool,
    pub allow_file_download: bool,
    pub rate_limit_rps: u32,
    pub rate_limit_burst: u32,
    pub allow_updates: bool,
    pub update_mode: UpdateMode,
    pub routing_group: String,
    pub filter_update_types: Vec<String>,
    pub filter_chat_ids: Vec<i64>,
    pub filter_user_ids: Vec<i64>,
    pub filter_command_prefixes: Vec<String>,
    pub filter_callback_prefixes: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateTokenPatch {
    pub name: Option<String>,
    pub comment: Option<String>,
    pub allow_methods: Option<Vec<String>>,
    pub deny_methods: Option<Vec<String>>,
    pub allowed_chat_ids: Option<Vec<i64>>,
    pub allowed_ips: Option<Vec<String>>,
    pub allowed_asns: Option<Vec<u32>>,
    pub auto_block_on_blacklist: Option<bool>,
    pub allow_file_download: Option<bool>,
    pub rate_limit_rps: Option<u32>,
    pub rate_limit_burst: Option<u32>,
    pub allow_updates: Option<bool>,
    pub update_mode: Option<UpdateMode>,
    pub routing_group: Option<String>,
    pub filter_update_types: Option<Vec<String>>,
    pub filter_chat_ids: Option<Vec<i64>>,
    pub filter_user_ids: Option<Vec<i64>>,
    pub filter_command_prefixes: Option<Vec<String>>,
    pub filter_callback_prefixes: Option<Vec<String>>,
    pub virtual_webhook_url: Option<String>,
    pub virtual_webhook_secret: Option<String>,
    pub virtual_webhook_allowed_updates: Option<Vec<String>>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewAuditLog {
    pub bot_id: Option<i64>,
    pub virtual_token_id: Option<i64>,
    pub method: String,
    pub status_code: u16,
    pub decision: String,
    pub duration_ms: i64,
    pub detail: String,
    #[serde(default)]
    pub client_ip: String,
    #[serde(default)]
    pub client_host: String,
    #[serde(default)]
    pub client_asn: Option<u32>,
    #[serde(default)]
    pub client_as_name: String,
    #[serde(default)]
    pub client_country: String,
    #[serde(default = "default_outbound_direction")]
    pub direction: String,
}

fn default_outbound_direction() -> String {
    "outbound".to_string()
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AuditLogQuery {
    pub bot_id: Option<i64>,
    pub virtual_token_id: Option<i64>,
    pub decision: Option<String>,
    pub client_ip: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogRow {
    pub id: i64,
    pub timestamp: String,
    pub bot_id: Option<i64>,
    pub virtual_token_id: Option<i64>,
    pub method: String,
    pub status_code: i64,
    pub decision: String,
    pub duration_ms: i64,
    pub detail: String,
    pub client_ip: String,
    pub client_host: String,
    pub client_asn: Option<u32>,
    pub client_as_name: String,
    pub client_country: String,
    pub direction: String,
}

// --- Admin HTTP API DTOs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotPublicDto {
    pub id: i64,
    pub tg_bot_id: i64,
    pub name: String,
    pub username: String,
    pub real_token_masked: String,
    pub ingress_mode: IngressMode,
    pub webhook_url: String,
    pub last_update_offset: i64,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl BotPublicDto {
    pub fn from_runtime(bot: &BotRuntime, public_base_url: &str) -> Self {
        let webhook_url = if public_base_url.is_empty() {
            format!("/tg-webhook/{}", bot.id)
        } else {
            format!(
                "{}/tg-webhook/{}",
                public_base_url.trim_end_matches('/'),
                bot.id
            )
        };
        Self {
            id: bot.id,
            tg_bot_id: bot.tg_bot_id,
            name: bot.name.clone(),
            username: bot.username.clone(),
            real_token_masked: bot.real_token_masked.clone(),
            ingress_mode: bot.ingress_mode,
            webhook_url,
            last_update_offset: bot.last_update_offset,
            enabled: bot.enabled,
            created_at: bot.created_at.clone(),
            updated_at: bot.updated_at.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPublicDto {
    pub id: i64,
    pub bot_id: i64,
    pub name: String,
    #[serde(default)]
    pub comment: String,
    pub token_prefix: String,
    pub allow_methods: Vec<String>,
    pub deny_methods: Vec<String>,
    pub allowed_chat_ids: Vec<i64>,
    #[serde(default)]
    pub allowed_ips: Vec<String>,
    #[serde(default)]
    pub allowed_asns: Vec<u32>,
    #[serde(default)]
    pub auto_block_on_blacklist: bool,
    pub allow_file_download: bool,
    pub rate_limit_rps: u32,
    pub rate_limit_burst: u32,
    pub allow_updates: bool,
    pub update_mode: UpdateMode,
    pub routing_group: String,
    pub filter_update_types: Vec<String>,
    pub filter_chat_ids: Vec<i64>,
    pub filter_user_ids: Vec<i64>,
    pub filter_command_prefixes: Vec<String>,
    pub filter_callback_prefixes: Vec<String>,
    pub virtual_webhook_url: String,
    pub virtual_webhook_has_secret: bool,
    pub virtual_webhook_allowed_updates: Vec<String>,
    pub last_webhook_error: String,
    pub last_webhook_error_at: Option<String>,
    pub pending_update_count: usize,
    pub enabled: bool,
    pub last_used_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl TokenPublicDto {
    pub fn from_record(rec: &VirtualTokenRecord, pending_update_count: usize) -> Self {
        Self {
            id: rec.id,
            bot_id: rec.bot_id,
            name: rec.name.clone(),
            comment: rec.comment.clone(),
            token_prefix: rec.token_prefix.clone(),
            allow_methods: rec.allow_methods.clone(),
            deny_methods: rec.deny_methods.clone(),
            allowed_chat_ids: rec.allowed_chat_ids.clone(),
            allowed_ips: rec.allowed_ips.clone(),
            allowed_asns: rec.allowed_asns.clone(),
            auto_block_on_blacklist: rec.auto_block_on_blacklist,
            allow_file_download: rec.allow_file_download,
            rate_limit_rps: rec.rate_limit_rps,
            rate_limit_burst: rec.rate_limit_burst,
            allow_updates: rec.allow_updates,
            update_mode: rec.update_mode,
            routing_group: rec.routing_group.clone(),
            filter_update_types: rec.filter_update_types.clone(),
            filter_chat_ids: rec.filter_chat_ids.clone(),
            filter_user_ids: rec.filter_user_ids.clone(),
            filter_command_prefixes: rec.filter_command_prefixes.clone(),
            filter_callback_prefixes: rec.filter_callback_prefixes.clone(),
            virtual_webhook_url: rec.virtual_webhook_url.clone(),
            virtual_webhook_has_secret: !rec.virtual_webhook_secret.is_empty(),
            virtual_webhook_allowed_updates: rec.virtual_webhook_allowed_updates.clone(),
            last_webhook_error: rec.last_webhook_error.clone(),
            last_webhook_error_at: rec.last_webhook_error_at.clone(),
            pending_update_count,
            enabled: rec.enabled,
            last_used_at: rec.last_used_at.clone(),
            created_at: rec.created_at.clone(),
            updated_at: rec.updated_at.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedTokenDto {
    pub token: TokenPublicDto,
    pub plain_token: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateBotRequest {
    pub real_token: String,
    pub name: Option<String>,
    #[serde(default)]
    pub logout_cloud: bool,
    pub ingress_mode: Option<IngressMode>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateBotRequest {
    pub name: Option<String>,
    pub real_token: Option<String>,
    pub ingress_mode: Option<IngressMode>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTokenRequest {
    pub bot_id: i64,
    pub name: String,
    #[serde(default)]
    pub comment: String,
    pub allow_methods: Option<Vec<String>>,
    pub deny_methods: Option<Vec<String>>,
    #[serde(default)]
    pub allowed_chat_ids: Vec<i64>,
    #[serde(default)]
    pub allowed_ips: Vec<String>,
    #[serde(default)]
    pub allowed_asns: Vec<u32>,
    pub auto_block_on_blacklist: Option<bool>,
    pub allow_file_download: Option<bool>,
    pub rate_limit_rps: Option<u32>,
    pub rate_limit_burst: Option<u32>,
    pub allow_updates: Option<bool>,
    pub update_mode: Option<UpdateMode>,
    #[serde(default)]
    pub routing_group: String,
    #[serde(default)]
    pub filter_update_types: Vec<String>,
    #[serde(default)]
    pub filter_chat_ids: Vec<i64>,
    #[serde(default)]
    pub filter_user_ids: Vec<i64>,
    #[serde(default)]
    pub filter_command_prefixes: Vec<String>,
    #[serde(default)]
    pub filter_callback_prefixes: Vec<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayUpdateRequest {
    pub virtual_token_id: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SupervisorStatus {
    pub enabled: bool,
    pub running: bool,
    pub restarts: u64,
    pub last_error: Option<String>,
    pub started_at: Option<String>,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminStatusDto {
    pub uptime_secs: u64,
    pub supervisor: SupervisorStatus,
    pub bots_count: usize,
    pub tokens_count: usize,
    pub requests_total: u64,
    pub requests_allowed: u64,
    pub requests_denied: u64,
    pub requests_rate_limited: u64,
    pub updates_received: u64,
    pub updates_dispatched: u64,
    pub tg_cache_bytes: u64,
    pub public_base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupResultDto {
    pub removed_files: usize,
    pub freed_bytes: u64,
    pub remaining_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramBackupConfigDto {
    pub enabled: bool,
    pub bot_id: Option<i64>,
    pub chat_id: Option<i64>,
    pub message_thread_id: Option<i64>,
    pub interval_hours: u32,
    pub last_run_at: Option<String>,
    pub last_status: String,
    pub last_error: String,
    pub updated_at: String,
}

impl Default for TelegramBackupConfigDto {
    fn default() -> Self {
        Self {
            enabled: false,
            bot_id: None,
            chat_id: None,
            message_thread_id: None,
            interval_hours: 24,
            last_run_at: None,
            last_status: String::new(),
            last_error: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateTelegramBackupRequest {
    pub enabled: bool,
    pub bot_id: Option<i64>,
    pub chat_id: Option<i64>,
    pub message_thread_id: Option<i64>,
    pub interval_hours: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramBackupRunResultDto {
    pub ok: bool,
    pub status: String,
    pub error: String,
    pub sent_at: String,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservedHostRow {
    pub id: i64,
    pub ip: String,
    pub hostname: String,
    pub asn: Option<u32>,
    pub as_name: String,
    pub country: String,
    pub role: String,
    pub bot_id: Option<i64>,
    pub virtual_token_id: Option<i64>,
    pub last_method: String,
    pub last_target: String,
    pub request_count: i64,
    pub blocked_count: i64,
    pub first_seen_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ObservedHostQuery {
    pub role: Option<String>,
    pub bot_id: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ObservedHostUpsert {
    pub ip: String,
    pub hostname: String,
    pub asn: Option<u32>,
    pub as_name: String,
    pub country: String,
    pub role: String,
    pub bot_id: Option<i64>,
    pub virtual_token_id: Option<i64>,
    pub method: String,
    pub target: String,
    pub blocked: bool,
    pub seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramSecurityConfigDto {
    pub alerts_enabled: bool,
    pub daily_report_enabled: bool,
    pub bot_id: Option<i64>,
    pub chat_id: Option<i64>,
    pub message_thread_id: Option<i64>,
    pub report_hour_utc: u8,
    pub last_report_at: Option<String>,
    pub last_report_status: String,
    pub last_report_error: String,
    pub updated_at: String,
}

impl Default for TelegramSecurityConfigDto {
    fn default() -> Self {
        Self {
            alerts_enabled: true,
            daily_report_enabled: false,
            bot_id: None,
            chat_id: None,
            message_thread_id: None,
            report_hour_utc: 0,
            last_report_at: None,
            last_report_status: String::new(),
            last_report_error: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateTelegramSecurityRequest {
    pub alerts_enabled: bool,
    pub daily_report_enabled: bool,
    pub bot_id: Option<i64>,
    pub chat_id: Option<i64>,
    pub message_thread_id: Option<i64>,
    pub report_hour_utc: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyReportRunResultDto {
    pub ok: bool,
    pub status: String,
    pub error: String,
    pub sent_at: String,
    pub pdf_size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BotActivityStat {
    pub bot_id: Option<i64>,
    pub bot_name: String,
    pub username: String,
    pub requests_total: i64,
    pub allowed_count: i64,
    pub denied_count: i64,
    pub rate_limited_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenActivityStat {
    pub virtual_token_id: Option<i64>,
    pub token_name: String,
    pub token_prefix: String,
    pub bot_name: String,
    pub enabled: bool,
    pub requests_total: i64,
    pub allowed_count: i64,
    pub denied_count: i64,
    pub rate_limited_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MethodTargetStat {
    pub method: String,
    pub target: String,
    pub requests_total: i64,
    pub denied_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DailyReportSummaryDto {
    pub generated_at: String,
    pub window_hours: u32,
    pub window_start: String,
    pub total_requests: i64,
    pub allowed_requests: i64,
    pub denied_requests: i64,
    pub rate_limited_requests: i64,
    pub upstream_errors: i64,
    pub auto_disabled_tokens: i64,
    pub observed_hosts_total: i64,
    pub top_bots: Vec<BotActivityStat>,
    pub top_tokens: Vec<TokenActivityStat>,
    pub top_hosts: Vec<ObservedHostRow>,
    pub top_destinations: Vec<MethodTargetStat>,
    pub recent_security_events: Vec<AuditLogRow>,
}

#[derive(Debug, Default)]
pub struct Metrics {
    pub requests_total: AtomicU64,
    pub requests_allowed: AtomicU64,
    pub requests_denied: AtomicU64,
    pub requests_rate_limited: AtomicU64,
    pub upstream_errors: AtomicU64,
    pub updates_received: AtomicU64,
    pub updates_dispatched: AtomicU64,
    pub webhook_deliveries_ok: AtomicU64,
    pub webhook_deliveries_err: AtomicU64,
    pub file_downloads_total: AtomicU64,
    pub audit_dropped: AtomicU64,
    pub security_blocks: AtomicU64,
    pub tokens_auto_blocked: AtomicU64,
}

#[async_trait]
pub trait StoreApi: Send + Sync {
    fn cache(&self) -> &Arc<RwLock<GatewayCache>>;
    async fn reload_cache(&self) -> anyhow::Result<()>;
    async fn create_bot(&self, input: CreateBotInput) -> anyhow::Result<BotRuntime>;
    async fn update_bot(
        &self,
        bot_id: i64,
        patch: UpdateBotPatch,
    ) -> anyhow::Result<Option<BotRuntime>>;
    async fn delete_bot(&self, bot_id: i64) -> anyhow::Result<bool>;
    async fn update_bot_offset(&self, bot_id: i64, offset: i64) -> anyhow::Result<()>;

    async fn create_virtual_token(
        &self,
        input: CreateTokenInput,
    ) -> anyhow::Result<(VirtualTokenRecord, String)>;
    async fn update_virtual_token(
        &self,
        token_id: i64,
        patch: UpdateTokenPatch,
    ) -> anyhow::Result<Option<VirtualTokenRecord>>;
    async fn rotate_virtual_token(
        &self,
        token_id: i64,
    ) -> anyhow::Result<Option<(VirtualTokenRecord, String)>>;
    async fn delete_virtual_token(&self, token_id: i64) -> anyhow::Result<bool>;

    async fn set_virtual_webhook(
        &self,
        token_id: i64,
        patch: VirtualWebhookPatch,
    ) -> anyhow::Result<Option<VirtualTokenRecord>>;
    async fn record_webhook_error(&self, token_id: i64, err: &str) -> anyhow::Result<()>;
    async fn clear_webhook_error(&self, token_id: i64) -> anyhow::Result<()>;
    async fn touch_token_last_used(&self, token_id: i64) -> anyhow::Result<()>;

    async fn query_audit_logs(&self, q: AuditLogQuery) -> anyhow::Result<Vec<AuditLogRow>>;
    async fn insert_audit_log(&self, entry: NewAuditLog) -> anyhow::Result<()>;

    async fn get_admin_password_hash(&self, username: &str) -> anyhow::Result<Option<String>>;
    async fn upsert_admin_user(&self, username: &str, password_hash: &str) -> anyhow::Result<()>;
    async fn create_session(
        &self,
        token_hash: &str,
        username: &str,
        expires_at: &str,
    ) -> anyhow::Result<()>;
    async fn get_session_username(&self, token_hash: &str) -> anyhow::Result<Option<String>>;
    async fn delete_session(&self, token_hash: &str) -> anyhow::Result<()>;

    async fn backup_sqlite(&self, dest_path: &Path) -> anyhow::Result<()>;

    async fn get_telegram_backup_config(&self) -> anyhow::Result<TelegramBackupConfigDto>;
    async fn save_telegram_backup_config(
        &self,
        input: UpdateTelegramBackupRequest,
    ) -> anyhow::Result<TelegramBackupConfigDto>;
    async fn record_telegram_backup_result(
        &self,
        run_at: &str,
        status: &str,
        error: &str,
    ) -> anyhow::Result<()>;

    async fn upsert_observed_host(&self, item: ObservedHostUpsert) -> anyhow::Result<()>;
    async fn query_observed_hosts(
        &self,
        q: ObservedHostQuery,
    ) -> anyhow::Result<Vec<ObservedHostRow>>;
    async fn get_daily_report_summary(
        &self,
        window_hours: u32,
    ) -> anyhow::Result<DailyReportSummaryDto>;

    async fn get_telegram_security_config(&self) -> anyhow::Result<TelegramSecurityConfigDto>;
    async fn save_telegram_security_config(
        &self,
        input: UpdateTelegramSecurityRequest,
    ) -> anyhow::Result<TelegramSecurityConfigDto>;
    async fn record_daily_report_result(
        &self,
        run_at: &str,
        status: &str,
        error: &str,
    ) -> anyhow::Result<()>;
}

#[async_trait]
pub trait UpdateRouterApi: Send + Sync {
    async fn dispatch(&self, bot_id: i64, update: serde_json::Value) -> anyhow::Result<Vec<i64>>;
    async fn handle_set_webhook(
        &self,
        token: &VirtualTokenRecord,
        body: serde_json::Value,
    ) -> Response;
    async fn handle_delete_webhook(
        &self,
        token: &VirtualTokenRecord,
        body: serde_json::Value,
    ) -> Response;
    async fn handle_get_webhook_info(&self, token: &VirtualTokenRecord) -> Response;
    async fn handle_get_updates(
        &self,
        token: &VirtualTokenRecord,
        params: GetUpdatesParams,
    ) -> Response;
    async fn recent_updates(&self, bot_id: i64) -> Vec<RecentUpdateEntry>;
    async fn replay_update(
        &self,
        bot_id: i64,
        update_id: i64,
        virtual_token_id: i64,
    ) -> anyhow::Result<bool>;
    async fn pending_queue_len(&self, token_id: i64) -> usize;
    async fn sync_bot_ingress(&self, bot_id: i64) -> anyhow::Result<()>;
    async fn sync_all_bots(&self) -> anyhow::Result<()>;
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub store: Arc<dyn StoreApi>,
    pub update_router: Arc<dyn UpdateRouterApi>,
    pub http_client: reqwest::Client,
    pub metrics: Arc<Metrics>,
    pub supervisor_status: Arc<RwLock<SupervisorStatus>>,
    pub audit_tx: mpsc::Sender<NewAuditLog>,
    pub backup_notify: Arc<Notify>,
    pub report_notify: Arc<Notify>,
    pub ip_enricher: Arc<crate::net_info::IpEnricher>,
    pub alert_cooldowns: Arc<tokio::sync::Mutex<HashMap<String, std::time::Instant>>>,
    pub started_at: DateTime<Utc>,
}

/// Format a standard Telegram Bot API error JSON response.
pub fn tg_error_response(
    status: StatusCode,
    description: impl Into<String>,
    retry_after: Option<u64>,
) -> Response {
    let mut payload = serde_json::json!({
        "ok": false,
        "error_code": status.as_u16(),
        "description": description.into(),
    });
    if let Some(secs) = retry_after {
        payload["parameters"] = serde_json::json!({ "retry_after": secs });
    }
    (status, Json(payload)).into_response()
}

/// Format a standard Telegram Bot API success JSON response.
pub fn tg_ok_json<T: Serialize>(result: T, description: Option<&str>) -> Response {
    let mut payload = serde_json::json!({
        "ok": true,
        "result": result,
    });
    if let Some(desc) = description {
        payload["description"] = serde_json::Value::String(desc.to_string());
    }
    (StatusCode::OK, Json(payload)).into_response()
}

/// Mask a real Telegram bot token as `123456789:****xyz`.
pub fn mask_token(token: &str) -> String {
    match token.split_once(':') {
        Some((id, secret)) => {
            let suffix = if secret.len() > 3 {
                &secret[secret.len() - 3..]
            } else {
                ""
            };
            format!("{id}:****{suffix}")
        }
        None => "****".to_string(),
    }
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mask_token_and_hash() {
        assert_eq!(mask_token("123456:ABCdefGHIjklMNO"), "123456:****MNO");
        assert_eq!(mask_token("invalid"), "****");
        assert_eq!(sha256_hex("abc").len(), 64);
    }

    #[test]
    fn test_modes_roundtrip() {
        assert_eq!(
            IngressMode::parse(IngressMode::ManagedWebhook.as_str()),
            Some(IngressMode::ManagedWebhook)
        );
        assert_eq!(
            UpdateMode::parse(UpdateMode::StickyChat.as_str()),
            Some(UpdateMode::StickyChat)
        );
    }
}
