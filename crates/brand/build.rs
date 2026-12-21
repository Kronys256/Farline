//! Reads `brand.json` at the repository root and exposes each value to the
//! crate as a compile-time environment variable (`BRAND_NAME`, ...).

use std::path::PathBuf;

/// A key of `brand.json`, the environment variable it becomes and a check of
/// what Windows (service and adapter names, paths) accepts.
type Key = (&'static str, &'static str, fn(&str) -> bool);

/// Keys of `brand.json`.
const KEYS: &[Key] = &[
    ("name", "BRAND_NAME", is_display_name),
    ("id", "BRAND_ID", is_id),
    ("managerService", "BRAND_MANAGER_SERVICE", is_service_name),
    (
        "managerDisplayName",
        "BRAND_MANAGER_DISPLAY_NAME",
        is_display_name,
    ),
    ("tunnel", "BRAND_TUNNEL", is_tunnel_name),
    ("pipe", "BRAND_PIPE", is_id),
    ("dataDir", "BRAND_DATA_DIR", is_service_name),
    ("serviceExe", "BRAND_SERVICE_EXE", is_exe_name),
    ("logEnv", "BRAND_LOG_ENV", is_env_name),
];

fn main() {
    let path = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"))
        .join("../../brand.json");
    println!("cargo::rerun-if-changed={}", path.display());

    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let json: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid brand.json: {e}"));

    for (key, var, valid) in KEYS {
        let value = json
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("brand.json: missing string \"{key}\""));
        assert!(
            valid(value),
            "brand.json: invalid value for \"{key}\": {value:?}"
        );
        println!("cargo::rustc-env={var}={value}");
    }
}

fn is_display_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
}

fn is_id(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
}

fn is_service_name(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// wireguard-windows accepts `[a-zA-Z0-9_=+.-]{1,32}`; we stay stricter.
fn is_tunnel_name(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_exe_name(s: &str) -> bool {
    s.strip_suffix(".exe").is_some_and(is_id)
}

fn is_env_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}
