use std::fmt::Write as _;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use reqwest::multipart::{Form, Part};
use tokio::sync::watch;

use crate::models::{
    now_iso, AppState, BotRuntime, DailyReportRunResultDto, DailyReportSummaryDto,
    TelegramSecurityConfigDto, VirtualTokenRecord,
};
use crate::net_info::ResolvedClientNet;
use crate::redact::redact_tokens;

const ALERT_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_ALERT_COOLDOWN_ENTRIES: usize = 2048;

#[derive(Debug, Clone)]
pub enum SecurityAlertEvent {
    BlacklistTokenAutoBlocked {
        bot: BotRuntime,
        token: VirtualTokenRecord,
        method: String,
        target_detail: String,
        reason: String,
        net: ResolvedClientNet,
        user_agent: String,
    },
    IpOrAsnBlocked {
        bot: BotRuntime,
        token: VirtualTokenRecord,
        method: String,
        reason: String,
        net: ResolvedClientNet,
        user_agent: String,
    },
}

/// Resolve the Telegram bot/chat target configured for security alerts and daily reports,
/// falling back to the Telegram backup target when dedicated security overrides are unset.
async fn resolve_tg_target(
    state: &AppState,
) -> Option<(BotRuntime, i64, Option<i64>, TelegramSecurityConfigDto)> {
    let sec_cfg = state.store.get_telegram_security_config().await.ok()?;
    let backup_cfg = state.store.get_telegram_backup_config().await.ok();

    let bot_id = sec_cfg
        .bot_id
        .or_else(|| backup_cfg.as_ref().and_then(|b| b.bot_id))?;
    let chat_id = sec_cfg
        .chat_id
        .or_else(|| backup_cfg.as_ref().and_then(|b| b.chat_id))?;
    let thread_id = sec_cfg
        .message_thread_id
        .or_else(|| backup_cfg.as_ref().and_then(|b| b.message_thread_id));

    let bot = {
        let cache = state.store.cache().read().await;
        cache.bots_by_id.get(&bot_id).cloned()
    }?;

    Some((bot, chat_id, thread_id, sec_cfg))
}

