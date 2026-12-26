//! WireGuard through NetworkManager (system bus, no root needed: polkit lets
//! the active desktop user add, activate and remove connections).
//!
//! Profiles are wg-quick files (`[Interface]` / `[Peer]`). We parse them
//! ourselves instead of `nmcli connection import`, because that brings the
//! tunnel up right away, turns on autoconnect and needs the file name to be a
//! valid interface name.

use std::collections::HashMap;
use std::net::IpAddr;

use zbus::proxy::CacheProperties;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::Connection;

use super::openvpn;
use crate::lang::tr;
use crate::settings::WireGuardSettings;
use crate::wireguard::{parse, pick_ifname, WgQuick};

pub const NM_SERVICE: &str = "org.freedesktop.NetworkManager";
pub const AC_IFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";
/// `user` setting key marking connections imported by MonkeyOne (value: unix time).
pub const USER_KEY_IMPORTED: &str = "monkeyone.imported";

pub mod ac_state {
    pub const ACTIVATING: u32 = 1;
    pub const ACTIVATED: u32 = 2;
    pub const DEACTIVATING: u32 = 3;
    pub const DEACTIVATED: u32 = 4;
}

// --- D-Bus proxies ------------------------------------------------------------------

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager",
    gen_blocking = false
)]
pub trait NetworkManager {
    fn activate_connection(
        &self,
        connection: &zbus::zvariant::ObjectPath<'_>,
        device: &zbus::zvariant::ObjectPath<'_>,
        specific_object: &zbus::zvariant::ObjectPath<'_>,
    ) -> zbus::Result<OwnedObjectPath>;
    fn deactivate_connection(&self, active: &zbus::zvariant::ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(property)]
    fn active_connections(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    #[zbus(property)]
    fn version(&self) -> zbus::Result<String>;
}

type NmSettings = HashMap<String, HashMap<String, OwnedValue>>;

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Settings",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager/Settings",
    gen_blocking = false
)]
pub trait NmSettingsManager {
    fn list_connections(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    fn get_connection_by_uuid(&self, uuid: &str) -> zbus::Result<OwnedObjectPath>;
    fn add_connection2(
        &self,
        settings: HashMap<&str, HashMap<&str, Value<'_>>>,
        flags: u32,
        args: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<(OwnedObjectPath, HashMap<String, OwnedValue>)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Settings.Connection",
    default_service = "org.freedesktop.NetworkManager",
    gen_blocking = false
)]
pub trait NmConnection {
    fn get_settings(&self) -> zbus::Result<NmSettings>;
    fn delete(&self) -> zbus::Result<()>;
}

async fn nm(c: &Connection) -> zbus::Result<NetworkManagerProxy<'static>> {
    NetworkManagerProxy::builder(c).cache_properties(CacheProperties::No).build().await
}

async fn settings_mgr(c: &Connection) -> zbus::Result<NmSettingsManagerProxy<'static>> {
    NmSettingsManagerProxy::builder(c).cache_properties(CacheProperties::No).build().await
}

async fn connection(c: &Connection, path: &str) -> zbus::Result<NmConnectionProxy<'static>> {
    NmConnectionProxy::builder(c)
        .path(path.to_owned())?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

// --- state queries --------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgProfile {
    pub uuid: String,
    pub name: String,
    pub interface: String,
    /// Last successful activation (NetworkManager `connection.timestamp`).
    pub last_used: u64,
    /// Import time if MonkeyOne created it, else 0.
    pub imported: u64,
    pub ours: bool,
    /// Address of the first peer that has one.
    pub endpoint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgActive {
    pub path: String,
    pub uuid: String,
    pub name: String,
    pub state: u32,
    pub interface: String,
}

pub async fn version(c: &Connection) -> Option<String> {
    nm(c).await.ok()?.version().await.ok()
}

fn s_str(s: &NmSettings, group: &str, key: &str) -> Option<String> {
    match &**s.get(group)?.get(key)? {
        Value::Str(v) => Some(v.to_string()),
        _ => None,
    }
}

