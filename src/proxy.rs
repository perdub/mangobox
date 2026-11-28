use std::net::SocketAddr;
use std::path::{Component, Path as StdPath, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use axum::body::{to_bytes, Body};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Extension, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::Router;
use bytes::Bytes;
use futures_util::stream;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::models::{
    now_iso, tg_error_response, AppState, BotRuntime, GetUpdatesParams, IngressMode, NewAuditLog,
    ObservedHostUpsert, StoreApi, UpdateTokenPatch, VirtualTokenRecord,
};
use crate::net_info::{extract_client_info, ResolvedClientNet};
use crate::policy::{self, PolicyEngine};
use crate::report::{spawn_security_alert, SecurityAlertEvent};

const MAX_UPDATE_CONTROL_BODY_BYTES: usize = 1_048_576;

#[derive(Clone)]
struct ProxyState {
    app: AppState,
    policy: Arc<PolicyEngine>,
}

/// Build the Bot API proxy and local file download router.
pub fn router(state: AppState) -> Router {
    let proxy_state = ProxyState {
        app: state,
        policy: Arc::new(PolicyEngine::new()),
    };

    Router::new()
        .route("/file/{bot_seg}/{*filepath}", get(handle_file_download))
        .route("/{bot_seg}/{method}", any(handle_bot_api))
        .layer(DefaultBodyLimit::disable())
        .with_state(proxy_state)
}

async fn handle_bot_api(
    State(state): State<ProxyState>,
    Path((bot_seg, method)): Path<(String, String)>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    req: Request,
) -> Response {
    let started = Instant::now();
    let peer_ip = connect_info.map(|Extension(ConnectInfo(addr))| addr.ip());
    let client_info = extract_client_info(req.headers(), peer_ip, state.app.config.trust_proxy);
    let quick_net = state.app.ip_enricher.resolve_quick(&client_info).await;

    state
        .app
        .metrics
        .requests_total
        .fetch_add(1, Ordering::Relaxed);

    let Some(vtoken) = bot_seg.strip_prefix("bot") else {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                None,
                None,
                method.clone(),
                StatusCode::NOT_FOUND,
                "denied",
                started,
                "Missing 'bot' prefix in path segment".to_string(),
                &quick_net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            None,
            None,
            method,
            String::new(),
            true,
        );
        return tg_error_response(StatusCode::NOT_FOUND, "Not Found", None);
    };

    if vtoken.is_empty() {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                None,
                None,
                method.clone(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                "Empty virtual token".to_string(),
                &quick_net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            None,
            None,
            method,
            String::new(),
            true,
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    }

    let Some((token, bot)) = lookup_token_cloned(&state.app, vtoken).await else {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                None,
                None,
                method.clone(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                "Unknown virtual token".to_string(),
                &quick_net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            None,
            None,
            method,
            String::new(),
            true,
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    };

    if !token.enabled || !bot.enabled {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                method.clone(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                "Bot or virtual token is disabled".to_string(),
                &quick_net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            Some(bot.id),
            Some(token.id),
            method,
            String::new(),
            true,
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    }

    let net = if token.allowed_asns.is_empty() {
        quick_net
    } else {
        state.app.ip_enricher.resolve_for_policy(&client_info).await
    };

    if let Err(reason) = policy::check_ip_allowed(&token, client_info.ip_addr)
        .and_then(|_| policy::check_asn_allowed(&token, net.asn))
    {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        state
            .app
            .metrics
            .security_blocks
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                method.clone(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                reason.clone(),
                &net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info.clone(),
            "api_client",
            Some(bot.id),
            Some(token.id),
            method.clone(),
            String::new(),
            true,
        );
        spawn_security_alert(
            state.app.clone(),
            SecurityAlertEvent::IpOrAsnBlocked {
                bot,
                token,
                method,
                reason: reason.clone(),
                net,
                user_agent: client_info.user_agent,
            },
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    }

    let query = req.uri().query().map(ToOwned::to_owned);
    let content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let content_length = req.headers().get(header::CONTENT_LENGTH).cloned();
    let http_method = req.method().clone();
    let has_body_headers =
        content_length.is_some() || req.headers().contains_key(header::TRANSFER_ENCODING);
    let mut buffered_body: Option<Bytes> = None;
    let mut body_opt = Some(req.into_body());

    if let Err(rejection) =
        policy::evaluate_method_policy(&state.app.config.hard_deny_methods, &token, &method)
    {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);

        let mut target_hint = query
            .as_deref()
            .and_then(extract_url_from_query)
            .unwrap_or_default();
        if target_hint.is_empty() && method.eq_ignore_ascii_case("setwebhook") {
            if let Some(req_body) = body_opt.take() {
                if let Ok(peek_bytes) = to_bytes(req_body, 16 * 1024).await {
                    let params = parse_params_as_json(
                        query.as_deref(),
                        content_type.as_deref(),
                        &peek_bytes,
                    )
                    .await;
                    target_hint = params
                        .get("url")
                        .and_then(|v| v.as_str())
                        .map(|s| redact_token(s.trim(), &bot.real_token))
                        .unwrap_or_default();
                }
            }
        }

        let mut detail = rejection.reason.clone();
        let mut auto_disabled = false;
        if token.auto_block_on_blacklist && rejection.is_blacklist_trigger() {
            let patch = UpdateTokenPatch {
                enabled: Some(false),
                ..Default::default()
            };
            if let Ok(Some(_)) = state.app.store.update_virtual_token(token.id, patch).await {
                auto_disabled = true;
                state
                    .app
                    .metrics
                    .security_blocks
                    .fetch_add(1, Ordering::Relaxed);
                state
                    .app
                    .metrics
                    .tokens_auto_blocked
                    .fetch_add(1, Ordering::Relaxed);
                detail = format!("{}; virtual token auto-disabled", rejection.reason);
            }
        }

        let (resp_status, resp_desc) = if auto_disabled {
            (
                StatusCode::UNAUTHORIZED,
                "Unauthorized: invalid token specified",
            )
        } else {
            (StatusCode::FORBIDDEN, "Forbidden")
        };

        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                method.clone(),
                resp_status,
                "denied",
                started,
                detail.clone(),
                &net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info.clone(),
            "api_client",
            Some(bot.id),
            Some(token.id),
            method.clone(),
            target_hint.clone(),
            true,
        );
        if auto_disabled {
            spawn_security_alert(
                state.app.clone(),
                SecurityAlertEvent::BlacklistTokenAutoBlocked {
                    bot,
                    token,
                    method,
                    target_detail: target_hint,
                    reason: rejection.reason,
                    net,
                    user_agent: client_info.user_agent,
                },
            );
        }
        return tg_error_response(resp_status, resp_desc, None);
    }

    if let Err(retry_after) = state.policy.check_rate_limit(&token).await {
        state
            .app
            .metrics
            .requests_rate_limited
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                method.clone(),
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                started,
                format!("Rate limit exceeded; retry_after={retry_after}s"),
                &net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            Some(bot.id),
            Some(token.id),
            method,
            String::new(),
            false,
        );
        return tg_error_response(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too Many Requests: retry after {retry_after}"),
            Some(retry_after),
        );
    }

    let max_multipart_bytes = state
        .app
        .config
        .chat_check_max_multipart_mb
        .max(1)
        .saturating_mul(1024 * 1024);

    if !token.allowed_chat_ids.is_empty() {
        // Check query string first so large (>10MB) uploads with ?chat_id=... stream unbuffered.
        if let Some(qid) = policy::extract_chat_id_from_query(query.as_deref()) {
            if let Err(reason) = policy::check_chat_id_allowed(&token, &method, Some(qid)) {
                state
                    .app
                    .metrics
                    .requests_denied
                    .fetch_add(1, Ordering::Relaxed);
                record_audit(
                    &state.app,
                    make_audit(
                        Some(bot.id),
                        Some(token.id),
                        method.clone(),
                        StatusCode::FORBIDDEN,
                        "denied",
                        started,
                        reason.clone(),
                        &net,
                    ),
                );
                state.app.ip_enricher.spawn_record_host(
                    Arc::clone(&state.app.store),
                    client_info,
                    "api_client",
                    Some(bot.id),
                    Some(token.id),
                    method,
                    String::new(),
                    true,
                );
                return tg_error_response(StatusCode::FORBIDDEN, "Forbidden", None);
            }
        } else if policy::method_requires_chat_id(&method) || has_body_headers {
            let req_body = body_opt.take().expect("body present");
            let bytes = match to_bytes(req_body, max_multipart_bytes).await {
                Ok(b) => b,
                Err(_) => {
                    state
                        .app
                        .metrics
                        .requests_denied
                        .fetch_add(1, Ordering::Relaxed);
                    record_audit(
                        &state.app,
                        make_audit(
                            Some(bot.id),
                            Some(token.id),
                            method.clone(),
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "denied",
                            started,
                            "Request body exceeds chat_id inspection limit".to_string(),
                            &net,
                        ),
                    );
                    return tg_error_response(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Request Entity Too Large",
                        None,
                    );
                }
            };

            let chat_id = policy::extract_chat_id(
                query.as_deref(),
                content_type.as_deref(),
                &bytes,
                max_multipart_bytes,
            )
            .await;

            if let Err(reason) = policy::check_chat_id_allowed(&token, &method, chat_id) {
                state
                    .app
                    .metrics
                    .requests_denied
                    .fetch_add(1, Ordering::Relaxed);
                record_audit(
                    &state.app,
                    make_audit(
                        Some(bot.id),
                        Some(token.id),
                        method.clone(),
                        StatusCode::FORBIDDEN,
                        "denied",
                        started,
                        reason.clone(),
                        &net,
                    ),
                );
                state.app.ip_enricher.spawn_record_host(
                    Arc::clone(&state.app.store),
                    client_info,
                    "api_client",
                    Some(bot.id),
                    Some(token.id),
                    method,
                    String::new(),
                    true,
                );
                return tg_error_response(StatusCode::FORBIDDEN, "Forbidden", None);
            }

            buffered_body = Some(bytes);
        } else if let Err(reason) = policy::check_chat_id_allowed(&token, &method, None) {
            state
                .app
                .metrics
                .requests_denied
                .fetch_add(1, Ordering::Relaxed);
            record_audit(
                &state.app,
                make_audit(
                    Some(bot.id),
                    Some(token.id),
                    method.clone(),
                    StatusCode::FORBIDDEN,
                    "denied",
                    started,
                    reason.clone(),
                    &net,
                ),
            );
            state.app.ip_enricher.spawn_record_host(
                Arc::clone(&state.app.store),
                client_info,
                "api_client",
                Some(bot.id),
                Some(token.id),
                method,
                String::new(),
                true,
            );
            return tg_error_response(StatusCode::FORBIDDEN, "Forbidden", None);
        }
    }

    let method_lower = method.to_ascii_lowercase();
    if bot.ingress_mode != IngressMode::Passthrough
        && matches!(
            method_lower.as_str(),
            "getupdates" | "setwebhook" | "deletewebhook" | "getwebhookinfo"
        )
    {
        if !token.allow_updates {
            state
                .app
                .metrics
                .requests_denied
                .fetch_add(1, Ordering::Relaxed);

            let mut target_hint = query
                .as_deref()
                .and_then(extract_url_from_query)
                .unwrap_or_default();
            if target_hint.is_empty() && method_lower == "setwebhook" {
                if let Some(bytes) = buffered_body.as_ref() {
                    let params =
                        parse_params_as_json(query.as_deref(), content_type.as_deref(), bytes)
                            .await;
                    target_hint = params
                        .get("url")
                        .and_then(|v| v.as_str())
                        .map(|s| redact_token(s.trim(), &bot.real_token))
                        .unwrap_or_default();
                } else if let Some(req_body) = body_opt.take() {
                    if let Ok(peek_bytes) = to_bytes(req_body, 16 * 1024).await {
                        let params = parse_params_as_json(
                            query.as_deref(),
                            content_type.as_deref(),
                            &peek_bytes,
                        )
                        .await;
                        target_hint = params
                            .get("url")
                            .and_then(|v| v.as_str())
                            .map(|s| redact_token(s.trim(), &bot.real_token))
                            .unwrap_or_default();
                    }
                }
            }

            let mut detail = "Virtual token is not permitted to receive updates".to_string();
            let mut auto_disabled = false;
            if token.auto_block_on_blacklist
                && matches!(
                    method_lower.as_str(),
                    "setwebhook" | "deletewebhook" | "getwebhookinfo"
                )
            {
                let patch = UpdateTokenPatch {
                    enabled: Some(false),
                    ..Default::default()
                };
                if let Ok(Some(_)) = state.app.store.update_virtual_token(token.id, patch).await {
                    auto_disabled = true;
                    state
                        .app
                        .metrics
                        .security_blocks
                        .fetch_add(1, Ordering::Relaxed);
                    state
                        .app
                        .metrics
                        .tokens_auto_blocked
                        .fetch_add(1, Ordering::Relaxed);
                    detail = "Unauthorized webhook control attempt; virtual token auto-disabled"
                        .to_string();
                }
            }

            let (resp_status, resp_desc) = if auto_disabled {
                (
                    StatusCode::UNAUTHORIZED,
                    "Unauthorized: invalid token specified",
                )
            } else {
                (StatusCode::FORBIDDEN, "Forbidden")
            };

            record_audit(
                &state.app,
                make_audit(
                    Some(bot.id),
                    Some(token.id),
                    method.clone(),
                    resp_status,
                    "denied",
                    started,
                    detail.clone(),
                    &net,
                ),
            );
            state.app.ip_enricher.spawn_record_host(
                Arc::clone(&state.app.store),
                client_info.clone(),
                "api_client",
                Some(bot.id),
                Some(token.id),
                method.clone(),
                target_hint.clone(),
                true,
            );
            if auto_disabled {
                spawn_security_alert(
                    state.app.clone(),
                    SecurityAlertEvent::BlacklistTokenAutoBlocked {
                        bot,
                        token,
                        method,
                        target_detail: target_hint,
                        reason: detail.clone(),
                        net,
                        user_agent: client_info.user_agent,
                    },
                );
            }
            return tg_error_response(resp_status, resp_desc, None);
        }

        let body_bytes = match buffered_body.take() {
            Some(b) => b,
            None => {
                let req_body = body_opt.take().expect("body present");
                match to_bytes(req_body, MAX_UPDATE_CONTROL_BODY_BYTES).await {
                    Ok(b) => b,
                    Err(_) => {
                        state
                            .app
                            .metrics
                            .requests_denied
                            .fetch_add(1, Ordering::Relaxed);
                        return tg_error_response(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "Request Entity Too Large",
                            None,
                        );
                    }
                }
            }
        };

        let params_json =
            parse_params_as_json(query.as_deref(), content_type.as_deref(), &body_bytes).await;
        let webhook_host = params_json
            .get("url")
            .and_then(|v| v.as_str())
            .and_then(|u| url::Url::parse(u).ok())
            .and_then(|p| p.host_str().map(ToOwned::to_owned));

        let resp = match method_lower.as_str() {
            "setwebhook" => {
                state
                    .app
                    .update_router
                    .handle_set_webhook(&token, params_json)
                    .await
            }
            "deletewebhook" => {
                state
                    .app
                    .update_router
                    .handle_delete_webhook(&token, params_json)
                    .await
            }
            "getwebhookinfo" => {
                state
                    .app
                    .update_router
                    .handle_get_webhook_info(&token)
                    .await
            }
            "getupdates" => {
                let params = parse_get_updates_params(&params_json);
                state
                    .app
                    .update_router
                    .handle_get_updates(&token, params)
                    .await
            }
            _ => unreachable!(),
        };

        state
            .app
            .metrics
            .requests_allowed
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                method.clone(),
                resp.status(),
                "allowed",
                started,
                "Intercepted by update router".to_string(),
                &net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            Some(bot.id),
            Some(token.id),
            method,
            webhook_host.clone().unwrap_or_default(),
            false,
        );
        if method_lower == "setwebhook" && resp.status().is_success() {
            if let Some(host) = webhook_host {
                let store_c = Arc::clone(&state.app.store);
                tokio::spawn(async move {
                    let _ = store_c
                        .upsert_observed_host(ObservedHostUpsert {
                            ip: host.clone(),
                            hostname: host.clone(),
                            asn: None,
                            as_name: String::new(),
                            country: String::new(),
                            role: "webhook_target".to_string(),
                            bot_id: Some(bot.id),
                            virtual_token_id: Some(token.id),
                            method: "setWebhook".to_string(),
                            target: host,
                            blocked: false,
                            seen_at: now_iso(),
                        })
                        .await;
                });
            }
        }
        spawn_touch_last_used(Arc::clone(&state.app.store), token.id);
        return resp;
    }

    // Forward to upstream Bot API server.
    let upstream_url = match query.as_deref() {
        Some(q) if !q.is_empty() => format!(
            "{}/bot{}/{}?{}",
            state.app.config.upstream_url.trim_end_matches('/'),
            bot.real_token,
            method,
            q
        ),
        _ => format!(
            "{}/bot{}/{}",
            state.app.config.upstream_url.trim_end_matches('/'),
            bot.real_token,
            method
        ),
    };

    let req_method = reqwest::Method::from_bytes(http_method.as_str().as_bytes())
        .unwrap_or(reqwest::Method::POST);
    let mut req_builder = state
        .app
        .http_client
        .request(req_method.clone(), &upstream_url);

    if let Some(ct) = content_type.as_deref() {
        req_builder = req_builder.header(reqwest::header::CONTENT_TYPE, ct);
    }

    if let Some(bytes) = buffered_body {
        if !bytes.is_empty() || (req_method != Method::GET && req_method != Method::HEAD) {
            req_builder = req_builder.body(bytes);
        }
    } else if let Some(req_body) = body_opt {
        if (req_method != Method::GET && req_method != Method::HEAD) || has_body_headers {
            if let Some(cl) = content_length {
                req_builder = req_builder.header(reqwest::header::CONTENT_LENGTH, cl);
            }
            let stream = req_body.into_data_stream();
            req_builder = req_builder.body(reqwest::Body::wrap_stream(stream));
        }
    }

    let upstream_resp = match req_builder.send().await {
        Ok(r) => r,
        Err(err) => {
            state
                .app
                .metrics
                .upstream_errors
                .fetch_add(1, Ordering::Relaxed);
            let safe_err = redact_token(&err.to_string(), &bot.real_token);
            record_audit(
                &state.app,
                make_audit(
                    Some(bot.id),
                    Some(token.id),
                    method.clone(),
                    StatusCode::BAD_GATEWAY,
                    "upstream_error",
                    started,
                    safe_err.clone(),
                    &net,
                ),
            );
            state.app.ip_enricher.spawn_record_host(
                Arc::clone(&state.app.store),
                client_info,
                "api_client",
                Some(bot.id),
                Some(token.id),
                method,
                String::new(),
                false,
            );
            return tg_error_response(
                StatusCode::BAD_GATEWAY,
                format!("Bad Gateway: {safe_err}"),
                None,
            );
        }
    };

    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);

    if method.eq_ignore_ascii_case("getfile") && status == StatusCode::OK {
        let bytes = match upstream_resp.bytes().await {
            Ok(b) => b,
            Err(err) => {
                state
                    .app
                    .metrics
                    .upstream_errors
                    .fetch_add(1, Ordering::Relaxed);
                let safe_err = redact_token(&err.to_string(), &bot.real_token);
                record_audit(
                    &state.app,
                    make_audit(
                        Some(bot.id),
                        Some(token.id),
                        method.clone(),
                        StatusCode::BAD_GATEWAY,
                        "upstream_error",
                        started,
                        safe_err.clone(),
                        &net,
                    ),
                );
                return tg_error_response(
                    StatusCode::BAD_GATEWAY,
                    format!("Bad Gateway: {safe_err}"),
                    None,
                );
            }
        };

        let rewritten = rewrite_get_file_json(&bytes, &bot.real_token);
        state
            .app
            .metrics
            .requests_allowed
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                method.clone(),
                status,
                "allowed",
                started,
                "Proxied getFile".to_string(),
                &net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info,
            "api_client",
            Some(bot.id),
            Some(token.id),
            method,
            String::new(),
            false,
        );
        spawn_touch_last_used(Arc::clone(&state.app.store), token.id);

        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            rewritten,
        )
            .into_response();
    }

    let mut resp_headers = HeaderMap::new();
    if let Some(ct) = upstream_resp.headers().get(reqwest::header::CONTENT_TYPE) {
        if let Ok(val) = HeaderValue::from_bytes(ct.as_bytes()) {
            resp_headers.insert(header::CONTENT_TYPE, val);
        }
    }
    if let Some(cl) = upstream_resp.headers().get(reqwest::header::CONTENT_LENGTH) {
        if let Ok(val) = HeaderValue::from_bytes(cl.as_bytes()) {
            resp_headers.insert(header::CONTENT_LENGTH, val);
        }
    }

    state
        .app
        .metrics
        .requests_allowed
        .fetch_add(1, Ordering::Relaxed);
    record_audit(
        &state.app,
        make_audit(
            Some(bot.id),
            Some(token.id),
            method.clone(),
            status,
            "allowed",
            started,
            "Proxied to upstream".to_string(),
            &net,
        ),
    );
    state.app.ip_enricher.spawn_record_host(
        Arc::clone(&state.app.store),
        client_info,
        "api_client",
        Some(bot.id),
        Some(token.id),
        method,
        String::new(),
        false,
    );
    spawn_touch_last_used(Arc::clone(&state.app.store), token.id);

    let stream = upstream_resp.bytes_stream();
    let body = Body::from_stream(stream);
    (status, resp_headers, body).into_response()
}

