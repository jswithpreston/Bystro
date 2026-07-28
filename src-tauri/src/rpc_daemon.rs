// Local Loopback JSON-RPC Daemon Server for Bystro Browser Extension Interception
// Runs on localhost:18442 and receives intercepted web download payloads from Chrome/Firefox extension.

use std::sync::Arc;
use tokio::sync::Mutex;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use hyper_util::server::conn::auto;
use http_body_util::{Full, BodyExt};
use bytes::Bytes;
use serde_json::{json, Value};
use crate::sqlite_db::Database;

pub async fn start_rpc_server(addr: &str, db: Arc<Mutex<Database>>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("JSON-RPC extension daemon listening on {}", addr);

    loop {
        let (stream, _) = listener.accept().await?;
        let io = TokioIo::new(stream);
        let db_clone = Arc::clone(&db);

        tokio::spawn(async move {
            let service = service_fn(move |req: Request<hyper::body::Incoming>| {
                let db_inner = Arc::clone(&db_clone);
                async move { handle_rpc_request(req, db_inner).await }
            });

            if let Err(err) = auto::Builder::new(hyper_util::rt::TokioExecutor::new())
                .serve_connection(io, service)
                .await
            {
                tracing::debug!("RPC connection closed: {}", err);
            }
        });
    }
}

async fn handle_rpc_request(
    req: Request<hyper::body::Incoming>,
    db: Arc<Mutex<Database>>,
) -> Result<Response<Full<Bytes>>, hyper::Error> {
    if req.method() != hyper::Method::POST {
        let res = Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .body(Full::new(Bytes::from("Only POST JSON-RPC supported")))
            .unwrap();
        return Ok(res);
    }

    let whole_body = req.into_body().collect().await?.to_bytes();
    let payload: Result<Value, _> = serde_json::from_slice(&whole_body);

    match payload {
        Ok(json_req) => {
            let method = json_req.get("method").and_then(|m| m.as_str()).unwrap_or("");
            let params = json_req.get("params").cloned().unwrap_or(json!({}));
            let id = json_req.get("id").cloned().unwrap_or(json!(1));

            match method {
                "catch_download" => {
                    let url = params.get("url").and_then(|u| u.as_str()).unwrap_or("");
                    let name = params.get("filename").and_then(|n| n.as_str()).unwrap_or("intercepted_download.bin");
                    let size = params.get("size").and_then(|s| s.as_u64()).unwrap_or(104857600);

                    let download_id = uuid::Uuid::new_v4().to_string();
                    {
                        let mut db_guard = db.lock().await;
                        let _ = db_guard.insert_download(&download_id, name, url, size, "web_intercept", "high", 16);
                        let _ = db_guard.log(&format!("Extension intercepted download from {}", url));
                    }

                    let rpc_res = json!({
                        "jsonrpc": "2.0",
                        "result": {
                            "status": "queued",
                            "download_id": download_id
                        },
                        "id": id
                    });

                    Ok(Response::builder()
                        .header("Content-Type", "application/json")
                        .header("Access-Control-Allow-Origin", "chrome-extension://*")
                        .header("Access-Control-Allow-Methods", "POST, OPTIONS")
                        .header("Access-Control-Allow-Headers", "Content-Type")
                        .body(Full::new(Bytes::from(rpc_res.to_string())))
                        .unwrap())
                }
                "ping" => {
                    let rpc_res = json!({
                        "jsonrpc": "2.0",
                        "result": "pong",
                        "id": id
                    });
                    Ok(Response::builder()
                        .header("Content-Type", "application/json")
                        .body(Full::new(Bytes::from(rpc_res.to_string())))
                        .unwrap())
                }
                _ => {
                    let err_res = json!({
                        "jsonrpc": "2.0",
                        "error": { "code": -32601, "message": "Method not found" },
                        "id": id
                    });
                    Ok(Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .header("Content-Type", "application/json")
                        .body(Full::new(Bytes::from(err_res.to_string())))
                        .unwrap())
                }
            }
        }
        Err(_) => {
            let err_res = json!({
                "jsonrpc": "2.0",
                "error": { "code": -32700, "message": "Parse error" },
                "id": null
            });
            Ok(Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .header("Content-Type", "application/json")
                .body(Full::new(Bytes::from(err_res.to_string())))
                .unwrap())
        }
    }
}
