//! The notification area icon: the state at a glance, quick connect and
//! disconnect, and the way back to the window once it is closed.

use std::sync::{Arc, Mutex};

use app_ipc::{ConnectOptions, StatusReport, TunnelState};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::store::{Settings, Store};
use crate::vpn::{Target, Vpn};

const ICON_OFF: &[u8] = include_bytes!("../icons/tray-off.png");
const ICON_ON: &[u8] = include_bytes!("../icons/tray-on.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    Fr,
    En,
}

impl Lang {
    fn of(settings: &Settings) -> Self {
        let tag = match settings.locale.as_str() {
            "system" => sys_locale::get_locale().unwrap_or_default(),
            other => other.to_owned(),
        };
        if tag.to_ascii_lowercase().starts_with("fr") {
            Self::Fr
        } else {
            Self::En
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Text {
    Show,
    Quit,
    Connect,
    Disconnect,
    Cancel,
    NoService,
}

fn text(lang: Lang, t: Text) -> &'static str {
    match (lang, t) {
        (Lang::Fr, Text::Show) => "Afficher",
        (Lang::Fr, Text::Quit) => "Quitter",
        (Lang::Fr, Text::Connect) => "Connexion rapide",
        (Lang::Fr, Text::Disconnect) => "Couper",
        (Lang::Fr, Text::Cancel) => "Annuler",
        (Lang::Fr, Text::NoService) => "Service arrêté",
        (Lang::En, Text::Show) => "Show",
        (Lang::En, Text::Quit) => "Quit",
        (Lang::En, Text::Connect) => "Quick connect",
        (Lang::En, Text::Disconnect) => "Disconnect",
        (Lang::En, Text::Cancel) => "Cancel",
        (Lang::En, Text::NoService) => "Service stopped",
    }
}

/// The state word, the same as in the window (`state.*` in the UI strings).
fn state_word(lang: Lang, state: TunnelState) -> &'static str {
    match (lang, state) {
        (Lang::Fr, TunnelState::Disconnected) => "Non protégé",
        (Lang::Fr, TunnelState::Connecting) => "En route",
        (Lang::Fr, TunnelState::Connected) => "Protégé",
        (Lang::Fr, TunnelState::Reconnecting) => "Reconnexion",
        (Lang::Fr, TunnelState::Disconnecting) => "Déconnexion",
        (Lang::Fr, TunnelState::Error) => "Interrompu",
        (Lang::En, TunnelState::Disconnected) => "Unprotected",
        (Lang::En, TunnelState::Connecting) => "Under way",
        (Lang::En, TunnelState::Connected) => "Protected",
        (Lang::En, TunnelState::Reconnecting) => "Reconnecting",
        (Lang::En, TunnelState::Disconnecting) => "Disconnecting",
        (Lang::En, TunnelState::Error) => "Interrupted",
    }
}

#[derive(Debug)]
struct Inner {
    lang: Lang,
    report: Option<StatusReport>,
}

pub struct Tray {
    icon: TrayIcon<Wry>,
    status: MenuItem<Wry>,
    toggle: MenuItem<Wry>,
    show: MenuItem<Wry>,
    quit: MenuItem<Wry>,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

impl Tray {
    /// Applies the current state to the menu and the icon. Runs on the main
    /// thread only, and never while holding `inner`: from another thread each
    /// menu call waits for the main thread, which may itself be waiting.
    fn render(&self) {
        let (lang, report) = match self.inner.lock() {
            Ok(inner) => (inner.lang, inner.report.clone()),
            Err(_) => return,
        };
        let _ = self.show.set_text(text(lang, Text::Show));
        let _ = self.quit.set_text(text(lang, Text::Quit));
        let Some(report) = report else {
            let _ = self.status.set_text(text(lang, Text::NoService));
            let _ = self.toggle.set_text(text(lang, Text::Connect));
            let _ = self.toggle.set_enabled(false);
            let _ = self.icon.set_icon(Image::from_bytes(ICON_OFF).ok());
            let _ = self.icon.set_tooltip(Some(format!(
                "{} · {}",
                app_brand::NAME,
                text(lang, Text::NoService)
            )));
            return;
        };
        let word = state_word(lang, report.state);
        let line = match &report.server {
            Some(s) => format!("{word} · {}", s.hostname),
            None => word.to_owned(),
        };
        let action = match report.state {
            TunnelState::Connected | TunnelState::Reconnecting => Text::Disconnect,
            TunnelState::Connecting => Text::Cancel,
            _ => Text::Connect,
        };
        let _ = self.status.set_text(&line);
        let _ = self.toggle.set_text(text(lang, action));
        let _ = self
            .toggle
            .set_enabled(report.state != TunnelState::Disconnecting);
        let on = report.state == TunnelState::Connected;
        let _ = self
            .icon
            .set_icon(Image::from_bytes(if on { ICON_ON } else { ICON_OFF }).ok());
        let _ = self
            .icon
            .set_tooltip(Some(format!("{} · {line}", app_brand::NAME)));
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Quick connect with the saved options, or disconnect, from the menu.
fn toggle(app: &AppHandle) {
    let state = app
        .try_state::<Arc<Tray>>()
        .and_then(|t| t.inner.lock().ok()?.report.as_ref().map(|r| r.state));
    let vpn = app.state::<Arc<Vpn>>().inner().clone();
    let settings = app.state::<Store>().load_settings();
    tauri::async_runtime::spawn(async move {
        let result = match state {
            Some(TunnelState::Disconnected | TunnelState::Error) => {
                let options = ConnectOptions {
                    kill_switch: settings.kill_switch,
                    dns: settings.dns,
                };
                vpn.connect(&Target::Quick { p2p: false }, options).await
            }
            Some(_) => vpn.disconnect().await,
            None => return,
        };
        if let Err(e) = result {
            tracing::warn!("tray action failed: {e}");
        }
    });
}

pub fn build(app: &AppHandle, settings: &Settings) -> tauri::Result<()> {
    let lang = Lang::of(settings);
    let status = MenuItem::with_id(
        app,
        "status",
        text(lang, Text::NoService),
        false,
        None::<&str>,
    )?;
    let toggle_item = MenuItem::with_id(
        app,
        "toggle",
        text(lang, Text::Connect),
        false,
        None::<&str>,
    )?;
    let show = MenuItem::with_id(app, "show", text(lang, Text::Show), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", text(lang, Text::Quit), true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &PredefinedMenuItem::separator(app)?,
            &toggle_item,
            &show,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let icon = TrayIconBuilder::with_id("main")
        .icon(Image::from_bytes(ICON_OFF)?)
        .tooltip(app_brand::NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle(app),
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    let tray = Arc::new(Tray {
        icon,
        status,
        toggle: toggle_item,
        show,
        quit,
        inner: Mutex::new(Inner { lang, report: None }),
    });
    tray.render();
    app.manage(tray);
    Ok(())
}

/// Called by the monitor on every state change (`None`: service unreachable).
pub fn update(app: &AppHandle, report: Option<&StatusReport>) {
    let Some(tray) = app.try_state::<Arc<Tray>>() else {
        return;
    };
    if let Ok(mut inner) = tray.inner.lock() {
        inner.report = report.cloned();
    }
    render_later(app, &tray);
}

/// Queues a render on the main thread without waiting for it.
fn render_later(app: &AppHandle, tray: &Arc<Tray>) {
    let tray = Arc::clone(tray);
    if let Err(e) = app.run_on_main_thread(move || tray.render()) {
        tracing::debug!("tray not updated: {e}");
    }
}

/// Called when the settings change: the language may have changed.
pub fn relabel(app: &AppHandle, settings: &Settings) {
    let Some(tray) = app.try_state::<Arc<Tray>>() else {
        return;
    };
    if let Ok(mut inner) = tray.inner.lock() {
        inner.lang = Lang::of(settings);
    }
    render_later(app, &tray);
}
