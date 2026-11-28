use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest::multipart::{Form, Part};
use tokio::sync::{watch, Notify};

use crate::models::{now_iso, AppState, TelegramBackupConfigDto, TelegramBackupRunResultDto};
use crate::redact::redact_tokens;

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Perform a consistent SQLite backup snapshot and send it via `sendDocument` to the configured
/// Telegram chat/channel. Always removes the temporary snapshot file and sanitizes errors.
pub async fn send_telegram_backup(
    state: &AppState,
    override_cfg: Option<TelegramBackupConfigDto>,
) -> TelegramBackupRunResultDto {
    let sent_at = now_iso();
    let cfg = match override_cfg {
        Some(c) => c,
        None => match state.store.get_telegram_backup_config().await {
            Ok(c) => c,
            Err(err) => {
                let msg = format!("Failed to load telegram backup config: {err}");
                let _ = state
                    .store
                    .record_telegram_backup_result(&sent_at, "error", &msg)
                    .await;
                return TelegramBackupRunResultDto {
                    ok: false,
                    status: "error".to_string(),
                    error: msg,
                    sent_at,
                    file_size_bytes: 0,
                };
            }
        },
    };

    let Some(bot_id) = cfg.bot_id else {
        let msg = "Telegram backup bot_id is not configured".to_string();
        let _ = state
            .store
            .record_telegram_backup_result(&sent_at, "error", &msg)
            .await;
        return TelegramBackupRunResultDto {
            ok: false,
            status: "error".to_string(),
            error: msg,
            sent_at,
            file_size_bytes: 0,
        };
    };

    let Some(chat_id) = cfg.chat_id else {
        let msg = "Telegram backup chat_id is not configured".to_string();
        let _ = state
            .store
            .record_telegram_backup_result(&sent_at, "error", &msg)
            .await;
        return TelegramBackupRunResultDto {
            ok: false,
            status: "error".to_string(),
            error: msg,
            sent_at,
            file_size_bytes: 0,
        };
    };

    let (bot_opt, bots_count, tokens_count) = {
        let cache = state.store.cache().read().await;
        (
            cache.bots_by_id.get(&bot_id).cloned(),
            cache.bots_by_id.len(),
            cache.tokens_by_id.len(),
        )
    };

    let Some(bot) = bot_opt else {
        let msg = format!("Selected backup bot #{bot_id} does not exist or was deleted");
        let _ = state
            .store
            .record_telegram_backup_result(&sent_at, "error", &msg)
            .await;
        return TelegramBackupRunResultDto {
            ok: false,
            status: "error".to_string(),
            error: msg,
            sent_at,
            file_size_bytes: 0,
        };
    };

    let now_utc = Utc::now();
    let filename = format!("mangobox-backup-{}.sqlite", now_utc.format("%Y%m%d-%H%M%S"));
    let temp_path = state.config.temp_dir.join(format!(
        "tg-backup-{}-{}.sqlite",
        now_utc.timestamp_millis(),
        std::process::id()
    ));
    let _guard = TempFileGuard(temp_path.clone());

    if let Err(err) = state.store.backup_sqlite(&temp_path).await {
        let safe = redact_tokens(
            &format!("SQLite backup failed: {err}"),
            std::slice::from_ref(&bot.real_token),
        );
        let _ = state
            .store
            .record_telegram_backup_result(&sent_at, "error", &safe)
            .await;
        return TelegramBackupRunResultDto {
            ok: false,
            status: "error".to_string(),
            error: safe,
            sent_at,
            file_size_bytes: 0,
        };
    }

    let bytes = match tokio::fs::read(&temp_path).await {
        Ok(b) => b,
        Err(err) => {
            let safe = redact_tokens(
                &format!("Failed to read SQLite backup snapshot: {err}"),
                std::slice::from_ref(&bot.real_token),
            );
            let _ = state
                .store
                .record_telegram_backup_result(&sent_at, "error", &safe)
                .await;
            return TelegramBackupRunResultDto {
                ok: false,
                status: "error".to_string(),
                error: safe,
                sent_at,
                file_size_bytes: 0,
            };
        }
    };

    let file_size_bytes = bytes.len() as u64;
    let caption = format!(
        "MangoBox SQLite Backup\nUTC: {}\nBots: {} | Virtual Tokens: {}\nSize: {} bytes\nNote: MANGOBOX_MASTER_KEY is required to decrypt bot tokens on restore.",
        now_utc.format("%Y-%m-%d %H:%M:%S UTC"),
        bots_count,
        tokens_count,
        file_size_bytes
    );

    let file_part = match Part::bytes(bytes)
        .file_name(filename)
        .mime_str("application/octet-stream")
    {
        Ok(p) => p,
        Err(err) => {
            let safe = format!("Failed to build multipart attachment: {err}");
            let _ = state
                .store
                .record_telegram_backup_result(&sent_at, "error", &safe)
                .await;
            return TelegramBackupRunResultDto {
                ok: false,
                status: "error".to_string(),
                error: safe,
                sent_at,
                file_size_bytes: 0,
            };
        }
    };

    let mut form = Form::new()
        .text("chat_id", chat_id.to_string())
        .text("caption", caption)
        .part("document", file_part);

    if let Some(thread_id) = cfg.message_thread_id {
        form = form.text("message_thread_id", thread_id.to_string());
    }

    let endpoint = format!(
        "{}/bot{}/sendDocument",
        state.config.upstream_url.trim_end_matches('/'),
        bot.real_token
    );

    let resp = state
        .http_client
        .post(&endpoint)
        .timeout(Duration::from_secs(120))
        .multipart(form)
        .send()
        .await;

    // TempFileGuard also cleans up on drop, remove explicitly here too.
    let _ = tokio::fs::remove_file(&temp_path).await;

    let result = match resp {
        Ok(r) => {
            let status = r.status();
            let text = r.text().await.unwrap_or_default();
            let safe_text = redact_tokens(&text, std::slice::from_ref(&bot.real_token));

            let tg_ok = serde_json::from_str::<serde_json::Value>(&safe_text)
                .ok()
                .and_then(|v| v.get("ok").and_then(|b| b.as_bool()));

            if status.is_success() && tg_ok != Some(false) {
                TelegramBackupRunResultDto {
                    ok: true,
                    status: "ok".to_string(),
                    error: String::new(),
                    sent_at: sent_at.clone(),
                    file_size_bytes,
                }
            } else {
                let desc = serde_json::from_str::<serde_json::Value>(&safe_text)
                    .ok()
                    .and_then(|v| {
                        v.get("description")
                            .and_then(|d| d.as_str())
                            .map(ToOwned::to_owned)
                    })
                    .unwrap_or_else(|| {
                        let snippet: String = safe_text.chars().take(300).collect();
                        if snippet.is_empty() {
                            format!("Upstream sendDocument failed with HTTP {status}")
                        } else {
                            format!("HTTP {status}: {snippet}")
                        }
                    });
                TelegramBackupRunResultDto {
                    ok: false,
                    status: "error".to_string(),
                    error: desc,
                    sent_at: sent_at.clone(),
                    file_size_bytes,
                }
            }
        }
        Err(err) => {
            let safe_err = redact_tokens(
                &format!("sendDocument request failed: {err}"),
                std::slice::from_ref(&bot.real_token),
            );
            TelegramBackupRunResultDto {
                ok: false,
                status: "error".to_string(),
                error: safe_err,
                sent_at: sent_at.clone(),
                file_size_bytes,
            }
        }
    };

    if let Err(err) = state
        .store
        .record_telegram_backup_result(&result.sent_at, &result.status, &result.error)
        .await
    {
        tracing::warn!(error = %err, "Failed to persist telegram backup run result");
    }

    if result.ok {
        tracing::info!(
            bot_id = bot.id,
            chat_id,
            file_size_bytes,
            "Sent SQLite backup snapshot to Telegram"
        );
    } else {
        tracing::warn!(
            bot_id = bot.id,
            chat_id,
            error = %result.error,
            "Telegram SQLite backup failed"
        );
    }

    result
}

