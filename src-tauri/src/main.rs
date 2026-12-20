// Bystro desktop entry point. All logic lives in the library crate.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;
use bystro_desktop::{commands, rpc_daemon::start_rpc_server, sqlite_db::Database, state::AppState};
use std::sync::Arc;
use tokio::sync::Mutex;

fn main() {
    tracing_subscriber::fmt::init();
    tracing::info!("Initializing Bystro Core Engine v2.0...");

    let result = tauri::Builder::default()
        .setup(|_app| {
            let db = Database::init("bystro_data.db")
                .map_err(|e| format!("Failed to open database: {e}"))?;
            let db_arc = Arc::new(Mutex::new(db));
            let rpc_db = Arc::clone(&db_arc);
            tauri::async_runtime::spawn(async move {
                if let Err(e) = start_rpc_server("127.0.0.1:18442", rpc_db).await {
                    tracing::error!("RPC daemon error: {}", e);
                }
            });
            _app.manage(AppState { db: db_arc });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::add_download,
            commands::pause_download,
            commands::resume_download,
            commands::delete_download,
            commands::get_state,
            commands::save_settings
        ])
        .run(tauri::generate_context!());

    if let Err(e) = result {
        eprintln!("Bystro failed to start: {e}");
        std::process::exit(1);
    }
}
