//! Picks up the access token the user copies after opening Nord Account, so
//! they do not have to paste it.
//!
//! The clipboard is only read after that click, for a few minutes, and what
//! was in it before is ignored. Only a text shaped exactly like a token is
//! kept, in memory, until the window asks to sign in with it; anything else is
//! dropped at once. The web view never sees either.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use app_core::AccessToken;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager as _};
use zeroize::Zeroizing;

const WATCH_FOR: Duration = Duration::from_mins(5);
const EVERY: Duration = Duration::from_millis(700);
/// Length of the access tokens of Nord Account, in lower case hexadecimal.
const TOKEN_LEN: usize = 64;

/// Mirrors `TokenWatch` in `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenWatch {
    /// The clipboard is being watched.
    Waiting,
    /// A token was copied: `sign_in_copied` uses it.
    Copied,
    /// Over: time is up, or the clipboard cannot be read here.
    Ended,
}

#[derive(Debug, Default)]
pub struct Watcher {
    /// Bumped to stop the watch under way.
    generation: AtomicU64,
    copied: Mutex<Option<AccessToken>>,
}

fn token_in(text: &str) -> Option<AccessToken> {
    let t = text.trim();
    let shaped = t.len() == TOKEN_LEN
        && t.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    shaped.then(|| AccessToken::parse(t).ok()).flatten()
}

fn read(clipboard: &mut arboard::Clipboard) -> Option<Zeroizing<String>> {
    clipboard.get_text().ok().map(Zeroizing::new)
}

impl Watcher {
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut c) = self.copied.lock() {
            *c = None;
        }
    }

    /// The token picked up last.
    pub fn copied(&self) -> Option<AccessToken> {
        self.copied.lock().ok().and_then(|c| c.clone())
    }

    /// Watches on a thread of its own: reading the clipboard may block.
    pub fn start(&self, app: AppHandle, channel: Channel<TokenWatch>) {
        self.stop();
        let mine = self.generation.load(Ordering::SeqCst);
        std::thread::spawn(move || {
            let watcher = app.state::<Self>();
            let current = || watcher.generation.load(Ordering::SeqCst) == mine;
            let mut clipboard = match arboard::Clipboard::new() {
                Ok(c) => c,
                Err(e) => {
                    tracing::info!("clipboard not available: {e}");
                    let _ = channel.send(TokenWatch::Ended);
                    return;
                }
            };
            let _ = channel.send(TokenWatch::Waiting);
            let mut last = read(&mut clipboard);
            let end = Instant::now() + WATCH_FOR;
            while Instant::now() < end {
                std::thread::sleep(EVERY);
                if !current() {
                    return;
                }
                let now = read(&mut clipboard);
                if now == last {
                    continue;
                }
                if let Some(token) = now.as_deref().and_then(|t| token_in(t)) {
                    if let Ok(mut c) = watcher.copied.lock() {
                        // `stop` bumps the generation before it takes the lock.
                        if !current() {
                            return;
                        }
                        *c = Some(token);
                    }
                    tracing::info!("access token picked up from the clipboard");
                    let _ = channel.send(TokenWatch::Copied);
                    crate::tray::show_main(&app);
                }
                last = now;
            }
            if current() {
                let _ = channel.send(TokenWatch::Ended);
            }
        });
    }
}

/// Clears the clipboard if it still holds the token.
pub fn clear(token: &AccessToken) {
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return;
    };
    if read(&mut clipboard).is_some_and(|t| t.trim() == token.expose())
        && let Err(e) = clipboard.clear()
    {
        tracing::info!("clipboard not cleared: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_token_is_picked_up() {
        let token = "0123456789abcdef".repeat(4);
        assert!(token_in(&token).is_some());
        assert!(token_in(&format!(" {token}\n")).is_some());
        assert!(token_in(&token[1..]).is_none());
        assert!(token_in(&token.to_uppercase()).is_none());
        assert!(token_in(&format!("{token} {token}")).is_none());
        assert!(token_in("correct horse battery staple").is_none());
        assert!(token_in("").is_none());
    }
}
