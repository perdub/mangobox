use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{Duration as ChronoDuration, Utc};
use futures_util::stream::{self, Stream};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use tokio::sync::Mutex;

use crate::backup;
use crate::config::CookieSecureMode;
use crate::crypto::{constant_time_eq, generate_random_secret, verify_password};
use crate::ingress::sync_upstream_webhook;
use crate::janitor;
use crate::models::{
    sha256_hex, AdminStatusDto, AppState, AuditLogQuery, BotPublicDto, CreateBotInput,
    CreateBotRequest, CreateTokenInput, CreateTokenRequest, CreatedTokenDto, IngressMode,
    LoginRequest, ObservedHostQuery, ReplayUpdateRequest, TokenPublicDto, UpdateBotPatch,
    UpdateBotRequest, UpdateMode, UpdateTelegramBackupRequest, UpdateTelegramSecurityRequest,
    UpdateTokenPatch,
};
use crate::net_info::extract_client_info;
use crate::redact::redact_tokens;
use crate::report;

const SESSION_COOKIE_NAME: &str = "mangobox_session";
const TELEGRAM_CLOUD_API_BASE: &str = "https://api.telegram.org";

#[derive(RustEmbed)]
#[folder = "web/dist"]
struct WebAssets;

#[derive(Clone)]
struct AdminState {
    app: AppState,
    cloud_api_url: String,
    login_attempts: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

#[derive(Serialize)]
struct ApiErrorBody {
    ok: bool,
    error: String,
}

fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (
        status,
        Json(ApiErrorBody {
            ok: false,
            error: msg.into(),
        }),
    )
        .into_response()
}

/// Build healthcheck routes (`/healthz` and `/readyz`).
pub fn health_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(handle_healthz))
        .route("/readyz", get(handle_readyz))
        .with_state(state)
}

async fn handle_healthz() -> Response {
    (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "status": "alive" })),
    )
        .into_response()
}

async fn handle_readyz(State(state): State<AppState>) -> Response {
    // Ensure store cache is accessible.
    let _ = state.store.cache().read().await.bots_by_id.len();

    if !state.config.disable_supervisor {
        let sup = state.supervisor_status.read().await.clone();
        if !sup.running {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "ok": false,
                    "status": "supervisor_not_running",
                    "last_error": sup.last_error,
                })),
            )
                .into_response();
        }
    }

    (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "status": "ready" })),
    )
        .into_response()
}

