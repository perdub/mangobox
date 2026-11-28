use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::Router;
use chrono::Utc;
use tokio::net::TcpListener;
use tokio::sync::{watch, Mutex, Notify, RwLock};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use mangobox::admin::{admin_router, fetch_get_me, health_router, is_valid_tg_token_format};
use mangobox::backup;
use mangobox::config::{AppConfig, LogFormat};
use mangobox::crypto::{generate_random_secret, hash_password, MasterCipher};
use mangobox::ingress::{ingress_router, UpdateRouter};
use mangobox::janitor;
use mangobox::metrics::metrics_router;
use mangobox::models::{
    AppState, CreateBotInput, Metrics, StoreApi, SupervisorStatus, UpdateRouterApi,
    UpdateTelegramBackupRequest, UpdateTelegramSecurityRequest,
};
use mangobox::net_info::IpEnricher;
use mangobox::proxy;
use mangobox::report;
use mangobox::store::SqliteStore;
use mangobox::supervisor;

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        let code = run_healthcheck().await;
        std::process::exit(code);
    }

    let config = Arc::new(AppConfig::from_env()?);
    init_tracing(&config);

    tokio::fs::create_dir_all(&config.data_dir).await?;
    tokio::fs::create_dir_all(&config.tg_data_dir).await?;
    tokio::fs::create_dir_all(&config.temp_dir).await?;

    let cipher = Arc::new(MasterCipher::load_or_init(&config)?);
    let sqlite_store = Arc::new(SqliteStore::connect(&config, cipher).await?);
    let store: Arc<dyn StoreApi> = sqlite_store.clone();

    ensure_admin_user(&config, store.as_ref()).await?;

    let http_client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .context("Failed to build HTTP client")?;

    let metrics = Arc::new(Metrics::default());
    let audit_tx = sqlite_store.spawn_audit_worker(config.audit_max_rows, metrics.clone());

    let supervisor_status = Arc::new(RwLock::new(SupervisorStatus {
        enabled: !config.disable_supervisor,
        running: false,
        restarts: 0,
        last_error: None,
        started_at: None,
        pid: None,
    }));

    let update_router_impl = UpdateRouter::new(
        config.clone(),
        store.clone(),
        http_client.clone(),
        metrics.clone(),
    );
    let update_router: Arc<dyn UpdateRouterApi> = update_router_impl.clone();

    let backup_notify = Arc::new(Notify::new());
    let report_notify = Arc::new(Notify::new());
    let ip_enricher = Arc::new(IpEnricher::new(
        http_client.clone(),
        config.asn_lookup_enabled,
        config.asn_lookup_url.clone(),
    ));

    let state = AppState {
        config: config.clone(),
        store: store.clone(),
        update_router: update_router.clone(),
        http_client: http_client.clone(),
        metrics,
        supervisor_status: supervisor_status.clone(),
        audit_tx,
        backup_notify: backup_notify.clone(),
        report_notify: report_notify.clone(),
        ip_enricher,
        alert_cooldowns: Arc::new(Mutex::new(HashMap::new())),
        started_at: Utc::now(),
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    supervisor::spawn(
        config.clone(),
        store.clone(),
        supervisor_status,
        shutdown_rx.clone(),
    );
    janitor::spawn(config.clone(), shutdown_rx.clone());

    if !config.disable_supervisor {
        wait_for_upstream_ready(&config.upstream_url, Duration::from_secs(15), &shutdown_rx).await;
    }

    bootstrap_bots(&config, store.as_ref(), &http_client).await;
    sync_telegram_backup_from_env(&config, store.as_ref()).await;
    sync_telegram_security_from_env(&config, store.as_ref()).await;
    backup::spawn_telegram_backup_scheduler(state.clone(), backup_notify, shutdown_rx.clone());
    report::spawn_daily_report_scheduler(state.clone(), shutdown_rx.clone());

    if let Err(err) = update_router.sync_all_bots().await {
        tracing::warn!(error = %err, "Initial bot ingress synchronization completed with warnings");
    }

    let mut server_handles = Vec::new();

    if let Some(ref admin_addr) = config.admin_listen_addr {
        let public_app = Router::new()
            .merge(health_router(state.clone()))
            .merge(ingress_router(state.clone()))
            .merge(proxy::router(state.clone()))
            .layer(TraceLayer::new_for_http());

        let admin_app = Router::new()
            .merge(health_router(state.clone()))
            .merge(metrics_router(state.clone()))
            .merge(admin_router(state.clone()))
            .layer(TraceLayer::new_for_http());

        let public_listener = TcpListener::bind(&config.listen_addr)
            .await
            .with_context(|| format!("Failed to bind listen addr {}", config.listen_addr))?;
        let admin_listener = TcpListener::bind(admin_addr)
            .await
            .with_context(|| format!("Failed to bind admin listen addr {admin_addr}"))?;

        tracing::info!(
            listen_addr = %config.listen_addr,
            admin_listen_addr = %admin_addr,
            "MangoBox listening on split public/admin ports"
        );

        let rx1 = shutdown_rx.clone();
        server_handles.push(tokio::spawn(async move {
            serve_listener(public_listener, public_app, rx1).await
        }));

        let rx2 = shutdown_rx.clone();
        server_handles.push(tokio::spawn(async move {
            serve_listener(admin_listener, admin_app, rx2).await
        }));
    } else {
        let app = Router::new()
            .merge(health_router(state.clone()))
            .merge(metrics_router(state.clone()))
            .merge(admin_router(state.clone()))
            .merge(ingress_router(state.clone()))
            .merge(proxy::router(state.clone()))
            .layer(TraceLayer::new_for_http());

        let listener = TcpListener::bind(&config.listen_addr)
            .await
            .with_context(|| format!("Failed to bind listen addr {}", config.listen_addr))?;

        tracing::info!(listen_addr = %config.listen_addr, "MangoBox listening");

        let rx1 = shutdown_rx.clone();
        server_handles.push(tokio::spawn(async move {
            serve_listener(listener, app, rx1).await
        }));
    }

    wait_for_shutdown_signal().await;
    tracing::info!("Shutdown signal received, stopping MangoBox...");
    let _ = shutdown_tx.send(true);
    update_router_impl.poller.stop_all();

    let grace = Duration::from_secs(config.shutdown_grace_secs.max(1));
    let _ = tokio::time::timeout(grace, async {
        for handle in server_handles {
            if let Err(err) = handle.await {
                tracing::warn!(error = %err, "Server task join error");
            }
        }
    })
    .await;

    tracing::info!("MangoBox stopped");
    Ok(())
}

