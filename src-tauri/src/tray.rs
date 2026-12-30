//! The notification area icon: the state at a glance, connecting (quick
//! connect, favourites, recent places), changing server, disconnecting, and
//! the way back to the window once it is closed.

use std::sync::{Arc, Mutex};

use app_ipc::{StatusReport, TunnelState};
use tauri::image::Image;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter as _, Manager, Wry};

use crate::error::AppResult;
use crate::places::{Places, short_name};
use crate::store::{Settings, Store};
use crate::vpn::{Target, Vpn};

/// Sent to the window (`ui/src/backend/tauri.ts`).
const EVENT_SETTINGS_CHANGED: &str = "settings-changed";
const EVENT_OPEN_SETTINGS: &str = "open-settings";
/// Prefix of the menu ids of places, before their key (`go:country:74`).
const GO: &str = "go:";

const ICON_OFF: &[u8] = include_bytes!("../icons/tray-off.png");
const ICON_ON: &[u8] = include_bytes!("../icons/tray-on.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    En,
    Fr,
    De,
    Es,
    It,
    Pt,
}

impl Lang {
    /// The language of the window: the chosen one, or else the first Windows
    /// display language the app speaks, or else English.
    pub(crate) fn of(settings: &Settings) -> Self {
        if settings.locale != "system" {
            return Self::from_tag(&settings.locale).unwrap_or(Self::En);
        }
        sys_locale::get_locales()
            .find_map(|tag| Self::from_tag(&tag))
            .unwrap_or(Self::En)
    }

    fn from_tag(tag: &str) -> Option<Self> {
        let base = tag.split(['-', '_']).next()?.to_ascii_lowercase();
        Some(match base.as_str() {
            "en" => Self::En,
            "fr" => Self::Fr,
            "de" => Self::De,
            "es" => Self::Es,
            "it" => Self::It,
            "pt" => Self::Pt,
            _ => return None,
        })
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
    ChangeServer,
    Favorites,
    Recents,
    Settings,
}

/// The menu texts, the same words as the window (`ui/src/i18n`).
#[allow(clippy::too_many_lines)] // One table, a line per text.
fn text(lang: Lang, t: Text) -> &'static str {
    use Text::{
        Cancel, ChangeServer, Connect, Disconnect, Favorites, NoService, Quit, Recents, Settings,
        Show,
    };
    let [
        show,
        quit,
        connect,
        disconnect,
        cancel,
        no_service,
        change,
        favorites,
        recents,
        settings,
    ] = match lang {
        Lang::En => [
            "Show",
            "Quit",
            "Quick connect",
            "Disconnect",
            "Cancel",
            "Service stopped",
            "Change server",
            "Favourites",
            "Recent",
            "Settings",
        ],
        Lang::Fr => [
            "Afficher",
            "Quitter",
            "Connexion rapide",
            "Couper",
            "Annuler",
            "Service arrêté",
            "Changer de serveur",
            "Favoris",
            "Récents",
            "Réglages",
        ],
        Lang::De => [
            "Anzeigen",
            "Beenden",
            "Schnellverbindung",
            "Trennen",
            "Abbrechen",
            "Dienst gestoppt",
            "Server wechseln",
            "Favoriten",
            "Zuletzt",
            "Einstellungen",
        ],
        Lang::Es => [
            "Mostrar",
            "Salir",
            "Conexión rápida",
            "Desconectar",
            "Cancelar",
            "Servicio detenido",
            "Cambiar de servidor",
            "Favoritos",
            "Recientes",
            "Ajustes",
        ],
        Lang::It => [
            "Mostra",
            "Esci",
            "Connessione rapida",
            "Disconnetti",
            "Annulla",
            "Servizio arrestato",
            "Cambia server",
            "Preferiti",
            "Recenti",
            "Impostazioni",
        ],
        Lang::Pt => [
            "Mostrar",
            "Sair",
            "Conexão rápida",
            "Desconectar",
            "Cancelar",
            "Serviço parado",
            "Trocar de servidor",
            "Favoritos",
            "Recentes",
            "Configurações",
        ],
    };
    match t {
        Show => show,
        Quit => quit,
        Connect => connect,
        Disconnect => disconnect,
        Cancel => cancel,
        NoService => no_service,
        ChangeServer => change,
        Favorites => favorites,
        Recents => recents,
        Settings => settings,
    }
}