async fn handle_file_download(
    State(state): State<ProxyState>,
    Path((bot_seg, filepath)): Path<(String, String)>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    req: Request,
) -> Response {
    let started = Instant::now();
    let peer_ip = connect_info.map(|Extension(ConnectInfo(addr))| addr.ip());
    let client_info = extract_client_info(req.headers(), peer_ip, state.app.config.trust_proxy);
    let quick_net = state.app.ip_enricher.resolve_quick(&client_info).await;

    state
        .app
        .metrics
        .requests_total
        .fetch_add(1, Ordering::Relaxed);

    let Some(vtoken) = bot_seg.strip_prefix("bot") else {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                None,
                None,
                "file_download".to_string(),
                StatusCode::NOT_FOUND,
                "denied",
                started,
                "Missing 'bot' prefix in file path".to_string(),
                &quick_net,
            ),
        );
        return tg_error_response(StatusCode::NOT_FOUND, "Not Found", None);
    };

    if vtoken.is_empty() {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    }

    let Some((token, bot)) = lookup_token_cloned(&state.app, vtoken).await else {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                None,
                None,
                "file_download".to_string(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                "Unknown virtual token for file download".to_string(),
                &quick_net,
            ),
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    };

    if !token.enabled || !bot.enabled {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                "file_download".to_string(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                "Bot or virtual token is disabled".to_string(),
                &quick_net,
            ),
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    }

    let net = if token.allowed_asns.is_empty() {
        quick_net
    } else {
        state.app.ip_enricher.resolve_for_policy(&client_info).await
    };

    if let Err(reason) = policy::check_ip_allowed(&token, client_info.ip_addr)
        .and_then(|_| policy::check_asn_allowed(&token, net.asn))
    {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        state
            .app
            .metrics
            .security_blocks
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                "file_download".to_string(),
                StatusCode::UNAUTHORIZED,
                "denied",
                started,
                reason.clone(),
                &net,
            ),
        );
        state.app.ip_enricher.spawn_record_host(
            Arc::clone(&state.app.store),
            client_info.clone(),
            "api_client",
            Some(bot.id),
            Some(token.id),
            "file_download".to_string(),
            String::new(),
            true,
        );
        spawn_security_alert(
            state.app.clone(),
            SecurityAlertEvent::IpOrAsnBlocked {
                bot,
                token,
                method: "file_download".to_string(),
                reason: reason.clone(),
                net,
                user_agent: client_info.user_agent,
            },
        );
        return tg_error_response(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: invalid token specified",
            None,
        );
    }

    if !token.allow_file_download {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                "file_download".to_string(),
                StatusCode::FORBIDDEN,
                "denied",
                started,
                "File download is disabled for this token".to_string(),
                &net,
            ),
        );
        return tg_error_response(StatusCode::FORBIDDEN, "Forbidden", None);
    }

    if let Err(retry_after) = state.policy.check_rate_limit(&token).await {
        state
            .app
            .metrics
            .requests_rate_limited
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                "file_download".to_string(),
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                started,
                format!("Rate limit exceeded; retry_after={retry_after}s"),
                &net,
            ),
        );
        return tg_error_response(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too Many Requests: retry after {retry_after}"),
            Some(retry_after),
        );
    }

    // Check both raw URI path (catches %2e%2e before Axum segment decoding) and decoded filepath.
    let raw_uri_path = req.uri().path();
    let raw_rel = raw_uri_path
        .strip_prefix("/file/")
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, fp)| fp)
        .unwrap_or(filepath.as_str());

    let rel_path = match (
        validate_safe_rel_path(raw_rel),
        validate_safe_rel_path(&filepath),
    ) {
        (Ok(_), Ok(clean)) => clean,
        (Err(reason), _) | (_, Err(reason)) => {
            state
                .app
                .metrics
                .requests_denied
                .fetch_add(1, Ordering::Relaxed);
            record_audit(
                &state.app,
                make_audit(
                    Some(bot.id),
                    Some(token.id),
                    "file_download".to_string(),
                    StatusCode::FORBIDDEN,
                    "denied",
                    started,
                    format!("Rejected unsafe file path: {reason}"),
                    &net,
                ),
            );
            return tg_error_response(StatusCode::FORBIDDEN, "Forbidden: invalid file path", None);
        }
    };

    let bot_dir = state.app.config.tg_data_dir.join(&bot.real_token);
    let target = bot_dir.join(&rel_path);

    let Ok(canon_bot_dir) = tokio::fs::canonicalize(&bot_dir).await else {
        return tg_error_response(StatusCode::NOT_FOUND, "File not found", None);
    };
    let Ok(canon_file) = tokio::fs::canonicalize(&target).await else {
        return tg_error_response(StatusCode::NOT_FOUND, "File not found", None);
    };

    if !canon_file.starts_with(&canon_bot_dir) {
        state
            .app
            .metrics
            .requests_denied
            .fetch_add(1, Ordering::Relaxed);
        record_audit(
            &state.app,
            make_audit(
                Some(bot.id),
                Some(token.id),
                "file_download".to_string(),
                StatusCode::FORBIDDEN,
                "denied",
                started,
                "Canonical path escapes bot directory".to_string(),
                &net,
            ),
        );
        return tg_error_response(StatusCode::FORBIDDEN, "Forbidden: invalid file path", None);
    }

    let Ok(meta) = tokio::fs::metadata(&canon_file).await else {
        return tg_error_response(StatusCode::NOT_FOUND, "File not found", None);
    };
    if !meta.is_file() {
        return tg_error_response(StatusCode::NOT_FOUND, "File not found", None);
    }

    let resp = match ServeFile::new(&canon_file).oneshot(req).await {
        Ok(res) => res.map(Body::new),
        Err(_) => {
            return tg_error_response(StatusCode::INTERNAL_SERVER_ERROR, "File read error", None)
        }
    };

    state
        .app
        .metrics
        .requests_allowed
        .fetch_add(1, Ordering::Relaxed);
    state
        .app
        .metrics
        .file_downloads_total
        .fetch_add(1, Ordering::Relaxed);
    record_audit(
        &state.app,
        make_audit(
            Some(bot.id),
            Some(token.id),
            "file_download".to_string(),
            resp.status(),
            "allowed",
            started,
            format!("Downloaded {}", rel_path.display()),
            &net,
        ),
    );
    state.app.ip_enricher.spawn_record_host(
        Arc::clone(&state.app.store),
        client_info,
        "api_client",
        Some(bot.id),
        Some(token.id),
        "file_download".to_string(),
        rel_path.display().to_string(),
        false,
    );
    spawn_touch_last_used(Arc::clone(&state.app.store), token.id);

    resp
}

