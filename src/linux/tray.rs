//! StatusNotifierItem tray icon (works with niri/quickshell, KDE, waybar, …).

use std::sync::Arc;

use ksni::menu::{StandardItem, SubMenu};
use ksni::{MenuItem, ToolTip};
use tokio::sync::mpsc::UnboundedSender;

use crate::trf;
use crate::lang::tr;
use crate::icons::tray_rgba;
use crate::model::{Command, Kind, Phase, Snapshot, UiEvent, APP_ID, APP_NAME};

pub struct Tray {
    pub snapshot: Arc<Snapshot>,
    pub cmd: UnboundedSender<Command>,
    pub ui: UnboundedSender<UiEvent>,
}

fn item(label: impl Into<String>, f: impl Fn(&mut Tray) + Send + 'static) -> MenuItem<Tray> {
    StandardItem {
        label: label.into(),
        activate: Box::new(f),
        ..Default::default()
    }
    .into()
}

/// ARGB32 (network byte order) pixmaps for the StatusNotifierItem.
fn tray_pixmaps(phase: Phase) -> Vec<ksni::Icon> {
    [22u32, 32, 48, 64]
        .into_iter()
        .filter_map(|size| {
            let mut data = tray_rgba(phase, size)?;
            data.chunks_exact_mut(4).for_each(|px| px.rotate_right(1));
            Some(ksni::Icon { width: size as i32, height: size as i32, data })
        })
        .collect()
}

fn dot(phase: Phase) -> &'static str {
    match phase {
        Phase::Connected => "🟢",
        Phase::Busy | Phase::Auth => "🟠",
        Phase::Error => "🔴",
        Phase::Paused | Phase::Idle => "⚪",
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        tray_pixmaps(self.snapshot.overall_phase())
    }

    fn tool_tip(&self) -> ToolTip {
        let description = if self.snapshot.sessions.is_empty() {
            tr("Nicht verbunden", "Not connected").to_string()
        } else {
            self.snapshot
                .sessions
                .iter()
                .map(|s| format!("{}: {}", s.name, s.status.label()))
                .collect::<Vec<_>>()
                .join("\n")
        };
        ToolTip {
            title: APP_NAME.into(),
            description,
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.ui.send(UiEvent::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut menu = vec![
            item(tr("MonkeyOne öffnen …", "Open MonkeyOne …"), |t: &mut Tray| {
                let _ = t.ui.send(UiEvent::Show);
            }),
        ];
        if let Some(version) = self.snapshot.update.offer() {
            menu.push(item(trf!("Update auf {version} ansehen …", "View update {version} …"), |t: &mut Tray| {
                let _ = t.ui.send(UiEvent::Show);
            }));
        }
        menu.push(MenuItem::Separator);

        for s in &self.snapshot.sessions {
            let phase = s.status.phase();
            let mut sub = Vec::new();
            let path = s.path.clone();
            if phase == Phase::Connected && s.kind == Kind::OpenVpn {
                let p = path.clone();
                sub.push(item(tr("Pausieren", "Pause"), move |t: &mut Tray| {
                    let _ = t.cmd.send(Command::Pause(p.clone()));
                }));
            }
            if phase == Phase::Paused {
                let p = path.clone();
                sub.push(item(tr("Fortsetzen", "Resume"), move |t: &mut Tray| {
                    let _ = t.cmd.send(Command::Resume(p.clone()));
                }));
            }
            let p = path.clone();
            sub.push(item(tr("Neu verbinden", "Reconnect"), move |t: &mut Tray| {
                let _ = t.cmd.send(Command::Restart(p.clone()));
            }));
            let p = path.clone();
            sub.push(item(tr("Trennen", "Disconnect"), move |t: &mut Tray| {
                let _ = t.cmd.send(Command::Disconnect(p.clone()));
            }));
            menu.push(
                SubMenu {
                    label: format!("{}  {} — {}", dot(phase), s.name.replace('_', "__"), s.status.label()),
                    submenu: sub,
                    ..Default::default()
                }
                .into(),
            );
        }

        let free: Vec<MenuItem<Self>> = self
            .snapshot
            .configs
            .iter()
            .filter(|c| self.snapshot.session_for_config(&c.path).is_none())
            .map(|c| {
                let p = c.path.clone();
                item(c.name.replace('_', "__"), move |t: &mut Tray| {
                    let _ = t.cmd.send(Command::Connect(p.clone()));
                })
            })
            .collect();
        if !free.is_empty() {
            menu.push(
                SubMenu {
                    label: tr("Verbinden mit", "Connect to").into(),
                    submenu: free,
                    ..Default::default()
                }
                .into(),
            );
        }

        menu.push(MenuItem::Separator);
        menu.push(item(tr("Profil importieren …", "Import profile …"), |t: &mut Tray| {
            let _ = t.cmd.send(Command::PickImportFile);
        }));
        menu.push(item(tr("Beenden", "Quit"), |t: &mut Tray| {
            let _ = t.ui.send(UiEvent::Quit);
        }));
        menu
    }
}