fn endpoint(s: &NmSettings) -> String {
    s.get("wireguard")
        .and_then(|g| g.get("peers"))
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<HashMap<String, OwnedValue>>::try_from(v).ok())
        .and_then(|peers| peers.iter().find_map(|p| openvpn::prop_str(p, "endpoint")))
        .unwrap_or_default()
}

pub async fn profiles(c: &Connection) -> zbus::Result<Vec<WgProfile>> {
    let paths = settings_mgr(c).await?.list_connections().await?;
    let all = futures::future::join_all(paths.iter().map(|p| async move {
        let conn = connection(c, p.as_str()).await.ok()?;
        let s = conn.get_settings().await.ok()?;
        if s_str(&s, "connection", "type").as_deref() != Some("wireguard") {
            return None;
        }
        let imported = s
            .get("user")
            .and_then(|u| u.get("data"))
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| HashMap::<String, String>::try_from(v).ok())
            .and_then(|m| m.get(USER_KEY_IMPORTED).cloned());
        let last_used = s
            .get("connection")
            .and_then(|g| g.get("timestamp"))
            .and_then(|v| u64::try_from(v).ok())
            .unwrap_or(0);
        Some(WgProfile {
            uuid: s_str(&s, "connection", "uuid")?,
            name: s_str(&s, "connection", "id").unwrap_or_else(|| "WireGuard".into()),
            interface: s_str(&s, "connection", "interface-name").unwrap_or_default(),
            last_used,
            ours: imported.is_some(),
            endpoint: endpoint(&s),
            imported: imported.and_then(|t| t.parse().ok()).unwrap_or(0),
        })
    }))
    .await;
    Ok(all.into_iter().flatten().collect())
}

