// Bystro desktop entry point. All logic lives in the library crate.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bystro_desktop::{
    commands,
    download_manager::DownloadManager,
    dto::SpeedTracker,
    progress,
    rpc_daemon::{self, DaemonStatus, RpcContext, RPC_PORT},
    sqlite_db::Database,
    state::AppState,
};
use std::sync::{Arc, Mutex};
use tauri::Manager;

fn main() {
    tracing_subscriber::fmt::init();
    tracing::info!("Initializing Bystro Core Engine v2.0...");

    let result = tauri::Builder::default()
        // A second launch (e.g. clicking a magnet link) hands its arguments to the running
        // instance instead of starting another one.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // A browser extension waking an already running app must not steal focus.
            if bystro_desktop::torrent::is_background_wake(&argv) {
                return;
            }
            if let Some(state) = app.try_state::<AppState>() {
                let (db, manager) = (state.db.clone(), state.manager.clone());
                // starting a download spawns tasks, which needs the async runtime
                tauri::async_runtime::spawn(async move {
                    bystro_desktop::torrent::handle_launch_args(&db, &manager, &argv);
                });
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let save_dir = app
                .path()
                .download_dir()
                .map(|d| d.join("Bystro"))
                .unwrap_or_else(|_| data_dir.join("downloads"));

            let db_path = data_dir.join("bystro.db");
            let db = Database::init(&db_path.to_string_lossy())
                .map_err(|e| format!("Failed to open database {}: {e}", db_path.display()))?;
            let token = Arc::new(rpc_daemon::load_or_create_token(
                &data_dir.join("rpc_token"),
            )?);

            let manager = DownloadManager::new(db.clone(), data_dir.join("partial"), save_dir);
            manager.recover_interrupted();

            let daemon = Arc::new(DaemonStatus::default());
            let ctx = RpcContext {
                db: db.clone(),
                manager: manager.clone(),
                token: Arc::clone(&token),
                port: RPC_PORT,
                status: Arc::clone(&daemon),
            };
            let rpc_addr = format!("127.0.0.1:{RPC_PORT}");
            let bind_status = Arc::clone(&daemon);
            let log_db = db.clone();
            tauri::async_runtime::spawn(async move {
                match rpc_daemon::bind(&rpc_addr).await {
                    Ok(listener) => rpc_daemon::serve(listener, ctx).await,
                    Err(e) => {
                        let msg = format!(
                            "Browser extension daemon could not start on {rpc_addr}: {e}. Is another Bystro instance running?"
                        );
                        tracing::error!("{msg}");
                        bind_status.set_bind_error(msg.clone());
                        log_db.log(&msg).ok();
                    }
                }
            });

            let speeds = Arc::new(Mutex::new(SpeedTracker::default()));
            tauri::async_runtime::spawn(progress::run_emitter(
                app.handle().clone(),
                db.clone(),
                Arc::clone(&speeds),
                manager.clone(),
            ));

            let launch_args: Vec<String> = std::env::args().collect();
            if bystro_desktop::torrent::is_background_wake(&launch_args) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.minimize();
                }
            }
            {
                let (db, manager) = (db.clone(), manager.clone());
                tauri::async_runtime::spawn(async move {
                    bystro_desktop::torrent::handle_launch_args(&db, &manager, &launch_args);
                });
            }

            app.manage(AppState {
                db,
                manager,
                rpc_token: token,
                daemon,
                speeds,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::add_download,
            commands::add_torrent_file,
            commands::pause_download,
            commands::resume_download,
            commands::delete_download,
            commands::confirm_download,
            commands::discard_download,
            commands::get_state,
            commands::save_settings,
            commands::get_rpc_token,
            commands::daemon_status,
            commands::fetch_meta,
            commands::clear_completed,
            commands::ai_organize,
            commands::open_download,
            commands::reveal_download,
            commands::retry_download,
            commands::get_logs
        ])
        .run(tauri::generate_context!());

    if let Err(e) = result {
        eprintln!("Bystro failed to start: {e}");
        std::process::exit(1);
    }
}