/// Dispatch an immediate Telegram notification for a security violation (auto-blocked token or
/// IP/ASN allowlist denial). IP/ASN denials are rate-limited per (token, ip, method) while token
/// lockdown notifications always send immediately.
pub fn spawn_security_alert(state: AppState, event: SecurityAlertEvent) {
    tokio::spawn(async move {
        let Some((bot, chat_id, thread_id, sec_cfg)) = resolve_tg_target(&state).await else {
            return;
        };
        if !sec_cfg.alerts_enabled {
            return;
        }

        let (
            title,
            severity_tag,
            dedup_key,
            always_send,
            tok,
            method,
            target_detail,
            reason,
            net,
            ua,
        ) = match &event {
            SecurityAlertEvent::BlacklistTokenAutoBlocked {
                token,
                method,
                target_detail,
                reason,
                net,
                user_agent,
                ..
            } => (
                "CRITICAL: Virtual Token Auto-Disabled (Security Policy Trigger)",
                "LOCKDOWN",
                format!("lockdown:{}:{}:{}", token.id, net.ip, method),
                true,
                token,
                method,
                target_detail.as_str(),
                reason.as_str(),
                net,
                user_agent.as_str(),
            ),
            SecurityAlertEvent::IpOrAsnBlocked {
                token,
                method,
                reason,
                net,
                user_agent,
                ..
            } => (
                "BLOCKED: Unauthorized Client IP / ASN",
                "BLOCK",
                format!("ipblock:{}:{}:{}", token.id, net.ip, method),
                false,
                token,
                method,
                "",
                reason.as_str(),
                net,
                user_agent.as_str(),
            ),
        };

        if !always_send {
            let mut map = state.alert_cooldowns.lock().await;
            if let Some(prev) = map.get(&dedup_key) {
                if prev.elapsed() < ALERT_COOLDOWN {
                    return;
                }
            }
            if map.len() >= MAX_ALERT_COOLDOWN_ENTRIES {
                map.retain(|_, t| t.elapsed() < ALERT_COOLDOWN);
            }
            map.insert(dedup_key, Instant::now());
        }

        let bot_handle = if bot.username.is_empty() {
            bot.name.clone()
        } else {
            format!("{} (@{})", bot.name, bot.username)
        };

        let asn_str = match (net.asn, net.as_name.is_empty()) {
            (Some(a), false) => format!("AS{a} ({})", net.as_name),
            (Some(a), true) => format!("AS{a}"),
            (None, false) => net.as_name.clone(),
            (None, true) => "-".to_string(),
        };
        let host_str = if net.hostname.is_empty() {
            "-".to_string()
        } else {
            net.hostname.clone()
        };
        let country_str = if net.country.is_empty() {
            "-".to_string()
        } else {
            net.country.clone()
        };

        let mut text = format!(
            "[MangoBox Security | {severity_tag}]\n\
             {title}\n\n\
             Bot: {bot_handle} (#{})\n\
             Virtual Token: {} (#{}, {})\n\
             Method: {}\n\
             Client IP: {}\n\
             Host / PTR: {}\n\
             ASN: {} | Country: {}\n\
             Reason: {}\n\
             UTC: {}",
            bot.id,
            tok.name,
            tok.id,
            tok.token_prefix,
            method,
            net.ip,
            host_str,
            asn_str,
            country_str,
            reason,
            Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
        );

        if !target_detail.is_empty() {
            let _ = write!(text, "\nTarget: {target_detail}");
        }
        if !ua.is_empty() {
            let _ = write!(text, "\nUser-Agent: {ua}");
        }

        let safe_text = redact_tokens(&text, std::slice::from_ref(&bot.real_token));
        let endpoint = format!(
            "{}/bot{}/sendMessage",
            state.config.upstream_url.trim_end_matches('/'),
            bot.real_token
        );

        let mut payload = serde_json::json!({
            "chat_id": chat_id,
            "text": safe_text,
        });
        if let Some(tid) = thread_id {
            payload["message_thread_id"] = serde_json::json!(tid);
        }

        match state
            .http_client
            .post(&endpoint)
            .timeout(Duration::from_secs(15))
            .json(&payload)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                tracing::info!(
                    token_id = tok.id,
                    method = %method,
                    ip = %net.ip,
                    "Sent Telegram security alert"
                );
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                let safe_body = redact_tokens(&body, std::slice::from_ref(&bot.real_token));
                tracing::warn!(
                    status = %status,
                    body = %safe_body,
                    "Upstream rejected Telegram security alert"
                );
            }
            Err(err) => {
                let safe_err =
                    redact_tokens(&err.to_string(), std::slice::from_ref(&bot.real_token));
                tracing::warn!(error = %safe_err, "Failed to deliver Telegram security alert");
            }
        }
    });
}