/// Compute how long to wait before the next scheduled backup based on `last_run_at` and `interval_hours`.
pub fn next_backup_delay(
    last_run_at: Option<&str>,
    interval_hours: u32,
    now: DateTime<Utc>,
) -> Duration {
    let interval = ChronoDuration::hours(i64::from(interval_hours.max(1)));
    let Some(raw) = last_run_at.map(str::trim).filter(|s| !s.is_empty()) else {
        return Duration::ZERO;
    };
    let Ok(last) = DateTime::parse_from_rfc3339(raw) else {
        return Duration::ZERO;
    };
    let next_due = last.with_timezone(&Utc) + interval;
    if now >= next_due {
        Duration::ZERO
    } else {
        (next_due - now)
            .to_std()
            .unwrap_or(Duration::from_secs(3600))
    }
}

/// Background scheduler that periodically sends SQLite backups to Telegram and wakes immediately
/// when configuration changes via `notify`.
pub fn spawn_telegram_backup_scheduler(
    state: AppState,
    notify: Arc<Notify>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    tokio::spawn(async move {
        loop {
            if *shutdown_rx.borrow() {
                break;
            }

            let cfg = match state.store.get_telegram_backup_config().await {
                Ok(c) => c,
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to read telegram backup config in scheduler");
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(60)) => continue,
                        _ = notify.notified() => continue,
                        res = shutdown_rx.changed() => {
                            if res.is_err() || *shutdown_rx.borrow() { break; }
                            continue;
                        }
                    }
                }
            };

            if !cfg.enabled || cfg.bot_id.is_none() || cfg.chat_id.is_none() {
                tokio::select! {
                    _ = notify.notified() => continue,
                    res = shutdown_rx.changed() => {
                        if res.is_err() || *shutdown_rx.borrow() { break; }
                        continue;
                    }
                }
            }

            let delay =
                next_backup_delay(cfg.last_run_at.as_deref(), cfg.interval_hours, Utc::now());

            if !delay.is_zero() {
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = notify.notified() => continue,
                    res = shutdown_rx.changed() => {
                        if res.is_err() || *shutdown_rx.borrow() { break; }
                        continue;
                    }
                }
            }

            if *shutdown_rx.borrow() {
                break;
            }

            let _ = send_telegram_backup(&state, Some(cfg)).await;

            // Sleep briefly or wait for next cycle on re-evaluation (next iteration uses updated last_run_at).
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_next_backup_delay_calculations() {
        let now = Utc::now();
        assert_eq!(next_backup_delay(None, 24, now), Duration::ZERO);
        assert_eq!(
            next_backup_delay(Some("not-a-date"), 24, now),
            Duration::ZERO
        );

        let two_hours_ago = (now - ChronoDuration::hours(2)).to_rfc3339();
        let delay = next_backup_delay(Some(&two_hours_ago), 6, now);
        assert!(delay > Duration::from_secs(3 * 3600 + 50 * 60));
        assert!(delay <= Duration::from_secs(4 * 3600));

        let ten_hours_ago = (now - ChronoDuration::hours(10)).to_rfc3339();
        assert_eq!(
            next_backup_delay(Some(&ten_hours_ago), 6, now),
            Duration::ZERO
        );
    }
}
