# Settings roadmap (proposal, 2026-12-14)

The owner wants ValkyrieOS to be a feature-rich desktop. This list was drawn up by Claude Code (Opus 5.5) from what
Settings (`valkyrie-qt/src/settings/*.rs`), `valkyrie-core/src/config.rs` and Odin's `prefs.rs` already offer, and from
what `iso/packages.x86_64` ships. Track implementation status in `AGENTS.md`; items marked **queued** are proposals
only.

Sizes: **S** small, **M** medium, **L** large. **HW** = can only really be checked on real hardware; ship it as
"built, not tried" until it is. No GTK/GNOME pieces. Ask the owner before adding any new package.

## Top 10 by impact

1. **Notifications per app**: allow, pop-ups, sounds, priority for each app; a Do not disturb schedule. Per-app
   master block, pop-up, sound and urgency controls, an opt-in fullscreen rule, and a daily local-time schedule are
   implemented. Blocked apps remain in history but do not alert; critical ones otherwise show through DND and
   per-app pop-up suppression. Runtime verification remains. **M**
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
   automatic light/dark at sunset, dock position (left/right/bottom) and auto-hide. **M**
8. **Gaming page**: GameMode default (on the ISO), MangoHud presets (on the ISO), CPU scheduler choice from
   `scx-scheds` (on the ISO), VRR only for full-screen games, allow tearing in games. **M, HW**
9. **Default apps by file type**: any MIME type, not only the 8 fixed categories (`desktop_pages.rs::default_apps`).
   **Queued.** **M**
10. **Display**: rotation (Odin supports it; Settings has no control), night light from sunset to sunrise worked out
    from the time zone (no location service), scaling for X11 apps (Steam). **S–M, HW**

## Existing pages: what to add

- **Wi-Fi & Internet**: tethering (USB/Bluetooth phone), hotspot (`nmcli`), randomised MAC addresses, per-network DNS
  and metered flag, proxy. VPN import exists; check that WireGuard/OpenVPN NetworkManager plugins are actually
  installed (`wireguard-tools`, `networkmanager-openvpn` are not listed explicitly). **M**
- **Bluetooth**: battery level of devices, rename a device, receive files from a phone. **S–M, HW**
- **Power**: power saving automatically on battery, low-battery action, dim before the screen turns off, keyboard
  backlight, hibernate (needs swap). Charge limit exists. **M, HW**
- **Keyboard**: Compose key, Num Lock on at login, layout remembered per window, fcitx5 candidate options (fcitx5 on
  the ISO). **S–M**
- **Mouse & touchpad**: scroll speed, middle-click paste on/off, edge scrolling, assignable gestures (the three-finger
  swipe is fixed now). **M, HW**
- **Accessibility**: sticky/slow/bounce keys, magnifier (Odin), colour filters, bigger text cursor; an on-screen
  keyboard needs a new package. **Queued.** **M–L**
- **Users**: automatic login, guest account, standard/administrator account type, fingerprint enrolment (`fprintd` is
  on the ISO; the Fingerprint row does little now). **M, HW**
- **Updates**: automatic checks with a notification, automatic Flatpak updates, update history (on the ideas list),
  keep/remove old kernels. **M**
- **Storage**: disk health (needs `smartmontools`, not on the ISO), large files and cleanup view (partly on the ideas
  list). **M**
- **Dock**: size slider, auto-hide, which screen it is on, group windows of one app. System-tray icon visibility and
  hidden-icon overflow are now implemented; dock sizing/position and app grouping remain. **M**
- **Date & time**: 12/24-hour time and optional seconds are available for the taskbar clock; the calendar's first day
  can follow the system locale or start on Sunday/Monday, and it can show a second time zone. Implemented; runtime
  check pending.
- **About**: editable computer name, "Copy system info" for bug reports. **S**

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
