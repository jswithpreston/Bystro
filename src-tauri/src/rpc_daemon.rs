// Loopback JSON-RPC daemon for the browser extension.
//
// Threat model: any web page can send requests to 127.0.0.1, and DNS rebinding can make a
// hostile origin look like "localhost". So every request must (1) carry a Host we expect,
// (2) not come from a normal web origin, (3) present the secret bearer token, and
// (4) be application/json with a small body.

use crate::download_engine::RequestContext;
use crate::download_manager::{ConfirmMode, DownloadManager};
use crate::security::{sanitize_filename, validate_source, validate_url};
use crate::sqlite_db::{Database, NewDownload};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::header::{HeaderMap, AUTHORIZATION, CONTENT_TYPE, HOST, ORIGIN};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

const MAX_BODY_BYTES: usize = 64 * 1024;
/// Loopback port the browser extension talks to (also fixed in its manifest).
pub const RPC_PORT: u16 = 18442;

const MAX_CONNECTIONS: usize = 64;

/// What the UI can truthfully say about the daemon.
#[derive(Default)]
pub struct DaemonStatus {
    listening: AtomicBool,
    /// Unix seconds of the last request that passed every auth check; 0 = never.
    last_extension_seen: AtomicI64,
    bind_error: Mutex<Option<String>>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DaemonStatusSnapshot {
    pub listening: bool,
    pub port: u16,
    pub bind_error: Option<String>,
    /// Unix seconds of the last authenticated request from the extension; null = never.
    #[ts(type = "number | null")]
    pub last_extension_seen: Option<i64>,
}

impl DaemonStatus {
    pub fn set_listening(&self) {
        self.listening.store(true, Ordering::Relaxed);
    }

    pub fn set_bind_error(&self, msg: String) {
        self.listening.store(false, Ordering::Relaxed);
        *self.bind_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg);
    }

    fn touch(&self) {
        self.last_extension_seen
            .store(chrono::Utc::now().timestamp(), Ordering::Relaxed);
    }

    pub fn snapshot(&self, port: u16) -> DaemonStatusSnapshot {
        let seen = self.last_extension_seen.load(Ordering::Relaxed);
        DaemonStatusSnapshot {
            listening: self.listening.load(Ordering::Relaxed),
            port,
            bind_error: self
                .bind_error
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            last_extension_seen: (seen > 0).then_some(seen),
        }
    }
}

#[derive(Clone)]
pub struct RpcContext {
    pub db: Database,
    pub manager: DownloadManager,
    pub token: Arc<String>,
    pub port: u16,
    pub status: Arc<DaemonStatus>,
}