async fn serve_listener(
    listener: TcpListener,
    app: Router,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<()> {
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        while !*shutdown_rx.borrow() {
            if shutdown_rx.changed().await.is_err() {
                break;
            }
        }
    })
    .await
    .context("HTTP server failed")
}

async fn ensure_admin_user(config: &AppConfig, store: &dyn StoreApi) -> Result<()> {
    if let Some(ref password) = config.admin_password {
        let hash = hash_password(password)?;
        store.upsert_admin_user(&config.admin_user, &hash).await?;
        tracing::info!(user = %config.admin_user, "Synchronized admin password from MANGOBOX_ADMIN_PASSWORD");
        return Ok(());
    }

    if store
        .get_admin_password_hash(&config.admin_user)
        .await?
        .is_none()
    {
        let generated = generate_random_secret(18);
        let hash = hash_password(&generated)?;
        store.upsert_admin_user(&config.admin_user, &hash).await?;
        tracing::warn!(
            user = %config.admin_user,
            password = %generated,
            "Generated initial admin credentials (save this password; it is logged only once)"
        );
    }

    Ok(())
}

async fn wait_for_upstream_ready(
    upstream_url: &str,
    timeout: Duration,
    shutdown_rx: &watch::Receiver<bool>,
) {
    let (host, port) = supervisor::parse_upstream_host_port(upstream_url);
    let addr = format!("{host}:{port}");
    let deadline = tokio::time::Instant::now() + timeout;

    loop {
        if *shutdown_rx.borrow() {
            return;
        }
        if tokio::net::TcpStream::connect(&addr).await.is_ok() {
            tracing::info!(addr = %addr, "Upstream telegram-bot-api TCP port is ready");
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            tracing::warn!(
                addr = %addr,
                "Timed out waiting for upstream telegram-bot-api TCP readiness; continuing startup"
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn bootstrap_bots(config: &AppConfig, store: &dyn StoreApi, http_client: &reqwest::Client) {
    for entry in &config.bootstrap_bots {
        let token = entry.token.trim();
        if !is_valid_tg_token_format(token) {
            tracing::warn!(name = %entry.name, "Skipping bootstrap bot with invalid token format");
            continue;
        }
        let Some(tg_bot_id) = token.split(':').next().and_then(|s| s.parse::<i64>().ok()) else {
            continue;
        };

        let already_exists = {
            let cache = store.cache().read().await;
            cache.bot_id_by_tg_id.contains_key(&tg_bot_id)
        };
        if already_exists {
            continue;
        }

        let username = match fetch_get_me(http_client, &config.upstream_url, token).await {
            Ok(me) => me.username,
            Err(_) => String::new(),
        };

        if let Err(err) = store
            .create_bot(CreateBotInput {
                tg_bot_id,
                name: entry.name.clone(),
                username,
                real_token: token.to_string(),
                ingress_mode: entry.ingress_mode,
                webhook_secret: generate_random_secret(24),
                enabled: true,
            })
            .await
        {
            tracing::warn!(name = %entry.name, error = %err, "Failed to bootstrap bot");
        } else {
            tracing::info!(name = %entry.name, tg_bot_id, "Bootstrapped bot from MANGOBOX_BOOTSTRAP_BOTS");
        }
    }
}

async fn sync_telegram_backup_from_env(config: &AppConfig, store: &dyn StoreApi) {
    let (Some(raw_bot_ref), Some(chat_id)) = (config.backup_tg_bot_id, config.backup_tg_chat_id)
    else {
        return;
    };

    let resolved_bot_id = {
        let cache = store.cache().read().await;
        if cache.bots_by_id.contains_key(&raw_bot_ref) {
            Some(raw_bot_ref)
        } else {
            cache.bot_id_by_tg_id.get(&raw_bot_ref).copied()
        }
    };

    let Some(bot_id) = resolved_bot_id else {
        tracing::warn!(
            backup_tg_bot_id = raw_bot_ref,
            "MANGOBOX_BACKUP_TG_BOT_ID did not match any bot by id or tg_bot_id; skipping ENV backup sync"
        );
        return;
    };

    let input = UpdateTelegramBackupRequest {
        enabled: config.backup_tg_enabled,
        bot_id: Some(bot_id),
        chat_id: Some(chat_id),
        message_thread_id: config.backup_tg_thread_id,
        interval_hours: config.backup_tg_interval_hours.max(1),
    };

    if let Err(err) = store.save_telegram_backup_config(input).await {
        tracing::warn!(error = %err, "Failed to sync MANGOBOX_BACKUP_TG_* settings to SQLite");
    } else {
        tracing::info!(
            enabled = config.backup_tg_enabled,
            bot_id,
            chat_id,
            interval_hours = config.backup_tg_interval_hours.max(1),
            "Synchronized Telegram SQLite backup settings from ENV"
        );
    }
}

async fn sync_telegram_security_from_env(config: &AppConfig, store: &dyn StoreApi) {
    let raw_bot_ref = config.report_tg_bot_id.or(config.backup_tg_bot_id);
    let chat_id = config.report_tg_chat_id.or(config.backup_tg_chat_id);
    let Some(chat_id) = chat_id else {
        return;
    };

    let resolved_bot_id = match raw_bot_ref {
        Some(ref_id) => {
            let cache = store.cache().read().await;
            if cache.bots_by_id.contains_key(&ref_id) {
                Some(ref_id)
            } else {
                cache.bot_id_by_tg_id.get(&ref_id).copied()
            }
        }
        None => None,
    };

    let thread_id = config.report_tg_thread_id.or(config.backup_tg_thread_id);
    let input = UpdateTelegramSecurityRequest {
        alerts_enabled: config.security_alerts_tg_enabled,
        daily_report_enabled: config.report_tg_enabled,
        bot_id: resolved_bot_id,
        chat_id: Some(chat_id),
        message_thread_id: thread_id,
        report_hour_utc: config.report_tg_hour_utc.min(23),
    };
    if let Err(err) = store.save_telegram_security_config(input).await {
        tracing::warn!(error = %err, "Failed to sync Telegram security/report settings from ENV");
    }
}

async fn run_healthcheck() -> i32 {
    let listen_addr = std::env::var("MANGOBOX_LISTEN_ADDR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "0.0.0.0:8080".to_string());
    let port = listen_addr
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(8080);

    let url = format!("http://127.0.0.1:{port}/healthz");
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(_) => return 1,
    };

    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => 0,
        _ => 1,
    }
}

fn init_tracing(config: &AppConfig) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&config.log_level));

    match config.log_format {
        LogFormat::Json => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .json()
                .init();
        }
        LogFormat::Pretty => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .pretty()
                .init();
        }
    }
}

async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
