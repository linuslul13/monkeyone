//! Single-instance handling over the session bus. A second launch
//! (e.g. double-clicking an .ovpn file or `monkeyone --show`)
//! forwards its request to the running instance.

use std::path::PathBuf;

use tokio::sync::mpsc::UnboundedSender;

use crate::model::UiEvent;

pub const BUS_NAME: &str = "io.github.linuslul13.MonkeyOne";
pub const OBJ_PATH: &str = "/io/github/linuslul13/MonkeyOne";

pub struct AppIface {
    pub ui: UnboundedSender<UiEvent>,
}

#[zbus::interface(name = "io.github.linuslul13.MonkeyOne")]
impl AppIface {
    fn show(&self) {
        let _ = self.ui.send(UiEvent::Show);
    }

    fn import(&self, path: String) {
        let _ = self.ui.send(UiEvent::ImportPicked(PathBuf::from(path)));
        let _ = self.ui.send(UiEvent::Show);
    }

    fn quit(&self) {
        let _ = self.ui.send(UiEvent::Quit);
    }
}

#[zbus::proxy(
    interface = "io.github.linuslul13.MonkeyOne",
    default_service = "io.github.linuslul13.MonkeyOne",
    default_path = "/io/github/linuslul13/MonkeyOne",
    gen_blocking = false
)]
trait App {
    fn show(&self) -> zbus::Result<()>;
    fn import(&self, path: String) -> zbus::Result<()>;
    fn quit(&self) -> zbus::Result<()>;
}

pub enum Acquired {
    /// We are the primary instance; keep this connection alive.
    Primary(zbus::Connection),
    /// Another instance handled the request.
    Forwarded,
}

pub async fn acquire(ui: UnboundedSender<UiEvent>, files: &[PathBuf], show: bool, quit: bool) -> Acquired {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};

    let conn = match zbus::Connection::session().await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("No session bus: {e}");
            return Acquired::Forwarded;
        }
    };
    if let Err(e) = conn.object_server().at(OBJ_PATH, AppIface { ui }).await {
        log::warn!("Could not export instance object: {e}");
    }
    // NB: zbus' Builder::name() silently accepts `Exists`, so check the reply ourselves.
    let reply = conn
        .request_name_with_flags(BUS_NAME, RequestNameFlags::DoNotQueue.into())
        .await;
    match reply {
        Ok(RequestNameReply::PrimaryOwner) | Ok(RequestNameReply::AlreadyOwner) => Acquired::Primary(conn),
        Ok(_) | Err(zbus::Error::NameTaken) => {
            if let Err(e) = forward(files, show, quit).await {
                eprintln!("Could not reach running instance: {e}");
            }
            Acquired::Forwarded
        }
        Err(e) => {
            log::warn!("Single-instance registration failed: {e}");
            Acquired::Primary(conn)
        }
    }
}

async fn forward(files: &[PathBuf], show: bool, quit: bool) -> zbus::Result<()> {
    let conn = zbus::Connection::session().await?;
    let app = AppProxy::new(&conn).await?;
    if quit {
        return app.quit().await;
    }
    for f in files {
        let abs = std::fs::canonicalize(f).unwrap_or_else(|_| f.clone());
        app.import(abs.to_string_lossy().into_owned()).await?;
    }
    if show || files.is_empty() {
        app.show().await?;
    }
    Ok(())
}

