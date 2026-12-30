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
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;
use zeroize::Zeroizing;

use crate::clipboard::{TokenWatch, Watcher};
use crate::error::{AppError, AppResult};
use crate::monitor::{Monitor, StreamEvent, manager};
use crate::shell::{Identity, ShortcutKind, Shortcuts};
use crate::store::{CountryNames, Settings, Store};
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

/// Mirrors `Account` in `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    signed_in: bool,
    /// The key is kept too: an expired token does not matter.
    key_kept: bool,
}

#[tauri::command(async)]
pub fn account() -> Account {
    Account {
        signed_in: token::exists(),
        key_kept: token::key_exists(),
    }
}

/// Checks the token against NordVPN before keeping it, with the key or alone.
async fn sign_in_with(vpn: &Vpn, token: &AccessToken, keep_key: bool) -> AppResult<()> {
    let key = timed(async { Ok(vpn.api.credentials(token).await?) }).await?;
    token::store(token)?;
    vpn.remember_key(key);
    vpn.keep_key(keep_key).await?;
    tracing::info!(keep_key, "signed in");
    Ok(())
}

#[tauri::command]
pub async fn sign_in(
    vpn: State<'_, Arc<Vpn>>,
    watcher: State<'_, Watcher>,
    token: String,
    keep_key: bool,
) -> AppResult<()> {
    let pasted = Zeroizing::new(token);
    let token =
        AccessToken::parse(&pasted).map_err(|e| AppError::new("tokenRejected", e.to_string()))?;
    drop(pasted);
    sign_in_with(&vpn, &token, keep_key).await?;
    watcher.stop();
    crate::clipboard::clear(&token);
    Ok(())
}

/// Signs in with the token picked up from the clipboard.
#[tauri::command]
pub async fn sign_in_copied(
    vpn: State<'_, Arc<Vpn>>,
    watcher: State<'_, Watcher>,
    keep_key: bool,
) -> AppResult<()> {
    let token = watcher
        .copied()
        .ok_or_else(|| AppError::new("tokenMissing", "no token was copied"))?;
    sign_in_with(&vpn, &token, keep_key).await?;
    watcher.stop();
    crate::clipboard::clear(&token);
    Ok(())
}

#[tauri::command]
pub async fn set_key_kept(vpn: State<'_, Arc<Vpn>>, keep: bool) -> AppResult<()> {
    timed(vpn.keep_key(keep)).await
}

/// Disconnects, then forgets the token, the key, the settings and the cache.
#[tauri::command]
pub async fn sign_out(app: AppHandle, vpn: State<'_, Arc<Vpn>>) -> AppResult<()> {
    if let Err(e) = vpn.disconnect().await {
        tracing::info!("no disconnect on sign out: {e}");
    }
    token::delete_all()?;
    vpn.forget();
    let _ = app.autolaunch().disable();
    crate::tray::refresh(&app);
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
    crate::tray::refresh(&app);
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

/// The country names in the language of the window, for the tray menu and the
/// notifications.
#[tauri::command(async)]
pub fn set_country_names(
    app: AppHandle,
    store: State<'_, Store>,
    names: CountryNames,
) -> AppResult<()> {
    let sane = names.len() <= 300
        && names.iter().all(|(code, name)| {
            code.len() == 2
                && code.bytes().all(|b| b.is_ascii_uppercase())
                && !name.is_empty()
                && name.len() <= 120
                && !name.chars().any(char::is_control)
        });
    if !sane {
        return Err(AppError::new("invalidRequest", "country names"));
    }
    if store.load_country_names() != names {
        store.save_country_names(&names)?;
    }
    crate::tray::refresh(&app);
    Ok(())
}

/// Opens the page where tokens are created, and picks up the one copied there.
#[tauri::command(async)]
pub fn open_token_page(
    app: AppHandle,
    watcher: State<'_, Watcher>,
    channel: Channel<TokenWatch>,
) -> AppResult<()> {
    app.opener()
        .open_url(TOKEN_PAGE_URL, None::<&str>)
        .map_err(|e| AppError::new("internal", e.to_string()))?;
    watcher.start(app.clone(), channel);
    Ok(())
}

#[tauri::command(async)]
pub fn stop_token_watch(watcher: State<'_, Watcher>) {
    watcher.stop();
}
