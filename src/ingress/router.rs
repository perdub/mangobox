use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tokio::sync::{Mutex, Notify, RwLock, Semaphore};
use tokio::time::Instant;

use crate::config::AppConfig;
use crate::ingress::poller::PollerManager;
use crate::ingress::webhook;
use crate::models::{
    now_iso, tg_error_response, tg_ok_json, GetUpdatesParams, Metrics, RecentUpdateEntry, StoreApi,
    UpdateMetadata, UpdateMode, UpdateRouterApi, VirtualTokenRecord, VirtualWebhookPatch,
};

const UPDATE_TYPE_KEYS: &[&str] = &[
    "message",
    "edited_message",
    "channel_post",
    "edited_channel_post",
    "business_connection",
    "business_message",
    "edited_business_message",
    "deleted_business_messages",
    "message_reaction",
    "message_reaction_count",
    "inline_query",
    "chosen_inline_result",
    "callback_query",
    "shipping_query",
    "pre_checkout_query",
    "purchased_paid_media",
    "poll",
    "poll_answer",
    "my_chat_member",
    "chat_member",
    "chat_join_request",
    "chat_boost",
    "removed_chat_boost",
];

const MAX_CONCURRENT_WEBHOOK_DELIVERIES: usize = 16;

#[derive(Debug)]
pub struct TokenQueue {
    pub queue: Mutex<VecDeque<serde_json::Value>>,
    pub notify: Arc<Notify>,
    pub webhook_sem: Arc<Semaphore>,
}

impl Default for TokenQueue {
    fn default() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            notify: Arc::new(Notify::new()),
            webhook_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_WEBHOOK_DELIVERIES)),
        }
    }
}

#[derive(Serialize)]
struct WebhookInfoResponse<'a> {
    url: &'a str,
    has_custom_certificate: bool,
    pending_update_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_error_date: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_error_message: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    allowed_updates: &'a Vec<String>,
}

/// Multi-instance update router supporting fanout, round-robin, sticky-chat, virtual webhooks, and long polling.
pub struct UpdateRouter {
    config: Arc<AppConfig>,
    store: Arc<dyn StoreApi>,
    http_client: reqwest::Client,
    metrics: Arc<Metrics>,
    pub poller: Arc<PollerManager>,
    queues: RwLock<HashMap<i64, Arc<TokenQueue>>>,
    recent_updates: RwLock<HashMap<i64, VecDeque<RecentUpdateEntry>>>,
    rr_counters: RwLock<HashMap<(i64, String), AtomicUsize>>,
}

