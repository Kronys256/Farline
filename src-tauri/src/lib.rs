//! The desktop app. It runs as the signed-in user, never elevated: everything
//! that needs privileges goes through the manager service.

mod commands;
mod error;
mod monitor;
mod notify;
mod shell;
mod store;
mod token;
mod tray;
mod update;
mod vpn;

use std::sync::Arc;

use tauri::{Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;

/// Passed by the autostart entry. The window then stays in the notification
/// area if the user asked for it.
const AUTOSTART_ARG: &str = "--hidden";
/// The app's icon, shown by notifications.
const NOTIFICATION_ICON: &[u8] = include_bytes!("../icons/128x128.png");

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
    let autostarted = std::env::args().any(|a| a == AUTOSTART_ARG);
    let context = tauri::generate_context!();
    let identity = shell::Identity {
        id: context.config().identifier.clone(),
        name: context
            .config()
            .product_name
            .clone()
            .unwrap_or_else(|| app_brand::NAME.to_owned()),
    };
    identity.claim();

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
                .args([AUTOSTART_ARG])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Pending::default())
        .setup(move |app| {
            let handle = app.handle().clone();
            let store =
                store::Store::new(&app.path().app_config_dir()?, &app.path().app_cache_dir()?);
            let settings = store.load_settings();
            let api = app_core::ApiClient::new()?;
            let vpn = Arc::new(vpn::Vpn::new(api, store.clone()));
            app.manage(vpn.clone());
            app.manage(store);
            let icon = app.path().app_local_data_dir()?.join("notification.png");
            if std::fs::read(&icon).ok().as_deref() != Some(NOTIFICATION_ICON) {
                let written = icon
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&icon, NOTIFICATION_ICON));
                if let Err(e) = written {
                    tracing::info!("notification icon not written: {e}");
                }
            }
            identity.register_notifications(icon.is_file().then_some(icon.as_path()));
            app.manage(identity.clone());
            let monitor = Arc::new(monitor::Monitor::default());
            app.manage(monitor.clone());
            tray::build(&handle, &settings)?;
            tauri::async_runtime::spawn(async move { monitor.run(handle).await });
            if let Some(target) = vpn::launch_target(&settings) {
                let options = settings.connect_options();
                tauri::async_runtime::spawn(vpn.connect_on_launch(target, options));
            }
            if !(autostarted && settings.start_minimized) {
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
            commands::shortcuts,
            commands::set_shortcut,
            update::check_update,
            update::install_update,
            update::open_release_page,
        ])
        .run(context)
        .expect("error while running the app");
}
