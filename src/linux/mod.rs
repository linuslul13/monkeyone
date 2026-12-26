//! Linux: OpenVPN 3 and NetworkManager over D-Bus, StatusNotifierItem tray,
//! Secret Service, desktop portal.

mod backend;
mod instance;
mod networkmanager;
mod openvpn;
mod secrets;
mod theme_watch;
mod tray;
mod updates;

pub use backend::run;
pub use instance::{acquire, Acquired};

/// For demo mode, which may run beside the real app.
pub async fn without_instance_check() -> Acquired {
    match zbus::Connection::session().await {
        Ok(c) => Acquired::Primary(c),
        Err(_) => Acquired::Forwarded,
    }
}