/// Build the Admin API + embedded Web UI router using the default Telegram Cloud API URL.
pub fn admin_router(state: AppState) -> Router {
    let cloud_url = std::env::var("MANGOBOX_CLOUD_API_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| TELEGRAM_CLOUD_API_BASE.to_string());
    admin_router_with_cloud_url(state, cloud_url)
}

/// Build the Admin API + embedded Web UI router with an explicit cloud API base URL (for tests).
pub fn admin_router_with_cloud_url(state: AppState, cloud_api_url: String) -> Router {
    let admin_state = AdminState {
        app: state.clone(),
        cloud_api_url: cloud_api_url.trim_end_matches('/').to_string(),
        login_attempts: Arc::new(Mutex::new(HashMap::new())),
    };

    let protected_api = Router::new()
        .route("/status", get(handle_status))
        .route("/status/stream", get(handle_status_stream))
        .route("/bots", get(handle_list_bots).post(handle_create_bot))
        .route(
            "/bots/{id}",
            patch(handle_update_bot).delete(handle_delete_bot),
        )
        .route("/bots/{id}/logout-cloud", post(handle_logout_cloud))
        .route("/bots/{id}/sync-webhook", post(handle_sync_webhook))
        .route("/bots/{id}/updates", get(handle_bot_updates))
        .route(
            "/bots/{id}/updates/{update_id}/replay",
            post(handle_replay_update),
        )
        .route("/tokens", get(handle_list_tokens).post(handle_create_token))
        .route(
            "/tokens/{id}",
            patch(handle_update_token).delete(handle_delete_token),
        )
        .route("/tokens/{id}/rotate", post(handle_rotate_token))
        .route("/audit", get(handle_list_audit))
        .route("/maintenance/cleanup", post(handle_cleanup))
        .route("/maintenance/backup", get(handle_backup))
        .route(
            "/maintenance/telegram-backup",
            get(handle_get_telegram_backup).put(handle_put_telegram_backup),
        )
        .route(
            "/maintenance/telegram-backup/run",
            post(handle_run_telegram_backup),
        )
        .route("/security/hosts", get(handle_list_observed_hosts))
        .route("/security/summary", get(handle_security_summary))
        .route(
            "/security/config",
            get(handle_get_security_config).put(handle_put_security_config),
        )
        .route("/reports/daily.pdf", get(handle_download_daily_pdf))
        .route("/reports/daily/send", post(handle_send_daily_pdf))
        .layer(middleware::from_fn_with_state(
            admin_state.clone(),
            require_admin_auth,
        ));

    let api = Router::new()
        .route("/login", post(handle_login))
        .route("/logout", post(handle_logout))
        .merge(protected_api);

    let mut router = Router::new()
        .nest("/admin/api", api)
        .with_state(admin_state);

    if !state.config.disable_admin_ui {
        router = router
            .route("/", get(|| async { Redirect::temporary("/admin/") }))
            .route("/admin", get(|| async { Redirect::temporary("/admin/") }))
            .route("/admin/", get(handle_ui_index))
            .route("/admin/{*path}", get(handle_ui_asset));
    }

    router
}

async fn require_admin_auth(State(state): State<AdminState>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let method = req.method().clone();

    // 1. Check Bearer API key if configured.
    if let Some(ref api_key) = state.app.config.admin_api_key {
        if !api_key.is_empty() {
            if let Some(auth_header) = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
            {
                if let Some(provided) = auth_header
                    .strip_prefix("Bearer ")
                    .or_else(|| auth_header.strip_prefix("bearer "))
                {
                    if constant_time_eq(provided.trim(), api_key) {
                        return next.run(req).await;
                    }
                    return json_error(StatusCode::UNAUTHORIZED, "Invalid Bearer API key");
                }
            }
        }
    }

    // 2. Check session cookie.
    let Some(raw_token) = extract_cookie(headers, SESSION_COOKIE_NAME) else {
        return json_error(StatusCode::UNAUTHORIZED, "Authentication required");
    };

    let token_hash = sha256_hex(&raw_token);
    let username = match state.app.store.get_session_username(&token_hash).await {
        Ok(Some(u)) => u,
        Ok(None) => return json_error(StatusCode::UNAUTHORIZED, "Invalid or expired session"),
        Err(err) => {
            tracing::error!(error = %err, "Failed to verify session");
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Session lookup failed");
        }
    };

    // 3. Enforce CSRF header on mutating cookie-authenticated requests.
    if matches!(
        method,
        Method::POST | Method::PATCH | Method::PUT | Method::DELETE
    ) {
        let xrw = headers
            .get("X-Requested-With")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if xrw != "XMLHttpRequest" {
            return json_error(
                StatusCode::FORBIDDEN,
                "Missing required X-Requested-With: XMLHttpRequest header",
            );
        }
    }

    let _ = username;
    next.run(req).await
}

async fn handle_login(
    State(state): State<AdminState>,
    headers: HeaderMap,
    connect_info: Option<axum::extract::Extension<ConnectInfo<std::net::SocketAddr>>>,
    Json(req): Json<LoginRequest>,
) -> Response {
    let client_ip = resolve_client_ip(
        &headers,
        connect_info.map(|c| c.0 .0.ip()),
        state.app.config.trust_proxy,
    );

    if !check_login_rate_limit(
        &state.login_attempts,
        &client_ip,
        state.app.config.login_max_attempts_per_min,
    )
    .await
    {
        return json_error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many login attempts, please wait a minute",
        );
    }

    if !constant_time_eq(&req.username, &state.app.config.admin_user) {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid username or password");
    }

    let stored_hash = match state.app.store.get_admin_password_hash(&req.username).await {
        Ok(Some(h)) => h,
        Ok(None) => return json_error(StatusCode::UNAUTHORIZED, "Invalid username or password"),
        Err(err) => {
            tracing::error!(error = %err, "Failed to load admin user");
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Authentication error");
        }
    };

    if !verify_password(&req.password, &stored_hash) {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid username or password");
    }

    let raw_session = generate_random_secret(32);
    let token_hash = sha256_hex(&raw_session);
    let ttl_hours = i64::try_from(state.app.config.session_ttl_hours.max(1)).unwrap_or(24);
    let expires_at = (Utc::now() + ChronoDuration::hours(ttl_hours)).to_rfc3339();

    if let Err(err) = state
        .app
        .store
        .create_session(&token_hash, &req.username, &expires_at)
        .await
    {
        tracing::error!(error = %err, "Failed to persist session");
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create session",
        );
    }

    let secure = is_cookie_secure(&state, &headers);
    let max_age = ttl_hours * 3600;
    let cookie = build_session_cookie(&raw_session, max_age, secure);

    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(serde_json::json!({ "ok": true, "username": req.username })),
    )
        .into_response()
}

