# Moving the Valkyrie shell from GTK to Qt, in Rust

Status (2026-12-10): **all 9 runs complete and verified from the rebuilt ISO** (`valkyrieos-2026.12.10-x86_64.iso`,
4.3 GB, booted in UEFI QEMU/KVM). Every desktop program is completely off GTK/GLib/Pango/Cairo (`valkyrie-qt/` for the
23 GUI apps, `valkyrie-lock/` for the pure-Rust `ext-session-lock` screen, and `valkyrie-core/` for `valkyrie-sounds`
and `valkyrie-store-helper`), polkit, saved passwords, and GTK file dialogs (`xdg-desktop-portal-kde`) are KDE's, and
`gtk4`, `gtk4-layer-shell`, `gvfs`, and the legacy `valkyrie-shell/` crate are gone. Everything stays Rust: no C++
programs and no C++ code we write by hand (the shim planned below turned out not to be needed).

## What we have

`valkyrie-shell` is 24,300 lines of Rust on gtk4-rs 0.9 and gtk4-layer-shell:

- **25 programs (about 13,000 lines):** Settings 3,347, Files 2,195, taskbar 1,221, notifications 955, lock screen 907,
  Snip 870, Quick Search 851, Notes 815, Store 690, desktop 671, System Monitor 659, emoji 576, launcher 548,
  performance overlay 533, Welcome 475, Quick Settings 467, Quick Look 460, archives 402, colour picker 367, viewer 321,
  Alt+Tab 313, sounds 305, clipboard 237, OSD 222, overview 161.
- **The shared library (about 11,000 lines):** most of it has little or nothing to do with GTK and stays as it is.
  - No GTK at all: `procfs`, `session`, `shortcuts`, `sound`, `markdown`, `desktop_layout`, `taskbar`.
  - Only one or two GLib or GIO calls, easy to replace with plain Rust: `config`, `i18n`, `convert`, `displays`, `odin`,
    `imaging`, `input_method`, `autostart`, `fileops`.
  - Rewritten for Qt: `ui`, `dialogs`, `menu`, `theme` (styling becomes QML), and the GTK parts of `apps`, `notices`,
    `system` and `wifi`. `system::background`, D-Bus through GIO, and file monitors move to plain threads, `zbus` and
    `notify`.

Odin is not affected. It's Smithay and Rust and knows nothing about GTK. It recognises shell programs by their layer
namespace (`valkyrie-dock`, `valkyrie-launcher`, ...), so the Qt versions must keep those names.

## How: cxx-qt with QML

- **[cxx-qt](https://github.com/KDAB/cxx-qt)** (KDAB, 0.10 on crates.io) puts Rust behind Qt objects. The program, its
  logic and its data stay Rust. What things look like is written in **QML**, Qt's own language for interfaces. It
  handles the theming, blur, rounded panels and animations (like the panels growing out of the taskbar) better than Qt
  Widgets does. QML isn't C++.
- **Panels and the taskbar** need layer-shell, the same as now. KDE's **layer-shell-qt** (Arch `extra`, 6.8) provides
  it. It's a C++ library, so we need one small shim (about 50 lines, built by `cxx-qt-build`) that lets Rust set
  anchors, margins, layer, keyboard mode and namespace. This is the only C++.
- **Packages:** `qt6-base`, `qt6-declarative`, `qt6-wayland`, `qt6-svg`, `layer-shell-qt` (all 6.12, in Arch `extra`).
  `qt6-multimedia` only if Quick Look keeps playing video and sound itself.
- **Alternative if cxx-qt is a poor fit:** `qmetaobject` (0.2) is pure Rust with no C++ build step, but it's much less
  actively developed, and layer-shell would still need a shim. I'd try cxx-qt first and decide after the taskbar is
  ported (run 2).

## Order, a few programs per run

Each run ends with an ISO that builds and boots. GTK and Qt programs can run side by side until the last run, because
they only talk through files, D-Bus and Odin's socket.

1. **Done in run 1:** the performance button is off the taskbar, and there's a taskbar opacity setting.
2. **Done in run 2: the groundwork and the taskbar.** See "What run 2 found" below.
3. **Done in run 3: the Store**, written new in Qt with the real store work. See "What run 3 found" below.
4. **Done in run 4: the taskbar's panels** (launcher and power menu, Quick Settings, notifications with the calendar
   and pop-ups, OSD) **and two of the KDE replacements** (polkit, saved passwords). See "What run 4 found" below.
5. **Done in run 5: Settings and Welcome.** See "What run 5 found" below.
6. **Done in run 6: Files, Quick Look, archives, viewer.** See "What run 6 found" below.
7. **Done in run 7 (awaiting ISO rebuild & VM verification): the rest** — Quick Search, Notes, Snip, System Monitor,
   emoji, clipboard, colour picker, Alt+Tab, overview, desktop, sounds (moved to `valkyrie-core`), performance overlay.
   See "What run 7 found" below.
8. **Done in run 8 (verified live in VM, awaiting ISO rebuild): lock screen.** Moved to standalone `valkyrie-lock/`
   crate using `smithay-client-toolkit`, `tiny-skia`, `cosmic-text`, and `image` (zero GTK, GLib, Pango, Cairo or
   GdkPixbuf). See "What run 8 found" below.
9. **Done in run 9 (awaiting ISO rebuild): clean up.** Removed `gtk4` and `gtk4-layer-shell` from `iso/packages.x86_64`
   and `build-iso.sh`, deleted the legacy `valkyrie-shell/` GTK4 crate, updated `pkgbuilds/valkyrie-shell/PKGBUILD`
   for the Qt + pure-Rust binaries, and updated `CREDITS.md` and the READMEs. See "What run 9 found" below.

## Other GNOME pieces on the ISO

Not GTK itself, but GNOME projects. You decide which go:

| Now | What it does | Qt/KDE or neutral replacement |
|---|---|---|
| `polkit-gnome` | asks for the password when something needs administrator rights | **Replaced in run 4** by `polkit-kde-agent` |
| `gnome-keyring` | keeps saved passwords; unlocked at login through PAM | **Replaced in run 4** by `kwallet` + `kwallet-pam` |
| `gvfs` (+ smb, nfs, mtp...) | phones, network shares and Trash for Files | **Removed from the ISO** (2026-12-10): the Trash is done by `valkyrie-core`, drives through UDisks2, sftp with `sshfs`, other network places with KDE's `kio-fuse` + `kio-extras`. |
| `gnome-themes-extra` | makes other people's GTK programs (Firefox, GIMP...) dark | keep for those programs; they stay GTK whatever we do |

GStreamer (`gst-*`) is a freedesktop project, not GNOME. Quick Look and the recorder use it, so it stays unless Quick
Look moves to Qt Multimedia.

**Being honest about it:** programs we don't write, such as Firefox, GIMP, Steam and many others, are GTK and will stay
GTK. The aim is a shell with no GTK, not a system with none.

