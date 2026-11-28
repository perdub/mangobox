use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use subtle::ConstantTimeEq;

use crate::config::AppConfig;
use crate::models::{
    now_iso, tg_error_response, AppState, BotRuntime, IngressMode, Metrics, NewAuditLog,
    ObservedHostUpsert, StoreApi,
};
use crate::net_info::extract_client_info;

/// Build the Axum router for incoming Telegram webhooks (`POST /tg-webhook/{bot_id}`).
pub fn ingress_router(state: AppState) -> Router {
    Router::new()
        .route("/tg-webhook/{bot_id}", post(handle_tg_webhook))
        .with_state(state)
}

async fn handle_tg_webhook(
    State(state): State<AppState>,
    Path(bot_id): Path<i64>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let peer_ip = connect_info.map(|Extension(ConnectInfo(addr))| addr.ip());
    let client_info = extract_client_info(&headers, peer_ip, state.config.trust_proxy);
    let net = state.ip_enricher.resolve_quick(&client_info).await;

    let bot = {
        let cache = state.store.cache().read().await;
        cache.bots_by_id.get(&bot_id).cloned()
    };
    let Some(bot) = bot else {
        state.ip_enricher.spawn_record_host(
            Arc::clone(&state.store),
            client_info,
            "update_sender",
            Some(bot_id),
            None,
            "tg_webhook".to_string(),
            String::new(),
            true,
        );
        return tg_error_response(StatusCode::NOT_FOUND, "Bot not found", None);
    };

    let Some(provided_secret) = headers
        .get("X-Telegram-Bot-Api-Secret-Token")
        .and_then(|v| v.to_str().ok())
    else {
        state.ip_enricher.spawn_record_host(
            Arc::clone(&state.store),
            client_info,
            "update_sender",
            Some(bot_id),
            None,
            "tg_webhook".to_string(),
            bot.name.clone(),
            true,
        );
        let _ = state.audit_tx.try_send(NewAuditLog {
            bot_id: Some(bot_id),
            virtual_token_id: None,
            method: "tg_webhook".to_string(),
            status_code: StatusCode::UNAUTHORIZED.as_u16(),
            decision: "denied".to_string(),
            duration_ms: 0,
            detail: "Unauthorized: missing webhook secret token".to_string(),
            client_ip: net.ip,
            client_host: net.hostname,
            client_asn: net.asn,
            client_as_name: net.as_name,
            client_country: net.country,
            direction: "inbound".to_string(),
        });
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: missing webhook secret token",
            None,
        );
    };

    let secret_matches: bool = provided_secret
        .as_bytes()
        .ct_eq(bot.webhook_secret.as_bytes())
        .into();
    if !secret_matches {
        state.ip_enricher.spawn_record_host(
            Arc::clone(&state.store),
            client_info,
            "update_sender",
            Some(bot_id),
            None,
            "tg_webhook".to_string(),
            bot.name.clone(),
            true,
        );
        let _ = state.audit_tx.try_send(NewAuditLog {
            bot_id: Some(bot_id),
            virtual_token_id: None,
            method: "tg_webhook".to_string(),
            status_code: StatusCode::UNAUTHORIZED.as_u16(),
            decision: "denied".to_string(),
            duration_ms: 0,
            detail: "Unauthorized: invalid webhook secret token".to_string(),
            client_ip: net.ip,
            client_host: net.hostname,
            client_asn: net.asn,
            client_as_name: net.as_name,
            client_country: net.country,
            direction: "inbound".to_string(),
        });
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid webhook secret token",
            None,
        );
    }

    if !bot.enabled {
        state.ip_enricher.spawn_record_host(
            Arc::clone(&state.store),
            client_info,
            "update_sender",
            Some(bot_id),
            None,
            "tg_webhook".to_string(),
            bot.name.clone(),
            true,
        );
        return tg_error_response(StatusCode::FORBIDDEN, "Bot is disabled", None);
    }

    let update: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return tg_error_response(StatusCode::BAD_REQUEST, "Bad Request: invalid JSON", None);
        }
    };

    state.ip_enricher.spawn_record_host(
        Arc::clone(&state.store),
        client_info,
        "update_sender",
        Some(bot_id),
        None,
        "tg_webhook".to_string(),
        bot.name.clone(),
        false,
    );

    state
        .metrics
        .updates_received
        .fetch_add(1, Ordering::Relaxed);

    let router = state.update_router.clone();
    tokio::spawn(async move {
        if let Err(err) = router.dispatch(bot_id, update).await {
            tracing::warn!(bot_id, error = %err, "Failed to dispatch webhook update");
        }
    });

    (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response()
}