async fn handle_logout(State(state): State<AdminState>, headers: HeaderMap) -> Response {
    if let Some(raw_token) = extract_cookie(&headers, SESSION_COOKIE_NAME) {
        let token_hash = sha256_hex(&raw_token);
        let _ = state.app.store.delete_session(&token_hash).await;
    }
    let secure = is_cookie_secure(&state, &headers);
    let cookie = build_session_cookie("", 0, secure);
    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(serde_json::json!({ "ok": true })),
    )
        .into_response()
}

async fn build_status_dto(app: &AppState, tg_cache_bytes: u64) -> AdminStatusDto {
    let uptime_secs =
        u64::try_from((Utc::now() - app.started_at).num_seconds().max(0)).unwrap_or(0);
    let supervisor = app.supervisor_status.read().await.clone();
    let (bots_count, tokens_count) = {
        let cache = app.store.cache().read().await;
        (cache.bots_by_id.len(), cache.tokens_by_id.len())
    };
    let m = &app.metrics;
    use std::sync::atomic::Ordering;

    AdminStatusDto {
        uptime_secs,
        supervisor,
        bots_count,
        tokens_count,
        requests_total: m.requests_total.load(Ordering::Relaxed),
        requests_allowed: m.requests_allowed.load(Ordering::Relaxed),
        requests_denied: m.requests_denied.load(Ordering::Relaxed),
        requests_rate_limited: m.requests_rate_limited.load(Ordering::Relaxed),
        updates_received: m.updates_received.load(Ordering::Relaxed),
        updates_dispatched: m.updates_dispatched.load(Ordering::Relaxed),
        tg_cache_bytes,
        public_base_url: app.config.public_base_url.clone(),
    }
}

async fn handle_status(State(state): State<AdminState>) -> Response {
    let tg_cache_bytes = janitor::calculate_dir_size(&state.app.config.tg_data_dir)
        .await
        .unwrap_or(0);
    Json(build_status_dto(&state.app, tg_cache_bytes).await).into_response()
}

async fn handle_status_stream(
    State(state): State<AdminState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = stream::unfold(
        (state.app, 0_u64, 0_u64),
        |(app, tick, last_disk)| async move {
            if tick > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let disk_bytes = if tick % 10 == 0 {
                janitor::calculate_dir_size(&app.config.tg_data_dir)
                    .await
                    .unwrap_or(last_disk)
            } else {
                last_disk
            };
            let dto = build_status_dto(&app, disk_bytes).await;
            let json = serde_json::to_string(&dto).unwrap_or_else(|_| "{}".to_string());
            let event = Event::default().event("status").data(json);
            Some((Ok(event), (app, tick + 1, disk_bytes)))
        },
    );

    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn handle_list_bots(State(state): State<AdminState>) -> Response {
    let cache = state.app.store.cache().read().await;
    let mut bots: Vec<BotPublicDto> = cache
        .bots_by_id
        .values()
        .map(|b| BotPublicDto::from_runtime(b, &state.app.config.public_base_url))
        .collect();
    bots.sort_by_key(|b| b.id);
    Json(bots).into_response()
}

async fn handle_create_bot(
    State(state): State<AdminState>,
    Json(req): Json<CreateBotRequest>,
) -> Response {
    let real_token = req.real_token.trim().to_string();
    if !is_valid_tg_token_format(&real_token) {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Invalid Telegram bot token format (expected <bot_id>:<secret>)",
        );
    }

    if req.logout_cloud {
        if let Err(err) =
            call_cloud_logout(&state.app.http_client, &state.cloud_api_url, &real_token).await
        {
            return json_error(StatusCode::BAD_GATEWAY, err);
        }
    }

    let me = match fetch_get_me(
        &state.app.http_client,
        &state.app.config.upstream_url,
        &real_token,
    )
    .await
    {
        Ok(me) => me,
        Err(err) => return json_error(StatusCode::BAD_GATEWAY, err),
    };

    let ingress_mode = req
        .ingress_mode
        .unwrap_or(state.app.config.default_ingress_mode);
    let name = req
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if !me.first_name.is_empty() {
                me.first_name.clone()
            } else {
                format!("Bot {}", me.id)
            }
        });

    let input = CreateBotInput {
        tg_bot_id: me.id,
        name,
        username: me.username,
        real_token,
        ingress_mode,
        webhook_secret: generate_random_secret(24),
        enabled: true,
    };

    match state.app.store.create_bot(input).await {
        Ok(bot) => {
            if let Err(err) = state.app.update_router.sync_bot_ingress(bot.id).await {
                tracing::warn!(bot_id = bot.id, error = %err, "Failed to sync bot ingress after create");
            }
            let dto = BotPublicDto::from_runtime(&bot, &state.app.config.public_base_url);
            (StatusCode::CREATED, Json(dto)).into_response()
        }
        Err(err) => json_error(
            StatusCode::BAD_REQUEST,
            format!("Failed to create bot: {err}"),
        ),
    }
}

