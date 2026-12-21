//! Service control manager operations: the tunnel service and the manager
//! service.

use std::ffi::OsString;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_service::service::{
    ServiceAccess, ServiceDependency, ServiceErrorControl, ServiceExitCode, ServiceInfo,
    ServiceSidType, ServiceStartType, ServiceState, ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

use super::paths;
use crate::backend::BackendError;

const START_TIMEOUT: Duration = Duration::from_secs(20);
const STOP_TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(100);

/// `ERROR_SERVICE_DOES_NOT_EXIST`.
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
/// `ERROR_SERVICE_NOT_ACTIVE`.
const ERROR_SERVICE_NOT_ACTIVE: i32 = 1062;
/// `ERROR_SERVICE_MARKED_FOR_DELETE`.
const ERROR_SERVICE_MARKED_FOR_DELETE: i32 = 1072;

fn err(context: &str, e: &windows_service::Error) -> BackendError {
    BackendError::new(format!("{context}: {e}"))
}

fn os_code(e: &windows_service::Error) -> Option<i32> {
    match e {
        windows_service::Error::Winapi(io) => io.raw_os_error(),
        _ => None,
    }
}

fn manager(access: ServiceManagerAccess) -> Result<ServiceManager, BackendError> {
    ServiceManager::local_computer(None::<&str>, access)
        .map_err(|e| err("open service manager", &e))
}

/// Creates the tunnel service exactly as required by embeddable-dll-service:
/// own process, automatic start, normal error control, dependencies Nsi and
/// `TcpIp`, `LocalSystem`, and an unrestricted service SID.
pub fn create_tunnel_service(conf_path: &Path) -> Result<(), BackendError> {
    let scm = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let exe =
        std::env::current_exe().map_err(|e| BackendError::new(format!("current exe: {e}")))?;
    let info = ServiceInfo {
        name: OsString::from(paths::tunnel_service_name()),
        display_name: OsString::from(format!(
            "{} Tunnel: {}",
            app_brand::NAME,
            paths::TUNNEL_NAME
        )),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec![OsString::from("/service"), conf_path.as_os_str().to_owned()],
        dependencies: vec![
            ServiceDependency::Service(OsString::from("Nsi")),
            ServiceDependency::Service(OsString::from("TcpIp")),
        ],
        account_name: None, // LocalSystem
        account_password: None,
    };
    let service = scm
        .create_service(
            &info,
            ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_STATUS,
        )
        .map_err(|e| err("create tunnel service", &e))?;
    service
        .set_config_service_sid_info(ServiceSidType::Unrestricted)
        .map_err(|e| err("set tunnel service SID type", &e))?;
    service
        .set_description(format!(
            "WireGuard tunnel of {} (unofficial NordLynx client)",
            app_brand::NAME
        ))
        .map_err(|e| err("set description", &e))?;
    Ok(())
}

/// Starts a service and waits until it runs. Fails if it stops instead.
pub fn start_and_wait(name: &str) -> Result<(), BackendError> {
    let scm = manager(ServiceManagerAccess::CONNECT)?;
    let service = scm
        .open_service(name, ServiceAccess::START | ServiceAccess::QUERY_STATUS)
        .map_err(|e| err("open service", &e))?;
    service
        .start::<&str>(&[])
        .map_err(|e| err("start service", &e))?;
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        let status = service
            .query_status()
            .map_err(|e| err("query service", &e))?;
        match status.current_state {
            ServiceState::Running => return Ok(()),
            ServiceState::Stopped => {
                let code = match status.exit_code {
                    ServiceExitCode::Win32(c) => format!("win32 {c}"),
                    ServiceExitCode::ServiceSpecific(c) => format!("service specific {c}"),
                };
                return Err(BackendError::new(format!(
                    "{name} stopped during start ({code})"
                )));
            }
            _ => {}
        }
        if Instant::now() > deadline {
            return Err(BackendError::new(format!("{name} did not start in time")));
        }
        sleep(POLL);
    }
}

