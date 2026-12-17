# Settings roadmap (proposal, 2026-12-14)

The owner wants ValkyrieOS to be a feature-rich desktop. This list was drawn up by Claude Code (Opus 5.5) from what
Settings (`valkyrie-qt/src/settings/*.rs`), `valkyrie-core/src/config.rs` and Odin's `prefs.rs` already offer, and from
what `iso/packages.x86_64` ships. Track implementation status in `AGENTS.md`; items marked **queued** are proposals
only.

Sizes: **S** small, **M** medium, **L** large. **HW** = can only really be checked on real hardware; ship it as
"built, not tried" until it is. No GTK/GNOME pieces. Ask the owner before adding any new package.

## Top 10 by impact

1. **Notifications per app** now includes alert, pop-up, sound, priority and history rules. Rules remain editable
   after history is cleared. The centre supports search, critical-only filtering, expansion and per-app shortcuts.
   Do not disturb supports a timer, fullscreen apps and scheduled hours. History can expire after a chosen number
   of days. Runtime verification remains. **M**
2. **New "Windows & multitasking" page**: number of workspaces (fixed at 4 now), edge snapping on/off, snap gaps,
   title-bar double-click action, focus follows mouse, animation speed; window rules (Always on Top, all workspaces,
   open on a chosen screen/workspace, remembered size). Odin prefs. Partly **queued**. **L**
3. **Backup & recovery**: list system snapshots with Restore/Compare. `snapper` and `snap-pac` are on the ISO, so
   updates already take snapshots; there is no screen for them. **L**
4. **Custom keyboard shortcuts**: any keys run a command or open an app (today only built-in actions can be rebound,
   `shortcuts_page.rs`, Odin `binds.rs`). **M**
5. **Sound**: output device per app, microphone level meter, Bluetooth headset mode (high quality / headset),
   balance; an equalizer needs EasyEffects (not on the ISO) or a PipeWire filter-chain. **M**
6. **Privacy & sharing page**: which apps used camera/microphone and when (PipeWire), screen-sharing history (Run 19),
   clipboard history exclusions and auto-clear; turn SSH (`openssh`, on the ISO) and network file sharing (`samba`,
   on the ISO) on and off. Partly **queued**. **M**
7. **Appearance**: interface and monospace fonts, icon and pointer themes, window corner roundness, blur strength,
   automatic light/dark at sunset, dock position (left/right/bottom) and auto-hide. Wallpaper now supports timed
   per-desktop slideshows, silent video loops and a searchable Wallpaper Engine library with favorites. Scene
   and web projects require optional players. GUI and VM validation remain open. **M**
8. **Gaming page**: GameMode default (on the ISO), MangoHud presets (on the ISO), CPU scheduler choice from
   `scx-scheds` (on the ISO), VRR only for full-screen games, allow tearing in games. **M, HW**
9. **Default apps by file type**: Settings > Default Applications accepts any MIME type in addition to the fixed common
   categories and can reset the user override to the system default. Implemented; Settings UI verification remains.
   **M**
10. **Display**: Settings > Display already exposes Odin's 0°, 90°, 180° and 270° rotation controls. Night light from
    sunset to sunrise worked out from the time zone (no location service) and scaling for X11 apps (Steam) remain.
    **S–M, HW**

## Existing pages: what to add

- **Wi-Fi & Internet**: tethering (USB/Bluetooth phone), hotspot (`nmcli`), randomised MAC addresses, per-network DNS
  and metered flag, proxy. VPN import exists; check that WireGuard/OpenVPN NetworkManager plugins are actually
  installed (`wireguard-tools`, `networkmanager-openvpn` are not listed explicitly). **M**
- **Bluetooth**: battery level of devices, rename a device, receive files from a phone. **S–M, HW**
- **Power**: power saving automatically on battery, low-battery action, dim before the screen turns off, keyboard
  backlight, hibernate (needs swap). Charge limit exists. **M, HW**
- **Keyboard**: a configurable Compose key is available in Settings > Keyboard. Num Lock on at login, layout remembered
  per window, and fcitx5 candidate options (fcitx5 on the ISO) remain open. Hardware/runtime check is pending. **S–M**
- **Mouse & touchpad**: scroll speed, middle-click paste on/off, edge scrolling, assignable gestures (the three-finger
  swipe is fixed now). **M, HW**
- **Accessibility**: sticky/slow/bounce keys, magnifier (Odin), colour filters, bigger text cursor; an on-screen
  keyboard needs a new package. **Queued.** **M–L**
- **Users**: automatic login, guest account, standard/administrator account type, fingerprint enrolment (`fprintd` is
  on the ISO; the Fingerprint row does little now). **M, HW**
- **Updates**: automatic checks with a notification, automatic Flatpak updates, Flatpak update history, and keeping or
  removing old kernels. Settings > Updates now shows the 10 most recent completed pacman transactions from the local
  log, including a compact list of changed packages, plus the 10 most recent Flatpak app/ref changes from the last 90
  days in the system and user installations. Automatic update checks and Flatpak updates remain open. **M**
- **Storage**: Settings > Storage can scan common personal folders for files at least 100 MiB and open the selected
  result in Files. Disk health still needs `smartmontools`, which is not on the ISO. **M**
- **Dock**: icon-size slider (24–56 px), same-app window grouping with hover previews, and optional auto-hide are
  implemented; runtime verification remains open. Choosing the screen/edge is still missing. System-tray icon visibility
  and hidden-icon overflow are implemented. **M**
- **Date & time**: 12/24-hour time and optional seconds are available for the taskbar clock; the calendar's first day
  can follow the system locale or start on Sunday/Monday, and it can show a second time zone. Implemented; runtime
  check pending.
- **About**: computer-name editing and copying software/hardware details are implemented. **Checked:** Settings code
  and copy-data path are present; runtime UI check remains. **S**

## New pages

- **Firmware**: device firmware updates; needs `fwupd` (not on the ISO). **M, HW**
- **Firewall**: on/off and allowed apps; needs `ufw` (not on the ISO). **M**
- **Phone**: KDE Connect (Qt, not on the ISO). **M**
- **Startup & background apps**: startup apps exist; add which apps keep running in the background. Partly
  **queued**. **S**

## Suggested start

Per-app notifications and the Windows & multitasking page: the owner would notice both every day. Then custom
shortcuts and Backup & recovery.
## Implemented: Quick Settings tile customization (2026-12-15)

Settings > Quick Settings now lets the user hide/show the Wi-Fi, Bluetooth, Night light, Do not disturb and Power mode
tiles and move visible tiles up/down. The selected visible order is stored in `quick_tiles` in the existing
`settings.conf`; old configs default to all five tiles in the original order. Invalid IDs and duplicates are ignored.
Changes apply the next time the resident Quick Settings panel opens. The panel's non-tile controls stay available.

- **Checked:** `valkyrie-core` offline locked `cargo check` passed. No tests were run.
- **Not checked:** Qt build (the build process exited/disappeared without a result in this environment), QML lint,
  Settings interaction, rebuilt ISO, VM or hardware. Owner should rebuild and exercise hide/show, reorder, persistence,
  empty-tile layout and existing network/Bluetooth drawers before publishing.
