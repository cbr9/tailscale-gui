# Tailscale GUI for Linux (Rust + GTK4 + Libadwaita)

A Wayland-native Linux desktop GUI and system tray client for **Tailscale** built with **Rust**, **GTK4**, **Libadwaita**, and **StatusNotifierItem (`ksni`)**, aiming for full feature parity with the official macOS and Windows Tailscale apps.

Talks directly to `tailscaled`'s LocalAPI over `/run/tailscale/tailscaled.sock` with real-time `watch-ipn-bus` updates — no CLI scraping required.

## Screenshots

*Captured from `tailscale-gui --demo` in both Dark and Light Libadwaita themes (automatically adapts to your GitHub theme).*

| Devices (LAN / Direct / DERP badges & SSH) | Exit Nodes & Mullvad VPN |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/devices-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/devices.png"><img alt="Devices" src="docs/screenshots/devices-dark.png"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/exit-nodes-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/exit-nodes.png"><img alt="Exit Nodes" src="docs/screenshots/exit-nodes-dark.png"></picture> |

| Taildrop (Send & Receive Files) | Serve & Funnel |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/taildrop-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taildrop.png"><img alt="Taildrop" src="docs/screenshots/taildrop-dark.png"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/serve-funnel-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/serve-funnel.png"><img alt="Serve & Funnel" src="docs/screenshots/serve-funnel-dark.png"></picture> |

## Features

- **Wayland-Native GTK4/Libadwaita UI & System Tray (`StatusNotifierItem` / D-Bus Menu)**
  - Native Wayland rendering with Libadwaita adaptive layout; system tray works on GNOME (with AppIndicator extension), KDE Plasma, Waybar, Hyprland, Sway, XFCE, and Cinnamon.
  - State-aware HiDPI dot-grid tray icons (Connected, Active Exit Node, Disconnected, Warning/Needs Login).
  - Nested submenus mirroring macOS & Windows: Connect/Disconnect, This Device (copy IP), Network Devices (My & Shared), Exit Nodes (None, Reconnect Last, Suggested, LAN Access, Run as Exit Node, **Favorite Exit Nodes**, and **All Exit Nodes…** opening the searchable picker), Taildrop one-click Save / Save All, Accounts switcher, Quick Preferences, Admin Console, and Quit.
  - Closing the window hides cleanly to the tray; `--minimized` starts directly in the tray.
- **Mullvad VPN & Favorite Exit Nodes**
  - Star any tailnet or Mullvad exit node to pin it to the top of the Exit Nodes tab and the system tray menu.
  - Automatic detection of Mullvad exit nodes (shown only when your tailnet has the Mullvad add-on) grouped by **Country (with flags) → City → Servers**.
  - Instant search/filter by country, city, or server hostname.
  - One-click **Best Available** per country or city, plus Tailscale's **Use Suggested Exit Node** API.
  - Full support for **Allow Local Network Access** and **Run as Exit Node** (`0.0.0.0/0` & `::/0`).
- **Taildrop (Send & Receive Files)**
  - Native GTK4 **drag-and-drop** zone, multi-file picker, and **CLI / Linux file-manager sharing** (`tailscale-gui --send <files...>` or right-click → *Open With Tailscale*, forwarded automatically to the running tray instance) with live transfer progress bars and history.
  - **Incoming Files** inbox with **Save**, **Save As…**, and **Dismiss** actions — plus **one-click Save & Save All** directly from the system tray menu.
  - Configurable download folder, desktop notifications, and **Auto-Accept Incoming Files** toggle.
- **Devices & Diagnostics**
  - "This Device" card with one-click copy for IPv4, IPv6, and MagicDNS FQDN.
  - Searchable device list with filters (All, Online, Exit Nodes, Subnet Routers).
  - Click any device for details (direct endpoint vs DERP relay, Rx/Tx traffic, subnets) and a live **Ping** button showing direct/DERP latency.
- **Fast User Switching (Accounts)**
  - Switch between multiple Tailscale profiles, add new accounts, remove profiles, and log out.
- **Full Preferences Parity**
  - Use Tailscale DNS, Use Tailscale Subnets, Allow Incoming Connections (Shields Up), Tailscale SSH, Auto-apply updates.
  - Advertise & remove custom CIDR subnet routes.
  - Start on Login (XDG autostart), Start Minimized, Desktop Notifications, and System/Light/Dark appearance.

## Prerequisites

### 1. Grant non-root operator access to `tailscaled`

Tailscale on Linux requires setting your user as the daemon operator so the GUI can toggle settings without `sudo`:

```bash
sudo tailscale set --operator=$USER
```

### 2. System libraries (for building from source — requires GTK ≥ 4.18 & Libadwaita ≥ 1.9)

**Ubuntu 26.04+ / Debian:**
```bash
sudo apt install libgtk-4-dev libadwaita-1-dev libdbus-1-dev pkg-config build-essential
```

**Fedora 44+:**
```bash
sudo dnf install gtk4-devel libadwaita-devel dbus-devel pkgconf-pkg-config gcc
```

**Arch Linux:**
```bash
sudo pacman -S gtk4 libadwaita dbus pkgconf base-devel
```

*(Optional for clipboard & notifications: `wl-clipboard` on Wayland or `xclip` on X11, and `libnotify` for `notify-send`.)*

## Installing on Nix / NixOS (Pre-Built Binaries)

The flake's default package (`packages.<system>.default` / `tailscale-gui-bin`) fetches the pre-built release binary from GitHub Releases for `x86_64-linux` and `aarch64-linux`, patches ELF paths via `autoPatchelfHook`, and wraps GTK4/Libadwaita runtime paths via `wrapGAppsHook4`.

### Run directly
```bash
nix run github:cbr9/tailscale-gui
# or demo mode:
nix run github:cbr9/tailscale-gui -- --demo
```

### Install into your profile
```bash
nix profile install github:cbr9/tailscale-gui
```

### NixOS / Home Manager (`flake.nix`)
```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    tailscale-gui.url = "github:cbr9/tailscale-gui";
  };

  outputs = { nixpkgs, tailscale-gui, ... }: {
    # Home Manager module (installs package + systemd user tray service):
    # imports = [ tailscale-gui.homeManagerModules.default ];
    # services.tailscale-gui.enable = true;

    # Or add directly to environment.systemPackages:
    # environment.systemPackages = [ tailscale-gui.packages.x86_64-linux.default ];
  };
}
```

*(A from-source package is also available as `github:cbr9/tailscale-gui#tailscale-gui-src`.)*

## Building & Running from Source

```bash
# Build and run in release mode
cargo build --release
./target/release/tailscale-gui

# Start minimized directly to the system tray
./target/release/tailscale-gui --minimized

# Try the full UI with simulated peers, Mullvad exit nodes, and Taildrop (no tailscaled needed)
cargo run -- --demo
```

### System Install & Autostart

```bash
sudo make install
systemctl --user enable --now tailscale-gui.service
```

## CI & Releases

- **CI** (`.github/workflows/ci.yml`): Runs `cargo test`, `cargo clippy`, and `cargo build --release` on every push/PR to `main`.
- **Releases** (`.github/workflows/release.yml`): Pushing a tag (`v*`) builds stripped release tarballs for `x86_64-linux` and `aarch64-linux`, publishes them to GitHub Releases, and generates `SHA256SUMS.txt` and `nix-sources.json` with Nix SRI hashes.

## Testing

```bash
cargo test
```
