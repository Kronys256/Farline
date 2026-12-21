//! The commands the web view may call. Their names and argument names are
//! those of `ui/src/backend/tauri.ts`. Every input is checked here: the web
//! view is not trusted more than any other local process.
//!
//! None of them runs on the main thread (sync): the main thread drives the
//! window and the tray, and a command waiting there could freeze both.

// Tauri hands commands their state and arguments by value.
#![allow(clippy::needless_pass_by_value)]

use std::sync::Arc;

use app_core::AccessToken;
use app_core::model::IpInsights;
use app_ipc::{ConnectOptions, Request, Response, StatusReport};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::monitor::{Monitor, StreamEvent, manager};
use crate::shell::{Identity, ShortcutKind, Shortcuts};
use crate::store::{Settings, Store};
use crate::token;
use crate::vpn::{COMMAND_TIMEOUT, Target, Vpn};

/// Where a user creates an access token. Fixed here: the web view cannot
/// open any other address.
const TOKEN_PAGE_URL: &str = "https://my.nordaccount.com/dashboard/nordvpn/access-tokens/";

async fn timed<T>(f: impl Future<Output = AppResult<T>>) -> AppResult<T> {
    tokio::time::timeout(COMMAND_TIMEOUT, f)
        .await
        .map_err(|_| AppError::new("internal", "the operation timed out"))?
}

#[tauri::command(async)]
pub fn has_token() -> bool {
    token::exists()
}

/// Checks the token against NordVPN before keeping it.
#[tauri::command]
pub async fn sign_in(vpn: State<'_, Arc<Vpn>>, token: String) -> AppResult<()> {
    let pasted = Zeroizing::new(token);
    let token =
        AccessToken::parse(&pasted).map_err(|e| AppError::new("tokenRejected", e.to_string()))?;
    drop(pasted);
    let key = timed(async { Ok(vpn.api.credentials(&token).await?) }).await?;
    token::store(&token)?;
    vpn.remember_key(key);
    tracing::info!("signed in");
    Ok(())
}

/// Disconnects, then forgets the token, the key, the settings and the cache.
#[tauri::command]
pub async fn sign_out(app: AppHandle, vpn: State<'_, Arc<Vpn>>) -> AppResult<()> {
    if let Err(e) = vpn.disconnect().await {
        tracing::info!("no disconnect on sign out: {e}");
    }
    token::delete()?;
    vpn.forget();
    let _ = app.autolaunch().disable();
    tracing::info!("signed out");
    Ok(())
}

#[tauri::command]
pub async fn catalog(vpn: State<'_, Arc<Vpn>>) -> AppResult<app_core::catalog::Catalog> {
    timed(vpn.catalog()).await
}

#[tauri::command]
pub async fn ip_insights(vpn: State<'_, Arc<Vpn>>) -> AppResult<IpInsights> {
    timed(async { Ok(vpn.api.ip_insights().await?) }).await
}

#[tauri::command]
pub async fn connect(
    vpn: State<'_, Arc<Vpn>>,
    target: Target,
    options: ConnectOptions,
) -> AppResult<()> {
    timed(vpn.connect(&target, options)).await
}

#[tauri::command]
pub async fn disconnect(vpn: State<'_, Arc<Vpn>>) -> AppResult<()> {
    timed(vpn.disconnect()).await
}

#[tauri::command]
pub async fn status() -> AppResult<StatusReport> {
    timed(async {
        match manager().await?.request(Request::Status).await? {
            Response::Status(s) => Ok(s),
            _ => Err(AppError::new("internal", "unexpected answer to status")),
        }
    })
    .await
}

#[tauri::command(async)]
pub fn subscribe(monitor: State<'_, Arc<Monitor>>, channel: Channel<StreamEvent>) -> u32 {
    monitor.add(channel)
}

#[tauri::command(async)]
pub fn unsubscribe(monitor: State<'_, Arc<Monitor>>, id: u32) {
    monitor.remove(id);
}

#[tauri::command(async)]
pub fn load_settings(store: State<'_, Store>) -> Settings {
    store.load_settings()
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, store: State<'_, Store>, settings: Settings) -> AppResult<()> {
    settings.validate()?;
    let autolaunch = app.autolaunch();
    if autolaunch.is_enabled().unwrap_or(false) != settings.autostart {
        let changed = if settings.autostart {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        changed.map_err(|e| AppError::new("internal", format!("autostart: {e}")))?;
    }
    store.save_settings(&settings)?;
    crate::tray::relabel(&app, &settings);
    Ok(())
}

#[tauri::command(async)]
pub fn shortcuts(identity: State<'_, Identity>) -> Shortcuts {
    identity.shortcuts()
}

#[tauri::command(async)]
pub fn set_shortcut(
    identity: State<'_, Identity>,
    kind: ShortcutKind,
    enabled: bool,
) -> AppResult<Shortcuts> {
    identity.set_shortcut(kind, enabled)?;
    Ok(identity.shortcuts())
}

#[tauri::command(async)]
pub fn open_token_page(app: AppHandle) -> AppResult<()> {
    app.opener()
        .open_url(TOKEN_PAGE_URL, None::<&str>)
        .map_err(|e| AppError::new("internal", e.to_string()))
}
