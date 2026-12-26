//! Tiny persistent settings file (~/.config/monkeyone/settings.toml).
//! On first run the values are migrated from the Python indicator's GSettings.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::APP_ID;

/// Startup action, same encoding as the Python indicator:
/// `""` = nothing, `"RESTART"` = last used profile, `"STARTNAME:<name>"`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub startup: String,
    #[serde(default)]
    pub most_recent_config: String,
    #[serde(default)]
    pub wireguard: WireGuardSettings,
    #[serde(default)]
    pub app: AppSettings,
}

/// `[app]` in settings.toml.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Look for new releases on GitHub and download them in the background.
    pub auto_update: bool,
    /// Moving parts of the window, and greetings on holidays.
    pub effects: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings { auto_update: true, effects: true }
    }
}

/// `[wireguard]` in settings.toml. WireGuard runs through NetworkManager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WireGuardSettings {
    /// Show and manage WireGuard profiles at all.
    pub enabled: bool,
    /// Also list WireGuard connections created outside MonkeyOne (nmcli, KDE, GNOME …).
    pub show_foreign: bool,
    /// Full tunnel (AllowedIPs 0.0.0.0/0 or ::/0) with DNS servers:
    /// send *all* DNS queries through the tunnel (no DNS leaks).
    pub dns_capture_full_tunnel: bool,
    /// NetworkManager dns-priority for full-tunnel profiles (negative = exclusive).
    pub dns_priority_full_tunnel: i32,
    /// NetworkManager dns-priority for split-tunnel profiles.
    pub dns_priority_split_tunnel: i32,
    /// Let NetworkManager bring imported profiles up by itself (boot, network change).
    pub nm_autoconnect: bool,
    /// Interface name prefix when the file name is not a valid interface name.
    pub interface_prefix: String,
}

impl Default for WireGuardSettings {
    fn default() -> Self {
        WireGuardSettings {
            enabled: true,
            show_foreign: true,
            dns_capture_full_tunnel: true,
            dns_priority_full_tunnel: -50,
            dns_priority_split_tunnel: 50,
            nm_autoconnect: false,
            interface_prefix: "wg-".into(),
        }
    }
}

fn path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_ID)
        .join("settings.toml")
}

impl Settings {
    pub fn load() -> Self {
        if let Ok(text) = std::fs::read_to_string(path()) {
            let s: Settings = toml::from_str(&text).unwrap_or_default();
            // Write new sections back so every option is visible in the file.
            if !text.contains("[wireguard]") || !text.contains("[app]") {
                s.save();
            }
            return s;
        }
        let migrated = Self::from_gsettings().unwrap_or_default();
        migrated.save();
        migrated
    }

    pub fn save(&self) {
        let p = path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = toml::to_string_pretty(self) {
            if let Err(e) = std::fs::write(&p, text) {
                log::warn!("Could not write settings: {e}");
            }
        }
    }

    fn from_gsettings() -> Option<Self> {
        let get = |key: &str| -> Option<String> {
            let out = std::process::Command::new("gsettings")
                .args(["get", "net.openvpn.openvpn3_indicator", key])
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Some(s.trim_matches('\'').to_string())
        };
        Some(Settings {
            startup: get("startup-action")?,
            most_recent_config: get("most-recent-configuration-id").unwrap_or_default(),
            wireguard: Default::default(),
            app: Default::default(),
        })
    }
}
