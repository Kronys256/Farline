//! Updates from the project's GitHub releases (`latest.json`), checked only
//! when the user leaves "Check for updates" on. The installer is verified
//! against the public key in `tauri.conf.json` before it runs; it asks
//! Windows for administrator rights itself, like the first install.

use std::sync::Mutex;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt as _};

use crate::error::{AppError, AppResult};
use crate::store::Store;

/// An update found by the last check, waiting for the user's go-ahead.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pending")
    }
}

/// Mirrors `UpdateInfo` in `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    /// The changelog of the release (Markdown, every version).
    pub notes: Option<String>,
    pub date: Option<String>,
}

/// Mirrors `UpdateProgress` in `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateProgress {
    Downloading { done: u64, total: Option<u64> },
    Installing,
}

fn update_error(e: impl std::fmt::Display) -> AppError {
    AppError::new("updateFailed", e.to_string())
}

#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    store: State<'_, Store>,
    pending: State<'_, Pending>,
) -> AppResult<Option<UpdateInfo>> {
    if !store.load_settings().check_updates {
        return Ok(None);
    }
    let found = app
        .updater()
        .map_err(update_error)?
        .check()
        .await
        .map_err(update_error)?;
    let info = found.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone(),
        date: u.date.map(|d| d.to_string()),
    });
    if let Some(u) = &info {
        tracing::info!(version = %u.version, "update available");
    }
    if let Ok(mut slot) = pending.0.lock() {
        *slot = found;
    }
    Ok(info)
}

/// Downloads, verifies and starts the installer of the pending update. The
/// installer closes the app and starts it again once done.
#[tauri::command]
pub async fn install_update(
    pending: State<'_, Pending>,
    on_progress: Channel<UpdateProgress>,
) -> AppResult<()> {
    let update = pending
        .0
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .ok_or_else(|| AppError::new("updateFailed", "no pending update"))?;
    let mut done = 0u64;
    let installing = on_progress.clone();
    update
        .download_and_install(
            |chunk, total| {
                done += chunk as u64;
                let _ = on_progress.send(UpdateProgress::Downloading { done, total });
            },
            move || {
                let _ = installing.send(UpdateProgress::Installing);
            },
        )
        .await
        .map_err(update_error)?;
    Ok(())
}
