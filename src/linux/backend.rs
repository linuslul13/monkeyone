//! The backend worker: talks to OpenVPN3 over the system bus, owns the tray
//! icon, secret storage, notifications and settings. Runs on its own tokio
//! runtime; the UI talks to it through `bridge`.
//!
//! The order of steps when an OpenVPN session changes its status (`on_status`,
//! `request_credentials`) follows openvpn3-indicator, Copyright (C) 2024 Grzegorz
//! Gutowski, AGPL-3.0-or-later, https://github.com/OpenVPN/openvpn3-indicator.
//! It was written anew in Rust and extended.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use ksni::TrayMethods;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use zbus::{Connection, MatchRule, MessageStream};

use super::networkmanager::{self, ac_state};
use super::openvpn::{self, *};
use super::tray::Tray;
use super::{secrets, theme_watch, updates};
use crate::diagnosis::{self, Link, Problem};
use crate::trf;
use crate::lang::tr;
use crate::model::*;
use crate::settings::Settings;
use crate::wireguard;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

struct Slot {
    qtype: u32,
    qgroup: u32,
    qid: u32,
    label: String,
    masked: bool,
    can_store: bool,
}

struct Backend {
    sys: Connection,
    ui: UnboundedSender<UiEvent>,
    tray: Option<ksni::Handle<Tray>>,
    settings: Settings,
    version: String,
    manager_version: u32,

    configs: Vec<ConfigInfo>,
    sessions: Vec<SessionInfo>,
    last_status: HashMap<String, Status>,
    /// Sessions whose messages OpenVPN sends to us.
    forwarded: HashSet<String>,
    /// A polled status that no signal has announced (yet).
    unannounced: HashMap<String, (Status, Instant)>,
    /// Session path → profile name and path. Kept after the end, for late messages.
    known: HashMap<String, (String, String)>,
    links: HashMap<String, Link>,
    /// First error message of a session.
    errors: HashMap<String, String>,
    /// Profile path → why its last connection failed.
    failures: BTreeMap<String, String>,
    /// Packet counters (in, out) as last written to the log.
    counted: HashMap<String, (i64, i64)>,
    connected_since: HashMap<String, u64>,
    readied: HashSet<String>,
    failed_auth: HashSet<String>,
    pending_credentials: HashSet<String>,
    opened_urls: HashSet<String>,
    notification_ids: HashMap<String, u32>,
    first_refresh: bool,
    logger: crate::applog::Logger,
    last_snapshot: Arc<Snapshot>,

    // WireGuard (NetworkManager)
    nm_version: String,
    /// NetworkManager connection UUIDs whose profile MonkeyOne lists.
    wg_profiles: Vec<networkmanager::WgProfile>,
    /// Active-connection paths we know (to filter StateChanged signals).
    wg_known_active: HashMap<String, String>,
    /// Failure text for an active connection that is going away.
    wg_failure: HashMap<String, String>,
    /// Profile paths to connect again once their old session is gone.
    reconnect: HashSet<String>,

    update: Update,
    package: updates::Package,
    /// Version we already showed a notification for.
    update_announced: String,
    /// The search was started by hand.
    update_asked: bool,
    update_tx: UnboundedSender<UpdateEvent>,
}

/// From the update worker threads.
enum UpdateEvent {
    State(Update),
    /// Back to `state`, with a message for the user.
    Problem { state: Update, message: String },
    Installed,
}

/// Seconds between two looks at GitHub.
const UPDATE_INTERVAL: u32 = 6 * 60 * 60;

pub async fn run(files: Vec<PathBuf>, autoconnect: bool, mut cmd_rx: UnboundedReceiver<Command>, ui: UnboundedSender<UiEvent>) {
    tokio::spawn(theme_watch::run(ui.clone()));

    let tray = Tray {
        snapshot: Arc::new(Snapshot::default()),
        cmd: crate::bridge::command_sender(),
        ui: ui.clone(),
    };
    let tray = match tray.spawn().await {
        Ok(h) => Some(h),
        Err(e) => {
            log::error!("Tray icon unavailable: {e}");
            None
        }
    };

    let sys = loop {
        match Connection::system().await {
            Ok(c) => break c,
            Err(e) => {
                log::error!("System bus unavailable: {e}");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    };

    let (update_tx, mut update_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut b = Backend {
        sys,
        ui: ui.clone(),
        tray,
        settings: Settings::load(),
        version: String::new(),
        manager_version: 0,
        configs: vec![],
        sessions: vec![],
        last_status: HashMap::new(),
        forwarded: HashSet::new(),
        unannounced: HashMap::new(),
        known: HashMap::new(),
        links: HashMap::new(),
        errors: HashMap::new(),
        failures: BTreeMap::new(),
        counted: HashMap::new(),
        connected_since: HashMap::new(),
        readied: HashSet::new(),
        failed_auth: HashSet::new(),
        pending_credentials: HashSet::new(),
        opened_urls: HashSet::new(),
        notification_ids: HashMap::new(),
        first_refresh: true,
        logger: crate::applog::Logger::new(ui.clone()),
        last_snapshot: Arc::new(Snapshot::default()),
        nm_version: String::new(),
        wg_profiles: vec![],
        wg_known_active: HashMap::new(),
        wg_failure: HashMap::new(),
        reconnect: HashSet::new(),
        update: Update::Unknown,
        package: tokio::task::spawn_blocking(updates::Package::detect).await.unwrap_or(updates::Package::Other),
        update_announced: String::new(),
        update_asked: false,
        update_tx,
    };

    b.detect_version().await;

    let mut sm_events = signal_stream(&b.sys, "net.openvpn.v3.sessions", "SessionManagerEvent").await;
    let mut vpn_events = vpn_messages(&b.sys).await;
    let mut nm_conn_events = signal_stream(&b.sys, "org.freedesktop.NetworkManager.Settings", "").await;
    let mut nm_ac_events = signal_stream(&b.sys, networkmanager::AC_IFACE, "StateChanged").await;
    b.app_log(
        LogLevel::Info,
        &trf!("{APP_NAME} {APP_VERSION} gestartet · OpenVPN3 {} · NetworkManager {}", "{APP_NAME} {APP_VERSION} started · OpenVPN3 {} · NetworkManager {}"; if b.version.is_empty() { tr("nicht erreichbar", "not available") } else { &b.version },
            if b.nm_version.is_empty() { tr("nicht erreichbar", "not available") } else { &b.nm_version }),
    );

    b.refresh(true).await;
    if autoconnect {
        b.run_startup_action().await;
    }
    for f in files {
        let _ = ui.send(UiEvent::ImportPicked(f));
        let _ = ui.send(UiEvent::Show);
    }

    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut ticks: u32 = 0;
    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => match cmd {
                Some(cmd) => b.handle(cmd).await,
                None => break,
            },
            Some(_) = next(&mut sm_events) => {
                b.refresh(true).await;
            }
            Some(msg) = vpn_events.recv() => {
                match msg.header().member().map(|m| m.as_str()) {
                    Some("StatusChange") => b.on_status_signal(msg).await,
                    Some("Log") => b.on_log_signal(msg),
                    _ => {}
                }
            }
            Some(msg) = next(&mut nm_conn_events) => {
                // NewConnection / ConnectionRemoved (Settings), Updated (Settings.Connection)
                if matches!(msg.header().member().map(|m| m.as_str()), Some("NewConnection" | "ConnectionRemoved")) {
                    b.refresh(true).await;
                }
            }
            Some(msg) = next(&mut nm_ac_events) => {
                b.on_wg_state_signal(msg).await;
            }
            Some(ev) = update_rx.recv() => b.on_update(ev).await,
            _ = tick.tick() => {
                ticks = ticks.wrapping_add(1);
                // Shortly after the start, when the network is up, then every few hours.
                if b.settings.app.auto_update && ticks % UPDATE_INTERVAL == 15 {
                    b.check_for_update();
                }
                b.refresh(ticks % 30 == 0).await;
                b.log_traffic(ticks);
            }
        }
    }
}

async fn signal_stream(sys: &Connection, iface: &str, member: &str) -> Option<MessageStream> {
    let mut rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(iface.to_owned())
        .ok()?;
    if !member.is_empty() {
        rule = rule.member(member.to_owned()).ok()?;
    }
    let rule = rule.build();
    match MessageStream::for_match_rule(rule, sys, Some(64)).await {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("Could not subscribe to {iface}.{member}: {e}");
            None
        }
    }
}

