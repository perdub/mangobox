use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::sync::{watch, RwLock};
use url::Url;

use crate::config::AppConfig;
use crate::models::{now_iso, StoreApi, SupervisorStatus};
use crate::redact::redact_with_cache;

const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 8081;
const BACKOFF_SECS: &[u64] = &[1, 2, 5, 30];
const HEALTHY_RUN_SECS: u64 = 60;
const GRACEFUL_STOP_TIMEOUT_SECS: u64 = 5;

/// Parse `(host, port)` from `upstream_url`, defaulting to `("127.0.0.1", 8081)` when absent.
pub fn parse_upstream_host_port(upstream_url: &str) -> (String, u16) {
    let trimmed = upstream_url.trim();
    if trimmed.is_empty() {
        return (DEFAULT_HOST.to_string(), DEFAULT_PORT);
    }

    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };

    match Url::parse(&candidate) {
        Ok(parsed) => {
            let host = parsed
                .host_str()
                .filter(|h| !h.is_empty())
                .unwrap_or(DEFAULT_HOST)
                .to_string();
            let port = parsed.port().unwrap_or(DEFAULT_PORT);
            (host, port)
        }
        Err(_) => (DEFAULT_HOST.to_string(), DEFAULT_PORT),
    }
}

/// Spawn the `telegram-bot-api` process supervisor task.
pub fn spawn(
    config: Arc<AppConfig>,
    store: Arc<dyn StoreApi>,
    status: Arc<RwLock<SupervisorStatus>>,
    mut shutdown: watch::Receiver<bool>,
) {
    if config.disable_supervisor {
        let updated = if let Ok(mut guard) = status.try_write() {
            guard.enabled = false;
            guard.running = false;
            guard.pid = None;
            true
        } else {
            false
        };
        if !updated {
            tokio::spawn(async move {
                let mut guard = status.write().await;
                guard.enabled = false;
                guard.running = false;
                guard.pid = None;
            });
        }
        return;
    }

    if let Ok(mut guard) = status.try_write() {
        guard.enabled = true;
    }

    tokio::spawn(async move {
        {
            let mut guard = status.write().await;
            guard.enabled = true;
        }

        let mut backoff_idx: usize = 0;

        loop {
            if *shutdown.borrow() {
                break;
            }

            if let Err(err) = ensure_dirs(&config).await {
                tracing::error!(error = %err, "Supervisor failed to prepare data/temp directories");
                let mut guard = status.write().await;
                guard.running = false;
                guard.pid = None;
                guard.restarts += 1;
                guard.last_error = Some(err.to_string());
                drop(guard);

                if wait_backoff(&mut backoff_idx, &mut shutdown).await {
                    break;
                }
                continue;
            }

            let (_host, port) = parse_upstream_host_port(&config.upstream_url);
            let mut cmd = build_command(&config, port);

            let spawned_at = Instant::now();
            let mut child = match cmd.spawn() {
                Ok(child) => child,
                Err(err) => {
                    tracing::error!(
                        bin = %config.tg_bin.display(),
                        error = %err,
                        "Failed to spawn telegram-bot-api"
                    );
                    let mut guard = status.write().await;
                    guard.running = false;
                    guard.pid = None;
                    guard.restarts += 1;
                    guard.last_error = Some(format!(
                        "Failed to spawn {}: {err}",
                        config.tg_bin.display()
                    ));
                    drop(guard);

                    if wait_backoff(&mut backoff_idx, &mut shutdown).await {
                        break;
                    }
                    continue;
                }
            };

            let child_pid = child.id();
            {
                let mut guard = status.write().await;
                guard.running = true;
                guard.pid = child_pid;
                guard.started_at = Some(now_iso());
                guard.last_error = None;
            }
            tracing::info!(pid = ?child_pid, port, "Started telegram-bot-api process");

            if let Some(stdout) = child.stdout.take() {
                tokio::spawn(stream_output(stdout, store.clone(), false));
            }
            if let Some(stderr) = child.stderr.take() {
                tokio::spawn(stream_output(stderr, store.clone(), true));
            }

            tokio::select! {
                wait_res = child.wait() => {
                    let msg = match wait_res {
                        Ok(exit) => format!("telegram-bot-api exited unexpectedly with status {exit}"),
                        Err(err) => format!("telegram-bot-api wait failed: {err}"),
                    };
                    tracing::warn!("{msg}");
                    let mut guard = status.write().await;
                    guard.running = false;
                    guard.pid = None;
                    guard.restarts += 1;
                    guard.last_error = Some(msg);
                    drop(guard);

                    if spawned_at.elapsed().as_secs() >= HEALTHY_RUN_SECS {
                        backoff_idx = 0;
                    }
                    if wait_backoff(&mut backoff_idx, &mut shutdown).await {
                        break;
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_ok() && !*shutdown.borrow() {
                        continue;
                    }
                    tracing::info!(pid = ?child_pid, "Shutting down telegram-bot-api process");
                    graceful_terminate(&mut child, child_pid).await;
                    let mut guard = status.write().await;
                    guard.running = false;
                    guard.pid = None;
                    break;
                }
            }
        }
    });
}

async fn ensure_dirs(config: &AppConfig) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&config.tg_data_dir).await?;
    tokio::fs::create_dir_all(&config.temp_dir).await?;
    Ok(())
}