async fn handle_update_bot(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
    Json(req): Json<UpdateBotRequest>,
) -> Response {
    let mut patch = UpdateBotPatch {
        name: req.name.map(|s| s.trim().to_string()),
        username: None,
        real_token: None,
        ingress_mode: req.ingress_mode,
        enabled: req.enabled,
    };

    if let Some(new_token) = req.real_token {
        let trimmed = new_token.trim().to_string();
        if !trimmed.is_empty() {
            if !is_valid_tg_token_format(&trimmed) {
                return json_error(StatusCode::BAD_REQUEST, "Invalid Telegram bot token format");
            }
            match fetch_get_me(
                &state.app.http_client,
                &state.app.config.upstream_url,
                &trimmed,
            )
            .await
            {
                Ok(me) => {
                    patch.username = Some(me.username);
                    patch.real_token = Some(trimmed);
                }
                Err(err) => return json_error(StatusCode::BAD_GATEWAY, err),
            }
        }
    }

    match state.app.store.update_bot(id, patch).await {
        Ok(Some(bot)) => {
            if let Err(err) = state.app.update_router.sync_bot_ingress(bot.id).await {
                tracing::warn!(bot_id = bot.id, error = %err, "Failed to sync bot ingress after update");
            }
            Json(BotPublicDto::from_runtime(
                &bot,
                &state.app.config.public_base_url,
            ))
            .into_response()
        }
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Bot not found"),
        Err(err) => json_error(
            StatusCode::BAD_REQUEST,
            format!("Failed to update bot: {err}"),
        ),
    }
}

async fn handle_delete_bot(State(state): State<AdminState>, Path(id): Path<i64>) -> Response {
    match state.app.store.delete_bot(id).await {
        Ok(true) => {
            let _ = state.app.update_router.sync_bot_ingress(id).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Bot not found"),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Delete failed: {err}"),
        ),
    }
}

async fn handle_logout_cloud(State(state): State<AdminState>, Path(id): Path<i64>) -> Response {
    let bot = {
        let cache = state.app.store.cache().read().await;
        cache.bots_by_id.get(&id).cloned()
    };
    let Some(bot) = bot else {
        return json_error(StatusCode::NOT_FOUND, "Bot not found");
    };

    match call_cloud_logout(
        &state.app.http_client,
        &state.cloud_api_url,
        &bot.real_token,
    )
    .await
    {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(err) => json_error(StatusCode::BAD_GATEWAY, err),
    }
}

