//! Windows notifications on connection changes, sent only while the window
//! is out of sight: in front of it they would repeat what it shows.

use app_ipc::{StatusReport, TunnelState};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt as _;

use crate::store::Store;
use crate::tray::{Lang, state_word};

#[derive(Debug, Clone, Copy)]
enum Line {
    Unprotected,
    Blocked,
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

fn window_in_sight(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|w| {
        w.is_visible().unwrap_or(false)
            && !w.is_minimized().unwrap_or(false)
            && w.is_focused().unwrap_or(false)
    })
}

/// Called with each new state; `before` is `None` right after start, when
/// nothing changed yet from the user's point of view.
pub fn on_state(app: &AppHandle, before: Option<&StatusReport>, after: &StatusReport) {
    let Some(before) = before else { return };
    if !worth_telling(before.state, after.state) {
        return;
    }
    let settings = app.state::<Store>().load_settings();
    if !settings.notifications || window_in_sight(app) {
        return;
    }
    let lang = Lang::of(&settings);
    let hostname = after.server.as_ref().map(|s| s.hostname.as_str());
    let body = match after.state {
        TunnelState::Connected | TunnelState::Reconnecting => hostname.unwrap_or_default(),
        TunnelState::Error if after.traffic_blocked => line(lang, Line::Blocked),
        _ => line(lang, Line::Unprotected),
    };
    let sent = app
        .notification()
        .builder()
        .title(state_word(lang, after.state))
        .body(body)
        .show();
    if let Err(e) = sent {
        tracing::info!("notification not shown: {e}");
    }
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