## Decisions (answered before run 2)

1. **QML.**
2. **The Store comes next**, with the real store work.
3. **Try the KDE replacements** for `polkit-gnome`, `gnome-keyring` and `gvfs`. Each is tried again on the installed
   system before the GNOME one leaves the ISO. `kio` and `kwallet` are already on the ISO as dependencies of other
   packages.
4. **AUR in the Store:** off by default, with a warning when it is turned on.

## What run 2 found

- **cxx-qt 0.10 works, with no C++ of our own.** It builds with `qmake6` and the system Qt 6.12 (no CMake needed).
  layer-shell-qt 6.8 ships a QML module (`org.kde.layershell`), so the planned C++ shim was not needed: the taskbar sets
  its layer, anchors, margins and exclusive zone in QML.
- **`valkyrie-core`** holds everything the GTK and Qt programs share, with no toolkit: settings, translations, Odin's
  socket, taskbar places, sounds, session, shortcuts, `/proc`, Markdown, the desktop layout, the colour themes (and their
  export for GTK 3/4 and qt6ct), desktop files (`desktop.rs`, in place of GIO's app list), standard folders (`dirs.rs`,
  in place of GLib's) and the commands that read sound, Wi-Fi, Bluetooth and battery (`run.rs`).
- **`valkyrie-qt`** has the Rust objects QML uses (`Shell`: colours, settings, translations, starting programs;
  `TaskbarModel`; `Tray`) and the pages in `qml/`, built into the program as the `Valkyrie` QML module.
- **Menus** are QML `Menu`s with `popupType: Popup.Window`, so they are real Wayland popups that reach outside the
  64 px taskbar. Odin places and flips them like the GTK ones. Tooltips work the same way.
- **Icons** come from Qt's icon theme through `IconImage` (the session's qt6ct sets Papirus). Symbolic icons are drawn
  in the theme's text colour.
- **Tray** (`zbus`, on a thread of its own): the watcher, icons, left click, the program's menu with submenus, menu
  clicks and icon changes. It queues for the watcher name if an older taskbar still has it.
- **Tried in the test VM** (KVM, installed system, a small test tray program): the bar, app icons and running dots,
  right-click menus (app, launcher, clock, tray), "Add to desktop", the app menu, Quick Settings and notifications
  opening above their buttons from the places the Qt taskbar publishes, tooltips, the tray end to end, and opacity
  following `settings.conf` live. **Not tried:** a tray program that sends raw pixels instead of an icon name,
  real programs' tray icons (Steam, Discord), the recording button, battery, Wi-Fi and Bluetooth icons (the VM
  has none), the light and high-contrast themes, real hardware.

## What run 3 found

- **The catalogue is AppStream**, read in `valkyrie-core` (`appstream.rs`, `store.rs`): Arch's
  (`archlinux-appstream-data`, about 1,200 apps with icons, in a fifth of a second) and Flathub's (fetched by Flatpak).
  The Arch icons are JPEG XL, so `kimageformats` is on the ISO. A package with several apps (LibreOffice) shows as its
  main one. Sections come from AppStream categories; the front page has picks and an app of the day.
- **No terminal.** Repository installs, removals and updates go through `pkexec valkyrie-store-helper`, a small Rust
  program that only runs pacman, with fixed options, after checking every package name. It never removes the packages
  that make up the system, and on the live system it installs with `-Sy` and refuses a full upgrade. Its polkit action
  (`org.valkyrieos.store.manage`) remembers the password for a few minutes. pacman's output is shown line by line.
- **Flathub** apps are installed for the person (`--user`, no password). The ISO sets Flathub up for the whole system
  but never fetched its list of apps; the Store does that itself (and again when the list is older than three days).
- **The AUR** is off by default (`store_aur` in `settings.conf`). Turning it on shows a warning first, then installs
  `paru`, `base-devel` and `git`. AUR results come from the AUR's web interface, marked in yellow, and each AUR page
  repeats the warning with votes and a link to the package's page. paru builds as the person and installs through
  pkexec; a polkit rule lets pkexec of pacman remember the password, so one AUR install asks once.
- **Found on the way: the installed system had no pacman keyring.** On the live system it lives in memory and is
  filled at boot, so the installer copied an empty folder, and nothing could be installed afterwards. The installer now
  makes it (`pacman-key --init`, `--populate archlinux cachyos`). Confirmed on a fresh install from the ISO: 184 keys,
  `pacman -Sy` works, and the Store installs.
- **The window** draws its own title bar (Odin asks apps to), with the same buttons as the GTK apps, and is moved and
  resized through the compositor.
- **Tried in the test VM** (installed system, with the keyring made by hand the way the installer now does): browsing,
  sections, search (repositories, Flathub, AUR), app pages, installing and removing from the repositories (galculator),
  Flathub (ncspot, with its runtime) and the AUR (yay-bin), Open, My Apps, the AUR warning and paru set-up, Flathub's
  list fetched on its own, the updates page (nothing to update). From the built ISO: an install on the live system
  (no password, through its polkit rule), then a fresh install (UEFI, erase disk, btrfs) where the keyring is made, the
  live-only rule is gone and the Store installs with the password. **Not tried:** "Update all" with real updates,
  turning the AUR off again, `valkyrie-store updates`, real hardware. The Store's new text has no translations yet.

## What run 4 found

- **Five programs moved:** `valkyrie-launcher` (with the power menu), `valkyrie-quick`, `valkyrie-osd` and
  `valkyrie-notify` are Qt now, and their logic is in `valkyrie-core` (`launcher.rs`, `quick.rs`, `osd.rs`,
  `notices.rs`, `once.rs` for "running it again closes it", and `displays.rs`, moved from the GTK library). The GTK
  versions are gone. The panels share `PanelWindow.qml`: a full-screen overlay with a scrim, the panel placed above
  its taskbar button from the places the taskbar publishes, Escape and a click outside close it.
- **Notifications** are served with `zbus` on a thread of their own. The history keeps the GTK version's file, so
  nothing is lost on update. Pop-ups and the centre are separate windows made by `Instantiator`s from a `QtObject`
  root: since Qt 6.7 a window declared inside an item that is not itself shown never appears.
- **Ending a Qt program from another thread** with `std::process::exit` aborts in Qt's clean-up (status 134), so
  `valkyrie_core::run::leave` uses `_exit`. Odin restarts the notification service only after a crash.
- **First sign-in:** the taskbar started before the session had written the Qt colour and icon settings, so it had no
  icons. Every Qt program now writes them before it starts Qt.
- **QML traps met on the way** (all found in the VM, then checked with `qmllint`): a binding such as `service: service`
  in a child names the child's own property; ids must not share names with properties; names that clash with
  Qt's own (`closing`, `left`, `state`, `menu` inside a card) fail quietly.