async fn handle_sync_webhook(State(state): State<AdminState>, Path(id): Path<i64>) -> Response {
    let bot = {
        let cache = state.app.store.cache().read().await;
        cache.bots_by_id.get(&id).cloned()
    };
    let Some(bot) = bot else {
        return json_error(StatusCode::NOT_FOUND, "Bot not found");
    };

    if bot.ingress_mode == IngressMode::ManagedWebhook
        && state.app.config.public_base_url.is_empty()
    {
        return json_error(
            StatusCode::BAD_REQUEST,
            "MANGOBOX_PUBLIC_BASE_URL is not configured for managed_webhook",
        );
    }

    if bot.ingress_mode == IngressMode::ManagedWebhook {
        if let Err(err) =
            sync_upstream_webhook(&state.app.http_client, &state.app.config, &bot).await
        {
            return json_error(
                StatusCode::BAD_GATEWAY,
                redact_tokens(&err.to_string(), &[bot.real_token]),
            );
        }
    } else if let Err(err) = state.app.update_router.sync_bot_ingress(id).await {
        return json_error(StatusCode::BAD_GATEWAY, err.to_string());
    }

    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct TokensQuery {
    bot_id: Option<i64>,
}

async fn handle_list_tokens(
    State(state): State<AdminState>,
    Query(q): Query<TokensQuery>,
) -> Response {
    let mut records: Vec<_> = {
        let cache = state.app.store.cache().read().await;
        cache
            .tokens_by_id
            .values()
            .filter(|t| q.bot_id.map(|bid| t.bot_id == bid).unwrap_or(true))
            .cloned()
            .collect()
    };
    records.sort_by_key(|t| t.id);

    let mut out = Vec::with_capacity(records.len());
    for rec in records {
        let pending = state.app.update_router.pending_queue_len(rec.id).await;
        out.push(TokenPublicDto::from_record(&rec, pending));
    }
    Json(out).into_response()
}

async fn handle_create_token(
    State(state): State<AdminState>,
    Json(req): Json<CreateTokenRequest>,
) -> Response {
    let cfg = &state.app.config;
    let input = CreateTokenInput {
        bot_id: req.bot_id,
        name: req.name.trim().to_string(),
        comment: req.comment.trim().to_string(),
        allow_methods: req
            .allow_methods
            .unwrap_or_else(|| cfg.default_allow_methods.clone()),
        deny_methods: req
            .deny_methods
            .unwrap_or_else(|| cfg.default_deny_methods.clone()),
        allowed_chat_ids: req.allowed_chat_ids,
        allowed_ips: req.allowed_ips,
        allowed_asns: req.allowed_asns,
        auto_block_on_blacklist: req
            .auto_block_on_blacklist
            .unwrap_or(cfg.auto_block_on_blacklist),
        allow_file_download: req.allow_file_download.unwrap_or(true),
        rate_limit_rps: req.rate_limit_rps.unwrap_or(cfg.default_rate_limit_rps),
        rate_limit_burst: req.rate_limit_burst.unwrap_or(cfg.default_rate_limit_burst),
        allow_updates: req.allow_updates.unwrap_or(true),
        update_mode: req.update_mode.unwrap_or(UpdateMode::Fanout),
        routing_group: req.routing_group.trim().to_string(),
        filter_update_types: req.filter_update_types,
        filter_chat_ids: req.filter_chat_ids,
        filter_user_ids: req.filter_user_ids,
        filter_command_prefixes: req.filter_command_prefixes,
        filter_callback_prefixes: req.filter_callback_prefixes,
        enabled: req.enabled.unwrap_or(true),
    };

    match state.app.store.create_virtual_token(input).await {
        Ok((rec, plain_token)) => {
            let pending = state.app.update_router.pending_queue_len(rec.id).await;
            (
                StatusCode::CREATED,
                Json(CreatedTokenDto {
                    token: TokenPublicDto::from_record(&rec, pending),
                    plain_token,
                }),
            )
                .into_response()
        }
        Err(err) => json_error(
            StatusCode::BAD_REQUEST,
            format!("Failed to create token: {err}"),
        ),
    }
}

async fn handle_update_token(
    State(state): State<AdminState>,
    Path(id): Path<i64>,
    Json(patch): Json<UpdateTokenPatch>,
) -> Response {
    match state.app.store.update_virtual_token(id, patch).await {
        Ok(Some(rec)) => {
            let pending = state.app.update_router.pending_queue_len(rec.id).await;
            Json(TokenPublicDto::from_record(&rec, pending)).into_response()
        }
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Virtual token not found"),
        Err(err) => json_error(
            StatusCode::BAD_REQUEST,
            format!("Failed to update token: {err}"),
        ),
    }
}

async fn handle_rotate_token(State(state): State<AdminState>, Path(id): Path<i64>) -> Response {
    match state.app.store.rotate_virtual_token(id).await {
        Ok(Some((rec, plain_token))) => {
            let pending = state.app.update_router.pending_queue_len(rec.id).await;
            Json(CreatedTokenDto {
                token: TokenPublicDto::from_record(&rec, pending),
                plain_token,
            })
            .into_response()
        }
        Ok(None) => json_error(StatusCode::NOT_FOUND, "Virtual token not found"),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Rotate failed: {err}"),
        ),
    }
}

async fn handle_delete_token(State(state): State<AdminState>, Path(id): Path<i64>) -> Response {
    match state.app.store.delete_virtual_token(id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "Virtual token not found"),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Delete failed: {err}"),
        ),
    }
}

async fn handle_bot_updates(State(state): State<AdminState>, Path(id): Path<i64>) -> Response {
    let exists = state
        .app
        .store
        .cache()
        .read()
        .await
        .bots_by_id
        .contains_key(&id);
    if !exists {
        return json_error(StatusCode::NOT_FOUND, "Bot not found");
    }
    let updates = state.app.update_router.recent_updates(id).await;
    Json(updates).into_response()
}

