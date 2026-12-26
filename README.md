# Tailscale GUI for Linux (Rust + GTK4 + Libadwaita)

A native Linux desktop GUI and system tray client for **Tailscale** built with **Rust**, **GTK4**, **Libadwaita**, and **StatusNotifierItem (`ksni`)**, aiming for full feature parity with the official macOS and Windows Tailscale apps.

Talks directly to `tailscaled`'s LocalAPI over `/run/tailscale/tailscaled.sock` with real-time `watch-ipn-bus` updates — no CLI scraping required.

## Features

- **Native Linux System Tray (`StatusNotifierItem` / D-Bus Menu)**
  - Works on GNOME (with AppIndicator extension), KDE Plasma, Waybar, Hyprland, Sway, XFCE, and Cinnamon.
  - State-aware HiDPI dot-grid tray icons (Connected, Active Exit Node, Disconnected, Warning/Needs Login).
  - Nested submenus mirroring macOS & Windows: Connect/Disconnect, This Device (copy IP), Network Devices (My & Shared), Exit Nodes (None, Suggested, LAN Access, Run as Exit Node, Personal, **Mullvad VPN → Country → City**), Taildrop shortcut, Accounts switcher, Quick Preferences, Admin Console, and Quit.
  - Closing the window hides cleanly to the tray; `--minimized` starts directly in the tray.
- **Mullvad VPN Exit Nodes**
  - Automatic detection of Mullvad exit nodes grouped by **Country (with flags) → City → Servers**.
  - Instant search/filter by country, city, or server hostname.
  - One-click **Best Available** per country or city, plus Tailscale's **Use Suggested Exit Node** API.
  - Full support for **Allow Local Network Access** and **Run as Exit Node** (`0.0.0.0/0` & `::/0`).
- **Taildrop (Send & Receive Files)**
  - Native GTK4 **drag-and-drop** zone and multi-file picker with live transfer progress bars and history.
  - **Incoming Files** inbox with **Save**, **Save As…**, and **Dismiss** actions.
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

### 2. System libraries (for building from source)

**Ubuntu / Debian:**
```bash
sudo apt install libgtk-4-dev libadwaita-1-dev pkg-config build-essential
```

**Fedora:**
```bash
sudo dnf install gtk4-devel libadwaita-devel pkgconf-pkg-config gcc
```

**Arch Linux:**
```bash
sudo pacman -S gtk4 libadwaita pkgconf base-devel
```

*(Optional for clipboard & notifications: `wl-clipboard` on Wayland or `xclip` on X11, and `libnotify` for `notify-send`.)*

## Building & Running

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

## Testing

```bash
cargo test
```
