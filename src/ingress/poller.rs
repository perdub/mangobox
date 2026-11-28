use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use tokio::sync::watch;

use crate::config::AppConfig;
use crate::models::{BotRuntime, IngressMode, Metrics, StoreApi, UpdateRouterApi};

struct PollerHandle {
    shutdown_tx: watch::Sender<bool>,
    real_token: String,
}

/// Manages per-bot long-polling background tasks for bots configured with `ManagedPolling`.
pub struct PollerManager {
    config: Arc<AppConfig>,
    store: Arc<dyn StoreApi>,
    http_client: reqwest::Client,
    metrics: Arc<Metrics>,
    router: Weak<dyn UpdateRouterApi>,
    tasks: Mutex<HashMap<i64, PollerHandle>>,
}

impl PollerManager {
    /// Create a new `PollerManager` holding a weak reference to the `UpdateRouterApi` to avoid cycles.
    pub fn new(
        config: Arc<AppConfig>,
        store: Arc<dyn StoreApi>,
        http_client: reqwest::Client,
        metrics: Arc<Metrics>,
        router: Weak<dyn UpdateRouterApi>,
    ) -> Self {
        Self {
            config,
            store,
            http_client,
            metrics,
            router,
            tasks: Mutex::new(HashMap::new()),
        }
    }

    /// Ensure the polling task state for `bot_id` matches the bot's current runtime configuration.
    pub async fn sync_bot(&self, bot_id: i64) {
        let bot = {
            let cache = self.store.cache().read().await;
            cache.bots_by_id.get(&bot_id).cloned()
        };

        let should_poll = bot
            .as_ref()
            .is_some_and(|b| b.enabled && b.ingress_mode == IngressMode::ManagedPolling);

        if !should_poll {
            self.stop_bot(bot_id);
            return;
        }

        let bot = bot.unwrap();
        let mut tasks = self.tasks.lock().expect("poller tasks mutex poisoned");

        if let Some(existing) = tasks.get(&bot_id) {
            if !existing.shutdown_tx.is_closed() && existing.real_token == bot.real_token {
                return;
            }
            let _ = existing.shutdown_tx.send(true);
            tasks.remove(&bot_id);
        }

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let handle = PollerHandle {
            shutdown_tx,
            real_token: bot.real_token.clone(),
        };
        tasks.insert(bot_id, handle);
        drop(tasks);

        let config = self.config.clone();
        let store = self.store.clone();
        let http_client = self.http_client.clone();
        let metrics = self.metrics.clone();
        let router = self.router.clone();

        tokio::spawn(async move {
            run_poller_loop(
                config,
                store,
                http_client,
                metrics,
                router,
                bot,
                shutdown_rx,
            )
            .await;
        });
    }

    /// Stop the polling task for `bot_id`, if running.
    pub fn stop_bot(&self, bot_id: i64) {
        let mut tasks = self.tasks.lock().expect("poller tasks mutex poisoned");
        if let Some(handle) = tasks.remove(&bot_id) {
            let _ = handle.shutdown_tx.send(true);
        }
    }

    /// Stop all active polling tasks.
    pub fn stop_all(&self) {
        let mut tasks = self.tasks.lock().expect("poller tasks mutex poisoned");
        for (_, handle) in tasks.drain() {
            let _ = handle.shutdown_tx.send(true);
        }
    }

    /// Check whether a polling task is currently registered and active for `bot_id`.
    pub fn is_polling(&self, bot_id: i64) -> bool {
        let tasks = self.tasks.lock().expect("poller tasks mutex poisoned");
        tasks
            .get(&bot_id)
            .is_some_and(|h| !h.shutdown_tx.is_closed())
    }
}

impl Drop for PollerManager {
    fn drop(&mut self) {
        if let Ok(mut tasks) = self.tasks.lock() {
            for (_, handle) in tasks.drain() {
                let _ = handle.shutdown_tx.send(true);
            }
        }
    }
}

