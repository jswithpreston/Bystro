// Bystro Linux Accelerator - Native Desktop Main Entry Point
// Implements Tauri 2.0 runtime initialization, SQLite DB connection pool, and IPC command registration.

mod download_engine;
mod segment_allocator;
mod tcp_worker;
mod sqlite_db;
mod rpc_daemon;
mod commands;

use std::sync::Arc;
use tokio::sync::Mutex;
use sqlite_db::Database;
use rpc_daemon::start_rpc_server;

pub struct AppState {
    pub db: Arc<Mutex<Database>>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();
    tracing::info!("Initializing Bystro Core Engine v2.0...");

    // Initialize local SQLite database
    let db = Database::init("bystro_data.db")?;
    let db_arc = Arc::new(Mutex::new(db));

    // Start local JSON-RPC daemon on localhost:18442 for browser extension interception
    let rpc_db = Arc::clone(&db_arc);
    tokio::spawn(async move {
        if let Err(e) = start_rpc_server("127.0.0.1:18442", rpc_db).await {
            tracing::error!("RPC daemon error: {}", e);
        }
    });

    let state = AppState { db: db_arc };

    tracing::info!("Bystro engine background workers running on localhost:18442");

    // Initialize Tauri desktop window & IPC
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::add_download,
            commands::pause_download,
            commands::resume_download,
            commands::delete_download,
            commands::get_state,
            commands::run_sqlite_query,
            commands::save_settings
        ])
        .run(tauri::generate_context!())
        .expect("Error launching Bystro Tauri application");

    Ok(())
}
