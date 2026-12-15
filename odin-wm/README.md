# Odin (`odin-wm`) — Custom Rust Wayland Compositor

**Odin** is ValkyrieOS's custom Wayland compositor written in Rust using **Smithay**.

## What works
- DRM/KMS + libinput on a TTY, `wlr-layer-shell` (wallpaper, panels, launcher), `xdg-shell` windows and menus
- Mouse, tablet and keyboard input, click-to-focus, clipboard and primary selection
- Move, resize, maximize, close, and Ctrl+Alt+F1..F12 console switching
- Interactive resize rounds fractional pointer motion and obeys each Wayland app's advertised minimum
  and maximum window sizes, avoiding configure requests rejected at the size limits
- Remember the last manually resized dimensions per Wayland app ID in
  $XDG_CONFIG_HOME/odin/window-sizes.conf (or ~/.config/odin/window-sizes.conf); reopening fits the saved size to the
  current usable screen
- Always on Top is available from a window's right-click menu in Overview; the window stays above ordinary app
  windows for the session
- Show on All Workspaces is available from that same menu; shared windows stay visible as the user switches spaces,
  and explicitly moving one to a workspace makes it local again
- Animations for windows, panels, pop-ups, notifications, wallpaper changes and the lock screen
- Several screens, scaling, rotation, adaptive sync, night light, experimental HDR10 (`src/hdr.rs`)
- Keyboard, mouse and touchpad settings, including optional 300 ms Bounce Keys filtering, and locking or sleeping when
  idle (`src/prefs.rs`; Bounce Keys tried in a KVM VM on 2026-12-15: with it on, typing "keep" gave "kep"; off, "keep")
- Graphics card buffers (`linux-dmabuf`), viewporter, fractional scale, presentation timing,
  fullscreen, pointer lock and confinement, relative pointer, xdg-activation (`src/protocols.rs`)
- X11 programs such as Steam, through `xwayland-satellite`, which Odin starts and restarts
- Restarting the dock, desktop, notification and password programs if they crash (`src/children.rs`)
- Screen capture for screenshots and screen sharing (`zwlr_screencopy`, `src/screencopy.rs`) and
  clipboard access for history tools (`zwlr_data_control`). As on other wlroots-style desktops,
  any program running on the desktop may use both
- Sharing a whole screen or a single window (`ext-image-copy-capture` with its output and window sources, and
  `ext-foreign-toplevel-list` to name windows; `src/imagecopy.rs`). The portal (xdg-desktop-portal-wlr) uses this
  for screens too, and lists windows in its chooser. A shared window is drawn on its own, so it stays visible when
  covered, and the shared picture follows its size. When the graphics card allows it, Odin offers the portal
  graphics-card buffers (DMABUF) and draws each shared frame straight into them, with no copy through memory; if
  drawing into one ever fails, that share switches to memory buffers and carries on
- The Overview requests up to 16 per-window snapshots rendered from each window's own surface tree, including covered,
  minimized and other-workspace windows that have drawn a frame; its thumbnails are separate from taskbar and Alt+Tab files
- A screen that offers new resolutions (a resized virtual machine window) is followed, unless a
  resolution was chosen in Settings

## Animations
All of them live in `src/anim.rs`: what each kind of thing does as it appears and leaves, and for
how long. `ODIN_ANIMATION_SLOWDOWN` stretches them (`10` shows them in slow motion) and `0` turns
Odin's off. Set it in `/usr/local/bin/valkyrie-session`. The motion inside the apps themselves
(hovers, tiles arriving, page changes) is in `valkyrie-qt/qml/`.

## Keybinds
Most of these can be changed in Settings, Shortcuts (they are kept in `~/.config/valkyrie/keybinds.conf`, `id=super+shift+f`, and
Odin lists what it uses in `$XDG_RUNTIME_DIR/odin-keys`). Print, Super+1–4, Super+Ctrl+Left/Right, Ctrl+Alt+Backspace and the media keys are fixed.
- `Super + Return`: terminal (Konsole)
- `Super + E`: file browser
- `Super + I`: settings  |  `Super + M`: minimize
- `Super + Space`: launcher  |  `Super + Escape`: power menu
- `Super + L`: lock the screen  |  `Super + H`: performance overlay
- Volume and brightness keys: change them and show a pop-up
- `Super + Q`: close  |  `Super + F`: maximize/restore  |  `Super + Tab`: next window
- `Super + Shift + F`: fullscreen/restore
- `Print`: screenshot  |  `Shift + Print` or `Super + Shift + S`: area  |  `Alt + Print`: window
- `Super + V`: clipboard history  |  `Super + Alt + S`: screen reader on/off  |  `Super + K`: quick search  |  `Super + N`: quick note
- `Super + 1`–`4`: workspace  |  `Super + Shift + 1`–`4`: send the front window there  |  `Super + Ctrl + Left/Right`: previous/next
- `Super + W`: overview  |  `Super + Left/Right`: snap to a half  |  `Super + Up`: maximize  |  `Super + Down`: undo snap, then minimize
- Dragging a window to a screen edge (half) or corner (quarter) snaps it, with a preview first
- Play, pause, stop, next and previous keys: control whatever is playing (`playerctl`)
- `Super + Left-drag`: move  |  `Super + Right-drag`: resize
- Taskbar hover previews: `previews ID ID...` on `odin.sock` (at most 8 windows, minimized ones too) draws those
  windows with the next frame into `$XDG_RUNTIME_DIR/odin-previews/ID.thumb`, never while locked; `close-window ID`
  also closes minimized windows