async fn handle_replay_update(
    State(state): State<AdminState>,
    Path((id, update_id)): Path<(i64, i64)>,
    Json(req): Json<ReplayUpdateRequest>,
) -> Response {
    match state
        .app
        .update_router
        .replay_update(id, update_id, req.virtual_token_id)
        .await
    {
        Ok(true) => Json(serde_json::json!({ "ok": true })).into_response(),
        Ok(false) => json_error(
            StatusCode::NOT_FOUND,
            "Update or target virtual token not found",
        ),
        Err(err) => json_error(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

async fn handle_list_audit(
    State(state): State<AdminState>,
    Query(q): Query<AuditLogQuery>,
) -> Response {
    match state.app.store.query_audit_logs(q).await {
        Ok(rows) => Json(rows).into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Audit query failed: {err}"),
        ),
    }
}

async fn handle_cleanup(State(state): State<AdminState>) -> Response {
    let cfg = &state.app.config;
    match janitor::run_cleanup(
        &cfg.tg_data_dir,
        cfg.file_cache_ttl_hours,
        cfg.file_cache_max_mb,
    )
    .await
    {
        Ok(res) => Json(res).into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cleanup failed: {err}"),
        ),
    }
}

async fn handle_backup(State(state): State<AdminState>) -> Response {
    let filename = format!(
        "mangobox-backup-{}.sqlite",
        Utc::now().format("%Y%m%d-%H%M%S")
    );
    let backup_path = state.app.config.temp_dir.join(format!(
        "backup-{}-{}.sqlite",
        Utc::now().timestamp_millis(),
        std::process::id()
    ));

    if let Err(err) = state.app.store.backup_sqlite(&backup_path).await {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Backup failed: {err}"),
        );
    }

    let bytes = tokio::fs::read(&backup_path).await;
    let _ = tokio::fs::remove_file(&backup_path).await;

    match bytes {
        Ok(data) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{filename}\""),
                ),
            ],
            data,
        )
            .into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to read backup file: {err}"),
        ),
    }
}

async fn handle_get_telegram_backup(State(state): State<AdminState>) -> Response {
    match state.app.store.get_telegram_backup_config().await {
        Ok(cfg) => Json(cfg).into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to load telegram backup config: {err}"),
        ),
    }
}

async fn handle_put_telegram_backup(
    State(state): State<AdminState>,
    Json(req): Json<UpdateTelegramBackupRequest>,
) -> Response {
    if req.interval_hours < 1 {
        return json_error(StatusCode::BAD_REQUEST, "interval_hours must be at least 1");
    }

    if req.enabled {
        let Some(bot_id) = req.bot_id else {
            return json_error(
                StatusCode::BAD_REQUEST,
                "bot_id is required when Telegram backup is enabled",
            );
        };
        if req.chat_id.is_none() {
            return json_error(
                StatusCode::BAD_REQUEST,
                "chat_id is required when Telegram backup is enabled",
            );
        }
        let bot_exists = state
            .app
            .store
            .cache()
            .read()
            .await
            .bots_by_id
            .contains_key(&bot_id);
        if !bot_exists {
            return json_error(
                StatusCode::BAD_REQUEST,
                format!("Bot #{bot_id} does not exist"),
            );
        }
    } else if let Some(bot_id) = req.bot_id {
        let bot_exists = state
            .app
            .store
            .cache()
            .read()
            .await
            .bots_by_id
            .contains_key(&bot_id);
        if !bot_exists {
            return json_error(
                StatusCode::BAD_REQUEST,
                format!("Bot #{bot_id} does not exist"),
            );
        }
    }

    match state.app.store.save_telegram_backup_config(req).await {
        Ok(cfg) => {
            state.app.backup_notify.notify_waiters();
            Json(cfg).into_response()
        }
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to save telegram backup config: {err}"),
        ),
    }
}

async fn handle_run_telegram_backup(State(state): State<AdminState>) -> Response {
    let cfg = match state.app.store.get_telegram_backup_config().await {
        Ok(c) => c,
        Err(err) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to load telegram backup config: {err}"),
            )
        }
    };

    if cfg.bot_id.is_none() || cfg.chat_id.is_none() {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Configure bot_id and chat_id before running a Telegram backup",
        );
    }

    let result = backup::send_telegram_backup(&state.app, Some(cfg)).await;
    Json(result).into_response()
}

