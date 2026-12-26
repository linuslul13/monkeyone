//! MonkeyOne: OpenVPN and WireGuard in the tray.

mod applog;
mod bridge;
mod icons;
mod lang;
mod model;
mod season;
mod confetti;
mod diagnosis;
mod settings;
mod theme;
mod ui;
mod wireguard;

// Everything that talks to the operating system: single instance, tray, VPN
// services, passwords.
#[path = "linux/mod.rs"]
mod platform;

use std::path::PathBuf;

fn usage() {
    println!(
        "{} {}\n\nUsage: monkeyone [--hidden] [--show] [--quit] [PROFILE.ovpn …]\n\n  \
         --hidden   start in the tray without opening the window (autostart)\n  \
         --show     open the window of the running instance\n  \
         --quit     quit the running instance\n  \
         --no-autoconnect  skip the startup connection\n  \
         -v         verbose logging (or RUST_LOG=debug)",
        model::APP_NAME,
        model::APP_VERSION
    );
}

/// Ends the app. Connections stay up.
pub fn quit() -> ! {
    std::process::exit(0)
}

fn main() {
    let mut hidden = false;
    let mut show = false;
    let mut quit = false;
    let mut verbose = false;
    let mut autoconnect = true;
    let mut files: Vec<PathBuf> = vec![];
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--hidden" | "--background" => hidden = true,
            "--show" => show = true,
            "--quit" => quit = true,
            "-v" | "--verbose" => verbose = true,
            "--no-autoconnect" => autoconnect = false,
            "-h" | "--help" => return usage(),
            "-V" | "--version" => return println!("{} {}", model::APP_ID, model::APP_VERSION),
            f => files.push(PathBuf::from(f.strip_prefix("file://").unwrap_or(f))),
        }
    }
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or(if verbose { "monkeyone=debug" } else { "monkeyone=info" }),
    )
    .init();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("backend")
        .build()
        .expect("tokio runtime");

    let ui_tx = bridge::ui_sender();
    let demo = cfg!(debug_assertions) && std::env::var_os("MONKEY_DEMO").is_some();
    let acquired = if demo {
        rt.block_on(platform::without_instance_check())
    } else {
        rt.block_on(platform::acquire(ui_tx.clone(), &files, show, quit))
    };
    let conn = match acquired {
        platform::Acquired::Primary(c) => c,
        platform::Acquired::Forwarded => return,
    };
    if quit {
        return;
    }

    let cmd_rx = bridge::take_command_receiver().expect("command receiver");
    std::thread::Builder::new()
        .name("backend".into())
        .spawn(move || {
            rt.block_on(async move {
                let _keep_alive = conn;
                if cfg!(debug_assertions) && (std::env::var_os("MONKEY_NO_BACKEND").is_some() || demo) {
                    // Design/instance testing without touching OpenVPN3.
                    #[cfg(debug_assertions)]
                    if demo {
                        let _ = ui_tx.send(model::UiEvent::Snapshot(std::sync::Arc::new(model::demo_snapshot())));
                    }
                    let _keep = (files, autoconnect, cmd_rx, ui_tx);
                    futures::future::pending::<()>().await;
                } else {
                    platform::run(files, autoconnect, cmd_rx, ui_tx).await;
                }
            })
        })
        .expect("backend thread");

    if let Err(e) = ui::run(hidden) {
        eprintln!("UI error: {e}");
        std::process::exit(1);
    }
}
