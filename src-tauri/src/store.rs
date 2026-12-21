//! What the app keeps on disk, in the user's own folders: the settings
//! (`%APPDATA%\<identifier>\settings.json`) and a one-hour cache of the server
//! catalog (`%LOCALAPPDATA%\<identifier>\catalog.json`). No secret goes here.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_core::catalog::Catalog;
use app_core::conf::{DnsChoice, validate_dns};
use serde::{Deserialize, Serialize};

pub const CATALOG_TTL: Duration = Duration::from_secs(3600);
const MAX_PLACES: usize = 64;

/// The colour palettes (`ui/src/lib/palettes.ts`).
pub const PALETTES: [&str; 7] = [
    "releve",
    "clay",
    "cosmique",
    "arcade",
    "controle",
    "sauge",
    "arcenciel",
];

/// The interface languages (`ui/src/i18n/index.ts`), besides `system`.
pub const LOCALES: [&str; 6] = ["en", "fr", "de", "es", "it", "pt"];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

/// Mirrors `Settings` in `ui/src/backend/types.ts`. Independent switches,
/// saved as JSON booleans.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub kill_switch: bool,
    pub dns: DnsChoice,
    /// Local network reachable outside the tunnel (DNS excepted).
    pub allow_lan: bool,
    pub autostart: bool,
    /// Started with Windows: stay in the notification area.
    pub start_minimized: bool,
    /// `off`, `quick` (least busy server nearby) or `last` (most recent place).
    pub connect_on_launch: String,
    /// Windows notifications on connection changes.
    pub notifications: bool,
    /// Never pick or offer servers in a virtual location.
    pub hide_virtual: bool,
    /// Look for a new release on GitHub.
    pub check_updates: bool,
    /// The version whose changes the user has seen ("What's new").
    pub last_seen_version: Option<String>,
    pub theme: String,
    pub palette: String,
    pub locale: String,
    pub favorites: Vec<String>,
    pub recents: Vec<String>,
    pub last_home: Option<Coordinates>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            kill_switch: true,
            dns: DnsChoice::Nord,
            allow_lan: false,
            autostart: false,
            start_minimized: true,
            connect_on_launch: "off".into(),
            notifications: true,
            hide_virtual: false,
            check_updates: true,
            last_seen_version: None,
            theme: "system".into(),
            palette: "releve".into(),
            locale: "system".into(),
            favorites: Vec::new(),
            recents: Vec::new(),
            last_home: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("invalid setting: {0}")]
    Invalid(&'static str),
    #[error("invalid DNS: {0}")]
    Dns(String),
}

fn is_place_key(key: &str) -> bool {
    let Some((kind, id)) = key.split_once(':') else {
        return false;
    };
    matches!(kind, "country" | "city" | "server")
        && !id.is_empty()
        && id.len() <= 20
        && id.bytes().all(|b| b.is_ascii_digit())
}

impl Settings {
    /// The options of a connection made by the app itself (tray, launch).
    pub fn connect_options(&self) -> app_ipc::ConnectOptions {
        app_ipc::ConnectOptions {
            kill_switch: self.kill_switch,
            dns: self.dns.clone(),
            allow_lan: self.allow_lan,
        }
    }