/// Validate that a relative file path contains only safe normal components without traversal.
pub fn validate_safe_rel_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() {
        return Err("empty path".to_string());
    }

    let decoded = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .map_err(|_| "invalid UTF-8 in path".to_string())?;

    for candidate in [raw, decoded.as_ref()] {
        if candidate.is_empty()
            || candidate.contains('\0')
            || candidate.contains('\\')
            || candidate.starts_with('/')
        {
            return Err("invalid characters or leading slash".to_string());
        }
        for seg in candidate.split('/') {
            if seg.is_empty() || seg == "." || seg == ".." {
                return Err("path traversal or empty segment".to_string());
            }
        }
    }

    let mut clean = PathBuf::new();
    for comp in StdPath::new(decoded.as_ref()).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            _ => return Err("non-normal path component".to_string()),
        }
    }

    if clean.as_os_str().is_empty() {
        return Err("empty normalized path".to_string());
    }

    Ok(clean)
}

/// Rewrite `getFile` JSON so `result.file_path` strips the real bot token prefix
/// and no occurrence of `real_token` remains in the serialized response.
pub fn rewrite_get_file_json(body: &[u8], real_token: &str) -> Vec<u8> {
    if let Ok(mut val) = serde_json::from_slice::<serde_json::Value>(body) {
        if let Some(fp_val) = val
            .get_mut("result")
            .and_then(|r| r.as_object_mut())
            .and_then(|obj| obj.get_mut("file_path"))
        {
            if let Some(fp) = fp_val.as_str() {
                let rewritten = strip_token_from_file_path(fp, real_token);
                *fp_val = serde_json::Value::String(rewritten);
            }
        }
        if let Ok(serialized) = serde_json::to_string(&val) {
            return redact_token(&serialized, real_token).into_bytes();
        }
    }

    let text = String::from_utf8_lossy(body);
    redact_token(&text, real_token).into_bytes()
}

