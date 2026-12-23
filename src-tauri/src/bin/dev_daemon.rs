//! Headless daemon + engine for end-to-end tests (no window, no Tauri runtime).
//!
//!   cargo run --bin bystro-dev-daemon -- <data-dir>
//!
//! Binds the real extension port, then prints one JSON line `{"port":..,"token":"..","saveDir":".."}`
//! on stdout so a test harness can pair an extension and watch the save directory.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::rpc_daemon::{self, DaemonStatus, RpcContext};
use bystro_desktop::sqlite_db::Database;
use std::sync::Arc;

const PORT: u16 = 18442;

#[tokio::main]
async fn main() {
    let Some(dir) = std::env::args().nth(1).map(std::path::PathBuf::from) else {
        eprintln!("usage: bystro-dev-daemon <data-dir>");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&dir).expect("create data dir");
    let db = Database::init(dir.join("bystro.db").to_str().expect("utf-8 path")).expect("open db");
    let token = rpc_daemon::load_or_create_token(&dir.join("rpc_token")).expect("token");
    let save_dir = dir.join("downloads");
    let manager = DownloadManager::new(db.clone(), dir.join("partial"), save_dir.clone());
    let ctx = RpcContext {
        db,
        manager,
        token: Arc::new(token.clone()),
        port: PORT,
        status: Arc::new(DaemonStatus::default()),
    };
    let listener = rpc_daemon::bind(&format!("127.0.0.1:{PORT}"))
        .await
        .unwrap_or_else(|e| {
            eprintln!("cannot bind 127.0.0.1:{PORT}: {e}");
            std::process::exit(1);
        });
    println!(
        "{}",
        serde_json::json!({ "port": PORT, "token": token, "saveDir": save_dir })
    );
    rpc_daemon::serve(listener, ctx).await;
}