impl UpdateRouter {
    /// Construct a new `UpdateRouter` and wire its `PollerManager` via a weak reference.
    pub fn new(
        config: Arc<AppConfig>,
        store: Arc<dyn StoreApi>,
        http_client: reqwest::Client,
        metrics: Arc<Metrics>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|weak_self| {
            let weak_api: Weak<dyn UpdateRouterApi> = weak_self.clone();
            let poller = Arc::new(PollerManager::new(
                config.clone(),
                store.clone(),
                http_client.clone(),
                metrics.clone(),
                weak_api,
            ));
            Self {
                config,
                store,
                http_client,
                metrics,
                poller,
                queues: RwLock::new(HashMap::new()),
                recent_updates: RwLock::new(HashMap::new()),
                rr_counters: RwLock::new(HashMap::new()),
            }
        })
    }

    async fn get_or_create_queue(&self, token_id: i64) -> Arc<TokenQueue> {
        {
            let queues = self.queues.read().await;
            if let Some(q) = queues.get(&token_id) {
                return q.clone();
            }
        }
        let mut queues = self.queues.write().await;
        queues
            .entry(token_id)
            .or_insert_with(|| Arc::new(TokenQueue::default()))
            .clone()
    }

    /// Extract routing and filtering metadata from a Telegram `Update` JSON payload.
    pub fn extract_metadata(update: &serde_json::Value) -> UpdateMetadata {
        let update_id = update
            .get("update_id")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        let detected = UPDATE_TYPE_KEYS.iter().find_map(|&key| {
            update
                .get(key)
                .filter(|v| !v.is_null())
                .map(|val| (key, val))
        });

        let (update_type, payload) = match detected {
            Some((k, v)) => (k.to_string(), Some(v)),
            None => ("unknown".to_string(), None),
        };

        let chat_id = payload.and_then(|p| {
            p.get("chat")
                .and_then(|c| c.get("id"))
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    p.get("message")
                        .and_then(|m| m.get("chat"))
                        .and_then(|c| c.get("id"))
                        .and_then(|v| v.as_i64())
                })
                .or_else(|| {
                    p.get("voter_chat")
                        .and_then(|c| c.get("id"))
                        .and_then(|v| v.as_i64())
                })
                .or_else(|| p.get("user_chat_id").and_then(|v| v.as_i64()))
        });

        let user_id = payload.and_then(|p| {
            p.get("from")
                .and_then(|u| u.get("id"))
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    p.get("user")
                        .and_then(|u| u.get("id"))
                        .and_then(|v| v.as_i64())
                })
        });

        let command = if matches!(
            update_type.as_str(),
            "message"
                | "edited_message"
                | "channel_post"
                | "edited_channel_post"
                | "business_message"
                | "edited_business_message"
        ) {
            payload
                .and_then(|p| p.get("text"))
                .and_then(|v| v.as_str())
                .and_then(|text| {
                    if !text.starts_with('/') {
                        return None;
                    }
                    let first_tok = text.split_whitespace().next()?;
                    let cmd = first_tok.split('@').next().unwrap_or(first_tok);
                    if cmd.is_empty() {
                        None
                    } else {
                        Some(cmd.to_string())
                    }
                })
        } else {
            None
        };

        let callback_data = if update_type == "callback_query" {
            payload
                .and_then(|p| p.get("data"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        } else {
            None
        };

        UpdateMetadata {
            update_id,
            update_type,
            chat_id,
            user_id,
            command,
            callback_data,
        }
    }

    /// Check whether a virtual token is eligible to receive an update with the given metadata.
    pub fn matches_filters(token: &VirtualTokenRecord, meta: &UpdateMetadata) -> bool {
        if !token.enabled || !token.allow_updates || token.update_mode == UpdateMode::None {
            return false;
        }

        if !token.filter_update_types.is_empty()
            && !token
                .filter_update_types
                .iter()
                .any(|t| t == &meta.update_type)
        {
            return false;
        }

        if !token.filter_chat_ids.is_empty() {
            match meta.chat_id {
                Some(cid) if token.filter_chat_ids.contains(&cid) => {}
                _ => return false,
            }
        }

        if !token.filter_user_ids.is_empty() {
            match meta.user_id {
                Some(uid) if token.filter_user_ids.contains(&uid) => {}
                _ => return false,
            }
        }

        let has_cmd_filter = !token.filter_command_prefixes.is_empty();
        let has_cb_filter = !token.filter_callback_prefixes.is_empty();

        if has_cmd_filter || has_cb_filter {
            let is_msg_type = matches!(
                meta.update_type.as_str(),
                "message"
                    | "edited_message"
                    | "channel_post"
                    | "edited_channel_post"
                    | "business_message"
                    | "edited_business_message"
            );
            if is_msg_type {
                if has_cmd_filter {
                    match meta.command.as_ref() {
                        Some(cmd)
                            if token
                                .filter_command_prefixes
                                .iter()
                                .any(|prefix| cmd.starts_with(prefix)) => {}
                        _ => return false,
                    }
                } else {
                    return false;
                }
            } else if meta.update_type == "callback_query" {
                if has_cb_filter {
                    match meta.callback_data.as_ref() {
                        Some(data)
                            if token
                                .filter_callback_prefixes
                                .iter()
                                .any(|prefix| data.starts_with(prefix)) => {}
                        _ => return false,
                    }
                } else {
                    return false;
                }
            } else if !token.filter_update_types.contains(&meta.update_type) {
                return false;
            }
        }

        true
    }

    async fn next_round_robin_index(&self, bot_id: i64, group: &str, len: usize) -> usize {
        {
            let counters = self.rr_counters.read().await;
            if let Some(counter) = counters.get(&(bot_id, group.to_string())) {
                return counter.fetch_add(1, Ordering::Relaxed) % len;
            }
        }
        let mut counters = self.rr_counters.write().await;
        let counter = counters
            .entry((bot_id, group.to_string()))
            .or_insert_with(|| AtomicUsize::new(0));
        counter.fetch_add(1, Ordering::Relaxed) % len
    }

    /// Deliver an update either via virtual webhook (async) or into the token's polling queue.
    pub async fn deliver_to_token(
        &self,
        bot_id: i64,
        token: &VirtualTokenRecord,
        meta: &UpdateMetadata,
        update: serde_json::Value,
    ) -> bool {
        if !token.virtual_webhook_url.is_empty() {
            if !token.virtual_webhook_allowed_updates.is_empty()
                && !token
                    .virtual_webhook_allowed_updates
                    .contains(&meta.update_type)
            {
                return false;
            }

            let tq = self.get_or_create_queue(token.id).await;
            let sem = Arc::clone(&tq.webhook_sem);
            let http_client = self.http_client.clone();
            let store = self.store.clone();
            let metrics = self.metrics.clone();
            let config = self.config.clone();
            let token_id = token.id;
            let url = token.virtual_webhook_url.clone();
            let secret = token.virtual_webhook_secret.clone();

            tokio::spawn(async move {
                let Ok(_permit) = sem.acquire_owned().await else {
                    return;
                };
                webhook::deliver_webhook(
                    http_client,
                    store,
                    metrics,
                    config,
                    bot_id,
                    token_id,
                    url,
                    secret,
                    update,
                )
                .await;
            });
            return true;
        }

        let tq = self.get_or_create_queue(token.id).await;
        {
            let mut queue = tq.queue.lock().await;
            let max_len = self.config.update_queue_size;
            if max_len > 0 {
                while queue.len() >= max_len {
                    queue.pop_front();
                }
                queue.push_back(update);
            }
        }
        tq.notify.notify_waiters();
        true
    }

    async fn record_recent_update(
        &self,
        bot_id: i64,
        meta: &UpdateMetadata,
        delivered_to_token_ids: Vec<i64>,
        raw_update: serde_json::Value,
    ) {
        let cap = self.config.recent_updates_buffer;
        if cap == 0 {
            return;
        }

        let entry = RecentUpdateEntry {
            update_id: meta.update_id,
            received_at: now_iso(),
            update_type: meta.update_type.clone(),
            chat_id: meta.chat_id,
            user_id: meta.user_id,
            command: meta.command.clone(),
            callback_data: meta.callback_data.clone(),
            delivered_to_token_ids,
            raw_update,
        };

        let mut recent = self.recent_updates.write().await;
        let buf = recent.entry(bot_id).or_insert_with(VecDeque::new);
        while buf.len() >= cap {
            buf.pop_front();
        }
        buf.push_back(entry);
    }

    async fn drain_updates_from_queue(
        tq: &TokenQueue,
        params: &GetUpdatesParams,
        limit: usize,
    ) -> Vec<serde_json::Value> {
        let mut queue = tq.queue.lock().await;

        if let Some(offset) = params.offset {
            queue.retain(|item| {
                item.get("update_id")
                    .and_then(|v| v.as_i64())
                    .is_none_or(|id| id >= offset)
            });
        }

        let mut out = Vec::new();
        while out.len() < limit {
            let Some(item) = queue.pop_front() else {
                break;
            };
            if !params.allowed_updates.is_empty() {
                let meta = Self::extract_metadata(&item);
                if !params.allowed_updates.contains(&meta.update_type) {
                    continue;
                }
            }
            out.push(item);
        }
        out
    }
}

