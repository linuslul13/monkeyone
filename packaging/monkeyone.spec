%global debug_package %{nil}

Name:           monkeyone
Version:        1.0.3
Release:        1%{?dist}
Summary:        Tray app for OpenVPN and WireGuard tunnels

# Code: AGPL-3.0-or-later; bundled Inter font: OFL-1.1; vendored crates: MIT/Apache-2.0 and others
License:        AGPL-3.0-or-later AND OFL-1.1 AND MIT AND Apache-2.0 AND BSD-2-Clause AND BSD-3-Clause AND BSL-1.0 AND CC0-1.0 AND CDLA-Permissive-2.0 AND ISC AND MPL-2.0 AND Unicode-3.0 AND Zlib
URL:            https://github.com/linuslul13/monkeyone
Source0:        %{name}-%{version}.tar.gz
Source1:        %{name}-%{version}-vendor.tar.xz

ExclusiveArch:  x86_64 aarch64
BuildRequires:  cargo >= 1.80
BuildRequires:  rust >= 1.80
BuildRequires:  gcc
BuildRequires:  python3
BuildRequires:  desktop-file-utils

# OpenVPN3 D-Bus services. Not in Fedora itself (Copr: dsommers/openvpn3),
# and WireGuard works without them.
Recommends:     openvpn3-client
# Loaded at runtime via dlopen (winit / wgpu)
Requires:       libxkbcommon
Requires:       libwayland-client
Requires:       libwayland-egl
Requires:       mesa-libEGL
Requires:       hicolor-icon-theme
Requires:       ca-certificates
Recommends:     mesa-vulkan-drivers
Recommends:     libX11
Recommends:     libXcursor
Recommends:     libXi
Recommends:     libxkbcommon-x11
# WireGuard profiles (D-Bus)
Recommends:     NetworkManager
# File picker for importing profiles, password storage, notifications
Recommends:     xdg-desktop-portal
Recommends:     (gnome-keyring or kwalletmanager or keepassxc)
Recommends:     xdg-utils

# Both would answer the password prompts of the same OpenVPN sessions
Conflicts:      openvpn3-indicator

%description
MonkeyOne is a tray application for VPNs,
written in Rust. It lists your OpenVPN3 profiles, connects and disconnects
them, asks for credentials (optionally stored in the Secret Service
keyring), shows live traffic statistics and a connection log, and can
connect automatically at login. WireGuard profiles (wg-quick files) are
imported into and managed through NetworkManager.

%prep
%autosetup -n %{name}-%{version}
tar -xJf %{SOURCE1}
mkdir -p .cargo
cat > .cargo/config.toml <<CFG
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
CFG

%build
export CARGO_HOME=$PWD/.cargo-home
# Fedora's flags ask for full debug info and one codegen unit. No debug package is
# built, so that only makes the build several times slower.
# Keep the local build directory (user name, paths) out of the binary
export RUSTFLAGS="${RUSTFLAGS:-} -Cdebuginfo=0 -Ccodegen-units=16 --remap-path-prefix=$PWD=/build/%{name}-%{version}"
cargo build --release --offline --locked
python3 packaging/licenses.py --offline

%install
install -Dm755 target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dm644 assets/%{name}.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{name}.svg
for s in 16 22 24 32 48 64 128 256; do
  install -Dm644 assets/icons/${s}x${s}/%{name}.png %{buildroot}%{_datadir}/icons/hicolor/${s}x${s}/apps/%{name}.png
done
install -Dm644 assets/%{name}.desktop %{buildroot}%{_datadir}/applications/%{name}.desktop
install -Dm644 assets/%{name}-autostart.desktop %{buildroot}%{_sysconfdir}/xdg/autostart/%{name}.desktop
install -Dm644 assets/fonts/Inter-LICENSE.txt %{buildroot}%{_licensedir}/%{name}/Inter-LICENSE.txt
install -Dm644 target/THIRD-PARTY-LICENSES.txt %{buildroot}%{_licensedir}/%{name}/THIRD-PARTY-LICENSES.txt

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{name}.desktop

%files
%license %{_licensedir}/%{name}/Inter-LICENSE.txt
%license %{_licensedir}/%{name}/THIRD-PARTY-LICENSES.txt
%doc README.md
%license LICENSE
%{_bindir}/%{name}
%{_datadir}/applications/%{name}.desktop
%{_datadir}/icons/hicolor/scalable/apps/%{name}.svg
%{_datadir}/icons/hicolor/*/apps/%{name}.png
%config(noreplace) %{_sysconfdir}/xdg/autostart/%{name}.desktop

%changelog
* Sat Dec 26 2026 Linus <97615041+linuslul13@users.noreply.github.com> - 1.0.3-1
- Passwords are saved under the name MonkeyOne

* Sat Dec 26 2026 Linus <97615041+linuslul13@users.noreply.github.com> - 1.0.2-1
- Window no longer freezes on NVIDIA with Wayland, clearer update search

* Sat Dec 26 2026 Linus <97615041+linuslul13@users.noreply.github.com> - 1.0.1-1
- Live log with every step, plain-word hints, links under About

* Sat Dec 26 2026 Linus <97615041+linuslul13@users.noreply.github.com> - 1.0.0-1
- First release