/// Active WireGuard connections.
pub async fn active(c: &Connection) -> zbus::Result<Vec<WgActive>> {
    let paths = nm(c).await?.active_connections().await?;
    let all = futures::future::join_all(paths.iter().map(|p| async move {
        let path = p.to_string();
        let props = openvpn::get_all(c, NM_SERVICE, &path, AC_IFACE).await.ok()?;
        if openvpn::prop_str(&props, "Type").as_deref() != Some("wireguard") {
            return None;
        }
        let state = props.get("State").and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
        let devices = props
            .get("Devices")
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| Vec::<OwnedObjectPath>::try_from(v).ok())
            .unwrap_or_default();
        let mut interface = String::new();
        if let Some(dev) = devices.first() {
            if let Ok(d) =
                openvpn::get_all(c, NM_SERVICE, dev.as_str(), "org.freedesktop.NetworkManager.Device").await
            {
                interface = openvpn::prop_str(&d, "Interface").unwrap_or_default();
            }
        }
        Some(WgActive {
            uuid: openvpn::prop_str(&props, "Uuid")?,
            name: openvpn::prop_str(&props, "Id").unwrap_or_default(),
            state,
            interface,
            path,
        })
    }))
    .await;
    Ok(all.into_iter().flatten().collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Traffic {
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub packets_in: i64,
    pub packets_out: i64,
}

/// Traffic counters of a network interface.
pub fn traffic(iface: &str) -> Traffic {
    if iface.is_empty() || iface.contains('/') {
        return Traffic::default();
    }
    let read = |f: &str| {
        std::fs::read_to_string(format!("/sys/class/net/{iface}/statistics/{f}"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0)
    };
    Traffic {
        bytes_in: read("rx_bytes"),
        bytes_out: read("tx_bytes"),
        packets_in: read("rx_packets"),
        packets_out: read("tx_packets"),
    }
}

// --- actions ------------------------------------------------------------------------

pub async fn activate(c: &Connection, uuid: &str) -> zbus::Result<String> {
    let conn = settings_mgr(c).await?.get_connection_by_uuid(uuid).await?;
    let root = zbus::zvariant::ObjectPath::try_from("/")?;
    let ac = nm(c).await?.activate_connection(&conn.as_ref(), &root, &root).await?;
    Ok(ac.to_string())
}

pub async fn deactivate(c: &Connection, active_path: &str) -> zbus::Result<()> {
    let p = zbus::zvariant::ObjectPath::try_from(active_path)?;
    nm(c).await?.deactivate_connection(&p).await
}

pub async fn delete(c: &Connection, uuid: &str) -> zbus::Result<()> {
    let path = settings_mgr(c).await?.get_connection_by_uuid(uuid).await?;
    connection(c, path.as_str()).await?.delete().await
}

/// `NMActiveConnectionStateReason` → text.
pub fn reason_text(reason: u32) -> &'static str {
    match reason {
        0 => tr("Unbekannter Grund", "Unknown reason"),
        1 => tr("Kein Grund angegeben", "No reason given"),
        2 => tr("Vom Benutzer getrennt", "Disconnected by the user"),
        3 => tr("Netzwerkgerät getrennt", "Network device disconnected"),
        4 => tr("Dienst gestoppt", "Service stopped"),
        5 => tr("Ungültige IP-Konfiguration", "Invalid IP configuration"),
        6 => tr("Zeitüberschreitung beim Verbinden", "Connection timed out"),
        7 => tr("Zeitüberschreitung beim Dienststart", "Service start timed out"),
        8 => tr("Dienst konnte nicht gestartet werden", "Service could not be started"),
        9 => tr("Schlüssel fehlen", "Keys are missing"),
        10 => tr("Anmeldung fehlgeschlagen", "Sign-in failed"),
        11 => tr("Profil wurde gelöscht", "Profile was deleted"),
        12 => tr("Abhängige Verbindung fehlgeschlagen", "A connection it depends on failed"),
        13 => tr("Netzwerkgerät konnte nicht angelegt werden", "Network device could not be created"),
        14 => tr("Netzwerkgerät entfernt", "Network device removed"),
        _ => tr("Unbekannter Grund", "Unknown reason"),
    }
}

/// Reasons that are not an error worth a red notification.
pub fn reason_is_normal(reason: u32) -> bool {
    matches!(reason, 1 | 2 | 11)
}

/// Build the NetworkManager settings dict for a parsed profile.
fn nm_settings<'a>(
    wg: &'a WgQuick,
    name: &'a str,
    ifname: &'a str,
    uuid: &'a str,
    opts: &WireGuardSettings,
    now: u64,
) -> HashMap<&'static str, HashMap<&'static str, Value<'a>>> {
    let mut connection: HashMap<&str, Value> = HashMap::new();
    connection.insert("id", name.into());
    connection.insert("uuid", uuid.into());
    connection.insert("type", "wireguard".into());
    connection.insert("interface-name", ifname.into());
    connection.insert("autoconnect", opts.nm_autoconnect.into());

    let mut w: HashMap<&str, Value> = HashMap::new();
    w.insert("private-key", wg.private_key.as_str().into());
    w.insert("private-key-flags", 0u32.into());
    if let Some(p) = wg.listen_port {
        w.insert("listen-port", p.into());
    }
    if let Some(m) = wg.fwmark {
        w.insert("fwmark", m.into());
    }
    if let Some(m) = wg.mtu {
        w.insert("mtu", m.into());
    }
    if wg.table == Some(None) {
        w.insert("peer-routes", false.into());
    }
    let peers: Vec<HashMap<String, Value>> = wg
        .peers
        .iter()
        .map(|p| {
            let mut m: HashMap<String, Value> = HashMap::new();
            m.insert("public-key".into(), p.public_key.as_str().into());
            m.insert("allowed-ips".into(), p.allowed_ips.iter().map(|a| a.replace(' ', "")).collect::<Vec<_>>().into());
            if let Some(k) = &p.preshared_key {
                m.insert("preshared-key".into(), k.as_str().into());
                m.insert("preshared-key-flags".into(), 0u32.into());
            }
            if let Some(e) = &p.endpoint {
                m.insert("endpoint".into(), e.as_str().into());
            }
            if let Some(k) = p.keepalive {
                m.insert("persistent-keepalive".into(), k.into());
            }
            m
        })
        .collect();
    w.insert("peers", peers.into());

    let full = wg.full_tunnel();
    let capture = full && opts.dns_capture_full_tunnel;
    let ip = |v4: bool| -> HashMap<&'static str, Value<'a>> {
        let mut m: HashMap<&str, Value> = HashMap::new();
        let addrs: Vec<HashMap<String, Value>> = wg
            .addresses
            .iter()
            .filter(|(a, _)| a.is_ipv4() == v4)
            .map(|(a, p)| HashMap::from([("address".to_string(), Value::from(a.to_string())), ("prefix".to_string(), Value::from(*p))]))
            .collect();
        let has_addr = !addrs.is_empty();
        m.insert("method", if has_addr { "manual" } else { "disabled" }.into());
        if has_addr {
            m.insert("address-data", addrs.into());
        }
        let servers: Vec<IpAddr> = wg.dns_servers.iter().filter(|a| a.is_ipv4() == v4).copied().collect();
        if v4 {
            let dns: Vec<u32> = servers
                .iter()
                .filter_map(|a| match a {
                    IpAddr::V4(a) => Some(u32::from_ne_bytes(a.octets())),
                    _ => None,
                })
                .collect();
            if !dns.is_empty() {
                m.insert("dns", dns.into());
            }
        } else {
            let dns: Vec<Vec<u8>> = servers
                .iter()
                .filter_map(|a| match a {
                    IpAddr::V6(a) => Some(a.octets().to_vec()),
                    _ => None,
                })
                .collect();
            if !dns.is_empty() {
                m.insert("dns", dns.into());
            }
        }
        if has_addr && !wg.dns_servers.is_empty() {
            let mut search = wg.dns_search.clone();
            if capture {
                search.push("~".into());
            }
            if !search.is_empty() {
                m.insert("dns-search", search.into());
            }
            let prio = if full { opts.dns_priority_full_tunnel } else { opts.dns_priority_split_tunnel };
            m.insert("dns-priority", prio.into());
        }
        if let Some(Some(t)) = wg.table {
            m.insert("route-table", t.into());
        }
        m
    };

    let user = HashMap::from([("data", Value::from(HashMap::from([(USER_KEY_IMPORTED.to_string(), now.to_string())])))]);

    HashMap::from([
        ("connection", connection),
        ("wireguard", w),
        ("ipv4", ip(true)),
        ("ipv6", ip(false)),
        ("user", user),
    ])
}