/// Load the pairing token from `path`, creating it (mode 0600 on Unix) on first run.
pub fn load_or_create_token(path: &Path) -> std::io::Result<String> {
    if let Ok(existing) = std::fs::read_to_string(path) {
        let t = existing.trim();
        if t.len() >= 32 {
            return Ok(t.to_string());
        }
    }
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(token.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, &token)?;
    Ok(token)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn is_extension_origin(origin: &str) -> bool {
    origin.starts_with("chrome-extension://") || origin.starts_with("moz-extension://")
}

fn json_response(status: StatusCode, body: Value, origin: Option<&str>) -> Response<Full<Bytes>> {
    let mut b = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json");
    if let Some(o) = origin.filter(|o| is_extension_origin(o)) {
        b = b
            .header("Access-Control-Allow-Origin", o)
            .header("Vary", "Origin");
    }
    b.body(Full::new(Bytes::from(body.to_string()))).unwrap()
}

fn rpc_error(code: i32, message: &str, id: Value, origin: Option<&str>) -> Response<Full<Bytes>> {
    // JSON-RPC errors travel in a 200 response; HTTP status is for transport problems.
    json_response(
        StatusCode::OK,
        json!({ "jsonrpc": "2.0", "error": { "code": code, "message": message }, "id": id }),
        origin,
    )
}

/// Transport-level checks that run before the body is read.
pub fn precheck(
    ctx: &RpcContext,
    method: &Method,
    headers: &HeaderMap,
) -> Result<(), Response<Full<Bytes>>> {
    let origin = headers.get(ORIGIN).and_then(|v| v.to_str().ok());
    let deny =
        |status: StatusCode, msg: &str| Err(json_response(status, json!({ "error": msg }), origin));

    // (1) DNS-rebinding defence
    let host = headers
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ok_host = [
        format!("127.0.0.1:{}", ctx.port),
        format!("localhost:{}", ctx.port),
    ];
    if !ok_host.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        return deny(StatusCode::FORBIDDEN, "invalid Host header");
    }
    // (2) only browser extensions (or non-browser clients without an Origin) may call us
    if let Some(o) = origin {
        if !is_extension_origin(o) {
            return deny(StatusCode::FORBIDDEN, "origin not allowed");
        }
    }
    if method == Method::OPTIONS {
        // Preflight carries no credentials; answer it for allowed origins only.
        return Err(Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header("Access-Control-Allow-Origin", origin.unwrap_or(""))
            .header("Access-Control-Allow-Methods", "POST, OPTIONS")
            .header(
                "Access-Control-Allow-Headers",
                "Authorization, Content-Type",
            )
            .header("Access-Control-Max-Age", "600")
            .header("Vary", "Origin")
            .body(Full::new(Bytes::new()))
            .unwrap());
    }
    if method != Method::POST {
        return deny(StatusCode::METHOD_NOT_ALLOWED, "POST only");
    }
    // (3) bearer token
    let supplied = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if !constant_time_eq(supplied.as_bytes(), ctx.token.as_bytes()) {
        return deny(StatusCode::UNAUTHORIZED, "missing or invalid token");
    }
    // (4) a CORS "simple request" can't be application/json without a preflight
    let ct = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !ct.to_ascii_lowercase().starts_with("application/json") {
        return deny(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Content-Type must be application/json",
        );
    }
    Ok(())
}

/// Dispatch one already-authenticated JSON-RPC body.
pub fn process_body(ctx: &RpcContext, body: &[u8], origin: Option<&str>) -> Response<Full<Bytes>> {
    let Ok(req) = serde_json::from_slice::<Value>(body) else {
        return rpc_error(-32700, "Parse error", Value::Null, origin);
    };
    let Some(obj) = req.as_object() else {
        return rpc_error(
            -32600,
            "Invalid Request (batches are not supported)",
            Value::Null,
            origin,
        );
    };
    let is_notification = !obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return rpc_error(-32600, "Invalid Request", id, origin);
    };
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    let result: Result<Value, (i32, String)> = match method {
        "ping" => Ok(json!("pong")),
        "catch_download" => catch_download(ctx, &params),
        "download_status" => download_status(ctx, &params),
        "confirm_download" => {
            if let Some(id) = params.get("id").and_then(Value::as_str) {
                ctx.manager.confirm(id);
            }
            Ok(json!({ "ok": true }))
        }
        "discard_download" => discard_download(ctx, &params),
        _ => Err((-32601, "Method not found".into())),
    };

    if is_notification {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(Full::new(Bytes::new()))
            .unwrap();
    }
    match result {
        Ok(v) => json_response(
            StatusCode::OK,
            json!({ "jsonrpc": "2.0", "result": v, "id": id }),
            origin,
        ),
        Err((code, msg)) => rpc_error(code, &msg, id, origin),
    }
}

