<p align="center"><img src="docs/monkeyone.png" width="640" alt="MonkeyOne"></p>

# MonkeyOne

**Website: [monkeyone.eu](https://monkeyone.eu)**

A modern tray app for **OpenVPN** and **WireGuard** on Linux, written in Rust.
OpenVPN runs through OpenVPN 3 Linux (with password, one-time code and browser login), WireGuard through NetworkManager. Several connections can run at the same time, OpenVPN and WireGuard mixed. The app speaks English and German and follows the language of your system.

<p>
  <img src="docs/screenshots/main.png" width="260" alt="Main window with a connected profile">
  <img src="docs/screenshots/update.png" width="260" alt="Update notice">
  <img src="docs/screenshots/log.png" width="260" alt="Log">
</p>

## Installation

Fedora:

```bash
sudo dnf install ./monkeyone-*.x86_64.rpm
```

Debian 12 or later, Ubuntu 24.04 or later:

```bash
sudo apt install ./monkeyone_*_amd64.deb
```

OpenVPN profiles need **OpenVPN 3 Linux**. Debian 13 installs it along with the app. On Fedora it comes from Copr:

```bash
sudo dnf copr enable dsommers/openvpn3
sudo dnf install openvpn3-client
```

For Debian 12 and Ubuntu 24.04, follow the [OpenVPN wiki](https://community.openvpn.net/openvpn/wiki/OpenVPN3Linux).
WireGuard profiles run through NetworkManager and don't need it.

MonkeyOne starts in the tray from your next login, or right away from the app menu.

## Usage

- **Click the tray icon** to open the window with all profiles. The switch next to a profile connects and disconnects it.
- **"+"** or a double-click on an `.ovpn` file imports a profile
  (WireGuard `.conf` files are recognised by their content).
- **ⓘ** next to a profile opens its details: connect at login, forget passwords, remove.
- **Log** shows every step live: attempts, packets read and written, and in plain words what holds a connection up.
  Copy it when you ask for support. It names your servers, but no passwords or session tokens.
  For the details, MonkeyOne sets the OpenVPN 3 override `log-level` to 6 unless the profile already has one.
- Log file: `~/.local/state/monkeyone/monkeyone.log`

## Updates

Shortly after starting, and every six hours after that, MonkeyOne asks GitHub for the latest release, downloads the
matching package and compares it with `SHA256SUMS`. A notice then appears in the window. "Install" hands the package to
`apt` or `dnf`, the system asks for your password, and the app restarts. Connections stay up.
You can turn the check off in the app or with `auto_update = false` in `settings.toml`.

## WireGuard

WireGuard profiles run through **NetworkManager**, without root and without `wg-quick`.
MonkeyOne reads the wg-quick file (`[Interface]`/`[Peer]`) itself and creates a NetworkManager connection that does
**not** connect right away (unlike `nmcli connection import`). The interface name comes from the file name
(`wg0.conf` → `wg0`), otherwise from the profile name (`wg-berlin-office`).

- Full tunnel (`AllowedIPs = 0.0.0.0/0` / `::/0`) with `DNS =`: all DNS queries go through the tunnel (can be turned off).
- NetworkManager has no `PreUp`/`PostUp`/`SaveConfig` and the like. They are listed during import and ignored.
- WireGuard connections can't be paused. "Reconnect" disconnects and connects again.
- WireGuard connections that already exist in NetworkManager show up as well.
- For WireGuard, "Connected" means that the interface is up. The "Received" counter shows whether the server answers.

Settings (in the app under *WireGuard*, or in `~/.config/monkeyone/settings.toml`):

```toml
[wireguard]
enabled = true                  # show and manage WireGuard profiles
show_foreign = true             # also list connections that were not imported with MonkeyOne
dns_capture_full_tunnel = true  # full tunnel: send all DNS queries through the tunnel
dns_priority_full_tunnel = -50  # NetworkManager dns-priority (negative = exclusive)
dns_priority_split_tunnel = 50
nm_autoconnect = false          # let NetworkManager connect new profiles by itself
interface_prefix = "wg-"        # if the file name is not a valid interface name

[app]
auto_update = true              # look for new versions and download them
effects = true                  # animations and holiday greetings
```

## Command line

```
monkeyone             open the window (or show the running instance)
monkeyone --hidden    start in the tray only
monkeyone --quit      quit
monkeyone file.ovpn   import a profile (.ovpn or WireGuard .conf)
```

### niri / tiling WMs

For a floating window:

```kdl
window-rule {
    match app-id=r#"^monkeyone$"#
    open-floating true
    default-column-width { fixed 392; }
    default-window-height { fixed 720; }
}
```

## Building

```bash
./install.sh                    # locally, for your own user
packaging/build-rpm.sh          # SRPM + RPM in ~/rpmbuild
packaging/build-deb.sh          # .deb in target/debian (needs cargo-deb)
```

GitHub Actions builds and tests all packages for every pull request and installs them on Debian 12 and 13, Ubuntu 24.04
and Fedora. When `Cargo.toml` on `main` has a new version, it is released automatically. The release notes are in
`docs/releases/`.

## Made with the help of AI

MonkeyOne was made with the help of AI. The ideas, the decisions and the everyday testing come from a human.
Every version is checked automatically on Debian, Ubuntu and Fedora, and all of the code is open.

## Contributing

Bug reports, ideas and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).
Please report security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

AGPL-3.0-or-later (see `LICENSE`). Includes the Inter font (SIL OFL 1.1, `assets/fonts/Inter-LICENSE.txt`).
The packages contain the licenses of all Rust libraries in `THIRD-PARTY-LICENSES.txt`.

OpenVPN® is a registered trademark of OpenVPN Inc. "WireGuard" is a registered trademark of Jason A. Donenfeld.
MonkeyOne is an independent project and is not affiliated with either of them.
