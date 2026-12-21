//! Entry point of the manager, as a Windows service or in a console.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use app_core::ApiClient;
use tokio::sync::oneshot;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

use super::backend::{WindowsBackend, ensure_directories};
use super::{paths, pipe};
use crate::manager::{Manager, Timeouts};

/// Logs to `%ProgramData%\<product>\logs` with daily rotation (7 files kept), or
/// to the console.
fn init_logging(console: bool) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let filter =
        EnvFilter::try_from_env(app_brand::LOG_ENV).unwrap_or_else(|_| EnvFilter::new("info"));
    if console {
        tracing_subscriber::fmt().with_env_filter(filter).init();
        return None;
    }
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("manager")
        .filename_suffix("log")
        .max_log_files(7)
        .build(paths::logs_dir())
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        .init();
    Some(guard)
}

/// Runs the manager until `shutdown` resolves.
pub async fn run_manager(shutdown: impl std::future::Future<Output = ()>) -> Result<(), String> {
    ensure_directories().map_err(|e| format!("data directories: {e}"))?;
    let api = ApiClient::new().map_err(|e| e.to_string())?;
    let manager = Manager::new(
        Arc::new(WindowsBackend::default()),
        api,
        Timeouts::default(),
    );
    manager.init().await;
    let monitor = manager.spawn_monitor();
    info!(version = env!("CARGO_PKG_VERSION"), "manager ready");
    let result = pipe::serve(manager, shutdown)
        .await
        .map_err(|e| format!("pipe server: {e}"));
    monitor.abort();
    info!("manager stopped");
    result
}

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let _log = init_logging(false);
    if let Err(e) = run_service() {
        error!(error = %e, "manager service failed");
    }
}

fn run_service() -> Result<(), String> {
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let stop_tx = std::sync::Mutex::new(Some(stop_tx));
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            if let Some(tx) = stop_tx.lock().ok().and_then(|mut t| t.take()) {
                let _ = tx.send(());
            }
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let status = service_control_handler::register(paths::MANAGER_SERVICE, handler)
        .map_err(|e| format!("register control handler: {e}"))?;
    let set = |state: ServiceState, code: u32| {
        let _ = status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: if state == ServiceState::Running {
                ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
            } else {
                ServiceControlAccept::empty()
            },
            exit_code: ServiceExitCode::Win32(code),
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        });
    };
    set(ServiceState::Running, 0);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let result = runtime.block_on(run_manager(async {
        let _ = stop_rx.await;
    }));
    // A non-zero exit code makes the SCM apply the restart failure actions.
    set(ServiceState::Stopped, u32::from(result.is_err()));
    result
}

/// Called with `/manager` by the service control manager.
pub fn run_dispatcher() -> Result<(), String> {
    service_dispatcher::start(paths::MANAGER_SERVICE, ffi_service_main).map_err(|e| e.to_string())
}

/// `console`: runs the manager in the foreground (administrator), for development.
pub fn run_console() -> Result<(), String> {
    let _log = init_logging(true);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(run_manager(async {
        let _ = tokio::signal::ctrl_c().await;
    }))
}
