# Run 10: Plasma-Inspired Settings, Tray Popups, Display/Wallpaper UX & Bottom-Right Notifications

*Added 2026-12-12 from the owner's KDE Plasma 6.8.4 reference screenshots and live ValkyrieOS hardware feedback.*

## Goal

Adopt the ergonomics, structure, and polish of KDE Plasma 6.8.4 across six key desktop areas—while keeping
**ValkyrieOS's own Nordic frosted-glass visual identity** (`Shell { id: look }`, `look.windowOpacity`, `look.accent`,
Inter typography, zero GTK/GNOME dependencies, pure Rust + `cxx-qt 0.10` + QML)—and fix desktop notification placement
and Steam notification handling.

Because this run touches multiple subsystems (`valkyrie-core`, `valkyrie-qt`, `odin-wm`, and optionally
`xwayland-satellite-valkyrie`), execute it in **four verifiable batches (10A–10D)**. Keep existing `valkyrie-core`
shared logic clean so Quick Settings, Settings, and Tray Popups share backends rather than duplicating CLI/D-Bus code.

---

## Batch 10A: Notifications — Bottom-Right Placement & Steam Notifications

### Owner report
- **Discord / D-Bus notifications:** appear in the notification centre (`NoticeCentre.qml`), but pop up in the
  **top-right** corner instead of the **bottom-right**.
- **Steam notifications:** pop up in the **middle of the screen** and **do not appear** in the notification centre.

### Root causes (verified in current code)
1. **`popup_corner` default is `"top-right"`** (`valkyrie-core/src/config.rs:74`). `Notify.qml` already supports
   `bottom-right` (`AnchorBottom | AnchorRight`), so changing the default immediately moves D-Bus toasts once
   bottom-edge clearance above the taskbar is verified.
2. **Steam draws its own X11 toast windows** (`notificationtoasts_*_desktop`, `WM_CLASS = "steam"`, often
   `_NET_WM_WINDOW_TYPE_NOTIFICATION` / X11 `USPosition` aimed at bottom-right) instead of calling
   `org.freedesktop.Notifications`. Under `xwayland-satellite` → `odin-wm`, Wayland `xdg_toplevel` carries no absolute
   screen position, so Odin centers new floating toplevels in the middle of the screen, and `valkyrie-notify` never sees
   them.

