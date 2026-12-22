//! Desktop integration, for the signed-in user only (the app is never
//! elevated): its desktop and Start menu shortcuts, and on Windows its
//! identity (`AppUserModelID`) and its registration as a notification sender.
//! On Linux the package installs the menu entry; only the desktop shortcut
//! (a `.desktop` file) is the user's to add or remove.
//!
//! The identity is the bundle identifier, the one the installer gives its own
//! shortcuts: a pinned shortcut and the running window then share one taskbar
//! button, and notifications carry the app's name.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutKind {
    Desktop,
    StartMenu,
}

/// Which shortcuts of this app exist for the user. Mirrors `Shortcuts` in
/// `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcuts {
    pub desktop: bool,
    /// `None` where the menu entry is not the user's (Linux: the package's).
    pub start_menu: Option<bool>,
}

/// Names the app and its shortcuts.
#[derive(Debug, Clone)]
pub struct Identity {
    /// Bundle identifier, used as `AppUserModelID`.
    pub id: String,
    /// Product name: the shortcut file name and the notification sender.
    pub name: String,
}

impl Identity {
    fn link(&self, kind: ShortcutKind) -> AppResult<PathBuf> {
        let dir = imp::folder(kind)
            .ok_or_else(|| AppError::new("internal", "shortcut folder not found"))?;
        Ok(dir.join(format!("{}.{}", self.name, imp::LINK_EXTENSION)))
    }

    pub fn shortcuts(&self) -> Shortcuts {
        let exists = |kind| self.link(kind).is_ok_and(|p| p.is_file());
        Shortcuts {
            desktop: exists(ShortcutKind::Desktop),
            start_menu: imp::folder(ShortcutKind::StartMenu)
                .map(|_| exists(ShortcutKind::StartMenu)),
        }
    }

    /// Creates or deletes one shortcut to the running executable.
    pub fn set_shortcut(&self, kind: ShortcutKind, enabled: bool) -> AppResult<()> {
        let link = self.link(kind)?;
        if enabled {
            let target = std::env::current_exe()
                .map_err(|e| AppError::new("internal", format!("current exe: {e}")))?;
            imp::create_link(&link, &target, &self.id, &self.name)
                .map_err(|e| AppError::new("internal", format!("shortcut: {e}")))
        } else {
            match std::fs::remove_file(&link) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(AppError::new("internal", format!("shortcut: {e}"))),
            }
        }
    }

    /// Gives this process the app's identity. Must run before any window.
    pub fn claim(&self) {
        if let Err(e) = imp::set_process_id(&self.id) {
            tracing::warn!("app identity not set: {e}");
        }
    }

    /// Registers the app as a notification sender for the user, so that
    /// notifications show with or without a Start menu shortcut.
    pub fn register_notifications(&self, icon: Option<&std::path::Path>) {
        if let Err(e) = imp::register_aumid(&self.id, &self.name, icon) {
            tracing::warn!("notification sender not registered: {e}");
        }
    }
}