/// Generate a daily activity & security PDF report for the last `window_hours` (default 24h)
/// and send it via Telegram `sendDocument` to the configured security/backup channel.
pub async fn send_daily_pdf_report(state: &AppState, window_hours: u32) -> DailyReportRunResultDto {
    let sent_at = now_iso();
    let Some((bot, chat_id, thread_id, _sec_cfg)) = resolve_tg_target(state).await else {
        let msg =
            "Security / Daily Report Telegram bot_id or chat_id is not configured".to_string();
        let _ = state
            .store
            .record_daily_report_result(&sent_at, "error", &msg)
            .await;
        return DailyReportRunResultDto {
            ok: false,
            status: "error".to_string(),
            error: msg,
            sent_at,
            pdf_size_bytes: 0,
        };
    };

    let summary = match state.store.get_daily_report_summary(window_hours).await {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("Failed to aggregate daily report metrics: {err}");
            let _ = state
                .store
                .record_daily_report_result(&sent_at, "error", &msg)
                .await;
            return DailyReportRunResultDto {
                ok: false,
                status: "error".to_string(),
                error: msg,
                sent_at,
                pdf_size_bytes: 0,
            };
        }
    };

    let uptime_secs = (Utc::now() - state.started_at).num_seconds().max(0) as u64;
    let pdf_bytes = build_daily_report_pdf(&summary, uptime_secs);
    let pdf_size_bytes = pdf_bytes.len() as u64;

    let now_utc = Utc::now();
    let filename = format!("mangobox-report-{}.pdf", now_utc.format("%Y%m%d-%H%M"));
    let caption = format!(
        "MangoBox 24h Traffic & Security Report ({})\nRequests: {} (ok {} | denied {} | limited {})\nAuto-disabled keys: {} | Unique hosts: {}",
        now_utc.format("%Y-%m-%d %H:%M UTC"),
        summary.total_requests,
        summary.allowed_requests,
        summary.denied_requests,
        summary.rate_limited_requests,
        summary.auto_disabled_tokens,
        summary.observed_hosts_total,
    );

    let file_part = match Part::bytes(pdf_bytes)
        .file_name(filename)
        .mime_str("application/pdf")
    {
        Ok(p) => p,
        Err(err) => {
            let msg = format!("Failed to create PDF attachment: {err}");
            let _ = state
                .store
                .record_daily_report_result(&sent_at, "error", &msg)
                .await;
            return DailyReportRunResultDto {
                ok: false,
                status: "error".to_string(),
                error: msg,
                sent_at,
                pdf_size_bytes: 0,
            };
        }
    };

    let mut form = Form::new()
        .text("chat_id", chat_id.to_string())
        .text("caption", caption)
        .part("document", file_part);
    if let Some(tid) = thread_id {
        form = form.text("message_thread_id", tid.to_string());
    }

    let endpoint = format!(
        "{}/bot{}/sendDocument",
        state.config.upstream_url.trim_end_matches('/'),
        bot.real_token
    );

    let resp = state
        .http_client
        .post(&endpoint)
        .timeout(Duration::from_secs(60))
        .multipart(form)
        .send()
        .await;

    let result = match resp {
        Ok(r) => {
            let status = r.status();
            let text = r.text().await.unwrap_or_default();
            let safe_text = redact_tokens(&text, std::slice::from_ref(&bot.real_token));
            let tg_ok = serde_json::from_str::<serde_json::Value>(&safe_text)
                .ok()
                .and_then(|v| v.get("ok").and_then(|b| b.as_bool()));
            if status.is_success() && tg_ok != Some(false) {
                DailyReportRunResultDto {
                    ok: true,
                    status: "ok".to_string(),
                    error: String::new(),
                    sent_at: sent_at.clone(),
                    pdf_size_bytes,
                }
            } else {
                DailyReportRunResultDto {
                    ok: false,
                    status: "error".to_string(),
                    error: format!(
                        "HTTP {status}: {}",
                        safe_text.chars().take(250).collect::<String>()
                    ),
                    sent_at: sent_at.clone(),
                    pdf_size_bytes,
                }
            }
        }
        Err(err) => DailyReportRunResultDto {
            ok: false,
            status: "error".to_string(),
            error: redact_tokens(&err.to_string(), std::slice::from_ref(&bot.real_token)),
            sent_at: sent_at.clone(),
            pdf_size_bytes,
        },
    };

    let _ = state
        .store
        .record_daily_report_result(&result.sent_at, &result.status, &result.error)
        .await;

    result
}

/// Background scheduler that sends the daily PDF report once every 24h around `report_hour_utc`.
pub fn spawn_daily_report_scheduler(state: AppState, mut shutdown_rx: watch::Receiver<bool>) {
    tokio::spawn(async move {
        loop {
            let mut due_now = false;
            if let Ok(cfg) = state.store.get_telegram_security_config().await {
                if cfg.daily_report_enabled {
                    due_now = is_daily_report_due(&cfg);
                }
            }

            if due_now {
                let res = send_daily_pdf_report(&state, 24).await;
                if res.ok {
                    tracing::info!(
                        pdf_size_bytes = res.pdf_size_bytes,
                        "Daily PDF report sent to Telegram"
                    );
                } else {
                    tracing::warn!(error = %res.error, "Scheduled daily PDF report failed");
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => {}
                _ = state.report_notify.notified() => {}
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        tracing::info!("Daily PDF report scheduler stopping");
                        break;
                    }
                }
            }
        }
    });
}

