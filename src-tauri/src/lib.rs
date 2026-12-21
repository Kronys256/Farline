//! The desktop app. It runs as the signed-in user, never elevated: everything
//! that needs privileges goes through the manager service.

mod commands;
mod error;
mod monitor;
mod store;
mod token;
mod tray;
mod vpn;

use std::sync::Arc;

use tauri::{Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;

/// Passed by the autostart entry: start in the notification area only.
const HIDDEN_ARG: &str = "--hidden";

fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter =
        EnvFilter::try_from_env(app_brand::LOG_ENV).unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// Starts the app and blocks until it exits.
///
/// # Panics
///
/// When the window system cannot start at all.
pub fn run() {
    init_logging();
    let hidden = std::env::args().any(|a| a == HIDDEN_ARG);

    tauri::Builder::default()
        // First, so a second launch only brings the running window back.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE)
                .build(),
        )
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args([HIDDEN_ARG])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            let store =
                store::Store::new(&app.path().app_config_dir()?, &app.path().app_cache_dir()?);
            let settings = store.load_settings();
            let api = app_core::ApiClient::new()?;
            app.manage(Arc::new(vpn::Vpn::new(api, store.clone())));
            app.manage(store);
            let monitor = Arc::new(monitor::Monitor::default());
            app.manage(monitor.clone());
            tray::build(&handle, &settings)?;
            tauri::async_runtime::spawn(async move { monitor.run(handle).await });
            if !hidden {
                tray::show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the app in the notification area: the
            // tunnel belongs to the service and goes on either way.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::has_token,
            commands::sign_in,
            commands::sign_out,
            commands::catalog,
            commands::ip_insights,
            commands::connect,
            commands::disconnect,
            commands::status,
            commands::subscribe,
            commands::unsubscribe,
            commands::load_settings,
            commands::save_settings,
            commands::open_token_page,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