- **polkit:** Odin starts `polkit-kde-agent` (and `polkit-gnome` only on a system that still has it). Tried on the
  installed system: `pkexec` from the terminal shows KDE's password dialog in the dark theme and succeeds.
  `polkit-gnome` is off the ISO.
- **Saved passwords:** `gnome-keyring` is off the ISO; `kwallet-pam` is on it. SDDM's PAM file hands the login
  password to `ksecretd`, Odin runs `pam_kwallet_init`, and `/usr/local/share/dbus-1/services` starts `ksecretd` as
  `org.freedesktop.secrets` when the login had no password (in `/usr/local` so it never clashes with a package's
  file). Nothing else on the ISO needs `gnome-keyring`. Tried on the installed system: the wallet is made at the first
  sign-in, a secret stored with `secret-tool` is read back after signing out and in, and with the wallet locked
  KWallet's own dialog asks and then answers. Then from the rebuilt ISO: the live session runs the KDE agent and the
  Qt panels, and a fresh install (UEFI, erase disk, btrfs) gets the PAM file, makes the wallet at the first SDDM
  sign-in and reads a secret back after signing in again, with nothing added by hand. **Not tried:** Wi-Fi passwords, browsers and Steam storing secrets, a fingerprint login, the live
  session's automatic login (no wallet yet: KWallet will ask to make one).
- **Tried in the test VM** (installed system): the launcher (favourites, groups, search, keyboard, right-click Pin
  to taskbar, Log Out from the power menu and Super+Escape), Quick Settings (night light, Do not disturb, the volume
  slider, the power mode, Escape), the OSD (volume key, workspaces), and notifications (pop-ups with icon, wrapping,
  critical border, buttons whose answer reaches `notify-send`, expiry, Do not disturb holding back a normal one but
  not a critical one, the centre from the clock with the calendar, history, card and panel menus, Remove,
  `valkyrie-notify toggle`, and the service Odin starts after signing in). **Not tried:** brightness, Sleep, Restart
  and Shut down, the other pop-up corners, Places in the launcher, real hardware.

## What run 9 found

- **Legacy GTK4 crate removed:** deleted `valkyrie-shell/` from git (`valkyrie-qt/data/` already carries `emoji.tsv`
  and `EMOJI-LICENSE.txt`). Runtime branding/scripts in `iso/airootfs/opt/valkyrie-shell/` remain (used by
  `valkyrie-branding.service`, Calamares, `gamemode.ini`, and `valkyrie-fetch`).
- **ISO and build requirements cleaned:** removed `gtk4` and `gtk4-layer-shell` from `iso/packages.x86_64`,
  `build-iso.sh` (`pkg-config` check and install hint), `README.md`, and `CLAUDE.md`. Kept `gnome-themes-extra`,
  `breeze-gtk`, `fcitx5-gtk`, and `xdg-desktop-portal-gtk` so third-party GTK programs (Firefox, GIMP, Steam) keep
  dark theming and input methods.
- **PKGBUILD updated:** rewrote `pkgbuilds/valkyrie-shell/PKGBUILD` (previously still referencing Hyprland/Quickshell)
  to build and install `valkyrie-core` (`valkyrie-store-helper`, `valkyrie-sounds`), `valkyrie-lock`, and all 23
  `valkyrie-qt` binaries with zero GTK dependencies. **Not tried:** building the package with `makepkg`.
- **Docs updated:** updated `CREDITS.md` (replaced `gtk4-rs`/`pangocairo`/`gtk4-layer-shell`/GTK4/Cairo/Pango with
  `cxx-qt`, `zbus`, `tiny-skia`, `cosmic-text`, `image`, Qt 6, and `layer-shell-qt`), added `valkyrie-lock/README.md`,
  and refreshed `README.md`, `valkyrie-qt/README.md`, `odin-wm/README.md`, `CLAUDE.md`, `docs/qt-port.md`, and
  `AGENTS.md`.
- **Verified:** all four remaining Rust crates build and pass tests offline (`valkyrie-core` 103 + 4 + 2, `valkyrie-qt`
  77, `valkyrie-lock` 8, `odin-wm` 44). **Not yet tried:** rebuilt ISO without `gtk4` and `gtk4-layer-shell`.

## What run 8 found

- **`valkyrie-lock` moved to its own standalone `valkyrie-lock/` crate** (removed from `valkyrie-shell/src/bin/`), so
  `valkyrie-shell/` now holds no binaries at all and `build-iso.sh` no longer compiles `valkyrie-shell/`.
- **Zero GTK/GLib/Pango/Cairo/GdkPixbuf:** replaced Cairo shapes/shadows/dots with `tiny-skia` 0.11, Pango text layout
  with `cosmic-text` 0.12 (choosing `Inter` → `Noto Sans` → sans-serif fallback, scaling Pango point sizes at 96 DPI so
  layout matches), `Pixbuf` wallpaper loading with `image` 0.25 (`jpeg`, `png`, `webp`, `bmp`, `gif`), and GLib's
  `user_name`/`DateTime` with `libc::getpwuid` and `valkyrie_core::run::local_time` + `libc::strftime` (now also
  respecting `clock_24h`). `valkyrie_shell::*` imports switched to `valkyrie_core::{config, run, sound, theme}`.