pub fn is_running(name: &str) -> bool {
    let Ok(scm) = manager(ServiceManagerAccess::CONNECT) else {
        return false;
    };
    scm.open_service(name, ServiceAccess::QUERY_STATUS)
        .and_then(|s| s.query_status())
        .is_ok_and(|s| {
            matches!(
                s.current_state,
                ServiceState::Running | ServiceState::StartPending
            )
        })
}

pub fn exists(name: &str) -> bool {
    manager(ServiceManagerAccess::CONNECT)
        .ok()
        .and_then(|scm| scm.open_service(name, ServiceAccess::QUERY_STATUS).ok())
        .is_some()
}

/// Stops (if running) and deletes a service, waiting until it is gone.
/// Missing services are not an error.
pub fn stop_and_delete(name: &str) -> Result<(), BackendError> {
    let scm = manager(ServiceManagerAccess::CONNECT)?;
    let service = match scm.open_service(
        name,
        ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE,
    ) {
        Ok(s) => s,
        Err(e) if os_code(&e) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => return Ok(()),
        Err(e) => return Err(err("open service", &e)),
    };
    match service.stop() {
        Ok(_) => {}
        Err(e) if os_code(&e) == Some(ERROR_SERVICE_NOT_ACTIVE) => {}
        Err(e) => return Err(err("stop service", &e)),
    }
    let deadline = Instant::now() + STOP_TIMEOUT;
    while service
        .query_status()
        .is_ok_and(|s| s.current_state != ServiceState::Stopped)
    {
        if Instant::now() > deadline {
            return Err(BackendError::new(format!("{name} did not stop in time")));
        }
        sleep(POLL);
    }
    match service.delete() {
        Ok(()) => {}
        Err(e) if os_code(&e) == Some(ERROR_SERVICE_MARKED_FOR_DELETE) => {}
        Err(e) => return Err(err("delete service", &e)),
    }
    drop(service);
    // Wait until the SCM really removed it, so that it can be recreated.
    let deadline = Instant::now() + STOP_TIMEOUT;
    while exists(name) {
        if Instant::now() > deadline {
            return Err(BackendError::new(format!(
                "{name} is still marked for deletion"
            )));
        }
        sleep(POLL);
    }
    Ok(())
}

/// Installs the manager service (`LocalSystem`, automatic start, restarted by
/// the SCM on failure).
pub fn create_manager_service(exe: &Path) -> Result<(), BackendError> {
    use windows_service::service::{
        ServiceAction, ServiceActionType, ServiceFailureActions, ServiceFailureResetPeriod,
    };
    let scm = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let info = ServiceInfo {
        name: OsString::from(paths::MANAGER_SERVICE),
        display_name: OsString::from(paths::MANAGER_DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe.to_path_buf(),
        launch_arguments: vec![OsString::from("/manager")],
        dependencies: vec![
            ServiceDependency::Service(OsString::from("Nsi")),
            ServiceDependency::Service(OsString::from("TcpIp")),
            ServiceDependency::Service(OsString::from("BFE")),
        ],
        account_name: None,
        account_password: None,
    };
    let service = scm
        .create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::START)
        .map_err(|e| err("create manager service", &e))?;
    service
        .set_description(format!(
            "Manages {} WireGuard connections (unofficial NordVPN client)",
            app_brand::NAME
        ))
        .map_err(|e| err("set description", &e))?;
    service
        .set_config_service_sid_info(ServiceSidType::Unrestricted)
        .map_err(|e| err("set manager SID type", &e))?;
    let restart = ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(2),
    };
    service
        .update_failure_actions(ServiceFailureActions {
            reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
            reboot_msg: None,
            command: None,
            actions: Some(vec![restart.clone(), restart.clone(), restart]),
        })
        .map_err(|e| err("set failure actions", &e))?;
    service
        .set_failure_actions_on_non_crash_failures(true)
        .map_err(|e| err("set failure actions flag", &e))?;
    Ok(())
}

/// Process id of a running service (used by clients to authenticate the pipe
/// server).
pub fn service_pid(name: &str) -> Option<u32> {
    let scm = manager(ServiceManagerAccess::CONNECT).ok()?;
    let service = scm.open_service(name, ServiceAccess::QUERY_STATUS).ok()?;
    service.query_status().ok()?.process_id
}