#[cfg(windows)]
mod imp {
    // Shell, COM and registry calls; each block states what it relies on.
    #![allow(unsafe_code)]
    use std::path::{Path, PathBuf};

    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize, IPersistFile,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
        SHStrDupW, SetCurrentProcessExplicitAppUserModelID, ShellLink,
    };
    use windows::core::{HSTRING, Interface, PCWSTR};

    use super::ShortcutKind;

    pub const LINK_EXTENSION: &str = "lnk";

    pub fn folder(kind: ShortcutKind) -> Option<PathBuf> {
        let id = match kind {
            ShortcutKind::Desktop => &FOLDERID_Desktop,
            ShortcutKind::StartMenu => &FOLDERID_Programs,
        };
        // SAFETY: known folder id; the returned string is freed below.
        unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let path = p.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(p.0.cast_const().cast()));
            path
        }
    }

    pub fn set_process_id(id: &str) -> windows::core::Result<()> {
        // SAFETY: valid string, called once at startup.
        unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) }
    }

    /// Runs `f` on a thread of its own with COM initialized: the caller may
    /// be on a runtime thread that must not change apartment.
    fn with_com<T: Send>(
        f: impl FnOnce() -> windows::core::Result<T> + Send,
    ) -> windows::core::Result<T> {
        std::thread::scope(|s| {
            s.spawn(|| {
                // SAFETY: balanced by CoUninitialize on this same thread.
                let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                init.ok()?;
                let result = f();
                // SAFETY: COM was initialized above on this thread.
                unsafe { CoUninitialize() };
                result
            })
            .join()
            .unwrap_or_else(|_| Err(windows::core::Error::empty()))
        })
    }

    pub fn create_link(
        link: &Path,
        target: &Path,
        id: &str,
        _name: &str,
    ) -> windows::core::Result<()> {
        with_com(|| {
            // SAFETY: COM is initialized on this thread; every string outlives its call.
            unsafe {
                let shell_link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell_link.SetPath(&HSTRING::from(target))?;
                if let Some(dir) = target.parent() {
                    shell_link.SetWorkingDirectory(&HSTRING::from(dir))?;
                }
                // The identity must be a VT_LPWSTR value, allocated with the
                // COM allocator (PROPVARIANT's Drop frees it).
                let mut value = PROPVARIANT::default();
                let text = SHStrDupW(&HSTRING::from(id))?;
                (*value.Anonymous.Anonymous).vt = VT_LPWSTR;
                (*value.Anonymous.Anonymous).Anonymous.pwszVal = text;
                let store: IPropertyStore = shell_link.cast()?;
                let key = PKEY_AppUserModel_ID;
                store.SetValue(&raw const key, &raw const value)?;
                store.Commit()?;
                let file: IPersistFile = shell_link.cast()?;
                file.Save(&HSTRING::from(link), true)
            }
        })
    }

    /// `HKCU\Software\Classes\AppUserModelId\<id>`: display name and icon of
    /// the notifications.
    pub fn register_aumid(id: &str, name: &str, icon: Option<&Path>) -> windows::core::Result<()> {
        let key_path = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
        let mut key = HKEY::default();
        // SAFETY: valid strings and output handle, closed below.
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &key_path,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &raw mut key,
                None,
            )
            .ok()?;
        }
        let set = |value: &str, data: &str| {
            let wide: Vec<u16> = data.encode_utf16().chain(Some(0)).collect();
            let bytes: Vec<u8> = wide.iter().flat_map(|c| c.to_le_bytes()).collect();
            // SAFETY: open key, NUL-terminated UTF-16 data.
            unsafe { RegSetValueExW(key, &HSTRING::from(value), None, REG_SZ, Some(&bytes)).ok() }
        };
        let mut result = set("DisplayName", name);
        if let (Ok(()), Some(icon)) = (&result, icon) {
            result = set("IconUri", &icon.to_string_lossy());
        }
        // SAFETY: key opened above.
        let _ = unsafe { RegCloseKey(key) };
        result
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use super::ShortcutKind;

    type Result<T> = std::result::Result<T, String>;

    pub const LINK_EXTENSION: &str = "desktop";

    /// The user's desktop folder (`XDG_DESKTOP_DIR`), as `xdg-user-dirs` sets it.
    fn desktop_dir() -> Option<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let config =
            std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
        let from_file = std::fs::read_to_string(config.join("user-dirs.dirs"))
            .ok()
            .and_then(|text| {
                text.lines().find_map(|line| {
                    let value = line.trim().strip_prefix("XDG_DESKTOP_DIR=")?;
                    let value = value.trim_matches('"');
                    let value = value.strip_prefix("$HOME").map_or_else(
                        || PathBuf::from(value),
                        |rest| home.join(rest.trim_start_matches('/')),
                    );
                    Some(value)
                })
            });
        Some(from_file.unwrap_or_else(|| home.join("Desktop")))
    }

    pub fn folder(kind: ShortcutKind) -> Option<PathBuf> {
        match kind {
            ShortcutKind::Desktop => desktop_dir().filter(|d| d.is_dir()),
            // Installed with the package, in /usr/share/applications.
            ShortcutKind::StartMenu => None,
        }
    }

    pub fn create_link(link: &Path, target: &Path, _id: &str, name: &str) -> Result<()> {
        // The icon is the one the package installs, named after the program.
        let entry = [
            "[Desktop Entry]".to_owned(),
            "Type=Application".to_owned(),
            format!("Name={name}"),
            format!("Exec=\"{}\"", target.display()),
            format!("Icon={}", app_brand::ID),
            "Terminal=false".to_owned(),
            "Categories=Network;".to_owned(),
            String::new(),
        ]
        .join("\n");
        let mut file = std::fs::File::create(link).map_err(|e| e.to_string())?;
        file.write_all(entry.as_bytes())
            .map_err(|e| e.to_string())?;
        // Desktops only start launchers that are executable.
        std::fs::set_permissions(link, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())
    }

    // Same signatures as on Windows, where these can fail.
    #[allow(clippy::unnecessary_wraps)]
    pub fn set_process_id(_: &str) -> Result<()> {
        Ok(())
    }

    #[allow(clippy::unnecessary_wraps)]
    pub fn register_aumid(_: &str, _: &str, _: Option<&Path>) -> Result<()> {
        Ok(())
    }
}
