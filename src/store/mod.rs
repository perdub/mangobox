use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow};
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use tokio::sync::{mpsc, RwLock};

use crate::config::AppConfig;
use crate::crypto::{generate_virtual_token, MasterCipher};
use crate::models::{
    mask_token, now_iso, sha256_hex, AuditLogQuery, AuditLogRow, BotActivityStat, BotRuntime,
    CreateBotInput, CreateTokenInput, DailyReportSummaryDto, GatewayCache, IngressMode,
    MethodTargetStat, Metrics, NewAuditLog, ObservedHostQuery, ObservedHostRow, ObservedHostUpsert,
    StoreApi, TelegramBackupConfigDto, TelegramSecurityConfigDto, TokenActivityStat,
    UpdateBotPatch, UpdateMode, UpdateTelegramBackupRequest, UpdateTelegramSecurityRequest,
    UpdateTokenPatch, VirtualTokenRecord, VirtualWebhookPatch,
};

const AUDIT_CHANNEL_CAPACITY: usize = 1024;
const DEFAULT_AUDIT_LIMIT: i64 = 100;
const MAX_AUDIT_LIMIT: i64 = 1000;

/// SQLite-backed persistence layer with an encrypted token cipher and in-memory cache.
#[derive(Clone)]
pub struct SqliteStore {
    pool: SqlitePool,
    cipher: Arc<MasterCipher>,
    cache: Arc<RwLock<GatewayCache>>,
}

