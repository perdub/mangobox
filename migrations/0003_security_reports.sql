-- Per-token IP/ASN allowlists & automatic lockdown on blacklisted events
ALTER TABLE virtual_tokens ADD COLUMN allowed_ips TEXT NOT NULL DEFAULT '[]';
ALTER TABLE virtual_tokens ADD COLUMN allowed_asns TEXT NOT NULL DEFAULT '[]';
ALTER TABLE virtual_tokens ADD COLUMN auto_block_on_blacklist INTEGER NOT NULL DEFAULT 0;

-- Client network telemetry on audit logs
ALTER TABLE audit_logs ADD COLUMN client_ip TEXT NOT NULL DEFAULT '';
ALTER TABLE audit_logs ADD COLUMN client_host TEXT NOT NULL DEFAULT '';
ALTER TABLE audit_logs ADD COLUMN client_asn INTEGER;
ALTER TABLE audit_logs ADD COLUMN client_as_name TEXT NOT NULL DEFAULT '';
ALTER TABLE audit_logs ADD COLUMN client_country TEXT NOT NULL DEFAULT '';
ALTER TABLE audit_logs ADD COLUMN direction TEXT NOT NULL DEFAULT 'outbound';

CREATE INDEX IF NOT EXISTS idx_audit_logs_ts_decision ON audit_logs(timestamp DESC, decision);

-- Observed client IPs, hostnames, ASNs, update senders, and webhook destinations
CREATE TABLE IF NOT EXISTS observed_hosts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ip TEXT NOT NULL,
    hostname TEXT NOT NULL DEFAULT '',
    asn INTEGER,
    as_name TEXT NOT NULL DEFAULT '',
    country TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL,
    bot_id_key INTEGER NOT NULL DEFAULT 0,
    token_id_key INTEGER NOT NULL DEFAULT 0,
    last_method TEXT NOT NULL DEFAULT '',
    last_target TEXT NOT NULL DEFAULT '',
    request_count INTEGER NOT NULL DEFAULT 1,
    blocked_count INTEGER NOT NULL DEFAULT 0,
    first_seen_at TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    UNIQUE(ip, role, bot_id_key, token_id_key)
);

CREATE INDEX IF NOT EXISTS idx_observed_hosts_last_seen ON observed_hosts(last_seen_at DESC);
CREATE INDEX IF NOT EXISTS idx_observed_hosts_role ON observed_hosts(role, request_count DESC);

-- Telegram security alerts & daily PDF report configuration (singleton row id = 1)
CREATE TABLE IF NOT EXISTS telegram_security_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    alerts_enabled INTEGER NOT NULL DEFAULT 1,
    daily_report_enabled INTEGER NOT NULL DEFAULT 0,
    bot_id INTEGER REFERENCES bots(id) ON DELETE SET NULL,
    chat_id INTEGER,
    message_thread_id INTEGER,
    report_hour_utc INTEGER NOT NULL DEFAULT 0,
    last_report_at TEXT,
    last_report_status TEXT NOT NULL DEFAULT '',
    last_report_error TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

INSERT OR IGNORE INTO telegram_security_config (
    id, alerts_enabled, daily_report_enabled, bot_id, chat_id, message_thread_id, report_hour_utc,
    last_report_at, last_report_status, last_report_error, updated_at
) VALUES (1, 1, 0, NULL, NULL, NULL, 0, NULL, '', '', '');
