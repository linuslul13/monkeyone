//! Follows the desktop's light/dark preference via xdg-desktop-portal.

use futures::StreamExt;
use tokio::sync::mpsc::UnboundedSender;
use zbus::zvariant::{OwnedValue, Value};

use crate::model::UiEvent;

#[zbus::proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop",
    gen_blocking = false
)]
trait PortalSettings {
    fn read_one(&self, namespace: &str, key: &str) -> zbus::Result<OwnedValue>;
    fn read(&self, namespace: &str, key: &str) -> zbus::Result<OwnedValue>;
    #[zbus(signal)]
    fn setting_changed(&self, namespace: String, key: String, value: OwnedValue) -> zbus::Result<()>;
}

fn as_scheme(v: &Value<'_>) -> Option<u32> {
    match v {
        Value::U32(x) => Some(*x),
        Value::Value(inner) => as_scheme(inner),
        _ => None,
    }
}

fn gsettings_dark() -> bool {
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("dark"))
        .unwrap_or(true)
}

pub async fn run(ui: UnboundedSender<UiEvent>) {
    let result: zbus::Result<()> = async {
        let conn = zbus::Connection::session().await?;
        let proxy = PortalSettingsProxy::new(&conn).await?;
        let initial = match proxy.read_one("org.freedesktop.appearance", "color-scheme").await {
            Ok(v) => as_scheme(&v),
            Err(_) => proxy
                .read("org.freedesktop.appearance", "color-scheme")
                .await
                .ok()
                .and_then(|v| as_scheme(&v)),
        };
        let dark = match initial {
            Some(1) => true,
            Some(2) => false,
            _ => gsettings_dark(),
        };
        let _ = ui.send(UiEvent::Dark(dark));

        let mut changes = proxy.receive_setting_changed().await?;
        while let Some(sig) = changes.next().await {
            let Ok(args) = sig.args() else { continue };
            if args.namespace == "org.freedesktop.appearance" && args.key == "color-scheme" {
                let dark = match as_scheme(&args.value) {
                    Some(1) => true,
                    Some(2) => false,
                    _ => gsettings_dark(),
                };
                let _ = ui.send(UiEvent::Dark(dark));
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        log::info!("Portal color-scheme unavailable ({e}); falling back to gsettings");
        let _ = ui.send(UiEvent::Dark(gsettings_dark()));
    }
}