- `Alt + Tab` (`Shift + Alt + Tab` backwards, Left/Right/Esc while it is open): window switcher with live pictures; letting go of Alt chooses
- `Super + Alt + Left/Down/Right`: left, middle, right third  |  `Super + Alt + Shift + Left/Right`: left, right two thirds
- `Super + .`: emoji  |  `Super + Shift + A`: area screenshot, then edit  |  `Super + Shift + C`: colour picker  |  `Ctrl + Shift + Escape`: System Monitor
- `Super + Shift + R`: record an area  |  `Super + Alt + R`: record the screen (again to stop)
- Touchpad: three or four fingers left/right change workspace, up opens the overview (needs libinput gestures; untested without a touchpad)
- `Ctrl + Alt + Backspace`: quit Odin

## Input methods
Odin offers `zwp_text_input_v3` to every program and `zwp_input_method_v2` and `zwp_virtual_keyboard_v1` only to
programs named `fcitx5`, `ibus-daemon`, `ibus-ui-gtk3`, `ibus-ui-wayland`, `wvkbd-mobintl`, `squeekboard` or
`maliit-keyboard` (the process id is read from the socket when a program connects; the name check must not call
back into the display, which is locked while globals are listed). The candidate popup is drawn in front, just
under the text cursor, or above it near the bottom of the screen. Not tried with a real fcitx5.

## Not done yet
- Remembered window sizes, Always on Top and Show on All Workspaces were tried in a KVM VM on 2026-12-15: a shrunk
  Týr and Files reopened at their new size; a kept-above terminal stayed over Files when Files was focused; a window
  shown on all workspaces appeared on workspaces 2-4 and went back with "Show only on this workspace". Dialogs and
  other child or fixed-size windows neither take nor overwrite the app's remembered size (code reading; not tried).
- Close buttons that ignored clicks (reported on a 2560x1600 laptop and in QEMU: the clickable spot was 15-25 px
  below the drawn ×). Cause found by reading the code: programs move their cursor picture's tip with
  `wl_surface.offset` when they change cursors, and Odin ignored that, so the arrow was drawn above where clicks
  land. Fixed in Odin's commit handler; built, not yet tried on the laptop. Odin also writes one line per click to
  `/tmp/odin-wm.log` (`grep "click at" /tmp/odin-wm.log`) in case it is not the whole story
- Screens on a second graphics card (hybrid laptops): only one card draws the screens; the others are listed in `odin-displays` as `unused` lines
- Automatic tiling or a layout editor beyond halves and thirds
- Pinch gestures are not forwarded to programs
- Window sharing, tried in a VM with Firefox only (2026-12-14). Not done there: a minimized window or one on another
  workspace may not draw new frames, so its share can freeze until it is shown; popups and menus of the shared window
  are not in the picture; the pointer is never painted into a shared window; shared windows get a new texture each frame
- Sharing straight into graphics-card buffers was tried only in a VM with a virtual 3D card (virgl on Intel,
  2026-12-14: a screen and a window at 59.5–60 fps, a resize mid-share, and the switch to memory buffers when drawing
  fails). Not tried: real Intel, AMD or NVIDIA hardware, two graphics cards, or Discord and OBS. Odin waits for the
  graphics card to finish each shared frame before telling the portal it is ready. The older `zwlr_screencopy` path
  (screenshots, wf-recorder) still copies through memory
- Explicit sync (`linux-drm-syncobj`), which NVIDIA's driver may need to avoid flicker
- Nested (`--nested`) mode does not work
- Clicking just outside the edge of the front window does not raise the window behind it: GTK programs keep an
  invisible resize border there, and the click goes to them (as in GNOME). Seen on 2026-12-09; left as it is, since
  giving the click to the window behind would stop the front window being resized where the two overlap

## Build & Test Nested on Arch / CachyOS
```bash
sudo pacman -S --needed rust cargo wayland wayland-protocols libxkbcommon libinput seatd mesa
cd odin-wm
cargo build --release
# then run from a text console (TTY):
./target/release/odin-wm
```
For HDR, `ODIN_HDR_TEST=1` offers it on any screen so the drawing can be checked. Under an
emulated (not KVM) virtual machine, Mesa's llvmpipe has been seen to draw the HDR conversion as
one flat colour, while the same code is correct natively and with softpipe.

*(If `smithay` 0.4 API signatures vary slightly with your crate version, run `cargo check` and share any compiler output to patch it.)*

## Screen lock
Odin implements `ext-session-lock`, but only for the lock screen it starts itself
(`valkyrie-lock`, over a private connection). While locked only the lock surface is drawn and
given input, and shortcuts are off apart from switching consoles. If the lock screen dies the
session stays locked and Odin starts another. See `src/lock.rs`.
