# Renaming the product

The product name is defined once, in [`brand.json`](../brand.json) at the
repository root. Nothing else derives a name on its own:

| Consumer | How it gets the names |
|---|---|
| Rust crates | `crates/brand` reads `brand.json` at build time and exposes `app_brand::NAME`, `MANAGER_SERVICE`, `TUNNEL`, `PIPE_NAME`, `DATA_DIR`, `SERVICE_EXE`, `LOG_ENV` |
| PowerShell scripts | `scripts/brand.ps1` returns the parsed `brand.json` |
| UI (Vite) | `vite.config.ts` reads `brand.json` and injects it at build time |

The crates themselves have neutral package names (`app-core`, `app-ipc`,
`app-service`, `app-brand`, `app-devcli`) so that a rename never touches Rust
imports.

A few files must spell the name out and are rewritten by the rename script:
the service binary name in `crates/service/Cargo.toml`, the Tauri
configuration (`productName`, `identifier`), the repository URL, and the
documentation (`README*.md`, `docs/`, `.github/`).

## How to rename

1. If a development service is installed, remove it first, from an elevated
   PowerShell: `.\scripts\dev-install.ps1 -Uninstall`. Its Windows service,
   tunnel adapter and folders carry the old names, and the new build would not
   find them.
2. Preview, then rename:

   ```powershell
   .\scripts\rename.ps1 -Name Lodeway -WhatIf
   .\scripts\rename.ps1 -Name Lodeway
   ```

   `-Id` overrides the lower-case identifier (default: the name in lower case
   without spaces or dashes). `-Repository` replaces the repository URL.
3. Build and test: `cargo test --workspace`, `pnpm --dir ui build`.
4. Review `git diff` and commit.
5. Rename the GitHub repository if needed (Settings, General, Repository
   name), then `git remote set-url origin <new url>`.
6. Reinstall the development service: `.\scripts\dev-install.ps1` (elevated).

The script warns about any tracked file that still mentions the old name.

## Derived names

| Key | Example | Used for |
|---|---|---|
| `name` | `Farline` | Display name, window title, service descriptions |
| `id` | `farline` | Base of the identifiers below |
| `managerService` | `FarlineManager` | Windows service of the privileged manager |
| `managerDisplayName` | `Farline Manager` | Its display name |
| `tunnel` | `farline0` | WireGuard tunnel, adapter name and `WireGuardTunnel$<tunnel>` service |
| `pipe` | `farline-manager` | Named pipe `\\.\pipe\<pipe>` |
| `dataDir` | `Farline` | Folder under `%ProgramData%` and `%ProgramFiles%` |
| `serviceExe` | `farline-service.exe` | Service executable |
| `logEnv` | `FARLINE_LOG` | Log filter environment variable of the service |
| `bundleId` | `io.github.kronys256.farline` | Tauri application identifier |

`crates/brand/build.rs` rejects values that Windows would not accept as
service, adapter or folder names.