fn catch_download(ctx: &RpcContext, params: &Value) -> Result<Value, (i32, String)> {
    let raw_url = params
        .get("url")
        .and_then(Value::as_str)
        .ok_or((-32602, "params.url is required".to_string()))?;
    let mut source = validate_source(raw_url).map_err(|e| (-32602, e))?;
    // FTP logins stay in memory: the stored URL and the log never carry them.
    let (clean_url, ftp_creds) = crate::ftp::split_credentials(&source.url);
    source.url = clean_url;
    let name = match params.get("filename").and_then(Value::as_str) {
        Some(n) if !n.trim().is_empty() => sanitize_filename(n),
        // Unknown: leave empty so the engine names the file from the server's
        // Content-Disposition (or the final URL) once it has probed the server.
        _ if source.kind == crate::kind::Kind::Http => String::new(),
        // Other backends have no probe step, so name them from the link itself.
        _ => crate::meta::name_for_source(&source),
    };
    let id = uuid::Uuid::new_v4().to_string();
    let text = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|v| !v.trim().is_empty())
    };
    // Optional integrity check: the engine fails the download if the hash differs.
    let expected_sha256 = match text("sha256") {
        Some(h) => Some(
            crate::download_engine::normalize_sha256(&h)
                .ok_or((-32602, "params.sha256 must be 64 hex digits".to_string()))?,
        ),
        None => None,
    };
    // The page that linked to the file is only a hint, so accept it only if it is http(s).
    let referer = text("referrer").filter(|r| validate_url(r).is_ok());
    ctx.manager.set_request_context(
        &id,
        RequestContext {
            cookie: text("cookies"),
            referer,
            user_agent: text("user_agent"),
        },
    );
    ctx.db
        .insert_download(&NewDownload {
            id: &id,
            name: &name,
            url: &source.url,
            total_size: 0, // the engine reads the real size from the server
            category: "web_intercept",
            priority: "high",
            connections_count: ctx.manager.connections_for(None),
        })
        .map_err(|e| (-32603, format!("failed to queue download: {e}")))?;
    ctx.db
        .set_kind(&id, source.kind)
        .map_err(|e| (-32603, format!("failed to queue download: {e}")))?;
    if let Some(c) = ftp_creds {
        crate::ftp::register_credentials(&id, c);
    }
    if let Some(h) = &expected_sha256 {
        ctx.db
            .set_expected_sha256(&id, Some(h))
            .map_err(|e| (-32603, format!("failed to store checksum: {e}")))?;
    }
    ctx.db
        .log(&format!("Extension intercepted download: {}", source.url))
        .ok();
    if let Err(e) = ctx.manager.start(&id) {
        ctx.db.delete_download(&id).ok();
        ctx.manager.forget_context(&id);
        return Err((-32603, e));
    }
    // The extension asks for the app's Start / Cancel dialog for downloads it just took from the
    // browser. The download is already running; the dialog only decides whether it stays.
    // `true` / "app": the app's dialog. "browser": the extension's own popup answers.
    let mode = match params.get("confirm") {
        Some(Value::Bool(true)) => Some(ConfirmMode::App),
        Some(Value::String(s)) if s == "app" => Some(ConfirmMode::App),
        Some(Value::String(s)) if s == "browser" => Some(ConfirmMode::Browser),
        _ => None,
    };
    if let Some(m) = mode {
        ctx.manager.request_confirmation_mode(&id, m);
    }
    let confirm_mode = match mode {
        Some(ConfirmMode::App) => "app",
        Some(ConfirmMode::Browser) => "browser",
        None => "none",
    };
    Ok(json!({
        "status": "started",
        "download_id": id,
        "confirm": mode.is_some(),
        "confirm_mode": confirm_mode,
    }))
}

fn id_param(params: &Value) -> Result<&str, (i32, String)> {
    params
        .get("id")
        .and_then(Value::as_str)
        .ok_or((-32602, "params.id is required".to_string()))
}

/// Live state of one download for the browser popup. `status` is the UI status from
/// `dto::ui_status` ("downloading" covers queued; "idle" for unknown states). The stored URL
/// never carries credentials.
fn download_status(ctx: &RpcContext, params: &Value) -> Result<Value, (i32, String)> {
    let id = id_param(params)?;
    let row = ctx
        .db
        .get_download(id)
        .map_err(|e| (-32603, format!("failed to read download: {e}")))?
        .ok_or((-32004, "download not found".to_string()))?;
    Ok(json!({
        "id": row.id,
        "name": row.name,
        "url": row.url,
        "status": crate::dto::ui_status(&row.status),
        "downloaded": row.downloaded_bytes,
        "total_size": row.total_size,
        "error": row.error,
        "save_dir": ctx.manager.save_directory().to_string_lossy(),
        "kind": row.kind,
    }))
}