#[async_trait]
impl UpdateRouterApi for UpdateRouter {
    async fn dispatch(&self, bot_id: i64, update: serde_json::Value) -> anyhow::Result<Vec<i64>> {
        let meta = Self::extract_metadata(&update);

        let candidates: Vec<VirtualTokenRecord> = {
            let cache = self.store.cache().read().await;
            cache
                .bot_tokens(bot_id)
                .into_iter()
                .filter(|t| Self::matches_filters(t, &meta))
                .cloned()
                .collect()
        };

        let mut selected: Vec<VirtualTokenRecord> = Vec::new();
        let mut rr_groups: BTreeMap<String, Vec<VirtualTokenRecord>> = BTreeMap::new();
        let mut sticky_groups: BTreeMap<String, Vec<VirtualTokenRecord>> = BTreeMap::new();

        for token in candidates {
            match token.update_mode {
                UpdateMode::None => {}
                UpdateMode::Fanout => selected.push(token),
                UpdateMode::RoundRobin => {
                    rr_groups
                        .entry(token.routing_group.clone())
                        .or_default()
                        .push(token);
                }
                UpdateMode::StickyChat => {
                    sticky_groups
                        .entry(token.routing_group.clone())
                        .or_default()
                        .push(token);
                }
            }
        }

        for (group_name, mut group) in rr_groups {
            group.sort_by_key(|t| t.id);
            let idx = self
                .next_round_robin_index(bot_id, &group_name, group.len())
                .await;
            selected.push(group.swap_remove(idx));
        }

        let sticky_key = meta.chat_id.or(meta.user_id).unwrap_or(meta.update_id);
        let sticky_hash = fnv1a_hash_i64(sticky_key) as usize;
        for (_group_name, mut group) in sticky_groups {
            group.sort_by_key(|t| t.id);
            let idx = sticky_hash % group.len();
            selected.push(group.swap_remove(idx));
        }

        let mut delivered_ids = Vec::with_capacity(selected.len());
        for token in &selected {
            if self
                .deliver_to_token(bot_id, token, &meta, update.clone())
                .await
            {
                delivered_ids.push(token.id);
            }
        }

        self.record_recent_update(bot_id, &meta, delivered_ids.clone(), update)
            .await;
        self.metrics
            .updates_dispatched
            .fetch_add(1, Ordering::Relaxed);

        Ok(delivered_ids)
    }

    async fn handle_set_webhook(
        &self,
        token: &VirtualTokenRecord,
        body: serde_json::Value,
    ) -> Response {
        let url = body
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        if (!url.starts_with("http://") && !url.starts_with("https://"))
            || url::Url::parse(&url).is_err()
        {
            return tg_error_response(
                StatusCode::BAD_REQUEST,
                "Bad Request: bad webhook: URL must start with http:// or https://",
                None,
            );
        }

        let secret_token = body
            .get("secret_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let allowed_updates = parse_allowed_updates(body.get("allowed_updates"));

        let patch = VirtualWebhookPatch {
            url,
            secret_token,
            allowed_updates,
        };

        if let Err(err) = self.store.set_virtual_webhook(token.id, patch).await {
            tracing::error!("Failed to persist webhook config: {err}");
            return tg_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal Server Error",
                None,
            );
        }

        tg_ok_json(true, Some("Webhook was set"))
    }

    async fn handle_delete_webhook(
        &self,
        token: &VirtualTokenRecord,
        body: serde_json::Value,
    ) -> Response {
        let drop_pending = body
            .get("drop_pending_updates")
            .and_then(|v| {
                v.as_bool()
                    .or_else(|| v.as_str().map(|s| s.eq_ignore_ascii_case("true")))
            })
            .unwrap_or(false);

        let patch = VirtualWebhookPatch {
            url: String::new(),
            secret_token: String::new(),
            allowed_updates: Vec::new(),
        };

        if let Err(err) = self.store.set_virtual_webhook(token.id, patch).await {
            tracing::error!("Failed to delete webhook config: {err}");
            return tg_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal Server Error",
                None,
            );
        }

        if drop_pending {
            let queue_opt = {
                let queues = self.queues.read().await;
                queues.get(&token.id).cloned()
            };
            if let Some(tq) = queue_opt {
                let mut q = tq.queue.lock().await;
                q.clear();
            }
        }