impl SqliteStore {
    /// Open/create the SQLite database in WAL mode, run migrations, and populate the cache.
    pub async fn connect(config: &AppConfig, cipher: Arc<MasterCipher>) -> Result<Self> {
        if let Some(parent) = config.db_path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await.with_context(|| {
                    format!("Failed to create DB parent directory {}", parent.display())
                })?;
            }
        }

        let opts = SqliteConnectOptions::new()
            .filename(&config.db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .with_context(|| format!("Failed to connect SQLite at {}", config.db_path.display()))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("Failed to run SQLite migrations")?;

        let store = Self {
            pool,
            cipher,
            cache: Arc::new(RwLock::new(GatewayCache::default())),
        };
        store.reload_cache().await?;
        Ok(store)
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Spawn an async audit log writer bound to this store's pool.
    pub fn spawn_audit_worker(
        &self,
        max_rows: i64,
        metrics: Arc<Metrics>,
    ) -> mpsc::Sender<NewAuditLog> {
        spawn_audit_worker_inner(self.pool.clone(), max_rows, metrics)
    }

    fn row_to_bot(&self, row: &SqliteRow) -> Result<BotRuntime> {
        let real_token_enc: Vec<u8> = row.try_get("real_token_enc")?;
        let real_token = self.cipher.decrypt(&real_token_enc)?;
        let ingress_str: String = row.try_get("ingress_mode")?;
        let ingress_mode = IngressMode::parse(&ingress_str)
            .ok_or_else(|| anyhow!("Invalid ingress_mode in DB: {ingress_str}"))?;
        let enabled_int: i64 = row.try_get("enabled")?;

        Ok(BotRuntime {
            id: row.try_get("id")?,
            tg_bot_id: row.try_get("tg_bot_id")?,
            name: row.try_get("name")?,
            username: row.try_get("username")?,
            real_token_masked: mask_token(&real_token),
            real_token,
            ingress_mode,
            webhook_secret: row.try_get("webhook_secret")?,
            last_update_offset: row.try_get("last_update_offset")?,
            enabled: enabled_int != 0,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }

    fn row_to_token(row: &SqliteRow) -> Result<VirtualTokenRecord> {
        let update_mode_str: String = row.try_get("update_mode")?;
        let update_mode = UpdateMode::parse(&update_mode_str)
            .ok_or_else(|| anyhow!("Invalid update_mode in DB: {update_mode_str}"))?;

        let allow_file_download_int: i64 = row.try_get("allow_file_download")?;
        let auto_block_int: i64 = row.try_get("auto_block_on_blacklist")?;
        let allow_updates_int: i64 = row.try_get("allow_updates")?;
        let enabled_int: i64 = row.try_get("enabled")?;
        let rps: i64 = row.try_get("rate_limit_rps")?;
        let burst: i64 = row.try_get("rate_limit_burst")?;

        Ok(VirtualTokenRecord {
            id: row.try_get("id")?,
            bot_id: row.try_get("bot_id")?,
            name: row.try_get("name")?,
            comment: row.try_get("comment")?,
            token_hash: row.try_get("token_hash")?,
            token_prefix: row.try_get("token_prefix")?,
            allow_methods: parse_json_col(row, "allow_methods")?,
            deny_methods: parse_json_col(row, "deny_methods")?,
            allowed_chat_ids: parse_json_col(row, "allowed_chat_ids")?,
            allowed_ips: parse_json_col(row, "allowed_ips")?,
            allowed_asns: parse_json_col(row, "allowed_asns")?,
            auto_block_on_blacklist: auto_block_int != 0,
            allow_file_download: allow_file_download_int != 0,
            rate_limit_rps: u32::try_from(rps.max(0)).unwrap_or(u32::MAX),
            rate_limit_burst: u32::try_from(burst.max(0)).unwrap_or(u32::MAX),
            allow_updates: allow_updates_int != 0,
            update_mode,
            routing_group: row.try_get("routing_group")?,
            filter_update_types: parse_json_col(row, "filter_update_types")?,
            filter_chat_ids: parse_json_col(row, "filter_chat_ids")?,
            filter_user_ids: parse_json_col(row, "filter_user_ids")?,
            filter_command_prefixes: parse_json_col(row, "filter_command_prefixes")?,
            filter_callback_prefixes: parse_json_col(row, "filter_callback_prefixes")?,
            virtual_webhook_url: row.try_get("virtual_webhook_url")?,
            virtual_webhook_secret: row.try_get("virtual_webhook_secret")?,
            virtual_webhook_allowed_updates: parse_json_col(
                row,
                "virtual_webhook_allowed_updates",
            )?,
            last_webhook_error: row.try_get("last_webhook_error")?,
            last_webhook_error_at: row.try_get("last_webhook_error_at")?,
            enabled: enabled_int != 0,
            last_used_at: row.try_get("last_used_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }

    async fn fetch_bot_row(&self, bot_id: i64) -> Result<Option<BotRuntime>> {
        let row = sqlx::query(
            "SELECT id, tg_bot_id, name, username, real_token_enc, ingress_mode, webhook_secret,
                    last_update_offset, enabled, created_at, updated_at
             FROM bots WHERE id = ?",
        )
        .bind(bot_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(|r| self.row_to_bot(r)).transpose()
    }

    async fn fetch_token_row(&self, token_id: i64) -> Result<Option<VirtualTokenRecord>> {
        let row = sqlx::query(
            "SELECT id, bot_id, name, comment, token_hash, token_prefix, allow_methods, deny_methods,
                    allowed_chat_ids, allowed_ips, allowed_asns, auto_block_on_blacklist,
                    allow_file_download, rate_limit_rps, rate_limit_burst,
                    allow_updates, update_mode, routing_group, filter_update_types, filter_chat_ids,
                    filter_user_ids, filter_command_prefixes, filter_callback_prefixes,
                    virtual_webhook_url, virtual_webhook_secret, virtual_webhook_allowed_updates,
                    last_webhook_error, last_webhook_error_at, enabled, last_used_at,
                    created_at, updated_at
             FROM virtual_tokens WHERE id = ?",
        )
        .bind(token_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(Self::row_to_token).transpose()
    }
}

/// Spawn a background worker that persists queued audit log entries and prunes older rows
/// beyond `max_rows`.
pub fn spawn_audit_worker(
    _store: Arc<dyn StoreApi>,
    pool: SqlitePool,
    max_rows: i64,
    metrics: Arc<Metrics>,
) -> mpsc::Sender<NewAuditLog> {
    spawn_audit_worker_inner(pool, max_rows, metrics)
}

fn spawn_audit_worker_inner(
    pool: SqlitePool,
    max_rows: i64,
    metrics: Arc<Metrics>,
) -> mpsc::Sender<NewAuditLog> {
    let (tx, mut rx) = mpsc::channel::<NewAuditLog>(AUDIT_CHANNEL_CAPACITY);
    tokio::spawn(async move {
        while let Some(entry) = rx.recv().await {
            if let Err(err) = insert_audit_row(&pool, &entry).await {
                metrics.audit_dropped.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(error = %err, "Failed to insert audit log entry");
                continue;
            }
            if max_rows > 0 {
                if let Err(err) = prune_audit_logs(&pool, max_rows).await {
                    tracing::warn!(error = %err, "Failed to prune audit logs");
                }
            }
        }
    });
    tx
}

async fn insert_audit_row(pool: &SqlitePool, entry: &NewAuditLog) -> Result<()> {
    sqlx::query(
        "INSERT INTO audit_logs (
             timestamp, bot_id, virtual_token_id, method, status_code, decision, duration_ms, detail,
             client_ip, client_host, client_asn, client_as_name, client_country, direction
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(now_iso())
    .bind(entry.bot_id)
    .bind(entry.virtual_token_id)
    .bind(&entry.method)
    .bind(i64::from(entry.status_code))
    .bind(&entry.decision)
    .bind(entry.duration_ms)
    .bind(&entry.detail)
    .bind(&entry.client_ip)
    .bind(&entry.client_host)
    .bind(entry.client_asn.map(i64::from))
    .bind(&entry.client_as_name)
    .bind(&entry.client_country)
    .bind(if entry.direction.is_empty() {
        "outbound"
    } else {
        entry.direction.as_str()
    })
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete audit log rows beyond the newest `max_rows` entries.
pub async fn prune_audit_logs(pool: &SqlitePool, max_rows: i64) -> Result<u64> {
    if max_rows <= 0 {
        return Ok(0);
    }
    let res = sqlx::query(
        "DELETE FROM audit_logs
         WHERE id NOT IN (SELECT id FROM audit_logs ORDER BY id DESC LIMIT ?)",
    )
    .bind(max_rows)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

#[async_trait]
impl StoreApi for SqliteStore {
    fn cache(&self) -> &Arc<RwLock<GatewayCache>> {
        &self.cache
    }

    async fn reload_cache(&self) -> Result<()> {
        let bot_rows = sqlx::query(
            "SELECT id, tg_bot_id, name, username, real_token_enc, ingress_mode, webhook_secret,
                    last_update_offset, enabled, created_at, updated_at
             FROM bots ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await?;

        let token_rows = sqlx::query(
            "SELECT id, bot_id, name, comment, token_hash, token_prefix, allow_methods, deny_methods,
                    allowed_chat_ids, allowed_ips, allowed_asns, auto_block_on_blacklist,
                    allow_file_download, rate_limit_rps, rate_limit_burst,
                    allow_updates, update_mode, routing_group, filter_update_types, filter_chat_ids,
                    filter_user_ids, filter_command_prefixes, filter_callback_prefixes,
                    virtual_webhook_url, virtual_webhook_secret, virtual_webhook_allowed_updates,
                    last_webhook_error, last_webhook_error_at, enabled, last_used_at,
                    created_at, updated_at
             FROM virtual_tokens ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut next = GatewayCache {
            bots_by_id: HashMap::with_capacity(bot_rows.len()),
            bot_id_by_tg_id: HashMap::with_capacity(bot_rows.len()),
            tokens_by_id: HashMap::with_capacity(token_rows.len()),
            token_id_by_hash: HashMap::with_capacity(token_rows.len()),
            tokens_by_bot: HashMap::new(),
        };

        for row in &bot_rows {
            let bot = self.row_to_bot(row)?;
            next.bot_id_by_tg_id.insert(bot.tg_bot_id, bot.id);
            next.bots_by_id.insert(bot.id, bot);
        }

        for row in &token_rows {
            let token = Self::row_to_token(row)?;
            next.token_id_by_hash
                .insert(token.token_hash.clone(), token.id);
            next.tokens_by_bot
                .entry(token.bot_id)
                .or_default()
                .push(token.id);
            next.tokens_by_id.insert(token.id, token);
        }

        let mut guard = self.cache.write().await;
        *guard = next;
        Ok(())
    }

    async fn create_bot(&self, input: CreateBotInput) -> Result<BotRuntime> {
        let encrypted = self.cipher.encrypt(&input.real_token)?;
        let now = now_iso();
        let res = sqlx::query(
            "INSERT INTO bots (tg_bot_id, name, username, real_token_enc, ingress_mode, webhook_secret,
                               last_update_offset, enabled, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?)",
        )
        .bind(input.tg_bot_id)
        .bind(&input.name)
        .bind(&input.username)
        .bind(encrypted)
        .bind(input.ingress_mode.as_str())
        .bind(&input.webhook_secret)
        .bind(i64::from(input.enabled))
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        let bot_id = res.last_insert_rowid();
        self.reload_cache().await?;
        let guard = self.cache.read().await;
        guard
            .bots_by_id
            .get(&bot_id)
            .cloned()
            .ok_or_else(|| anyhow!("Created bot {bot_id} missing from cache"))
    }

    async fn update_bot(&self, bot_id: i64, patch: UpdateBotPatch) -> Result<Option<BotRuntime>> {
        let Some(existing) = self.fetch_bot_row(bot_id).await? else {
            return Ok(None);
        };

        let name = patch.name.unwrap_or(existing.name);
        let username = patch.username.unwrap_or(existing.username);
        let real_token = patch.real_token.unwrap_or(existing.real_token);
        let real_token_enc = self.cipher.encrypt(&real_token)?;
        let ingress_mode = patch.ingress_mode.unwrap_or(existing.ingress_mode);
        let enabled = patch.enabled.unwrap_or(existing.enabled);
        let now = now_iso();

        sqlx::query(
            "UPDATE bots
             SET name = ?, username = ?, real_token_enc = ?, ingress_mode = ?, enabled = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(name)
        .bind(username)
        .bind(real_token_enc)
        .bind(ingress_mode.as_str())
        .bind(i64::from(enabled))
        .bind(&now)
        .bind(bot_id)
        .execute(&self.pool)
        .await?;

        self.reload_cache().await?;
        let guard = self.cache.read().await;
        Ok(guard.bots_by_id.get(&bot_id).cloned())
    }

    async fn delete_bot(&self, bot_id: i64) -> Result<bool> {
        let res = sqlx::query("DELETE FROM bots WHERE id = ?")
            .bind(bot_id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() > 0 {
            self.reload_cache().await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    async fn update_bot_offset(&self, bot_id: i64, offset: i64) -> Result<()> {
        let now = now_iso();
        sqlx::query("UPDATE bots SET last_update_offset = ?, updated_at = ? WHERE id = ?")
            .bind(offset)
            .bind(&now)
            .bind(bot_id)
            .execute(&self.pool)
            .await?;

        let mut guard = self.cache.write().await;
        if let Some(bot) = guard.bots_by_id.get_mut(&bot_id) {
            bot.last_update_offset = offset;
            bot.updated_at = now;
        }
        Ok(())
    }

    async fn create_virtual_token(
        &self,
        input: CreateTokenInput,
    ) -> Result<(VirtualTokenRecord, String)> {
        let bot_row = sqlx::query("SELECT tg_bot_id FROM bots WHERE id = ?")
            .bind(input.bot_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| anyhow!("Bot {} not found", input.bot_id))?;
        let tg_bot_id: i64 = bot_row.try_get("tg_bot_id")?;

        let plain_token = generate_virtual_token(tg_bot_id);
        let token_hash = sha256_hex(&plain_token);
        let token_prefix = build_token_prefix(&plain_token);
        let now = now_iso();

        let res = sqlx::query(
            "INSERT INTO virtual_tokens (
                bot_id, name, comment, token_hash, token_prefix, allow_methods, deny_methods,
                allowed_chat_ids, allowed_ips, allowed_asns, auto_block_on_blacklist,
                allow_file_download, rate_limit_rps, rate_limit_burst,
                allow_updates, update_mode, routing_group, filter_update_types, filter_chat_ids,
                filter_user_ids, filter_command_prefixes, filter_callback_prefixes,
                enabled, created_at, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(input.bot_id)
        .bind(&input.name)
        .bind(&input.comment)
        .bind(&token_hash)
        .bind(&token_prefix)
        .bind(serde_json::to_string(&input.allow_methods)?)
        .bind(serde_json::to_string(&input.deny_methods)?)
        .bind(serde_json::to_string(&input.allowed_chat_ids)?)
        .bind(serde_json::to_string(&input.allowed_ips)?)
        .bind(serde_json::to_string(&input.allowed_asns)?)
        .bind(i64::from(input.auto_block_on_blacklist))
        .bind(i64::from(input.allow_file_download))
        .bind(i64::from(input.rate_limit_rps))
        .bind(i64::from(input.rate_limit_burst))
        .bind(i64::from(input.allow_updates))
        .bind(input.update_mode.as_str())
        .bind(&input.routing_group)
        .bind(serde_json::to_string(&input.filter_update_types)?)
        .bind(serde_json::to_string(&input.filter_chat_ids)?)
        .bind(serde_json::to_string(&input.filter_user_ids)?)
        .bind(serde_json::to_string(&input.filter_command_prefixes)?)
        .bind(serde_json::to_string(&input.filter_callback_prefixes)?)
        .bind(i64::from(input.enabled))
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        let token_id = res.last_insert_rowid();
        self.reload_cache().await?;
        let guard = self.cache.read().await;
        let rec = guard
            .tokens_by_id
            .get(&token_id)
            .cloned()
            .ok_or_else(|| anyhow!("Created token {token_id} missing from cache"))?;
        Ok((rec, plain_token))
    }

    async fn update_virtual_token(
        &self,
        token_id: i64,
        patch: UpdateTokenPatch,
    ) -> Result<Option<VirtualTokenRecord>> {
        let Some(existing) = self.fetch_token_row(token_id).await? else {
            return Ok(None);
        };

        let name = patch.name.unwrap_or(existing.name);
        let comment = patch.comment.unwrap_or(existing.comment);
        let allow_methods = patch.allow_methods.unwrap_or(existing.allow_methods);
        let deny_methods = patch.deny_methods.unwrap_or(existing.deny_methods);
        let allowed_chat_ids = patch.allowed_chat_ids.unwrap_or(existing.allowed_chat_ids);
        let allowed_ips = patch.allowed_ips.unwrap_or(existing.allowed_ips);
        let allowed_asns = patch.allowed_asns.unwrap_or(existing.allowed_asns);
        let auto_block_on_blacklist = patch
            .auto_block_on_blacklist
            .unwrap_or(existing.auto_block_on_blacklist);
        let allow_file_download = patch
            .allow_file_download
            .unwrap_or(existing.allow_file_download);
        let rate_limit_rps = patch.rate_limit_rps.unwrap_or(existing.rate_limit_rps);
        let rate_limit_burst = patch.rate_limit_burst.unwrap_or(existing.rate_limit_burst);
        let allow_updates = patch.allow_updates.unwrap_or(existing.allow_updates);
        let update_mode = patch.update_mode.unwrap_or(existing.update_mode);
        let routing_group = patch.routing_group.unwrap_or(existing.routing_group);
        let filter_update_types = patch
            .filter_update_types
            .unwrap_or(existing.filter_update_types);
        let filter_chat_ids = patch.filter_chat_ids.unwrap_or(existing.filter_chat_ids);
        let filter_user_ids = patch.filter_user_ids.unwrap_or(existing.filter_user_ids);
        let filter_command_prefixes = patch
            .filter_command_prefixes
            .unwrap_or(existing.filter_command_prefixes);
        let filter_callback_prefixes = patch
            .filter_callback_prefixes
            .unwrap_or(existing.filter_callback_prefixes);
        let virtual_webhook_url = patch
            .virtual_webhook_url
            .unwrap_or(existing.virtual_webhook_url);
        let virtual_webhook_secret = patch
            .virtual_webhook_secret
            .unwrap_or(existing.virtual_webhook_secret);
        let virtual_webhook_allowed_updates = patch
            .virtual_webhook_allowed_updates
            .unwrap_or(existing.virtual_webhook_allowed_updates);
        let enabled = patch.enabled.unwrap_or(existing.enabled);
        let now = now_iso();

        sqlx::query(
            "UPDATE virtual_tokens
             SET name = ?, comment = ?, allow_methods = ?, deny_methods = ?, allowed_chat_ids = ?,
                 allowed_ips = ?, allowed_asns = ?, auto_block_on_blacklist = ?,
                 allow_file_download = ?, rate_limit_rps = ?, rate_limit_burst = ?,
                 allow_updates = ?, update_mode = ?, routing_group = ?,
                 filter_update_types = ?, filter_chat_ids = ?, filter_user_ids = ?,
                 filter_command_prefixes = ?, filter_callback_prefixes = ?,
                 virtual_webhook_url = ?, virtual_webhook_secret = ?,
                 virtual_webhook_allowed_updates = ?, enabled = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(name)
        .bind(comment)
        .bind(serde_json::to_string(&allow_methods)?)
        .bind(serde_json::to_string(&deny_methods)?)
        .bind(serde_json::to_string(&allowed_chat_ids)?)
        .bind(serde_json::to_string(&allowed_ips)?)
        .bind(serde_json::to_string(&allowed_asns)?)
        .bind(i64::from(auto_block_on_blacklist))
        .bind(i64::from(allow_file_download))
        .bind(i64::from(rate_limit_rps))
        .bind(i64::from(rate_limit_burst))
        .bind(i64::from(allow_updates))
        .bind(update_mode.as_str())
        .bind(routing_group)
        .bind(serde_json::to_string(&filter_update_types)?)
        .bind(serde_json::to_string(&filter_chat_ids)?)
        .bind(serde_json::to_string(&filter_user_ids)?)
        .bind(serde_json::to_string(&filter_command_prefixes)?)
        .bind(serde_json::to_string(&filter_callback_prefixes)?)
        .bind(virtual_webhook_url)
        .bind(virtual_webhook_secret)
        .bind(serde_json::to_string(&virtual_webhook_allowed_updates)?)
        .bind(i64::from(enabled))
        .bind(&now)
        .bind(token_id)
        .execute(&self.pool)
        .await?;

        self.reload_cache().await?;
        let guard = self.cache.read().await;
        Ok(guard.tokens_by_id.get(&token_id).cloned())
    }

    async fn rotate_virtual_token(
        &self,
        token_id: i64,
    ) -> Result<Option<(VirtualTokenRecord, String)>> {
        let row = sqlx::query(
            "SELECT b.tg_bot_id
             FROM virtual_tokens vt
             JOIN bots b ON b.id = vt.bot_id
             WHERE vt.id = ?",
        )
        .bind(token_id)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };
        let tg_bot_id: i64 = row.try_get("tg_bot_id")?;

        let plain_token = generate_virtual_token(tg_bot_id);
        let token_hash = sha256_hex(&plain_token);
        let token_prefix = build_token_prefix(&plain_token);
        let now = now_iso();

        sqlx::query(
            "UPDATE virtual_tokens
             SET token_hash = ?, token_prefix = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(&token_hash)
        .bind(&token_prefix)
        .bind(&now)
        .bind(token_id)
        .execute(&self.pool)
        .await?;

        self.reload_cache().await?;
        let guard = self.cache.read().await;
        Ok(guard
            .tokens_by_id
            .get(&token_id)
            .cloned()
            .map(|rec| (rec, plain_token)))
    }

    async fn delete_virtual_token(&self, token_id: i64) -> Result<bool> {
        let res = sqlx::query("DELETE FROM virtual_tokens WHERE id = ?")
            .bind(token_id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() > 0 {
            self.reload_cache().await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    async fn set_virtual_webhook(
        &self,
        token_id: i64,
        patch: VirtualWebhookPatch,
    ) -> Result<Option<VirtualTokenRecord>> {
        let now = now_iso();
        let res = sqlx::query(
            "UPDATE virtual_tokens
             SET virtual_webhook_url = ?,
                 virtual_webhook_secret = ?,
                 virtual_webhook_allowed_updates = ?,
                 last_webhook_error = '',
                 last_webhook_error_at = NULL,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(&patch.url)
        .bind(&patch.secret_token)
        .bind(serde_json::to_string(&patch.allowed_updates)?)
        .bind(&now)
        .bind(token_id)
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 0 {
            return Ok(None);
        }

        self.reload_cache().await?;
        let guard = self.cache.read().await;
        Ok(guard.tokens_by_id.get(&token_id).cloned())
    }

    async fn record_webhook_error(&self, token_id: i64, err: &str) -> Result<()> {
        let now = now_iso();
        sqlx::query(
            "UPDATE virtual_tokens
             SET last_webhook_error = ?, last_webhook_error_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(err)
        .bind(&now)
        .bind(&now)
        .bind(token_id)
        .execute(&self.pool)
        .await?;

        let mut guard = self.cache.write().await;
        if let Some(tok) = guard.tokens_by_id.get_mut(&token_id) {
            tok.last_webhook_error = err.to_string();
            tok.last_webhook_error_at = Some(now.clone());
            tok.updated_at = now;
        }
        Ok(())
    }

    async fn clear_webhook_error(&self, token_id: i64) -> Result<()> {
        let now = now_iso();
        sqlx::query(
            "UPDATE virtual_tokens
             SET last_webhook_error = '', last_webhook_error_at = NULL, updated_at = ?
             WHERE id = ?",
        )
        .bind(&now)
        .bind(token_id)
        .execute(&self.pool)
        .await?;

        let mut guard = self.cache.write().await;
        if let Some(tok) = guard.tokens_by_id.get_mut(&token_id) {
            tok.last_webhook_error.clear();
            tok.last_webhook_error_at = None;
            tok.updated_at = now;
        }
        Ok(())
    }

    async fn touch_token_last_used(&self, token_id: i64) -> Result<()> {
        let now = now_iso();
        sqlx::query("UPDATE virtual_tokens SET last_used_at = ? WHERE id = ?")
            .bind(&now)
            .bind(token_id)
            .execute(&self.pool)
            .await?;

        let mut guard = self.cache.write().await;
        if let Some(tok) = guard.tokens_by_id.get_mut(&token_id) {
            tok.last_used_at = Some(now);
        }
        Ok(())
    }

    async fn query_audit_logs(&self, q: AuditLogQuery) -> Result<Vec<AuditLogRow>> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT id, timestamp, bot_id, virtual_token_id, method, status_code, decision, duration_ms, detail,
                    client_ip, client_host, client_asn, client_as_name, client_country, direction
             FROM audit_logs WHERE 1=1",
        );

        if let Some(bot_id) = q.bot_id {
            qb.push(" AND bot_id = ");
            qb.push_bind(bot_id);
        }
        if let Some(token_id) = q.virtual_token_id {
            qb.push(" AND virtual_token_id = ");
            qb.push_bind(token_id);
        }
        if let Some(ref decision) = q.decision {
            if !decision.is_empty() {
                qb.push(" AND decision = ");
                qb.push_bind(decision);
            }
        }
        if let Some(ref client_ip) = q.client_ip {
            if !client_ip.trim().is_empty() {
                qb.push(" AND client_ip = ");
                qb.push_bind(client_ip.trim().to_string());
            }
        }

        let limit = q
            .limit
            .unwrap_or(DEFAULT_AUDIT_LIMIT)
            .clamp(1, MAX_AUDIT_LIMIT);
        let offset = q.offset.unwrap_or(0).max(0);
        qb.push(" ORDER BY id DESC LIMIT ");
        qb.push_bind(limit);
        qb.push(" OFFSET ");
        qb.push_bind(offset);

        let rows = qb.build().fetch_all(&self.pool).await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let asn_raw: Option<i64> = row.try_get("client_asn")?;
            out.push(AuditLogRow {
                id: row.try_get("id")?,
                timestamp: row.try_get("timestamp")?,
                bot_id: row.try_get("bot_id")?,
                virtual_token_id: row.try_get("virtual_token_id")?,
                method: row.try_get("method")?,
                status_code: row.try_get("status_code")?,
                decision: row.try_get("decision")?,
                duration_ms: row.try_get("duration_ms")?,
                detail: row.try_get("detail")?,
                client_ip: row.try_get("client_ip")?,
                client_host: row.try_get("client_host")?,
                client_asn: asn_raw.and_then(|v| u32::try_from(v).ok()),
                client_as_name: row.try_get("client_as_name")?,
                client_country: row.try_get("client_country")?,
                direction: row.try_get("direction")?,
            });
        }
        Ok(out)
    }

    async fn insert_audit_log(&self, entry: NewAuditLog) -> Result<()> {
        insert_audit_row(&self.pool, &entry).await
    }

    async fn get_admin_password_hash(&self, username: &str) -> Result<Option<String>> {
        let row = sqlx::query("SELECT password_hash FROM admin_users WHERE username = ?")
            .bind(username)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|r| r.try_get::<String, _>("password_hash"))
            .transpose()
            .map_err(Into::into)
    }

    async fn upsert_admin_user(&self, username: &str, password_hash: &str) -> Result<()> {
        let now = now_iso();
        sqlx::query(
            "INSERT INTO admin_users (username, password_hash, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT(username) DO UPDATE SET
                 password_hash = excluded.password_hash,
                 updated_at = excluded.updated_at",
        )
        .bind(username)
        .bind(password_hash)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn create_session(
        &self,
        token_hash: &str,
        username: &str,
        expires_at: &str,
    ) -> Result<()> {
        let now = now_iso();
        sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(&now)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "INSERT INTO sessions (token_hash, username, expires_at, created_at)
             VALUES (?, ?, ?, ?)",
        )
        .bind(token_hash)
        .bind(username)
        .bind(expires_at)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn get_session_username(&self, token_hash: &str) -> Result<Option<String>> {
        let now = now_iso();
        let row =
            sqlx::query("SELECT username FROM sessions WHERE token_hash = ? AND expires_at > ?")
                .bind(token_hash)
                .bind(&now)
                .fetch_optional(&self.pool)
                .await?;
        row.map(|r| r.try_get::<String, _>("username"))
            .transpose()
            .map_err(Into::into)
    }

    async fn delete_session(&self, token_hash: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(token_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn backup_sqlite(&self, dest_path: &Path) -> Result<()> {
        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }
        if tokio::fs::try_exists(dest_path).await.unwrap_or(false) {
            tokio::fs::remove_file(dest_path).await?;
        }
        let dest_str = dest_path
            .to_str()
            .ok_or_else(|| anyhow!("Backup path is not valid UTF-8"))?;
        sqlx::query("VACUUM INTO ?")
            .bind(dest_str)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn get_telegram_backup_config(&self) -> Result<TelegramBackupConfigDto> {
        let row = sqlx::query(
            "SELECT enabled, bot_id, chat_id, message_thread_id, interval_hours,
                    last_run_at, last_status, last_error, updated_at
             FROM telegram_backup_config WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;

        match row {
            Some(r) => {
                let enabled_int: i64 = r.try_get("enabled")?;
                let interval_raw: i64 = r.try_get("interval_hours")?;
                Ok(TelegramBackupConfigDto {
                    enabled: enabled_int != 0,
                    bot_id: r.try_get("bot_id")?,
                    chat_id: r.try_get("chat_id")?,
                    message_thread_id: r.try_get("message_thread_id")?,
                    interval_hours: u32::try_from(interval_raw.max(1)).unwrap_or(24),
                    last_run_at: r.try_get("last_run_at")?,
                    last_status: r.try_get("last_status")?,
                    last_error: r.try_get("last_error")?,
                    updated_at: r.try_get("updated_at")?,
                })
            }
            None => Ok(TelegramBackupConfigDto::default()),
        }
    }

    async fn save_telegram_backup_config(
        &self,
        input: UpdateTelegramBackupRequest,
    ) -> Result<TelegramBackupConfigDto> {
        let now = now_iso();
        let interval = i64::from(input.interval_hours.max(1));
        sqlx::query(
            "INSERT INTO telegram_backup_config (
                 id, enabled, bot_id, chat_id, message_thread_id, interval_hours,
                 last_run_at, last_status, last_error, updated_at
             ) VALUES (1, ?, ?, ?, ?, ?, NULL, '', '', ?)
             ON CONFLICT(id) DO UPDATE SET
                 enabled = excluded.enabled,
                 bot_id = excluded.bot_id,
                 chat_id = excluded.chat_id,
                 message_thread_id = excluded.message_thread_id,
                 interval_hours = excluded.interval_hours,
                 updated_at = excluded.updated_at",
        )
        .bind(if input.enabled { 1_i64 } else { 0_i64 })
        .bind(input.bot_id)
        .bind(input.chat_id)
        .bind(input.message_thread_id)
        .bind(interval)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_telegram_backup_config().await
    }

    async fn record_telegram_backup_result(
        &self,
        run_at: &str,
        status: &str,
        error: &str,
    ) -> Result<()> {
        let now = now_iso();
        sqlx::query(
            "INSERT INTO telegram_backup_config (
                 id, enabled, bot_id, chat_id, message_thread_id, interval_hours,
                 last_run_at, last_status, last_error, updated_at
             ) VALUES (1, 0, NULL, NULL, NULL, 24, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                 last_run_at = excluded.last_run_at,
                 last_status = excluded.last_status,
                 last_error = excluded.last_error,
                 updated_at = excluded.updated_at",
        )
        .bind(run_at)
        .bind(status)
        .bind(error)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn upsert_observed_host(&self, item: ObservedHostUpsert) -> Result<()> {
        if item.ip.trim().is_empty() {
            return Ok(());
        }
        let bot_id_key = item.bot_id.unwrap_or(0);
        let token_id_key = item.virtual_token_id.unwrap_or(0);
        let blocked_inc: i64 = if item.blocked { 1 } else { 0 };
        let seen_at = if item.seen_at.is_empty() {
            now_iso()
        } else {
            item.seen_at
        };

        sqlx::query(
            "INSERT INTO observed_hosts (
                 ip, hostname, asn, as_name, country, role, bot_id_key, token_id_key,
                 last_method, last_target, request_count, blocked_count, first_seen_at, last_seen_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)
             ON CONFLICT(ip, role, bot_id_key, token_id_key) DO UPDATE SET
                 hostname = CASE WHEN excluded.hostname != '' THEN excluded.hostname ELSE observed_hosts.hostname END,
                 asn = COALESCE(excluded.asn, observed_hosts.asn),
                 as_name = CASE WHEN excluded.as_name != '' THEN excluded.as_name ELSE observed_hosts.as_name END,
                 country = CASE WHEN excluded.country != '' THEN excluded.country ELSE observed_hosts.country END,
                 last_method = CASE WHEN excluded.last_method != '' THEN excluded.last_method ELSE observed_hosts.last_method END,
                 last_target = CASE WHEN excluded.last_target != '' THEN excluded.last_target ELSE observed_hosts.last_target END,
                 request_count = observed_hosts.request_count + 1,
                 blocked_count = observed_hosts.blocked_count + excluded.blocked_count,
                 last_seen_at = excluded.last_seen_at",
        )
        .bind(item.ip.trim())
        .bind(item.hostname.trim())
        .bind(item.asn.map(i64::from))
        .bind(item.as_name.trim())
        .bind(item.country.trim())
        .bind(item.role.trim())
        .bind(bot_id_key)
        .bind(token_id_key)
        .bind(item.method.trim())
        .bind(item.target.trim())
        .bind(blocked_inc)
        .bind(&seen_at)
        .bind(&seen_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn query_observed_hosts(&self, q: ObservedHostQuery) -> Result<Vec<ObservedHostRow>> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT id, ip, hostname, asn, as_name, country, role, bot_id_key, token_id_key,
                    last_method, last_target, request_count, blocked_count, first_seen_at, last_seen_at
             FROM observed_hosts WHERE 1=1",
        );

        if let Some(ref role) = q.role {
            if !role.trim().is_empty() {
                qb.push(" AND role = ");
                qb.push_bind(role.trim().to_string());
            }
        }
        if let Some(bot_id) = q.bot_id {
            qb.push(" AND bot_id_key = ");
            qb.push_bind(bot_id);
        }

        let limit = q.limit.unwrap_or(200).clamp(1, 1000);
        qb.push(" ORDER BY last_seen_at DESC LIMIT ");
        qb.push_bind(limit);

        let rows = qb.build().fetch_all(&self.pool).await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let bot_key: i64 = row.try_get("bot_id_key")?;
            let tok_key: i64 = row.try_get("token_id_key")?;
            let asn_raw: Option<i64> = row.try_get("asn")?;
            out.push(ObservedHostRow {
                id: row.try_get("id")?,
                ip: row.try_get("ip")?,
                hostname: row.try_get("hostname")?,
                asn: asn_raw.and_then(|v| u32::try_from(v).ok()),
                as_name: row.try_get("as_name")?,
                country: row.try_get("country")?,
                role: row.try_get("role")?,
                bot_id: if bot_key > 0 { Some(bot_key) } else { None },
                virtual_token_id: if tok_key > 0 { Some(tok_key) } else { None },
                last_method: row.try_get("last_method")?,
                last_target: row.try_get("last_target")?,
                request_count: row.try_get("request_count")?,
                blocked_count: row.try_get("blocked_count")?,
                first_seen_at: row.try_get("first_seen_at")?,
                last_seen_at: row.try_get("last_seen_at")?,
            });
        }
        Ok(out)
    }

    async fn get_daily_report_summary(&self, window_hours: u32) -> Result<DailyReportSummaryDto> {
        let hours = window_hours.max(1);
        let generated_at = now_iso();
        let window_start =
            (chrono::Utc::now() - chrono::Duration::hours(i64::from(hours))).to_rfc3339();

        let totals = sqlx::query(
            "SELECT
                 COUNT(*) AS total_requests,
                 COALESCE(SUM(CASE WHEN decision = 'allowed' THEN 1 ELSE 0 END), 0) AS allowed_requests,
                 COALESCE(SUM(CASE WHEN decision = 'denied' THEN 1 ELSE 0 END), 0) AS denied_requests,
                 COALESCE(SUM(CASE WHEN decision = 'rate_limited' THEN 1 ELSE 0 END), 0) AS rate_limited_requests,
                 COALESCE(SUM(CASE WHEN decision = 'upstream_error' THEN 1 ELSE 0 END), 0) AS upstream_errors,
                 COALESCE(SUM(CASE WHEN detail LIKE '%auto-disabled%' THEN 1 ELSE 0 END), 0) AS auto_disabled_tokens
             FROM audit_logs
             WHERE timestamp >= ?",
        )
        .bind(&window_start)
        .fetch_one(&self.pool)
        .await?;

        let hosts_count_row =
            sqlx::query("SELECT COUNT(*) AS cnt FROM observed_hosts WHERE last_seen_at >= ?")
                .bind(&window_start)
                .fetch_one(&self.pool)
                .await?;

        let cache = self.cache.read().await;

        let bot_rows = sqlx::query(
            "SELECT
                 bot_id,
                 COUNT(*) AS total,
                 COALESCE(SUM(CASE WHEN decision = 'allowed' THEN 1 ELSE 0 END), 0) AS allowed_cnt,
                 COALESCE(SUM(CASE WHEN decision = 'denied' THEN 1 ELSE 0 END), 0) AS denied_cnt,
                 COALESCE(SUM(CASE WHEN decision = 'rate_limited' THEN 1 ELSE 0 END), 0) AS rl_cnt
             FROM audit_logs
             WHERE timestamp >= ?
             GROUP BY bot_id
             ORDER BY total DESC
             LIMIT 15",
        )
        .bind(&window_start)
        .fetch_all(&self.pool)
        .await?;

        let mut top_bots = Vec::with_capacity(bot_rows.len());
        for r in bot_rows {
            let bot_id: Option<i64> = r.try_get("bot_id")?;
            let (bot_name, username) = match bot_id.and_then(|id| cache.bots_by_id.get(&id)) {
                Some(b) => (b.name.clone(), b.username.clone()),
                None => (
                    bot_id
                        .map(|id| format!("bot#{id}"))
                        .unwrap_or_else(|| "Unattributed".to_string()),
                    String::new(),
                ),
            };
            top_bots.push(BotActivityStat {
                bot_id,
                bot_name,
                username,
                requests_total: r.try_get("total")?,
                allowed_count: r.try_get("allowed_cnt")?,
                denied_count: r.try_get("denied_cnt")?,
                rate_limited_count: r.try_get("rl_cnt")?,
            });
        }

        let token_rows = sqlx::query(
            "SELECT
                 virtual_token_id,
                 COUNT(*) AS total,
                 COALESCE(SUM(CASE WHEN decision = 'allowed' THEN 1 ELSE 0 END), 0) AS allowed_cnt,
                 COALESCE(SUM(CASE WHEN decision = 'denied' THEN 1 ELSE 0 END), 0) AS denied_cnt,
                 COALESCE(SUM(CASE WHEN decision = 'rate_limited' THEN 1 ELSE 0 END), 0) AS rl_cnt
             FROM audit_logs
             WHERE timestamp >= ?
             GROUP BY virtual_token_id
             ORDER BY total DESC
             LIMIT 20",
        )
        .bind(&window_start)
        .fetch_all(&self.pool)
        .await?;

        let mut top_tokens = Vec::with_capacity(token_rows.len());
        for r in token_rows {
            let tok_id: Option<i64> = r.try_get("virtual_token_id")?;
            let (token_name, token_prefix, bot_name, enabled) =
                match tok_id.and_then(|id| cache.tokens_by_id.get(&id)) {
                    Some(t) => {
                        let bname = cache
                            .bots_by_id
                            .get(&t.bot_id)
                            .map(|b| b.name.clone())
                            .unwrap_or_else(|| format!("bot#{}", t.bot_id));
                        (t.name.clone(), t.token_prefix.clone(), bname, t.enabled)
                    }
                    None => (
                        tok_id
                            .map(|id| format!("token#{id}"))
                            .unwrap_or_else(|| "Unknown / Invalid Token".to_string()),
                        String::new(),
                        "-".to_string(),
                        false,
                    ),
                };
            top_tokens.push(TokenActivityStat {
                virtual_token_id: tok_id,
                token_name,
                token_prefix,
                bot_name,
                enabled,
                requests_total: r.try_get("total")?,
                allowed_count: r.try_get("allowed_cnt")?,
                denied_count: r.try_get("denied_cnt")?,
                rate_limited_count: r.try_get("rl_cnt")?,
            });
        }
        drop(cache);

        let host_rows = sqlx::query(
            "SELECT id, ip, hostname, asn, as_name, country, role, bot_id_key, token_id_key,
                    last_method, last_target, request_count, blocked_count, first_seen_at, last_seen_at
             FROM observed_hosts
             WHERE last_seen_at >= ?
             ORDER BY request_count DESC
             LIMIT 25",
        )
        .bind(&window_start)
        .fetch_all(&self.pool)
        .await?;

        let mut top_hosts = Vec::with_capacity(host_rows.len());
        for r in host_rows {
            let bot_key: i64 = r.try_get("bot_id_key")?;
            let tok_key: i64 = r.try_get("token_id_key")?;
            let asn_raw: Option<i64> = r.try_get("asn")?;
            top_hosts.push(ObservedHostRow {
                id: r.try_get("id")?,
                ip: r.try_get("ip")?,
                hostname: r.try_get("hostname")?,
                asn: asn_raw.and_then(|v| u32::try_from(v).ok()),
                as_name: r.try_get("as_name")?,
                country: r.try_get("country")?,
                role: r.try_get("role")?,
                bot_id: if bot_key > 0 { Some(bot_key) } else { None },
                virtual_token_id: if tok_key > 0 { Some(tok_key) } else { None },
                last_method: r.try_get("last_method")?,
                last_target: r.try_get("last_target")?,
                request_count: r.try_get("request_count")?,
                blocked_count: r.try_get("blocked_count")?,
                first_seen_at: r.try_get("first_seen_at")?,
                last_seen_at: r.try_get("last_seen_at")?,
            });
        }

        let dest_rows = sqlx::query(
            "SELECT
                 method,
                 COALESCE(NULLIF(client_host, ''), NULLIF(direction, ''), 'outbound') AS target,
                 COUNT(*) AS total,
                 COALESCE(SUM(CASE WHEN decision != 'allowed' THEN 1 ELSE 0 END), 0) AS denied_cnt
             FROM audit_logs
             WHERE timestamp >= ?
             GROUP BY method, target
             ORDER BY total DESC
             LIMIT 20",
        )
        .bind(&window_start)
        .fetch_all(&self.pool)
        .await?;

        let mut top_destinations = Vec::with_capacity(dest_rows.len());
        for r in dest_rows {
            top_destinations.push(MethodTargetStat {
                method: r.try_get("method")?,
                target: r.try_get("target")?,
                requests_total: r.try_get("total")?,
                denied_count: r.try_get("denied_cnt")?,
            });
        }

        let sec_rows = sqlx::query(
            "SELECT id, timestamp, bot_id, virtual_token_id, method, status_code, decision, duration_ms, detail,
                    client_ip, client_host, client_asn, client_as_name, client_country, direction
             FROM audit_logs
             WHERE timestamp >= ? AND decision != 'allowed'
             ORDER BY id DESC
             LIMIT 20",
        )
        .bind(&window_start)
        .fetch_all(&self.pool)
        .await?;

        let mut recent_security_events = Vec::with_capacity(sec_rows.len());
        for row in sec_rows {
            let asn_raw: Option<i64> = row.try_get("client_asn")?;
            recent_security_events.push(AuditLogRow {
                id: row.try_get("id")?,
                timestamp: row.try_get("timestamp")?,
                bot_id: row.try_get("bot_id")?,
                virtual_token_id: row.try_get("virtual_token_id")?,
                method: row.try_get("method")?,
                status_code: row.try_get("status_code")?,
                decision: row.try_get("decision")?,
                duration_ms: row.try_get("duration_ms")?,
                detail: row.try_get("detail")?,
                client_ip: row.try_get("client_ip")?,
                client_host: row.try_get("client_host")?,
                client_asn: asn_raw.and_then(|v| u32::try_from(v).ok()),
                client_as_name: row.try_get("client_as_name")?,
                client_country: row.try_get("client_country")?,
                direction: row.try_get("direction")?,
            });
        }

        Ok(DailyReportSummaryDto {
            generated_at,
            window_hours: hours,
            window_start,
            total_requests: totals.try_get("total_requests")?,
            allowed_requests: totals.try_get("allowed_requests")?,
            denied_requests: totals.try_get("denied_requests")?,
            rate_limited_requests: totals.try_get("rate_limited_requests")?,
            upstream_errors: totals.try_get("upstream_errors")?,
            auto_disabled_tokens: totals.try_get("auto_disabled_tokens")?,
            observed_hosts_total: hosts_count_row.try_get("cnt")?,
            top_bots,
            top_tokens,
            top_hosts,
            top_destinations,
            recent_security_events,
        })
    }

    async fn get_telegram_security_config(&self) -> Result<TelegramSecurityConfigDto> {
        let row = sqlx::query(
            "SELECT alerts_enabled, daily_report_enabled, bot_id, chat_id, message_thread_id,
                    report_hour_utc, last_report_at, last_report_status, last_report_error, updated_at
             FROM telegram_security_config WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;

        match row {
            Some(r) => {
                let alerts_int: i64 = r.try_get("alerts_enabled")?;
                let daily_int: i64 = r.try_get("daily_report_enabled")?;
                let hour_raw: i64 = r.try_get("report_hour_utc")?;
                Ok(TelegramSecurityConfigDto {
                    alerts_enabled: alerts_int != 0,
                    daily_report_enabled: daily_int != 0,
                    bot_id: r.try_get("bot_id")?,
                    chat_id: r.try_get("chat_id")?,
                    message_thread_id: r.try_get("message_thread_id")?,
                    report_hour_utc: u8::try_from(hour_raw.clamp(0, 23)).unwrap_or(0),
                    last_report_at: r.try_get("last_report_at")?,
                    last_report_status: r.try_get("last_report_status")?,
                    last_report_error: r.try_get("last_report_error")?,
                    updated_at: r.try_get("updated_at")?,
                })
            }
            None => Ok(TelegramSecurityConfigDto::default()),
        }
    }

    async fn save_telegram_security_config(
        &self,
        input: UpdateTelegramSecurityRequest,
    ) -> Result<TelegramSecurityConfigDto> {
        let now = now_iso();
        let hour = i64::from(input.report_hour_utc.min(23));
        sqlx::query(
            "INSERT INTO telegram_security_config (
                 id, alerts_enabled, daily_report_enabled, bot_id, chat_id, message_thread_id,
                 report_hour_utc, last_report_at, last_report_status, last_report_error, updated_at
             ) VALUES (1, ?, ?, ?, ?, ?, ?, NULL, '', '', ?)
             ON CONFLICT(id) DO UPDATE SET
                 alerts_enabled = excluded.alerts_enabled,
                 daily_report_enabled = excluded.daily_report_enabled,
                 bot_id = excluded.bot_id,
                 chat_id = excluded.chat_id,
                 message_thread_id = excluded.message_thread_id,
                 report_hour_utc = excluded.report_hour_utc,
                 updated_at = excluded.updated_at",
        )
        .bind(i64::from(input.alerts_enabled))
        .bind(i64::from(input.daily_report_enabled))
        .bind(input.bot_id)
        .bind(input.chat_id)
        .bind(input.message_thread_id)
        .bind(hour)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_telegram_security_config().await
    }

    async fn record_daily_report_result(
        &self,
        run_at: &str,
        status: &str,
        error: &str,
    ) -> Result<()> {
        let now = now_iso();
        sqlx::query(
            "INSERT INTO telegram_security_config (
                 id, alerts_enabled, daily_report_enabled, bot_id, chat_id, message_thread_id,
                 report_hour_utc, last_report_at, last_report_status, last_report_error, updated_at
             ) VALUES (1, 1, 0, NULL, NULL, NULL, 0, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                 last_report_at = excluded.last_report_at,
                 last_report_status = excluded.last_report_status,
                 last_report_error = excluded.last_report_error,
                 updated_at = excluded.updated_at",
        )
        .bind(run_at)
        .bind(status)
        .bind(error)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

fn parse_json_col<T: serde::de::DeserializeOwned>(row: &SqliteRow, col: &str) -> Result<T> {
    let raw: String = row.try_get(col)?;
    serde_json::from_str(&raw).with_context(|| format!("Failed to parse JSON column {col}: {raw}"))
}

fn build_token_prefix(plain_token: &str) -> String {
    if let Some((left, right)) = plain_token.split_once(":vt_") {
        let preview_len = right.len().min(6);
        format!("{left}:vt_{}...", &right[..preview_len])
    } else {
        let preview_len = plain_token.len().min(12);
        format!("{}...", &plain_token[..preview_len])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration as ChronoDuration;
    use tempfile::TempDir;

    async fn setup_store() -> (TempDir, SqliteStore) {
        let dir = TempDir::new().unwrap();
        let cfg = AppConfig::test_default(dir.path().to_path_buf(), "http://127.0.0.1:8081".into());
        let cipher = Arc::new(MasterCipher::load_or_init(&cfg).unwrap());
        let store = SqliteStore::connect(&cfg, cipher).await.unwrap();
        (dir, store)
    }

    #[tokio::test]
    async fn test_bot_crud_and_encrypted_token() {
        let (_dir, store) = setup_store().await;

        let created = store
            .create_bot(CreateBotInput {
                tg_bot_id: 111222,
                name: "Alpha".into(),
                username: "alpha_bot".into(),
                real_token: "111222:REAL_SECRET_ABC".into(),
                ingress_mode: IngressMode::ManagedPolling,
                webhook_secret: "whsec".into(),
                enabled: true,
            })
            .await
            .unwrap();

        assert_eq!(created.tg_bot_id, 111222);
        assert_eq!(created.real_token, "111222:REAL_SECRET_ABC");
        assert_eq!(created.real_token_masked, "111222:****ABC");

        // Verify stored blob in SQLite is encrypted and not plaintext
        let row = sqlx::query("SELECT real_token_enc FROM bots WHERE id = ?")
            .bind(created.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
        let raw_blob: Vec<u8> = row.try_get("real_token_enc").unwrap();
        assert!(!raw_blob
            .windows("REAL_SECRET_ABC".len())
            .any(|w| w == b"REAL_SECRET_ABC"));

        // Update bot + offset
        store.update_bot_offset(created.id, 42).await.unwrap();
        let updated = store
            .update_bot(
                created.id,
                UpdateBotPatch {
                    name: Some("AlphaV2".into()),
                    ingress_mode: Some(IngressMode::ManagedWebhook),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.name, "AlphaV2");
        assert_eq!(updated.ingress_mode, IngressMode::ManagedWebhook);
        assert_eq!(updated.last_update_offset, 42);

        // Delete bot
        assert!(store.delete_bot(created.id).await.unwrap());
        assert!(!store.delete_bot(created.id).await.unwrap());
        assert!(store.cache().read().await.bots_by_id.is_empty());
    }

    #[tokio::test]
    async fn test_virtual_tokens_crud_rotation_and_webhook() {
        let (_dir, store) = setup_store().await;
        let bot = store
            .create_bot(CreateBotInput {
                tg_bot_id: 555,
                name: "Beta".into(),
                username: "beta_bot".into(),
                real_token: "555:REAL_BETA".into(),
                ingress_mode: IngressMode::ManagedPolling,
                webhook_secret: "sec".into(),
                enabled: true,
            })
            .await
            .unwrap();

        let (tok, plain1) = store
            .create_virtual_token(CreateTokenInput {
                bot_id: bot.id,
                name: "Worker1".into(),
                comment: String::new(),
                allow_methods: vec!["sendMessage".into()],
                deny_methods: vec!["logOut".into()],
                allowed_chat_ids: vec![-100123],
                allowed_ips: vec![],
                allowed_asns: vec![],
                auto_block_on_blacklist: false,
                allow_file_download: true,
                rate_limit_rps: 10,
                rate_limit_burst: 20,
                allow_updates: true,
                update_mode: UpdateMode::Fanout,
                routing_group: "grp1".into(),
                filter_update_types: vec!["message".into()],
                filter_chat_ids: vec![-100123],
                filter_user_ids: vec![],
                filter_command_prefixes: vec!["/start".into()],
                filter_callback_prefixes: vec![],
                enabled: true,
            })
            .await
            .unwrap();

        assert!(plain1.starts_with("555:vt_"));
        {
            let cache = store.cache().read().await;
            let (found_tok, found_bot) = cache.lookup_token_by_raw(&plain1).unwrap();
            assert_eq!(found_tok.id, tok.id);
            assert_eq!(found_bot.id, bot.id);
        }

        // Update token
        let patched = store
            .update_virtual_token(
                tok.id,
                UpdateTokenPatch {
                    name: Some("Worker1-Updated".into()),
                    update_mode: Some(UpdateMode::StickyChat),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(patched.name, "Worker1-Updated");
        assert_eq!(patched.update_mode, UpdateMode::StickyChat);

        // Rotate token invalidates old raw token and activates new one
        let (rotated, plain2) = store.rotate_virtual_token(tok.id).await.unwrap().unwrap();
        assert_ne!(plain1, plain2);
        assert_ne!(rotated.token_hash, tok.token_hash);
        {
            let cache = store.cache().read().await;
            assert!(cache.lookup_token_by_raw(&plain1).is_none());
            assert!(cache.lookup_token_by_raw(&plain2).is_some());
        }

        // Webhook patch & errors
        let wh = store
            .set_virtual_webhook(
                tok.id,
                VirtualWebhookPatch {
                    url: "https://worker.internal/hook".into(),
                    secret_token: "hook-sec".into(),
                    allowed_updates: vec!["message".into()],
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(wh.virtual_webhook_url, "https://worker.internal/hook");

        store
            .record_webhook_error(tok.id, "502 Bad Gateway")
            .await
            .unwrap();
        assert_eq!(
            store.cache().read().await.tokens_by_id[&tok.id].last_webhook_error,
            "502 Bad Gateway"
        );
        store.clear_webhook_error(tok.id).await.unwrap();
        assert!(store.cache().read().await.tokens_by_id[&tok.id]
            .last_webhook_error
            .is_empty());

        store.touch_token_last_used(tok.id).await.unwrap();
        assert!(store.cache().read().await.tokens_by_id[&tok.id]
            .last_used_at
            .is_some());

        assert!(store.delete_virtual_token(tok.id).await.unwrap());
        assert!(!store.delete_virtual_token(tok.id).await.unwrap());
    }

    #[tokio::test]
    async fn test_audit_logs_and_pruning() {
        let (_dir, store) = setup_store().await;
        let metrics = Arc::new(Metrics::default());
        let store_arc: Arc<dyn StoreApi> = Arc::new(store.clone());
        let tx = spawn_audit_worker(store_arc, store.pool().clone(), 3, metrics);

        for i in 0..5 {
            tx.send(NewAuditLog {
                bot_id: Some(1),
                virtual_token_id: Some(2),
                method: format!("method_{i}"),
                status_code: 200,
                decision: "allow".into(),
                duration_ms: i,
                detail: String::new(),
                client_ip: "127.0.0.1".into(),
                client_host: "localhost".into(),
                client_asn: None,
                client_as_name: "Loopback".into(),
                client_country: String::new(),
                direction: "outbound".into(),
            })
            .await
            .unwrap();
        }
        drop(tx);

        // Give the background worker a moment to drain and prune.
        for _ in 0..100 {
            let rows = store
                .query_audit_logs(AuditLogQuery::default())
                .await
                .unwrap();
            if rows.len() == 3 && rows[0].method == "method_4" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        let rows = store
            .query_audit_logs(AuditLogQuery {
                decision: Some("allow".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].method, "method_4");
        assert_eq!(rows[2].method, "method_2");
    }

    #[tokio::test]
    async fn test_sessions_and_backup() {
        let (dir, store) = setup_store().await;

        store
            .upsert_admin_user("admin", "$argon2id$hash1")
            .await
            .unwrap();
        assert_eq!(
            store
                .get_admin_password_hash("admin")
                .await
                .unwrap()
                .as_deref(),
            Some("$argon2id$hash1")
        );
        store
            .upsert_admin_user("admin", "$argon2id$hash2")
            .await
            .unwrap();
        assert_eq!(
            store
                .get_admin_password_hash("admin")
                .await
                .unwrap()
                .as_deref(),
            Some("$argon2id$hash2")
        );

        let future = (chrono::Utc::now() + ChronoDuration::hours(1)).to_rfc3339();
        let past = (chrono::Utc::now() - ChronoDuration::hours(1)).to_rfc3339();

        store
            .create_session("hash_valid", "admin", &future)
            .await
            .unwrap();
        store
            .create_session("hash_expired", "admin", &past)
            .await
            .unwrap();

        assert_eq!(
            store
                .get_session_username("hash_valid")
                .await
                .unwrap()
                .as_deref(),
            Some("admin")
        );
        assert_eq!(
            store.get_session_username("hash_expired").await.unwrap(),
            None
        );

        store.delete_session("hash_valid").await.unwrap();
        assert_eq!(
            store.get_session_username("hash_valid").await.unwrap(),
            None
        );

        // Backup SQLite twice to same destination path (must overwrite cleanly)
        let backup_path = dir.path().join("backups/mangobox-backup.db");
        store.backup_sqlite(&backup_path).await.unwrap();
        assert!(backup_path.exists());
        store.backup_sqlite(&backup_path).await.unwrap();
        assert!(backup_path.metadata().unwrap().len() > 0);
    }
}