fn new_uuid() -> String {
    let mut b = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b))
        .is_err()
    {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        b = (t ^ (std::process::id() as u128) << 64).to_le_bytes();
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

pub struct Imported {
    pub uuid: String,
    pub interface: String,
    pub ignored: Vec<String>,
}

/// Add a wg-quick profile to NetworkManager (saved to disk, not activated).
pub async fn import(
    c: &Connection,
    name: &str,
    file_stem: &str,
    text: &str,
    opts: &WireGuardSettings,
    now: u64,
) -> Result<Imported, String> {
    let wg = parse(text)?;
    let taken: Vec<String> = profiles(c).await.unwrap_or_default().into_iter().map(|p| p.interface).collect();
    let ifname = pick_ifname(file_stem, name, &opts.interface_prefix, &taken);
    let uuid = new_uuid();
    let settings = nm_settings(&wg, name, &ifname, &uuid, opts, now);
    const TO_DISK: u32 = 0x1;
    const BLOCK_AUTOCONNECT: u32 = 0x20;
    let flags = TO_DISK | if opts.nm_autoconnect { 0 } else { BLOCK_AUTOCONNECT };
    let mgr = settings_mgr(c).await.map_err(|e| e.to_string())?;
    mgr.add_connection2(settings, flags, HashMap::new())
        .await
        .map_err(|e| openvpn::clean_error(&e))?;
    Ok(Imported { uuid, interface: ifname, ignored: wg.ignored })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "YNqHbfBQKaGvzefSSuufuDvhKKtuW5+Fx3Ah6p9nQGY=";
    const PUB: &str = "mTrFiKMy4OfVZW5+iYwV2TVjCC9zr+rQgdA0V8RiBFI=";

    fn sample() -> String {
        format!(
            "[Interface]\nPrivateKey = {KEY}\nAddress = 10.0.0.2/32, fd00::2/128\nDNS = 10.0.0.1, corp.example\n\
             MTU = 1380 # comment\nPostUp = iptables -A FORWARD\n\n[Peer]\nPublicKey = {PUB}\n\
             AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\nPersistentKeepalive = 25\n"
        )
    }

    #[test]
    fn settings_dict() {
        let wg = parse(&sample()).unwrap();
        let o = WireGuardSettings::default();
        let s = nm_settings(&wg, "Test", "wg0", "u", &o, 1);
        assert_eq!(s["connection"]["autoconnect"], Value::from(false));
        assert_eq!(s["ipv4"]["method"], Value::from("manual"));
        assert_eq!(s["ipv4"]["dns-priority"], Value::from(-50i32));
        assert_eq!(s["ipv4"]["dns-search"], Value::from(vec!["corp.example".to_string(), "~".to_string()]));
        assert_eq!(s["ipv4"]["dns"], Value::from(vec![u32::from_ne_bytes([10, 0, 0, 1])]));
    }
}

/// Real NetworkManager round trip with a harmless profile (only 10.254.254.0/24,
/// endpoint in TEST-NET-1). Run: `cargo test -- --ignored nm_roundtrip`.
#[cfg(test)]
mod nm_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn nm_roundtrip() {
        let c = Connection::system().await.unwrap();
        let text = "[Interface]\nPrivateKey = YNqHbfBQKaGvzefSSuufuDvhKKtuW5+Fx3Ah6p9nQGY=\nAddress = 10.254.254.2/32\n\
                    DNS = 10.254.254.1, test.invalid\n\n[Peer]\nPublicKey = mTrFiKMy4OfVZW5+iYwV2TVjCC9zr+rQgdA0V8RiBFI=\n\
                    AllowedIPs = 10.254.254.0/24\nEndpoint = 192.0.2.1:51820\nPersistentKeepalive = 25\nPostUp = echo hi\n";
        let opts = WireGuardSettings::default();
        let imp = import(&c, "Tunnel Testprofil", "Tunnel Testprofil", text, &opts, 1234).await.unwrap();
        println!("imported {} as {}, ignored {:?}", imp.uuid, imp.interface, imp.ignored);
        assert_eq!(imp.interface, "wg-tunnel-testp");

        let p = profiles(&c).await.unwrap();
        let me = p.iter().find(|x| x.uuid == imp.uuid).expect("listed");
        assert!(me.ours);
        assert_eq!(me.imported, 1234);
        assert!(active(&c).await.unwrap().iter().all(|a| a.uuid != imp.uuid), "must not auto-activate");

        if std::env::var_os("NM_KEEP").is_some() { return; }
        let ac = activate(&c, &imp.uuid).await.unwrap();
        let mut ok = false;
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            if let Some(a) = active(&c).await.unwrap().into_iter().find(|a| a.path == ac) {
                println!("state {} iface {} bytes {:?}", a.state, a.interface, traffic(&a.interface));
                if a.state == ac_state::ACTIVATED {
                    ok = true;
                    break;
                }
            }
        }
        deactivate(&c, &ac).await.ok();
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        delete(&c, &imp.uuid).await.unwrap();
        assert!(ok, "never activated");
        assert!(profiles(&c).await.unwrap().iter().all(|x| x.uuid != imp.uuid));
    }
}