/// The state word, the same as in the window (`state.*` in the UI strings).
pub(crate) fn state_word(lang: Lang, state: TunnelState) -> &'static str {
    let words = match lang {
        Lang::En => [
            "Unprotected",
            "Under way",
            "Protected",
            "Reconnecting",
            "Disconnecting",
            "Interrupted",
        ],
        Lang::Fr => [
            "Non protégé",
            "En route",
            "Protégé",
            "Reconnexion",
            "Déconnexion",
            "Interrompu",
        ],
        Lang::De => [
            "Ungeschützt",
            "Unterwegs",
            "Geschützt",
            "Neu verbinden",
            "Trennen",
            "Unterbrochen",
        ],
        Lang::Es => [
            "Sin protección",
            "En camino",
            "Protegido",
            "Reconectando",
            "Desconectando",
            "Interrumpido",
        ],
        Lang::It => [
            "Non protetto",
            "In viaggio",
            "Protetto",
            "Riconnessione",
            "Disconnessione",
            "Interrotto",
        ],
        Lang::Pt => [
            "Desprotegido",
            "A caminho",
            "Protegido",
            "Reconectando",
            "Desconectando",
            "Interrompido",
        ],
    };
    words[match state {
        TunnelState::Disconnected => 0,
        TunnelState::Connecting => 1,
        TunnelState::Connected => 2,
        TunnelState::Reconnecting => 3,
        TunnelState::Disconnecting => 4,
        TunnelState::Error => 5,
    }]
}

/// What the menu and the icon show. Built off the main thread, and applied
/// only when it changes: the menu may be open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Model {
    on: bool,
    status: String,
    /// Name of the server, under the status.
    server: Option<String>,
    toggle: String,
    toggle_enabled: bool,
    change: Option<String>,
    favorites: PlaceMenu,
    recents: PlaceMenu,
    settings: &'static str,
    show: &'static str,
    quit: &'static str,
}

/// A submenu: its title and its places (key and label).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PlaceMenu {
    title: &'static str,
    enabled: bool,
    items: Vec<(String, String)>,
}

/// `&` marks a shortcut letter in menus.
fn escape(label: &str) -> String {
    label.replace('&', "&&")
}

impl Model {
    fn new(settings: &Settings, places: &Places, report: Option<&StatusReport>) -> Self {
        let lang = Lang::of(settings);
        let ready = report.is_some_and(|r| r.state != TunnelState::Disconnecting);
        let submenu = |title: Text, keys: &[String]| {
            let items: Vec<_> = keys
                .iter()
                .filter_map(|k| Some((k.clone(), places.of_key(k)?)))
                .collect();
            PlaceMenu {
                title: text(lang, title),
                enabled: ready && !items.is_empty(),
                items,
            }
        };
        let quick = match settings.preferred.as_deref().and_then(|k| places.of_key(k)) {
            Some(place) => format!("{} · {place}", text(lang, Text::Connect)),
            None => text(lang, Text::Connect).to_owned(),
        };
        let mut model = Self {
            on: false,
            status: text(lang, Text::NoService).to_owned(),
            server: None,
            toggle: quick,
            toggle_enabled: ready,
            change: None,
            favorites: submenu(Text::Favorites, &settings.favorites),
            recents: submenu(Text::Recents, &settings.recents),
            settings: text(lang, Text::Settings),
            show: text(lang, Text::Show),
            quit: text(lang, Text::Quit),
        };
        let Some(report) = report else {
            return model;
        };
        model.on = report.state == TunnelState::Connected;
        state_word(lang, report.state).clone_into(&mut model.status);
        if let Some(server) = &report.server {
            let name = short_name(&server.hostname).to_owned();
            if let Some(place) = places.of_server(server.id) {
                model.status = format!("{} · {place}", model.status);
                model.server = Some(name);
            } else {
                model.status = format!("{} · {name}", model.status);
            }
        }
        match report.state {
            TunnelState::Connected | TunnelState::Reconnecting => {
                text(lang, Text::Disconnect).clone_into(&mut model.toggle);
                model.change = Some(text(lang, Text::ChangeServer).to_owned());
            }
            TunnelState::Connecting => text(lang, Text::Cancel).clone_into(&mut model.toggle),
            _ => {}
        }
        model
    }