/// Cancel in the browser popup: only for downloads still waiting on an answer, so a leaked
/// token cannot delete arbitrary downloads.
fn discard_download(ctx: &RpcContext, params: &Value) -> Result<Value, (i32, String)> {
    let id = id_param(params)?.to_string();
    if !ctx.manager.is_pending_confirmation(&id) {
        return Err((-32004, "nothing to cancel for this id".to_string()));
    }
    let manager = ctx.manager.clone();
    tokio::spawn(async move {
        manager.discard(&id).await.ok();
    });
    Ok(json!({ "ok": true }))
}

async fn handle(
    req: Request<hyper::body::Incoming>,
    ctx: RpcContext,
) -> Result<Response<Full<Bytes>>, hyper::Error> {
    let (parts, body) = req.into_parts();
    let origin = parts
        .headers
        .get(ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if let Err(resp) = precheck(&ctx, &parts.method, &parts.headers) {
        return Ok(resp);
    }
    ctx.status.touch(); // the request is authenticated: an extension is really talking to us
    match Limited::new(body, MAX_BODY_BYTES).collect().await {
        Ok(collected) => Ok(process_body(&ctx, &collected.to_bytes(), origin.as_deref())),
        Err(_) => Ok(json_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "request body too large" }),
            origin.as_deref(),
        )),
    }
}

/// Bind the listener. Done separately so callers can report bind failures to the user.
pub async fn bind(addr: &str) -> std::io::Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(addr).await
}

