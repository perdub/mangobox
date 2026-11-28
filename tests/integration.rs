use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, post};
use axum::{Json, Router};
use futures_util::stream;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Notify, RwLock};

use mangobox::admin::{admin_router_with_cloud_url, health_router};
use mangobox::config::AppConfig;
use mangobox::crypto::{generate_random_secret, hash_password, MasterCipher};
use mangobox::ingress::{ingress_router, UpdateRouter};
use mangobox::metrics::metrics_router;
use mangobox::models::{
    AppState, BotRuntime, CreateBotInput, CreateTokenInput, IngressMode, Metrics, StoreApi,
    SupervisorStatus, UpdateMode, UpdateRouterApi, VirtualTokenRecord,
};
use mangobox::proxy;
use mangobox::store::SqliteStore;

#[derive(Debug, Clone)]
struct RecordedUpstreamCall {
    method_http: String,
    token: String,
    api_method: String,
    body_text: String,
}

type BotMeInfo = (i64, String, String);

#[derive(Clone)]
struct MockUpstreamState {
    calls: Arc<Mutex<Vec<RecordedUpstreamCall>>>,
    get_file_paths: Arc<Mutex<HashMap<String, String>>>,
    bot_usernames: Arc<Mutex<HashMap<String, BotMeInfo>>>,
    fail_send_document: Arc<Mutex<HashMap<String, String>>>,
}

impl MockUpstreamState {
    fn new() -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            get_file_paths: Arc::new(Mutex::new(HashMap::new())),
            bot_usernames: Arc::new(Mutex::new(HashMap::new())),
            fail_send_document: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

#[derive(Clone)]
struct MockCloudState {
    logout_tokens: Arc<Mutex<Vec<String>>>,
}

impl MockCloudState {
    fn new() -> Self {
        Self {
            logout_tokens: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

struct TestHarness {
    _dir: TempDir,
    config: Arc<AppConfig>,
    store: Arc<SqliteStore>,
    update_router: Arc<UpdateRouter>,
    base_url: String,
    addr: SocketAddr,
    client: reqwest::Client,
    upstream_state: MockUpstreamState,
    cloud_state: MockCloudState,
    server_handles: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for TestHarness {
    fn drop(&mut self) {
        self.update_router.poller.stop_all();
        for handle in self.server_handles.drain(..) {
            handle.abort();
        }
    }
}

impl TestHarness {
    async fn start() -> Self {
        Self::start_with_upstream_override(None).await
    }

    async fn start_with_upstream_override(upstream_override: Option<String>) -> Self {
        let dir = TempDir::new().expect("create tempdir");
        let data_dir = dir.path().to_path_buf();

        let upstream_state = MockUpstreamState::new();
        let (upstream_url, upstream_handle) = spawn_mock_upstream(upstream_state.clone()).await;

        let cloud_state = MockCloudState::new();
        let (cloud_url, cloud_handle) = spawn_mock_cloud(cloud_state.clone()).await;

        let effective_upstream = upstream_override.unwrap_or(upstream_url);
        let mut cfg = AppConfig::test_default(data_dir, effective_upstream);
        cfg.webhook_delivery_timeout_secs = 2;
        cfg.webhook_max_retries = 2;
        cfg.file_cache_ttl_hours = 1;
        cfg.file_cache_max_mb = 100;
        let config = Arc::new(cfg);

        tokio::fs::create_dir_all(&config.data_dir)
            .await
            .expect("create data_dir");
        tokio::fs::create_dir_all(&config.tg_data_dir)
            .await
            .expect("create tg_data_dir");
        tokio::fs::create_dir_all(&config.temp_dir)
            .await
            .expect("create temp_dir");

        let cipher = Arc::new(MasterCipher::load_or_init(&config).expect("init master cipher"));
        let store = Arc::new(
            SqliteStore::connect(&config, cipher)
                .await
                .expect("connect sqlite"),
        );

        let admin_hash =
            hash_password(config.admin_password.as_deref().unwrap()).expect("hash admin pass");
        store
            .upsert_admin_user(&config.admin_user, &admin_hash)
            .await
            .expect("upsert admin");

        let http_client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .expect("build http client");

        let metrics = Arc::new(Metrics::default());
        let audit_tx = store.spawn_audit_worker(config.audit_max_rows, metrics.clone());
        let supervisor_status = Arc::new(RwLock::new(SupervisorStatus {
            enabled: false,
            running: false,
            restarts: 0,
            last_error: None,
            started_at: None,
            pid: None,
        }));

        let store_dyn: Arc<dyn StoreApi> = store.clone();
        let update_router = UpdateRouter::new(
            config.clone(),
            store_dyn.clone(),
            http_client.clone(),
            metrics.clone(),
        );
        let update_router_dyn: Arc<dyn UpdateRouterApi> = update_router.clone();

        let state = AppState {
            config: config.clone(),
            store: store_dyn,
            update_router: update_router_dyn,
            http_client: http_client.clone(),
            metrics,
            supervisor_status,
            audit_tx,
            backup_notify: Arc::new(tokio::sync::Notify::new()),
            report_notify: Arc::new(tokio::sync::Notify::new()),
            ip_enricher: Arc::new(mangobox::net_info::IpEnricher::new(
                http_client.clone(),
                config.asn_lookup_enabled,
                config.asn_lookup_url.clone(),
            )),
            alert_cooldowns: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            started_at: chrono::Utc::now(),
        };

        let app = Router::new()
            .merge(health_router(state.clone()))
            .merge(metrics_router(state.clone()))
            .merge(admin_router_with_cloud_url(state.clone(), cloud_url))
            .merge(ingress_router(state.clone()))
            .merge(proxy::router(state));

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mangobox test listener");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://{addr}");

        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        Self {
            _dir: dir,
            config,
            store,
            update_router,
            base_url,
            addr,
            client: http_client,
            upstream_state,
            cloud_state,
            server_handles: vec![upstream_handle, cloud_handle, server_handle],
        }
    }

    async fn create_bot_direct(
        &self,
        tg_bot_id: i64,
        real_token: &str,
        ingress_mode: IngressMode,
    ) -> BotRuntime {
        self.store
            .create_bot(CreateBotInput {
                tg_bot_id,
                name: format!("Bot {tg_bot_id}"),
                username: format!("bot_{tg_bot_id}"),
                real_token: real_token.to_string(),
                ingress_mode,
                webhook_secret: generate_random_secret(24),
                enabled: true,
            })
            .await
            .expect("create bot")
    }

    async fn create_token_direct(&self, bot_id: i64, name: &str) -> (VirtualTokenRecord, String) {
        self.store
            .create_virtual_token(CreateTokenInput {
                bot_id,
                name: name.to_string(),
                comment: String::new(),
                allow_methods: vec!["*".to_string()],
                deny_methods: vec!["logOut".to_string(), "close".to_string()],
                allowed_chat_ids: vec![],
                allowed_ips: vec![],
                allowed_asns: vec![],
                auto_block_on_blacklist: false,
                allow_file_download: true,
                rate_limit_rps: 0,
                rate_limit_burst: 5,
                allow_updates: true,
                update_mode: UpdateMode::Fanout,
                routing_group: String::new(),
                filter_update_types: vec![],
                filter_chat_ids: vec![],
                filter_user_ids: vec![],
                filter_command_prefixes: vec![],
                filter_callback_prefixes: vec![],
                enabled: true,
            })
            .await
            .expect("create virtual token")
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }
}

async fn spawn_mock_upstream(state: MockUpstreamState) -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/{bot_seg}/{method}", any(mock_upstream_handler))
        .layer(DefaultBodyLimit::disable())
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock upstream");
    let addr = listener.local_addr().expect("mock upstream addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

async fn mock_upstream_handler(
    State(state): State<MockUpstreamState>,
    Path((bot_seg, method)): Path<(String, String)>,
    req: Request,
) -> Response {
    let token = bot_seg.strip_prefix("bot").unwrap_or(&bot_seg).to_string();
    let http_method = req.method().to_string();
    let content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);

    let method_lower = method.to_ascii_lowercase();

    if let Some(ct) = content_type.as_deref() {
        if ct.to_ascii_lowercase().starts_with("multipart/form-data")
            && method_lower == "senddocument"
        {
            let Ok(boundary) = multer::parse_boundary(ct) else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"ok": false, "description": "bad multipart boundary"})),
                )
                    .into_response();
            };

            let stream = req.into_body().into_data_stream();
            let mut multipart = multer::Multipart::new(stream, boundary);
            let mut file_hasher = Sha256::new();
            let mut file_size: usize = 0;
            let mut saw_document = false;
            let mut doc_prefix = Vec::new();
            let mut form_fields: HashMap<String, String> = HashMap::new();

            while let Ok(Some(mut field)) = multipart.next_field().await {
                let name = field.name().unwrap_or("").to_string();
                if name == "document" {
                    saw_document = true;
                    while let Ok(Some(chunk)) = field.chunk().await {
                        if doc_prefix.len() < 16 {
                            let need = 16 - doc_prefix.len();
                            doc_prefix.extend_from_slice(&chunk[..chunk.len().min(need)]);
                        }
                        file_size += chunk.len();
                        file_hasher.update(&chunk);
                    }
                } else if let Ok(text) = field.text().await {
                    form_fields.insert(name, text);
                }
            }

            let digest = hex::encode(file_hasher.finalize());
            let chat_id_str = form_fields.get("chat_id").cloned().unwrap_or_default();
            let thread_id_str = form_fields
                .get("message_thread_id")
                .cloned()
                .unwrap_or_default();
            let caption_str = form_fields.get("caption").cloned().unwrap_or_default();
            let is_sqlite = doc_prefix.starts_with(b"SQLite format 3");

