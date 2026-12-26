//! Connection log: OpenVPN3 backend messages + app events.
//! Kept in the UI (live view) and appended to
//! ~/.local/state/monkeyone/monkeyone.log (rotated at 2 MB).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use tokio::sync::mpsc::UnboundedSender;

use crate::model::{LogEntry, LogLevel, UiEvent, APP_ID};

const MAX_BYTES: u64 = 2 * 1024 * 1024;

pub struct Logger {
    ui: UnboundedSender<UiEvent>,
    file: Mutex<Option<File>>,
    path: PathBuf,
}

pub fn log_path() -> PathBuf {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(APP_ID)
        .join("monkeyone.log")
}

impl Logger {
    pub fn new(ui: UnboundedSender<UiEvent>) -> Self {
        let path = log_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
            let _ = std::fs::rename(&path, path.with_extension("log.1"));
        }
        let file = OpenOptions::new().create(true).append(true).open(&path).ok();
        Logger { ui, file: Mutex::new(file), path }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn log(&self, source: &str, level: LogLevel, text: &str) {
        let ts = chrono::Local::now();
        for line in text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()) {
            if let Ok(mut f) = self.file.lock() {
                if let Some(f) = f.as_mut() {
                    let _ = writeln!(
                        f,
                        "{} {:5} [{}] {}",
                        ts.format("%Y-%m-%d %H:%M:%S"),
                        level.tag(),
                        source,
                        line
                    );
                }
            }
            let _ = self.ui.send(UiEvent::Log(LogEntry {
                ts: ts.timestamp(),
                source: source.to_string(),
                level,
                text: line.to_string(),
            }));
        }
    }
}