fn is_daily_report_due(cfg: &TelegramSecurityConfigDto) -> bool {
    let now = Utc::now();
    let target_hour = u32::from(cfg.report_hour_utc.min(23));
    if now.format("%H").to_string().parse::<u32>().unwrap_or(0) < target_hour {
        return false;
    }

    match cfg
        .last_report_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
    {
        None => true,
        Some(prev) => prev.date_naive() < now.date_naive(),
    }
}

/// Pure-Rust multi-page A4 PDF 1.4 builder for the 24-hour Traffic & Security Report.
/// Uses standard PDF Core-14 fonts (Helvetica, Helvetica-Bold, Courier) with safe
/// Cyrillic-to-Latin transliteration so Russian bot/token names remain readable in all PDF viewers.
pub fn build_daily_report_pdf(summary: &DailyReportSummaryDto, uptime_secs: u64) -> Vec<u8> {
    let mut builder = PdfDocBuilder::new();

    // Header band
    builder.draw_rect_fill(40.0, 758.0, 515.0, 44.0, (0.043, 0.341, 0.816));
    builder.draw_text(
        "/F2",
        15.0,
        54.0,
        782.0,
        (1.0, 1.0, 1.0),
        "MangoBox - 24h Traffic & Security Report",
    );
    builder.draw_text(
        "/F1",
        9.0,
        54.0,
        766.0,
        (0.86, 0.91, 1.0),
        &format!(
            "Generated: {} | Window: {}h (from {}) | Uptime: {}",
            short_ts(&summary.generated_at),
            summary.window_hours,
            short_ts(&summary.window_start),
            fmt_uptime(uptime_secs)
        ),
    );
    builder.cursor_y = 740.0;

    // KPI Summary Row
    builder.section_title("Executive Summary");
    builder.draw_kv_row(&[
        ("Total Requests", &summary.total_requests.to_string()),
        ("Allowed", &summary.allowed_requests.to_string()),
        ("Denied / Blocked", &summary.denied_requests.to_string()),
        ("Rate Limited", &summary.rate_limited_requests.to_string()),
        (
            "Auto-Disabled Keys",
            &summary.auto_disabled_tokens.to_string(),
        ),
        ("Observed Hosts", &summary.observed_hosts_total.to_string()),
    ]);

    // Section 1: Activity by Bot
    builder.section_title("Activity by Bot");
    if summary.top_bots.is_empty() {
        builder.muted_line("No bot traffic recorded in this window.");
    } else {
        builder.table_header(&[
            (40.0, "Bot Name / Handle"),
            (270.0, "Total"),
            (340.0, "Allowed"),
            (420.0, "Denied"),
            (490.0, "Limited"),
        ]);
        for b in &summary.top_bots {
            let label = if b.username.is_empty() {
                b.bot_name.clone()
            } else {
                format!("{} (@{})", b.bot_name, b.username)
            };
            builder.table_row(&[
                (40.0, "/F1", truncate_chars(&label, 38)),
                (270.0, "/F3", b.requests_total.to_string()),
                (340.0, "/F3", b.allowed_count.to_string()),
                (420.0, "/F3", b.denied_count.to_string()),
                (490.0, "/F3", b.rate_limited_count.to_string()),
            ]);
        }
    }

    // Section 2: Activity by Virtual Token
    builder.section_title("Activity by Virtual Token (Keys)");
    if summary.top_tokens.is_empty() {
        builder.muted_line("No virtual token activity recorded in this window.");
    } else {
        builder.table_header(&[
            (40.0, "Token / Bot"),
            (215.0, "Prefix"),
            (325.0, "Status"),
            (395.0, "Total"),
            (455.0, "Denied"),
            (508.0, "Lim"),
        ]);
        for t in &summary.top_tokens {
            let name = format!("{} ({})", t.token_name, t.bot_name);
            let st = if t.enabled { "ACTIVE" } else { "BLOCKED" };
            builder.table_row(&[
                (40.0, "/F1", truncate_chars(&name, 29)),
                (215.0, "/F3", truncate_chars(&t.token_prefix, 17)),
                (325.0, "/F2", st.to_string()),
                (395.0, "/F3", t.requests_total.to_string()),
                (455.0, "/F3", t.denied_count.to_string()),
                (508.0, "/F3", t.rate_limited_count.to_string()),
            ]);
        }
    }

    // Section 3: Top Calling Addresses, Hostnames & ASNs
    builder.section_title("Top Client Addresses, Hostnames & ASNs");
    if summary.top_hosts.is_empty() {
        builder.muted_line("No client IP / host records observed in this window.");
    } else {
        builder.table_header(&[
            (40.0, "IP Address"),
            (155.0, "Hostname / Target"),
            (305.0, "ASN / Org"),
            (415.0, "Role"),
            (485.0, "Reqs"),
            (525.0, "Blk"),
        ]);
        for h in &summary.top_hosts {
            let host = if !h.hostname.is_empty() {
                h.hostname.clone()
            } else if !h.last_target.is_empty() {
                h.last_target.clone()
            } else {
                "-".to_string()
            };
            let asn = match (h.asn, h.as_name.is_empty()) {
                (Some(n), false) => format!("AS{n} {}", h.as_name),
                (Some(n), true) => format!("AS{n}"),
                (None, false) => h.as_name.clone(),
                (None, true) => "-".to_string(),
            };
            builder.table_row(&[
                (40.0, "/F3", truncate_chars(&h.ip, 19)),
                (155.0, "/F1", truncate_chars(&host, 25)),
                (305.0, "/F1", truncate_chars(&asn, 22)),
                (415.0, "/F3", truncate_chars(&h.role, 12)),
                (485.0, "/F3", h.request_count.to_string()),
                (525.0, "/F3", h.blocked_count.to_string()),
            ]);
        }
    }

    // Section 4: Top Methods & Webhook Destinations ("Where they call")
    builder.section_title("Most Called Methods & Targets");
    if summary.top_destinations.is_empty() {
        builder.muted_line("No method / destination traffic recorded in this window.");
    } else {
        builder.table_header(&[
            (40.0, "Bot API Method"),
            (225.0, "Host / Target"),
            (435.0, "Total"),
            (500.0, "Blocked"),
        ]);
        for d in &summary.top_destinations {
            builder.table_row(&[
                (40.0, "/F3", truncate_chars(&d.method, 30)),
                (225.0, "/F1", truncate_chars(&d.target, 34)),
                (435.0, "/F3", d.requests_total.to_string()),
                (500.0, "/F3", d.denied_count.to_string()),
            ]);
        }
    }

    // Section 5: Recent Security / Denied Events
    if !summary.recent_security_events.is_empty() {
        builder.section_title("Recent Security & Denied Events");
        builder.table_header(&[
            (40.0, "UTC Time"),
            (130.0, "Client IP"),
            (225.0, "Method"),
            (325.0, "Decision"),
            (395.0, "Detail"),
        ]);
        for ev in &summary.recent_security_events {
            let ip = if ev.client_ip.is_empty() {
                "-".to_string()
            } else {
                ev.client_ip.clone()
            };
            builder.table_row(&[
                (40.0, "/F3", truncate_chars(&short_ts(&ev.timestamp), 16)),
                (130.0, "/F3", truncate_chars(&ip, 16)),
                (225.0, "/F3", truncate_chars(&ev.method, 16)),
                (325.0, "/F2", truncate_chars(&ev.decision, 11)),
                (395.0, "/F1", truncate_chars(&ev.detail, 28)),
            ]);
        }
    }

    builder.finish()
}

