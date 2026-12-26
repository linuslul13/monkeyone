//! Shared data model between the backend (D-Bus worker) and the UI / tray.

use crate::diagnosis::Link;
use crate::lang::tr;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

pub const APP_ID: &str = "monkeyone";
pub const APP_NAME: &str = "MonkeyOne";
/// Name of the app itself in the log, next to the profile names.
pub const LOG_SOURCE: &str = "App";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Secret-storage attribute kept identical to the Python openvpn3-indicator,
/// so passwords saved there keep working.
pub const SECRET_APPLICATION: &str = "openvpn3-indicator";
pub const SECRET_DESCRIPTION: &str = "OpenVPN3 Indicator";
/// System tag applied to imported profiles (same as the Python indicator).
pub const SYSTEM_TAG: &str = "openvpn3-indicator";

/// What runs the connections, for texts in the UI.
pub const OPENVPN_SERVICE: &str = "OpenVPN3";
pub const WIREGUARD_SERVICE: &str = "NetworkManager";

// --- OpenVPN3 status codes (openvpn3/constants.py) --------------------------

pub mod major {
    pub const CONNECTION: u32 = 2;
    pub const SESSION: u32 = 3;
}

pub mod minor {
    pub const UNSET: u32 = 0;
    pub const CFG_ERROR: u32 = 1;
    pub const CFG_OK: u32 = 2;
    pub const CFG_INLINE_MISSING: u32 = 3;
    pub const CFG_REQUIRE_USER: u32 = 4;
    pub const CONN_INIT: u32 = 5;
    pub const CONN_CONNECTING: u32 = 6;
    pub const CONN_CONNECTED: u32 = 7;
    pub const CONN_DISCONNECTING: u32 = 8;
    pub const CONN_DISCONNECTED: u32 = 9;
    pub const CONN_FAILED: u32 = 10;
    pub const CONN_AUTH_FAILED: u32 = 11;
    pub const CONN_RECONNECTING: u32 = 12;
    pub const CONN_PAUSING: u32 = 13;
    pub const CONN_PAUSED: u32 = 14;
    pub const CONN_RESUMING: u32 = 15;
    pub const CONN_DONE: u32 = 16;
    pub const SESS_NEW: u32 = 17;
    pub const SESS_BACKEND_COMPLETED: u32 = 18;
    pub const SESS_REMOVED: u32 = 19;
    pub const SESS_AUTH_USERPASS: u32 = 20;
    pub const SESS_AUTH_CHALLENGE: u32 = 21;
    pub const SESS_AUTH_URL: u32 = 22;
    pub const PKCS11_SIGN: u32 = 23;
    pub const PKCS11_VERIFY: u32 = 26;
    pub const PROC_STARTED: u32 = 27;
    pub const PROC_STOPPED: u32 = 28;
    pub const PROC_KILLED: u32 = 29;
}

pub mod attention {
    pub const CREDENTIALS: u32 = 1;
    pub const GROUP_UNSET: u32 = 0;
    pub const GROUP_USER_PASSWORD: u32 = 1;
    pub const GROUP_HTTP_PROXY_CREDS: u32 = 2;
    pub const GROUP_PK_PASSPHRASE: u32 = 3;
}

/// Coarse state used for colours, icons and labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    Idle,
    Busy,
    Auth,
    Connected,
    Paused,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    pub major: u32,
    pub minor: u32,
    pub message: String,
}

impl Status {
    pub fn phase(&self) -> Phase {
        use minor::*;
        match self.minor {
            CONN_CONNECTED => Phase::Connected,
            CONN_PAUSED => Phase::Paused,
            CFG_REQUIRE_USER | SESS_AUTH_USERPASS | SESS_AUTH_CHALLENGE | SESS_AUTH_URL => {
                Phase::Auth
            }
            CFG_ERROR | CFG_INLINE_MISSING | CONN_FAILED | CONN_AUTH_FAILED | PROC_STOPPED
            | PROC_KILLED => Phase::Error,
            UNSET | CONN_DISCONNECTED | CONN_DONE | SESS_REMOVED => Phase::Idle,
            x if (PKCS11_SIGN..=PKCS11_VERIFY).contains(&x) => Phase::Auth,
            _ => Phase::Busy,
        }
    }

