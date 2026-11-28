use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::models::IngressMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CookieSecureMode {
    True,
    False,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Pretty,
    Json,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapBotConfig {
    pub name: String,
    pub token: String,
    #[serde(default = "default_bootstrap_ingress")]
    pub ingress_mode: IngressMode,
}

fn default_bootstrap_ingress() -> IngressMode {
    IngressMode::ManagedPolling
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    // 3.1 Local Bot API & Supervisor
    pub telegram_api_id: Option<i64>,
    pub telegram_api_hash: Option<String>,
    pub disable_supervisor: bool,
    pub upstream_url: String,
    pub tg_bin: PathBuf,
    pub tg_verbosity: u32,
    pub tg_max_webhook_connections: u32,
    pub tg_extra_args: String,

    // 3.2 Network, Storage, Observability
    pub listen_addr: String,
    pub admin_listen_addr: Option<String>,
    pub public_base_url: String,
    pub trust_proxy: bool,
    pub disable_admin_ui: bool,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub tg_data_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub log_format: LogFormat,
    pub log_level: String,
    pub metrics_enabled: bool,
    pub shutdown_grace_secs: u64,

    // 3.3 Security, RBAC, Update Router & Janitor
    pub admin_user: String,
    pub admin_password: Option<String>,
    pub admin_api_key: Option<String>,
    pub master_key: Option<String>,
    pub cookie_secure: CookieSecureMode,
    pub session_ttl_hours: u64,
    pub login_max_attempts_per_min: u32,
    pub hard_deny_methods: Vec<String>,
    pub default_ingress_mode: IngressMode,
    pub default_allow_methods: Vec<String>,
    pub default_deny_methods: Vec<String>,
    pub default_rate_limit_rps: u32,
    pub default_rate_limit_burst: u32,
    pub chat_check_max_multipart_mb: usize,
    pub update_queue_size: usize,
    pub max_poll_timeout_secs: u64,
    pub webhook_delivery_timeout_secs: u64,
    pub webhook_max_retries: u32,
    pub recent_updates_buffer: usize,
    pub file_cache_ttl_hours: u64,
    pub file_cache_max_mb: u64,
    pub janitor_interval_mins: u64,
    pub audit_max_rows: i64,
    pub bootstrap_bots: Vec<BootstrapBotConfig>,

    // 3.4 Scheduled Telegram SQLite Backup
    pub backup_tg_enabled: bool,
    pub backup_tg_bot_id: Option<i64>,
    pub backup_tg_chat_id: Option<i64>,
    pub backup_tg_thread_id: Option<i64>,
    pub backup_tg_interval_hours: u32,

    // 3.5 Security Guard, ASN Lookup & Daily PDF Reports
    pub asn_lookup_enabled: bool,
    pub asn_lookup_url: String,
    pub auto_block_on_blacklist: bool,
    pub security_alerts_tg_enabled: bool,
    pub report_tg_enabled: bool,
    pub report_tg_bot_id: Option<i64>,
    pub report_tg_chat_id: Option<i64>,
    pub report_tg_thread_id: Option<i64>,
    pub report_tg_hour_utc: u8,
}

impl AppConfig {
    /// Load configuration from process environment variables and `*_FILE` Docker secrets.
    pub fn from_env() -> Result<Self> {
        let vars: HashMap<String, String> = std::env::vars().collect();
        Self::from_map(&vars)
    }

    /// Load configuration from a provided key-value map (supporting `<NAME>_FILE` secrets).
    pub fn from_map(vars: &HashMap<String, String>) -> Result<Self> {
        let disable_supervisor = parse_bool(vars, "MANGOBOX_DISABLE_SUPERVISOR", false)?;

        let telegram_api_id = match read_var_or_file(vars, "TELEGRAM_API_ID")? {
            Some(v) if !v.is_empty() => Some(
                v.parse::<i64>()
                    .with_context(|| "TELEGRAM_API_ID must be an integer")?,
            ),
            _ => None,
        };
        let telegram_api_hash =
            read_var_or_file(vars, "TELEGRAM_API_HASH")?.filter(|v| !v.is_empty());

        if !disable_supervisor && (telegram_api_id.is_none() || telegram_api_hash.is_none()) {
            anyhow::bail!(
                "TELEGRAM_API_ID and TELEGRAM_API_HASH are required unless MANGOBOX_DISABLE_SUPERVISOR=true"
            );
        }

        let data_dir = PathBuf::from(
            read_var_or_file(vars, "MANGOBOX_DATA_DIR")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/data".to_string()),
        );
        let db_path = PathBuf::from(
            read_var_or_file(vars, "MANGOBOX_DB_PATH")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| data_dir.join("mangobox.db").to_string_lossy().into_owned()),
        );
        let tg_data_dir = PathBuf::from(
            read_var_or_file(vars, "MANGOBOX_TG_DATA_DIR")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| data_dir.join("tg-api").to_string_lossy().into_owned()),
        );
        let temp_dir = PathBuf::from(
            read_var_or_file(vars, "MANGOBOX_TEMP_DIR")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/tmp/telegram-bot-api".to_string()),
        );

        let log_format = match read_var_or_file(vars, "MANGOBOX_LOG_FORMAT")?
            .unwrap_or_else(|| "pretty".to_string())
            .to_lowercase()
            .as_str()
        {
            "json" => LogFormat::Json,
            "pretty" | "" => LogFormat::Pretty,
            other => anyhow::bail!("Invalid MANGOBOX_LOG_FORMAT: {other}"),
        };

        let cookie_secure = match read_var_or_file(vars, "MANGOBOX_COOKIE_SECURE")?
            .unwrap_or_else(|| "auto".to_string())
            .to_lowercase()
            .as_str()
        {
            "true" | "1" | "yes" => CookieSecureMode::True,
            "false" | "0" | "no" => CookieSecureMode::False,
            "auto" | "" => CookieSecureMode::Auto,
            other => anyhow::bail!("Invalid MANGOBOX_COOKIE_SECURE: {other}"),
        };

        let default_ingress_mode = match read_var_or_file(vars, "MANGOBOX_DEFAULT_INGRESS_MODE")?
            .filter(|s| !s.is_empty())
        {
            Some(s) => IngressMode::parse(&s)
                .ok_or_else(|| anyhow::anyhow!("Invalid MANGOBOX_DEFAULT_INGRESS_MODE: {s}"))?,
            None => IngressMode::ManagedPolling,
        };

        let hard_deny_methods = parse_csv_lower(
            &read_var_or_file(vars, "MANGOBOX_HARD_DENY_METHODS")?
                .unwrap_or_else(|| "logOut,close".to_string()),
        );
        let default_allow_methods = parse_csv_lower(
            &read_var_or_file(vars, "MANGOBOX_DEFAULT_ALLOW_METHODS")?
                .unwrap_or_else(|| "*".to_string()),
        );
        let default_deny_methods = parse_csv_lower(
            &read_var_or_file(vars, "MANGOBOX_DEFAULT_DENY_METHODS")?
                .unwrap_or_else(|| "logOut,close".to_string()),
        );

        let bootstrap_bots = match read_var_or_file(vars, "MANGOBOX_BOOTSTRAP_BOTS")?
            .filter(|s| !s.trim().is_empty())
        {
            Some(json) => serde_json::from_str::<Vec<BootstrapBotConfig>>(&json)
                .with_context(|| "Failed to parse MANGOBOX_BOOTSTRAP_BOTS JSON")?,
            None => Vec::new(),
        };

        Ok(Self {
            telegram_api_id,
            telegram_api_hash,
            disable_supervisor,
            upstream_url: read_var_or_file(vars, "MANGOBOX_UPSTREAM_URL")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "http://127.0.0.1:8081".to_string())
                .trim_end_matches('/')
                .to_string(),
            tg_bin: PathBuf::from(
                read_var_or_file(vars, "MANGOBOX_TG_BIN")?
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "/usr/local/bin/telegram-bot-api".to_string()),
            ),
            tg_verbosity: parse_num(vars, "MANGOBOX_TG_VERBOSITY", 1)?,
            tg_max_webhook_connections: parse_num(vars, "MANGOBOX_TG_MAX_WEBHOOK_CONNECTIONS", 40)?,
            tg_extra_args: read_var_or_file(vars, "MANGOBOX_TG_EXTRA_ARGS")?.unwrap_or_default(),

            listen_addr: read_var_or_file(vars, "MANGOBOX_LISTEN_ADDR")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "0.0.0.0:8080".to_string()),
            admin_listen_addr: read_var_or_file(vars, "MANGOBOX_ADMIN_LISTEN_ADDR")?
                .filter(|s| !s.is_empty()),
            public_base_url: read_var_or_file(vars, "MANGOBOX_PUBLIC_BASE_URL")?
                .unwrap_or_default()
                .trim_end_matches('/')
                .to_string(),
            trust_proxy: parse_bool(vars, "MANGOBOX_TRUST_PROXY", true)?,
            disable_admin_ui: parse_bool(vars, "MANGOBOX_DISABLE_ADMIN_UI", false)?,
            data_dir,
            db_path,
            tg_data_dir,
            temp_dir,
            log_format,
            log_level: read_var_or_file(vars, "MANGOBOX_LOG_LEVEL")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "info".to_string()),
            metrics_enabled: parse_bool(vars, "MANGOBOX_METRICS_ENABLED", true)?,
            shutdown_grace_secs: parse_num(vars, "MANGOBOX_SHUTDOWN_GRACE_SECS", 8)?,

            admin_user: read_var_or_file(vars, "MANGOBOX_ADMIN_USER")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "admin".to_string()),
            admin_password: read_var_or_file(vars, "MANGOBOX_ADMIN_PASSWORD")?
                .filter(|s| !s.is_empty()),
            admin_api_key: read_var_or_file(vars, "MANGOBOX_ADMIN_API_KEY")?
                .filter(|s| !s.is_empty()),
            master_key: read_var_or_file(vars, "MANGOBOX_MASTER_KEY")?.filter(|s| !s.is_empty()),
            cookie_secure,
            session_ttl_hours: parse_num(vars, "MANGOBOX_SESSION_TTL_HOURS", 24)?,
            login_max_attempts_per_min: parse_num(vars, "MANGOBOX_LOGIN_MAX_ATTEMPTS_PER_MIN", 5)?,
            hard_deny_methods,
            default_ingress_mode,
            default_allow_methods,
            default_deny_methods,
            default_rate_limit_rps: parse_num(vars, "MANGOBOX_DEFAULT_RATE_LIMIT_RPS", 0)?,
            default_rate_limit_burst: parse_num(vars, "MANGOBOX_DEFAULT_RATE_LIMIT_BURST", 5)?,
            chat_check_max_multipart_mb: parse_num(
                vars,
                "MANGOBOX_CHAT_CHECK_MAX_MULTIPART_MB",
                10,
            )?,
            update_queue_size: parse_num(vars, "MANGOBOX_UPDATE_QUEUE_SIZE", 1000)?,
            max_poll_timeout_secs: parse_num(vars, "MANGOBOX_MAX_POLL_TIMEOUT_SECS", 50)?,
            webhook_delivery_timeout_secs: parse_num(
                vars,
                "MANGOBOX_WEBHOOK_DELIVERY_TIMEOUT_SECS",
                10,
            )?,
            webhook_max_retries: parse_num(vars, "MANGOBOX_WEBHOOK_MAX_RETRIES", 3)?,
            recent_updates_buffer: parse_num(vars, "MANGOBOX_RECENT_UPDATES_BUFFER", 100)?,
            file_cache_ttl_hours: parse_num(vars, "MANGOBOX_FILE_CACHE_TTL_HOURS", 168)?,
            file_cache_max_mb: parse_num(vars, "MANGOBOX_FILE_CACHE_MAX_MB", 4096)?,
            janitor_interval_mins: parse_num(vars, "MANGOBOX_JANITOR_INTERVAL_MINS", 30)?,
            audit_max_rows: parse_num(vars, "MANGOBOX_AUDIT_MAX_ROWS", 5000)?,
            bootstrap_bots,

            backup_tg_enabled: parse_bool(vars, "MANGOBOX_BACKUP_TG_ENABLED", false)?,
            backup_tg_bot_id: parse_opt_num(vars, "MANGOBOX_BACKUP_TG_BOT_ID")?,
            backup_tg_chat_id: parse_opt_num(vars, "MANGOBOX_BACKUP_TG_CHAT_ID")?,
            backup_tg_thread_id: parse_opt_num(vars, "MANGOBOX_BACKUP_TG_THREAD_ID")?,
            backup_tg_interval_hours: parse_num(vars, "MANGOBOX_BACKUP_TG_INTERVAL_HOURS", 24)?,

            asn_lookup_enabled: parse_bool(vars, "MANGOBOX_ASN_LOOKUP_ENABLED", true)?,
            asn_lookup_url: read_var_or_file(vars, "MANGOBOX_ASN_LOOKUP_URL")?
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "https://api.iptoasn.com/v1/as/ip/{ip}".to_string()),
            auto_block_on_blacklist: parse_bool(vars, "MANGOBOX_AUTO_BLOCK_ON_BLACKLIST", true)?,
            security_alerts_tg_enabled: parse_bool(vars, "MANGOBOX_ALERT_TG_ENABLED", true)?,
            report_tg_enabled: parse_bool(vars, "MANGOBOX_REPORT_TG_ENABLED", false)?,
            report_tg_bot_id: parse_opt_num(vars, "MANGOBOX_REPORT_TG_BOT_ID")?,
            report_tg_chat_id: parse_opt_num(vars, "MANGOBOX_REPORT_TG_CHAT_ID")?,
            report_tg_thread_id: parse_opt_num(vars, "MANGOBOX_REPORT_TG_THREAD_ID")?,
            report_tg_hour_utc: parse_num::<u8>(vars, "MANGOBOX_REPORT_TG_HOUR_UTC", 0)?.min(23),
        })
    }

    /// Build a safe default configuration for tests (supervisor disabled).
    pub fn test_default(data_dir: PathBuf, upstream_url: String) -> Self {
        let tg_data_dir = data_dir.join("tg-api");
        let temp_dir = data_dir.join("tmp");
        let db_path = data_dir.join("mangobox.db");
        Self {
            telegram_api_id: Some(12345),
            telegram_api_hash: Some("testhash".to_string()),
            disable_supervisor: true,
            upstream_url: upstream_url.trim_end_matches('/').to_string(),
            tg_bin: PathBuf::from("/usr/local/bin/telegram-bot-api"),
            tg_verbosity: 1,
            tg_max_webhook_connections: 40,
            tg_extra_args: String::new(),
            listen_addr: "127.0.0.1:0".to_string(),
            admin_listen_addr: None,
            public_base_url: "https://example.test".to_string(),
            trust_proxy: true,
            disable_admin_ui: false,
            data_dir,
            db_path,
            tg_data_dir,
            temp_dir,
            log_format: LogFormat::Pretty,
            log_level: "info".to_string(),
            metrics_enabled: true,
            shutdown_grace_secs: 2,
            admin_user: "admin".to_string(),
            admin_password: Some("test-password-123".to_string()),
            admin_api_key: Some("test-api-key".to_string()),
            master_key: None,
            cookie_secure: CookieSecureMode::False,
            session_ttl_hours: 24,
            login_max_attempts_per_min: 100,
            hard_deny_methods: vec!["logout".to_string(), "close".to_string()],
            default_ingress_mode: IngressMode::ManagedPolling,
            default_allow_methods: vec!["*".to_string()],
            default_deny_methods: vec!["logout".to_string(), "close".to_string()],
            default_rate_limit_rps: 0,
            default_rate_limit_burst: 5,
            chat_check_max_multipart_mb: 10,
            update_queue_size: 1000,
            max_poll_timeout_secs: 50,
            webhook_delivery_timeout_secs: 2,
            webhook_max_retries: 2,
            recent_updates_buffer: 100,
            file_cache_ttl_hours: 168,
            file_cache_max_mb: 4096,
            janitor_interval_mins: 30,
            audit_max_rows: 5000,
            bootstrap_bots: Vec::new(),
            backup_tg_enabled: false,
            backup_tg_bot_id: None,
            backup_tg_chat_id: None,
            backup_tg_thread_id: None,
            backup_tg_interval_hours: 24,
            asn_lookup_enabled: false,
            asn_lookup_url: "https://api.iptoasn.com/v1/as/ip/{ip}".to_string(),
            auto_block_on_blacklist: true,
            security_alerts_tg_enabled: true,
            report_tg_enabled: false,
            report_tg_bot_id: None,
            report_tg_chat_id: None,
            report_tg_thread_id: None,
            report_tg_hour_utc: 0,
        }
    }
}

