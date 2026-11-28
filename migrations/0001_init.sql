-- MangoBox initial SQLite schema
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS admin_users (
    username TEXT PRIMARY KEY,
    password_hash TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY,
    username TEXT NOT NULL REFERENCES admin_users(username) ON DELETE CASCADE,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);

CREATE TABLE IF NOT EXISTS bots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tg_bot_id INTEGER NOT NULL UNIQUE,
    name TEXT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    real_token_enc BLOB NOT NULL,
    ingress_mode TEXT NOT NULL DEFAULT 'managed_polling',
    webhook_secret TEXT NOT NULL,
    last_update_offset INTEGER NOT NULL DEFAULT 0,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS virtual_tokens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    bot_id INTEGER NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    token_prefix TEXT NOT NULL,
    allow_methods TEXT NOT NULL DEFAULT '["*"]',
    deny_methods TEXT NOT NULL DEFAULT '["logOut","close"]',
    allowed_chat_ids TEXT NOT NULL DEFAULT '[]',
    allow_file_download INTEGER NOT NULL DEFAULT 1,
    rate_limit_rps INTEGER NOT NULL DEFAULT 0,
    rate_limit_burst INTEGER NOT NULL DEFAULT 5,
    allow_updates INTEGER NOT NULL DEFAULT 1,
    update_mode TEXT NOT NULL DEFAULT 'fanout',
    routing_group TEXT NOT NULL DEFAULT '',
    filter_update_types TEXT NOT NULL DEFAULT '[]',
    filter_chat_ids TEXT NOT NULL DEFAULT '[]',
    filter_user_ids TEXT NOT NULL DEFAULT '[]',
    filter_command_prefixes TEXT NOT NULL DEFAULT '[]',
    filter_callback_prefixes TEXT NOT NULL DEFAULT '[]',
    virtual_webhook_url TEXT NOT NULL DEFAULT '',
    virtual_webhook_secret TEXT NOT NULL DEFAULT '',
    virtual_webhook_allowed_updates TEXT NOT NULL DEFAULT '[]',
    last_webhook_error TEXT NOT NULL DEFAULT '',
    last_webhook_error_at TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    last_used_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_virtual_tokens_bot_id ON virtual_tokens(bot_id);

CREATE TABLE IF NOT EXISTS audit_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp TEXT NOT NULL,
    bot_id INTEGER,
    virtual_token_id INTEGER,
    method TEXT NOT NULL,
    status_code INTEGER NOT NULL,
    decision TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    detail TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_timestamp ON audit_logs(timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_bot_id ON audit_logs(bot_id);
CREATE INDEX IF NOT EXISTS idx_audit_logs_token_id ON audit_logs(virtual_token_id);
