# MangoBox

**[English](README.md)** | **Русский**

**Self-hosted Telegram Bot API Gateway, Ingress и Multi-Instance Update Router.**

**MangoBox** (`mangobox`) — это высокопроизводительный шлюз на **Rust**, упакованный в **единый минималистичный Docker-контейнер** вместе с официальным локальным сервером [`telegram-bot-api`](https://core.telegram.org/bots/api#using-a-local-bot-api-server) (`--local`, файлы до 2 ГБ). Ваши сервисы и боты больше никогда не видят реальный токен Telegram — вместо него используются **виртуальные токены** (`<tg_bot_id>:vt_<random>`), полностью совместимые с `aiogram`, `python-telegram-bot`, `grammY` и `Telegraf` без единого патча.

---

## Ключевые возможности

- **Изоляция секретов и шифрование (At-Rest):** реальные токены ботов шифруются в SQLite алгоритмом **AES-256-GCM** (`MasterCipher` со случайным 96-битным nonce), маскируются в админ-панели (`123456789:****xyz`) и автоматически вырезаются (`redact`) из логов `telegram-bot-api`, ошибок апстрима и ответов `getFile`.
- **100% совместимые виртуальные токены:** формат `<tg_bot_id>:vt_<32_urlsafe_random>` проходит клиентскую валидацию всех популярных библиотек — достаточно сменить базовый URL API и подставить виртуальный токен.
- **Гибкий Outbound RBAC и Rate Limiting:**
  - Списки `allow_methods` и `deny_methods` с поддержкой glob-масок (`send*`, `get*`) плюс глобальная защита `MANGOBOX_HARD_DENY_METHODS` (по умолчанию `logOut,close`).
  - Ограничение `allowed_chat_ids` с проверкой в query-параметрах, JSON, `application/x-www-form-urlencoded` и `multipart/form-data`.
  - Контроль скачивания файлов (`allow_file_download`) и per-token token-bucket лимитер (`rate_limit_rps`, `rate_limit_burst`) с ответом `429` в формате Telegram JSON (`parameters.retry_after`).
- **Прозрачный Local Bot API (до 2 ГБ):**
  - Встроенный супервизор запускает `telegram-bot-api --local` и автоматически перезапускает его с экспоненциальным backoff.
  - Перехват `getFile` очищает локальный путь от префикса с реальным токеном, а `GET /file/bot<vtoken>/<path>` безопасно стримит файлы до 2 ГБ с поддержкой `Range`-заголовков и строгой защитой от Path Traversal и symlink-побега.
- **Update Ingress и маршрутизация на несколько инстансов:**
  - Отделяет приём апдейтов от Telegram (`managed_polling`, `managed_webhook`, `passthrough`) от доставки клиентам.
  - Работает даже без публичного домена и HTTPS (в режиме `managed_polling`).
  - Режимы маршрутизации: `fanout`, `round_robin`, `sticky_chat` (внутри `routing_group`) и `none` (только отправка).
  - Фильтрация по `filter_update_types`, `filter_chat_ids`, `filter_user_ids`, `filter_command_prefixes` (`/start`, `/admin`) и `filter_callback_prefixes` (`pay:`).
  - Виртуальные `setWebhook`, `deleteWebhook`, `getWebhookInfo` и персональный long-polling `getUpdates` для каждого токена — можно отлаживать dev-бота на ноутбуке параллельно с продом, не сбивая прод-вебхук.
- **Live Update Inspector & Replay:** встроенный React Web UI (`/admin/`) с инспектором последних апдейтов в реальном времени, повторной отправкой (**Replay**) в любой виртуальный токен и журналом аудита.
- **Production-ready контейнер:** multi-stage Alpine образ (77.7 MB включая `telegram-bot-api`), `USER 101:101`, `read_only: true` rootfs, `cap_drop: ALL`, `no-new-privileges`, Janitor авто-очистки медиа-кэша (не трогающий `.binlog` TDLib), Prometheus `/metrics`, `/healthz`, `/readyz` и встроенный `mangobox healthcheck`.

---

## Документация Telegram API

- **Получение `TELEGRAM_API_ID` и `TELEGRAM_API_HASH`:** [https://my.telegram.org/apps](https://my.telegram.org/apps)
- **Гайд по получению `api_id`:** [https://core.telegram.org/api/obtaining_api_id](https://core.telegram.org/api/obtaining_api_id)
- **Справочник Telegram Bot API:** [https://core.telegram.org/bots/api](https://core.telegram.org/bots/api)
- **Использование Local Bot API Server (`--local`, `logOut`, 2 ГБ):** [https://core.telegram.org/bots/api#using-a-local-bot-api-server](https://core.telegram.org/bots/api#using-a-local-bot-api-server)

---

## Быстрый старт

### Вариант 1: Docker Compose (рекомендуется)

1. **Скопируйте `.env.example` в `.env`:**

   ```bash
   cp .env.example .env
   ```

2. **Укажите `TELEGRAM_API_ID` и `TELEGRAM_API_HASH`** (полученные на [my.telegram.org/apps](https://my.telegram.org/apps)):

   ```env
   TELEGRAM_API_ID=12345678
   TELEGRAM_API_HASH=0123456789abcdef0123456789abcdef
   # Опционально: фиксированный пароль администратора (если не задан, сгенерируется 1 раз в логах)
   MANGOBOX_ADMIN_PASSWORD=change-me-strong-password
   ```

3. **Запустите MangoBox через Docker Compose:**

   ```bash
   docker compose up -d
   ```

### Вариант 2: Запуск одной командой `docker run`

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

> **Примечание:** наружу достаточно пробросить только порт `8080` (`8081` используется только внутри контейнера на `127.0.0.1` процессом `telegram-bot-api`). Если открываете админку по HTTP не с `localhost` (без HTTPS), добавьте `-e MANGOBOX_COOKIE_SECURE=false`.

### Вход в админ-панель

- Откройте `http://localhost:8080/admin/` (в интерфейсе есть переключатель языка **EN | RU**).
- Если `MANGOBOX_ADMIN_PASSWORD` не задан, посмотрите сгенерированный пароль в логах первого запуска:
  ```bash
  docker logs mangobox | grep "Generated initial admin credentials"
  ```
- Добавьте бота во вкладке **Боты** и создайте виртуальные токены во вкладке **Токены и роутинг**.

---

## Миграция существующего бота из Cloud Bot API (`logOut`)

Перед переключением бота с облачного `https://api.telegram.org` на локальный сервер `telegram-bot-api --local` необходимо один раз вызвать метод [`logOut`](https://core.telegram.org/bots/api#logout) на облачном сервере Telegram.

В MangoBox это делается безопасно (без раскрытия реального токена в скриптах):

- **Через Web UI:** при добавлении бота отметьте галочку **Call Cloud `logOut`** или нажмите **Cloud LogOut** на карточке существующего бота.
- **Через Admin API:**
  ```bash
  curl -X POST "http://localhost:8080/admin/api/bots/1/logout-cloud" \
    -H "Authorization: Bearer $MANGOBOX_ADMIN_API_KEY"
  ```

---

## Примеры подключения ботов

Укажите адрес MangoBox в качестве базового URL API и используйте **виртуальный токен**:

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

## Приём апдейтов и Multi-Instance маршрутизация

MangoBox разделяет **способ получения апдейтов от Telegram** (`ingress_mode` на уровне бота) и **доставку апдейтов в виртуальные токены** (`update_mode` + фильтры).

### Режимы приёма (`ingress_mode`)

| Режим | Описание |
| :--- | :--- |
| `managed_polling` | MangoBox сам держит один `getUpdates` поллер к `telegram-bot-api` и сохраняет `last_update_offset` в SQLite. Работает без публичного домена и HTTPS; клиенты получают апдейты через виртуальные `getUpdates` или вебхуки. |
| `managed_webhook` | MangoBox регистрирует `POST <MANGOBOX_PUBLIC_BASE_URL>/tg-webhook/<bot_id>` на локальном `telegram-bot-api` с проверкой `X-Telegram-Bot-Api-Secret-Token` (constant-time) и асинхронно маршрутизирует апдейты. |
| `passthrough` | Отключает встроенный роутер апдейтов для бота: `getUpdates`, `setWebhook`, `deleteWebhook`, `getWebhookInfo` идут напрямую в `telegram-bot-api` (при прохождении RBAC). |

### Режимы доставки (`update_mode`)

| Режим | Поведение |
| :--- | :--- |
| `fanout` | Каждый активный токен с `allow_updates=true`, прошедший фильтры, получает копию апдейта. |
| `round_robin` | Токены с одинаковым `routing_group` получают апдейты по очереди (равномерная балансировка реплик). |
| `sticky_chat` | Апдейты с одинаковым `chat_id` детерминированно направляются на одну и ту же реплику внутри `routing_group`. |
| `none` | Токен только на отправку (send-only): не получает входящие апдейты. |

### Пример: локальная разработка на ноутбуке параллельно с продом

1. Оставьте бота в режиме `managed_polling` (или `managed_webhook`).
2. Создайте **prod**-токен (`prod-worker`) с `update_mode=fanout` (или `sticky_chat` в группе) и виртуальным вебхуком.
3. Создайте **dev**-токен (`dev-laptop`) с `update_mode=fanout`, `filter_chat_ids=[ваш_тестовый_chat_id]` (или `filter_command_prefixes=["/debug"]`) и нужными методами в `allow_methods`.
4. Запустите локально на ноутбуке код с токеном `dev-laptop` через `getUpdates` — вы будете получать апдейты только из вашего тестового чата, не мешая продакшену и не зная реального токена.

---

## Переменные окружения и Docker Secrets (`*_FILE`)

Любая переменная поддерживает чтение из файла секрета через суффикс `<NAME>_FILE` (например, `TELEGRAM_API_HASH_FILE=/run/secrets/telegram_api_hash`).

| Переменная | По умолчанию | Описание |
| :--- | :--- | :--- |
| `TELEGRAM_API_ID` | *(обязат.\*)* | `api_id` приложения Telegram ([my.telegram.org/apps](https://my.telegram.org/apps)). |
| `TELEGRAM_API_HASH` | *(обязат.\*)* | `api_hash` приложения Telegram ([my.telegram.org/apps](https://my.telegram.org/apps)). |
| `MANGOBOX_DISABLE_SUPERVISOR` | `false` | Отключить автозапуск `telegram-bot-api` (\*отменяет обязательность `TELEGRAM_API_*`). |
| `MANGOBOX_UPSTREAM_URL` | `http://127.0.0.1:8081` | Адрес внутреннего/внешнего `telegram-bot-api`. |
| `MANGOBOX_TG_BIN` | `/usr/local/bin/telegram-bot-api` | Путь к бинарнику `telegram-bot-api`. |
| `MANGOBOX_TG_VERBOSITY` | `1` | Уровень логирования `--verbosity` для `telegram-bot-api`. |
| `MANGOBOX_TG_MAX_WEBHOOK_CONNECTIONS` | `40` | Флаг `--max-webhook-connections`. |
| `MANGOBOX_TG_EXTRA_ARGS` | `""` | Дополнительные аргументы CLI для `telegram-bot-api`. |
| `MANGOBOX_LISTEN_ADDR` | `0.0.0.0:8080` | Основной адрес прокси, `/tg-webhook/*`, `/healthz`, `/readyz` (и админки, если не разделена). |
| `MANGOBOX_ADMIN_LISTEN_ADDR` | *(пусто)* | Отдельный адрес/порт только для `/admin/*` и `/metrics`. |
| `MANGOBOX_PUBLIC_BASE_URL` | `""` | Внешний HTTPS URL MangoBox (для `managed_webhook` и сниппетов). |
| `MANGOBOX_TRUST_PROXY` | `true` | Доверять заголовкам `X-Forwarded-For` и `X-Forwarded-Proto`. |
| `MANGOBOX_DISABLE_ADMIN_UI` | `false` | Headless-режим (отключить отдачу встроенного Web UI). |
| `MANGOBOX_DATA_DIR` | `/data` | Основной persistent-каталог. |
| `MANGOBOX_DB_PATH` | `<data_dir>/mangobox.db` | Путь к файлу SQLite. |
| `MANGOBOX_TG_DATA_DIR` | `<data_dir>/tg-api` | Каталог `--dir` для `telegram-bot-api`. |
| `MANGOBOX_TEMP_DIR` | `/tmp/telegram-bot-api` | Каталог `--temp-dir` для `telegram-bot-api` (подходит для `read_only` + `tmpfs`). |
| `MANGOBOX_LOG_FORMAT` | `pretty` | Формат логов: `pretty` или `json`. |
| `MANGOBOX_LOG_LEVEL` | `info` | Уровень логирования (`error`, `warn`, `info`, `debug`). |
| `MANGOBOX_METRICS_ENABLED` | `true` | Включить эндпоинт Prometheus `GET /metrics`. |
| `MANGOBOX_SHUTDOWN_GRACE_SECS` | `8` | Таймаут graceful shutdown в секундах. |
| `MANGOBOX_ADMIN_USER` | `admin` | Логин администратора Web UI. |
| `MANGOBOX_ADMIN_PASSWORD` | *(авто)* | Пароль админа; если не задан при первом старте — генерируется и выводится **1 раз** в лог. |
| `MANGOBOX_ADMIN_API_KEY` | *(пусто)* | Опциональный `Authorization: Bearer <key>` для CI и автоматизации. |
| `MANGOBOX_MASTER_KEY` | *(авто)* | Ключ AES-256-GCM; если пуст — создаётся `<data_dir>/.master_key` (`0600`). |
| `MANGOBOX_COOKIE_SECURE` | `auto` | Флаг `Secure` для cookie сессии: `auto`, `true` или `false`. |
| `MANGOBOX_SESSION_TTL_HOURS` | `24` | Время жизни сессии админа в часах. |
| `MANGOBOX_LOGIN_MAX_ATTEMPTS_PER_MIN` | `5` | Лимит попыток входа с одного IP в минуту. |
| `MANGOBOX_HARD_DENY_METHODS` | `logOut,close` | Методы, безусловно запрещённые для всех виртуальных токенов. |
| `MANGOBOX_DEFAULT_INGRESS_MODE` | `managed_polling` | Режим приёма апдейтов по умолчанию для новых ботов. |
| `MANGOBOX_DEFAULT_ALLOW_METHODS` | `*` | Дефолт `allow_methods` для новых токенов. |
| `MANGOBOX_DEFAULT_DENY_METHODS` | `logOut,close` | Дефолт `deny_methods` для новых токенов. |
| `MANGOBOX_DEFAULT_RATE_LIMIT_RPS` | `0` | Дефолтный RPS-лимит (`0` = без лимита). |
| `MANGOBOX_DEFAULT_RATE_LIMIT_BURST` | `5` | Дефолтный burst-лимит. |
| `MANGOBOX_CHAT_CHECK_MAX_MULTIPART_MB` | `10` | Макс. размер multipart (МБ) для инспекции `chat_id` при включённом `allowed_chat_ids`. |
| `MANGOBOX_UPDATE_QUEUE_SIZE` | `1000` | Размер ring-буфера очереди виртуального `getUpdates` на токен. |
| `MANGOBOX_MAX_POLL_TIMEOUT_SECS` | `50` | Макс. `timeout` (сек) для виртуального `getUpdates`. |
| `MANGOBOX_WEBHOOK_DELIVERY_TIMEOUT_SECS` | `10` | Таймаут доставки на виртуальный вебхук. |
| `MANGOBOX_WEBHOOK_MAX_RETRIES` | `3` | Число повторов доставки при ошибке виртуального вебхука. |
| `MANGOBOX_RECENT_UPDATES_BUFFER` | `100` | Размер кольцевого буфера последних апдейтов на бота для Inspector/Replay. |
| `MANGOBOX_FILE_CACHE_TTL_HOURS` | `168` | TTL медиафайлов в `tg-api` в часах (`0` = выкл). |
| `MANGOBOX_FILE_CACHE_MAX_MB` | `4096` | Мягкий лимит кэша медиафайлов в МБ (`0` = выкл). |
| `MANGOBOX_JANITOR_INTERVAL_MINS` | `30` | Интервал фоновой очистки кэша в минутах. |
| `MANGOBOX_AUDIT_MAX_ROWS` | `5000` | Лимит строк в таблице `audit_logs`. |
| `MANGOBOX_BOOTSTRAP_BOTS` | *(пусто)* | JSON-массив ботов для авто-регистрации при старте. |
| `MANGOBOX_BACKUP_TG_ENABLED` | `false` | Включить периодический автобэкап SQLite в Telegram-канал/чат. |
| `MANGOBOX_BACKUP_TG_BOT_ID` | *(пусто)* | `id` (или `tg_bot_id`) бота для отправки бэкапов в Telegram. |
| `MANGOBOX_BACKUP_TG_CHAT_ID` | *(пусто)* | Целевой `chat_id` канала/чата для бэкапов (например `-1001234567890`). |
| `MANGOBOX_BACKUP_TG_THREAD_ID` | *(пусто)* | Опциональный ID топика супергруппы (`message_thread_id`). |
| `MANGOBOX_BACKUP_TG_INTERVAL_HOURS` | `24` | Интервал автобэкапа в часах (`>= 1`). |
| `MANGOBOX_ASN_LOOKUP_ENABLED` | `true` | Кэшируемый асинхронный резолв ASN и reverse-DNS PTR для IP клиентов. |
| `MANGOBOX_ASN_LOOKUP_URL` | `https://api.iptoasn.com/v1/as/ip/{ip}` | Шаблон JSON API для определения ASN (`{ip}`). |
| `MANGOBOX_AUTO_BLOCK_ON_BLACKLIST` | `true` | Автоматически отключать новые виртуальные токены при вызове метода из чёрного списка / чужого `setWebhook` и слать алерт в Telegram. |
| `MANGOBOX_ALERT_TG_ENABLED` | `true` | Мгновенные Telegram-уведомления при автоблокировке ключа или блокировке по IP / ASN. |
| `MANGOBOX_REPORT_TG_ENABLED` | `false` | Ежедневная отправка 24-часового PDF-отчёта (активность по ботам, ключам, IP/хостам и целям) в Telegram. |
| `MANGOBOX_REPORT_TG_BOT_ID` | *(пусто)* | Опциональный бот для алертов/отчётов (по умолчанию используется бот бэкапа). |
| `MANGOBOX_REPORT_TG_CHAT_ID` | *(пусто)* | Опциональный чат/канал для алертов/отчётов (по умолчанию чат бэкапа). |
| `MANGOBOX_REPORT_TG_THREAD_ID` | *(пусто)* | Опциональный ID топика супергруппы для алертов и отчётов. |
| `MANGOBOX_REPORT_TG_HOUR_UTC` | `0` | Час UTC (`0`–`23`) для ежедневной отправки PDF-отчёта. |

---

## Мониторинг, безопасность и CI/CD

- **Healthchecks:** `GET /healthz` (liveness), `GET /readyz` (readiness с проверкой БД и супервизора), CLI `mangobox healthcheck`.
- **Prometheus `/metrics`:** счётчики запросов (`total`, `allowed`, `denied`, `rate_limited`, `upstream_errors`), апдейтов (`received`, `dispatched`), доставок вебхуков (`ok`, `err`), скачиваний файлов, статуса и рестартов супервизора.
- **CI/CD:** [`.github/workflows/ci.yml`](.github/workflows/ci.yml) автоматически собирает React UI (`npm ci && npm run build`), проверяет `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, прогоняет unit и integration тесты (`cargo test`) и публикует мультистейдж Docker-образ в `ghcr.io/perdub/mangobox`.