fn strip_token_from_file_path(file_path: &str, real_token: &str) -> String {
    if real_token.is_empty() {
        return file_path.to_string();
    }

    let slash_needle = format!("/{real_token}/");
    if let Some(pos) = file_path.find(&slash_needle) {
        return file_path[pos + slash_needle.len()..].to_string();
    }

    let prefix_needle = format!("{real_token}/");
    if let Some(rest) = file_path.strip_prefix(&prefix_needle) {
        return rest.to_string();
    }

    redact_token(file_path, real_token)
}

fn redact_token(input: &str, real_token: &str) -> String {
    if real_token.is_empty() {
        input.to_string()
    } else {
        input.replace(real_token, "[REDACTED]")
    }
}

async fn lookup_token_cloned(
    app: &AppState,
    raw_vtoken: &str,
) -> Option<(VirtualTokenRecord, BotRuntime)> {
    let cache = app.store.cache().read().await;
    cache
        .lookup_token_by_raw(raw_vtoken)
        .map(|(t, b)| (t.clone(), b.clone()))
}

fn record_audit(app: &AppState, entry: NewAuditLog) {
    if app.audit_tx.try_send(entry).is_err() {
        app.metrics.audit_dropped.fetch_add(1, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
fn make_audit(
    bot_id: Option<i64>,
    virtual_token_id: Option<i64>,
    method: String,
    status_code: StatusCode,
    decision: &str,
    started: Instant,
    detail: String,
    net: &ResolvedClientNet,
) -> NewAuditLog {
    NewAuditLog {
        bot_id,
        virtual_token_id,
        method,
        status_code: status_code.as_u16(),
        decision: decision.to_string(),
        duration_ms: elapsed_ms(started),
        detail,
        client_ip: net.ip.clone(),
        client_host: net.hostname.clone(),
        client_asn: net.asn,
        client_as_name: net.as_name.clone(),
        client_country: net.country.clone(),
        direction: "outbound".to_string(),
    }
}

fn extract_url_from_query(query: &str) -> Option<String> {
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == "url")
        .map(|(_, v)| v.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn spawn_touch_last_used(store: Arc<dyn StoreApi>, token_id: i64) {
    tokio::spawn(async move {
        let _ = store.touch_token_last_used(token_id).await;
    });
}

fn elapsed_ms(started: Instant) -> i64 {
    started.elapsed().as_millis().min(i64::MAX as u128) as i64
}

async fn parse_params_as_json(
    query: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
) -> serde_json::Value {
    let mut map = serde_json::Map::new();

    if let Some(q) = query {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            map.insert(k.into_owned(), parse_param_scalar(&v));
        }
    }

    if !body.is_empty() {
        let mime = content_type
            .and_then(|ct| ct.split(';').next())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        if mime == "application/json"
            || (mime.is_empty() && body.trim_ascii_start().starts_with(b"{"))
        {
            if let Ok(serde_json::Value::Object(obj)) =
                serde_json::from_slice::<serde_json::Value>(body)
            {
                for (k, v) in obj {
                    map.insert(k, v);
                }
            }
        } else if mime == "application/x-www-form-urlencoded" || mime.is_empty() {
            for (k, v) in url::form_urlencoded::parse(body) {
                map.insert(k.into_owned(), parse_param_scalar(&v));
            }
        } else if mime == "multipart/form-data" {
            if let Some(ct) = content_type {
                if let Ok(boundary) = multer::parse_boundary(ct) {
                    let owned = Bytes::copy_from_slice(body);
                    let body_stream =
                        stream::once(async move { Ok::<_, std::convert::Infallible>(owned) });
                    let mut multipart = multer::Multipart::new(body_stream, boundary);
                    while let Ok(Some(field)) = multipart.next_field().await {
                        if let Some(name) = field.name().map(ToOwned::to_owned) {
                            if let Ok(text) = field.text().await {
                                map.insert(name, parse_param_scalar(&text));
                            }
                        }
                    }
                }
            }
        }
    }

    serde_json::Value::Object(map)
}

fn parse_param_scalar(raw: &str) -> serde_json::Value {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            return v;
        }
    }
    if trimmed == "true" {
        return serde_json::Value::Bool(true);
    }
    if trimmed == "false" {
        return serde_json::Value::Bool(false);
    }
    if let Ok(n) = trimmed.parse::<i64>() {
        return serde_json::Value::Number(n.into());
    }
    serde_json::Value::String(raw.to_string())
}

fn parse_get_updates_params(val: &serde_json::Value) -> GetUpdatesParams {
    let mut params = GetUpdatesParams::default();

    if let Some(offset) = val.get("offset").and_then(json_as_i64) {
        params.offset = Some(offset);
    }
    if let Some(limit) = val.get("limit").and_then(json_as_u64) {
        params.limit = limit as usize;
    }
    if let Some(timeout) = val.get("timeout").and_then(json_as_u64) {
        params.timeout = timeout;
    }
    if let Some(allowed) = val.get("allowed_updates") {
        match allowed {
            serde_json::Value::Array(arr) => {
                params.allowed_updates = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect();
            }
            serde_json::Value::String(s) => {
                if let Ok(parsed) = serde_json::from_str::<Vec<String>>(s) {
                    params.allowed_updates = parsed;
                }
            }
            _ => {}
        }
    }

    params
}

fn json_as_i64(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn json_as_u64(v: &serde_json::Value) -> Option<u64> {
    match v {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rewrite_get_file_json_strips_token_and_never_leaks() {
        let real_token = "123456:ABCdefGHIjklMNO";

        // Local Bot API absolute path containing /<real_token>/
        let input = serde_json::json!({
            "ok": true,
            "result": {
                "file_id": "FILE1",
                "file_unique_id": "UNIQ1",
                "file_size": 1024,
                "file_path": format!("/data/tg-api/{real_token}/documents/report.pdf")
            }
        });
        let out = rewrite_get_file_json(input.to_string().as_bytes(), real_token);
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["result"]["file_path"], "documents/report.pdf");
        assert!(!String::from_utf8_lossy(&out).contains(real_token));

        // Relative path starting with <real_token>/
        let input2 = serde_json::json!({
            "ok": true,
            "result": {
                "file_path": format!("{real_token}/photos/img.jpg")
            }
        });
        let out2 = rewrite_get_file_json(input2.to_string().as_bytes(), real_token);
        let parsed2: serde_json::Value = serde_json::from_slice(&out2).unwrap();
        assert_eq!(parsed2["result"]["file_path"], "photos/img.jpg");
        assert!(!String::from_utf8_lossy(&out2).contains(real_token));

        // Token appearing anywhere else in response is also redacted
        let input3 = serde_json::json!({
            "ok": true,
            "description": format!("token {real_token} leaked"),
            "result": {
                "file_path": "voice/msg.ogg"
            }
        });
        let out3 = rewrite_get_file_json(input3.to_string().as_bytes(), real_token);
        let out3_str = String::from_utf8(out3).unwrap();
        assert!(!out3_str.contains(real_token));
        assert!(out3_str.contains("[REDACTED]"));
    }

    #[test]
    fn test_validate_safe_rel_path_rejects_traversal() {
        assert_eq!(
            validate_safe_rel_path("documents/file_0.pdf").unwrap(),
            PathBuf::from("documents/file_0.pdf")
        );
        assert_eq!(
            validate_safe_rel_path("photos/sub%20dir/pic.png").unwrap(),
            PathBuf::from("photos/sub dir/pic.png")
        );

        for bad in [
            "",
            "../secret.txt",
            "documents/../../etc/passwd",
            "%2e%2e/etc/passwd",
            "documents/%2e%2e/secret",
            "./file.txt",
            "documents/./file.txt",
            "/etc/passwd",
            "documents\\file.txt",
            "documents/%5cfile.txt",
            "documents//file.txt",
            "documents/file.txt\0.jpg",
            "documents/file%00.jpg",
        ] {
            assert!(
                validate_safe_rel_path(bad).is_err(),
                "expected '{bad}' to be rejected"
            );
        }
    }
}