pub async fn serve(listener: tokio::net::TcpListener, ctx: RpcContext) {
    ctx.status.set_listening();
    tracing::info!("JSON-RPC extension daemon listening on port {}", ctx.port);
    let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
            drop(stream); // over the connection cap
            continue;
        };
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |req| handle(req, ctx.clone()));
            let mut builder = auto::Builder::new(hyper_util::rt::TokioExecutor::new());
            builder
                .http1()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(10))
                .keep_alive(false);
            if let Err(err) = builder
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                tracing::debug!("RPC connection closed: {err}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::header::HeaderValue;

    fn ctx() -> (RpcContext, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("bystro-rpc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let manager = DownloadManager::new(db.clone(), dir.join("tmp"), dir.join("dl"));
        (
            RpcContext {
                db,
                manager,
                token: Arc::new("t".repeat(64)),
                port: 18442,
                status: Arc::new(DaemonStatus::default()),
            },
            dir,
        )
    }

    fn headers(
        host: &str,
        auth: Option<&str>,
        ct: Option<&str>,
        origin: Option<&str>,
    ) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(HOST, HeaderValue::from_str(host).unwrap());
        if let Some(a) = auth {
            h.insert(AUTHORIZATION, HeaderValue::from_str(a).unwrap());
        }
        if let Some(c) = ct {
            h.insert(CONTENT_TYPE, HeaderValue::from_str(c).unwrap());
        }
        if let Some(o) = origin {
            h.insert(ORIGIN, HeaderValue::from_str(o).unwrap());
        }
        h
    }

    fn status(c: &RpcContext, m: &Method, h: &HeaderMap) -> Option<StatusCode> {
        precheck(c, m, h).err().map(|r| r.status())
    }

    #[test]
    fn precheck_rejects_bad_requests_and_accepts_good_one() {
        let (c, dir) = ctx();
        let auth = format!("Bearer {}", "t".repeat(64));
        let good = headers(
            "127.0.0.1:18442",
            Some(&auth),
            Some("application/json"),
            Some("chrome-extension://abc"),
        );
        assert_eq!(status(&c, &Method::POST, &good), None);

        let h = headers(
            "evil.example:18442",
            Some(&auth),
            Some("application/json"),
            None,
        );
        assert_eq!(status(&c, &Method::POST, &h), Some(StatusCode::FORBIDDEN));
        let h = headers(
            "127.0.0.1:18442",
            Some(&auth),
            Some("application/json"),
            Some("https://evil.example"),
        );
        assert_eq!(status(&c, &Method::POST, &h), Some(StatusCode::FORBIDDEN));
        let h = headers("127.0.0.1:18442", None, Some("application/json"), None);
        assert_eq!(
            status(&c, &Method::POST, &h),
            Some(StatusCode::UNAUTHORIZED)
        );
        let h = headers(
            "127.0.0.1:18442",
            Some("Bearer wrong"),
            Some("application/json"),
            None,
        );
        assert_eq!(
            status(&c, &Method::POST, &h),
            Some(StatusCode::UNAUTHORIZED)
        );
        let h = headers("127.0.0.1:18442", Some(&auth), Some("text/plain"), None);
        assert_eq!(
            status(&c, &Method::POST, &h),
            Some(StatusCode::UNSUPPORTED_MEDIA_TYPE)
        );
        assert_eq!(
            status(&c, &Method::GET, &good),
            Some(StatusCode::METHOD_NOT_ALLOWED)
        );
        assert_eq!(
            status(&c, &Method::OPTIONS, &good),
            Some(StatusCode::NO_CONTENT)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    async fn body_json(r: Response<Full<Bytes>>) -> Value {
        let b = r.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&b).unwrap()
    }

    #[tokio::test]
    async fn rpc_dispatch_errors_and_ping() {
        let (c, dir) = ctx();
        let v = body_json(process_body(
            &c,
            br#"{"jsonrpc":"2.0","method":"ping","id":7}"#,
            None,
        ))
        .await;
        assert_eq!(v["result"], "pong");
        assert_eq!(v["id"], 7);
        let v = body_json(process_body(&c, b"not json", None)).await;
        assert_eq!(v["error"]["code"], -32700);
        let v = body_json(process_body(&c, br#"{"method":"nope","id":1}"#, None)).await;
        assert_eq!(v["error"]["code"], -32601);
        let v = body_json(process_body(&c, br#"[{"method":"ping","id":1}]"#, None)).await;
        assert_eq!(v["error"]["code"], -32600);
        let v = body_json(process_body(
            &c,
            br#"{"method":"catch_download","params":{"url":"file:///etc/passwd"},"id":1}"#,
            None,
        ))
        .await;
        assert_eq!(v["error"]["code"], -32602);
        let v = body_json(process_body(
            &c,
            br#"{"method":"catch_download","params":{},"id":null}"#,
            None,
        ))
        .await;
        assert_eq!(v["error"]["code"], -32602);
        assert!(
            c.db.get_all_downloads().unwrap().is_empty(),
            "rejected requests must not queue anything"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn daemon_status_reports_real_state() {
        let st = DaemonStatus::default();
        let s = st.snapshot(18442);
        assert!(!s.listening && s.last_extension_seen.is_none() && s.bind_error.is_none());
        st.set_listening();
        st.touch();
        let s = st.snapshot(18442);
        assert!(s.listening && s.last_extension_seen.is_some());
        st.set_bind_error("address in use".into());
        let s = st.snapshot(18442);
        assert!(!s.listening);
        assert_eq!(s.bind_error.as_deref(), Some("address in use"));
    }

    #[test]
    fn token_is_created_once_and_private() {
        let dir = std::env::temp_dir().join(format!("bystro-tok-{}", uuid::Uuid::new_v4()));
        let path = dir.join("rpc_token");
        let a = load_or_create_token(&path).unwrap();
        let b = load_or_create_token(&path).unwrap();
        assert_eq!(a, b);
        assert!(a.len() >= 32);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