            state.calls.lock().await.push(RecordedUpstreamCall {
                method_http: http_method,
                token: token.clone(),
                api_method: method.clone(),
                body_text: format!(
                    "multipart file_size={file_size} chat_id={chat_id_str} thread_id={thread_id_str} is_sqlite={is_sqlite} caption={caption_str}"
                ),
            });

            if let Some(err_desc) = state.fail_send_document.lock().await.get(&token).cloned() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "error_code": 400,
                        "description": err_desc,
                    })),
                )
                    .into_response();
            }

            return Json(json!({
                "ok": saw_document,
                "result": {
                    "sha256": digest,
                    "size": file_size,
                }
            }))
            .into_response();
        }
    }

    let body_bytes = axum::body::to_bytes(req.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap_or_default();
    let body_text = String::from_utf8_lossy(&body_bytes).to_string();

    state.calls.lock().await.push(RecordedUpstreamCall {
        method_http: http_method,
        token: token.clone(),
        api_method: method.clone(),
        body_text: body_text.clone(),
    });

    match method_lower.as_str() {
        "getme" => {
            let map = state.bot_usernames.lock().await;
            let (id, first_name, username) = map.get(&token).cloned().unwrap_or_else(|| {
                let parsed_id = token
                    .split(':')
                    .next()
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(999_001);
                (parsed_id, "MockBot".to_string(), "mock_bot".to_string())
            });
            Json(json!({
                "ok": true,
                "result": {
                    "id": id,
                    "is_bot": true,
                    "first_name": first_name,
                    "username": username
                }
            }))
            .into_response()
        }
        "getfile" => {
            let map = state.get_file_paths.lock().await;
            let file_path = map
                .get(&token)
                .cloned()
                .unwrap_or_else(|| format!("/data/tg-api/{token}/documents/hello.txt"));
            Json(json!({
                "ok": true,
                "result": {
                    "file_id": "f1",
                    "file_unique_id": "u1",
                    "file_size": 11,
                    "file_path": file_path
                }
            }))
            .into_response()
        }
        "sendmessage" => Json(json!({
            "ok": true,
            "result": {
                "message_id": 101,
                "chat": { "id": 42 },
                "text": "ok"
            }
        }))
        .into_response(),
        "getupdates" => Json(json!({ "ok": true, "result": [] })).into_response(),
        _ => Json(json!({ "ok": true, "result": true })).into_response(),
    }
}