#[derive(Debug, Clone, Deserialize)]
struct SummaryQuery {
    window_hours: Option<u32>,
}

async fn handle_list_observed_hosts(
    State(state): State<AdminState>,
    Query(q): Query<ObservedHostQuery>,
) -> Response {
    match state.app.store.query_observed_hosts(q).await {
        Ok(rows) => Json(rows).into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Observed hosts query failed: {err}"),
        ),
    }
}

async fn handle_security_summary(
    State(state): State<AdminState>,
    Query(q): Query<SummaryQuery>,
) -> Response {
    let window = q.window_hours.unwrap_or(24).clamp(1, 168);
    match state.app.store.get_daily_report_summary(window).await {
        Ok(summary) => Json(summary).into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Security summary failed: {err}"),
        ),
    }
}

async fn handle_get_security_config(State(state): State<AdminState>) -> Response {
    match state.app.store.get_telegram_security_config().await {
        Ok(cfg) => Json(cfg).into_response(),
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to load security config: {err}"),
        ),
    }
}

async fn handle_put_security_config(
    State(state): State<AdminState>,
    Json(req): Json<UpdateTelegramSecurityRequest>,
) -> Response {
    if let Some(bot_id) = req.bot_id {
        let bot_exists = state
            .app
            .store
            .cache()
            .read()
            .await
            .bots_by_id
            .contains_key(&bot_id);
        if !bot_exists {
            return json_error(
                StatusCode::BAD_REQUEST,
                format!("Bot #{bot_id} does not exist"),
            );
        }
    }

    match state.app.store.save_telegram_security_config(req).await {
        Ok(cfg) => {
            state.app.report_notify.notify_waiters();
            Json(cfg).into_response()
        }
        Err(err) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to save security config: {err}"),
        ),
    }
}

async fn handle_download_daily_pdf(
    State(state): State<AdminState>,
    Query(q): Query<SummaryQuery>,
) -> Response {
    let window = q.window_hours.unwrap_or(24).clamp(1, 168);
    let summary = match state.app.store.get_daily_report_summary(window).await {
        Ok(s) => s,
        Err(err) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to aggregate report data: {err}"),
            )
        }
    };

    let uptime_secs = (Utc::now() - state.app.started_at).num_seconds().max(0) as u64;
    let pdf_bytes = report::build_daily_report_pdf(&summary, uptime_secs);
    let filename = format!("mangobox-report-{}.pdf", Utc::now().format("%Y%m%d-%H%M"));
    let disposition = format!("attachment; filename=\"{filename}\"");

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf".to_string()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        pdf_bytes,
    )
        .into_response()
}

async fn handle_send_daily_pdf(State(state): State<AdminState>) -> Response {
    let sec_cfg = state.app.store.get_telegram_security_config().await.ok();
    let backup_cfg = state.app.store.get_telegram_backup_config().await.ok();
    let has_bot = sec_cfg.as_ref().and_then(|c| c.bot_id).is_some()
        || backup_cfg.as_ref().and_then(|b| b.bot_id).is_some();
    let has_chat = sec_cfg.as_ref().and_then(|c| c.chat_id).is_some()
        || backup_cfg.as_ref().and_then(|b| b.chat_id).is_some();

    if !has_bot || !has_chat {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Configure bot_id and chat_id in Security / Report settings (or Telegram Backup) first",
        );
    }

    let res = report::send_daily_pdf_report(&state.app, 24).await;
    Json(res).into_response()
}

async fn handle_ui_index() -> Response {
    serve_embedded("index.html")
}

async fn handle_ui_asset(Path(path): Path<String>) -> Response {
    let clean = path.trim_start_matches('/');
    if clean.starts_with("api/") || clean == "api" {
        return json_error(StatusCode::NOT_FOUND, "Admin API endpoint not found");
    }
    if WebAssets::get(clean).is_some() {
        serve_embedded(clean)
    } else {
        serve_embedded("index.html")
    }
}

fn serve_embedded(path: &str) -> Response {
    match WebAssets::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, mime.as_ref().to_string())],
                file.data.into_owned(),
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

#[derive(Deserialize)]
struct TgApiEnvelope<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Deserialize)]
pub struct TgGetMeResult {
    pub id: i64,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub username: String,
}