        tg_ok_json(true, Some("Webhook was deleted"))
    }

    async fn handle_get_webhook_info(&self, token: &VirtualTokenRecord) -> Response {
        let current = {
            let cache = self.store.cache().read().await;
            cache
                .tokens_by_id
                .get(&token.id)
                .cloned()
                .unwrap_or_else(|| token.clone())
        };

        let pending_count = self.pending_queue_len(current.id).await;
        let last_error_date = current
            .last_webhook_error_at
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp());
        let last_error_message = if current.last_webhook_error.is_empty() {
            None
        } else {
            Some(current.last_webhook_error.as_str())
        };

        let info = WebhookInfoResponse {
            url: &current.virtual_webhook_url,
            has_custom_certificate: false,
            pending_update_count: pending_count,
            last_error_date,
            last_error_message,
            allowed_updates: &current.virtual_webhook_allowed_updates,
        };

        tg_ok_json(info, None)
    }

    async fn handle_get_updates(
        &self,
        token: &VirtualTokenRecord,
        params: GetUpdatesParams,
    ) -> Response {
        if !token.virtual_webhook_url.is_empty() {
            return tg_error_response(
                StatusCode::CONFLICT,
                "Conflict: can't use getUpdates method while webhook is active; use deleteWebhook to delete the webhook first",
                None,
            );
        }

        let limit = if params.limit == 0 {
            100
        } else {
            params.limit.min(100)
        };
        let tq = self.get_or_create_queue(token.id).await;
        let timeout_secs = params.timeout.min(self.config.max_poll_timeout_secs);
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);

        loop {
            let notified = tq.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let updates = Self::drain_updates_from_queue(&tq, &params, limit).await;
            if !updates.is_empty() || timeout_secs == 0 {
                return tg_ok_json(updates, None);
            }

            let now = Instant::now();
            if now >= deadline {
                return tg_ok_json(Vec::<serde_json::Value>::new(), None);
            }

            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep_until(deadline) => {
                    return tg_ok_json(Vec::<serde_json::Value>::new(), None);
                }
            }
        }
    }

    async fn recent_updates(&self, bot_id: i64) -> Vec<RecentUpdateEntry> {
        let recent = self.recent_updates.read().await;
        recent
            .get(&bot_id)
            .map(|buf| buf.iter().cloned().collect())
            .unwrap_or_default()
    }

    async fn replay_update(
        &self,
        bot_id: i64,
        update_id: i64,
        virtual_token_id: i64,
    ) -> anyhow::Result<bool> {
        let raw_update = {
            let recent = self.recent_updates.read().await;
            recent.get(&bot_id).and_then(|buf| {
                buf.iter()
                    .rev()
                    .find(|entry| entry.update_id == update_id)
                    .map(|entry| entry.raw_update.clone())
            })
        };

        let Some(raw_update) = raw_update else {
            return Ok(false);
        };

        let token = {
            let cache = self.store.cache().read().await;
            cache.tokens_by_id.get(&virtual_token_id).cloned()
        };

        let Some(token) = token else {
            return Ok(false);
        };

        if token.bot_id != bot_id || !token.enabled {
            return Ok(false);
        }

        let meta = Self::extract_metadata(&raw_update);
        Ok(self
            .deliver_to_token(bot_id, &token, &meta, raw_update)
            .await)
    }

    async fn pending_queue_len(&self, token_id: i64) -> usize {
        let queue_opt = {
            let queues = self.queues.read().await;
            queues.get(&token_id).cloned()
        };
        match queue_opt {
            Some(tq) => tq.queue.lock().await.len(),
            None => 0,
        }
    }

    async fn sync_bot_ingress(&self, bot_id: i64) -> anyhow::Result<()> {
        self.poller.sync_bot(bot_id).await;
        let bot = {
            let cache = self.store.cache().read().await;
            cache.bots_by_id.get(&bot_id).cloned()
        };
        if let Some(bot) = bot {
            webhook::sync_upstream_webhook(&self.http_client, &self.config, &bot).await?;
        }
        Ok(())
    }

    async fn sync_all_bots(&self) -> anyhow::Result<()> {
        let bot_ids: Vec<i64> = {
            let cache = self.store.cache().read().await;
            cache.bots_by_id.keys().copied().collect()
        };
        for bot_id in bot_ids {
            self.sync_bot_ingress(bot_id).await?;
        }
        Ok(())
    }
}

