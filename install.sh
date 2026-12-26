#!/usr/bin/env bash
# Installs MonkeyOne for the current user (no root needed).
#   ./install.sh             build + install binary, icon, launcher entry
#   ./install.sh --autostart also start in the tray at login
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
install -Dm755 target/release/monkeyone ~/.local/bin/monkeyone
install -Dm644 assets/monkeyone.svg ~/.local/share/icons/hicolor/scalable/apps/monkeyone.svg
install -Dm644 assets/monkeyone.desktop ~/.local/share/applications/monkeyone.desktop
if [[ "${1:-}" == "--autostart" ]]; then
  install -Dm644 assets/monkeyone-autostart.desktop ~/.config/autostart/monkeyone.desktop
fi
update-desktop-database ~/.local/share/applications 2>/dev/null || true
gtk-update-icon-cache -q ~/.local/share/icons/hicolor 2>/dev/null || true
echo "Installed. Start with: monkeyone"