/// Read `<NAME>_FILE` (if present and non-empty) or `<NAME>`.
pub fn read_var_or_file(vars: &HashMap<String, String>, name: &str) -> Result<Option<String>> {
    let file_key = format!("{name}_FILE");
    if let Some(path) = vars
        .get(&file_key)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read secret file {file_key}={path}"))?;
        return Ok(Some(content.trim().to_string()));
    }
    Ok(vars.get(name).map(|s| s.trim().to_string()))
}

fn parse_bool(vars: &HashMap<String, String>, name: &str, default: bool) -> Result<bool> {
    match read_var_or_file(vars, name)? {
        Some(v) if !v.is_empty() => match v.to_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            _ => anyhow::bail!("Invalid boolean for {name}: {v}"),
        },
        _ => Ok(default),
    }
}

fn parse_num<T>(vars: &HashMap<String, String>, name: &str, default: T) -> Result<T>
where
    T: std::str::FromStr,
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    match read_var_or_file(vars, name)? {
        Some(v) if !v.is_empty() => v
            .parse::<T>()
            .map_err(|e| anyhow::anyhow!("Invalid value for {name} ({v}): {e}")),
        _ => Ok(default),
    }
}

fn parse_opt_num<T>(vars: &HashMap<String, String>, name: &str) -> Result<Option<T>>
where
    T: std::str::FromStr,
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    match read_var_or_file(vars, name)? {
        Some(v) if !v.is_empty() => v
            .parse::<T>()
            .map(Some)
            .map_err(|e| anyhow::anyhow!("Invalid value for {name} ({v}): {e}")),
        _ => Ok(None),
    }
}

