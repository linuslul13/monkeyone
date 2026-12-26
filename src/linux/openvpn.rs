//! Thin zbus bindings for the OpenVPN3 Linux D-Bus services.

use std::collections::HashMap;

use zbus::proxy::CacheProperties;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::Connection;

pub const CFG_SERVICE: &str = "net.openvpn.v3.configuration";
pub const CFG_PATH: &str = "/net/openvpn/v3/configuration";
pub const SESS_SERVICE: &str = "net.openvpn.v3.sessions";

#[zbus::proxy(
    interface = "net.openvpn.v3.configuration",
    default_service = "net.openvpn.v3.configuration",
    default_path = "/net/openvpn/v3/configuration",
    gen_blocking = false
)]
pub trait ConfigManager {
    fn fetch_available_configs(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    fn import(
        &self,
        name: &str,
        config: &str,
        single_use: bool,
        persistent: bool,
    ) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "net.openvpn.v3.configuration",
    default_service = "net.openvpn.v3.configuration",
    gen_blocking = false
)]
pub trait Config {
    fn remove(&self) -> zbus::Result<()>;
    fn validate(&self) -> zbus::Result<()>;
    fn add_tag(&self, tag: &str) -> zbus::Result<()>;
    fn set_override(&self, name: &str, value: &zbus::zvariant::Value<'_>) -> zbus::Result<()>;
    #[zbus(property, name = "overrides")]
    fn overrides(&self) -> zbus::Result<HashMap<String, OwnedValue>>;
}

#[zbus::proxy(
    interface = "net.openvpn.v3.sessions",
    default_service = "net.openvpn.v3.sessions",
    default_path = "/net/openvpn/v3/sessions",
    gen_blocking = false
)]
pub trait SessionManager {
    fn fetch_available_sessions(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    fn new_tunnel(&self, config: &zbus::zvariant::ObjectPath<'_>) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "net.openvpn.v3.sessions",
    default_service = "net.openvpn.v3.sessions",
    gen_blocking = false
)]
pub trait Session {
    fn ready(&self) -> zbus::Result<()>;
    fn connect(&self) -> zbus::Result<()>;
    fn pause(&self, reason: &str) -> zbus::Result<()>;
    fn resume(&self) -> zbus::Result<()>;
    fn restart(&self) -> zbus::Result<()>;
    fn disconnect(&self) -> zbus::Result<()>;
    fn log_forward(&self, enable: bool) -> zbus::Result<()>;
    fn user_input_queue_get_type_group(&self) -> zbus::Result<Vec<(u32, u32)>>;
    fn user_input_queue_check(&self, qtype: u32, qgroup: u32) -> zbus::Result<Vec<u32>>;
    fn user_input_queue_fetch(
        &self,
        qtype: u32,
        qgroup: u32,
        qid: u32,
    ) -> zbus::Result<(u32, u32, u32, String, String, bool)>;
    fn user_input_provide(&self, qtype: u32, qgroup: u32, qid: u32, value: &str)
        -> zbus::Result<()>;
}

pub async fn config_manager(c: &Connection) -> zbus::Result<ConfigManagerProxy<'static>> {
    ConfigManagerProxy::builder(c)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

pub async fn session_manager(c: &Connection) -> zbus::Result<SessionManagerProxy<'static>> {
    SessionManagerProxy::builder(c)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

pub async fn config(c: &Connection, path: &str) -> zbus::Result<ConfigProxy<'static>> {
    ConfigProxy::builder(c)
        .path(path.to_owned())?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

pub async fn session(c: &Connection, path: &str) -> zbus::Result<SessionProxy<'static>> {
    SessionProxy::builder(c)
        .path(path.to_owned())?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// OpenVPN keeps attempts, timeouts and network errors to itself unless the profile
/// asks for them. A level someone has chosen for the profile stays.
pub async fn ask_for_details(c: &Connection, config_path: &str) -> zbus::Result<()> {
    let config = config(c, config_path).await?;
    if !config.overrides().await?.contains_key("log-level") {
        config.set_override("log-level", &"6".into()).await?;
    }
    Ok(())
}

/// `org.freedesktop.DBus.Properties.GetAll` for an object.
pub async fn get_all(
    c: &Connection,
    service: &str,
    path: &str,
    interface: &str,
) -> zbus::Result<HashMap<String, OwnedValue>> {
    let props = zbus::fdo::PropertiesProxy::builder(c)
        .destination(service.to_owned())?
        .path(path.to_owned())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let iface = zbus::names::InterfaceName::try_from(interface.to_owned())?;
    Ok(props.get_all(iface).await?)
}

/// Strip the "GDBus.Error:net.openvpn…: " noise from D-Bus error messages.
pub fn clean_error(e: &zbus::Error) -> String {
    let s = match e {
        zbus::Error::MethodError(_, Some(msg), _) => msg.clone(),
        other => other.to_string(),
    };
    match s.rfind("GDBus.Error:") {
        Some(i) => {
            let rest = &s[i..];
            rest.split_once(' ').map(|(_, m)| m.trim().to_string()).unwrap_or(s)
        }
        None => s,
    }
}

// --- helpers for loosely-typed property maps ---------------------------------

pub fn prop_str(m: &HashMap<String, OwnedValue>, k: &str) -> Option<String> {
    use zbus::zvariant::Value;
    match &**m.get(k)? {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(p) => Some(p.to_string()),
        _ => None,
    }
}

pub fn prop_u64(m: &HashMap<String, OwnedValue>, k: &str) -> Option<u64> {
    let v = m.get(k)?;
    u64::try_from(v)
        .ok()
        .or_else(|| u32::try_from(v).ok().map(u64::from))
        .or_else(|| i64::try_from(v).ok().map(|x| x.max(0) as u64))
}

pub fn prop_status(m: &HashMap<String, OwnedValue>) -> Option<(u32, u32, String)> {
    let v = m.get("status")?;
    <(u32, u32, String)>::try_from(v.try_clone().ok()?).ok()
}

pub fn prop_stats(m: &HashMap<String, OwnedValue>) -> HashMap<String, i64> {
    m.get("statistics")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| HashMap::<String, i64>::try_from(v).ok())
        .unwrap_or_default()
}