fn fnv1a_hash_i64(val: i64) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in val.to_le_bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn parse_allowed_updates(val: Option<&serde_json::Value>) -> Vec<String> {
    match val {
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        Some(serde_json::Value::String(s)) => {
            serde_json::from_str::<Vec<String>>(s).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AuditLogQuery, AuditLogRow, BotRuntime, CreateBotInput, CreateTokenInput, GatewayCache,
        IngressMode, NewAuditLog, UpdateBotPatch, UpdateTokenPatch,
    };
    use axum::body::to_bytes;
    use std::path::Path;
    use tempfile::tempdir;

    struct MockStore {
        cache: Arc<RwLock<GatewayCache>>,
        webhook_errors: Mutex<Vec<(i64, String)>>,
    }

    impl MockStore {
        fn new() -> Self {
            Self {
                cache: Arc::new(RwLock::new(GatewayCache::default())),
                webhook_errors: Mutex::new(Vec::new()),
            }
        }

        async fn insert_bot(&self, bot: BotRuntime) {
            let mut cache = self.cache.write().await;
            cache.bot_id_by_tg_id.insert(bot.tg_bot_id, bot.id);
            cache.bots_by_id.insert(bot.id, bot);
        }

        async fn insert_token(&self, token: VirtualTokenRecord) {
            let mut cache = self.cache.write().await;
            cache
                .token_id_by_hash
                .insert(token.token_hash.clone(), token.id);
            cache
                .tokens_by_bot
                .entry(token.bot_id)
                .or_default()
                .push(token.id);
            cache.tokens_by_id.insert(token.id, token);
        }
    }

    #[async_trait]
    impl StoreApi for MockStore {
        fn cache(&self) -> &Arc<RwLock<GatewayCache>> {
            &self.cache
        }
        async fn reload_cache(&self) -> anyhow::Result<()> {
            Ok(())
        }
        async fn create_bot(&self, _input: CreateBotInput) -> anyhow::Result<BotRuntime> {
            unimplemented!()
        }
        async fn update_bot(
            &self,
            _bot_id: i64,
            _patch: UpdateBotPatch,
        ) -> anyhow::Result<Option<BotRuntime>> {
            unimplemented!()
        }
        async fn delete_bot(&self, _bot_id: i64) -> anyhow::Result<bool> {
            unimplemented!()
        }
        async fn update_bot_offset(&self, bot_id: i64, offset: i64) -> anyhow::Result<()> {
            let mut cache = self.cache.write().await;
            if let Some(bot) = cache.bots_by_id.get_mut(&bot_id) {
                bot.last_update_offset = offset;
            }
            Ok(())
        }
        async fn create_virtual_token(
            &self,
            _input: CreateTokenInput,
        ) -> anyhow::Result<(VirtualTokenRecord, String)> {
            unimplemented!()
        }
        async fn update_virtual_token(
            &self,
            _token_id: i64,
            _patch: UpdateTokenPatch,
        ) -> anyhow::Result<Option<VirtualTokenRecord>> {
            unimplemented!()
        }
        async fn rotate_virtual_token(
            &self,
            _token_id: i64,
        ) -> anyhow::Result<Option<(VirtualTokenRecord, String)>> {
            unimplemented!()
        }
        async fn delete_virtual_token(&self, _token_id: i64) -> anyhow::Result<bool> {
            unimplemented!()
        }
        async fn set_virtual_webhook(
            &self,
            token_id: i64,
            patch: VirtualWebhookPatch,
        ) -> anyhow::Result<Option<VirtualTokenRecord>> {
            let mut cache = self.cache.write().await;
            if let Some(tok) = cache.tokens_by_id.get_mut(&token_id) {
                tok.virtual_webhook_url = patch.url;
                tok.virtual_webhook_secret = patch.secret_token;
                tok.virtual_webhook_allowed_updates = patch.allowed_updates;
                return Ok(Some(tok.clone()));
            }
            Ok(None)
        }
        async fn record_webhook_error(&self, token_id: i64, err: &str) -> anyhow::Result<()> {
            self.webhook_errors
                .lock()
                .await
                .push((token_id, err.to_string()));
            let mut cache = self.cache.write().await;
            if let Some(tok) = cache.tokens_by_id.get_mut(&token_id) {
                tok.last_webhook_error = err.to_string();
                tok.last_webhook_error_at = Some(now_iso());
            }
            Ok(())
        }
        async fn clear_webhook_error(&self, token_id: i64) -> anyhow::Result<()> {
            let mut cache = self.cache.write().await;
            if let Some(tok) = cache.tokens_by_id.get_mut(&token_id) {
                tok.last_webhook_error.clear();
                tok.last_webhook_error_at = None;
            }
            Ok(())
        }
        async fn touch_token_last_used(&self, _token_id: i64) -> anyhow::Result<()> {
            Ok(())
        }
        async fn query_audit_logs(&self, _q: AuditLogQuery) -> anyhow::Result<Vec<AuditLogRow>> {
            Ok(vec![])
        }
        async fn insert_audit_log(&self, _entry: NewAuditLog) -> anyhow::Result<()> {
            Ok(())
        }
        async fn get_admin_password_hash(&self, _username: &str) -> anyhow::Result<Option<String>> {
            Ok(None)
        }
        async fn upsert_admin_user(
            &self,
            _username: &str,
            _password_hash: &str,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        async fn create_session(
            &self,
            _token_hash: &str,
            _username: &str,
            _expires_at: &str,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        async fn get_session_username(&self, _token_hash: &str) -> anyhow::Result<Option<String>> {
            Ok(None)
        }
        async fn delete_session(&self, _token_hash: &str) -> anyhow::Result<()> {
            Ok(())
        }
        async fn backup_sqlite(&self, _dest_path: &Path) -> anyhow::Result<()> {
            Ok(())
        }
        async fn get_telegram_backup_config(
            &self,
        ) -> anyhow::Result<crate::models::TelegramBackupConfigDto> {
            Ok(crate::models::TelegramBackupConfigDto::default())
        }
        async fn save_telegram_backup_config(
            &self,
            _input: crate::models::UpdateTelegramBackupRequest,
        ) -> anyhow::Result<crate::models::TelegramBackupConfigDto> {
            Ok(crate::models::TelegramBackupConfigDto::default())
        }
        async fn record_telegram_backup_result(
            &self,
            _run_at: &str,
            _status: &str,
            _error: &str,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        async fn upsert_observed_host(
            &self,
            _item: crate::models::ObservedHostUpsert,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        async fn query_observed_hosts(
            &self,
            _q: crate::models::ObservedHostQuery,
        ) -> anyhow::Result<Vec<crate::models::ObservedHostRow>> {
            Ok(Vec::new())
        }
        async fn get_daily_report_summary(
            &self,
            _window_hours: u32,
        ) -> anyhow::Result<crate::models::DailyReportSummaryDto> {
            Ok(crate::models::DailyReportSummaryDto::default())
        }
        async fn get_telegram_security_config(
            &self,
        ) -> anyhow::Result<crate::models::TelegramSecurityConfigDto> {
            Ok(crate::models::TelegramSecurityConfigDto::default())
        }
        async fn save_telegram_security_config(
            &self,
            _input: crate::models::UpdateTelegramSecurityRequest,
        ) -> anyhow::Result<crate::models::TelegramSecurityConfigDto> {
            Ok(crate::models::TelegramSecurityConfigDto::default())
        }
        async fn record_daily_report_result(
            &self,
            _run_at: &str,
            _status: &str,
            _error: &str,
        ) -> anyhow::Result<()> {
            Ok(())
        }
    }

    fn make_bot(id: i64) -> BotRuntime {
        BotRuntime {
            id,
            tg_bot_id: 1000 + id,
            name: format!("bot-{id}"),
            username: format!("bot{id}_bot"),
            real_token: format!("{}:REALTOKEN", 1000 + id),
            real_token_masked: format!("{}:****KEN", 1000 + id),
            ingress_mode: IngressMode::Passthrough,
            webhook_secret: "secret-123".to_string(),
            last_update_offset: 0,
            enabled: true,
            created_at: now_iso(),
            updated_at: now_iso(),
        }
    }

    fn make_token(id: i64, bot_id: i64, mode: UpdateMode) -> VirtualTokenRecord {
        VirtualTokenRecord {
            id,
            bot_id,
            name: format!("tok-{id}"),
            comment: String::new(),
            token_hash: format!("hash-{id}"),
            token_prefix: format!("pref-{id}"),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: mode,
            routing_group: "default".to_string(),
            filter_update_types: vec![],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            virtual_webhook_url: String::new(),
            virtual_webhook_secret: String::new(),
            virtual_webhook_allowed_updates: vec![],
            last_webhook_error: String::new(),
            last_webhook_error_at: None,
            enabled: true,
            last_used_at: None,
            created_at: now_iso(),
            updated_at: now_iso(),
        }
    }

    fn make_router(
        store: Arc<MockStore>,
        queue_size: usize,
        recent_buf: usize,
    ) -> (Arc<UpdateRouter>, tempfile::TempDir) {
        let dir = tempdir().unwrap();
        let mut cfg =
            AppConfig::test_default(dir.path().to_path_buf(), "http://127.0.0.1:8081".into());
        cfg.update_queue_size = queue_size;
        cfg.recent_updates_buffer = recent_buf;
        cfg.max_poll_timeout_secs = 5;
        let router = UpdateRouter::new(
            Arc::new(cfg),
            store,
            reqwest::Client::new(),
            Arc::new(Metrics::default()),
        );
        (router, dir)
    }

    async fn read_json_body(resp: Response) -> (StatusCode, serde_json::Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let json = serde_json::from_slice(&bytes).unwrap();
        (status, json)
    }

    #[test]
    fn test_extract_metadata_variants() {
        let msg_update = serde_json::json!({
            "update_id": 42,
            "message": {
                "message_id": 1,
                "from": { "id": 777 },
                "chat": { "id": -100123 },
                "text": "/start@my_cool_bot hello world"
            }
        });
        let meta = UpdateRouter::extract_metadata(&msg_update);
        assert_eq!(meta.update_id, 42);
        assert_eq!(meta.update_type, "message");
        assert_eq!(meta.chat_id, Some(-100123));
        assert_eq!(meta.user_id, Some(777));
        assert_eq!(meta.command.as_deref(), Some("/start"));
        assert_eq!(meta.callback_data, None);

        let edited_update = serde_json::json!({
            "update_id": 43,
            "edited_message": {
                "from": { "id": 888 },
                "chat": { "id": 555 },
                "text": "/help"
            }
        });
        let meta2 = UpdateRouter::extract_metadata(&edited_update);
        assert_eq!(meta2.update_type, "edited_message");
        assert_eq!(meta2.command.as_deref(), Some("/help"));

        let cb_update = serde_json::json!({
            "update_id": 44,
            "callback_query": {
                "id": "cb1",
                "from": { "id": 999 },
                "message": { "chat": { "id": -200 } },
                "data": "menu:settings"
            }
        });
        let meta3 = UpdateRouter::extract_metadata(&cb_update);
        assert_eq!(meta3.update_type, "callback_query");
        assert_eq!(meta3.chat_id, Some(-200));
        assert_eq!(meta3.user_id, Some(999));
        assert_eq!(meta3.command, None);
        assert_eq!(meta3.callback_data.as_deref(), Some("menu:settings"));

        let poll_answer = serde_json::json!({
            "update_id": 45,
            "poll_answer": {
                "poll_id": "p1",
                "user": { "id": 321 },
                "option_ids": [0]
            }
        });
        let meta4 = UpdateRouter::extract_metadata(&poll_answer);
        assert_eq!(meta4.update_type, "poll_answer");
        assert_eq!(meta4.user_id, Some(321));
        assert_eq!(meta4.chat_id, None);

        let chat_member = serde_json::json!({
            "update_id": 46,
            "chat_member": {
                "chat": { "id": -999 },
                "from": { "id": 111 }
            }
        });
        let meta5 = UpdateRouter::extract_metadata(&chat_member);
        assert_eq!(meta5.update_type, "chat_member");
        assert_eq!(meta5.chat_id, Some(-999));
        assert_eq!(meta5.user_id, Some(111));
    }

    #[test]
    fn test_matches_all_five_filter_types() {
        let msg_meta = UpdateMetadata {
            update_id: 1,
            update_type: "message".to_string(),
            chat_id: Some(100),
            user_id: Some(200),
            command: Some("/admin".to_string()),
            callback_data: None,
        };
        let cb_meta = UpdateMetadata {
            update_id: 2,
            update_type: "callback_query".to_string(),
            chat_id: Some(100),
            user_id: Some(200),
            command: None,
            callback_data: Some("pay:confirm".to_string()),
        };

        // Disabled / allow_updates=false / UpdateMode::None
        let mut t = make_token(1, 1, UpdateMode::Fanout);
        assert!(UpdateRouter::matches_filters(&t, &msg_meta));
        t.enabled = false;
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));
        t.enabled = true;
        t.allow_updates = false;
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));
        t.allow_updates = true;
        t.update_mode = UpdateMode::None;
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));

        // 1. filter_update_types
        let mut t = make_token(1, 1, UpdateMode::Fanout);
        t.filter_update_types = vec!["callback_query".to_string()];
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));
        assert!(UpdateRouter::matches_filters(&t, &cb_meta));

        // 2. filter_chat_ids
        let mut t = make_token(1, 1, UpdateMode::Fanout);
        t.filter_chat_ids = vec![100, 101];
        assert!(UpdateRouter::matches_filters(&t, &msg_meta));
        t.filter_chat_ids = vec![999];
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));

        // 3. filter_user_ids
        let mut t = make_token(1, 1, UpdateMode::Fanout);
        t.filter_user_ids = vec![200];
        assert!(UpdateRouter::matches_filters(&t, &msg_meta));
        t.filter_user_ids = vec![300];
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));

        // 4. filter_command_prefixes
        let mut t = make_token(1, 1, UpdateMode::Fanout);
        t.filter_command_prefixes = vec!["/adm".to_string()];
        assert!(UpdateRouter::matches_filters(&t, &msg_meta));
        assert!(!UpdateRouter::matches_filters(&t, &cb_meta));
        t.filter_command_prefixes = vec!["/start".to_string()];
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));

        // 5. filter_callback_prefixes
        let mut t = make_token(1, 1, UpdateMode::Fanout);
        t.filter_callback_prefixes = vec!["pay:".to_string()];
        assert!(UpdateRouter::matches_filters(&t, &cb_meta));
        assert!(!UpdateRouter::matches_filters(&t, &msg_meta));
        t.filter_callback_prefixes = vec!["other:".to_string()];
        assert!(!UpdateRouter::matches_filters(&t, &cb_meta));

        // 6. Combined payments_callback style filters (message commands + callbacks + pre_checkout)
        let mut pay = make_token(1, 1, UpdateMode::Fanout);
        pay.filter_update_types = vec![
            "message".to_string(),
            "callback_query".to_string(),
            "pre_checkout_query".to_string(),
            "shipping_query".to_string(),
        ];
        pay.filter_command_prefixes = vec!["/pay".to_string(), "/buy".to_string()];
        pay.filter_callback_prefixes = vec!["pay:".to_string(), "checkout:".to_string()];

        let pay_cmd = UpdateRouter::extract_metadata(&serde_json::json!({
            "update_id": 10,
            "message": { "chat": { "id": 100 }, "from": { "id": 200 }, "text": "/pay 500" }
        }));
        let plain_msg = UpdateRouter::extract_metadata(&serde_json::json!({
            "update_id": 11,
            "message": { "chat": { "id": 100 }, "from": { "id": 200 }, "text": "hello" }
        }));
        let pre_checkout = UpdateRouter::extract_metadata(&serde_json::json!({
            "update_id": 12,
            "pre_checkout_query": { "id": "pc1", "from": { "id": 200 }, "currency": "USD", "total_amount": 100 }
        }));
        assert!(UpdateRouter::matches_filters(&pay, &pay_cmd));
        assert!(!UpdateRouter::matches_filters(&pay, &plain_msg));
        assert!(UpdateRouter::matches_filters(&pay, &cb_meta));
        assert!(UpdateRouter::matches_filters(&pay, &pre_checkout));
    }

    #[tokio::test]
    async fn test_routing_fanout_round_robin_and_sticky_chat() {
        let store = Arc::new(MockStore::new());
        store.insert_bot(make_bot(1)).await;
        // Fanout token
        store
            .insert_token(make_token(10, 1, UpdateMode::Fanout))
            .await;
        // Two RoundRobin tokens in group "rr"
        let mut rr1 = make_token(20, 1, UpdateMode::RoundRobin);
        rr1.routing_group = "rr".to_string();
        let mut rr2 = make_token(21, 1, UpdateMode::RoundRobin);
        rr2.routing_group = "rr".to_string();
        store.insert_token(rr1).await;
        store.insert_token(rr2).await;
        // Two StickyChat tokens in group "sticky"
        let mut st1 = make_token(30, 1, UpdateMode::StickyChat);
        st1.routing_group = "sticky".to_string();
        let mut st2 = make_token(31, 1, UpdateMode::StickyChat);
        st2.routing_group = "sticky".to_string();
        store.insert_token(st1).await;
        store.insert_token(st2).await;

        let (router, _dir) = make_router(store, 100, 50);

        let u1 = serde_json::json!({
            "update_id": 1,
            "message": { "chat": { "id": 5001 }, "text": "a" }
        });
        let u2 = serde_json::json!({
            "update_id": 2,
            "message": { "chat": { "id": 5001 }, "text": "b" }
        });
        let u3 = serde_json::json!({
            "update_id": 3,
            "message": { "chat": { "id": 5001 }, "text": "c" }
        });

        let d1 = router.dispatch(1, u1).await.unwrap();
        let d2 = router.dispatch(1, u2).await.unwrap();
        let d3 = router.dispatch(1, u3).await.unwrap();

        // Fanout token 10 receives all 3
        assert!(d1.contains(&10));
        assert!(d2.contains(&10));
        assert!(d3.contains(&10));

        // RoundRobin alternates 20 -> 21 -> 20
        assert!(d1.contains(&20) && !d1.contains(&21));
        assert!(d2.contains(&21) && !d2.contains(&20));
        assert!(d3.contains(&20) && !d3.contains(&21));

        // StickyChat picks the exact same token for chat 5001 every time
        let sticky_d1: Vec<i64> = d1.into_iter().filter(|id| *id == 30 || *id == 31).collect();
        let sticky_d2: Vec<i64> = d2.into_iter().filter(|id| *id == 30 || *id == 31).collect();
        let sticky_d3: Vec<i64> = d3.into_iter().filter(|id| *id == 30 || *id == 31).collect();
        assert_eq!(sticky_d1.len(), 1);
        assert_eq!(sticky_d1, sticky_d2);
        assert_eq!(sticky_d2, sticky_d3);
    }

    #[tokio::test]
    async fn test_ring_buffer_and_queue_eviction() {
        let store = Arc::new(MockStore::new());
        store.insert_bot(make_bot(1)).await;
        store
            .insert_token(make_token(10, 1, UpdateMode::Fanout))
            .await;

        let (router, _dir) = make_router(store, 2, 3);
        for id in 1..=5 {
            router
                .dispatch(
                    1,
                    serde_json::json!({ "update_id": id, "message": { "text": "hi" } }),
                )
                .await
                .unwrap();
        }

        let recent = router.recent_updates(1).await;
        let recent_ids: Vec<i64> = recent.iter().map(|e| e.update_id).collect();
        assert_eq!(recent_ids, vec![3, 4, 5]);

        assert_eq!(router.pending_queue_len(10).await, 2);
    }

    #[tokio::test]
    async fn test_get_updates_409_offset_and_notify_wakeup() {
        let store = Arc::new(MockStore::new());
        store.insert_bot(make_bot(1)).await;
        let tok = make_token(10, 1, UpdateMode::Fanout);
        store.insert_token(tok.clone()).await;

        let (router, _dir) = make_router(store.clone(), 100, 50);

        // 409 Conflict when virtual webhook is set
        let set_resp = router
            .handle_set_webhook(
                &tok,
                serde_json::json!({ "url": "https://example.com/hook", "secret_token": "sec" }),
            )
            .await;
        assert_eq!(set_resp.status(), StatusCode::OK);

        let updated_tok = store
            .cache()
            .read()
            .await
            .tokens_by_id
            .get(&10)
            .unwrap()
            .clone();
        let conflict_resp = router
            .handle_get_updates(&updated_tok, GetUpdatesParams::default())
            .await;
        let (status, body) = read_json_body(conflict_resp).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["ok"], false);

        // Delete webhook and check offset draining
        let del_resp = router
            .handle_delete_webhook(&updated_tok, serde_json::json!({}))
            .await;
        assert_eq!(del_resp.status(), StatusCode::OK);
        let cleared_tok = store
            .cache()
            .read()
            .await
            .tokens_by_id
            .get(&10)
            .unwrap()
            .clone();

        for uid in [100, 101, 102] {
            router
                .dispatch(
                    1,
                    serde_json::json!({ "update_id": uid, "message": { "text": "x" } }),
                )
                .await
                .unwrap();
        }

        let resp = router
            .handle_get_updates(
                &cleared_tok,
                GetUpdatesParams {
                    offset: Some(101),
                    limit: 10,
                    timeout: 0,
                    allowed_updates: vec![],
                },
            )
            .await;
        let (status, body) = read_json_body(resp).await;
        assert_eq!(status, StatusCode::OK);
        let arr = body["result"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["update_id"], 101);
        assert_eq!(arr[1]["update_id"], 102);
        assert_eq!(router.pending_queue_len(10).await, 0);

        // Notify wakeup test
        let router_clone = router.clone();
        let tok_clone = cleared_tok.clone();
        let waiter = tokio::spawn(async move {
            router_clone
                .handle_get_updates(
                    &tok_clone,
                    GetUpdatesParams {
                        offset: None,
                        limit: 10,
                        timeout: 5,
                        allowed_updates: vec![],
                    },
                )
                .await
        });

        tokio::time::sleep(Duration::from_millis(40)).await;
        router
            .dispatch(
                1,
                serde_json::json!({ "update_id": 200, "message": { "text": "wakeup" } }),
            )
            .await
            .unwrap();

        let wake_resp = tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("getUpdates did not wake up in time")
            .unwrap();
        let (status, body) = read_json_body(wake_resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"][0]["update_id"], 200);
    }

    #[tokio::test]
    async fn test_replay_update() {
        let store = Arc::new(MockStore::new());
        store.insert_bot(make_bot(1)).await;
        store
            .insert_token(make_token(10, 1, UpdateMode::Fanout))
            .await;
        let mut target_tok = make_token(11, 1, UpdateMode::None);
        target_tok.allow_updates = false; // Not routed normally, but enabled for direct replay
        store.insert_token(target_tok).await;

        let mut disabled_tok = make_token(12, 1, UpdateMode::Fanout);
        disabled_tok.enabled = false;
        store.insert_token(disabled_tok).await;

        let (router, _dir) = make_router(store, 100, 50);
        let delivered = router
            .dispatch(
                1,
                serde_json::json!({ "update_id": 500, "message": { "text": "replay me" } }),
            )
            .await
            .unwrap();
        assert_eq!(delivered, vec![10]);
        assert_eq!(router.pending_queue_len(11).await, 0);

        // Replay to token 11
        assert!(router.replay_update(1, 500, 11).await.unwrap());
        assert_eq!(router.pending_queue_len(11).await, 1);

        // Disabled token / missing update / wrong bot return false
        assert!(!router.replay_update(1, 500, 12).await.unwrap());
        assert!(!router.replay_update(1, 999, 11).await.unwrap());
        assert!(!router.replay_update(2, 500, 11).await.unwrap());
    }

    #[tokio::test]
    async fn test_webhook_handlers_validation_info_and_drop_pending() {
        let store = Arc::new(MockStore::new());
        store.insert_bot(make_bot(1)).await;
        let tok = make_token(10, 1, UpdateMode::Fanout);
        store.insert_token(tok.clone()).await;

        let (router, _dir) = make_router(store.clone(), 100, 50);

        // Invalid webhook URL rejected with 400
        let bad_resp = router
            .handle_set_webhook(&tok, serde_json::json!({ "url": "ftp://bad.example/hook" }))
            .await;
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

        // Dispatch one update into queue so pending_update_count = 1
        router
            .dispatch(
                1,
                serde_json::json!({ "update_id": 1, "message": { "text": "a" } }),
            )
            .await
            .unwrap();
        assert_eq!(router.pending_queue_len(10).await, 1);

        // Set valid webhook and record an error
        let ok_resp = router
            .handle_set_webhook(
                &tok,
                serde_json::json!({
                    "url": "https://hook.example.com/cb",
                    "secret_token": "mysec",
                    "allowed_updates": ["message"]
                }),
            )
            .await;
        assert_eq!(ok_resp.status(), StatusCode::OK);
        store.record_webhook_error(10, "timeout").await.unwrap();

        let info_resp = router.handle_get_webhook_info(&tok).await;
        let (status, info) = read_json_body(info_resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(info["result"]["url"], "https://hook.example.com/cb");
        assert_eq!(info["result"]["has_custom_certificate"], false);
        assert_eq!(info["result"]["pending_update_count"], 1);
        assert_eq!(info["result"]["last_error_message"], "timeout");
        assert_eq!(
            info["result"]["allowed_updates"],
            serde_json::json!(["message"])
        );

        // Delete webhook with drop_pending_updates = true
        let del_resp = router
            .handle_delete_webhook(&tok, serde_json::json!({ "drop_pending_updates": true }))
            .await;
        assert_eq!(del_resp.status(), StatusCode::OK);
        assert_eq!(router.pending_queue_len(10).await, 0);
    }
}