/// Deliver an update to a virtual token's webhook URL with bounded retries and exponential backoff.
#[allow(clippy::too_many_arguments)]
pub async fn deliver_webhook(
    http_client: reqwest::Client,
    store: Arc<dyn StoreApi>,
    metrics: Arc<Metrics>,
    config: Arc<AppConfig>,
    bot_id: i64,
    token_id: i64,
    url: String,
    secret: String,
    update: serde_json::Value,
) {
    let timeout = Duration::from_secs(config.webhook_delivery_timeout_secs);
    let max_retries = config.webhook_max_retries;
    let mut last_error = String::new();

    for attempt in 0..=max_retries {
        let mut req = http_client
            .post(&url)
            .timeout(timeout)
            .header("X-MangoBox-Bot-Id", bot_id.to_string())
            .header("X-MangoBox-Token-Id", token_id.to_string());

        if !secret.is_empty() {
            req = req.header("X-Telegram-Bot-Api-Secret-Token", &secret);
        }

        match req.json(&update).send().await {
            Ok(resp) if resp.status().is_success() => {
                metrics
                    .webhook_deliveries_ok
                    .fetch_add(1, Ordering::Relaxed);
                if let Err(err) = store.clear_webhook_error(token_id).await {
                    tracing::warn!(token_id, error = %err, "Failed to clear webhook error");
                }
                if let Ok(parsed) = url::Url::parse(&url) {
                    if let Some(host) = parsed.host_str() {
                        let store_c = Arc::clone(&store);
                        let host_owned = host.to_string();
                        tokio::spawn(async move {
                            let _ = store_c
                                .upsert_observed_host(ObservedHostUpsert {
                                    ip: host_owned.clone(),
                                    hostname: host_owned.clone(),
                                    asn: None,
                                    as_name: String::new(),
                                    country: String::new(),
                                    role: "webhook_target".to_string(),
                                    bot_id: Some(bot_id),
                                    virtual_token_id: Some(token_id),
                                    method: "deliverWebhook".to_string(),
                                    target: host_owned,
                                    blocked: false,
                                    seen_at: now_iso(),
                                })
                                .await;
                        });
                    }
                }
                return;
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                let snippet: String = body.chars().take(200).collect();
                last_error = if snippet.is_empty() {
                    format!("HTTP {status}")
                } else {
                    format!("HTTP {status}: {snippet}")
                };
            }
            Err(err) => {
                last_error = err.to_string();
            }
        }

        if attempt < max_retries {
            let delay_ms = match attempt {
                0 => 100,
                1 => 400,
                _ => 1000,
            };
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }

    metrics
        .webhook_deliveries_err
        .fetch_add(1, Ordering::Relaxed);
    tracing::warn!(
        bot_id,
        token_id,
        error = %last_error,
        "Virtual webhook delivery failed after retries"
    );
    if let Err(err) = store.record_webhook_error(token_id, &last_error).await {
        tracing::warn!(token_id, error = %err, "Failed to record webhook error");
    }
}

/// Register the upstream webhook for a bot in `ManagedWebhook` mode if `public_base_url` is set.
pub async fn sync_upstream_webhook(
    http_client: &reqwest::Client,
    config: &AppConfig,
    bot: &BotRuntime,
) -> anyhow::Result<()> {
    if !bot.enabled || bot.ingress_mode != IngressMode::ManagedWebhook {
        return Ok(());
    }

    let public_base = config.public_base_url.trim_end_matches('/');
    if public_base.is_empty() {
        tracing::warn!(
            bot_id = bot.id,
            "ManagedWebhook enabled but public_base_url is empty; skipping upstream setWebhook"
        );
        return Ok(());
    }

    let webhook_url = format!("{public_base}/tg-webhook/{}", bot.id);
    let upstream_base = config.upstream_url.trim_end_matches('/');
    let endpoint = format!("{upstream_base}/bot{}/setWebhook", bot.real_token);

    let payload = serde_json::json!({
        "url": webhook_url,
        "secret_token": bot.webhook_secret,
    });

    let resp = http_client
        .post(&endpoint)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            let sanitized = e
                .to_string()
                .replace(&bot.real_token, &bot.real_token_masked);
            anyhow::anyhow!(
                "Failed to call upstream setWebhook for bot {}: {}",
                bot.id,
                sanitized
            )
        })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let safe_text = crate::redact::redact_tokens(&text, std::slice::from_ref(&bot.real_token));
        anyhow::bail!(
            "Upstream setWebhook failed for bot {} ({}): {}",
            bot.id,
            status,
            safe_text
        );
    }

    Ok(())
}