    /// Checks what the web view sends before it is saved or used.
    pub fn validate(&self) -> Result<(), SettingsError> {
        validate_dns(&self.dns).map_err(|e| SettingsError::Dns(e.to_string()))?;
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            return Err(SettingsError::Invalid("theme"));
        }
        if let Some(v) = &self.last_seen_version
            && (v.is_empty()
                || v.len() > 32
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')))
        {
            return Err(SettingsError::Invalid("lastSeenVersion"));
        }
        if !PALETTES.contains(&self.palette.as_str()) {
            return Err(SettingsError::Invalid("palette"));
        }
        if self.locale != "system" && !LOCALES.contains(&self.locale.as_str()) {
            return Err(SettingsError::Invalid("locale"));
        }
        if !matches!(self.connect_on_launch.as_str(), "off" | "quick" | "last") {
            return Err(SettingsError::Invalid("connectOnLaunch"));
        }
        for list in [&self.favorites, &self.recents] {
            if list.len() > MAX_PLACES || !list.iter().all(|k| is_place_key(k)) {
                return Err(SettingsError::Invalid("places"));
            }
        }
        if let Some(h) = self.last_home
            && (!(-90.0..=90.0).contains(&h.latitude) || !(-180.0..=180.0).contains(&h.longitude))
        {
            return Err(SettingsError::Invalid("lastHome"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    settings_file: PathBuf,
    catalog_file: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedCatalog {
    fetched_unix_s: u64,
    catalog: Catalog,
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Writes through a temporary file so a crash never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

impl Store {
    pub fn new(config_dir: &Path, cache_dir: &Path) -> Self {
        Self {
            settings_file: config_dir.join("settings.json"),
            catalog_file: cache_dir.join("catalog.json"),
        }
    }

    /// Missing or unreadable settings fall back to the defaults.
    pub fn load_settings(&self) -> Settings {
        std::fs::read(&self.settings_file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
            .filter(|s| s.validate().is_ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
        write_atomic(&self.settings_file, &bytes)
    }

    /// The cached catalog and its age, if any.
    pub fn load_catalog(&self) -> Option<(Catalog, Duration)> {
        let bytes = std::fs::read(&self.catalog_file).ok()?;
        let cached: CachedCatalog = serde_json::from_slice(&bytes).ok()?;
        let age = Duration::from_secs(now_s().saturating_sub(cached.fetched_unix_s));
        Some((cached.catalog, age))
    }

    pub fn save_catalog(&self, catalog: &Catalog) -> std::io::Result<()> {
        let cached = CachedCatalog {
            fetched_unix_s: now_s(),
            catalog: catalog.clone(),
        };
        write_atomic(
            &self.catalog_file,
            &serde_json::to_vec(&cached).map_err(std::io::Error::other)?,
        )
    }

    /// Erases everything the app wrote (sign out).
    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.settings_file);
        let _ = std::fs::remove_file(&self.catalog_file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_in_the_ui_shape() {
        let json = r#"{"killSwitch":false,"dns":{"kind":"custom","servers":["9.9.9.9"]},"autostart":true,
            "theme":"dark","locale":"fr","favorites":["city:2"],"recents":["country:74","server:958391"],
            "lastHome":{"latitude":45.8,"longitude":4.9}}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(s.validate().is_ok());
        assert!(!s.kill_switch);
        assert_eq!(s.dns, DnsChoice::Custom(vec!["9.9.9.9".parse().unwrap()]));
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["dns"]["kind"], "custom");
        assert_eq!(back["lastHome"]["latitude"], 45.8);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn rejects_bad_values() {
        let mut s = Settings {
            theme: "neon".into(),
            ..Settings::default()
        };
        assert!(s.validate().is_err());
        s = Settings {
            locale: "xx".into(),
            ..Settings::default()
        };
        assert!(s.validate().is_err());
        s = Settings {
            locale: "pt".into(),
            ..Settings::default()
        };
        assert!(s.validate().is_ok());
        s = Settings {
            favorites: vec!["file:C:/x".into()],
            ..Settings::default()
        };
        assert!(s.validate().is_err());
        s = Settings {
            dns: DnsChoice::Custom(vec!["192.168.1.1".parse().unwrap()]),
            ..Settings::default()
        };
        assert!(s.validate().is_err());
    }

    #[test]
    fn files_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), dir.path());
        assert_eq!(store.load_settings(), Settings::default());
        let s = Settings {
            autostart: true,
            ..Settings::default()
        };
        store.save_settings(&s).unwrap();
        assert_eq!(store.load_settings(), s);
        let catalog = Catalog::build(Vec::new(), Vec::new());
        store.save_catalog(&catalog).unwrap();
        let (_, age) = store.load_catalog().unwrap();
        assert!(age < CATALOG_TTL);
        store.clear();
        assert!(store.load_catalog().is_none());
    }
}