- **Shared library check (`ldd valkyrie-lock`):** links only `libpam`, `libxkbcommon`, `libgcc_s`, `libm`, `libc` (plus
  PAM's `libaudit`/`libcap-ng`).
- **Built and tested:** `cargo test --release --offline --locked` passes all 8 unit tests (7 original PAM/blur/shake/wipe
  tests + a new frame-render test covering both normal and high-contrast modes).
- **Tried in the VM** (booted Run 7 ISO `valkyrieos-2026.12.10-x86_64.iso`, installed new `valkyrie-lock` binary into
  live RAM tmpfs and set a temporary password on `liveuser`): verified `Super+L` locking with blurred wallpaper, clock,
  date, translucent glass card, avatar circle, password dots, wrong-password red border and message, Caps Lock indicator,
  PAM unlock back to desktop, and High Contrast mode + 24-hour clock format. **Not tried:** fingerprint reader, multiple
  monitors, rebuilt ISO.

## What run 7 found

- **All 12 remaining GTK desktop programs moved out of `valkyrie-shell/src/bin/`** (leaving only `valkyrie-lock`, which
  stays on smithay-client-toolkit + Pango/Cairo until Run 8):
  - **`valkyrie-sounds`** moved to `valkyrie-core/src/bin/valkyrie-sounds/` (zero toolkit; uses `valkyrie_core::{run, sound}`,
    4 tests). `build-iso.sh` now builds and installs it alongside `valkyrie-store-helper`.
  - **`valkyrie-overview`** (`Overview.qml`, `src/overview.rs`), **`valkyrie-clipboard`** (`Clipboard.qml`, `src/clipboard.rs`),
    and **`valkyrie-switcher`** (`Switcher.qml`, `src/switcher.rs`): layer-shell overlays using `valkyrie_core::{odin, once}`,
    `cliphist`/`wl-copy`, and `crate::png::encode` for live BGRX→RGBA window thumbnails.
  - **`valkyrie-search`** (`Search.qml`, `src/search.rs`), **`valkyrie-emoji`** (`Emoji.qml`, `src/emoji.rs` with
    `valkyrie-qt/data/emoji.tsv`), **`valkyrie-hud`** (`Hud.qml`, `src/hud.rs`), and **`valkyrie-picker`**
    (`Picker.qml`, `src/picker.rs`): unit/currency conversion (`convert.rs`) moved to `valkyrie-core`; `valkyrie-picker`
    captures the primary/active screen with `grim -t ppm -` and decodes P6 PPM in pure Rust for pixel sampling and the
    magnifier grid.
  - **`valkyrie-desktop`** (`Desktop.qml`, `src/desktop.rs`): bottom-layer (`LayerBottom`) grid with Trash and `~/Desktop`
    items, drag-to-move/swap/folder/Trash, folder Glance card, right-click menus (`ValkyrieMenu`), Rename/New/Add-app/Properties
    dialogs, and live `inotify` watchers (`valkyrie_core::watch`) without GIO.
  - **`valkyrie-monitor`** (`Monitor.qml`, `src/monitor.rs`): Processes (search, everyone toggle, sort, End task / Force quit
    protecting `odin-wm` & `valkyrie-dock`), Performance (60-point filled QML `Canvas` graphs + per-core bars), and Disks
    (`--page performance|disks`).
  - **`valkyrie-notes`** (`Notes.qml`, `src/notes.rs`): full Notes window and `--quick` Quick Note (`once` `"quicknote"`),
    700 ms auto-save, `settled_path` renaming, `.pinned` pins, Markdown preview rendered via `valkyrie_core::markdown` to
    HTML `RichText` with safe-link checks (`xdg-open`).
  - **`valkyrie-snip`** (`Snip.qml`, `src/snip.rs`): Pen, Highlighter, Arrow, Box, Text, Hide (block-averaged pixelation),
    Crop, Undo/Redo, Copy (`Canvas.save` → `wl-copy --type image/png`), Save (`Name edited.png`), and unsaved-changes close
    confirmation. Keeps all 10 geometry/editing/rasterizer unit tests in pure Rust.
- **Note:** `valkyrie-shell/Cargo.toml` now emits an `unused_dependencies` warning for `gtk4-layer-shell` because no GTK
  layer-shell binary remains; removing `gtk4` and `gtk4-layer-shell` is scheduled for Run 9.
- **Status:** Built (`cargo build --release --offline --locked`), unit-tested (`valkyrie-core` 102 + 4 + 2, `valkyrie-qt` 77,
  `valkyrie-shell` 16 + 7, `odin-wm` 44 — all passing), and `qmllint --unqualified disable` clean on all 11 new QML pages.
  **Not yet tried in the VM** (awaiting ISO rebuild).

## What run 6 found

- **Files moved** (`valkyrie-files`: `Files.qml` with `FilesSidebar`, `FilesDetails`, `FilesNetwork`, `FilesPreview`,
  and `src/files.rs`), with what the GTK one had: tabs, history, the path bar, search, hidden files, the Trash view,
  Network, drives, favorites, every menu action, Open with (and "always"), Properties, the details panel with its
  ring of kinds, folder tiles showing what is inside, and the keys. GIO is gone from it. What it used GIO for is
  now in `valkyrie-core`: file types and their descriptions and icons from shared-mime-info (`mime.rs`), the
  Trash by the freedesktop spec, including other drives' `.Trash-<uid>` (`fileops.rs`), recent files (`recent.rs`),
  opening files with their default app (`desktop.rs`), watching folders with inotify (`watch.rs`), drives through
  UDisks2 over D-Bus (`udisks.rs`), and network places (`remote.rs`). The shell's `fileops::trash` now uses core's,
  so Notes, the desktop and the viewer no longer use GIO for it either. The GTK Files is gone.
- **Network places:** `smb://`, `ftp://`, `dav://` and `nfs://` go through KDE's `kio-fuse`, which makes them ordinary
  folders and asks for passwords itself (KWallet keeps them). **`sftp://` goes through `sshfs`** instead, because
  kio-fuse could not open it in the VM: (1) it has no window, so the sftp worker's "trust this computer?"
  question was answered "cancel" and a first connection never worked; (2) the `libssh` it uses (0.12.2) treats
  *every* computer as unknown once `~/.ssh/known_hosts` holds one of the `ssh-mldsa44-ed25519` keys that OpenSSH 10.6
  writes there by itself (checked with a small libssh program: the same file without that line works). sshfs is
  OpenSSH, so it follows `~/.ssh/config`, the agent and every key type. Files asks the questions: a computer not
  seen before shows its fingerprints (from `ssh-keyscan`) to trust or not, and a password is typed into Files and
  given to sshfs on its input, never on a command line. sshfs hides ssh's own error messages, so Files first asks
  `ssh -o BatchMode=yes` whether keys are enough. Names starting with `-` are refused so they can't reach ssh as
  options. Connected sftp places can be disconnected from their menu.
- **Remote folders** show no folder previews or picture thumbnails: each would be a trip over the network. The path
  bar starts at the computer, not at the folder it is shown in under `/run/user`.
- **Shared menu fix:** `ValkyrieMenu` removed old entries with `removeItem`, which destroyed objects the Instantiator
  still owned, so their bindings ran with nothing behind them (`Cannot read property 'shell' of null` in the log).
  It now uses `takeItem`. This fixes every Qt program.
- **Packages:** added `kio-fuse`, `kio-extras` (KIO's smb, sftp, mtp... workers), `sshfs` and `udisks2` (was only
  there as a gvfs dependency). About 50 MiB with their dependencies.
- **Quick Look moved** (`valkyrie-quicklook`: `QuickLook.qml` and `src/quicklook.rs`): layer-shell overlay (`valkyrie-quicklook`), single-instance Space toggle via `valkyrie_core::once`, GIO replaced by `valkyrie_core::mime` and `desktop::open_file`. Previews pictures, the start of text files (48 KiB), PDF first pages rendered by `pdftoppm` on a background thread at screen scale, folders, video and sound via **QtMultimedia** (`MediaPlayer` + `VideoOutput` + `AudioOutput`, with play/pause, seek and mute controls), and fallback icon + details. Keys: Space/Escape/Q close, Enter opens for real, Left/Right/Up/Down step. Added `qt6-multimedia` and `qt6-multimedia-ffmpeg` to `iso/packages.x86_64` and build dependency lists. **Found during VM verification:** checking a dependent QML binding (`win.isMedia`) inside `onKindChanged` ran before the binding updated, so autoplay was skipped on the first media item (opening directly or stepping from non-media -> media); fixed by deferring `syncMedia` with `Qt.callLater` and checking `preview.kind` directly (built and `qmllint`-clean; fix not yet re-tested in a rebuilt ISO).
- **Archive tool moved** (`valkyrie-archive`: `Archive.qml`, `src/archive.rs`, and toolkit-free logic + tests in `valkyrie-core/src/archive.rs`): supports `FILE` (list and unpack), `--extract FILE...` (unpack beside each archive with animated progress bar and "Show in Files"), and `--compress PATH...` (format picker and name field). Keeps `bsdtar` and its path-safety (refusing `/` and `..` escapes, prefixing leading `-` names with `./`).
- **Picture viewer moved** (`valkyrie-viewer`: `Viewer.qml` and `src/viewer.rs`): opens a picture with folder neighbours a key press away. Left/Right/PageUp/PageDown/Space step, +/- and Ctrl+wheel zoom, 0 fits, R / Shift+R rotate 90°, E opens `valkyrie-snip`, Delete moves to Trash via `valkyrie_core::fileops::trash`, Escape closes.
- **Tried in the VM:**
  - From the rebuilt live ISO (`valkyrieos-2026.12.10-x86_64.iso`, UEFI KVM): **Files** (browsing, folder tile previews, details panel with ring of kinds, breadcrumbs, Space -> Quick Look, Enter opening `.zip` in Archives and `.jpg` in Viewer, live refresh after trashing), **Quick Look** (image, text, folder, PDF first page via `pdftoppm`, audio `.wav` and H.264 `.mp4` video via QtMultimedia/FFmpeg, unsupported `.zip` fallback, Left/Right stepping, Space and Escape closing; found and fixed the `syncMedia` binding-order bug above), **Archives** (open `.zip` listing, Unpack here -> progress bar -> Done + Show in Files, `--compress` with format dropdown and name field -> creates `.zip` and opens Files with it selected, Escape closing), and **Viewer** (opening from Files, Left/Right stepping, R 90° rotation with auto-fit, `+` zoom while rotated, `0` fit, `Delete` to Trash updating Files, `E` launching `valkyrie-snip`, Escape closing).
  - Earlier on the installed VM (packages added with pacman): Files menus, rename, Trash view and Restore, Network page, sftp through kio-fuse (failed as described, then worked once the key line was removed), and sftp through sshfs (trust question, wrong/right password, home folder, Disconnect).
  - **Not tried:** the Quick Look `syncMedia` autoplay fix in a rebuilt ISO, `--extract` CLI mode directly from Files' menu, `.tar.gz`/`.tar.xz`/`.7z` compression via the GUI, Ctrl+wheel zoom in Viewer, smb/ftp/WebDAV/nfs servers, phones (mtp), USB drives (open, Eject), finding machines nearby, Open with, Properties, drag and drop (not there: the GTK one did not have it either), real hardware.

## What run 5 found

- **Settings moved** (all 22 pages): the pages are Rust functions that list their items, drawn by one QML page
  (`Settings.qml` with `SettingsItem`, `SettingsControl`, `SettingsSpecial` and pieces for Shortcuts, Users and
  About), described in `valkyrie-qt/README.md`. What did not depend on GTK moved to `valkyrie-core`: `fileops`,
  `autostart`, `input_method`, `wifi` (now NetworkManager over D-Bus with `zbus` rather than through GLib), the new
  `mime_apps` (default apps), and the terminal, administrator, drive and wallpaper helpers in `run.rs`. The GTK
  Settings and its Wi-Fi window are gone.
- **Welcome moved**: its texts in five languages and its files are in `valkyrie-core/src/welcome.rs`, the page in
  `Welcome.qml`.
- **Shortcuts:** Qt numbers keys differently from GTK, so `shortcuts_page.rs` turns Qt's key and modifier codes into
  the names Odin reads (with Shift, US layout symbols back into their keys). Tried: Super+Shift+N reached the window
  through Odin's capture and was saved.
- **A redraw must not reach old controls:** every drawing numbers its actions on from the last, so a control that
  acts while it is being replaced cannot run another page's handler.
- **Found on the way:** `checkupdates` (Settings > Updates and the Store's updates) needs `fakeroot`, which was not on
  the ISO: added. At a 125% screen scale the Qt programs that were open when the scale changed (the taskbar,
  Welcome) were drawn 2.5 times too big, or half size going back to 100%: told the rounded-up scale (2) by
  `wl_output`, Qt draws for the new scale but never updates the main surface's buffer scale. Odin now offers
  `wp_fractional_scale_v1` (`odin-wm/src/protocols.rs`, `tell_scales`), which Qt follows: tried in the VM going
  100%, 125%, 150% with Welcome and the taskbar open, the launcher at 125%, and GTK Files still right at 125%.
  Not tried: two screens with different scales. (A program opened from a text console while the desktop is
  not showing sees the old scale, because Odin only applies screen changes while its session is in front.)
- **App ids:** without `QGuiApplication::setDesktopFileName` Qt gives Wayland the program's file name as the app id,
  which no desktop file has, so the taskbar showed a generic icon for Settings and Welcome. `valkyrie_qt::run` now
  sets it to the program's `org.valkyrieos.*` name (fixed after the ISO was built; tried by hand in the live session).
- **Settings and scale follow-up (Codex, 2026-12-14):** `valkyrie-settings [page]` now sends a validated page ID to
  an already-running Settings process over the existing per-user socket; the window navigates, restores from minimized,
  raises, and requests activation. Settings and Welcome also clamp their dimensions to the current logical screen
  bounds at startup and while open, covering scale/resolution changes that previously left Welcome too large. Release
  build and QML lint passed; **not yet tried in QEMU/KVM or on an ISO**.
- **Tried in the test VM**, from the built ISO and a fresh install, and by hand: see `valkyrie-qt/README.md`.
  **Not tried:** real Wi-Fi, Bluetooth and printers, account changes, time zone and language
  changes, real hardware.

## Remote-place cancellation follow-up (Codex, 2026-12-14)

Yggdrasil's network-place connection now has a status-row Cancel button. SFTP cancellation kills the active
`ssh-keyscan`, SSH key-authentication, or `sshfs` child and cleans up its pending mount directory; canceling an
older attempt also prevents its late UI result from replacing a newer attempt. KIO-Fuse calls use a 15-second
D-Bus method timeout, and the UI ignores a result after cancellation. KIO-Fuse's `mountUrl` call has no cancellation
interface exposed here, so a canceled request may finish mounting in the background. **Not tried yet:** cancellation,
timeout, and cleanup against slow/unreachable SMB, WebDAV, and SFTP servers in a VM or rebuilt ISO.


## Date and time follow-up (Codex, 2026-12-15)

The notification calendar supports a saved first-weekday choice (system locale, Sunday, or Monday) and an optional
second IANA time zone. `MonthCalendar.qml` builds a localized six-week grid. Settings > Date & Time owns both settings.
The notification model formats the second zone through a `date` child with `TZ` set only in that child; it accepts only
safe names resolving inside `/usr/share/zoneinfo`, and updates while the calendar is open. The taskbar's optional
seconds setting is also in the current shell package (`valkyrie-shell` pkgrel 57).

- **Built/checked:** core release tests passed (149 + 4 sounds + 2 store-helper, with the sandbox-restricted IPC socket
  test excluded after its bind failed); all 89 Qt release tests passed; the Qt release build passed; `qmllint` exited 0
  for `Taskbar.qml`, `NoticeCentre.qml`, `MonthCalendar.qml`, and `Notify.qml`, with only known unqualified-access notes.
  Offline `makepkg --force --noconfirm --nodeps --nocheck` passed for `valkyrie-shell 0.7.0-57`; `git diff --check` passed.
- **Not tried:** second-zone settings/display/persistence or clock-seconds behavior in a VM/rebuilt ISO. This environment
  has no `/dev/kvm`; the standalone offscreen `qml` attempt stayed open without output and was interrupted, so it is not
  a runtime check. Do not publish before runtime verification.

## Per-app notification quieting (Codex, 2026-12-15)

Settings > Notifications now lists senders found in notification history. Each app can be quieted, suppressing its
sound and ordinary pop-ups while leaving its notifications in history; urgent notifications still show, though the
quiet setting suppresses their sound. The service uses the notification's desktop-entry ID when available and falls
back to a sanitized app name. Notification history adds an optional `app_id` field, so older history JSON still loads.

- **Built/checked:** core release tests passed (149 + 4 sounds + 2 store-helper; the sandbox-blocked Unix-socket test
  was excluded); all 90 Qt release tests passed. Offline `makepkg --force --noconfirm --nodeps --nocheck` built
  `valkyrie-shell 0.7.0-58`; `git diff --check` passed.
- **Not tried:** editing the switches and checking popup/sound/history behavior in a running session or VM. This
  environment has no `/dev/kvm`; do not publish before runtime verification.

## Taskbar Quick Settings and tray controls (Codex, 2026-12-15)

The taskbar has a dedicated sliders icon that opens the full Quick Settings panel. Wi-Fi and Bluetooth status buttons
open their focused drawers directly. Bluetooth's existing `openPanel("bluetooth")` route starts `valkyrie-quick
--bluetooth` or switches a running panel into Bluetooth mode.

The System Tray settings page under Taskbar offers Always show, Show when relevant, Always hide, and Disabled for the
built-in controls and currently registered StatusNotifierItems. Hidden and passive app icons remain available through
the taskbar's arrow menu; Disabled entries are removed from both the bar and overflow. This visibility setting does
not stop an app, power down a radio, or disable a device. The tray watcher writes a private runtime snapshot for the
Settings page to discover app entries; `Shell` reloads saved visibility choices, so the running taskbar updates
without a restart. The shared `ValkyrieMenu` now accepts an optional custom icon source for the overflow list.

- Added `valkyrie-quick-settings-symbolic.svg` to hicolor actions and bumped `valkyrie-themes` to pkgrel 8;
  bumped `valkyrie-shell` to pkgrel 60 (including Kvasir's new desktop label).
- **Checked:** core release tests passed (149 + 4 sounds + 2 store-helper, excluding the sandbox-blocked Unix socket
  test); all 90 Qt release tests and the release build passed. `Taskbar.qml` and `ValkyrieMenu.qml` pass `qmllint` with
  only known unqualified-access notes. `valkyrie-themes 0.7.0-8` built; `valkyrie-shell 0.7.0-60` includes the tray
  work and Kvasir desktop name.
- **Not tried:** control visibility, the arrow menu, or popup positioning in a live session/VM. This environment has
  no `/dev/kvm`.

## Kvasir launcher label (Codex, 2026-12-15)

Renamed the picture viewer's desktop-entry display name from “Kvasir — Pictures” to “Kvasir - Image Viewer” so the
launcher and other desktop menus state its purpose. The desktop ID, `valkyrie-viewer` command, icon and MIME defaults
are unchanged. `desktop-file-validate` passed; display on a rebuilt ISO has not been tried.

## Fullscreen Do Not Disturb follow-up (Codex, 2026-12-15)

Settings > Notifications has an opt-in rule to turn on Do Not Disturb while a fullscreen app is focused. Odin exposes
the focused fullscreen state through its existing runtime window list. The taskbar and Quick Settings derive their
DND display from the same effective state; the notification process polls so the change takes effect while idle.
Starting automatic DND closes ordinary pop-ups but keeps critical ones visible. Toggling DND off from Quick Settings
while fullscreen also disables the automatic rule for that fullscreen session. The setting defaults off.

- **Checked:** core tests 149 + 4 sounds + 2 store-helper passed (the sandbox-blocked Unix-socket test was excluded);
  Qt tests 90 passed; Odin tests 48 passed; Qt release `cargo check` passed; Settings.qml `qmllint` exited 0 with only
  known unqualified-access notes; `git diff --check` passed. Offline `makepkg` built `odin-wm 0.7.0-18`.
- **Shell package not built:** attempts at optimized build/package of `valkyrie-shell 0.7.0-61` were terminated during
  Qt code generation without compiler diagnostics; a single-job build later stalled and was stopped. Unit tests and
  `cargo check` pass, but do not prove optimized shell binaries were produced.
- **Not tried:** no ISO or VM runtime check is possible here (`/dev/kvm` is unavailable). Owner rebuild and VM testing
  are required for fullscreen entry/exit, manual override, critical notifications, taskbar state and persistence before
  either changed package is published. Never restart Odin on the owner's live laptop.

## Daily Do Not Disturb schedule (Codex, 2026-12-15)

Settings > Notifications now offers a daily local-time Do Not Disturb schedule with editable 24-hour start and end
times. The interval is start-inclusive/end-exclusive, supports crossing midnight, and treats equal start/end as an
empty interval. Manual DND, fullscreen DND and scheduled DND combine into one effective state used by the notification
service, Quick Settings, and taskbar. Turning DND off during an active scheduled interval with the Quick Settings or
taskbar toggle disables the schedule; it can be re-enabled in Settings. The schedule is off by default.

- **Checked:** core release tests passed (149 + 4 sounds + 2 store-helper; the sandbox-blocked socket test was
  excluded); Qt release tests passed (90); `git diff --check` passed. Config tests cover the overnight window,
  boundaries, invalid values and override behavior.
- **Not tried:** optimized package build, ISO or VM behavior. A release `cargo check` attempt was terminated without
  diagnostics during Qt compilation; no shell pkgrel 62 archive was produced. `/dev/kvm` is unavailable here; retry
  the build and have the owner test local clock/time-zone changes and schedule persistence in a VM. See the latest
  handoff entry in `AGENTS.md`.

## Independent per-app notification controls (Codex, 2026-12-15)

Settings > Notifications now provides separate Pop-ups and Sounds switches for each app discovered in notification
history. Disabling one leaves the other on, and the history is retained. DND still suppresses ordinary pop-ups/sounds;
critical alerts continue to appear despite DND or a per-app pop-up switch, while the per-app sound choice also applies
to critical alerts. Existing `quiet_notification_apps` settings load as both pop-ups-off and sounds-off; newly saved
preferences use separate `notification_popup_off_apps` and `notification_sound_off_apps` lists. Shell pkgrel is 63.

- **Checked:** core release tests passed (149 + 4 sounds + 2 store-helper, excluding the sandbox-blocked socket test);
  all 91 Qt release tests passed, including per-app/DND/critical policy cases; `git diff --check` passed.
- **Not tried:** optimized package build, Settings interaction or actual pop-up/sound behavior in a VM or rebuilt ISO.
  The current environment's `cargo check` attempt was terminated during Qt compilation without diagnostics. Verify
  with the owner-built ISO before publishing.

## Per-app notification priority (Codex, 2026-12-15)

Each app listed in Settings > Notifications now has an urgency choice: Application default, Low, Normal or Critical.
Overrides are applied before history, DND, sound and pop-up policy decisions. Critical overrides show through DND and
the per-app Pop-ups-off switch, while the per-app Sounds-off switch can still mute them. Missing map entries preserve
the sender's urgency; invalid app IDs or urgency values in the saved JSON are discarded. Shell pkgrel is 64.

- **Checked:** core tests passed (149 + 4 sounds + 2 store-helper; sandbox-blocked socket test excluded); all 92 Qt
  tests passed, including priority override behavior; `git diff --check` passed.
- **Not tried:** optimized package, Settings UI, ISO or VM behavior. An earlier release `cargo check` attempt stopped
  without diagnostics during Qt compilation; runtime verification must happen from an owner-built ISO before publish.

## Per-app notification master block (Codex, 2026-12-15)

Settings > Notifications adds an allow/block switch for each app. Blocking prevents pop-ups and sounds even for
Critical urgency, but retains the notification in history. The app's pop-up, sound and urgency settings remain saved
and their controls are disabled until notifications are allowed again. Shell pkgrel is 65.

- **Checked:** core tests passed (149 + 4 sounds + 2 store-helper; the sandbox-blocked socket test excluded); all 92
  Qt tests passed, including the blocked-critical policy; `git diff --check` passed.
- **Not tried:** package build, Settings interaction, ISO or VM behavior. Runtime testing with an owner-built ISO is
  still required.

## Týr terminal preferences (Codex, 2026-12-15)

Added a right-click menu entry and Ctrl+, shortcut for Týr's persistent font size, palette and scrollback preferences.
The palette follows system appearance by default; palette/font changes apply immediately, while the scrollback size
is used when new panes start. Preferences live in `~/.config/valkyrie/terminal.json`. The owning `tyr-terminal` package
is now pkgrel 2.

- **Checked:** release build passed for `valkyrie-terminal` using the offline apps workspace. No tests were run.
- **Not tried:** package build, UI behavior, preference persistence, ISO or VM behavior. The current environment has
  no `/dev/kvm`; verify on an owner-built ISO.

## Týr active-program close prompt (Codex, 2026-12-15)

Týr now asks for confirmation before closing its window when a foreground application or explicitly launched command
is still active. Idle interactive shells close without a prompt. Escape or clicking outside keeps the window open.
The check uses the PTY foreground process group; detached/background jobs are not detected. `tyr-terminal` is pkgrel 3.

- **Checked:** the `valkyrie-terminal` release build passed after the close prompt was added; no tests were run.
- **Not tried:** prompt interaction, process detection, package/ISO or VM runtime. `/dev/kvm` is unavailable here.

## Týr Kitty keyboard mode support (Codex, 2026-12-15)

Enabled Kitty keyboard mode negotiation in `alacritty_terminal` and implemented CSI-u key-press encoding for Týr's
supported key set. Modified presses include Shift, Alt, Ctrl and Super; event-type mode includes the press marker.
Plain unmodified text remains UTF-8 unless the client requests all keys as escape sequences. Alternate-layout,
associated-text, and key-release reports are still open. `tyr-terminal` is pkgrel 4.

- **Checked:** offline locked release build passed for `valkyrie-terminal`; no tests were run.
- **Not tried:** interactive client compatibility, package/ISO or VM runtime. Validate with a Kitty-protocol client.

## Quick Settings tile customization (Codex, 2026-12-15)

Settings > Quick Settings can now show/hide and reorder the Wi-Fi, Bluetooth, Night light, Do not disturb and Power
mode tiles. Their visible order is stored in `quick_tiles`; existing configs default to all five. The panel reads the
saved order when it opens, while volume, brightness and media controls remain available with zero tiles. Shell pkgrel
is 66.

- **Checked:** offline locked `valkyrie-core` check passed. Qt compilation was attempted with a release build and a
  lower-memory check; both processes disappeared while compiling Qt/cxx-qt without an exit status or compiler
  diagnostic. No tests were run.
- **Not tried:** Qt compile/lint, Settings UI, persistence, rebuilt ISO or VM/hardware behavior. Verify before publish.

## Thor process grouping and per-process disk rates (Codex, 2026-12-16)

Thor's process list now has collapsible “Your processes” and “System and other users” groups with per-group counts.
System and other-user processes are included by default, with a checkbox to hide them. Each group is capped at 120
rows independently, so a large user process list does not crowd out system entries. Suspend and end-task controls stay
limited to processes owned by the signed-in user. The table also reports sortable per-process read/write rates from
`/proc/PID/io`; inaccessible or first-sample counters appear as unavailable. `valkyrie-shell` is pkgrel 84.

- **Checked:** offline locked release build of `valkyrie-qt` succeeded; `qmllint` exited 0 with existing
  unqualified-access/ComponentBehavior notes; PKGBUILD shell syntax and `git diff --check` passed. No tests were run.
- **Not tried:** interactive group expansion/filtering, live disk rates, VM, rebuilt ISO or hardware behavior.

## Wallpaper slideshow and Wallpaper Engine scene selection (Codex, 2026-12-16)

Settings > Wallpaper now supports a slideshow over the local system/user wallpaper gallery, with 5/10/30/60/120/360
minute intervals, ordered or shuffled selection, and per-desktop overrides. Wallpaper Engine `scene.pkg` files already
downloaded by Steam are discovered across common native/Flatpak Steam roots and VDF-listed libraries. A selected scene
is launched behind the desktop through the optional [`linux-wallpaper-engine`](https://github.com/wqLouis/linux-wallpaperengine)
Wayland layer-shell renderer; if the renderer is missing ValkyrieOS displays the project's static preview. The lock
screen uses that preview. This references the [KDE plugin](https://github.com/RainyPixel/wallpaper-engine-kde-plugin)'s
local Workshop discovery and scene selection, while avoiding its Plasma-only plugin API. The KDE plugin also supports
Web and video content; this first pass does not.

- **Checked:** offline locked release build of `valkyrie-core` and `valkyrie-qt` succeeded; `qmllint` exited 0 for
  `SettingsSpecial.qml` (existing warnings remain); no tests were added or run.
- **Not tried:** Steam library discovery against a user's real Steam installation, scene renderer installation or
  playback, slideshow timing, lock-screen preview, VM, rebuilt ISO or hardware. `valkyrie-shell` pkgrel 85 and
  `valkyrie-lock` pkgrel 10 contain the changes. No ISO or package repository was published.

## Live wallpapers, app shortcuts and notification controls (2026-12-16)

The local browser follows the [KDE plugin](https://github.com/RainyPixel/wallpaper-engine-kde-plugin)'s Workshop
project format. Open Settings > Wallpaper and choose Wallpaper Engine. Steam installs Workshop content. Add another
Steam library, project directory or assets folder manually if needed. Search by title or ID and filter by favorites
or type. Only local video, scene and local HTML projects are offered. A rescan refreshes the list.

- The dock launches a separate `--video-wallpaper` process for muted Qt Multimedia loops on the available outputs.
  The scene backends are [linux-wallpaper-engine](https://github.com/wqLouis/linux-wallpaperengine) and
  [linux-wallpaperengine](https://github.com/Almamu/linux-wallpaperengine). Each needs the original assets directory
  and uses its own command-line arguments. Re-select the scene after adding assets. The first player may produce sound.
  Web projects use [wallpaper-engine-hyprland](https://github.com/RainyPixel/wallpaper-engine-kde-plugin/tree/main/hyprland)
  with its default restrictions. A unified Wayland renderer can also play scene and web projects when exposed as
  `linux-wallpaperengine-kde`; ValkyrieOS passes it the local project folder, active outputs, scaling mode and FPS
  limit, and mutes scene audio. It may locate Steam assets automatically. These third-party executables are optional
  and unbundled. Only use projects you trust.
- Missing players, pause and playback failures fall back to a still image. A failed player is retried on explicit
  restart or a new selection. Fullscreen pause defaults on, battery pause defaults off. Playback starts over on resume.
  The lock screen uses the still resolver. Slideshow choices range from a minute to a day. Right-click the desktop
  for previous, next, pause or resume as applicable. Source selection is per workspace or shared by all four.
- The launcher, taskbar and Super+K read declared [desktop actions](https://specifications.freedesktop.org/desktop-entry-spec/latest/extra-actions.html).
  Quick Search shares the Settings page index, accepts app, action, window, settings, file and type filters, and
  searches local names on a cancellable worker. Snip without a file starts a region capture and opens the result.
- Notification timers last 15, 30, 60, 120 or 240 minutes. Cancel timer preserves scheduled and fullscreen rules.
  The centre supports Ctrl+F, critical-only filtering and expandable cards. Sender rules remain available after
  history expiry. Settings can exclude an app from future saves and expire messages after 1, 3, 7, 14 or 30 days.
  The default keeps up to 100 messages without an age limit. Shortening the retention period asks for confirmation.
- The shell, lock screen, Files and Baldr must be upgraded together so programs writing shared preferences understand
  the new fields. Freyja's end-of-video and repeat change travels in the same release. No new ISO dependency.
- Offline release builds succeeded for core, Qt, lock, Freyja and Baldr. All 12 changed QML files passed lint with
  only the project's known notes. Graphical behavior, external players and physical displays remain unverified.

## Yggdrasil encrypted vaults (2026-12-17)

Added a native Qt Vaults panel in Files, available from the sidebar/background menu and `valkyrie-files --vaults`.
Create named gocryptfs vaults, unlock/open them, move selected files or folders into them, and lock them explicitly.
The toolkit-free backend is `valkyrie-core/src/vaults.rs`; Qt uses a separate asynchronous `VaultModel` and
`FilesVaults.qml`. No GTK or Plasma runtime is added. `yggdrasil-files` is now 0.7.0-33 and depends on gocryptfs/FUSE;
`gocryptfs` is also explicit in the ISO package list.

Plaintext mounts live in the private session runtime directory, ciphertext under the Valkyrie data directory.
Passphrases are piped to the helper, with no key/password logging or saved password. Vault paths are excluded from
Files previews, recent entries, saved folder profiles and restored tabs; Trash, Quick Look, wallpaper, favorites,
shortcut and archive actions are unavailable inside vaults. External apps can keep their own data/history. Closing
Files or locking the screen does not lock vaults automatically. Import, password changes and vault removal remain open.

Transfers and lock/unlock operations coordinate across Files windows through flock; an explicit unlock-on-drop
avoids a concurrently forked helper extending the lock lifetime. Busy mounts are never force/lazy-unmounted.
Transfers refuse to copy a vault's ciphertext or its parent directories into itself. Fixed an existing cross-filesystem
move failure: after successful copying, a failed original deletion now preserves the destination copy and reports its
location instead of deleting it. See the Qt README for backup and original-data-remanence limitations.

- **Checked:** core release tests (159, including the opt-in real gocryptfs test; plus 4 sounds and 2 helper) and Qt
  release tests (98) passed. Real initialization and correct/wrong passphrase checks ran without mounting; helper
  output, including the disposable test recovery key, was discarded. Files release builds passed, and all three
  changed QML pages linted with only known unqualified-access/ComponentBehavior notes. Two invalid pre-existing
  `iconName` assignments on Files' drop-choice buttons were removed. PKGBUILD syntax and diff whitespace checks passed.
- **Rendered:** `valkyrie-files --vaults` started in isolated temporary HOME/XDG directories with Qt's software,
  offscreen/minimal backends. The initial Vaults panel was inspected from a minimal-backend PNG; there were no
  startup QML errors. This was not an interactive Wayland/Odin test.
- **Tried in a VM by Claude (2026-12-17):** create, wrong passphrase, unlock, Move to vault, lock refused while a file
  is open, lock with the vault showing. **Not tried:** two Files windows at once by hand, undoing a move after
  locking, an ISO or real hardware.


## Týr expanded preferences (2026-12-18)

Added nine saved behavior controls, a scrollable settings panel, Select all and Copy all output.
Offline release build and 19 terminal tests passed. Graphical interaction and package installation
remain unverified. See apps/README.md for the controls.

Týr follow-up: six appearance/search controls added (font source, line spacing, cursor shape, scrollback indicator,
case matching and regex search). Invalid expressions are reported. Release build and 20 terminal tests passed;
graphical verification remains pending.

Týr tab/application follow-up adds tab placement, numbered labels, independent split-folder inheritance,
alternate-screen wheel translation and application clipboard-write controls. Existing defaults are retained.
Release build and 20 tests passed; graphical checks and publication remain pending.