### Implementation plan
1. **Default corner → bottom-right (`valkyrie-core/src/config.rs`, `valkyrie-qt/qml/Notify.qml`):**
   - Change `Settings::default().popup_corner` from `"top-right"` to `"bottom-right"`.
   - For existing user configs (`~/.config/valkyrie/settings.conf`), check whether `popup_corner` was explicitly chosen
     by the user vs. written by defaults; at minimum ensure fresh installs and Settings → Notifications default to
     `Bottom right` (and document/offer one-click reset or migrate untouched default if cleanly detectable).
   - **Taskbar clearance in `Notify.qml`:** `Notify.qml` uses `LayerShell.Window.LayerOverlay`. Verify in QEMU/KVM
     whether Odin offsets `LayerOverlay` by the bottom taskbar's exclusive zone or overlays it; if it overlays the
     taskbar, add bottom margin clearance (`dockHeight + 12`, or place toasts on `LayerTop` with `exclusionZone: 0` so
     Odin's exclusive zone keeps them cleanly above the taskbar while still above normal windows).
   - **Stacking order:** When `atTop === false` (bottom-anchored), stack popups cleanly above the bottom margin so new
     toasts grow upward smoothly without clipping or jumping.
2. **Steam (and X11 notification) window placement & non-focus-stealing (`odin-wm/`, `pkgbuilds/xwayland-satellite-valkyrie/`):**
   - Inspect a live Steam toast window (on the owner's laptop or via a synthetic X11 `_NET_WM_WINDOW_TYPE_NOTIFICATION`
     / `notificationtoasts_*` test window in the VM) to capture exact `app_id`, `title`, X11 window type, and
     override-redirect vs. toplevel state.
   - In `odin-wm` (and `xwayland-satellite-valkyrie` if `_NET_WM_WINDOW_TYPE_NOTIFICATION` needs forwarding):
     - Recognize notification-class X11/Wayland toast windows (e.g., Steam `notificationtoasts_*` / notification type).
     - Place them at the **bottom-right above the taskbar** (respecting the configured `popup_corner` when possible,
       defaulting to bottom-right), clamped inside the active/primary output's usable area.
     - Keep them **floating above normal windows**, **never steal keyboard focus** when mapped (critical during games
       and typing), and **exclude them from the taskbar window list, Alt-Tab switcher, and Overview**.
3. **Notification Centre integration for Steam:**
   - Check whether Steam's Linux client exposes any native D-Bus notification option/flag or clean event source so
     Steam notifications can also be recorded in `valkyrie-notify` (`NoticeCentre.qml` / `notifications.json`).
   - If Steam's proprietary CEF client strictly renders its own X11 toast with no native `org.freedesktop.Notifications`
     path, report clearly what works natively (bottom-right, non-focus-stealing, on top) and whether any clean opt-in
     bridge exists without brittle screen-scraping or touching private credentials.

### Verification (10A)
- Send test notifications via `notify-send` in QEMU/KVM: confirm they appear at **bottom-right above the taskbar**,
  stack upward cleanly, and appear in the Notification Centre.
- Spawn a synthetic X11 `notificationtoasts_1_desktop` / `_NET_WM_WINDOW_TYPE_NOTIFICATION` window under
  `xwayland-satellite` in QEMU/KVM: confirm it lands at **bottom-right above the taskbar**, does **not** steal focus
  from a focused window, and does **not** show up in the taskbar or switcher.
- Real Discord + Steam verification on the owner's laptop after packaging.

---

## Batch 10B: Dedicated Taskbar Tray Popups (Networks, Audio Volume, Clipboard)

*Reference: KDE Plasma 6.8.4 `Networks`, `Audio Volume`, and `Clipboard` tray applets.*

### Current state vs. target
Currently in `valkyrie-qt/qml/Taskbar.qml`, clicking Volume, Wi-Fi, Bluetooth, or Battery all open the single combined
`valkyrie-quick` panel, and Clipboard (`valkyrie-clipboard`) is a full-screen centered overlay triggered only via
`Super+V`.

Target behavior:
- Clicking **Volume**, **Network**, or **Clipboard** in the taskbar system tray opens a **dedicated, tray-anchored
  frosted-glass popup** right above the taskbar (`AnchorBottom | AnchorRight` with margin above the bar, smooth fade +
  slight slide-up).
- Clicking another tray icon switches popups cleanly (only one tray popup open at a time, single-instance toggle on
  re-click).
- Clicking **Battery / Bluetooth / Quick Settings** can still open Quick Settings (with Bluetooth drawer, Brightness,
  Power profiles, Night Light, DND).
- **Shared tray popup chrome (`TrayPopup.qml` reusable component):**
  - Top header bar: optional `< Back` button (for sub-views), bold title (`Networks`, `Audio Volume`, `Clipboard`),
    action icon buttons on the right:
    - **Settings** icon (`emblem-system-symbolic` / sliders) → opens `valkyrie-settings <page>` and closes popup
      (unless pinned).
    - **Pin** icon (`window-pin-symbolic`) → toggles `pinned`; when pinned, clicking outside does not auto-close the
      popup.
  - Translucent Nordic glass background (`look.alpha(look.bg, look.windowOpacity)`), rounded corners (`radius: 16`),
    subtle border (`look.alpha(look.accent, 0.30)`), keyboard `Escape` to close.

### 10B.1 — Networks Tray Popup (`Networks`)
- **Top control bar (below header):**
  - Wi-Fi power toggle switch (with Wi-Fi icon).
  - Airplane mode toggle switch (with airplane icon).
  - Hotspot toggle button (enabled when Wi-Fi adapter supports AP mode via `nmcli`, greyed out with tooltip otherwise).
  - Live `Search...` filter box filtering available & connected networks in real time.
- **Section 1 — `Connected`:**
  - Shows active Wired and Wi-Fi connections.
  - Each row shows connection type/signal+lock icon, SSID / connection name, **live throughput line**
    (`↓ 12.4 KB/s, ↑ 1.8 KB/s`, sampled every 1 s from `/sys/class/net/<iface>/statistics/{rx,tx}_bytes` only while
    popup is open), a **`Disconnect`** button, and an expandable **`⌄` chevron**.
  - Expanding `⌄` reveals connection details: IPv4/IPv6 address, gateway, link speed / Wi-Fi band & frequency,
    signal %, MAC address, and (when in captive-portal state) an `Open sign-in page` button (reusing
    `valkyrie_core::connectivity`).
- **Section 2 — `Available`:**
  - Lists nearby Wi-Fi networks sorted by signal strength (with signal strength + lock icons).
  - Each row has a **`Connect`** button and expandable **`⌄` chevron** (security type, frequency, signal %).
  - Clicking `Connect` on an unsaved secured network opens an **inline password field** inside that row (with show/hide
    eye toggle and Connect/Cancel) so the user never leaves the popup.
- **Backend:** Extend `valkyrie-core/src/wifi.rs` + `valkyrie-core/src/quick.rs` (off-thread `nmcli` + `/sys/class/net`
  byte counters; zero UI-thread blocking).

### 10B.2 — Audio Volume Tray Popup (`Audio Volume`)
*Coordinates directly with Run 9 item 4: share one clean PipeWire/PulseAudio audio-control module in `valkyrie-core` so
both this popup and any Quick Settings volume drawer stay in sync.*
- **Header:** `Audio Volume`, overflow menu (`⋮` / hamburger: toggle virtual devices, mute all), Settings button
  (`valkyrie-settings sound`), Pin button.
- **Two tabs:** **`Devices`** | **`Applications`** (with crisp bottom accent indicator bar on active tab).
- **`Devices` tab:**
  - Grouped into **`Output Devices`** (Playback) and **`Input Devices`** (Recording).
  - Each device card/row contains:
    - **Radio button** to select the default output/input device (`pactl set-default-sink` / `set-default-source`, or
      `wpctl set-default`).
    - Friendly device description (e.g. `HyperX QuadCast S Digital Stereo`, `Built-in Audio Analog Stereo`).
    - `⋮` menu button (switch active port/profile if multiple exist, e.g. Headphones vs Speakers).
    - Mute toggle icon button (reflects muted/low/med/high or mic-muted state).
    - **Smooth `LevelSlider` with embedded live peak-level VU meter** (subtle accent/cyan fill inside the track showing
      real-time audio activity while the popup is open, sampled via PipeWire/PulseAudio monitor stream off-thread,
      stopped cleanly when popup closes).
    - Numeric percentage readout (`71%`, `100%`, up to `150%` when boost enabled).
    - **`Test...` button** (plays stereo left/right test chimes for output devices, or opens quick mic loopback/level
      check for input devices).
- **`Applications` tab:**
  - Lists active playback and recording streams (`pactl -f json list sink-inputs` / `source-outputs`: e.g. Firefox,
    Discord, Steam, Bragi, Freyja) with resolved app icon + name.
  - Per-app mute toggle, smooth volume slider (with live peak bar), and **output device selector** to move an app's
    audio stream to a different output (`pactl move-sink-input`).
  - Empty state: friendly `"No applications are currently playing or recording audio"`.
- **Footer bar:**
  - **`Raise maximum volume`** toggle switch (unlocks slider ceiling from `100%` to `150%`, persisted in
    `settings.conf` as `audio_overamplification=true/false`).

### 10B.3 — Clipboard Tray Icon & Popup (`Clipboard`)
- **Taskbar tray icon:** Add a Clipboard `BarButton` (`edit-paste-symbolic` / clipboard icon) to `Taskbar.qml`'s right
  tray (configurable visibility in Settings → Taskbar, enabled by default).
- **Popup layout:**
  - Header: `Clipboard`, **Clear History** broom icon button, Settings button, Pin button.
  - Live **`Search...`** bar right under the header (auto-focused when opened).
  - Scrollable history list backed by existing `valkyrie-qt/src/clipboard.rs` (`cliphist` + off-thread image decoding):
    - **Image entries** render crisp **inline image thumbnails** (preserving aspect ratio, capped height ~120–160 px,
      subtle rounded frame) just like Plasma's Klipper!
    - **Text / URL entries** render clean wrapped previews (2–3 lines max) with subtle selection/hover highlight.
    - Hover / row actions: click to copy back to clipboard (`wl-copy`) & dismiss (unless pinned); subtle delete-item
      `×` button and optional pin/star favorite entry.
- **`Super+V` shortcut:** Opens the same Clipboard popup cleanly (or keeps centered overlay if preferred; reusing the
  same rich thumbnail list model guarantees parity).

### Verification (10B)
- VM test all three tray icons: click to open above taskbar, click again to toggle closed, switch directly between
  Networks ↔ Volume ↔ Clipboard, test Pin button, test Settings jump button, test Escape key.
- Networks: verify connected Ethernet/Wi-Fi throughput updates, details `⌄` expands, search filters, disconnect/connect
  works.
- Volume: verify default sink/source switching via radio button, smooth slider dragging + `Raise maximum volume` to
  150%, active app appearing under `Applications` tab while playing audio (`pw-play` / `valkyrie-music`), and live
  peak meter moving without CPU spin when closed.
- Clipboard: copy text + copy a PNG screenshot (`wl-copy < shot.png`), open tray Clipboard popup, verify thumbnail
  renders cleanly, search filters text items, clicking re-copies, Clear History wipes list.

---

## Batch 10C: System Settings Grouped Sidebar & Desktop/Wallpaper Overhaul

*References: KDE Plasma 6.8.4 System Settings left sidebar & Desktop Folder Settings → Wallpaper.*

### 10C.1 — System Settings (`Frigg`) Grouped Navigation & Sub-Pages
Refactor `valkyrie-qt/src/settings.rs` and `valkyrie-qt/qml/Settings.qml` from a single flat 22-item list into a
clean, grouped, searchable navigation sidebar:

- **Top bar of sidebar:** `Search...` input (filters pages, sub-pages, and matching setting keywords live) + compact
  menu button (e.g. "Reset sidebar" / "About Frigg").
- **Pinned top entry:** **`Quick Settings`** overview page (cards/shortcuts for Theme, Wallpaper, Window Opacity,
  Display Scale, Night Light, Default Browser, System Updates, and About).
- **Categorized sections with uppercase/bold muted headers + subtle horizontal divider lines:**
  1. **Input & Output**
     - Mouse & Touchpad
     - Keyboard `>` *(sub-pages: Keyboard Layout & Repeat, Shortcuts, Input Methods)*
     - Sound
     - Display & Monitor `>` *(sub-pages: Display Configuration, Night Light, Screen Edges)*
     - Accessibility
  2. **Connected Devices**
     - Bluetooth *(includes an **inline on/off toggle switch** right on the sidebar row!)*
     - Printers
     - Disks & Storage
  3. **Networking**
     - Wi-Fi & Internet
  4. **Appearance & Style**
     - Wallpaper *(promoted to its own dedicated page!)*
     - Colors & Themes *(Theme, Accent colour, Window opacity)*
     - Text & Fonts *(text scale, font choices — can link/share with Accessibility)*
     - Animations *(reduce motion, compositor animation toggles)*
  5. **Apps & Windows**
     - Default Applications
     - Startup Apps
     - Notifications
     - Window Management `>` *(Taskbar, Desktop & Window behavior)*
  6. **Workspace**
     - General Behavior
     - Search
  7. **Security & Privacy**
     - Login Screen *(SDDM theme/avatar sync)*
     - Screen Locking *(idle timeout, lock screen options)*
     - Keyring & Privacy *(Recent files, Trash auto-empty, Secure Boot status)*
  8. **Language & Time**
     - Language & Region
     - Date & Time
  9. **System**
     - Power & Battery
     - Users
     - Updates
     - About
- **Drill-down sub-sidebar (`>`):** Clicking a parent with sub-pages (like `Display & Monitor >`) transitions the
  sidebar into that category's sub-pages with a `< Display & Monitor` back header (matching Screenshot 4), while
  keeping Search accessible.
- **No lost settings:** Every single existing control across all 22 current pages (`appearance.rs`, `display_page.rs`,
  `system_pages.rs`, `input_pages.rs`, `desktop_pages.rs`, `account_pages.rs`, `shortcuts_page.rs`, `about_page.rs`)
  must remain reachable and preserve its existing CLI deep-links (`valkyrie-settings network`, `power`, `users`,
  `sound`, `display`, `wallpaper`, etc. — add aliases where pages split!).

### 10C.2 — Desktop & Wallpaper Configuration (Plasma-Style)
Upgrade both Settings → **Wallpaper** and right-click Desktop → **Configure Desktop and Wallpaper...**:
- **Entry points:**
  - Settings → Appearance & Style → **Wallpaper**.
  - Desktop right-click menu → **Configure Desktop and Wallpaper...** opens a focused Desktop Settings window (or
    opens Settings directly on Desktop/Wallpaper with a compact left icon rail: `Wallpaper`, `Icons`, `Mouse Actions`,
    `Location/Filter`).
- **Top centered form controls:**
  - `Desktop`: `All desktops` / `Desktop 1`..`Desktop 4` (preserves Run 4's per-desktop wallpaper support, plus "Same
    as all desktops" when on a specific desktop).
  - `Wallpaper type`: `Image` / `Slideshow` / `Time of day (Dynamic)` (backed by `valkyrie_core::wallpaper::Source` so
    future `Bing Daily` and `Wallpaper Engine` providers drop straight into this dropdown without redesigning the UI).
  - `Positioning`: `Scaled and cropped` (Fill) / `Scaled` (Fit) / `Centered` / `Tiled` / `Stretched` — persist
    `wallpaper_mode=` in `settings.conf` and wire into `valkyrie-desktop` / wallpaper drawing!
  - `Switch dynamic wallpapers`: `Based on time of day` / `Based on light or dark theme`.
- **`Images` gallery section:**
  - Section header with **`+ Add Image...`** and **`+ Add Folder...`** buttons on the right (opening native Qt/portal
    file/folder picker; custom folders still removable).
  - Responsive multi-column **16:9 thumbnail grid** (4–6 columns depending on window width) with smooth async image
    loading (`asynchronous: true`, `sourceSize` capped to thumbnail dimensions so large 4K/5K wallpapers never lag or
    eat RAM!).
  - Each tile displays: rounded 16:9 preview, filename/title centered below (+ optional author subtitle if metadata
    exists), crisp accent selection border on active wallpaper, and hover corner button(s) (`Open containing folder`,
    and `Remove` for user-added images).
- **Bottom action bar (when opened as Desktop Settings dialog):** `OK` / `Apply` / `Cancel` (instant apply optional
  inside main Settings window, explicit Apply/OK/Cancel in dialog mode).
- **Desktop `Icons` & `Mouse Actions` tabs (in Desktop Settings):**
  - Icon size (Small / Medium / Large), grid spacing, default sort order, show/hide Home / Trash / Mounted drives on
    desktop, and middle-click / scroll desktop action preferences.

### Verification (10C)
- Verify all Settings sidebar groups, inline Bluetooth toggle, `>` sub-page drill-down + `<` back navigation, live
  search matching both pages and sub-pages, and existing deep-links (`valkyrie-settings users`, `power`, `network`,
  `sound`, `display`).
- Verify Wallpaper grid loads fast with `sourceSize` thumbnails, switching Positioning mode (`Scaled and cropped`,
  `Centered`, `Scaled`, `Tiled`) visibly changes wallpaper rendering, adding a custom folder/image works, and
  per-desktop wallpaper switching still works with `Super+1..4`.

---

## Batch 10D: Display & Monitor Configuration Overhaul

*Reference: KDE Plasma 6.8.4 `Display & Monitor` → `Display Configuration`.*

### Sub-sidebar
Under `Display & Monitor`:
- **`Display Configuration`** (main page below)
- **`Night Light`** (warmth temperature, schedule / sunset-to-sunrise, preview toggle)
- **`Screen Edges`** (top-edge maximize snap, left/right half-tile snap, optional hot corners for Overview / Desktop)

### `Display Configuration` UI & Backend (`valkyrie-qt/src/settings/display_page.rs`, `SettingsSpecial.qml`, `valkyrie-core/src/displays.rs`, `odin-wm/src/display.rs`)
1. **Monitor Model Names (EDID) & Numbered Badge Strip:**
   - Extend `odin-wm/src/display.rs` (`odin-displays` runtime state) to emit each output's EDID make/model string
     (e.g. `Lenovo Group Limited G27q-30`, falling back to connector title like `HDMI (HDMI-A-1)` when absent),
     logical `(x, y)` coordinates, and supported VRR/tearing capabilities.
   - Top horizontal **monitor tab strip**: one tab per detected monitor with a distinct colored numbered pill (`1`, `2`,
     `3`, …) and model name. Clicking a tab selects that monitor's settings below.
   - **`Identify Screens`** button in the top-right header: spawns brief (~3 s) non-interactive `LayerOverlay` badges
     on every connected output showing its large colored badge number, model name, and resolution so multi-monitor
     users immediately know which physical screen is `1`, `2`, or `3`.
2. **Interactive Draggable Monitor Arrangement Canvas:**
   - Replace the static non-draggable preview box in `display_page.rs` / `SettingsSpecial.qml` with a **draggable,
     snappable arrangement canvas**:
     - Draws each enabled monitor scaled proportionally with its colored badge number, model name, resolution
       (`2560 × 1440`), and accent bottom bar on the selected/primary display.
     - Drag any monitor rectangle to reposition it freely relative to the others (snapping cleanly to adjacent edges and
       aligned top/bottom/center lines so mixed-resolution setups like `1080p + 1440p + 1440p` align accurately).
     - Normalize coordinates so the bounding box starts at `(0, 0)` and send exact `output <name> pos <x> <y>` commands
       to `odin-wm` (add `pos <x> <y>` support in `odin-wm/src/display.rs` alongside existing `place left/right/above/below`
       for backward compatibility!).
     - Keep the **15-second "Keep these display settings? / Revert"** safety banner (`set_pinned`) whenever layout,
       resolution, refresh rate, or scale changes!
3. **Per-Display Controls (Form Layout Below Canvas):**
   - **`Device`:** `Enabled` checkbox (disabled when it's the last enabled screen) + **`Change Screen Priorities...`**
     button/dialog (sets primary screen / priority order for taskbar & new windows).
   - **`Resolution`:** dropdown showing `2560 × 1440 (16:9)` with `(recommended)` marker.
   - **`Scale`:** **tick-marked slider + numeric `%` spinbox** (`100%`–`300%` in 5% or 25% increments, honoring
     fractional scale support already in `odin-wm`).
   - **`Orientation`:** **4 visual icon toggle buttons** (Normal 0°, 90° CW, 180°, 90° CCW) instead of a text combo box.
   - **`Refresh rate`:** dropdown (`165.00 Hz`, `144.00 Hz`, `60.00 Hz`, etc.).
   - **`Adaptive sync` (VRR):** dropdown (`Never`, `Automatic`, `Always`) — shown disabled/explanatory note if output
     does not support VRR.
   - **`Color profile` / HDR:** keep Odin's existing HDR & SDR white-level controls cleanly integrated here (plus ICC
     profile slot if/when supported).
   - **`Brightness`:**
     - Internal laptop panel: existing backlight control (`/sys/class/backlight/*`).
     - External monitors: **`Control hardware brightness with DDC/CI`** checkbox + slider + `%` spinbox using
       `ddcutil` (off-thread, debounced via `LatestWorker` pattern so dragging stays smooth and never floods I2C!).
       Verify `i2c-dev` kernel module & user `i2c` group / udev rule (`60-ddcutil.rules`) in `iso/` + `pkgbuilds/` if
       enabling DDC/CI, and gracefully hide/disable when the monitor doesn't reply to DDC/CI (e.g. QEMU virtual display).
   - **`Replica of`:** dropdown (`None`, or select another active monitor to mirror).
4. **Global Display Settings (Below Divider):**
   - **`Legacy applications (X11)`:** radio group — `Apply scaling themselves` vs `Scaled by the system` (wire to
     `xwayland-satellite` / `Xft.dpi` / Odin XWayland scaling behavior; clearly note if any part requires a session
     restart).
   - **`Screen tearing`:** checkbox — `Allow in fullscreen windows` (wire to Odin's DRM tearing flag /
     `wp_tearing_control_v1` when supported; keep safely off by default unless checked).

### Verification (10D)
- Test in QEMU/KVM (both single-monitor and multi-monitor `-device virtio-gpu-pci,max_outputs=2` if supported):
  - Verify `Identify Screens` flashes overlay badges on active displays.
  - Verify dragging a monitor on the arrangement canvas updates `(x, y)` cleanly, triggers the 15 s Keep/Revert bar,
    and reverting restores prior positions.
  - Verify Orientation icon buttons, Scale slider + spinbox, Resolution/Refresh dropdowns, and Night Light sub-page.
- Test DDC/CI external brightness + multi-monitor arrangement + VRR on real hardware (laptop + external monitor).

---

## Packaging, Safety & Handoff Checklist

- **Never restart live `odin-wm`** on the owner's laptop. Every `odin-wm` (and `xwayland-satellite-valkyrie`) change
  MUST be tested in QEMU/KVM first.
- Run `cargo build --release --offline`, `cargo test --release --offline`, and `/usr/lib/qt6/bin/qmllint` on all edited
  QML files.
- Update test counts in `CLAUDE.md` and `AGENTS.md`, plus `valkyrie-qt/README.md` / `docs/qt-port.md` as appropriate.
- Bump `pkgrel` (or `pkgver`) in every touched `pkgbuilds/<pkg>/PKGBUILD` (`valkyrie-shell`, `odin-wm`,
  `xwayland-satellite-valkyrie`, `valkyrie-themes` if udev/config changes), rebuild/verify ISO in QEMU/KVM, verify
  `gh repo view DarkSaber203/ValkyrieOS --json visibility -q .visibility` prints `PRIVATE` before pushing, and tick off
  each batch in `AGENTS.md`.