struct PdfDocBuilder {
    pages: Vec<String>,
    current: String,
    cursor_y: f32,
}

impl PdfDocBuilder {
    fn new() -> Self {
        Self {
            pages: Vec::new(),
            current: String::new(),
            cursor_y: 780.0,
        }
    }

    fn ensure_space(&mut self, needed: f32) {
        if self.cursor_y - needed < 54.0 {
            let page = std::mem::take(&mut self.current);
            self.pages.push(page);
            self.cursor_y = 786.0;
            self.draw_text(
                "/F1",
                8.5,
                40.0,
                812.0,
                (0.45, 0.47, 0.50),
                "MangoBox Daily Traffic & Security Report (continued)",
            );
            self.draw_line(40.0, 804.0, 555.0, 804.0, (0.82, 0.84, 0.87), 0.5);
        }
    }

    fn section_title(&mut self, title: &str) {
        self.ensure_space(42.0);
        self.cursor_y -= 10.0;
        self.draw_text(
            "/F2",
            11.5,
            40.0,
            self.cursor_y,
            (0.043, 0.341, 0.816),
            title,
        );
        self.cursor_y -= 5.0;
        self.draw_line(
            40.0,
            self.cursor_y,
            555.0,
            self.cursor_y,
            (0.77, 0.78, 0.77),
            0.75,
        );
        self.cursor_y -= 14.0;
    }