    fn fill(&self, app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
        let item = |id: &str, label: &str, enabled: bool| {
            MenuItem::with_id(app, id, escape(label), enabled, None::<&str>)
        };
        let submenu = |id: &str, places: &PlaceMenu| {
            let items = places
                .items
                .iter()
                .map(|(key, label)| item(&format!("{GO}{key}"), label, places.enabled))
                .collect::<tauri::Result<Vec<_>>>()?;
            let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i as _).collect();
            Submenu::with_id_and_items(app, id, places.title, places.enabled, &refs)
        };
        for old in menu.items()? {
            menu.remove(&old)?;
        }
        menu.append(&item("status", &self.status, false)?)?;
        if let Some(server) = &self.server {
            menu.append(&item("server", server, false)?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&item("toggle", &self.toggle, self.toggle_enabled)?)?;
        if let Some(change) = &self.change {
            menu.append(&item("change", change, true)?)?;
        }
        menu.append(&submenu("favorites", &self.favorites)?)?;
        menu.append(&submenu("recents", &self.recents)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&item("settings", self.settings, true)?)?;
        menu.append(&item("show", self.show, true)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&item("quit", self.quit, true)?)?;
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Inner {
    report: Option<StatusReport>,
    wanted: Model,
    shown: Option<Model>,
}

pub struct Tray {
    icon: TrayIcon<Wry>,
    /// Its content is replaced, never the menu itself (Linux cannot).
    menu: Menu<Wry>,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

impl Tray {
    /// Applies the wanted content to the menu and the icon. Runs on the main
    /// thread only, and never while holding `inner`: from another thread each
    /// menu call waits for the main thread, which may itself be waiting.
    fn render(&self, app: &AppHandle) {
        let model = match self.inner.lock() {
            Ok(mut inner) => {
                if inner.shown.as_ref() == Some(&inner.wanted) {
                    return;
                }
                inner.shown = Some(inner.wanted.clone());
                inner.wanted.clone()
            }
            Err(_) => return,
        };
        if let Err(e) = model.fill(app, &self.menu) {
            tracing::warn!("tray menu not updated: {e}");
        }
        let icon = if model.on { ICON_ON } else { ICON_OFF };
        let _ = self.icon.set_icon(Image::from_bytes(icon).ok());
        let _ = self
            .icon
            .set_tooltip(Some(format!("{} · {}", app_brand::NAME, model.status)));
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Runs a connection asked for in the menu; its failure is a notification.
fn act(app: &AppHandle, action: impl Future<Output = AppResult<()>> + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = action.await {
            tracing::warn!("tray action failed: {e}");
            crate::notify::failed(&app, &e);
        }
    });
}

fn on_menu(app: &AppHandle, id: &str) {
    let report = app
        .try_state::<Arc<Tray>>()
        .and_then(|t| t.inner.lock().ok()?.report.clone());
    let vpn = app.state::<Arc<Vpn>>().inner().clone();
    let store = app.state::<Store>().inner().clone();
    match id {
        "show" => show_main(app),
        "settings" => {
            show_main(app);
            let _ = app.emit(EVENT_OPEN_SETTINGS, ());
        }
        "quit" => app.exit(0),
        "toggle" => match report.map(|r| r.state) {
            Some(TunnelState::Disconnected | TunnelState::Error) => {
                act(app, async move { vpn.quick(&store.load_settings()).await });
            }
            Some(_) => act(app, async move { vpn.disconnect().await }),
            None => {}
        },
        "change" => {
            if let Some(server) = report.and_then(|r| r.server) {
                act(app, async move {
                    let options = store.load_settings().connect_options();
                    vpn.change_server(server.id, options).await
                });
            }
        }
        _ => {
            let Some(key) = id.strip_prefix(GO).map(str::to_owned) else {
                return;
            };
            let Some(target) = Target::from_place_key(&key) else {
                return;
            };
            let handle = app.clone();
            act(app, async move {
                let options = store.load_settings().connect_options();
                vpn.connect(&target, options).await?;
                store.push_recent(&key)?;
                let _ = handle.emit(EVENT_SETTINGS_CHANGED, ());
                refresh(&handle);
                Ok(())
            });
        }
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::new(app)?;
    let icon = TrayIconBuilder::with_id("main")
        .icon(Image::from_bytes(ICON_OFF)?)
        .tooltip(app_brand::NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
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
    app.manage(Arc::new(Tray {
        icon,
        menu,
        inner: Mutex::default(),
    }));
    refresh(app);
    Ok(())
}

/// Called by the monitor on every state change (`None`: service unreachable).
pub fn update(app: &AppHandle, report: Option<&StatusReport>) {
    rebuild(app, |inner| inner.report = report.cloned());
}

/// Called when what the menu lists may have changed: settings, language,
/// catalog.
pub fn refresh(app: &AppHandle) {
    rebuild(app, |_| {});
}

fn rebuild(app: &AppHandle, change: impl FnOnce(&mut Inner)) {
    let Some(tray) = app.try_state::<Arc<Tray>>() else {
        return;
    };
    let vpn = app.state::<Arc<Vpn>>();
    let store = app.state::<Store>();
    {
        let Ok(mut inner) = tray.inner.lock() else {
            return;
        };
        change(&mut inner);
        // Read under the lock, so the last change always wins.
        let settings = store.load_settings();
        let places = Places::load(&vpn, &store);
        inner.wanted = Model::new(&settings, &places, inner.report.as_ref());
    }
    let tray = Arc::clone(&tray);
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || tray.render(&handle)) {
        tracing::debug!("tray not updated: {e}");
    }
}
