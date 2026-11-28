-- Scheduled SQLite backup to Telegram channel/chat configuration (singleton row id = 1)
CREATE TABLE IF NOT EXISTS telegram_backup_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    enabled INTEGER NOT NULL DEFAULT 0,
    bot_id INTEGER REFERENCES bots(id) ON DELETE SET NULL,
    chat_id INTEGER,
    message_thread_id INTEGER,
    interval_hours INTEGER NOT NULL DEFAULT 24,
    last_run_at TEXT,
    last_status TEXT NOT NULL DEFAULT '',
    last_error TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

INSERT OR IGNORE INTO telegram_backup_config (
    id, enabled, bot_id, chat_id, message_thread_id, interval_hours, last_run_at, last_status, last_error, updated_at
) VALUES (1, 0, NULL, NULL, NULL, 24, NULL, '', '', '');
