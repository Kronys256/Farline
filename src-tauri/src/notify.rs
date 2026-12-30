//! System notifications each time the connection is made, lost or cut, and
//! when one asked for outside the window (at launch, from the tray) fails.

use std::sync::Arc;

use app_ipc::{StatusReport, TunnelState};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt as _;

use crate::error::AppError;
use crate::places::{Places, short_name};
use crate::store::Store;
use crate::tray::{Lang, state_word};
use crate::vpn::Vpn;

#[derive(Debug, Clone, Copy)]
enum Line {
    Unprotected,
    Blocked,
    NotConnected,
    RenewToken,
    TryAgain,
}

fn line(lang: Lang, l: Line) -> &'static str {
    match (lang, l) {
        (Lang::En, Line::Unprotected) => "Your traffic no longer goes through the VPN.",
        (Lang::Fr, Line::Unprotected) => "Ton trafic ne passe plus par le VPN.",
        (Lang::De, Line::Unprotected) => "Dein Datenverkehr geht nicht mehr über das VPN.",
        (Lang::Es, Line::Unprotected) => "Tu tráfico ya no pasa por la VPN.",
        (Lang::It, Line::Unprotected) => "Il tuo traffico non passa più dalla VPN.",
        (Lang::Pt, Line::Unprotected) => "Seu tráfego não passa mais pela VPN.",
        (Lang::En, Line::Blocked) => "Traffic outside the tunnel is blocked.",
        (Lang::Fr, Line::Blocked) => "Le trafic hors tunnel est bloqué.",
        (Lang::De, Line::Blocked) => "Datenverkehr außerhalb des Tunnels ist blockiert.",
        (Lang::Es, Line::Blocked) => "El tráfico fuera del túnel está bloqueado.",
        (Lang::It, Line::Blocked) => "Il traffico fuori dal tunnel è bloccato.",
        (Lang::Pt, Line::Blocked) => "O tráfego fora do túnel está bloqueado.",
        (Lang::En, Line::NotConnected) => "Could not connect",
        (Lang::Fr, Line::NotConnected) => "Connexion impossible",
        (Lang::De, Line::NotConnected) => "Verbindung nicht möglich",
        (Lang::Es, Line::NotConnected) => "No se pudo conectar",
        (Lang::It, Line::NotConnected) => "Connessione non riuscita",
        (Lang::Pt, Line::NotConnected) => "Não foi possível conectar",
        (Lang::En, Line::RenewToken) => "Your token is no longer valid. Renew it in the settings.",
        (Lang::Fr, Line::RenewToken) => {
            "Ton jeton n’est plus valable. Renouvelle-le dans les réglages."
        }
        (Lang::De, Line::RenewToken) => {
            "Dein Token ist nicht mehr gültig. Erneuere es in den Einstellungen."
        }
        (Lang::Es, Line::RenewToken) => "Tu token ya no es válido. Renuévalo en los ajustes.",
        (Lang::It, Line::RenewToken) => {
            "Il tuo token non è più valido. Rinnovalo nelle impostazioni."
        }
        (Lang::Pt, Line::RenewToken) => "Seu token não é mais válido. Renove-o nas configurações.",
        (Lang::En, Line::TryAgain) => "Open the app to try again.",
        (Lang::Fr, Line::TryAgain) => "Ouvre l’app pour réessayer.",
        (Lang::De, Line::TryAgain) => "Öffne die App, um es erneut zu versuchen.",
        (Lang::Es, Line::TryAgain) => "Abre la app para volver a intentarlo.",
        (Lang::It, Line::TryAgain) => "Apri l’app per riprovare.",
        (Lang::Pt, Line::TryAgain) => "Abra o app para tentar de novo.",
    }
}

/// Whether going from `before` to `after` deserves a notification.
fn worth_telling(before: TunnelState, after: TunnelState) -> bool {
    use TunnelState::{Connected, Disconnected, Disconnecting, Error, Reconnecting};
    match after {
        Connected | Error => before != after,
        Reconnecting => before == Connected,
        Disconnected => matches!(before, Connected | Reconnecting | Disconnecting),
        _ => false,
    }
}

fn send(app: &AppHandle, title: &str, body: &str) {
    let sent = app.notification().builder().title(title).body(body).show();
    if let Err(e) = sent {
        tracing::info!("notification not shown: {e}");
    }
}

/// Called with each new state. `before` is `None` when the service has just
/// (re)appeared; `first` is its first report since the app started.
pub fn on_state(app: &AppHandle, before: Option<&StatusReport>, after: &StatusReport, first: bool) {
    let settings = app.state::<Store>().load_settings();
    let tell = match before {
        Some(before) => worth_telling(before.state, after.state),
        // The connection asked for at launch may be up before the first report.
        None => {
            first && after.state == TunnelState::Connected && settings.connect_on_launch != "off"
        }
    };
    if !tell || !settings.notifications {
        return;
    }
    let lang = Lang::of(&settings);
    let body = match (after.state, &after.server) {
        (TunnelState::Connected | TunnelState::Reconnecting, Some(server)) => {
            let name = short_name(&server.hostname);
            let places = Places::load(
                app.state::<Arc<Vpn>>().inner(),
                app.state::<Store>().inner(),
            );
            match places.of_server(server.id) {
                Some(place) => format!("{place} · {name}"),
                None => name.to_owned(),
            }
        }
        (TunnelState::Connected | TunnelState::Reconnecting, None) => String::new(),
        (TunnelState::Error, _) if after.traffic_blocked => line(lang, Line::Blocked).to_owned(),
        _ => line(lang, Line::Unprotected).to_owned(),
    };
    send(app, state_word(lang, after.state), &body);
}

/// A connection asked for outside the window did not start.
pub fn failed(app: &AppHandle, error: &AppError) {
    let settings = app.state::<Store>().load_settings();
    if !settings.notifications {
        return;
    }
    let lang = Lang::of(&settings);
    let body = match error.code.as_str() {
        "tokenRejected" | "tokenMissing" | "keyStale" => Line::RenewToken,
        _ => Line::TryAgain,
    };
    send(app, line(lang, Line::NotConnected), line(lang, body));
}

#[cfg(test)]
mod tests {
    use super::*;
    use TunnelState::{Connected, Connecting, Disconnected, Disconnecting, Error, Reconnecting};

    #[test]
    fn tells_what_matters_only() {
        assert!(worth_telling(Connecting, Connected));
        assert!(worth_telling(Connected, Reconnecting));
        assert!(worth_telling(Reconnecting, Connected));
        assert!(worth_telling(Disconnecting, Disconnected));
        assert!(worth_telling(Connected, Error));
        assert!(!worth_telling(Disconnected, Connecting));
        assert!(!worth_telling(Connecting, Disconnected));
        assert!(!worth_telling(Connected, Connected));
        assert!(!worth_telling(Error, Error));
    }
}