async fn call_delete_webhook(
    http_client: &reqwest::Client,
    delete_webhook_url: &str,
    bot: &BotRuntime,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> bool {
    tokio::select! {
        res = http_client
            .post(delete_webhook_url)
            .timeout(Duration::from_secs(10))
            .json(&serde_json::json!({ "drop_pending_updates": false }))
            .send() => {
            match res {
                Ok(resp) if resp.status().is_success() => true,
                Ok(resp) => {
                    tracing::warn!(
                        bot_id = bot.id,
                        status = %resp.status(),
                        "Upstream deleteWebhook returned non-success status"
                    );
                    false
                }
                Err(err) => {
                    let sanitized = err.to_string().replace(&bot.real_token, &bot.real_token_masked);
                    tracing::warn!(
                        bot_id = bot.id,
                        error = %sanitized,
                        "Failed to call upstream deleteWebhook"
                    );
                    false
                }
            }
        }
        _ = shutdown_rx.changed() => false,
    }
}

async fn run_poller_loop(
    config: Arc<AppConfig>,
    store: Arc<dyn StoreApi>,
    http_client: reqwest::Client,
    metrics: Arc<Metrics>,
    router: Weak<dyn UpdateRouterApi>,
    bot: BotRuntime,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let upstream_base = config.upstream_url.trim_end_matches('/');
    let delete_webhook_url = format!("{upstream_base}/bot{}/deleteWebhook", bot.real_token);
    let get_updates_url = format!("{upstream_base}/bot{}/getUpdates", bot.real_token);

    // Clear any existing upstream webhook before starting getUpdates polling.
    let _ = call_delete_webhook(&http_client, &delete_webhook_url, &bot, &mut shutdown_rx).await;
    if *shutdown_rx.borrow() {
        return;
    }

    let mut last_offset = bot.last_update_offset;
    let mut backoff_ms: u64 = 500;

    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        let next_offset = last_offset + 1;
        let req_fut = http_client
            .post(&get_updates_url)
            .timeout(Duration::from_secs(40))
            .json(&serde_json::json!({
                "offset": next_offset,
                "timeout": 30,
            }))
            .send();

        let response = tokio::select! {
            res = req_fut => res,
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
        };

        let mut transient_err: Option<String> = None;

        match response {
            Ok(resp) if resp.status().is_success() => {
                match resp.json::<serde_json::Value>().await {
                    Ok(payload) if payload.get("ok").and_then(|v| v.as_bool()) == Some(true) => {
                        backoff_ms = 500;
                        let updates = payload
                            .get("result")
                            .and_then(|v| v.as_array())
                            .cloned()
                            .unwrap_or_default();

                        let mut max_id = last_offset;
                        for update in updates {
                            metrics.updates_received.fetch_add(1, Ordering::Relaxed);
                            if let Some(uid) = update.get("update_id").and_then(|v| v.as_i64()) {
                                if uid > max_id {
                                    max_id = uid;
                                }
                            }
                            let Some(r) = router.upgrade() else {
                                return;
                            };
                            if let Err(err) = r.dispatch(bot.id, update).await {
                                tracing::warn!(
                                    bot_id = bot.id,
                                    error = %err,
                                    "Failed to dispatch polled update"
                                );
                            }
                        }

                        if max_id > last_offset {
                            last_offset = max_id;
                            if let Err(err) = store.update_bot_offset(bot.id, last_offset).await {
                                tracing::warn!(
                                    bot_id = bot.id,
                                    offset = last_offset,
                                    error = %err,
                                    "Failed to persist bot update offset"
                                );
                            }
                        }
                    }
                    Ok(payload) => {
                        let code = payload.get("error_code").and_then(|v| v.as_i64());
                        let desc = payload
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("upstream returned ok=false");
                        if code == Some(409) {
                            let _ = call_delete_webhook(
                                &http_client,
                                &delete_webhook_url,
                                &bot,
                                &mut shutdown_rx,
                            )
                            .await;
                        }
                        transient_err = Some(desc.to_string());
                    }
                    Err(err) => {
                        transient_err =
                            Some(format!("invalid JSON from upstream getUpdates: {err}"));
                    }
                }
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if status == reqwest::StatusCode::CONFLICT {
                    tracing::info!(
                        bot_id = bot.id,
                        "Upstream getUpdates returned 409 Conflict; retrying deleteWebhook"
                    );
                    let _ = call_delete_webhook(
                        &http_client,
                        &delete_webhook_url,
                        &bot,
                        &mut shutdown_rx,
                    )
                    .await;
                }
                let snippet: String = body.chars().take(200).collect();
                transient_err = Some(format!("HTTP {status}: {snippet}"));
            }
            Err(err) => {
                transient_err = Some(
                    err.to_string()
                        .replace(&bot.real_token, &bot.real_token_masked),
                );
            }
        }

        if let Some(err_msg) = transient_err {
            metrics.upstream_errors.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                bot_id = bot.id,
                backoff_ms,
                error = %err_msg,
                "Upstream getUpdates error; backing off"
            );
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
            backoff_ms = (backoff_ms * 2).min(30_000);
        }
    }
}