    pub fn label(&self) -> &'static str {
        use minor::*;
        match self.minor {
            UNSET => tr("Unbekannt", "Unknown"),
            CFG_ERROR | CFG_INLINE_MISSING => tr("Konfigurationsfehler", "Configuration error"),
            CFG_OK | CONN_INIT | CONN_CONNECTING | CONN_RESUMING | SESS_NEW
            | SESS_BACKEND_COMPLETED => tr("Verbinden …", "Connecting …"),
            CONN_RECONNECTING => tr("Erneut verbinden …", "Reconnecting …"),
            CFG_REQUIRE_USER | SESS_AUTH_USERPASS | SESS_AUTH_CHALLENGE => tr("Anmeldung erforderlich", "Sign-in needed"),
            SESS_AUTH_URL => tr("Anmeldung im Browser …", "Sign in in your browser …"),
            CONN_CONNECTED => tr("Verbunden", "Connected"),
            CONN_DISCONNECTING => tr("Trennen …", "Disconnecting …"),
            CONN_DISCONNECTED | CONN_DONE | SESS_REMOVED => tr("Getrennt", "Disconnected"),
            CONN_FAILED => tr("Verbindung fehlgeschlagen", "Connection failed"),
            CONN_AUTH_FAILED => tr("Anmeldung fehlgeschlagen", "Sign-in failed"),
            CONN_PAUSING => tr("Pausieren …", "Pausing …"),
            CONN_PAUSED => tr("Pausiert", "Paused"),
            PROC_STARTED => tr("Gestartet", "Started"),
            PROC_STOPPED => tr("Prozess beendet", "Process stopped"),
            PROC_KILLED => tr("Prozess abgebrochen", "Process killed"),
            x if (PKCS11_SIGN..=PKCS11_VERIFY).contains(&x) => tr("Smartcard-Anmeldung", "Smart card sign-in"),
            _ => tr("Unbekannt", "Unknown"),
        }
    }
}

/// Which VPN stack a profile belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Kind {
    #[default]
    OpenVpn,
    WireGuard,
}

/// Config ids of WireGuard profiles: `wireguard:<NetworkManager UUID>`
/// (stable across reboots, unlike NetworkManager's D-Bus object paths).
pub const WG_CONFIG_PREFIX: &str = "wireguard:";

