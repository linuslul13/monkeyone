//! Channels connecting the iced UI thread with the tokio backend thread.

use std::sync::{Mutex, OnceLock};

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::model::{Command, UiEvent};

struct Bridge {
    cmd_tx: UnboundedSender<Command>,
    cmd_rx: Mutex<Option<UnboundedReceiver<Command>>>,
    ui_tx: UnboundedSender<UiEvent>,
    ui_rx: Mutex<Option<UnboundedReceiver<UiEvent>>>,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

fn bridge() -> &'static Bridge {
    BRIDGE.get_or_init(|| {
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let (ui_tx, ui_rx) = unbounded_channel();
        Bridge {
            cmd_tx,
            cmd_rx: Mutex::new(Some(cmd_rx)),
            ui_tx,
            ui_rx: Mutex::new(Some(ui_rx)),
        }
    })
}

pub fn send_command(cmd: Command) {
    let _ = bridge().cmd_tx.send(cmd);
}

pub fn command_sender() -> UnboundedSender<Command> {
    bridge().cmd_tx.clone()
}

pub fn ui_sender() -> UnboundedSender<UiEvent> {
    bridge().ui_tx.clone()
}

pub fn take_command_receiver() -> Option<UnboundedReceiver<Command>> {
    bridge().cmd_rx.lock().ok()?.take()
}

pub fn take_ui_receiver() -> Option<UnboundedReceiver<UiEvent>> {
    bridge().ui_rx.lock().ok()?.take()
}
