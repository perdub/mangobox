use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::Utc;

use crate::models::AppState;

/// Build the Prometheus `/metrics` router.
pub fn metrics_router(state: AppState) -> Router {
    Router::new()
        .route("/metrics", get(handle_metrics))
        .with_state(state)
}

async fn handle_metrics(State(state): State<AppState>) -> Response {
    if !state.config.metrics_enabled {
        return (StatusCode::NOT_FOUND, "Metrics disabled").into_response();
    }

    let uptime = (Utc::now() - state.started_at).num_seconds().max(0);
    let sup = state.supervisor_status.read().await.clone();
    let (bots_count, tokens_count) = {
        let cache = state.store.cache().read().await;
        (cache.bots_by_id.len(), cache.tokens_by_id.len())
    };
    let m = &state.metrics;

    let mut out = String::with_capacity(1536);
    let _ = writeln!(
        out,
        "# HELP mangobox_uptime_seconds Gateway process uptime in seconds"
    );
    let _ = writeln!(out, "# TYPE mangobox_uptime_seconds gauge");
    let _ = writeln!(out, "mangobox_uptime_seconds {uptime}");

    let _ = writeln!(
        out,
        "# HELP mangobox_supervisor_running Whether telegram-bot-api child is running (1/0)"
    );
    let _ = writeln!(out, "# TYPE mangobox_supervisor_running gauge");
    let _ = writeln!(
        out,
        "mangobox_supervisor_running {}",
        if sup.running { 1 } else { 0 }
    );

    let _ = writeln!(
        out,
        "# HELP mangobox_supervisor_restarts_total Total supervisor restarts"
    );
    let _ = writeln!(out, "# TYPE mangobox_supervisor_restarts_total counter");
    let _ = writeln!(out, "mangobox_supervisor_restarts_total {}", sup.restarts);

    let _ = writeln!(out, "# HELP mangobox_bots_total Configured bots count");
    let _ = writeln!(out, "# TYPE mangobox_bots_total gauge");
    let _ = writeln!(out, "mangobox_bots_total {bots_count}");

    let _ = writeln!(
        out,
        "# HELP mangobox_virtual_tokens_total Configured virtual tokens count"
    );
    let _ = writeln!(out, "# TYPE mangobox_virtual_tokens_total gauge");
    let _ = writeln!(out, "mangobox_virtual_tokens_total {tokens_count}");

    let counters = [
        (
            "mangobox_requests_total",
            "Total proxy API requests",
            &m.requests_total,
        ),
        (
            "mangobox_requests_allowed_total",
            "Allowed proxy API requests",
            &m.requests_allowed,
        ),
        (
            "mangobox_requests_denied_total",
            "Denied proxy API requests",
            &m.requests_denied,
        ),
        (
            "mangobox_requests_rate_limited_total",
            "Rate limited proxy API requests",
            &m.requests_rate_limited,
        ),
        (
            "mangobox_upstream_errors_total",
            "Upstream transport errors",
            &m.upstream_errors,
        ),
        (
            "mangobox_updates_received_total",
            "Updates received from Telegram",
            &m.updates_received,
        ),
        (
            "mangobox_updates_dispatched_total",
            "Update deliveries dispatched to virtual tokens",
            &m.updates_dispatched,
        ),
        (
            "mangobox_webhook_deliveries_ok_total",
            "Successful virtual webhook deliveries",
            &m.webhook_deliveries_ok,
        ),
        (
            "mangobox_webhook_deliveries_err_total",
            "Failed virtual webhook deliveries",
            &m.webhook_deliveries_err,
        ),
        (
            "mangobox_file_downloads_total",
            "Total file downloads served",
            &m.file_downloads_total,
        ),
        (
            "mangobox_audit_dropped_total",
            "Dropped audit log entries",
            &m.audit_dropped,
        ),
        (
            "mangobox_security_blocks_total",
            "Blocked requests due to IP/ASN/blacklist security rules",
            &m.security_blocks,
        ),
        (
            "mangobox_tokens_auto_blocked_total",
            "Virtual tokens auto-disabled by blacklist triggers",
            &m.tokens_auto_blocked,
        ),
    ];

    for (name, help, atomic) in counters {
        let _ = writeln!(out, "# HELP {name} {help}");
        let _ = writeln!(out, "# TYPE {name} counter");
        let _ = writeln!(out, "{name} {}", atomic.load(Ordering::Relaxed));
    }

    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        out,
    )
        .into_response()
}
