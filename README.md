# MangoBox

**English** | **[Русский](README.ru.md)**

**Self-hosted Telegram Bot API Gateway, Ingress & Multi-Instance Update Router.**

MangoBox sits between your bot applications and Telegram by wrapping the official Local [`telegram-bot-api`](https://core.telegram.org/bots/api#using-a-local-bot-api-server) server inside a single hardened Rust container. Your bot services never see real Telegram bot tokens — instead, they authenticate with scoped **virtual tokens** (`<tg_bot_id>:vt_<random>`) that work as drop-in replacements in `aiogram`, `python-telegram-bot`, `grammY`, and `Telegraf`.

---

## Key Features

- **Secret Isolation & Encryption at Rest**: Real Telegram tokens are encrypted with **AES-256-GCM** in SQLite (`MasterCipher`), masked in the Admin UI, and automatically scrubbed from logs and upstream error messages.
- **Drop-in Virtual Tokens**: Formatted as `<tg_bot_id>:vt_<random>` so standard Telegram Bot API client libraries validate and route requests (`POST /bot<virtual_token>/<method>`) with zero SDK changes.
- **Fine-Grained RBAC & Rate Limiting**:
  - Per-token glob-matched `allow_methods` / `deny_methods` plus a global `MANGOBOX_HARD_DENY_METHODS` guard (`logOut,close` by default).
  - `allowed_chat_ids` enforcement across JSON, URL-encoded forms, and multipart uploads.
  - File download gating (`allow_file_download`) and per-token token-bucket rate limiting (`rate_limit_rps`, `rate_limit_burst`).
- **Transparent 2 GB Local Bot API**: Supervises the official C++ `telegram-bot-api` child process (`--local`), automatically restarting with backoff and streaming local files via `/file/bot<virtual_token>/<file_path>` without leaking real file paths or tokens.
- **Update Ingress & Multi-Instance Router**:
  - Decouples upstream Telegram ingress (`managed_polling`, `managed_webhook`, `passthrough`) from downstream delivery (`getUpdates` long-polling or virtual webhooks).
  - Supports **Fanout**, **Round Robin**, **Sticky Chat** (`routing_group`), and **None** (send-only) modes with update filters (update types, chat IDs, user IDs, `/command` prefixes, and `callback_data` prefixes).
- **Live Update Inspector & Replay**: Embedded React Admin UI (`/admin/`) with real-time update stream inspection, one-click update replay to a specific virtual token or all matching tokens, and audit log filtering.
- **Single Hardened Container**: Multi-stage Alpine image running non-root (`101:101`) with `read_only: true`, `cap_drop: ALL`, `no-new-privileges:true`, `/healthz`, `/readyz`, and Prometheus `/metrics`.

---

## Telegram API Documentation

- **Obtain API ID & API Hash**: [https://my.telegram.org/apps](https://my.telegram.org/apps)
- **Guide to Obtaining `api_id`**: [https://core.telegram.org/api/obtaining_api_id](https://core.telegram.org/api/obtaining_api_id)
- **Telegram Bot API Reference**: [https://core.telegram.org/bots/api](https://core.telegram.org/bots/api)
- **Using a Local Bot API Server**: [https://core.telegram.org/bots/api#using-a-local-bot-api-server](https://core.telegram.org/bots/api#using-a-local-bot-api-server)

---

## Quick Start

### Option 1: Docker Compose (Recommended)

1. **Create `.env` from the example file**:

   ```bash
   cp .env.example .env
   ```

2. **Set your Telegram API credentials** in `.env` (from [https://my.telegram.org/apps](https://my.telegram.org/apps)):

   ```env
   TELEGRAM_API_ID=12345678
   TELEGRAM_API_HASH=0123456789abcdef0123456789abcdef
   # Optional: set a fixed admin password (otherwise a random password is logged on first boot)
   MANGOBOX_ADMIN_PASSWORD=change-me-strong-password
   ```

3. **Start MangoBox** (uses the included hardened `docker-compose.yml` or `ghcr.io/perdub/mangobox:main`):

   ```bash
   docker compose up -d
   ```

### Option 2: Single `docker run` Command

```bash
docker run -d \
  --name mangobox \
  --restart unless-stopped \
  --read-only \
  --cap-drop=ALL \
  --security-opt=no-new-privileges:true \
  --tmpfs /tmp:rw,noexec,nosuid,size=256m \
  --tmpfs /tmp/telegram-bot-api:rw,noexec,nosuid,uid=101,gid=101,size=512m \
  -v mangobox_data:/data \
  -p 8080:8080 \
  -e TELEGRAM_API_ID=12345678 \
  -e TELEGRAM_API_HASH=0123456789abcdef0123456789abcdef \
  -e MANGOBOX_ADMIN_PASSWORD=change-me-strong-password \
  ghcr.io/perdub/mangobox:main
```

> **Note:** Only port `8080` needs to be exposed (`8081` is used internally on `127.0.0.1` by `telegram-bot-api`). If accessing the Admin UI over plain HTTP (e.g. local LAN without TLS), set `-e MANGOBOX_COOKIE_SECURE=false` or access via `http://localhost:8080/admin/`.

### Opening the Admin UI

- Visit `http://localhost:8080/admin/` (supports **EN | RU** language switching).
- If you did not set `MANGOBOX_ADMIN_PASSWORD`, retrieve the generated password from logs:
  ```bash
  docker logs mangobox | grep "Generated initial admin credentials"
  ```
- Register your bot in the **Bots** tab and issue one or more scoped **Virtual Tokens** in the **Tokens** tab.

---

## Migrating an Existing Bot from Cloud Bot API

Before a Local Bot API server (`telegram-bot-api --local`) can handle requests for a bot that previously ran against `https://api.telegram.org`, Telegram requires calling [`logOut`](https://core.telegram.org/bots/api#logout) on the Cloud Bot API once (followed by a ~10 minute cooldown enforced by Telegram on re-login in some cases, though local server login usually works immediately after `logOut`).

In MangoBox you can do this safely without exposing your real token:

- **Via Admin UI**: Open **Bots** -> click **Cloud LogOut** on your bot card.
- **Via Admin API**:
  ```bash
  curl -X POST "http://localhost:8080/admin/api/bots/1/logout-cloud" \
    -H "Authorization: Bearer $MANGOBOX_ADMIN_API_KEY"
  ```

---

## Client Integration Examples

Point your existing Telegram Bot API client at MangoBox (`http://localhost:8080` or your reverse-proxied URL) and pass the **Virtual Token** instead of the real token.

### `aiogram` 3 (Python)

```python
from aiogram import Bot, Dispatcher
from aiogram.client.session.aiohttp import AiohttpSession
from aiogram.client.telegram import TelegramAPIServer

session = AiohttpSession(
    api=TelegramAPIServer.from_base("http://localhost:8080")
)
bot = Bot(token="123456789:vt_your_virtual_token", session=session)
dp = Dispatcher()
```

### `python-telegram-bot` (Python)

```python
from telegram.ext import ApplicationBuilder

app = (
    ApplicationBuilder()
    .token("123456789:vt_your_virtual_token")
    .base_url("http://localhost:8080/bot")
    .base_file_url("http://localhost:8080/file/bot")
    .build()
)
```

### `grammY` (TypeScript / Node.js)

```ts
import { Bot } from "grammy";

const bot = new Bot("123456789:vt_your_virtual_token", {
  client: {
    apiRoot: "http://localhost:8080",
  },
});
```

---

## Update Routing & Multi-Instance Delivery

MangoBox separates **how updates enter the gateway** (per-bot `ingress_mode`) from **how updates reach each virtual token** (`update_mode` + filters).

### Bot Ingress Modes

| Mode | Description |
| :--- | :--- |
| `managed_polling` | MangoBox runs a single upstream `getUpdates` long-poller against `telegram-bot-api` and persists `last_update_offset` in SQLite. Clients call virtual `getUpdates` or receive virtual webhooks without fighting over Telegram's single-poller lock. |
| `managed_webhook` | MangoBox registers `POST <MANGOBOX_PUBLIC_BASE_URL>/tg-webhook/<bot_id>` with a constant-time verified `X-Telegram-Bot-Api-Secret-Token` on `telegram-bot-api`, then routes incoming updates to virtual tokens. |
| `passthrough` | Disables managed ingestion for the bot and forwards `getUpdates`, `setWebhook`, `deleteWebhook`, and `getWebhookInfo` directly to `telegram-bot-api` (blocked unless the token also satisfies RBAC). |

### Virtual Token Delivery Modes

| `update_mode` | Behavior |
| :--- | :--- |
| `fanout` | Every enabled token with `allow_updates=true` whose filters match receives a copy of the update. |
| `round_robin` | Tokens sharing the same `routing_group` alternate receiving each matching update (load-balanced workers). |
| `sticky_chat` | Updates with the same `chat_id` hash deterministically to the same token within a `routing_group` (session affinity). |
| `none` | Send-only token: never receives updates even if `allow_updates=true`. |

#### Example: Local Dev Laptop Polling Alongside Production

1. Keep your bot in `managed_polling` (or `managed_webhook`).
2. Issue a **production** virtual token (`prod-worker`) with `update_mode=fanout` (or `round_robin` across replicas) and a virtual webhook or `getUpdates`.
3. Issue a **developer** virtual token (`dev-laptop`) with `update_mode=fanout`, `filter_chat_ids=[your_test_chat_id]` (or `filter_command_prefixes=["/debug"]`), and `allow_methods=["sendMessage","getMe","getUpdates"]`.
4. Run your bot locally on your laptop using `dev-laptop` and `getUpdates` — you get live updates for your test chat without disrupting production traffic or touching the real bot token.

---

## Configuration Reference

Every environment variable supports Docker Secrets via `<NAME>_FILE` (for example, `TELEGRAM_API_HASH_FILE=/run/secrets/telegram_api_hash`). When `<NAME>_FILE` is set and non-empty, MangoBox reads and trims the file content instead of `<NAME>`.

| Variable | Default | Description |
| :--- | :--- | :--- |
| `TELEGRAM_API_ID` | *(required\*)* | Telegram App `api_id` from [my.telegram.org/apps](https://my.telegram.org/apps). |
| `TELEGRAM_API_HASH` | *(required\*)* | Telegram App `api_hash` from [my.telegram.org/apps](https://my.telegram.org/apps). |
| `MANGOBOX_DISABLE_SUPERVISOR` | `false` | Disable supervising the child `telegram-bot-api` process (\*exempts `TELEGRAM_API_*`). |
| `MANGOBOX_UPSTREAM_URL` | `http://127.0.0.1:8081` | Upstream `telegram-bot-api` base URL. |
| `MANGOBOX_TG_BIN` | `/usr/local/bin/telegram-bot-api` | Path to the `telegram-bot-api` executable. |
| `MANGOBOX_TG_VERBOSITY` | `1` | `--verbosity` flag passed to `telegram-bot-api`. |
| `MANGOBOX_TG_MAX_WEBHOOK_CONNECTIONS` | `40` | `--max-webhook-connections` flag passed to `telegram-bot-api`. |
| `MANGOBOX_TG_EXTRA_ARGS` | `""` | Extra whitespace-separated flags passed to `telegram-bot-api`. |
| `MANGOBOX_LISTEN_ADDR` | `0.0.0.0:8080` | Primary HTTP listen address (proxy, `/tg-webhook/*`, `/healthz`, `/readyz`, and Admin UI/metrics if unsplit). |
| `MANGOBOX_ADMIN_LISTEN_ADDR` | *(unset)* | Optional dedicated listen address for `/admin/*` and `/metrics` (isolates Admin UI from public traffic). |
| `MANGOBOX_PUBLIC_BASE_URL` | `""` | Public HTTPS base URL used to construct `/tg-webhook/{bot_id}` in `managed_webhook` mode. |
| `MANGOBOX_TRUST_PROXY` | `true` | Trust `X-Forwarded-For` and `X-Forwarded-Proto` headers from a reverse proxy. |
| `MANGOBOX_DISABLE_ADMIN_UI` | `false` | Disable serving the embedded React UI at `/admin/` (Admin API remains available unless split). |
| `MANGOBOX_DATA_DIR` | `/data` | Persistent data directory. |
| `MANGOBOX_DB_PATH` | `<data_dir>/mangobox.db` | SQLite database file path. |
| `MANGOBOX_TG_DATA_DIR` | `<data_dir>/tg-api` | Persistent directory passed to `telegram-bot-api --dir`. |
| `MANGOBOX_TEMP_DIR` | `/tmp/telegram-bot-api` | Temporary directory passed to `telegram-bot-api --temp-dir`. |
| `MANGOBOX_LOG_FORMAT` | `pretty` | Log output format: `pretty` or `json`. |
| `MANGOBOX_LOG_LEVEL` | `info` | `tracing_subscriber` filter level (overridden by `RUST_LOG` if set). |
| `MANGOBOX_METRICS_ENABLED` | `true` | Enable Prometheus exposition endpoint at `GET /metrics`. |
| `MANGOBOX_SHUTDOWN_GRACE_SECS` | `8` | Graceful HTTP shutdown timeout in seconds. |
| `MANGOBOX_ADMIN_USER` | `admin` | Admin Web UI login username. |
| `MANGOBOX_ADMIN_PASSWORD` | *(auto-generated)* | Admin password; if unset on first boot, a random password is generated and logged once. |
| `MANGOBOX_ADMIN_API_KEY` | *(unset)* | Optional static `Authorization: Bearer <key>` credential for `/admin/api/*`. |
| `MANGOBOX_MASTER_KEY` | *(auto-generated)* | AES-256-GCM key (64-hex, base64, or passphrase); persisted to `<data_dir>/.master_key` (`0600`) if unset. |
| `MANGOBOX_COOKIE_SECURE` | `auto` | Session cookie `Secure` flag: `auto`, `true`, or `false`. |
| `MANGOBOX_SESSION_TTL_HOURS` | `24` | Admin Web UI session TTL in hours. |
| `MANGOBOX_LOGIN_MAX_ATTEMPTS_PER_MIN` | `5` | Max login attempts per client IP per minute. |
| `MANGOBOX_HARD_DENY_METHODS` | `logOut,close` | Comma-separated methods unconditionally blocked across all virtual tokens. |
| `MANGOBOX_DEFAULT_INGRESS_MODE` | `managed_polling` | Default ingress mode for new bots (`managed_polling`, `managed_webhook`, `passthrough`). |
| `MANGOBOX_DEFAULT_ALLOW_METHODS` | `*` | Default `allow_methods` CSV for newly created virtual tokens. |
| `MANGOBOX_DEFAULT_DENY_METHODS` | `logOut,close` | Default `deny_methods` CSV for newly created virtual tokens. |
| `MANGOBOX_DEFAULT_RATE_LIMIT_RPS` | `0` | Default per-token requests/sec limit (`0` = unlimited). |
| `MANGOBOX_DEFAULT_RATE_LIMIT_BURST` | `5` | Default per-token burst capacity. |
| `MANGOBOX_CHAT_CHECK_MAX_MULTIPART_MB` | `10` | Max multipart upload size (MB) buffered to inspect `chat_id` when `allowed_chat_ids` is configured. |
| `MANGOBOX_UPDATE_QUEUE_SIZE` | `1000` | Per-token in-memory `getUpdates` queue capacity. |
| `MANGOBOX_MAX_POLL_TIMEOUT_SECS` | `50` | Maximum long-poll `timeout` (seconds) accepted on virtual `getUpdates`. |
| `MANGOBOX_WEBHOOK_DELIVERY_TIMEOUT_SECS` | `10` | Timeout (seconds) for delivering updates to virtual webhook URLs. |
| `MANGOBOX_WEBHOOK_MAX_RETRIES` | `3` | Retry count for failed virtual webhook deliveries. |
| `MANGOBOX_RECENT_UPDATES_BUFFER` | `100` | Per-bot recent updates ring buffer size for the Live Inspector & Replay. |
| `MANGOBOX_FILE_CACHE_TTL_HOURS` | `168` | Maximum file age (hours) before background janitor cleanup in `MANGOBOX_TG_DATA_DIR`. |
| `MANGOBOX_FILE_CACHE_MAX_MB` | `4096` | Maximum disk budget (MB) for `MANGOBOX_TG_DATA_DIR` before janitor prunes oldest files. |
| `MANGOBOX_JANITOR_INTERVAL_MINS` | `30` | Disk janitor sweep interval in minutes. |
| `MANGOBOX_AUDIT_MAX_ROWS` | `5000` | Maximum number of rows retained in SQLite `audit_logs`. |
| `MANGOBOX_BOOTSTRAP_BOTS` | *(unset)* | Optional JSON array `[{"name":"...","token":"...","ingress_mode":"managed_polling"}]` registered on startup. |
| `MANGOBOX_BACKUP_TG_ENABLED` | `false` | Enable scheduled SQLite backups sent as a document to Telegram. |
| `MANGOBOX_BACKUP_TG_BOT_ID` | *(unset)* | Bot `id` or `tg_bot_id` used to send scheduled SQLite backups. |
| `MANGOBOX_BACKUP_TG_CHAT_ID` | *(unset)* | Target Telegram channel/chat ID (e.g. `-1001234567890`) for backups. |
| `MANGOBOX_BACKUP_TG_THREAD_ID` | *(unset)* | Optional supergroup forum topic (`message_thread_id`) for backups. |
| `MANGOBOX_BACKUP_TG_INTERVAL_HOURS` | `24` | Scheduled Telegram backup interval in hours (`>= 1`). |
| `MANGOBOX_ASN_LOOKUP_ENABLED` | `true` | Enable cached async ASN and reverse-DNS PTR enrichment for caller IPs. |
| `MANGOBOX_ASN_LOOKUP_URL` | `https://api.iptoasn.com/v1/as/ip/{ip}` | JSON ASN lookup endpoint template (`{ip}` placeholder). |
| `MANGOBOX_AUTO_BLOCK_ON_BLACKLIST` | `true` | Default `auto_block_on_blacklist` flag for newly created virtual tokens (auto-disables key on blacklisted methods + sends Telegram alert). |
| `MANGOBOX_ALERT_TG_ENABLED` | `true` | Enable instant Telegram security alerts on token lockdown or IP/ASN denials. |
| `MANGOBOX_REPORT_TG_ENABLED` | `false` | Enable scheduled daily 24h traffic & security PDF reports sent to Telegram. |
| `MANGOBOX_REPORT_TG_BOT_ID` | *(unset)* | Optional override bot `id` / `tg_bot_id` for alerts & PDF reports (defaults to backup bot). |
| `MANGOBOX_REPORT_TG_CHAT_ID` | *(unset)* | Optional override chat/channel ID for alerts & PDF reports (defaults to backup chat). |
| `MANGOBOX_REPORT_TG_THREAD_ID` | *(unset)* | Optional supergroup topic ID for alerts & PDF reports. |
| `MANGOBOX_REPORT_TG_HOUR_UTC` | `0` | UTC hour (`0`–`23`) to send the daily 24h PDF report. |

---

## Security Architecture & Observability

### Security Model

- **Cryptography**:
  - Bot tokens are encrypted with **AES-256-GCM** using random 96-bit nonces (`MasterCipher`).
  - Virtual tokens are stored only as **SHA-256** hashes (`token_hash`) with a short display prefix (`token_prefix`); raw tokens are returned only at creation or rotation.
  - Admin passwords are hashed with **Argon2id**.
- **Web & API Hardening**:
  - Cookie sessions are `HttpOnly`, `SameSite=Strict`, and `Secure` (configurable via `MANGOBOX_COOKIE_SECURE`).
  - Mutating cookie-authenticated requests (`POST`, `PATCH`, `PUT`, `DELETE`) require `X-Requested-With: XMLHttpRequest` for CSRF protection.
  - Login brute-force protection (`MANGOBOX_LOGIN_MAX_ATTEMPTS_PER_MIN`) and constant-time secret comparison (`subtle::ConstantTimeEq`).
  - Split-port deployment via `MANGOBOX_ADMIN_LISTEN_ADDR` keeps `/admin/*` and `/metrics` off the public Bot API / webhook listener.
- **Container Hardening (`docker-compose.yml`)**:
  - Non-root UID/GID `101:101`, `read_only: true` root filesystem, `cap_drop: [ALL]`, `no-new-privileges:true`, and bounded `tmpfs` mounts for `/tmp` and `/tmp/telegram-bot-api`.

### Health & Prometheus `/metrics`

- `GET /healthz` — Liveness probe (`200 OK`).
- `GET /readyz` — Readiness probe (`200 OK` when SQLite store is accessible and, if enabled, the `telegram-bot-api` supervisor is running; otherwise `503 Service Unavailable`).
- `GET /metrics` — Prometheus text exposition (`0.0.0.0:8080` or `MANGOBOX_ADMIN_LISTEN_ADDR` when split):
  - `mangobox_uptime_seconds`
  - `mangobox_supervisor_running`
  - `mangobox_supervisor_restarts_total`
  - `mangobox_bots_total`
  - `mangobox_virtual_tokens_total`
  - `mangobox_requests_total`
  - `mangobox_requests_allowed_total`
  - `mangobox_requests_denied_total`
  - `mangobox_requests_rate_limited_total`
  - `mangobox_upstream_errors_total`
  - `mangobox_updates_received_total`
  - `mangobox_updates_dispatched_total`
  - `mangobox_webhook_deliveries_ok_total`
  - `mangobox_webhook_deliveries_err_total`
  - `mangobox_file_downloads_total`
  - `mangobox_audit_dropped_total`