    fn muted_line(&mut self, msg: &str) {
        self.ensure_space(18.0);
        self.draw_text("/F1", 9.0, 40.0, self.cursor_y, (0.42, 0.44, 0.46), msg);
        self.cursor_y -= 16.0;
    }

    fn draw_kv_row(&mut self, items: &[(&str, &str)]) {
        self.ensure_space(44.0);
        let box_w = 515.0 / (items.len().max(1) as f32);
        let y_bottom = self.cursor_y - 32.0;
        self.draw_rect_fill(40.0, y_bottom, 515.0, 34.0, (0.941, 0.957, 0.976));
        for (idx, (label, val)) in items.iter().enumerate() {
            let x = 46.0 + (idx as f32) * box_w;
            self.draw_text(
                "/F1",
                7.5,
                x,
                self.cursor_y - 9.0,
                (0.27, 0.28, 0.27),
                label,
            );
            self.draw_text(
                "/F2",
                11.0,
                x,
                self.cursor_y - 24.0,
                (0.12, 0.12, 0.12),
                val,
            );
        }
        self.cursor_y -= 44.0;
    }

    fn table_header(&mut self, cols: &[(f32, &str)]) {
        self.ensure_space(20.0);
        self.draw_rect_fill(
            40.0,
            self.cursor_y - 4.0,
            515.0,
            16.0,
            (0.914, 0.933, 0.965),
        );
        for (x, label) in cols {
            self.draw_text(
                "/F2",
                8.0,
                *x + 2.0,
                self.cursor_y,
                (0.12, 0.12, 0.12),
                label,
            );
        }
        self.cursor_y -= 16.0;
    }

    fn table_row(&mut self, cols: &[(f32, &str, String)]) {
        self.ensure_space(16.0);
        for (x, font, text) in cols {
            self.draw_text(font, 8.0, *x + 2.0, self.cursor_y, (0.15, 0.16, 0.17), text);
        }
        self.cursor_y -= 4.0;
        self.draw_line(
            40.0,
            self.cursor_y,
            555.0,
            self.cursor_y,
            (0.91, 0.92, 0.94),
            0.4,
        );
        self.cursor_y -= 11.0;
    }

    fn draw_rect_fill(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: (f32, f32, f32)) {
        let _ = writeln!(
            self.current,
            "q {:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f Q",
            rgb.0, rgb.1, rgb.2, x, y, w, h
        );
    }

    fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: (f32, f32, f32), width: f32) {
        let _ = writeln!(
            self.current,
            "q {:.2} w {:.3} {:.3} {:.3} RG {:.2} {:.2} m {:.2} {:.2} l S Q",
            width, rgb.0, rgb.1, rgb.2, x1, y1, x2, y2
        );
    }

    fn draw_text(
        &mut self,
        font: &str,
        size: f32,
        x: f32,
        y: f32,
        rgb: (f32, f32, f32),
        text: &str,
    ) {
        let safe = pdf_escape(&to_pdf_ascii(text));
        let _ = writeln!(
            self.current,
            "BT {font} {size:.1} Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {x:.2} {y:.2} Tm ({safe}) Tj ET",
            rgb.0, rgb.1, rgb.2
        );
    }

    fn finish(mut self) -> Vec<u8> {
        if !self.current.is_empty() || self.pages.is_empty() {
            let page = std::mem::take(&mut self.current);
            self.pages.push(page);
        }

        let total_pages = self.pages.len();
        for (i, content) in self.pages.iter_mut().enumerate() {
            let footer = format!(
                "BT /F1 8.0 Tf 0.450 0.470 0.500 rg 1 0 0 1 40.00 26.00 Tm (MangoBox Self-Hosted Telegram Bot API Gateway) Tj ET\n\
                 BT /F1 8.0 Tf 0.450 0.470 0.500 rg 1 0 0 1 505.00 26.00 Tm (Page {} of {}) Tj ET\n",
                i + 1,
                total_pages
            );
            content.push_str(&footer);
        }

        // Object layout:
        // 1: Catalog
        // 2: Pages
        // 3: Font /F1 Helvetica
        // 4: Font /F2 Helvetica-Bold
        // 5: Font /F3 Courier
        // For each page idx 0..N:
        //   page_obj_id = 6 + idx * 2
        //   content_obj_id = 7 + idx * 2
        let mut objects: Vec<(usize, Vec<u8>)> = Vec::new();
        objects.push((1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()));

        let kids: String = (0..total_pages)
            .map(|i| format!("{} 0 R", 6 + i * 2))
            .collect::<Vec<_>>()
            .join(" ");
        objects.push((
            2,
            format!("<< /Type /Pages /Kids [ {kids} ] /Count {total_pages} >>").into_bytes(),
        ));
        objects.push((
            3,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ));
        objects.push((
            4,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_vec(),
        ));
        objects.push((
            5,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_vec(),
        ));

        for (i, stream_str) in self.pages.iter().enumerate() {
            let page_id = 6 + i * 2;
            let content_id = 7 + i * 2;
            objects.push((
                page_id,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {content_id} 0 R >>"
                )
                .into_bytes(),
            ));
            let stream_bytes = stream_str.as_bytes();
            let mut content_obj =
                format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
            content_obj.extend_from_slice(stream_bytes);
            content_obj.extend_from_slice(b"\nendstream");
            objects.push((content_id, content_obj));
        }

        let mut pdf = Vec::with_capacity(8192);
        pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        let mut offsets = vec![0usize; objects.len() + 1];
        for (id, body) in &objects {
            offsets[*id] = pdf.len();
            pdf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
        }

        let xref_offset = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }

        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }
}

fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\r' | '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn to_pdf_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii() {
            if ch.is_ascii_control() {
                out.push(' ');
            } else {
                out.push(ch);
            }
            continue;
        }
        let mapped = match ch {
            'А' => "A",
            'а' => "a",
            'Б' => "B",
            'б' => "b",
            'В' => "V",
            'в' => "v",
            'Г' => "G",
            'г' => "g",
            'Д' => "D",
            'д' => "d",
            'Е' | 'Ё' => "E",
            'е' | 'ё' => "e",
            'Ж' => "Zh",
            'ж' => "zh",
            'З' => "Z",
            'з' => "z",
            'И' => "I",
            'и' => "i",
            'Й' => "Y",
            'й' => "y",
            'К' => "K",
            'к' => "k",
            'Л' => "L",
            'л' => "l",
            'М' => "M",
            'м' => "m",
            'Н' => "N",
            'н' => "n",
            'О' => "O",
            'о' => "o",
            'П' => "P",
            'п' => "p",
            'Р' => "R",
            'р' => "r",
            'С' => "S",
            'с' => "s",
            'Т' => "T",
            'т' => "t",
            'У' => "U",
            'у' => "u",
            'Ф' => "F",
            'ф' => "f",
            'Х' => "Kh",
            'х' => "kh",
            'Ц' => "Ts",
            'ц' => "ts",
            'Ч' => "Ch",
            'ч' => "ch",
            'Ш' => "Sh",
            'ш' => "sh",
            'Щ' => "Shch",
            'щ' => "shch",
            'Ъ' | 'ъ' | 'Ь' | 'ь' => "",
            'Ы' => "Y",
            'ы' => "y",
            'Э' => "E",
            'э' => "e",
            'Ю' => "Yu",
            'ю' => "yu",
            'Я' => "Ya",
            'я' => "ya",
            '—' | '–' => "-",
            '…' => "...",
            _ => "?",
        };
        out.push_str(mapped);
    }
    out
}