fn build_command(config: &AppConfig, port: u16) -> Command {
    let mut cmd = Command::new(&config.tg_bin);
    cmd.arg("--local")
        .arg("--http-ip-address=127.0.0.1")
        .arg(format!("--http-port={port}"))
        .arg(format!("--dir={}", config.tg_data_dir.display()))
        .arg(format!("--temp-dir={}", config.temp_dir.display()));

    if let Some(api_id) = config.telegram_api_id {
        cmd.arg(format!("--api-id={api_id}"));
    }
    if let Some(ref api_hash) = config.telegram_api_hash {
        cmd.arg(format!("--api-hash={api_hash}"));
    }

    cmd.arg(format!("--verbosity={}", config.tg_verbosity))
        .arg(format!(
            "--max-webhook-connections={}",
            config.tg_max_webhook_connections
        ));

    for extra in config.tg_extra_args.split_whitespace() {
        cmd.arg(extra);
    }

    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd
}

async fn stream_output<R>(reader: R, store: Arc<dyn StoreApi>, is_stderr: bool)
where
    R: AsyncRead + Unpin,
{
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let redacted = {
            let cache = store.cache().read().await;
            redact_with_cache(&line, &cache)
        };
        if is_stderr {
            tracing::warn!(target: "telegram_bot_api", "{redacted}");
        } else {
            tracing::info!(target: "telegram_bot_api", "{redacted}");
        }
    }
}

async fn wait_backoff(backoff_idx: &mut usize, shutdown: &mut watch::Receiver<bool>) -> bool {
    let secs = BACKOFF_SECS[(*backoff_idx).min(BACKOFF_SECS.len() - 1)];
    if *backoff_idx + 1 < BACKOFF_SECS.len() {
        *backoff_idx += 1;
    }

    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(secs)) => false,
        res = shutdown.changed() => res.is_err() || *shutdown.borrow(),
    }
}

async fn graceful_terminate(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }

    #[cfg(not(unix))]
    let _ = pid;

    match tokio::time::timeout(
        Duration::from_secs(GRACEFUL_STOP_TIMEOUT_SECS),
        child.wait(),
    )
    .await
    {
        Ok(_) => {}
        Err(_) => {
            tracing::warn!(
                "telegram-bot-api did not exit within {GRACEFUL_STOP_TIMEOUT_SECS}s, killing"
            );
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_upstream_host_port() {
        assert_eq!(
            parse_upstream_host_port("http://127.0.0.1:8081"),
            ("127.0.0.1".to_string(), 8081)
        );
        assert_eq!(
            parse_upstream_host_port("https://tg-api.internal:9090/sub"),
            ("tg-api.internal".to_string(), 9090)
        );
        assert_eq!(
            parse_upstream_host_port("127.0.0.1:8082"),
            ("127.0.0.1".to_string(), 8082)
        );
        assert_eq!(
            parse_upstream_host_port("http://localhost"),
            ("localhost".to_string(), 8081)
        );
        assert_eq!(
            parse_upstream_host_port(""),
            ("127.0.0.1".to_string(), 8081)
        );
    }
}