/// Fetch `getMe` from the configured upstream Bot API server.
pub async fn fetch_get_me(
    http_client: &reqwest::Client,
    upstream_url: &str,
    real_token: &str,
) -> Result<TgGetMeResult, String> {
    let url = format!(
        "{}/bot{}/getMe",
        upstream_url.trim_end_matches('/'),
        real_token
    );
    let resp = http_client
        .get(&url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| {
            format!(
                "Upstream getMe request failed: {}",
                redact_tokens(&e.to_string(), &[real_token.to_string()])
            )
        })?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let redacted = redact_tokens(&text, &[real_token.to_string()]);
    let parsed: TgApiEnvelope<TgGetMeResult> = serde_json::from_str(&redacted)
        .map_err(|_| format!("Invalid getMe response from upstream (HTTP {status}): {redacted}"))?;

    if !status.is_success() || !parsed.ok {
        return Err(parsed
            .description
            .unwrap_or_else(|| format!("Upstream getMe returned HTTP {status}")));
    }

    parsed
        .result
        .ok_or_else(|| "Upstream getMe response missing result".to_string())
}

async fn call_cloud_logout(
    http_client: &reqwest::Client,
    cloud_api_url: &str,
    real_token: &str,
) -> Result<(), String> {
    let url = format!(
        "{}/bot{}/logOut",
        cloud_api_url.trim_end_matches('/'),
        real_token
    );
    let resp = http_client
        .post(&url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| {
            format!(
                "Cloud logOut request failed: {}",
                redact_tokens(&e.to_string(), &[real_token.to_string()])
            )
        })?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let redacted = redact_tokens(&text, &[real_token.to_string()]);
    if let Ok(parsed) = serde_json::from_str::<TgApiEnvelope<serde_json::Value>>(&redacted) {
        if status.is_success() && parsed.ok {
            return Ok(());
        }
        return Err(parsed
            .description
            .unwrap_or_else(|| format!("Cloud logOut returned HTTP {status}")));
    }

    if status.is_success() {
        Ok(())
    } else {
        Err(format!("Cloud logOut returned HTTP {status}: {redacted}"))
    }
}

pub fn is_valid_tg_token_format(token: &str) -> bool {
    let Some((id_part, secret_part)) = token.split_once(':') else {
        return false;
    };
    !id_part.is_empty()
        && id_part.chars().all(|c| c.is_ascii_digit())
        && id_part.parse::<i64>().is_ok()
        && !secret_part.is_empty()
        && !secret_part.chars().any(char::is_whitespace)
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(s) = val.to_str() else {
            continue;
        };
        for pair in s.split(';') {
            let trimmed = pair.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

fn is_cookie_secure(state: &AdminState, headers: &HeaderMap) -> bool {
    match state.app.config.cookie_secure {
        CookieSecureMode::True => true,
        CookieSecureMode::False => false,
        CookieSecureMode::Auto => {
            if state.app.config.trust_proxy {
                if let Some(proto) = headers
                    .get("X-Forwarded-Proto")
                    .and_then(|v| v.to_str().ok())
                {
                    return proto.eq_ignore_ascii_case("https");
                }
            }
            state
                .app
                .config
                .public_base_url
                .to_lowercase()
                .starts_with("https://")
        }
    }
}

fn build_session_cookie(value: &str, max_age: i64, secure: bool) -> String {
    let mut c = format!(
        "{SESSION_COOKIE_NAME}={value}; HttpOnly; SameSite=Lax; Path=/admin; Max-Age={max_age}"
    );
    if secure {
        c.push_str("; Secure");
    }
    c
}

fn resolve_client_ip(headers: &HeaderMap, peer: Option<IpAddr>, trust_proxy: bool) -> String {
    extract_client_info(headers, peer, trust_proxy).ip
}

const MAX_TRACKED_LOGIN_IPS: usize = 4096;

async fn check_login_rate_limit(
    attempts: &Mutex<HashMap<String, VecDeque<Instant>>>,
    ip: &str,
    max_per_min: u32,
) -> bool {
    if max_per_min == 0 {
        return true;
    }
    let now = Instant::now();
    let window = Duration::from_secs(60);
    let mut map = attempts.lock().await;

    map.retain(|_, q| {
        while let Some(&front) = q.front() {
            if now.duration_since(front) > window {
                q.pop_front();
            } else {
                break;
            }
        }
        !q.is_empty()
    });

    if !map.contains_key(ip) && map.len() >= MAX_TRACKED_LOGIN_IPS {
        return false;
    }

    let queue = map.entry(ip.to_string()).or_default();
    if queue.len() >= max_per_min as usize {
        return false;
    }
    queue.push_back(now);
    true
}