async fn spawn_mock_cloud(state: MockCloudState) -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/{bot_seg}/logOut", post(mock_cloud_logout))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock cloud");
    let addr = listener.local_addr().expect("mock cloud addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

async fn mock_cloud_logout(
    State(state): State<MockCloudState>,
    Path(bot_seg): Path<String>,
) -> Response {
    let token = bot_seg.strip_prefix("bot").unwrap_or(&bot_seg).to_string();
    state.logout_tokens.lock().await.push(token);
    Json(json!({ "ok": true, "result": true })).into_response()
}

#[derive(Debug, Clone)]
struct ReceivedWebhook {
    headers: HashMap<String, String>,
    body: Value,
}

struct MockWebhookReceiver {
    url: String,
    received: Arc<Mutex<Vec<ReceivedWebhook>>>,
    attempts: Arc<AtomicUsize>,
    notify: Arc<Notify>,
    _handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockWebhookReceiver {
    fn drop(&mut self) {
        self._handle.abort();
    }
}

impl MockWebhookReceiver {
    async fn start(fail_first_n: usize) -> Self {
        let received = Arc::new(Mutex::new(Vec::new()));
        let attempts = Arc::new(AtomicUsize::new(0));
        let notify = Arc::new(Notify::new());

        let received_c = received.clone();
        let attempts_c = attempts.clone();
        let notify_c = notify.clone();

        let app = Router::new().route(
            "/hook",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let received = received_c.clone();
                let attempts = attempts_c.clone();
                let notify = notify_c.clone();
                async move {
                    let idx = attempts.fetch_add(1, Ordering::SeqCst);
                    if idx < fail_first_n {
                        return (StatusCode::INTERNAL_SERVER_ERROR, "transient error")
                            .into_response();
                    }

                    let mut hdrs = HashMap::new();
                    for (k, v) in &headers {
                        if let Ok(s) = v.to_str() {
                            hdrs.insert(k.as_str().to_ascii_lowercase(), s.to_string());
                        }
                    }
                    received.lock().await.push(ReceivedWebhook {
                        headers: hdrs,
                        body,
                    });
                    notify.notify_waiters();
                    (StatusCode::OK, "ok").into_response()
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind webhook receiver");
        let addr = listener.local_addr().expect("receiver addr");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        Self {
            url: format!("http://{addr}/hook"),
            received,
            attempts,
            notify,
            _handle: handle,
        }
    }

    async fn wait_for_count(&self, expected: usize) -> Vec<ReceivedWebhook> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            {
                let guard = self.received.lock().await;
                if guard.len() >= expected {
                    return guard.clone();
                }
            }

            if tokio::time::Instant::now() >= deadline {
                let guard = self.received.lock().await;
                panic!(
                    "Timed out waiting for {expected} webhooks; got {}",
                    guard.len()
                );
            }

            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep_until(deadline) => {}
            }
        }
    }
}

async fn send_raw_http_get(addr: SocketAddr, raw_path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect raw tcp");
    let req = format!("GET {raw_path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .await
        .expect("write raw req");
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.expect("read raw resp");
    let text = String::from_utf8_lossy(&buf).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

#[tokio::test]
async fn test_proxy_token_substitution_and_20mb_multipart_streaming() {
    let h = TestHarness::start().await;
    let real_token = "111222333:REAL_UPSTREAM_SECRET_XYZ";
    let bot = h
        .create_bot_direct(111_222_333, real_token, IngressMode::Passthrough)
        .await;
    let (_tok, vtoken) = h.create_token_direct(bot.id, "proxy-worker").await;

    // 1. Virtual token request POST /bot<vtoken>/sendMessage -> upstream sees POST /bot<REAL_TOKEN>/sendMessage
    let resp = h
        .client
        .post(h.url(&format!("/bot{vtoken}/sendMessage")))
        .json(&json!({ "chat_id": 42, "text": "hello mangobox" }))
        .send()
        .await
        .expect("sendMessage");
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = resp.json().await.expect("json");
    assert_eq!(body["ok"], true);
    assert_eq!(body["result"]["message_id"], 101);

    {
        let calls = h.upstream_state.calls.lock().await;
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method_http, "POST");
        assert_eq!(calls[0].token, real_token);
        assert_eq!(calls[0].api_method, "sendMessage");
        assert!(calls[0].body_text.contains("hello mangobox"));
        assert!(!calls[0].token.contains(&vtoken));
    }

    // 2. 20 MB multipart/form-data streaming upload -> mock upstream hashes received payload with SHA-256
    const TOTAL_BYTES: usize = 20 * 1024 * 1024;
    let mut hasher = Sha256::new();
    let chunk_size = 64 * 1024;
    let mut chunks: Vec<bytes::Bytes> = Vec::with_capacity(TOTAL_BYTES / chunk_size);
    let mut remaining = TOTAL_BYTES;
    let mut seq: u8 = 0;
    while remaining > 0 {
        let len = remaining.min(chunk_size);
        let mut buf = vec![0u8; len];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = seq.wrapping_add((i % 251) as u8);
        }
        hasher.update(&buf);
        chunks.push(bytes::Bytes::from(buf));
        remaining -= len;
        seq = seq.wrapping_add(1);
    }
    let expected_sha256 = hex::encode(hasher.finalize());

    let stream = stream::iter(chunks.into_iter().map(Ok::<_, std::io::Error>));
    let part = reqwest::multipart::Part::stream_with_length(
        reqwest::Body::wrap_stream(stream),
        TOTAL_BYTES as u64,
    )
    .file_name("payload_20mb.bin")
    .mime_str("application/octet-stream")
    .expect("mime");
    let form = reqwest::multipart::Form::new()
        .text("chat_id", "42")
        .part("document", part);

    let upload_resp = h
        .client
        .post(h.url(&format!("/bot{vtoken}/sendDocument")))
        .multipart(form)
        .send()
        .await
        .expect("sendDocument 20MB");
    assert_eq!(upload_resp.status(), StatusCode::OK);
    let upload_json: Value = upload_resp.json().await.expect("upload json");
    assert_eq!(upload_json["ok"], true);
    assert_eq!(upload_json["result"]["size"], TOTAL_BYTES);
    assert_eq!(upload_json["result"]["sha256"], expected_sha256);
}

#[tokio::test]
async fn test_get_file_rewrite_local_streaming_and_range() {
    let h = TestHarness::start().await;
    let real_token = "222333444:REAL_FILE_TOKEN_ABC";
    let bot = h
        .create_bot_direct(222_333_444, real_token, IngressMode::Passthrough)
        .await;
    let (_tok, vtoken) = h.create_token_direct(bot.id, "file-worker").await;

    h.upstream_state.get_file_paths.lock().await.insert(
        real_token.to_string(),
        format!("/data/tg-api/{real_token}/documents/hello.txt"),
    );

    // 1. getFile strips <REAL_TOKEN> from result.file_path and never leaks it anywhere
    let gf_resp = h
        .client
        .get(h.url(&format!("/bot{vtoken}/getFile?file_id=f1")))
        .send()
        .await
        .expect("getFile");
    assert_eq!(gf_resp.status(), StatusCode::OK);
    let raw_text = gf_resp.text().await.expect("getFile text");
    assert!(
        !raw_text.contains(real_token),
        "real token leaked: {raw_text}"
    );
    let gf_json: Value = serde_json::from_str(&raw_text).expect("getFile json");
    assert_eq!(gf_json["ok"], true);
    assert_eq!(gf_json["result"]["file_id"], "f1");
    assert_eq!(gf_json["result"]["file_path"], "documents/hello.txt");

    // 2. Local file streaming + Range: bytes=0-4 -> 206 Partial Content
    let file_path = h
        .config
        .tg_data_dir
        .join(real_token)
        .join("documents/hello.txt");
    tokio::fs::create_dir_all(file_path.parent().unwrap())
        .await
        .expect("mkdir documents");
    let content = b"Hello, MangoBox Streaming!";
    tokio::fs::write(&file_path, content)
        .await
        .expect("write hello.txt");

    let full_resp = h
        .client
        .get(h.url(&format!("/file/bot{vtoken}/documents/hello.txt")))
        .send()
        .await
        .expect("GET file");
    assert_eq!(full_resp.status(), StatusCode::OK);
    let full_bytes = full_resp.bytes().await.expect("file bytes");
    assert_eq!(full_bytes.as_ref(), content);

    let range_resp = h
        .client
        .get(h.url(&format!("/file/bot{vtoken}/documents/hello.txt")))
        .header(reqwest::header::RANGE, "bytes=0-4")
        .send()
        .await
        .expect("GET range");
    assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
    let content_range = range_resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(content_range.starts_with("bytes 0-4/"));
    let range_bytes = range_resp.bytes().await.expect("range bytes");
    assert_eq!(range_bytes.as_ref(), b"Hello");
}

#[tokio::test]
async fn test_security_path_traversal_symlink_escape_redaction_and_acls() {
    let h = TestHarness::start().await;
    let real_token = "333444555:SECRET_BOT_ONE_XYZ";
    let other_real_token = "666777888:SECRET_BOT_TWO_UVW";

    let bot1 = h
        .create_bot_direct(333_444_555, real_token, IngressMode::Passthrough)
        .await;
    let bot2 = h
        .create_bot_direct(666_777_888, other_real_token, IngressMode::Passthrough)
        .await;

    let (tok1, vtoken1) = h.create_token_direct(bot1.id, "sec-worker").await;
    let _tok2 = h.create_token_direct(bot2.id, "other-worker").await;

    // Outside secret file and another bot's file
    let outside_secret = h.config.tg_data_dir.join("secret.txt");
    tokio::fs::write(&outside_secret, b"TOP_SECRET_OUTSIDE")
        .await
        .expect("write outside secret");

    let bot1_docs = h.config.tg_data_dir.join(real_token).join("documents");
    tokio::fs::create_dir_all(&bot1_docs)
        .await
        .expect("mkdir bot1 docs");
    tokio::fs::write(bot1_docs.join("ok.txt"), b"ok-content")
        .await
        .expect("write ok.txt");

    let bot2_docs = h
        .config
        .tg_data_dir
        .join(other_real_token)
        .join("documents");
    tokio::fs::create_dir_all(&bot2_docs)
        .await
        .expect("mkdir bot2 docs");
    let bot2_file = bot2_docs.join("other.txt");
    tokio::fs::write(&bot2_file, b"OTHER_BOT_SECRET")
        .await
        .expect("write bot2 file");

    // Symlink inside bot1 documents pointing outside bot_dir
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_secret, bot1_docs.join("escape.txt"))
            .expect("create symlink outside");
        std::os::unix::fs::symlink(&bot2_file, bot1_docs.join("escape_other_bot.txt"))
            .expect("create symlink to other bot");
    }

    // 1. Raw TCP literal ../ traversal (bypasses reqwest URL normalization)
    let (status_raw, body_raw) =
        send_raw_http_get(h.addr, &format!("/file/bot{vtoken1}/../secret.txt")).await;
    assert!(matches!(status_raw, 400 | 403 | 404));
    assert!(!body_raw.contains("TOP_SECRET_OUTSIDE"));
    assert!(!body_raw.contains(real_token));

    let (status_other_raw, body_other_raw) = send_raw_http_get(
        h.addr,
        &format!("/file/bot{vtoken1}/../{other_real_token}/documents/other.txt"),
    )
    .await;
    assert!(matches!(status_other_raw, 400 | 403 | 404));
    assert!(!body_other_raw.contains("OTHER_BOT_SECRET"));
    assert!(!body_other_raw.contains(real_token));
    assert!(!body_other_raw.contains(other_real_token));

    // 2. Percent-encoded traversal & symlink escape via reqwest
    let bad_paths = [
        format!("/file/bot{vtoken1}/%2e%2e/secret.txt"),
        format!("/file/bot{vtoken1}/documents/%2e%2e/%2e%2e/secret.txt"),
        format!("/file/bot{vtoken1}/%2e%2e/{other_real_token}/documents/other.txt"),
        format!("/file/bot{vtoken1}/{other_real_token}/documents/other.txt"),
        format!("/file/bot{vtoken1}/documents/escape.txt"),
        format!("/file/bot{vtoken1}/documents/escape_other_bot.txt"),
    ];
    for p in bad_paths {
        let resp = h.client.get(h.url(&p)).send().await.expect("GET bad path");
        let code = resp.status().as_u16();
        let text = resp.text().await.expect("bad path text");
        assert!(
            matches!(code, 400 | 403 | 404),
            "expected 400/403/404 for {p}, got {code}: {text}"
        );
        assert!(!text.contains("TOP_SECRET_OUTSIDE"));
        assert!(!text.contains("OTHER_BOT_SECRET"));
        assert!(!text.contains(real_token));
        assert!(!text.contains(other_real_token));
    }

    // 3. allow_file_download = false -> 403
    let (no_dl_tok, no_dl_vtoken) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot1.id,
            name: "no-download".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: false,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::Fanout,
            routing_group: String::new(),
            filter_update_types: vec![],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("create no-dl token");
    assert!(!no_dl_tok.allow_file_download);

    let dl_denied = h
        .client
        .get(h.url(&format!("/file/bot{no_dl_vtoken}/documents/ok.txt")))
        .send()
        .await
        .expect("GET file denied");
    assert_eq!(dl_denied.status(), StatusCode::FORBIDDEN);
    let dl_denied_text = dl_denied.text().await.unwrap();
    assert!(!dl_denied_text.to_lowercase().contains("virtual"));

    // 4. Hard-deny (logOut, close) even with allow_methods = ["*"]
    for forbidden_method in ["logOut", "close", "LOGOUT", "Close"] {
        let resp = h
            .client
            .post(h.url(&format!("/bot{vtoken1}/{forbidden_method}")))
            .send()
            .await
            .expect("hard deny call");
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let text = resp.text().await.unwrap();
        assert!(!text.to_lowercase().contains("virtual"));
        assert!(!text.to_lowercase().contains("gateway"));
    }

    // 5. deny_methods, allow_methods glob, and allowed_chat_ids enforcement
    let (_acl_tok, acl_vtoken) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot1.id,
            name: "acl-token".to_string(),
            comment: String::new(),
            allow_methods: vec!["send*".to_string(), "getMe".to_string()],
            deny_methods: vec!["sendDice".to_string()],
            allowed_chat_ids: vec![1001, -2002],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: false,
            update_mode: UpdateMode::None,
            routing_group: String::new(),
            filter_update_types: vec![],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("create acl token");
    let _ = tok1;

    // Allowed by glob + allowed chat_id
    let ok_msg = h
        .client
        .post(h.url(&format!("/bot{acl_vtoken}/sendMessage")))
        .json(&json!({ "chat_id": 1001, "text": "allowed" }))
        .send()
        .await
        .expect("allowed sendMessage");
    assert_eq!(ok_msg.status(), StatusCode::OK);

    // Denied by deny_methods
    let denied_dice = h
        .client
        .post(h.url(&format!("/bot{acl_vtoken}/sendDice")))
        .json(&json!({ "chat_id": 1001 }))
        .send()
        .await
        .expect("sendDice");
    assert_eq!(denied_dice.status(), StatusCode::FORBIDDEN);
    let denied_dice_body: Value = denied_dice.json().await.unwrap();
    assert_eq!(denied_dice_body["description"], "Forbidden");

    // Denied because not in allow_methods glob
    let denied_del = h
        .client
        .post(h.url(&format!("/bot{acl_vtoken}/deleteMessage")))
        .json(&json!({ "chat_id": 1001, "message_id": 1 }))
        .send()
        .await
        .expect("deleteMessage");
    assert_eq!(denied_del.status(), StatusCode::FORBIDDEN);

    // Denied by allowed_chat_ids (disallowed chat_id and missing chat_id)
    let bad_chat = h
        .client
        .post(h.url(&format!("/bot{acl_vtoken}/sendMessage")))
        .json(&json!({ "chat_id": 9999, "text": "blocked" }))
        .send()
        .await
        .expect("bad chat");
    assert_eq!(bad_chat.status(), StatusCode::FORBIDDEN);
    let bad_chat_body: Value = bad_chat.json().await.unwrap();
    assert_eq!(bad_chat_body["description"], "Forbidden");

    let missing_chat = h
        .client
        .post(h.url(&format!("/bot{acl_vtoken}/sendMessage")))
        .json(&json!({ "text": "no chat_id" }))
        .send()
        .await
        .expect("missing chat");
    assert_eq!(missing_chat.status(), StatusCode::FORBIDDEN);

    // Regression 1a: Non-chat methods (getMe) succeed even when allowed_chat_ids is non-empty,
    // while explicit disallowed chat_id on getMe is still rejected.
    let acl_get_me = h
        .client
        .get(h.url(&format!("/bot{acl_vtoken}/getMe")))
        .send()
        .await
        .expect("acl getMe");
    assert_eq!(acl_get_me.status(), StatusCode::OK);

    let acl_get_me_bad_chat = h
        .client
        .get(h.url(&format!("/bot{acl_vtoken}/getMe?chat_id=9999")))
        .send()
        .await
        .expect("acl getMe bad chat");
    assert_eq!(acl_get_me_bad_chat.status(), StatusCode::FORBIDDEN);

    // Regression 1b: >10MB multipart upload with allowed ?chat_id= in query streams unbuffered (no 413)
    let large_len = 12 * 1024 * 1024;
    let large_payload: Vec<u8> = (0..large_len).map(|i| (i % 251) as u8).collect();
    let expected_sha = {
        let mut hasher = Sha256::new();
        hasher.update(&large_payload);
        hex::encode(hasher.finalize())
    };
    let form = reqwest::multipart::Form::new().part(
        "document",
        reqwest::multipart::Part::bytes(large_payload).file_name("large.bin"),
    );
    let large_resp = h
        .client
        .post(h.url(&format!("/bot{acl_vtoken}/sendDocument?chat_id=1001")))
        .multipart(form)
        .send()
        .await
        .expect("12MB upload with query chat_id");
    assert_eq!(large_resp.status(), StatusCode::OK);
    let large_json: Value = large_resp.json().await.unwrap();
    assert_eq!(large_json["result"]["sha256"], expected_sha);
    assert_eq!(large_json["result"]["size"], large_len);

    // 6. Upstream connection error redacts <REAL_TOKEN>
    let dead_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_port = dead_listener.local_addr().unwrap().port();
    drop(dead_listener);

    let h_dead =
        TestHarness::start_with_upstream_override(Some(format!("http://127.0.0.1:{dead_port}")))
            .await;
    let dead_real_token = "999888777:NEVER_LEAK_THIS_TOKEN";
    let dead_bot = h_dead
        .create_bot_direct(999_888_777, dead_real_token, IngressMode::Passthrough)
        .await;
    let (_dtok, dead_vtoken) = h_dead.create_token_direct(dead_bot.id, "dead-worker").await;

    let err_resp = h_dead
        .client
        .post(h_dead.url(&format!("/bot{dead_vtoken}/sendMessage")))
        .json(&json!({ "chat_id": 1, "text": "hi" }))
        .send()
        .await
        .expect("upstream conn error request");
    assert_eq!(err_resp.status(), StatusCode::BAD_GATEWAY);
    let err_body = err_resp.text().await.expect("err body");
    assert!(
        !err_body.contains(dead_real_token),
        "real token leaked in upstream error: {err_body}"
    );
}