/// `StatusChange` and `Log` of OpenVPN in one stream, so they stay in order. OpenVPN
/// sends many messages at once; a full queue would hold up every other D-Bus reply.
async fn vpn_messages(sys: &Connection) -> UnboundedReceiver<zbus::Message> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut events = signal_stream(sys, "net.openvpn.v3.backends", "").await;
    tokio::spawn(async move {
        while let Some(msg) = next(&mut events).await {
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    rx
}

async fn next(s: &mut Option<MessageStream>) -> Option<zbus::Message> {
    match s {
        Some(s) => s.next().await.and_then(|m| m.ok()),
        None => futures::future::pending().await,
    }
}

impl Backend {
    // --- state refresh ---------------------------------------------------------

    async fn detect_version(&mut self) {
        // Ping wakes the (D-Bus activated) services.
        for _ in 0..10 {
            if let Ok(p) = openvpn::get_all(&self.sys, CFG_SERVICE, CFG_PATH, CFG_SERVICE).await {
                self.version = openvpn::prop_str(&p, "version").unwrap_or_default();
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let v = self.version.trim_start_matches('v');
        self.manager_version = if self.version.starts_with("git:") {
            9999
        } else {
            v.split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(9999)
        };
        log::info!("OpenVPN3 backend {} ({})", self.version, self.manager_version);
        self.nm_version = networkmanager::version(&self.sys).await.unwrap_or_default();
        log::info!("NetworkManager {}", self.nm_version);
    }

    async fn refresh(&mut self, full: bool) {
        if full || self.configs.is_empty() {
            self.refresh_configs().await;
        }
        self.refresh_sessions().await;
        self.first_refresh = false;
        self.publish();
    }

    async fn refresh_configs(&mut self) {
        let ovpn = self.fetch_openvpn_configs().await;
        let wg = self.fetch_wireguard_configs().await;
        let keep = |kind: Kind, configs: &[ConfigInfo]| -> Vec<ConfigInfo> {
            configs.iter().filter(|c| c.kind == kind).cloned().collect()
        };
        let mut configs = ovpn.unwrap_or_else(|| keep(Kind::OpenVpn, &self.configs));
        configs.extend(wg.unwrap_or_else(|| keep(Kind::WireGuard, &self.configs)));
        configs.sort_by_key(|c| c.name.to_lowercase());
        self.configs = configs;
    }

    async fn fetch_wireguard_configs(&mut self) -> Option<Vec<ConfigInfo>> {
        let opts = &self.settings.wireguard;
        if !opts.enabled {
            self.wg_profiles.clear();
            return Some(vec![]);
        }
        let profiles = match networkmanager::profiles(&self.sys).await {
            Ok(p) => p,
            Err(e) => {
                log::debug!("NetworkManager connections: {e}");
                return None;
            }
        };
        let show_foreign = opts.show_foreign;
        self.wg_profiles = profiles.into_iter().filter(|p| show_foreign || p.ours).collect();
        Some(
            self.wg_profiles
                .iter()
                .map(|p| ConfigInfo {
                    kind: Kind::WireGuard,
                    path: format!("{WG_CONFIG_PREFIX}{}", p.uuid),
                    name: p.name.clone(),
                    last_used: p.last_used,
                    imported: p.imported,
                })
                .collect(),
        )
    }

    async fn fetch_openvpn_configs(&mut self) -> Option<Vec<ConfigInfo>> {
        let mgr = openvpn::config_manager(&self.sys).await.ok()?;
        let paths = match mgr.fetch_available_configs().await {
            Ok(p) => p,
            Err(e) => {
                log::warn!("Fetching configurations failed: {e}");
                return None;
            }
        };
        let sys = &self.sys;
        let infos = futures::future::join_all(paths.iter().map(|p| async move {
            let path = p.to_string();
            let props = openvpn::get_all(sys, CFG_SERVICE, &path, CFG_SERVICE).await.ok()?;
            Some(ConfigInfo {
                kind: Kind::OpenVpn,
                name: openvpn::prop_str(&props, "name").unwrap_or_else(|| tr("Unbenannt", "Unnamed").into()),
                last_used: openvpn::prop_u64(&props, "last_used_timestamp").unwrap_or(0),
                imported: openvpn::prop_u64(&props, "import_timestamp").unwrap_or(0),
                path,
            })
        }))
        .await;
        Some(infos.into_iter().flatten().collect())
    }

    async fn refresh_sessions(&mut self) {
        let keep = |kind: Kind, sessions: &[SessionInfo]| -> Vec<SessionInfo> {
            sessions.iter().filter(|s| s.kind == kind).cloned().collect()
        };
        let mut sessions = match self.fetch_openvpn_sessions().await {
            Some(s) => s,
            None => keep(Kind::OpenVpn, &self.sessions),
        };
        match self.fetch_wireguard_sessions().await {
            Some(s) => sessions.extend(s),
            None => sessions.extend(keep(Kind::WireGuard, &self.sessions)),
        }
        self.apply_sessions(sessions).await;

        // Connect again once the old session is gone.
        let ready: Vec<String> = self
            .reconnect
            .iter()
            .filter(|c| !self.sessions.iter().any(|s| &s.config_path == *c))
            .cloned()
            .collect();
        for c in ready {
            self.reconnect.remove(&c);
            self.connect(&c).await;
        }
    }

    async fn fetch_wireguard_sessions(&mut self) -> Option<Vec<SessionInfo>> {
        if !self.settings.wireguard.enabled {
            return Some(vec![]);
        }
        let active = match networkmanager::active(&self.sys).await {
            Ok(a) => a,
            Err(e) => {
                log::debug!("NetworkManager active connections: {e}");
                return None;
            }
        };
        let mut out = Vec::new();
        for a in active {
            let config_path = format!("{WG_CONFIG_PREFIX}{}", a.uuid);
            if !self.configs.iter().any(|c| c.path == config_path) {
                continue; // foreign connection hidden by settings
            }
            self.wg_known_active.insert(a.path.clone(), config_path.clone());
            let traffic = networkmanager::traffic(&a.interface);
            let minor = match a.state {
                ac_state::ACTIVATING => minor::CONN_CONNECTING,
                ac_state::ACTIVATED => minor::CONN_CONNECTED,
                ac_state::DEACTIVATING => minor::CONN_DISCONNECTING,
                ac_state::DEACTIVATED => minor::CONN_DISCONNECTED,
                _ => minor::UNSET,
            };
            let created = self
                .sessions
                .iter()
                .find(|s| s.path == a.path)
                .map(|s| s.created)
                .unwrap_or_else(now);
            out.push(SessionInfo {
                kind: Kind::WireGuard,
                config_path,
                name: a.name,
                status: Status { major: major::CONNECTION, minor, message: String::new() },
                bytes_in: traffic.bytes_in,
                bytes_out: traffic.bytes_out,
                packets_in: traffic.packets_in,
                packets_out: traffic.packets_out,
                link: Link::default(),
                created,
                connected_since: None,
                device: a.interface,
                path: a.path,
            });
        }
        Some(out)
    }

    async fn fetch_openvpn_sessions(&mut self) -> Option<Vec<SessionInfo>> {
        let mgr = openvpn::session_manager(&self.sys).await.ok()?;
        let paths = match mgr.fetch_available_sessions().await {
            Ok(p) => p,
            Err(e) => {
                log::debug!("Fetching sessions failed: {e}");
                return None;
            }
        };
        let mut sessions = Vec::new();
        for p in paths {
            let path = p.to_string();
            self.forward_messages(&path).await;
            let Ok(props) = openvpn::get_all(&self.sys, SESS_SERVICE, &path, SESS_SERVICE).await else {
                continue;
            };
            let config_path = openvpn::prop_str(&props, "config_path").unwrap_or_default();
            let name = openvpn::prop_str(&props, "config_name")
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    self.configs.iter().find(|c| c.path == config_path).map(|c| c.name.clone())
                })
                .unwrap_or_else(|| tr("Unbekannt", "Unknown").into());
            let status = openvpn::prop_status(&props)
                .map(|(major, minor, message)| Status { major, minor, message })
                .unwrap_or_default();
            let stats = openvpn::prop_stats(&props);

            sessions.push(SessionInfo {
                kind: Kind::OpenVpn,
                config_path,
                name,
                bytes_in: *stats.get("BYTES_IN").unwrap_or(&0),
                bytes_out: *stats.get("BYTES_OUT").unwrap_or(&0),
                packets_in: *stats.get("PACKETS_IN").unwrap_or(&0),
                packets_out: *stats.get("PACKETS_OUT").unwrap_or(&0),
                link: Link::default(),
                created: openvpn::prop_u64(&props, "session_created").unwrap_or(0),
                device: openvpn::prop_str(&props, "device_name").unwrap_or_default(),
                connected_since: None,
                status,
                path,
            });
        }
        Some(sessions)
    }

    /// Ask OpenVPN to send the messages of a session here. Works once the session has
    /// its own process, so this is tried again until then.
    async fn forward_messages(&mut self, path: &str) {
        if self.forwarded.contains(path) {
            return;
        }
        if let Ok(s) = openvpn::session(&self.sys, path).await {
            match s.log_forward(true).await {
                Ok(()) => {
                    self.forwarded.insert(path.to_string());
                }
                Err(e) => log::debug!("{path}: no messages yet: {e}"),
            }
        }
    }

    /// Signals tell every change in order. A polled status may be ahead of signals that
    /// still wait to be read, so it only counts once it has stood for a moment.
    fn settled(&mut self, s: &SessionInfo) -> Status {
        let last = match self.last_status.get(&s.path) {
            Some(last) if s.kind == Kind::OpenVpn && self.forwarded.contains(&s.path) => last.clone(),
            _ => return s.status.clone(),
        };
        if last == s.status {
            self.unannounced.remove(&s.path);
            return last;
        }
        match self.unannounced.get(&s.path) {
            Some((status, since)) if *status == s.status => {
                if since.elapsed() < Duration::from_millis(900) {
                    return last;
                }
                self.unannounced.remove(&s.path);
                s.status.clone()
            }
            _ => {
                self.unannounced.insert(s.path.clone(), (s.status.clone(), Instant::now()));
                last
            }
        }
    }

    async fn apply_sessions(&mut self, mut sessions: Vec<SessionInfo>) {
        for s in &mut sessions {
            s.status = self.settled(s);
            self.known.insert(s.path.clone(), (s.name.clone(), s.config_path.clone()));
        }
        // Sessions that went away.
        let alive: HashSet<String> = sessions.iter().map(|s| s.path.clone()).collect();
        let gone: Vec<SessionInfo> = self
            .sessions
            .iter()
            .filter(|s| !alive.contains(&s.path))
            .cloned()
            .collect();
        for s in gone {
            self.last_status.remove(&s.path);
            self.forwarded.remove(&s.path);
            self.unannounced.remove(&s.path);
            self.links.remove(&s.path);
            self.errors.remove(&s.path);
            self.counted.remove(&s.path);
            self.connected_since.remove(&s.path);
            self.readied.remove(&s.path);
            if self.pending_credentials.remove(&s.path) {
                let _ = self.ui.send(UiEvent::CredentialsClosed(s.path.clone()));
            }
            self.wg_known_active.remove(&s.path);
            if let Some(why) = self.wg_failure.remove(&s.path) {
                self.session_log(&s.name, LogLevel::Error, &trf!("Verbindung fehlgeschlagen: {why}", "Connection failed: {why}"));
                self.failures.insert(s.config_path.clone(), why.clone());
                self.notify(&s.path, &s.name, &trf!("Verbindung fehlgeschlagen – {why}", "Connection failed: {why}"), Phase::Error).await;
                continue;
            }
            self.session_log(&s.name, LogLevel::Info, tr("Sitzung beendet", "Session closed"));
            if s.status.phase() != Phase::Error {
                self.notify(&s.path, &s.name, tr("Getrennt", "Disconnected"), Phase::Idle).await;
            }
        }

        let first = self.first_refresh;
        self.sessions = sessions;
        let changed: Vec<(String, Status)> = self
            .sessions
            .iter()
            .filter(|s| self.last_status.get(&s.path) != Some(&s.status))
            .map(|s| (s.path.clone(), s.status.clone()))
            .collect();
        for (path, status) in changed {
            self.on_status(&path, status, !first).await;
        }
        self.check_wireguard();
        self.complete_sessions();
    }

    /// What the services themselves don't tell about a session.
    fn complete_sessions(&mut self) {
        for s in &mut self.sessions {
            s.connected_since = self.connected_since.get(&s.path).copied();
            s.link = self.links.get(&s.path).cloned().unwrap_or_default();
        }
    }

    /// NetworkManager calls WireGuard connected as soon as the interface is up, whether
    /// the other side answers or not. The counters know.
    fn check_wireguard(&mut self) {
        let mut found = vec![];
        for s in self.sessions.iter().filter(|s| s.kind == Kind::WireGuard) {
            let up_for = self.connected_since.get(&s.path).map_or(0, |t| now().saturating_sub(*t));
            let silent = s.packets_in == 0 && s.packets_out > 0 && up_for >= 10;
            let link = self.links.entry(s.path.clone()).or_default();
            if link.server.is_empty() {
                let uuid = s.config_path.trim_start_matches(WG_CONFIG_PREFIX);
                link.server = self.wg_profiles.iter().find(|p| p.uuid == uuid).map(|p| p.endpoint.clone()).unwrap_or_default();
            }
            if silent && link.problem.is_none() {
                link.problem = Some(Problem::NoHandshake);
                found.push((s.name.clone(), LogLevel::Warn, Problem::NoHandshake.text()));
            } else if s.packets_in > 0 && link.problem.take().is_some() {
                found.push((s.name.clone(), LogLevel::Info, tr("Der WireGuard-Server antwortet", "The WireGuard server answers").to_string()));
            }
        }
        for (name, level, text) in found {
            self.session_log(&name, level, &text);
        }
    }

    /// Packet counters for the log: often while connecting, now and then afterwards.
    fn log_traffic(&mut self, ticks: u32) {
        for s in &self.sessions {
            let every = match s.status.phase() {
                Phase::Busy => 5,
                Phase::Connected => 30,
                _ => continue,
            };
            let now = (s.packets_in, s.packets_out);
            if ticks % every != 0 || now == self.counted.get(&s.path).copied().unwrap_or_default() {
                continue;
            }
            self.counted.insert(s.path.clone(), now);
            let (read, written) = (fmt_bytes(s.bytes_in), fmt_bytes(s.bytes_out));
            self.session_log(&s.name, LogLevel::Info, &trf!("Gelesen: {} Pakete ({read}) · Geschrieben: {} Pakete ({written})", "Read: {} packets ({read}) · Written: {} packets ({written})"; s.packets_in, s.packets_out));
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            configs: self.configs.clone(),
            sessions: self.sessions.clone(),
            failures: self.failures.clone(),
            startup: self.settings.startup.clone(),
            backend_ok: !self.version.is_empty(),
            backend_version: self.version.clone(),
            nm_ok: !self.nm_version.is_empty(),
            nm_version: self.nm_version.clone(),
            wireguard: self.settings.wireguard.clone(),
            app: self.settings.app.clone(),
            update: self.update.clone(),
        }
    }

    fn publish(&mut self) {
        let snap = self.snapshot();
        if *self.last_snapshot == snap {
            return;
        }
        let snap = Arc::new(snap);
        let tray_changed = tray_view(&self.last_snapshot) != tray_view(&snap);
        self.last_snapshot = snap.clone();
        let _ = self.ui.send(UiEvent::Snapshot(snap.clone()));
        if tray_changed {
            if let Some(tray) = self.tray.clone() {
                tokio::spawn(async move {
                    tray.update(|t| t.snapshot = snap).await;
                });
            }
        }
    }

    // --- status handling -------------------------------------------------------

    async fn on_status_signal(&mut self, msg: zbus::Message) {
        let Some(path) = msg.header().path().map(|p| p.to_string()) else { return };
        let Ok((major, minor, message)) = msg.body().deserialize::<(u32, u32, String)>() else {
            return;
        };
        let status = Status { major, minor, message };
        if !self.sessions.iter().any(|s| s.path == path) {
            self.refresh(true).await;
        }
        self.unannounced.remove(&path);
        if self.last_status.get(&path) == Some(&status) {
            return;
        }
        if let Some(s) = self.sessions.iter_mut().find(|s| s.path == path) {
            s.status = status.clone();
        }
        self.on_status(&path, status, true).await;
        self.complete_sessions();
        self.publish();
    }

    /// `Connection.Active.StateChanged(state, reason)` from NetworkManager.
    async fn on_wg_state_signal(&mut self, msg: zbus::Message) {
        let Some(path) = msg.header().path().map(|p| p.to_string()) else { return };
        if !self.wg_known_active.contains_key(&path) {
            return; // ethernet, wifi, other VPNs …
        }
        let Ok((state, reason)) = msg.body().deserialize::<(u32, u32)>() else { return };
        log::info!("{path}: NetworkManager state {state}, reason {reason}");
        if state == ac_state::DEACTIVATED && !networkmanager::reason_is_normal(reason) {
            let why = networkmanager::reason_text(reason).to_string();
            if self.sessions.iter().any(|s| s.path == path) {
                // Reported when the session disappears (apply_sessions).
                self.wg_failure.insert(path, why);
            } else {
                // Failed before we ever saw it active.
                let cfg = self.wg_known_active.remove(&path).unwrap_or_default();
                let name = self.configs.iter().find(|c| c.path == cfg).map(|c| c.name.clone()).unwrap_or_else(|| "WireGuard".into());
                self.session_log(&name, LogLevel::Error, &trf!("Verbindung fehlgeschlagen: {why}", "Connection failed: {why}"));
                self.failures.insert(cfg, why.clone());
                self.notify(&path, &name, &trf!("Verbindung fehlgeschlagen – {why}", "Connection failed: {why}"), Phase::Error).await;
            }
        }
        self.refresh(false).await;
    }

    fn app_log(&self, level: LogLevel, text: &str) {
        self.logger.log(LOG_SOURCE, level, text);
    }

    fn session_log(&self, name: &str, level: LogLevel, text: &str) {
        self.logger.log(name, level, text);
    }

    fn session_name(&self, path: &str) -> String {
        self.sessions
            .iter()
            .find(|s| s.path == path)
            .map(|s| s.name.clone())
            .or_else(|| self.known.get(path).map(|(name, _)| name.clone()))
            .unwrap_or_else(|| "OpenVPN3".into())
    }

    fn on_log_signal(&mut self, msg: zbus::Message) {
        let path = msg.header().path().map(|p| p.to_string()).unwrap_or_default();
        let body = msg.body();
        let parsed = body
            .deserialize::<(u32, u32, String)>()
            .map(|(_group, cat, text)| (cat, text))
            .or_else(|_| {
                body.deserialize::<(u32, u32, String, String)>()
                    .map(|(_group, cat, _sid, text)| (cat, text))
            });
        if let Ok((cat, text)) = parsed {
            self.on_message(&path, LogLevel::from_openvpn(cat), &text);
        }
    }

    fn on_message(&mut self, path: &str, level: LogLevel, text: &str) {
        let name = self.session_name(path);
        let clean = diagnosis::redact(text);
        self.session_log(&name, level, &clean);
        if level == LogLevel::Error {
            // Comes after the end of the session when OpenVPN gave up without a reason.
            if let Some((_, config)) = self.known.get(path) {
                if let Some(why) = self.failures.get_mut(config).filter(|why| why.is_empty()) {
                    *why = clean.clone();
                }
            }
            self.errors.entry(path.to_string()).or_insert(clean);
        }
        if !self.sessions.iter().any(|s| s.path == path) {
            return self.publish();
        }
        let link = self.links.entry(path.to_string()).or_default();
        let before = link.clone();
        link.read(text);
        let after = link.clone();
        if after == before {
            return;
        }
        if after.problem != before.problem {
            if let Some(problem) = after.problem.filter(|p| !matches!(p, Problem::Other(_))) {
                self.session_log(&name, LogLevel::Warn, &problem.text());
            }
        }
        self.complete_sessions();
        self.publish();
    }

    /// Why a session failed, empty if OpenVPN hasn't said it.
    fn failure(&self, path: &str, status: &Status) -> String {
        let problem = self.links.get(path).and_then(|l| l.problem.as_ref());
        match problem {
            Some(p) if !matches!(p, Problem::Other(_)) => p.text(),
            _ => self
                .errors
                .get(path)
                .cloned()
                .or_else(|| problem.map(Problem::text))
                .unwrap_or_else(|| status.message.clone()),
        }
    }

    async fn on_status(&mut self, path: &str, status: Status, notify: bool) {
        log::info!("{path}: {} ({}/{}) {}", status.label(), status.major, status.minor, status.message);
        let previous = self.last_status.insert(path.to_string(), status.clone());
        let Some(info) = self.sessions.iter().find(|s| s.path == path).cloned() else { return };
        {
            let level = if status.phase() == Phase::Error { LogLevel::Error } else { LogLevel::Info };
            let mut line = format!("Status: {}", status.label());
            let internal = status.minor == minor::SESS_AUTH_URL || status.message.starts_with("config_path=");
            let message = if internal { "" } else { status.message.as_str() };
            if !message.is_empty() {
                line.push_str(&format!(" – {message}"));
            }
            if !message.is_empty() || previous.as_ref().map(Status::label) != Some(status.label()) {
                self.session_log(&info.name, level, &line);
            }
        }
        let config = info.config_path.clone();

        if status.phase() == Phase::Connected {
            self.connected_since.entry(path.to_string()).or_insert_with(now);
        } else if status.phase() != Phase::Paused {
            self.connected_since.remove(path);
        }

        match (status.major, status.minor) {
            (major::CONNECTION, minor::CFG_OK) => {
                if self.readied.insert(path.to_string()) {
                    self.forward_messages(path).await;
                    if let Ok(s) = openvpn::session(&self.sys, path).await {
                        let _ = s.ready().await;
                        if let Err(e) = s.connect().await {
                            log::warn!("Connect failed: {e}");
                        }
                    }
                }
            }
            (major::SESSION, minor::SESS_AUTH_URL) => {
                if !status.message.is_empty() && self.opened_urls.insert(status.message.clone()) {
                    // The address comes from the server: web pages only, no files or other programs.
                    if is_web_page(&status.message) {
                        open_url(&status.message);
                    } else {
                        log::warn!("Server asked for a sign-in page that is not a web address: {}", status.message);
                    }
                }
            }
            (major::CONNECTION, minor::CONN_AUTH_FAILED) => {
                self.disconnect(path).await;
                if !config.is_empty() {
                    self.failed_auth.insert(config.clone());
                    self.reconnect.insert(config.clone());
                }
            }
            (major::CONNECTION, minor::CONN_CONNECTED) => {
                self.failed_auth.remove(&config);
                self.failures.remove(&config);
                self.links.entry(path.to_string()).or_default().connected();
            }
            (major::CONNECTION, minor::CONN_FAILED) => {
                let why = self.failure(path, &status);
                self.failures.insert(config.clone(), why);
                self.disconnect(path).await;
            }
            (major::CONNECTION, minor::CFG_REQUIRE_USER) => {
                let force = self.failed_auth.contains(&config);
                self.request_credentials(&info, force).await;
            }
            _ => {}
        }

        let phase = status.phase();
        let prev_phase = previous.as_ref().map(|s| s.phase());
        if notify
            && prev_phase != Some(phase)
            && matches!(phase, Phase::Connected | Phase::Paused | Phase::Error)
        {
            let why = self.failures.get(&info.config_path).filter(|why| phase == Phase::Error && !why.is_empty());
            let body = why.cloned().unwrap_or_else(|| status.label().to_string());
            self.notify(path, &info.name, &body, phase).await;
        }
    }

    async fn fetch_slots(&self, path: &str) -> zbus::Result<Vec<Slot>> {
        let s = openvpn::session(&self.sys, path).await?;
        let mut out = Vec::new();
        for (qtype, qgroup) in s.user_input_queue_get_type_group().await? {
            if qtype != attention::CREDENTIALS {
                continue;
            }
            for qid in s.user_input_queue_check(qtype, qgroup).await? {
                let (_, _, _, _var, label, masked) = s.user_input_queue_fetch(qtype, qgroup, qid).await?;
                out.push(Slot {
                    qtype,
                    qgroup,
                    qid,
                    label,
                    masked,
                    can_store: matches!(
                        qgroup,
                        attention::GROUP_UNSET
                            | attention::GROUP_USER_PASSWORD
                            | attention::GROUP_HTTP_PROXY_CREDS
                            | attention::GROUP_PK_PASSPHRASE
                    ),
                });
            }
        }
        Ok(out)
    }

    async fn request_credentials(&mut self, info: &SessionInfo, force: bool) {
        let slots = match self.fetch_slots(&info.path).await {
            Ok(s) => s,
            Err(e) => {
                log::warn!("Fetching input slots failed: {e}");
                self.disconnect(&info.path).await;
                return;
            }
        };
        let stored = secrets::load(&info.config_path).await;
        let complete = slots.iter().all(|s| s.can_store && stored.contains_key(&s.label));
        if complete && !force && !slots.is_empty() {
            let values = slots
                .iter()
                .map(|s| (s.label.clone(), stored[&s.label].clone()))
                .collect();
            self.provide(&info.path, values).await;
            return;
        }
        let fields = slots
            .iter()
            .map(|s| CredentialField {
                label: s.label.clone(),
                masked: s.masked,
                can_store: s.can_store,
                value: if s.can_store { stored.get(&s.label).cloned().unwrap_or_default() } else { String::new() },
            })
            .collect();
        self.session_log(&info.name, LogLevel::Info, tr("Zugangsdaten werden abgefragt", "Asking for credentials"));
        self.pending_credentials.insert(info.path.clone());
        let _ = self.ui.send(UiEvent::Credentials(CredentialRequest {
            session_path: info.path.clone(),
            config_name: info.name.clone(),
            fields,
            remember: true,
            retry: force,
        }));
        let _ = self.ui.send(UiEvent::Show);
    }

    async fn provide(&mut self, path: &str, values: Vec<(String, String)>) {
        let result: zbus::Result<()> = async {
            let slots = self.fetch_slots(path).await?;
            let s = openvpn::session(&self.sys, path).await?;
            for slot in slots {
                let v = values
                    .iter()
                    .find(|(k, _)| *k == slot.label)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("");
                s.user_input_provide(slot.qtype, slot.qgroup, slot.qid, v).await?;
            }
            let _ = s.ready().await;
            s.connect().await?;
            Ok(())
        }
        .await;
        self.readied.insert(path.to_string());
        if let Err(e) = result {
            log::warn!("Providing credentials failed: {e}");
            let name = self.session_name(path);
            self.session_log(&name, LogLevel::Error, &trf!("Zugangsdaten übergeben fehlgeschlagen: {}", "Could not hand over the credentials: {}"; openvpn::clean_error(&e)));
            self.disconnect(path).await;
        }
    }

    // --- commands ----------------------------------------------------------------

    async fn handle(&mut self, cmd: Command) {
        log::debug!("Command {cmd:?}");
        match cmd {
            Command::Connect(cfg) => {
                let name = self.configs.iter().find(|c| c.path == cfg).map(|c| c.name.clone()).unwrap_or_default();
                self.session_log(&name, LogLevel::Info, tr("Verbindung wird aufgebaut", "Connecting"));
                self.connect(&cfg).await
            }
            Command::Disconnect(p) => {
                let name = self.session_name(&p);
                self.session_log(&name, LogLevel::Info, tr("Trennen angefordert", "Disconnect requested"));
                self.disconnect(&p).await
            }
            Command::OpenLogFile => open_url(&self.logger.path().to_string_lossy()),
            Command::Pause(p) if self.is_wg_session(&p) => {}
            Command::Resume(p) if self.is_wg_session(&p) => {}
            Command::Restart(p) if self.is_wg_session(&p) => {
                if let Some(cfg) = self.sessions.iter().find(|s| s.path == p).map(|s| s.config_path.clone()) {
                    let name = self.session_name(&p);
                    self.session_log(&name, LogLevel::Info, tr("Neu verbinden", "Reconnect"));
                    self.reconnect.insert(cfg);
                    self.disconnect(&p).await;
                }
            }
            Command::Pause(p) => {
                if let Ok(s) = openvpn::session(&self.sys, &p).await {
                    let _ = s.pause("User request").await;
                }
            }
            Command::Resume(p) => {
                if let Ok(s) = openvpn::session(&self.sys, &p).await {
                    let _ = s.resume().await;
                }
            }
            Command::Restart(p) => {
                if let Ok(s) = openvpn::session(&self.sys, &p).await {
                    let _ = s.restart().await;
                }
            }
            Command::RemoveConfig(cfg) if Kind::of_config(&cfg) == Kind::WireGuard => {
                let uuid = cfg.trim_start_matches(WG_CONFIG_PREFIX).to_string();
                let name = self.configs.iter().find(|c| c.path == cfg).map(|c| c.name.clone()).unwrap_or_default();
                match networkmanager::delete(&self.sys, &uuid).await {
                    Ok(()) => self.app_log(LogLevel::Info, &trf!("WireGuard-Profil „{name}“ entfernt", "WireGuard profile “{name}” removed")),
                    Err(e) => self.alert(tr("Entfernen fehlgeschlagen", "Could not remove the profile"), &openvpn::clean_error(&e)),
                }
                self.refresh(true).await;
            }
            Command::RemoveConfig(cfg) => {
                match openvpn::config(&self.sys, &cfg).await {
                    Ok(c) => {
                        if let Err(e) = c.remove().await {
                            self.alert(tr("Entfernen fehlgeschlagen", "Could not remove the profile"), &openvpn::clean_error(&e));
                        } else {
                            secrets::clear(&cfg, None).await;
                        }
                    }
                    Err(e) => self.alert(tr("Entfernen fehlgeschlagen", "Could not remove the profile"), &e.to_string()),
                }
                self.refresh(true).await;
            }
            Command::PickImportFile => {
                let ui = self.ui.clone();
                tokio::spawn(async move {
                    let picked = rfd::AsyncFileDialog::new()
                        .set_title(tr("VPN-Profil importieren", "Import VPN profile"))
                        .add_filter(tr("VPN-Profil (OpenVPN, WireGuard)", "VPN profile (OpenVPN, WireGuard)"), &["ovpn", "conf"])
                        .add_filter(tr("Alle Dateien", "All files"), &["*"])
                        .set_directory(dirs::download_dir().unwrap_or_default())
                        .pick_file()
                        .await;
                    if let Some(f) = picked {
                        let _ = ui.send(UiEvent::ImportPicked(f.path().to_path_buf()));
                        let _ = ui.send(UiEvent::Show);
                    }
                });
            }
            Command::Import { name, path } => self.import(&name, &path).await,
            Command::ProvideCredentials { session_path, values, remember } => {
                self.pending_credentials.remove(&session_path);
                let config = self
                    .sessions
                    .iter()
                    .find(|s| s.path == session_path)
                    .map(|s| s.config_path.clone());
                if let Some(config) = config {
                    let storable: Vec<(String, String)> = match self.fetch_slots(&session_path).await {
                        Ok(slots) => values
                            .iter()
                            .filter(|(k, v)| {
                                !v.is_empty() && slots.iter().any(|s| &s.label == k && s.can_store)
                            })
                            .cloned()
                            .collect(),
                        Err(_) => vec![],
                    };
                    if remember {
                        secrets::store(&config, &storable).await;
                    } else {
                        let keys: Vec<String> = values.iter().map(|(k, _)| k.clone()).collect();
                        secrets::clear(&config, Some(&keys)).await;
                    }
                }
                self.provide(&session_path, values).await;
            }
            Command::CancelCredentials(p) => {
                self.pending_credentials.remove(&p);
                let waiting = self
                    .sessions
                    .iter()
                    .any(|s| s.path == p && s.status.minor == minor::CFG_REQUIRE_USER);
                if waiting {
                    self.disconnect(&p).await;
                }
            }
            Command::SetStartup(s) => {
                self.settings.startup = s;
                self.settings.save();
                self.publish();
            }
            Command::SetWireGuard(w) => {
                self.settings.wireguard = w;
                self.settings.save();
                self.refresh(true).await;
            }
            Command::SetApp(a) => {
                let look = a.auto_update && !self.settings.app.auto_update;
                self.settings.app = a;
                self.settings.save();
                if look {
                    self.check_for_update();
                }
                self.publish();
            }
            Command::CheckForUpdate => {
                self.update_asked = true;
                self.check_for_update();
            }
            Command::InstallUpdate => self.install_update(),
            Command::OpenReleasePage => {
                if let Update::Manual { page, .. } | Update::Ready { page, .. } = &self.update {
                    open_url(page);
                }
            }
            Command::OpenUrl(url) => open_url(url),
            Command::ForgetSecrets(cfg) if Kind::of_config(&cfg) == Kind::WireGuard => {}
            Command::ForgetSecrets(cfg) => {
                secrets::clear(&cfg, None).await;
                let name = self.configs.iter().find(|c| c.path == cfg).map(|c| c.name.clone()).unwrap_or_default();
                self.notify(&cfg, &name, tr("Gespeicherte Passwörter gelöscht", "Saved passwords deleted"), Phase::Idle).await;
            }
        }
    }

    fn is_wg_session(&self, path: &str) -> bool {
        self.sessions.iter().any(|s| s.path == path && s.kind == Kind::WireGuard)
    }

    async fn connect(&mut self, config: &str) {
        if self.sessions.iter().any(|s| s.config_path == config) {
            return;
        }
        self.failures.remove(config);
        if Kind::of_config(config) == Kind::WireGuard {
            let uuid = config.trim_start_matches(WG_CONFIG_PREFIX);
            match networkmanager::activate(&self.sys, uuid).await {
                Ok(ac) => {
                    self.wg_known_active.insert(ac, config.to_string());
                    self.settings.most_recent_config = config.to_string();
                    self.settings.save();
                    // The next tick (≤ 1 s) picks the new session up.
                }
                Err(e) => self.alert(tr("Verbindung nicht möglich", "Could not connect"), &openvpn::clean_error(&e)),
            }
            return;
        }
        if let Err(e) = openvpn::ask_for_details(&self.sys, config).await {
            log::debug!("{config}: no detailed log: {e}");
        }
        let result = async {
            let mgr = openvpn::session_manager(&self.sys).await?;
            let p = zbus::zvariant::ObjectPath::try_from(config)?;
            mgr.new_tunnel(&p).await
        }
        .await;
        match result {
            Ok(_) => {
                self.settings.most_recent_config = config.to_string();
                self.settings.save();
            }
            Err(e) => self.alert(tr("Verbindung nicht möglich", "Could not connect"), &openvpn::clean_error(&e)),
        }
    }

    async fn disconnect(&mut self, path: &str) {
        if self.is_wg_session(path) {
            if let Err(e) = networkmanager::deactivate(&self.sys, path).await {
                log::debug!("Deactivate: {e}");
            }
            return;
        }
        if let Ok(s) = openvpn::session(&self.sys, path).await {
            if let Err(e) = s.disconnect().await {
                log::debug!("Disconnect: {e}");
            }
        }
    }

    async fn import(&mut self, name: &str, path: &PathBuf) {
        let failed = tr("Import fehlgeschlagen", "Import failed");
        let text = match std::fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(t) => t,
                Err(_) => {
                    return self.alert(failed, tr("Die Datei ist keine Textdatei und kann kein OpenVPN-Profil sein.", "This is not a text file, so it can’t be an OpenVPN profile."))
                }
            },
            Err(e) => return self.alert(failed, &format!("{}:\n{e}", path.display())),
        };
        if wireguard::looks_like_wireguard(&text) {
            return self.import_wireguard(name, path, &text).await;
        }
        let result = async {
            let mgr = openvpn::config_manager(&self.sys).await?;
            let obj = mgr.import(name, &text, false, true).await?;
            let cfg = openvpn::config(&self.sys, obj.as_str()).await?;
            if self.manager_version > 20 {
                let _ = cfg.add_tag(&format!("system:{APP_ID}")).await;
            }
            if self.manager_version >= 22 {
                if let Err(e) = cfg.validate().await {
                    let _ = cfg.remove().await;
                    return Err(e);
                }
            }
            Ok::<_, zbus::Error>(())
        }
        .await;
        match result {
            Ok(()) => {
                self.app_log(LogLevel::Info, &trf!("Profil „{name}“ importiert aus {}", "Profile “{name}” imported from {}"; path.display()));
                self.notify("import", name, tr("Profil importiert", "Profile imported"), Phase::Connected).await
            }
            Err(e) => self.alert(failed, &trf!("„{name}“ konnte nicht importiert werden:\n{}", "“{name}” could not be imported:\n{}"; openvpn::clean_error(&e))),
        }
        self.refresh(true).await;
    }

    async fn import_wireguard(&mut self, name: &str, path: &std::path::Path, text: &str) {
        let failed = tr("Import fehlgeschlagen", "Import failed");
        if !self.settings.wireguard.enabled {
            return self.alert(failed, tr("WireGuard ist in den Einstellungen ausgeschaltet.", "WireGuard is turned off in the settings."));
        }
        if self.nm_version.is_empty() {
            self.nm_version = networkmanager::version(&self.sys).await.unwrap_or_default();
            if self.nm_version.is_empty() {
                return self.alert(failed, tr("WireGuard-Profile brauchen NetworkManager, der aber nicht erreichbar ist.", "WireGuard profiles need NetworkManager, which is not available."));
            }
        }
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match networkmanager::import(&self.sys, name, &stem, text, &self.settings.wireguard, now()).await {
            Ok(imp) => {
                self.app_log(
                    LogLevel::Info,
                    &trf!("WireGuard-Profil „{name}“ importiert aus {} (Schnittstelle {})", "WireGuard profile “{name}” imported from {} (interface {})"; path.display(), imp.interface),
                );
                if imp.ignored.is_empty() {
                    self.notify("import", name, tr("WireGuard-Profil importiert", "WireGuard profile imported"), Phase::Connected).await;
                } else {
                    let lines = imp.ignored.join("\n");
                    self.app_log(LogLevel::Warn, &trf!("„{name}“: von NetworkManager nicht unterstützt, ignoriert: {}", "“{name}”: not supported by NetworkManager, ignored: {}"; imp.ignored.join(" · ")));
                    let _ = self.ui.send(UiEvent::Alert {
                        title: tr("Profil importiert", "Profile imported").into(),
                        message: trf!("„{name}“ wurde importiert. Diese Zeilen unterstützt NetworkManager nicht, sie werden ignoriert:\n\n{lines}", "“{name}” was imported. NetworkManager doesn’t support these lines and ignores them:\n\n{lines}"),
                    });
                    let _ = self.ui.send(UiEvent::Show);
                }
                let _ = imp.uuid;
            }
            Err(e) => self.alert(failed, &trf!("„{name}“ konnte nicht importiert werden:\n{e}", "“{name}” could not be imported:\n{e}")),
        }
        self.refresh(true).await;
    }

    async fn run_startup_action(&mut self) {
        let startup = self.settings.startup.clone();
        let target = if startup == "RESTART" {
            Some(self.settings.most_recent_config.clone())
        } else if let Some(name) = startup.strip_prefix("STARTNAME:") {
            self.configs.iter().find(|c| c.name == name).map(|c| c.path.clone())
        } else if let Some(id) = startup.strip_prefix("STARTID:") {
            Some(id.to_string())
        } else {
            None
        };
        if let Some(t) = target.filter(|t| self.configs.iter().any(|c| &c.path == t)) {
            log::info!("Startup: connecting {t}");
            self.app_log(LogLevel::Info, tr("Startaktion: verbinde automatisch", "Startup action: connecting automatically"));
            self.connect(&t).await;
        }
    }

    // --- updates -------------------------------------------------------------

    fn check_for_update(&mut self) {
        if matches!(self.update, Update::Checking | Update::Downloading { .. } | Update::Installing { .. }) {
            return;
        }
        // Keep an offer on screen while looking whether there is something newer still.
        if self.update.offer().is_none() {
            self.update = Update::Checking;
            self.publish();
        }
        let (tx, package) = (self.update_tx.clone(), self.package);
        tokio::task::spawn_blocking(move || {
            let result = updates::Source::default().fetch(package, |u| {
                let _ = tx.send(UpdateEvent::State(u));
            });
            let _ = tx.send(UpdateEvent::State(result.unwrap_or_else(|e| Update::Failed(e.to_string()))));
        });
    }

    fn install_update(&mut self) {
        let Update::Ready { version, file, sha256, .. } = self.update.clone() else { return };
        let ready = std::mem::replace(&mut self.update, Update::Installing { version: version.clone() });
        self.app_log(LogLevel::Info, &trf!("Update auf {version} wird installiert", "Installing update {version}"));
        self.publish();
        let (tx, package) = (self.update_tx.clone(), self.package);
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(match updates::install(package, &file, &sha256) {
                Ok(true) => UpdateEvent::Installed,
                Ok(false) => UpdateEvent::State(ready),
                Err(e) => UpdateEvent::Problem { state: ready, message: e.to_string() },
            });
        });
    }

    async fn on_update(&mut self, ev: UpdateEvent) {
        // Someone who asked gets an answer in the log, too. The regular search stays quiet.
        if let UpdateEvent::State(state) = &ev {
            let answer = match state {
                Update::Current => Some((LogLevel::Info, trf!("{APP_NAME} {APP_VERSION} ist aktuell", "{APP_NAME} {APP_VERSION} is up to date"))),
                Update::Failed(e) => Some((LogLevel::Warn, trf!("Suche nach Updates fehlgeschlagen: {e}", "Checking for updates failed: {e}"))),
                _ => None,
            };
            if let Some((level, text)) = answer {
                if std::mem::take(&mut self.update_asked) {
                    self.app_log(level, &text);
                }
            }
        }
        match ev {
            // Still offline after a successful download: the package stays usable.
            UpdateEvent::State(Update::Failed(e)) if self.update.offer().is_some() => log::info!("Update check: {e}"),
            UpdateEvent::State(state) => {
                if let Update::Failed(e) = &state {
                    log::info!("Update check: {e}");
                }
                self.update = state;
                self.publish();
                let Some(version) = self.update.offer().map(str::to_string) else { return };
                if version != self.update_announced {
                    self.app_log(LogLevel::Info, &trf!("{APP_NAME} {version} ist verfügbar", "{APP_NAME} {version} is available"));
                    let title = trf!("{APP_NAME} {version} ist da", "{APP_NAME} {version} is here");
                    self.notify("update", &title, tr("Öffne das Fenster, um das Update zu installieren.", "Open the window to install the update."), Phase::Idle).await;
                    self.update_announced = version;
                }
            }
            UpdateEvent::Problem { state, message } => {
                self.update = state;
                self.publish();
                self.alert(tr("Update fehlgeschlagen", "Update failed"), &message);
            }
            UpdateEvent::Installed => {
                self.app_log(LogLevel::Info, tr("Update installiert, Neustart", "Update installed, restarting"));
                // Connections belong to the system services and stay up.
                let e = updates::restart();
                self.update = Update::Unknown;
                self.publish();
                self.alert(tr("Neustart fehlgeschlagen", "Restart failed"), &trf!("Das Update ist installiert. Bitte beende die App und starte sie neu. ({e})", "The update is installed. Please quit the app and start it again. ({e})"));
            }
        }
    }

    // --- user feedback -------------------------------------------------------

    fn alert(&self, title: &str, message: &str) {
        self.app_log(LogLevel::Error, &format!("{title}: {message}"));
        log::warn!("{title}: {message}");
        let _ = self.ui.send(UiEvent::Alert { title: title.into(), message: message.into() });
        let _ = self.ui.send(UiEvent::Show);
    }

    async fn notify(&mut self, key: &str, title: &str, body: &str, phase: Phase) {
        let icon = match phase {
            Phase::Connected => "network-vpn",
            Phase::Error => "network-vpn-error",
            _ => "network-vpn-disconnected",
        };
        let replaces = self.notification_ids.get(key).copied();
        let (title, body, key) = (title.to_string(), body.to_string(), key.to_string());
        let handle = tokio::task::spawn_blocking(move || {
            let mut n = notify_rust::Notification::new();
            n.appname(APP_NAME).summary(&title).body(&body).icon(icon).timeout(4000);
            if let Some(id) = replaces {
                n.id(id);
            }
            n.show().map(|h| h.id()).ok()
        });
        // Remember the id so the next status replaces instead of stacking.
        if let Ok(Some(id)) = handle.await {
            self.notification_ids.insert(key, id);
        }
    }
}

/// The part of the snapshot the tray renders (avoid re-sending the menu every second).
fn tray_view(s: &Snapshot) -> (Vec<(String, String, u32)>, Vec<(String, String)>, Option<String>) {
    (
        s.sessions.iter().map(|x| (x.path.clone(), x.name.clone(), x.status.minor)).collect(),
        s.configs.iter().map(|c| (c.path.clone(), c.name.clone())).collect(),
        s.update.offer().map(str::to_string),
    )
}

fn is_web_page(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    url.starts_with("https://") || url.starts_with("http://")
}

fn open_url(url: &str) {
    if let Err(e) = std::process::Command::new("xdg-open").arg(url).spawn() {
        log::error!("Could not open {url}: {e}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sign_in_opens_web_pages_only() {
        assert!(super::is_web_page("https://login.example.org/saml?id=1"));
        assert!(super::is_web_page("HTTPS://login.example.org"));
        assert!(!super::is_web_page("file:///usr/bin/true"));
        assert!(!super::is_web_page("/usr/bin/true"));
        assert!(!super::is_web_page("--help"));
    }
}