pub fn parse_csv_lower(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_file_secret_and_defaults() {
        let mut f = NamedTempFile::new().unwrap();
        writeln!(f, "  super-secret-hash  ").unwrap();

        let mut vars = HashMap::new();
        vars.insert("TELEGRAM_API_ID".into(), "99999".into());
        vars.insert(
            "TELEGRAM_API_HASH_FILE".into(),
            f.path().to_string_lossy().into_owned(),
        );
        vars.insert("MANGOBOX_HARD_DENY_METHODS".into(), "logOut, Close ".into());

        let cfg = AppConfig::from_map(&vars).unwrap();
        assert_eq!(cfg.telegram_api_id, Some(99999));
        assert_eq!(cfg.telegram_api_hash.as_deref(), Some("super-secret-hash"));
        assert_eq!(cfg.hard_deny_methods, vec!["logout", "close"]);
        assert_eq!(cfg.listen_addr, "0.0.0.0:8080");
        assert!(!cfg.disable_supervisor);
    }

    #[test]
    fn test_supervisor_required_vars() {
        let vars = HashMap::new();
        assert!(AppConfig::from_map(&vars).is_err());

        let mut vars2 = HashMap::new();
        vars2.insert("MANGOBOX_DISABLE_SUPERVISOR".into(), "true".into());
        let cfg = AppConfig::from_map(&vars2).unwrap();
        assert!(cfg.disable_supervisor);
    }
}