fn truncate_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else if max > 3 {
        let mut t: String = s.chars().take(max - 3).collect();
        t.push_str("...");
        t
    } else {
        s.chars().take(max).collect()
    }
}

fn short_ts(iso: &str) -> String {
    if iso.len() >= 19 {
        format!("{} {}", &iso[..10], &iso[11..19])
    } else {
        iso.to_string()
    }
}

fn fmt_uptime(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m {}s", secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BotActivityStat, MethodTargetStat, ObservedHostRow, TokenActivityStat};

    #[test]
    fn test_pdf_generation_structure_and_multipage() {
        let mut top_hosts = Vec::new();
        for i in 0..55 {
            top_hosts.push(ObservedHostRow {
                id: i + 1,
                ip: format!("203.0.113.{}", (i % 250) + 1),
                hostname: format!("worker-{i}.cloud.internal"),
                asn: Some(13335),
                as_name: "CLOUDFLARENET".to_string(),
                country: "DE".to_string(),
                role: if i % 2 == 0 {
                    "api_client".to_string()
                } else {
                    "update_sender".to_string()
                },
                bot_id: Some(1),
                virtual_token_id: Some(1),
                last_method: "sendMessage".to_string(),
                last_target: "api.telegram.org".to_string(),
                request_count: 100 - i,
                blocked_count: i % 3,
                first_seen_at: "2026-11-28T00:00:00Z".to_string(),
                last_seen_at: "2026-11-28T11:00:00Z".to_string(),
            });
        }

        let summary = DailyReportSummaryDto {
            generated_at: "2026-11-28T12:00:00Z".to_string(),
            window_hours: 24,
            window_start: "2026-11-27T12:00:00Z".to_string(),
            total_requests: 15240,
            allowed_requests: 15200,
            denied_requests: 35,
            rate_limited_requests: 5,
            upstream_errors: 0,
            auto_disabled_tokens: 1,
            observed_hosts_total: 55,
            top_bots: vec![BotActivityStat {
                bot_id: Some(1),
                bot_name: "Основной Бот".to_string(),
                username: "main_bot".to_string(),
                requests_total: 15240,
                allowed_count: 15200,
                denied_count: 35,
                rate_limited_count: 5,
            }],
            top_tokens: vec![TokenActivityStat {
                virtual_token_id: Some(1),
                token_name: "prod-api".to_string(),
                token_prefix: "123:vt_abc...".to_string(),
                bot_name: "Основной Бот".to_string(),
                enabled: true,
                requests_total: 12000,
                allowed_count: 11990,
                denied_count: 10,
                rate_limited_count: 0,
            }],
            top_hosts,
            top_destinations: vec![MethodTargetStat {
                method: "sendMessage".to_string(),
                target: "worker-1.cloud.internal".to_string(),
                requests_total: 9000,
                denied_count: 0,
            }],
            recent_security_events: Vec::new(),
        };

        let bytes = build_daily_report_pdf(&summary, 3665);
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(text.ends_with("%%EOF\n"));
        assert!(text.contains("/Count 2") || text.contains("/Count 3"));
        assert!(text.contains("Osnovnoy Bot"));
        assert!(text.contains("CLOUDFLARENET"));
    }
}
