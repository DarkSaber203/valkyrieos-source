# valkyrie-qt

The ValkyrieOS desktop programs, written in Rust with
[cxx-qt](https://github.com/KDAB/cxx-qt) 0.10 and QML (the Wayland lock screen lives in `../valkyrie-lock`).
The completed migration notes and what has been tried are in `../docs/qt-port.md`.

| Program | What it is |
|---|---|
| `valkyrie-dock` | The taskbar: launcher, pinned and running apps, the notification area (StatusNotifierItem and `dbusmenu`) with a Plasma-style icon-grid overflow popup for hidden tray entries, the updates tray icon (ValkyrieOS logo with a green check mark when up to date or red download arrow when updates are waiting; clicking opens `valkyrie-store updates`), a dedicated sliders button for Quick Settings, sound, battery, Wi-Fi and Bluetooth icons, the recording clock, the clock (calendar and notifications, optional seconds and 12/24-hour format). Settings > Taskbar controls icon size and optional auto-hide, while System Tray settings control icon visibility. Quick Settings opens the full control panel; Wi-Fi and Bluetooth open their own network/device drawers. Right-click the clock for time and quiet options. Right-click an app for shortcuts declared by its desktop file. Left-click an app to activate it or launch it, middle-click to launch another instance, and hover a running app for per-window previews (middle-click a preview to close that window). It also draws the wallpaper and writes where its buttons are to `$XDG_RUNTIME_DIR/valkyrie-taskbar`, so the panels open above them. |
| `valkyrie-store` | The Store: apps from the Arch and CachyOS repositories, Flathub and (only when turned on, after a warning) the AUR. Picks, sections, search, app pages, My Apps and updates; installs, removals and updates happen in the window, with polkit asking for the password. Each active app card, detail page and pending update row shows a live progress bar, numeric percent and phase; when the package tool has not reported a measurable percent yet, the label shows 0% while the bar remains indeterminate. Update all marks completed source/package rows as complete while the other sources continue. `valkyrie-store updates` opens the updates page. Repository work goes through `valkyrie-store-helper` (in `../valkyrie-core`). |
| `valkyrie-launcher` | The apps menu, growing out of the taskbar's launcher button: user profile photo (or initials), favourites, all apps and groups, search (Enter opens the first, Down goes into the list), places, and Sleep, Restart, Shut down, Lock and Log out. Right-click an app to run its desktop actions, pin it, add it to the desktop or open it on the second graphics card. `--power` shows the power menu above the power button. Running it again closes it. |
| `valkyrie-osd` | The volume, brightness and workspace pop-up. Odin runs `valkyrie-osd volume up\|down\|mute`, `brightness up\|down` and `workspace N`; later presses go to the pop-up already open through a socket. |
| `valkyrie-quick` | Quick Settings, above the taskbar's status icons: configurable Wi-Fi, Bluetooth, night light, timed Do not disturb and power-mode tiles (Settings can hide and reorder them; changes apply the next time the panel opens), volume and brightness sliders, a live MPRIS media card (previous, play/pause and next), the battery, Lock and All settings. Its Networks drawer shows the active connection and nearby unsaved networks; saved networks and their per-network Auto-connect controls are in Settings > Network. The panel takes keyboard focus so Escape dismisses it without affecting the window behind it. Closes the notification centre when it opens. Running it again closes it. |
| `valkyrie-notify` | Notification service (`org.freedesktop.Notifications`) with actions, sounds, a countdown that pauses on hover, and a clock panel with a collapsible calendar. Press Ctrl+F to search senders and message text or filter critical alerts. Click a card to expand it. Right-click to copy, remove, block alerts or change history preferences for the sender. Settings > Notifications keeps app rules available after clearing history, including pop-ups, sounds, priority and history. Up to 100 saved messages live in `~/.local/state/valkyrie/notifications.json`, with optional expiry. Quiet hours support a daily schedule, fullscreen rule and 15-minute to 4-hour timers. Critical alerts bypass quiet hours unless blocked. `valkyrie-notify toggle`, `clear` and `dnd` work from the command line. |
| `valkyrie-settings` | Settings has 28 pages and subpages (appearance, display, network, firewall, Bluetooth, sound, notifications, taskbar, power, keyboard, shortcuts, mouse and touchpad, accessibility, lock and privacy, users, date and time, language and region, default and startup apps, printers, updates, storage, about), with a search box over the sidebar. Firewall settings use UFW for enable/disable, incoming port allow/block rules, numbered rule review and removal; privileged actions ask through polkit. Wallpaper supports per-desktop images, time-of-day backgrounds, configurable slideshows, muted local video loops and a searchable Wallpaper Engine library. Steam manages Workshop downloads. Date & Time and Taskbar settings control 12/24-hour format and whether seconds appear in the taskbar clock; Date & Time also controls the calendar's first weekday (system locale, Sunday or Monday) and an optional second time zone. Default Apps includes the fixed common categories, custom MIME-type mappings to installed apps, and a system-default reset; Keyboard settings include a configurable Compose key; Accessibility includes Bounce Keys. Lock screen & Privacy can optionally show the current media track while locked (off by default). Storage can find large personal files and open them in Files. Updates lists recent completed pacman transactions and Flatpak app/ref changes from system and user history. About shows software/hardware details, offers Copy these details for support, and can change the computer name after authorization. `valkyrie-settings PAGE` opens on a page (`display`, `network`...). `--startup-apps` starts the apps chosen to run at log in, with no window. |
| `valkyrie-files` | Files: tabs, an editable location bar (click the pencil or press Ctrl+L to type a path), current-folder and recursive search, type/date/case and size filters, and optional bounded UTF-8 content search of local documents/code (512 KiB per file, 32 MiB per search), the Trash, favorites, drives (open, LUKS unlock, Eject), named encrypted vaults (create, unlock, open, lock and Move to vault), network places, a details panel, and right-click menus. Configure Yggdrasil has KDE-style General, Startup, View Modes, Navigation, Previews, Panels, Sidebar, Confirmations, Trash and Services pages. Preferences save sort, hidden files, grid/list/compact view, optional size/modified/permissions columns, date and permission formats, per-folder view profiles (local folders), panel visibility/width, sidebar sections, tab placement and split-close behavior, single-click opening, image/video/folder preview switches, local/remote preview size caps and MIME allowlists, search type/date/content mode, startup at the last folder, recursive local search, confirmation prompts, tooltip visibility, context-menu services and optional age-based Trash cleanup. The Previews page can clear Yggdrasil's generated thumbnail cache after confirmation. Preference switches and drop-downs use the shared Nordic colors and typography while retaining the same KDE-style categories and layout. Remote previews are off by default. Marquee selection auto-scrolls when dragged near the top or bottom edge. Folder, sidebar and mounted-drive drop targets label the proposed Copy or Move action while dragging; Trash labels its action Move to Trash. Press F3 for a second folder pane; select items and copy or move them to the other side. Copy, move, paste and duplicate show byte progress; up to 20 additional operations queue while one runs, with Cancel for the active operation and Clear queue for pending ones. Name conflicts offer Keep both, Skip conflicts, Replace (the old item goes to Trash and is covered by Undo), or Cancel. `valkyrie-files [FOLDER \| FILE \| trash: \| network:]`; a file opens its folder with it selected. Space opens Quick Look. |
| `valkyrie-quicklook` | Quick Look: layer-shell overlay previewing pictures, text (first 48 KiB), PDF first pages (`pdftoppm`), folders, video and sound (`QtMultimedia`), and fallback file details. Space/Escape/Q closes, Enter opens the file, Left/Right step through multiple files. |
| `valkyrie-archive` | Archives: list and unpack (`valkyrie-archive FILE`), unpack immediately (`--extract FILE...`), or pack into `.zip`, `.tar.gz`, `.tar.xz` or `.7z` (`--compress PATH...`), using `bsdtar`. |
| `valkyrie-viewer` | **Kvasir - Image Viewer**: view a picture with neighbours in the same folder a key away. Left/Right step, +/- or Ctrl+wheel zoom, 0 fits, R turns, E opens the picture editor, Delete moves to Trash, Escape closes. |
| `valkyrie-overview` | Workspace overview (Super+W): four workspaces and their windows, with up to 16 window snapshots; right-click to move, show a window on all workspaces, toggle Always on Top, or close. |
| `valkyrie-clipboard` | Clipboard history (Super+V): reads `cliphist`, search, pick to copy/paste, forget one, or clear all. |
| `valkyrie-switcher` | Alt+Tab window switcher: reads Odin's window list and live BGRX thumbnails, shown in a layer-shell overlay. |
| `valkyrie-search` | Quick Search (Super+K) has filters for apps (`app:`), shortcuts (`action:`), windows (`window:`), Settings (`settings:`), files (`file:`) and apps that open a file type (`type:pdf` or `type:image/png`). Right-click or use Shift+F10 for more actions. Alt+Enter reveals a file in Files. Recent files, calculator, unit/currency conversions, `>` commands and web search are available in All. |
| `valkyrie-emoji` | Emoji and symbols (Super+.): categories, search in English and the desktop's language, skin tones, recents, copies and pastes via Odin. |
| `valkyrie-hud` | Performance overlay (Super+H): live CPU, GPU, memory, Wi-Fi/Bluetooth, volume, replay, and Game Mode controls. |
| `valkyrie-picker` | Colour picker (Super+Shift+C): captures the screen with `grim -t ppm -`, shows a magnifier and pixel grid, Tab cycles Hex/RGB/HSL, click copies. |
| `valkyrie-desktop` | Desktop icons on the bottom layer (`LayerBottom`): Trash and `~/Desktop`, drag-to-arrange/folder/Trash, folder Glance card, right-click menus, Add app to desktop, Properties, live `inotify` watching. |
| `valkyrie-monitor` | System Monitor (Ctrl+Shift+Esc): searchable process table grouped into collapsible “Your processes” and “System and other users” sections, with system/other-user entries shown by default; users can hide that group. The table shows PID, user, state, threads, CPU, memory and sortable per-process disk read/write rates; process details, suspend/resume, End task, confirmed Force quit and End process tree are available for the current user's processes. Process I/O rates are sampled from `/proc/PID/io` and show unavailable until two readable samples exist. Performance shows 60-point CPU, per-core, memory, network, aggregate disk-I/O and GPU graphs (NVIDIA utilization, VRAM, temperature, power and clocks via `nvidia-smi`; AMD/Intel via driver counters), load average, uptime, CPU model and RAM/swap details. Storage shows mounted-volume capacity (`--page performance\|disks`). |
| `valkyrie-notes` | Notes (`Documents/Notes/*.md`) and Quick Note (`--quick`, Super+N): auto-save, pins (`.pinned`), search, and Markdown preview (`Ctrl+P`). |
| `valkyrie-snip` | Picture editor (`valkyrie-snip PICTURE`, opened automatically after screenshots and via Super+Shift+A): Pen, Highlighter, Arrow, Box, Text, Hide (pixelate), Crop, Undo/Redo, Delete (Trash), Copy (`wl-copy --type image/png`) and Save (`Name edited.png`). |
| `valkyrie-security` | The security setup: signs the boot files, walks through shim's blue screen or Setup Mode, turning Secure Boot on and automatic unlocking with the TPM, makes a recovery key, and shows how the computer is protected. Opens by itself after an installation (`--startup`) and from Settings > Lock & Privacy. Work as root goes through `valkyrie-boot` (in `../valkyrie-core`). See `../docs/security-setup.md`. |
| `valkyrie-screencast-picker` | Visible frosted-glass source chooser for xdg-desktop-portal-wlr: searches and selects the exact screen/window label supplied by the portal; Enter shares, Escape cancels. |
| `valkyrie-welcome` | The welcome screen, in English, Spanish, French, German and Portuguese: guides, links (from `/usr/share/valkyrieos/welcome-links.conf`), set-up steps and, on the live system, the installer. `--startup` (how Odin opens it at log in) does nothing once "Launch at start" is off. |

- `src/`: the Rust objects the pages use (`shell.rs`: theme colours, settings, translations, starting programs;
  `taskbar.rs`; `tray.rs`; `store.rs`; `launcher.rs`; `quick.rs`; `osd.rs`; `notify.rs`; `welcome.rs`; `files.rs`;
  `quicklook.rs`; `archive.rs`; `viewer.rs`; `overview.rs`; `clipboard.rs`; `switcher.rs`; `search.rs`; `emoji.rs`;
  `hud.rs`; `picker.rs`; `desktop.rs`; `monitor.rs`; `notes.rs`; `snip.rs`; `screencast_picker.rs`; `settings.rs` with its pages in `settings/`),
  shared code from `../valkyrie-core` (the Store's catalogue and search are in its `appstream.rs` and `store.rs`; the
  panels' logic in `launcher.rs`, `quick.rs`, `osd.rs` and `notices.rs`; archive logic in `archive.rs`; unit/currency
  conversions in `convert.rs`; `valkyrie-sounds` also lives in `../valkyrie-core`).
- `qml/`: the pages, built into the programs as the `Valkyrie` QML module.

## How Settings works

Each page is a Rust function (`src/settings/*.rs`) that lists what it shows: headings, notes, rows with their
controls (switch, list, list with a search box, slider, button, text, a field with a button, a clock), lines of
buttons, level bars, and a few pieces only one page has (themes, accents, wallpapers, the screens, shortcuts, users,
about). `Settings.qml` draws the list; using a control sends its number and new value back to Rust, which runs the
handler kept for it. Slow commands run on threads (`ui::later`, `ui::background`) and the page is drawn again when
they answer; `ui::every` runs a function four times a second while the page is open (Display, Sound). Questions
(Wi-Fi password, "Empty Trash?") go through `ui::ask`. The logic that is not about the window (Wi-Fi through
NetworkManager's D-Bus, default apps in `mimeapps.list`, startup apps, the input methods, file operations) is in
`../valkyrie-core`.

## How Files works

`FilesModel` (`src/files.rs`) keeps the tabs and where each one is, and reads a folder on a thread of its own (a slow
network folder never freezes the window; an answer for a place already left is dropped). It hands QML JSON: the
tiles, the sidebar, the Network page, and the menus as lists of actions. QML keeps the selection and sends the
chosen action back to `act`, with the answer to its question (a new name, "yes, delete"). A folder on screen is
watched with inotify and read again when it changes. No GIO and no gvfs: file types, the Trash, recent files,
drives (UDisks2) and network places are in `../valkyrie-core` (`mime.rs`, `fileops.rs`, `recent.rs`, `udisks.rs`,
`remote.rs`).

Network places: `sftp://` is opened with `sshfs` (OpenSSH: `~/.ssh/config`, the agent, all key types). The first
time, Files shows the computer's fingerprints and asks whether to trust it; a password, when keys are not enough,
is typed into Files and given to sshfs on its input. Other addresses (`smb://`, `ftp://`, `dav://`, `nfs://`) go
through KDE's `kio-fuse`, which asks for passwords in KDE's own dialog and keeps them in KWallet. Why sftp is not
on kio-fuse too is in `../docs/qt-port.md` ("What run 6 found").

Vaults: choose **Vaults** in the sidebar or background menu, or run `valkyrie-files --vaults`.
Create a named vault with a confirmed passphrase of at least 12 characters, then unlock it. Right-click existing
files/folders and choose **Move to vault…**, or use ordinary copy/paste and Split View to add items. Lock from the
Vaults panel when finished. Closing Files or locking the screen does **not** automatically lock vaults.

`valkyrie-core::vaults` invokes [gocryptfs](https://man.archlinux.org/man/gocryptfs.1) on a worker through
`VaultModel` (`src/vaults.rs`). Ciphertext lives in `$XDG_DATA_HOME/valkyrie/vaults/<id>/encrypted` (normally under
`~/.local/share`); `vault.json` holds only the display name. The plaintext mount lives in
`$XDG_RUNTIME_DIR/valkyrie/vaults/<id>`. A proper private runtime directory and FUSE are required to unlock.
Passphrases go through stdin, never arguments, environment variables or saved settings. Rust erases its owned
buffer on drop; this does not guarantee erasure of GUI copies or swapped memory. Back up the **entire encrypted
folder**, including `gocryptfs.conf`; there is no built-in passphrase recovery.

Lock uses a normal unmount and reports busy files/terminals instead of forcing it. Files transfers take a shared
inter-process lock so another Yggdrasil window cannot lock between items. Stale tabs/history return Home after a
lock, and locked mountpoints reject ordinary writes. Copying a vault's backing storage (including a parent such
as Home) into itself is refused. A completed copy is kept if removing the original fails, with its location reported.
Symbolic links remain links: their external targets are not imported or encrypted by a move.

Files disables previews, Quick Look, saved folder-view paths, restored vault tabs, recent-file entries, favorites,
wallpaper/shortcut/archive actions and Trash for vault contents. Delete for good still requires confirmation;
conflicts offer Keep both or Skip. Explicit Open/Open with and copy/move out remain available. Other apps can save
copies/history outside the vault, and moving originals does not erase existing thumbnails, backups or snapshots.
Vaults provide encryption at rest; they do not isolate files from programs running as you while unlocked.

## Build

Needs Qt 6 (`qt6-base`, `qt6-declarative`, `qt6-wayland`, `qt6-svg`, `qt6-multimedia`, `qt6-multimedia-ffmpeg`), `layer-shell-qt` and a C++ compiler; `qmake6`
must be on the PATH. No CMake. `cargo build --release`, `cargo test --release`.

## Not there yet

- **Security setup (2026-12-17):** every page was used in a VM. Not tried on a real computer, next to a real Windows or
  with Orca; its texts are only in English; "Remind me later" was tried at one step and is unit-tested for the others.
- **Yggdrasil vaults (2026-12-17):** mounting, moving files in, busy-file locking and the lock/unlock panel work in a
  VM; several Files windows at once and real hardware are not tried.
  Importing existing external vaults, changing passphrases, renaming/removing vault records, and automatic locking
  on screen lock/logout are not implemented. Baldr's photo Locked Folder remains separate.

- **Screen-share chooser:** `valkyrie-screencast-picker` implements xdg-desktop-portal-wlr's dmenu contract and can
  display and select the source labels it sends. The portal supplies no thumbnails, output refresh details, cursor-mode
  toggle or restore-token control, so this is a styled searchable list rather than the planned live-preview portal UI.
  Tried in a VM (2026-12-14) through the real portal from Firefox: a window and the whole screen were shared, Escape
  cancels. Labels drop xdpw's internal window IDs and the screen's repeated description. Not in a rebuilt ISO yet; not
  tried with Discord or OBS.

- **Wallpaper Engine** uses local Steam downloads and folders added in Settings > Wallpaper. The dock plays videos
  with Qt Multimedia. Scene projects work with [linux-wallpaper-engine](https://github.com/wqLouis/linux-wallpaperengine)
  or [linux-wallpaperengine](https://github.com/Almamu/linux-wallpaperengine), when installed with the original
  assets folder. Web projects use the standalone [RainyPixel Wayland host](https://github.com/RainyPixel/wallpaper-engine-kde-plugin/tree/main/hyprland).
  Both types can also use the generic Wayland `linux-wallpaperengine-kde` renderer, which handles scene and web projects
  in one process. These external players are optional and unbundled. Choose trusted projects. A missing or failed
  player falls back to a still. Pausing for fullscreen apps is on by default, and pausing on battery is optional.
  Resuming restarts playback. The lock screen uses stills only. Workshop downloads in Settings and an independent
  wallpaper per physical display remain open; the renderers still need graphical validation in Odin.

- Files preference and layout additions (panel visibility/width, sidebar sections/favorite order, tab restore, new-tab
  behavior, path editing, click mode, list layouts, recursive local search, sorting, thumbnails). Tried in a VM
  (2026-12-14): the Preferences panel, list view, sort by size, subfolder search past an unreadable folder, a copy
  with progress and Cancel onto a slow drive (the partial copy is removed), a full disk (reported, partial copy
  removed), Undo of a move and of Trash (only what was just trashed comes back), and preferences kept after a restart.
  The preference switches and drop-downs now use ValkyrieOS's Nordic colors and typography while keeping the existing
  KDE-style category sidebar and page layout. The list view now has size and modified columns when there is room, and
  recursive search results show their parent folder in list mode; a
  close-during-transfer guard now waits for cancellation cleanup. Tried in a VM (2026-12-14, second round): Size
  column and folder of each subfolder-search result in list view, the type filter (Images), Start at the last folder,
  a subfolder search that hits the 50,000-item limit (now says it stopped early), and Cancel transfer and close (the
  window closes, the partial file is removed). Not tried: tab restore, single click, favorite order, the
  scanned-items count and Cancel search (searches in the VM finished too fast to see them). The type filter is kept
  between sessions, so a filter left on still applies to the next search. Conflict choices were tried in a KVM VM on
  2026-12-15: pasting a clashing name showed the dialog, Replace put the old file in the Trash, and Undo (the button,
  and now Ctrl+Z) brought it back. A Replace that would trash the very file being copied keeps both instead. The
  modified-date search filter has not been tried in a VM. F3 Split View was tried in a VM (copies
  between the panes, also onto an encrypted stick; the details panel hides in split view so both panes fit). The
  pending transfer queue was not seen working: VM copies finished before a second one could queue. Optional local
  UTF-8 document/code content search, case-sensitive matching and file-size bands are now implemented; generated
  thumbnail-cache clearing is also available from Configure Yggdrasil > Previews. Tried in the rebuilt 2026-12-14 ISO
  in UEFI QEMU: content search found a term in a file, case-sensitive mode filtered it out, the 1–100 MiB band kept
  a 2 MiB file, and cache clearing showed its confirmation. The Trash drop target showed “Move to Trash” while dragging
  a disposable file; dropping it moved it into the VM Trash. Search preference persistence, other drop targets and
  Ctrl-copy behavior still need checks. The status row sends polite, throttled announcements for searches and
  transfers; actual screen-reader output has not been tried. Remote Cancel was tried in the rebuilt ISO against a
  reserved unreachable SFTP address: the button appeared, canceled the attempt, and no late error appeared. KIO-Fuse
  calls have a 15-second D-Bus timeout, but the mount call itself cannot be interrupted and may finish in the
  background; KIO timeout/cancellation against a slow network server has not been tried.
  Copy, move, paste and duplicate now show byte progress and can be cancelled; up to 20 additional operations queue
  while one transfer runs.
  copy/move/duplicate/rename/Trash/new-item actions have a bounded in-memory Undo action. Restoring from Trash is
  also undoable; undo sends the restored item back to Trash. Delete-for-good and Empty Trash remain outside the journal.
  Locked non-system LUKS volumes now appear in Mounted Drives and ask for a passphrase before UDisks unlocks and mounts
  them; passphrases are not saved. Tried in a VM with an encrypted virtual USB stick: a wrong passphrase is refused
  with UDisks' message, the right one opens it, and Eject locks it again and switches the stick off. Not tried with
  a real stick or a passphrase prompt from polkit (the live user is allowed without one).

- Files on other desktops (owner's CachyOS + KDE Plasma desktop, 2026-12-14): the window buttons are now drawn by
  `WindowBar.qml` itself (Breeze draws minimise and maximise as chevrons); folder previews ask the icon theme for
  standard sizes (an odd size let Qt pick Breeze's white-outline 24@2x folder); the drive pictures come with
  `yggdrasil-files`, with the theme's drive icon as a fallback. Tried in the VM with Breeze Dark and
  `XDG_CURRENT_DESKTOP=KDE`, not yet on KDE itself. With other icon themes, folders with something inside still
  show as tiles of their contents and empty ones as the theme's folder, by design.

- Run 16 (separate Power and Battery pages, battery use by app): tried in the VM with a pretend draining battery and
  the QEMU power button ("Do nothing" kept it up, "Shut down" powered it off). Not tried: the lid, real hours on a
  real battery, GPU-heavy apps, and the charge limit and history graph on the new Battery page (the pretend battery
  had neither); the per-app figures are estimates and have not been checked against a power meter.

- Run 15 (video thumbnails in Files): tried in the VM (local folder, Quick Look, details panel, 12 videos over
  sshfs with 30 ms added). Not tried: a real NAS, very large or broken videos over a slow link (each try is cut off
  after 15 s locally, 30 s remotely, and not retried in that window), HEVC/AV1 files without the codec.

- Run 14 (Files: touchpad scrolling, eXtern-style Mounted Drives, big remote folders): tried in the VM with the
  rebuilt Files copied in (`2026-12-13`; details in AGENTS.md). Not tried: two-finger scrolling on a real touchpad
  (the VM has none; the cause, a `WheelHandler` taking only mice, was confirmed with Qt itself), Eject from the new
  drive cards, a real NAS or a slow internet link (tested with sshfs over loopback with 30 ms added).
  Folders on network file systems (now including a NAS mounted in fstab) show picture thumbnails but no folder
  mosaics.

- Run 13 (taskbar hover previews of each window, battery popup with power modes): tried in the VM from the rebuilt
  ISO plus the final Odin and taskbar copied in (`2026-12-13`; details in AGENTS.md). Not tried: a real battery (the
  VM had a pretend one bind-mounted over `/sys/class/power_supply`), the Performance mode (the VM offers only two),
  two screens, many windows of one app (previews are capped at 8).

- Run 10 (Plasma-style `Networks`, `Audio Volume` and tray-anchored `Clipboard` popups, grouped Settings sidebar with
  inline Bluetooth switch and `>` sub-pages, promoted Wallpaper page with `Positioning` (`swaybg -m`) and `Images`
  gallery, Display Configuration tabs/arrangement canvas/orientation picker/`ddcutil` brightness, bottom-right default
  notifications and Odin bottom-right Steam toast placement): verified live from the rebuilt ISO (`2026-12-13`) in UEFI
  QEMU/KVM (bottom-right `notify-send` and `Identify Screens` toasts, `Clipboard` image thumbnail + text, `Audio Volume`
  sink switching + 150% `Raise maximum volume`, `Networks` live `↓/↑` rates, grouped Settings + Wallpaper thumbnails +
  Desktop right-click, Display tabs/orientation/`Night Light`), plus 4 post-VM QML/nmcli polish fixes (built, unit-tested,
  and `qmllint`-clean). Not tried in the VM: live Steam X11 toast, multi-monitor drag on 2+ screens, `ddcutil` external
  monitor brightness, real Wi-Fi/Bluetooth radios.

- Run 9 (desktop rubber band, multi-select and group drag, dragged-file pictures with Odin, Quick Settings sound
  outputs): tried in the VM from the rebuilt ISO (details in AGENTS.md). Not tried: real sound hardware or Bluetooth
  outputs, dragging from Files into another program, two screens.

- Run 7–9 + Bugs 1–4 + Feature Runs A & B (`valkyrie-qt` 77 tests, `valkyrie-core` 106 + 4 + 2, `valkyrie-lock` 8,
  `odin-wm` 44): verified live from the rebuilt ISO (`valkyrieos-2026.12.10-x86_64.iso`) in UEFI QEMU/KVM — clean
  GTK-free desktop boot (`gtk4-layer-shell` and `gvfs` absent, `valkyrie-lock` zero GTK linkage), Welcome `"Install yay
  (AUR)"`, Konsole terminal (Nordic `Valkyrie` colorscheme; toolbar chrome currently light), Firefox `Ctrl+O` opening
  KDE's dark `xdg-desktop-portal-kde` file dialog (Places, Trash, Remote Network, Recent, Removable Devices), `Print`
  opening `valkyrie-snip` (Arrow, Hide pixelation, Save `edited.png`, Delete to Trash), taskbar updates icon (green
  check mark, right-click menu, click → `valkyrie-store updates`), and profile photos (Settings > Users bundled picker,
  Launcher, and `valkyrie-lock`). Not yet individually exercised on the rebuilt ISO: `valkyrie-picker`,
  `valkyrie-monitor`, `valkyrie-notes`, `valkyrie-search`, `valkyrie-emoji`, `valkyrie-hud`, `valkyrie-overview`,
  `valkyrie-clipboard`, `valkyrie-switcher`, SDDM login screen showing the profile photo, custom `FileDialog` avatar
  picking, and the red download arrow state with real online updates.
- Run 6 (Files, Quick Look, Archives, Pictures) was tried in the test VM from the rebuilt live ISO (`2026-12-10`):
  Files browsing, folder previews, details ring, Space -> Quick Look, Enter opening `.zip` in Archives and `.jpg` in
  Viewer; Quick Look of image, text, folder, PDF (`pdftoppm`), audio (`.wav`), H.264 video (`.mp4` via QtMultimedia),
  unsupported `.zip`, Left/Right stepping, Space/Escape closing (a binding-order bug that prevented autoplay on the
  first media item was found and fixed afterwards — built and linted, not yet re-tested in a rebuilt ISO); Archives
  listing, Unpack here, Done + Show in Files, and `--compress` opening the new `.zip` in Files; Viewer stepping, 90°
  rotation with auto-fit, zoom while rotated, fit (`0`), `Delete` to Trash, `E` launching `valkyrie-snip`, Escape
  closing. Earlier on the installed VM: Files menus, rename, Trash view and Restore, Network page, and sftp to the VM
  itself (trust question, wrong and right password, Disconnect). Not tried: the Quick Look autoplay fix in a rebuilt
  ISO, Ctrl+wheel zoom in Viewer, smb/ftp/WebDAV/nfs servers, phones, USB drives (open, Eject), machines found nearby,
  Open with, Properties, real hardware. There is no drag and drop yet (the GTK Files had none either).
- Settings and Welcome were tried in the test VM only. From the built ISO: Welcome opens at the live sign-in with
  the installer button, which starts Calamares; a fresh install (UEFI, erase disk, btrfs) signs in through SDDM, opens
  Welcome without the installer, Super+I opens Settings, Updates lists the waiting packages, and About shows the
  serial number through sudo. Before that, from a copy run by hand: every page opens and shows the VM's state; theme and accent change live; Display's scale
  change with "Keep these settings?" pinned above the page and going back on its own; the Wi-Fi password window (a
  hidden network, a password that is too short); a shortcut changed with Super+Shift+N through Odin and reset; the
  time zone list with its search; the sidebar search. Welcome: the language list, Read me, "Launch at start" off and
  on, and a set-up step in a terminal. Not tried: joining a real Wi-Fi network, Bluetooth, printers, users being
  added or changed, time zone and language changes, the serial number, real hardware.
- A second `valkyrie-settings [page]` now sends the page to the existing Settings window, which navigates there and
  requests focus. Tried in a VM: a running Settings on Sound moved to the asked page and came to the front.
- Settings and Welcome now shrink to stay inside the current logical screen bounds at launch and after scale or
  resolution changes. This is a code fix for the old Welcome-at-150% issue; it has not been tried in a rebuilt ISO.

- The Store: "Update all" with real updates, turning the AUR off again and `valkyrie-store updates` are not tried; its text has no translations yet. Details in `../docs/qt-port.md`.
- The panels (launcher, power menu, Quick Settings, OSD, notifications) were tried in the test VM only. Settings can
  block per-app alerts or set pop-up, sound and priority behavior, enable DND for fullscreen apps, and schedule it
  daily; tried in a VM (2026-12-15) apart from sounds. Turning DND off by hand while the schedule or a fullscreen
  app holds it on turns that rule off until it is set again in Settings. Not tried: brightness (the VM has no backlight), Wi-Fi and
  Bluetooth tiles with real hardware, Sleep, Restart and Shut down from the menus, the notification corner set to
  other places, Places in the launcher, real hardware.
- Tried only in the test VM. Not tried: tray programs that send raw pixels instead of an icon name, real tray programs
  (Steam, Discord), the recording button, battery, Wi-Fi and Bluetooth icons, the light and high-contrast themes,
  real hardware.