#[tokio::test]
async fn test_rate_limiting_429_telegram_json() {
    let h = TestHarness::start().await;
    let bot = h
        .create_bot_direct(
            444_555_666,
            "444555666:RATE_LIMIT_REAL",
            IngressMode::Passthrough,
        )
        .await;
    let (_tok, vtoken) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "rate-limited".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 1,
            rate_limit_burst: 1,
            allow_updates: true,
            update_mode: UpdateMode::Fanout,
            routing_group: String::new(),
            filter_update_types: vec![],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("create rl token");

    let first = h
        .client
        .post(h.url(&format!("/bot{vtoken}/sendMessage")))
        .json(&json!({ "chat_id": 1, "text": "1" }))
        .send()
        .await
        .expect("first req");
    assert_eq!(first.status(), StatusCode::OK);

    let second = h
        .client
        .post(h.url(&format!("/bot{vtoken}/sendMessage")))
        .json(&json!({ "chat_id": 1, "text": "2" }))
        .send()
        .await
        .expect("second req");
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    let body: Value = second.json().await.expect("429 json");
    assert_eq!(body["ok"], false);
    assert_eq!(body["error_code"], 429);
    assert_eq!(body["parameters"]["retry_after"], 1);
}

#[tokio::test]
async fn test_update_router_webhook_ingress_filters_retry_balancing_polling_and_replay() {
    let h = TestHarness::start().await;
    let real_token = "555666777:ROUTER_REAL_TOKEN";
    let bot = h
        .create_bot_direct(555_666_777, real_token, IngressMode::ManagedWebhook)
        .await;

    // 1. Ingress secret enforcement on POST /tg-webhook/{bot_id}
    let no_secret = h
        .client
        .post(h.url(&format!("/tg-webhook/{}", bot.id)))
        .json(&json!({ "update_id": 1, "message": { "chat": { "id": 1 }, "text": "x" } }))
        .send()
        .await
        .expect("no secret");
    assert_eq!(no_secret.status(), StatusCode::UNAUTHORIZED);

    let bad_secret = h
        .client
        .post(h.url(&format!("/tg-webhook/{}", bot.id)))
        .header("X-Telegram-Bot-Api-Secret-Token", "wrong-secret")
        .json(&json!({ "update_id": 1, "message": { "chat": { "id": 1 }, "text": "x" } }))
        .send()
        .await
        .expect("bad secret");
    assert_eq!(bad_secret.status(), StatusCode::UNAUTHORIZED);

    // 2. Two virtual webhook instances with filters + retry on receiver A
    let rx_a = MockWebhookReceiver::start(1).await; // fails first attempt!
    let rx_b = MockWebhookReceiver::start(0).await;

    let (_tok_a, vtok_a) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "payments-wh".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::Fanout,
            routing_group: String::new(),
            filter_update_types: vec![],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec!["pay:".to_string()],
            enabled: true,
        })
        .await
        .expect("tok_a");

    let (_tok_b, vtok_b) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "vip-chat-wh".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::Fanout,
            routing_group: String::new(),
            filter_update_types: vec![],
            filter_chat_ids: vec![777],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("tok_b");

    // Register virtual webhooks via intercepted setWebhook
    let set_a = h
        .client
        .post(h.url(&format!("/bot{vtok_a}/setWebhook")))
        .json(&json!({ "url": rx_a.url, "secret_token": "sec-a" }))
        .send()
        .await
        .expect("setWebhook A");
    assert_eq!(set_a.status(), StatusCode::OK);

    let set_b = h
        .client
        .post(h.url(&format!("/bot{vtok_b}/setWebhook")))
        .json(&json!({ "url": rx_b.url, "secret_token": "sec-b" }))
        .send()
        .await
        .expect("setWebhook B");
    assert_eq!(set_b.status(), StatusCode::OK);

    // Ensure virtual setWebhook was intercepted and NOT sent to upstream
    assert!(h.upstream_state.calls.lock().await.is_empty());

    // Dispatch callback_query matching A ("pay:order1") and message matching B (chat_id 777)
    let cb_resp = h
        .client
        .post(h.url(&format!("/tg-webhook/{}", bot.id)))
        .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
        .json(&json!({
            "update_id": 1001,
            "callback_query": {
                "id": "cb1",
                "from": { "id": 10 },
                "message": { "chat": { "id": 888 } },
                "data": "pay:order1"
            }
        }))
        .send()
        .await
        .expect("dispatch cb");
    assert_eq!(cb_resp.status(), StatusCode::OK);

    let msg_resp = h
        .client
        .post(h.url(&format!("/tg-webhook/{}", bot.id)))
        .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
        .json(&json!({
            "update_id": 1002,
            "message": {
                "message_id": 5,
                "from": { "id": 20 },
                "chat": { "id": 777 },
                "text": "vip hello"
            }
        }))
        .send()
        .await
        .expect("dispatch vip");
    assert_eq!(msg_resp.status(), StatusCode::OK);

    let got_a = rx_a.wait_for_count(1).await;
    let got_b = rx_b.wait_for_count(1).await;
    assert_eq!(got_a.len(), 1);
    assert_eq!(got_a[0].body["update_id"], 1001);
    assert_eq!(
        got_a[0]
            .headers
            .get("x-telegram-bot-api-secret-token")
            .map(String::as_str),
        Some("sec-a")
    );
    // Receiver A failed attempt #1 and succeeded on retry attempt #2
    assert_eq!(rx_a.attempts.load(Ordering::SeqCst), 2);

    assert_eq!(got_b.len(), 1);
    assert_eq!(got_b[0].body["update_id"], 1002);
    assert_eq!(
        got_b[0]
            .headers
            .get("x-telegram-bot-api-secret-token")
            .map(String::as_str),
        Some("sec-b")
    );

    // 3. Round-robin & Sticky-chat balancing across multiple tokens in routing_group
    let (_rr1, v_rr1) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "rr-1".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::RoundRobin,
            routing_group: "workers-rr".to_string(),
            filter_update_types: vec!["message".to_string()],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("rr1");

    let (_rr2, v_rr2) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "rr-2".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::RoundRobin,
            routing_group: "workers-rr".to_string(),
            filter_update_types: vec!["message".to_string()],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("rr2");

    let (_st1, v_st1) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "st-1".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::StickyChat,
            routing_group: "workers-sticky".to_string(),
            filter_update_types: vec!["message".to_string()],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("st1");

    let (_st2, v_st2) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "st-2".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::StickyChat,
            routing_group: "workers-sticky".to_string(),
            filter_update_types: vec!["message".to_string()],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("st2");

    for uid in [2001, 2002, 2003, 2004] {
        let resp = h
            .client
            .post(h.url(&format!("/tg-webhook/{}", bot.id)))
            .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
            .json(&json!({
                "update_id": uid,
                "message": { "chat": { "id": 555_000 }, "text": "balanced" }
            }))
            .send()
            .await
            .expect("dispatch balanced");
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // Wait briefly until all 4 updates have arrived in recent_updates
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let recent = h.update_router.recent_updates(bot.id).await;
        if recent.iter().filter(|u| u.update_id >= 2001).count() >= 4 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "balanced updates not dispatched"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let rr1_updates: Value = h
        .client
        .post(h.url(&format!("/bot{v_rr1}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rr2_updates: Value = h
        .client
        .post(h.url(&format!("/bot{v_rr2}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rr1_updates["result"].as_array().unwrap().len(), 2);
    assert_eq!(rr2_updates["result"].as_array().unwrap().len(), 2);

    let st1_updates: Value = h
        .client
        .post(h.url(&format!("/bot{v_st1}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let st2_updates: Value = h
        .client
        .post(h.url(&format!("/bot{v_st2}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let st1_len = st1_updates["result"].as_array().unwrap().len();
    let st2_len = st2_updates["result"].as_array().unwrap().len();
    assert!(
        (st1_len == 4 && st2_len == 0) || (st1_len == 0 && st2_len == 4),
        "sticky_chat must pin chat 555000 to one token: st1={st1_len}, st2={st2_len}"
    );

    // 4. Simultaneous prod webhook token + dev laptop token using virtual getUpdates
    //    (409 Conflict when webhook set, offset filtering, Notify wakeup while waiting)
    let rx_prod = MockWebhookReceiver::start(0).await;
    let (_prod_tok, v_prod) = h.create_token_direct(bot.id, "prod-wh").await;
    let (_dev_tok, v_dev) = h.create_token_direct(bot.id, "dev-poll").await;

    h.client
        .post(h.url(&format!("/bot{v_prod}/setWebhook")))
        .json(&json!({ "url": rx_prod.url, "secret_token": "prod-sec" }))
        .send()
        .await
        .unwrap();

    // Verify 409 Conflict if dev sets a webhook and then tries getUpdates, then deleteWebhook
    h.client
        .post(h.url(&format!("/bot{v_dev}/setWebhook")))
        .json(&json!({ "url": "https://example.invalid/dev" }))
        .send()
        .await
        .unwrap();
    let conflict = h
        .client
        .post(h.url(&format!("/bot{v_dev}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let conflict_json: Value = conflict.json().await.unwrap();
    assert_eq!(conflict_json["ok"], false);
    assert_eq!(conflict_json["error_code"], 409);

    let del_wh = h
        .client
        .post(h.url(&format!("/bot{v_dev}/deleteWebhook")))
        .json(&json!({ "drop_pending_updates": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(del_wh.status(), StatusCode::OK);

    // Offset filtering on dev getUpdates
    for uid in [3001, 3002, 3003] {
        h.client
            .post(h.url(&format!("/tg-webhook/{}", bot.id)))
            .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
            .json(&json!({ "update_id": uid, "message": { "chat": { "id": 99 }, "text": "dev" } }))
            .send()
            .await
            .unwrap();
    }
    rx_prod.wait_for_count(3).await;

    let offset_resp: Value = h
        .client
        .post(h.url(&format!("/bot{v_dev}/getUpdates")))
        .json(&json!({ "offset": 3002, "timeout": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let arr = offset_resp["result"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["update_id"], 3002);
    assert_eq!(arr[1]["update_id"], 3003);

    // Long-poll Notify wakeup while waiting + simultaneous prod webhook delivery
    let poll_url = h.url(&format!("/bot{v_dev}/getUpdates"));
    let poll_client = h.client.clone();
    let poll_task = tokio::spawn(async move {
        poll_client
            .post(poll_url)
            .json(&json!({ "timeout": 5 }))
            .send()
            .await
            .unwrap()
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    h.client
        .post(h.url(&format!("/tg-webhook/{}", bot.id)))
        .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
        .json(&json!({
            "update_id": 4001,
            "message": { "chat": { "id": 99 }, "text": "live-wakeup" }
        }))
        .send()
        .await
        .unwrap();

    let poll_http_resp = tokio::time::timeout(Duration::from_secs(2), poll_task)
        .await
        .expect("long poll did not wake up promptly")
        .expect("poll join");
    assert_eq!(poll_http_resp.status(), StatusCode::OK);
    let poll_json: Value = poll_http_resp.json().await.unwrap();
    assert_eq!(poll_json["result"][0]["update_id"], 4001);

    let prod_all = rx_prod.wait_for_count(4).await;
    assert_eq!(prod_all.last().unwrap().body["update_id"], 4001);

    // 5. Replay update via Admin API (POST /admin/api/bots/{id}/updates/{update_id}/replay)
    let (replay_tok, v_replay) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "replay-target".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: true,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::None, // skipped during live dispatch
            routing_group: String::new(),
            filter_update_types: vec![],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec![],
            filter_callback_prefixes: vec![],
            enabled: true,
        })
        .await
        .expect("replay token");

    let api_key = h.config.admin_api_key.as_deref().unwrap();
    let replay_resp = h
        .client
        .post(h.url(&format!("/admin/api/bots/{}/updates/4001/replay", bot.id)))
        .bearer_auth(api_key)
        .json(&json!({ "virtual_token_id": replay_tok.id }))
        .send()
        .await
        .expect("replay request");
    assert_eq!(replay_resp.status(), StatusCode::OK);

    let replayed_poll: Value = h
        .client
        .post(h.url(&format!("/bot{v_replay}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(replayed_poll["result"].as_array().unwrap().len(), 1);
    assert_eq!(replayed_poll["result"][0]["update_id"], 4001);
}

#[tokio::test]
async fn test_admin_api_auth_csrf_cloud_logout_tokens_audit_maintenance_metrics_health() {
    let h = TestHarness::start().await;

    // 1. Unauthenticated /admin/api/bots -> 401
    let unauth = h
        .client
        .get(h.url("/admin/api/bots"))
        .send()
        .await
        .expect("unauth");
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Login -> Set-Cookie + CSRF check without X-Requested-With -> 403
    let login_resp = h
        .client
        .post(h.url("/admin/api/login"))
        .json(&json!({
            "username": h.config.admin_user,
            "password": h.config.admin_password.as_deref().unwrap()
        }))
        .send()
        .await
        .expect("login");
    assert_eq!(login_resp.status(), StatusCode::OK);

    let set_cookie = login_resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("mangobox_session="))
        .expect("session cookie present")
        .to_string();
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

    let real_bot_token = "777888999:CLOUD_LOGOUT_REAL_SECRET_999";
    h.upstream_state.bot_usernames.lock().await.insert(
        real_bot_token.to_string(),
        (777_888_999, "CloudBot".to_string(), "cloud_bot".to_string()),
    );

    // Missing X-Requested-With: XMLHttpRequest -> 403
    let csrf_fail = h
        .client
        .post(h.url("/admin/api/bots"))
        .header(reqwest::header::COOKIE, &cookie_pair)
        .json(&json!({
            "real_token": real_bot_token,
            "logout_cloud": true
        }))
        .send()
        .await
        .expect("csrf fail");
    assert_eq!(csrf_fail.status(), StatusCode::FORBIDDEN);

    // 3. Create bot with cookie + X-Requested-With: XMLHttpRequest and logout_cloud: true
    let create_bot_resp = h
        .client
        .post(h.url("/admin/api/bots"))
        .header(reqwest::header::COOKIE, &cookie_pair)
        .header("X-Requested-With", "XMLHttpRequest")
        .json(&json!({
            "real_token": real_bot_token,
            "logout_cloud": true,
            "ingress_mode": "managed_webhook"
        }))
        .send()
        .await
        .expect("create bot");
    assert_eq!(create_bot_resp.status(), StatusCode::CREATED);
    let create_bot_text = create_bot_resp.text().await.unwrap();
    assert!(
        !create_bot_text.contains(real_bot_token),
        "real token exposed in create bot response: {create_bot_text}"
    );
    let created_bot: Value = serde_json::from_str(&create_bot_text).unwrap();
    let bot_id = created_bot["id"].as_i64().unwrap();
    assert_eq!(created_bot["real_token_masked"], "777888999:****999");

    // Verify mock Cloud API received /bot<REAL_TOKEN>/logOut and mock upstream received getMe
    {
        let logouts = h.cloud_state.logout_tokens.lock().await;
        assert_eq!(logouts.as_slice(), &[real_bot_token]);
        let calls = h.upstream_state.calls.lock().await;
        assert!(calls
            .iter()
            .any(|c| c.token == real_bot_token && c.api_method.eq_ignore_ascii_case("getMe")));
    }

    // 4. Bearer API key auth: create, list, rotate, disable virtual token
    let api_key = h.config.admin_api_key.as_deref().unwrap();
    let create_tok_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot_id,
            "name": "admin-created-tok",
            "allow_methods": ["getMe", "sendMessage"]
        }))
        .send()
        .await
        .expect("create token");
    assert_eq!(create_tok_resp.status(), StatusCode::CREATED);
    let created_tok: Value = create_tok_resp.json().await.unwrap();
    let token_id = created_tok["token"]["id"].as_i64().unwrap();
    let old_plain = created_tok["plain_token"].as_str().unwrap().to_string();

    let list_tok_resp: Value = h
        .client
        .get(h.url(&format!("/admin/api/tokens?bot_id={bot_id}")))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list_tok_resp.as_array().unwrap().len(), 1);

    // Rotate virtual token
    let rotate_resp = h
        .client
        .post(h.url(&format!("/admin/api/tokens/{token_id}/rotate")))
        .bearer_auth(api_key)
        .send()
        .await
        .expect("rotate token");
    assert_eq!(rotate_resp.status(), StatusCode::OK);
    let rotated: Value = rotate_resp.json().await.unwrap();
    let new_plain = rotated["plain_token"].as_str().unwrap().to_string();
    assert_ne!(old_plain, new_plain);

    // Old token fails with 401, new rotated token works with 200
    let old_call = h
        .client
        .get(h.url(&format!("/bot{old_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(old_call.status(), StatusCode::UNAUTHORIZED);

    let new_call = h
        .client
        .get(h.url(&format!("/bot{new_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(new_call.status(), StatusCode::OK);

    // Disable token -> 401 official Telegram invalid token error (never leaks virtual token)
    let disable_resp = h
        .client
        .patch(h.url(&format!("/admin/api/tokens/{token_id}")))
        .bearer_auth(api_key)
        .json(&json!({ "enabled": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(disable_resp.status(), StatusCode::OK);

    let disabled_call = h
        .client
        .get(h.url(&format!("/bot{new_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled_call.status(), StatusCode::UNAUTHORIZED);
    let disabled_body: Value = disabled_call.json().await.unwrap();
    assert_eq!(disabled_body["ok"], false);
    assert_eq!(disabled_body["error_code"], 401);
    assert_eq!(
        disabled_body["description"],
        "Unauthorized: invalid token specified"
    );

    // 5. Query /admin/api/audit (wait briefly for async audit worker)
    let mut audit_rows = Vec::new();
    for _ in 0..50 {
        let rows: Value = h
            .client
            .get(h.url("/admin/api/audit?limit=20"))
            .bearer_auth(api_key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        audit_rows = rows.as_array().cloned().unwrap_or_default();
        if audit_rows.len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(audit_rows.len() >= 3);
    let audit_serialized = serde_json::to_string(&audit_rows).unwrap();
    assert!(!audit_serialized.contains(real_bot_token));

    // Regression 3: Audit filter values match backend ("allowed" / "denied")
    let allowed_rows: Value = h
        .client
        .get(h.url("/admin/api/audit?decision=allowed&limit=20"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let allowed_arr = allowed_rows.as_array().unwrap();
    assert!(!allowed_arr.is_empty());
    assert!(allowed_arr.iter().all(|r| r["decision"] == "allowed"));

    let denied_rows: Value = h
        .client
        .get(h.url("/admin/api/audit?decision=denied&limit=20"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let denied_arr = denied_rows.as_array().unwrap();
    assert!(!denied_arr.is_empty());
    assert!(denied_arr.iter().all(|r| r["decision"] == "denied"));

    // 6. Trigger POST /admin/api/maintenance/cleanup (place an expired file first)
    let expired_file: PathBuf = h
        .config
        .tg_data_dir
        .join(real_bot_token)
        .join("documents/expired.bin");
    std::fs::create_dir_all(expired_file.parent().unwrap()).unwrap();
    {
        let mut f = std::fs::File::create(&expired_file).unwrap();
        std::io::Write::write_all(&mut f, &[0xAB; 2048]).unwrap();
        let old_time = SystemTime::now() - Duration::from_secs(3 * 3600);
        f.set_modified(old_time).unwrap();
    }

    let cleanup_resp = h
        .client
        .post(h.url("/admin/api/maintenance/cleanup"))
        .header(reqwest::header::COOKIE, &cookie_pair)
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .expect("cleanup");
    assert_eq!(cleanup_resp.status(), StatusCode::OK);
    let cleanup_json: Value = cleanup_resp.json().await.unwrap();
    assert!(cleanup_json["removed_files"].as_u64().unwrap() >= 1);
    assert!(cleanup_json["freed_bytes"].as_u64().unwrap() >= 2048);

    // 7. Download GET /admin/api/maintenance/backup -> verify SQLite magic header "SQLite format 3"
    let backup_resp = h
        .client
        .get(h.url("/admin/api/maintenance/backup"))
        .bearer_auth(api_key)
        .send()
        .await
        .expect("backup");
    assert_eq!(backup_resp.status(), StatusCode::OK);
    let backup_bytes = backup_resp.bytes().await.unwrap();
    assert!(
        backup_bytes.starts_with(b"SQLite format 3"),
        "backup missing SQLite magic header"
    );

    // 8. Check GET /metrics, GET /healthz, GET /readyz
    let metrics_resp = h
        .client
        .get(h.url("/metrics"))
        .send()
        .await
        .expect("metrics");
    assert_eq!(metrics_resp.status(), StatusCode::OK);
    let metrics_text = metrics_resp.text().await.unwrap();
    assert!(metrics_text.contains("mangobox_requests_total"));
    assert!(metrics_text.contains("mangobox_bots_total 1"));

    let healthz = h.client.get(h.url("/healthz")).send().await.unwrap();
    assert_eq!(healthz.status(), StatusCode::OK);
    let healthz_json: Value = healthz.json().await.unwrap();
    assert_eq!(healthz_json["ok"], true);
    assert_eq!(healthz_json["status"], "alive");

    let readyz = h.client.get(h.url("/readyz")).send().await.unwrap();
    assert_eq!(readyz.status(), StatusCode::OK);
    let readyz_json: Value = readyz.json().await.unwrap();
    assert_eq!(readyz_json["ok"], true);
    assert_eq!(readyz_json["status"], "ready");
}

#[tokio::test]
async fn test_payments_callback_preset_combined_filters_dispatch() {
    let h = TestHarness::start().await;
    let bot = h
        .create_bot_direct(
            777_888_999,
            "777888999:PAYMENTS_BOT_SECRET",
            IngressMode::ManagedWebhook,
        )
        .await;

    let (pay_tok, pay_vtoken) = h
        .store
        .create_virtual_token(CreateTokenInput {
            bot_id: bot.id,
            name: "payments-svc".to_string(),
            comment: String::new(),
            allow_methods: vec!["*".to_string()],
            deny_methods: vec![],
            allowed_chat_ids: vec![],
            allowed_ips: vec![],
            allowed_asns: vec![],
            auto_block_on_blacklist: false,
            allow_file_download: false,
            rate_limit_rps: 0,
            rate_limit_burst: 5,
            allow_updates: true,
            update_mode: UpdateMode::Fanout,
            routing_group: "payments".to_string(),
            filter_update_types: vec![
                "message".to_string(),
                "callback_query".to_string(),
                "pre_checkout_query".to_string(),
                "shipping_query".to_string(),
            ],
            filter_chat_ids: vec![],
            filter_user_ids: vec![],
            filter_command_prefixes: vec!["/pay".to_string(), "/buy".to_string()],
            filter_callback_prefixes: vec!["pay:".to_string(), "checkout:".to_string()],
            enabled: true,
        })
        .await
        .expect("create payments token");

    let updates = [
        json!({ "update_id": 1, "message": { "chat": { "id": 10 }, "text": "/pay pro" } }),
        json!({ "update_id": 2, "message": { "chat": { "id": 10 }, "text": "random chat" } }),
        json!({ "update_id": 3, "callback_query": { "id": "c1", "from": { "id": 20 }, "message": { "chat": { "id": 10 } }, "data": "pay:order_42" } }),
        json!({ "update_id": 4, "callback_query": { "id": "c2", "from": { "id": 20 }, "message": { "chat": { "id": 10 } }, "data": "menu:back" } }),
        json!({ "update_id": 5, "pre_checkout_query": { "id": "pc1", "from": { "id": 20 }, "currency": "USD", "total_amount": 500 } }),
    ];

    for upd in updates {
        let resp = h
            .client
            .post(h.url(&format!("/tg-webhook/{}", bot.id)))
            .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
            .json(&upd)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    // Wait for async dispatch into polling queue
    let mut got_ids = Vec::new();
    for _ in 0..40 {
        let poll = h
            .client
            .post(h.url(&format!("/bot{pay_vtoken}/getUpdates")))
            .json(&json!({ "timeout": 0 }))
            .send()
            .await
            .unwrap();
        assert_eq!(poll.status(), StatusCode::OK);
        let body: Value = poll.json().await.unwrap();
        for item in body["result"].as_array().unwrap() {
            got_ids.push(item["update_id"].as_i64().unwrap());
        }
        if got_ids.len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(
        got_ids,
        vec![1, 3, 5],
        "expected /pay, pay:, and pre_checkout_query; got {got_ids:?} for token {}",
        pay_tok.id
    );
}

#[tokio::test]
async fn test_telegram_backup_config_run_and_error_redaction() {
    let h = TestHarness::start().await;
    let api_key = h.config.admin_api_key.as_deref().unwrap();
    let real_token = "888999000:BACKUP_REAL_SECRET_XYZ";
    let bot = h
        .create_bot_direct(888_999_000, real_token, IngressMode::ManagedPolling)
        .await;
    let _tok = h.create_token_direct(bot.id, "backup-test-tok").await;

    // 1. Validation checks on PUT /admin/api/maintenance/telegram-backup
    let bad_interval = h
        .client
        .put(h.url("/admin/api/maintenance/telegram-backup"))
        .bearer_auth(api_key)
        .json(&json!({
            "enabled": false,
            "bot_id": bot.id,
            "chat_id": -1001234567890_i64,
            "message_thread_id": null,
            "interval_hours": 0
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_interval.status(), StatusCode::BAD_REQUEST);

    let bad_missing_chat = h
        .client
        .put(h.url("/admin/api/maintenance/telegram-backup"))
        .bearer_auth(api_key)
        .json(&json!({
            "enabled": true,
            "bot_id": bot.id,
            "chat_id": null,
            "message_thread_id": null,
            "interval_hours": 24
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_missing_chat.status(), StatusCode::BAD_REQUEST);

    // 2. Save valid configuration
    let save_resp = h
        .client
        .put(h.url("/admin/api/maintenance/telegram-backup"))
        .bearer_auth(api_key)
        .json(&json!({
            "enabled": true,
            "bot_id": bot.id,
            "chat_id": -1001234567890_i64,
            "message_thread_id": 77,
            "interval_hours": 12
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(save_resp.status(), StatusCode::OK);
    let saved_json: Value = save_resp.json().await.unwrap();
    assert_eq!(saved_json["enabled"], true);
    assert_eq!(saved_json["bot_id"], bot.id);
    assert_eq!(saved_json["chat_id"], -1001234567890_i64);
    assert_eq!(saved_json["message_thread_id"], 77);
    assert_eq!(saved_json["interval_hours"], 12);

    // 3. Trigger immediate backup via POST /admin/api/maintenance/telegram-backup/run
    let run_resp = h
        .client
        .post(h.url("/admin/api/maintenance/telegram-backup/run"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(run_resp.status(), StatusCode::OK);
    let run_json: Value = run_resp.json().await.unwrap();
    assert_eq!(run_json["ok"], true);
    assert_eq!(run_json["status"], "ok");
    assert!(run_json["file_size_bytes"].as_u64().unwrap() > 1024);

    // Verify mock upstream received sendDocument with real token, valid SQLite document, chat_id, thread_id, and caption
    let calls = h.upstream_state.calls.lock().await.clone();
    let send_doc = calls
        .iter()
        .rev()
        .find(|c| c.api_method.eq_ignore_ascii_case("sendDocument"))
        .expect("upstream sendDocument call");
    assert_eq!(send_doc.token, real_token);
    assert!(send_doc.body_text.contains("chat_id=-1001234567890"));
    assert!(send_doc.body_text.contains("thread_id=77"));
    assert!(send_doc.body_text.contains("is_sqlite=true"));
    assert!(send_doc.body_text.contains("MANGOBOX_MASTER_KEY"));

    // Verify temp_dir has no leftover tg-backup-*.sqlite files
    let mut dir_entries = std::fs::read_dir(&h.config.temp_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    dir_entries.retain(|name| name.starts_with("tg-backup-"));
    assert!(
        dir_entries.is_empty(),
        "temporary backup files were not cleaned up: {dir_entries:?}"
    );

    // Verify GET reflects ok status
    let get_resp = h
        .client
        .get(h.url("/admin/api/maintenance/telegram-backup"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    let get_json: Value = get_resp.json().await.unwrap();
    assert_eq!(get_json["last_status"], "ok");
    assert!(get_json["last_run_at"].as_str().is_some());

    // 4. Upstream error containing real_token must be redacted in last_error
    h.upstream_state.fail_send_document.lock().await.insert(
        real_token.to_string(),
        format!("Bad Request: chat not found for {real_token}"),
    );

    let err_run_resp = h
        .client
        .post(h.url("/admin/api/maintenance/telegram-backup/run"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(err_run_resp.status(), StatusCode::OK);
    let err_run_json: Value = err_run_resp.json().await.unwrap();
    assert_eq!(err_run_json["ok"], false);
    assert_eq!(err_run_json["status"], "error");
    let err_msg = err_run_json["error"].as_str().unwrap();
    assert!(
        !err_msg.contains(real_token),
        "real token leaked: {err_msg}"
    );
    assert!(
        err_msg.contains("[REDACTED]"),
        "expected redaction in: {err_msg}"
    );

    let get_err_json: Value = h
        .client
        .get(h.url("/admin/api/maintenance/telegram-backup"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(get_err_json["last_status"], "error");
    let stored_err = get_err_json["last_error"].as_str().unwrap();
    assert!(!stored_err.contains(real_token));
}

#[tokio::test]
async fn test_status_stream_sse_and_spa_routes() {
    let h = TestHarness::start().await;
    let api_key = h.config.admin_api_key.as_deref().unwrap();

    // SPA routes must serve index.html for browser refreshes on tab URLs
    for path in [
        "/admin/bots",
        "/admin/tokens",
        "/admin/security",
        "/admin/audit",
    ] {
        let html_resp = h.client.get(h.url(path)).send().await.unwrap();
        assert_eq!(html_resp.status(), StatusCode::OK, "SPA route {path}");
        let ct = html_resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(
            ct.contains("text/html"),
            "unexpected content-type for {path}: {ct}"
        );
    }

    // Verify SSE /admin/api/status/stream
    let mut sse_resp = h
        .client
        .get(h.url("/admin/api/status/stream"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);
    let sse_ct = sse_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        sse_ct.contains("text/event-stream"),
        "sse content-type: {sse_ct}"
    );

    let chunk = tokio::time::timeout(Duration::from_secs(3), sse_resp.chunk())
        .await
        .expect("timeout waiting for initial SSE frame")
        .unwrap()
        .expect("SSE byte chunk");
    let text = String::from_utf8_lossy(&chunk);
    assert!(text.contains("event: status"), "missing event name: {text}");
    assert!(text.contains("uptime_secs"), "missing uptime_secs: {text}");
    assert!(
        text.contains("requests_total"),
        "missing requests_total: {text}"
    );
}

#[tokio::test]
async fn test_security_blacklist_auto_lockdown_ip_asn_hosts_and_pdf_report() {
    let h = TestHarness::start().await;
    let api_key = h.config.admin_api_key.as_deref().unwrap();
    let real_token = "888888:REAL_SEC_TOKEN";
    let bot = h
        .create_bot_direct(888888, real_token, IngressMode::ManagedWebhook)
        .await;

    // 1. Configure Security Alerts & Daily PDF Report channel
    let sec_cfg_resp = h
        .client
        .put(h.url("/admin/api/security/config"))
        .bearer_auth(api_key)
        .json(&json!({
            "alerts_enabled": true,
            "daily_report_enabled": true,
            "bot_id": bot.id,
            "chat_id": -100999_i64,
            "message_thread_id": null,
            "report_hour_utc": 0
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sec_cfg_resp.status(), StatusCode::OK);

    // 2. Token with Cloudflare IP CIDR + ASN allowlist
    let fw_tok_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "fw-token",
            "comment": "Cloudflare worker key",
            "allow_methods": ["getMe", "sendMessage"],
            "allowed_ips": ["198.51.100.0/24"],
            "allowed_asns": [13335],
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(fw_tok_resp.status(), StatusCode::CREATED);
    let fw_json: Value = fw_tok_resp.json().await.unwrap();
    assert_eq!(fw_json["token"]["comment"], "Cloudflare worker key");
    let fw_plain = fw_json["plain_token"].as_str().unwrap().to_string();

    // Allowed IP + Allowed ASN + Country -> 200 OK first (also records api_client host)
    let ok_fw_resp = h
        .client
        .get(h.url(&format!("/bot{fw_plain}/getMe")))
        .header("CF-Connecting-IP", "198.51.100.42")
        .header("CF-ASN", "AS13335")
        .header("CF-IPCountry", "DE")
        .send()
        .await
        .unwrap();
    assert_eq!(ok_fw_resp.status(), StatusCode::OK);

    // Disallowed IP via Cloudflare header -> stealth 401 AND auto-disables token
    let bad_ip_resp = h
        .client
        .get(h.url(&format!("/bot{fw_plain}/getMe")))
        .header("CF-Connecting-IP", "203.0.113.77")
        .header("CF-ASN", "AS13335")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_ip_resp.status(), StatusCode::UNAUTHORIZED);
    let bad_ip_body = bad_ip_resp.text().await.unwrap();
    assert!(bad_ip_body.contains("Unauthorized: invalid token specified"));
    assert!(!bad_ip_body.contains("allowed_ips"));
    assert!(!bad_ip_body.to_lowercase().contains("virtual"));

    // Even valid IP/ASN fails now because token was auto-disabled
    let fw_after_lock = h
        .client
        .get(h.url(&format!("/bot{fw_plain}/getMe")))
        .header("CF-Connecting-IP", "198.51.100.42")
        .header("CF-ASN", "AS13335")
        .send()
        .await
        .unwrap();
    assert_eq!(fw_after_lock.status(), StatusCode::UNAUTHORIZED);

    // Separate token verifying wrong ASN also auto-disables token
    let fw_asn_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "fw-asn-token",
            "allow_methods": ["getMe"],
            "allowed_ips": ["198.51.100.0/24"],
            "allowed_asns": [13335],
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(fw_asn_resp.status(), StatusCode::CREATED);
    let fw_asn_json: Value = fw_asn_resp.json().await.unwrap();
    let fw_asn_plain = fw_asn_json["plain_token"].as_str().unwrap().to_string();

    let bad_asn_resp = h
        .client
        .get(h.url(&format!("/bot{fw_asn_plain}/getMe")))
        .header("CF-Connecting-IP", "198.51.100.42")
        .header("CF-ASN", "AS15169")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_asn_resp.status(), StatusCode::UNAUTHORIZED);
    let bad_asn_body = bad_asn_resp.text().await.unwrap();
    assert!(bad_asn_body.contains("Unauthorized: invalid token specified"));
    assert!(!bad_asn_body.contains("allowed_asns"));
    assert!(!bad_asn_body.to_lowercase().contains("virtual"));

    let fw_asn_after = h
        .client
        .get(h.url(&format!("/bot{fw_asn_plain}/getMe")))
        .header("CF-Connecting-IP", "198.51.100.42")
        .header("CF-ASN", "AS13335")
        .send()
        .await
        .unwrap();
    assert_eq!(fw_asn_after.status(), StatusCode::UNAUTHORIZED);

    // 3. Stolen token tries blacklisted setWebhook -> auto-disabled, stealth 401 response + Telegram security alert
    let lock_tok_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "stolen-worker",
            "allow_methods": ["*"],
            "deny_methods": ["setWebhook", "getWebhookInfo", "logOut"],
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(lock_tok_resp.status(), StatusCode::CREATED);
    let lock_json: Value = lock_tok_resp.json().await.unwrap();
    let lock_id = lock_json["token"]["id"].as_i64().unwrap();
    let lock_plain = lock_json["plain_token"].as_str().unwrap().to_string();

    let hijack_resp = h
        .client
        .post(h.url(&format!("/bot{lock_plain}/setWebhook")))
        .header("CF-Connecting-IP", "45.33.32.156")
        .header("CF-IPCountry", "NL")
        .json(&json!({ "url": "https://attacker.example/steal" }))
        .send()
        .await
        .unwrap();
    assert_eq!(hijack_resp.status(), StatusCode::UNAUTHORIZED);
    let hijack_body: Value = hijack_resp.json().await.unwrap();
    assert_eq!(hijack_body["ok"], false);
    assert_eq!(hijack_body["error_code"], 401);
    assert_eq!(
        hijack_body["description"],
        "Unauthorized: invalid token specified"
    );

    // Token must now be disabled automatically in DB/cache -> subsequent getMe also fails 401
    let follow_resp = h
        .client
        .get(h.url(&format!("/bot{lock_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(follow_resp.status(), StatusCode::UNAUTHORIZED);
    let follow_body: Value = follow_resp.json().await.unwrap();
    assert_eq!(
        follow_body["description"],
        "Unauthorized: invalid token specified"
    );

    // 3b. Calling getWebhookInfo on an allow_updates=false / restricted token auto-disables with stealth 401
    let probe_tok_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "probe-worker",
            "allow_methods": ["getMe", "sendMessage"],
            "deny_methods": ["getWebhookInfo"],
            "allow_updates": false,
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(probe_tok_resp.status(), StatusCode::CREATED);
    let probe_json: Value = probe_tok_resp.json().await.unwrap();
    let probe_id = probe_json["token"]["id"].as_i64().unwrap();
    let probe_plain = probe_json["plain_token"].as_str().unwrap().to_string();

    let webhook_info_probe = h
        .client
        .get(h.url(&format!("/bot{probe_plain}/getWebhookInfo")))
        .send()
        .await
        .unwrap();
    assert_eq!(webhook_info_probe.status(), StatusCode::UNAUTHORIZED);
    let probe_err_body: Value = webhook_info_probe.json().await.unwrap();
    assert_eq!(
        probe_err_body["description"],
        "Unauthorized: invalid token specified"
    );

    let probe_follow = h
        .client
        .get(h.url(&format!("/bot{probe_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(probe_follow.status(), StatusCode::UNAUTHORIZED);

    // 3c. Method not in whitelist (empty deny_methods) -> auto-disables token
    let wl_tok_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "wl-only",
            "allow_methods": ["getMe", "sendMessage"],
            "deny_methods": [],
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(wl_tok_resp.status(), StatusCode::CREATED);
    let wl_json: Value = wl_tok_resp.json().await.unwrap();
    let wl_id = wl_json["token"]["id"].as_i64().unwrap();
    let wl_plain = wl_json["plain_token"].as_str().unwrap().to_string();

    let wl_deny = h
        .client
        .post(h.url(&format!("/bot{wl_plain}/deleteMessage")))
        .json(&json!({ "chat_id": 1001, "message_id": 1 }))
        .send()
        .await
        .unwrap();
    assert_eq!(wl_deny.status(), StatusCode::UNAUTHORIZED);
    let wl_follow = h
        .client
        .get(h.url(&format!("/bot{wl_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(wl_follow.status(), StatusCode::UNAUTHORIZED);

    // 3d. Disallowed chat_id -> auto-disables token
    let chat_tok_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "chat-scoped",
            "allow_methods": ["*"],
            "allowed_chat_ids": [1001],
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(chat_tok_resp.status(), StatusCode::CREATED);
    let chat_json: Value = chat_tok_resp.json().await.unwrap();
    let chat_id_tok = chat_json["token"]["id"].as_i64().unwrap();
    let chat_plain = chat_json["plain_token"].as_str().unwrap().to_string();

    let bad_chat_lock = h
        .client
        .post(h.url(&format!("/bot{chat_plain}/sendMessage")))
        .json(&json!({ "chat_id": 9999, "text": "intruder" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_chat_lock.status(), StatusCode::UNAUTHORIZED);
    let good_chat_after = h
        .client
        .post(h.url(&format!("/bot{chat_plain}/sendMessage")))
        .json(&json!({ "chat_id": 1001, "text": "after-lock" }))
        .send()
        .await
        .unwrap();
    assert_eq!(good_chat_after.status(), StatusCode::UNAUTHORIZED);

    // 3e. Send-only token (allow_updates=false) calling getUpdates -> auto-disables token
    let send_only_resp = h
        .client
        .post(h.url("/admin/api/tokens"))
        .bearer_auth(api_key)
        .json(&json!({
            "bot_id": bot.id,
            "name": "send-only-lock",
            "allow_methods": ["*"],
            "allow_updates": false,
            "update_mode": "none",
            "auto_block_on_blacklist": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(send_only_resp.status(), StatusCode::CREATED);
    let send_only_json: Value = send_only_resp.json().await.unwrap();
    let send_only_id = send_only_json["token"]["id"].as_i64().unwrap();
    let send_only_plain = send_only_json["plain_token"].as_str().unwrap().to_string();

    let get_updates_lock = h
        .client
        .post(h.url(&format!("/bot{send_only_plain}/getUpdates")))
        .json(&json!({ "timeout": 0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(get_updates_lock.status(), StatusCode::UNAUTHORIZED);
    let send_only_after = h
        .client
        .get(h.url(&format!("/bot{send_only_plain}/getMe")))
        .send()
        .await
        .unwrap();
    assert_eq!(send_only_after.status(), StatusCode::UNAUTHORIZED);

    let tokens_after: Value = h
        .client
        .get(h.url(&format!("/admin/api/tokens?bot_id={}", bot.id)))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    for expected_disabled_id in [lock_id, probe_id, wl_id, chat_id_tok, send_only_id] {
        let tok_entry = tokens_after
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"].as_i64() == Some(expected_disabled_id))
            .unwrap();
        assert_eq!(tok_entry["enabled"], false);
    }

    // Poll briefly for async Telegram security alert sendMessage
    let mut found_alert = false;
    for _ in 0..30 {
        let calls = h.upstream_state.calls.lock().await.clone();
        if calls.iter().any(|c| {
            c.api_method.eq_ignore_ascii_case("sendMessage")
                && c.body_text.contains("45.33.32.156")
                && c.body_text.contains("setWebhook")
                && c.body_text.contains("attacker.example")
                && c.body_text.contains("stolen-worker")
                && !c.body_text.contains(real_token)
        }) {
            found_alert = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        found_alert,
        "expected Telegram security alert with IP, token, method, and target"
    );

    // 4. Inbound webhook sender tracking
    let wh_resp = h
        .client
        .post(h.url(&format!("/tg-webhook/{}", bot.id)))
        .header("CF-Connecting-IP", "149.154.167.220")
        .header("X-Telegram-Bot-Api-Secret-Token", &bot.webhook_secret)
        .json(&json!({ "update_id": 999001, "message": { "message_id": 1, "date": 1, "chat": { "id": 123, "type": "private" }, "text": "hi" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(wh_resp.status(), StatusCode::OK);

    // Wait briefly for background observed_hosts & audit_tx persistence
    let mut hosts_ok = false;
    for _ in 0..30 {
        let hosts: Value = h
            .client
            .get(h.url("/admin/api/security/hosts"))
            .bearer_auth(api_key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let arr = hosts.as_array().unwrap();
        let has_sender = arr.iter().any(|r| {
            r["ip"].as_str() == Some("149.154.167.220")
                && r["role"].as_str() == Some("update_sender")
        });
        let has_client = arr.iter().any(|r| {
            r["ip"].as_str() == Some("198.51.100.42") && r["role"].as_str() == Some("api_client")
        });
        if has_sender && has_client {
            hosts_ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        hosts_ok,
        "expected update_sender and api_client in observed_hosts"
    );

    // 5. Daily PDF download & send to Telegram
    let pdf_resp = h
        .client
        .get(h.url("/admin/api/reports/daily.pdf"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(pdf_resp.status(), StatusCode::OK);
    let pdf_ct = pdf_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert_eq!(pdf_ct, "application/pdf");
    let pdf_bytes = pdf_resp.bytes().await.unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(String::from_utf8_lossy(&pdf_bytes).ends_with("%%EOF\n"));

    let send_pdf_resp = h
        .client
        .post(h.url("/admin/api/reports/daily/send"))
        .bearer_auth(api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(send_pdf_resp.status(), StatusCode::OK);
    let send_pdf_json: Value = send_pdf_resp.json().await.unwrap();
    assert_eq!(send_pdf_json["ok"], true);
    assert!(send_pdf_json["pdf_size_bytes"].as_u64().unwrap() > 500);
}