impl Kind {
    pub fn of_config(path: &str) -> Self {
        if path.starts_with(WG_CONFIG_PREFIX) {
            Kind::WireGuard
        } else {
            Kind::OpenVpn
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::OpenVpn => "OpenVPN",
            Kind::WireGuard => "WireGuard",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigInfo {
    pub kind: Kind,
    pub path: String,
    pub name: String,
    pub last_used: u64,
    pub imported: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub kind: Kind,
    pub path: String,
    pub config_path: String,
    pub name: String,
    pub status: Status,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub packets_in: i64,
    pub packets_out: i64,
    pub link: Link,
    /// Unix timestamp the session was created.
    pub created: u64,
    /// Unix timestamp (local clock) when we first saw it connected.
    pub connected_since: Option<u64>,
    pub device: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    pub configs: Vec<ConfigInfo>,
    pub sessions: Vec<SessionInfo>,
    /// Profile path → why its last connection failed.
    pub failures: BTreeMap<String, String>,
    pub startup: String,
    pub backend_ok: bool,
    pub backend_version: String,
    /// NetworkManager reachable (needed for WireGuard).
    pub nm_ok: bool,
    pub nm_version: String,
    pub wireguard: crate::settings::WireGuardSettings,
    pub app: crate::settings::AppSettings,
    pub update: Update,
}

impl Snapshot {
    pub fn session_for_config(&self, config_path: &str) -> Option<&SessionInfo> {
        self.sessions.iter().find(|s| s.config_path == config_path)
    }

    /// The "headline" phase of the whole app (for the tray icon).
    pub fn overall_phase(&self) -> Phase {
        let phases: Vec<Phase> = self.sessions.iter().map(|s| s.status.phase()).collect();
        for p in [Phase::Error, Phase::Auth, Phase::Busy, Phase::Connected, Phase::Paused] {
            if phases.contains(&p) {
                return p;
            }
        }
        Phase::Idle
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialField {
    pub label: String,
    pub masked: bool,
    pub can_store: bool,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialRequest {
    pub session_path: String,
    pub config_name: String,
    pub fields: Vec<CredentialField>,
    pub remember: bool,
    pub retry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// openvpn3-linux LogCategory → level.
    pub fn from_openvpn(category: u32) -> Self {
        match category {
            1..=3 => LogLevel::Debug,
            5 => LogLevel::Warn,
            6.. => LogLevel::Error,
            _ => LogLevel::Info,
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub ts: i64,
    pub source: String,
    pub level: LogLevel,
    pub text: String,
}

/// Where the app stands with updates.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Update {
    /// Not looked yet.
    #[default]
    Unknown,
    Checking,
    Current,
    Failed(String),
    /// Newer release without a package for this system.
    Manual { version: String, page: String },
    Downloading { version: String, percent: u8 },
    Ready { version: String, page: String, file: PathBuf, sha256: String },
    Installing { version: String },
}

impl Update {
    /// Version to announce, once the user can do something about it.
    pub fn offer(&self) -> Option<&str> {
        match self {
            Update::Manual { version, .. } | Update::Ready { version, .. } => Some(version),
            _ => None,
        }
    }
}

/// Backend → UI.
#[derive(Debug, Clone)]
pub enum UiEvent {
    Snapshot(Arc<Snapshot>),
    Credentials(CredentialRequest),
    CredentialsClosed(String),
    ImportPicked(PathBuf),
    Alert { title: String, message: String },
    Dark(bool),
    Log(LogEntry),
    Show,
    Quit,
}

/// UI / tray → backend.
#[derive(Debug, Clone)]
pub enum Command {
    Connect(String),
    Disconnect(String),
    Pause(String),
    Resume(String),
    Restart(String),
    RemoveConfig(String),
    PickImportFile,
    Import { name: String, path: PathBuf },
    ProvideCredentials {
        session_path: String,
        values: Vec<(String, String)>,
        remember: bool,
    },
    CancelCredentials(String),
    SetStartup(String),
    SetWireGuard(crate::settings::WireGuardSettings),
    SetApp(crate::settings::AppSettings),
    CheckForUpdate,
    InstallUpdate,
    OpenReleasePage,
    OpenUrl(&'static str),
    ForgetSecrets(String),
    OpenLogFile,
}

pub fn fmt_bytes(b: i64) -> String {
    let b = b.max(0) as f64;
    let (v, unit) = if b >= 1e9 {
        (b / 1e9, "GB")
    } else if b >= 1e6 {
        (b / 1e6, "MB")
    } else if b >= 1e3 {
        (b / 1e3, "KB")
    } else {
        return format!("{} B", b as u64);
    };
    let s = if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    if crate::lang::german() { format!("{} {unit}", s.replace('.', ",")) } else { format!("{s} {unit}") }
}

/// Made-up profiles for `MONKEY_DEMO` (screenshots, design checks).
#[cfg(debug_assertions)]
pub fn demo_snapshot() -> Snapshot {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let cfg = |i: u64, name: &str, used: u64| ConfigInfo {
        kind: if i == 5 { Kind::WireGuard } else { Kind::OpenVpn },
        path: if i == 5 { format!("{WG_CONFIG_PREFIX}demo{i}") } else { format!("/net/openvpn/v3/configuration/demo{i}") },
        name: name.into(),
        last_used: if used == 0 { 0 } else { t - used },
        imported: t - 86_400 * 30,
    };
    Snapshot {
        configs: vec![
            cfg(1, tr("Zentrale", "Head office"), 3_600),
            cfg(2, tr("Büro Berlin", "Berlin office"), 86_400 * 2),
            cfg(3, "Homelab", 86_400 * 9),
            cfg(4, tr("Kunde Nord", "Northern client"), 0),
            cfg(5, "Homeserver", 86_400 * 4),
        ],
        sessions: vec![],
        failures: Default::default(),
        startup: String::new(),
        backend_ok: true,
        backend_version: "v27.1".into(),
        nm_ok: true,
        nm_version: "1.56.1".into(),
        wireguard: Default::default(),
        app: Default::default(),
        update: Update::Current,
    }
}
