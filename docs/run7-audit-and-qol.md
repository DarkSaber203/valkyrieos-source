# Run 7: Installer Clean-Up, Security Audit & Quality-of-Life Review

*Completed 2026-12-12.*

---

## 1. Installer Clean-Up (`valkyrie-install` & Desktop Clutter)

### Changes made
1. **Normal centered installer window (`iso/airootfs/etc/calamares/branding/valkyrieos/branding.desc`):**
   - Changed `windowExpanding: fullscreen` to `windowExpanding: normal` with `windowSize: 1024px,640px` and
     `windowPlacement: center`, so `valkyrie-install` opens in a normal resizable window that still fits on
     1280×720 / 1280×800 screens without pushing the bottom buttons off-screen.
2. **Removed desktop guides & shortcuts copied during install:**
   - Removed `iso/airootfs/etc/skel/Desktop/Valkyrie-Guides/Quick-Start.txt` (and `/etc/skel/Desktop/`).
   - Added `- "-rm -rf /etc/skel/Desktop"` to `shellprocess_valkyrie_live.conf` (runs before `users` creates the
     installed account) so neither live nor installed users get unwanted guides or shortcuts on `~/Desktop`.
   - Quoted `"${USER}"` and `"/home/${USER}/"` in `shellprocess_valkyrie_finish.conf`.

*Verification status:* Built and verified in repo/config; **needs rebuilt ISO boot test in QEMU/KVM** to confirm
Calamares window geometry and clean post-install `~/Desktop`.

---

## 2. Security Audit

Audited every ValkyrieOS Rust crate (`valkyrie-core`, `valkyrie-qt`, `valkyrie-lock`, `odin-wm`, `apps/`), PAM
config, polkit action & rule, sudoers, udev rule, IPC socket, file/archive/trash operation, shell helper script, and
all 12 `PKGBUILD`s / `.install` scripts.

### Privilege & Polkit Review (Owner Focus Areas)
- **Passwordless profile picture/name/email (`valkyrie-core/src/accounts.rs`):** Safe. Uses upstream AccountsService's
  `org.freedesktop.accounts.change-own-user-data` (`allow_active: yes`) with **no** custom polkit rule. Only affects
  the calling user's own account; changing other accounts still goes through `sudo` (`as_admin`).
- **Printers (`valkyrie-core/src/printers.rs`, `valkyrie-qt/src/settings/system_pages.rs`):** Safe (with URI/driver
  hardening added below). Adding/removing printers requires `as_admin` (`sudo lpadmin`), never passwordless.
- **Mounts (`valkyrie-core/src/udisks.rs`):** Safe. Uses stock UDisks2 D-Bus + upstream polkit rules (removable media
  allowed for active local session; internal/system disks require admin auth). No custom polkit rule weakens UDisks2.
- **Store / Pacman polkit (`org.valkyrieos.store.policy`, `50-valkyrie-pacman.rules`, `49-valkyrie-live.rules`):**
  - `org.valkyrieos.store.policy` & `50-valkyrie-pacman.rules` require `AUTH_ADMIN_KEEP` for active local `wheel` users.
  - `49-valkyrie-live.rules` (liveuser NOPASSWD) is **only** on the live ISO overlay (not packaged in `valkyrie-shell`)
    and is removed by `shellprocess_valkyrie_live.conf` during installation alongside `liveuser` in `/etc/sudoers.d/valkyrie`.
- **PKGBUILDs (all 12):** Clean. No `curl | sh`, no `chmod 777`, no leaked secrets, `xwayland-satellite-valkyrie`
  verifies `sha256sums` on both upstream tarball and patch. Added missing `etc/zsh/zshrc` and
  `etc/xdg/xdg-desktop-portal-wlr/config` to `valkyrie-shell/PKGBUILD` `backup=()`.

### Findings Fixed in This Run

| Severity | Component | Finding | Fix Applied |
| :--- | :--- | :--- | :--- |
| **High** | `valkyrie-lock/src/pam.rs` | `pam_authenticate()` was called without `pam_acct_mgmt()`, so locked/expired accounts could still unlock the screen; `strdup()` NULL return was unchecked in `converse()`. | Added `pam_acct_mgmt(handle, 0)` check (allowing `PAM_SUCCESS` / `PAM_NEW_AUTHTOK_REQD`), plus NULL check & cleanup on `strdup()`. |
| **High** | `iso/airootfs/usr/local/bin/valkyrie-session` | Wrote compositor logs to world-predictable `/tmp/odin-wm.log` (symlink attack + window title/session info disclosure on multi-user systems). | Moved log to `"${XDG_RUNTIME_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/valkyrie}/odin-wm.log"` inside a `0700` per-user directory. |
| **High** | `valkyrie-core/src/bin/valkyrie-store-helper.rs` | Root `pacman` ran with `PATH=/usr/local/sbin:/usr/local/bin:/usr/bin`, letting `/usr/local/bin` overrides shadow system binaries in root pacman hooks/scriptlets. | Locked `PATH` to `"/usr/bin:/usr/sbin"` and expanded `PROTECTED` packages (`shadow`, `pam`, `util-linux`, `libarchive`, `openssl`, `dbus`, `dbus-broker`, `valkyrie-themes`). |
| **Med-High** | `iso/airootfs/usr/local/bin/valkyrie-charge-limit` | Runs as **root** via udev (`99-valkyrie-charge-limit.rules`) and `sudo`; `apply()` did not validate `/etc/valkyrie/charge-limit` contents or symlink status, and word-split `$(files)`. | Added `set -euo pipefail`, nullglob array, `[ -f "$saved" ] && [ ! -L "$saved" ]`, strict `50..100` integer validation inside `apply()`, and explicit `0755`/`0644` permissions. |
| **Med-High** | `valkyrie-qt/src/settings/account_pages.rs` | Admin avatar install passed raw `src` directly to `sudo install -Dm644 <src> <dest>` without `--` or user-readability verification (argument injection / potential symlink-to-root-file read). Missing `--` on `usermod`/`userdel`/`useradd`/`passwd`/`rm`. | Verified caller can open `src_path`, staged via `accounts::small_picture()` into user cache before `sudo install -Dm644 --`, validated usernames, and added `--` to all admin account commands. |
| **Med-High** | `valkyrie-core/src/fileops.rs` | Trash `.trashinfo` parser (`read_note`) did not block `..` traversal or absolute paths on removable-disk `.Trash` folders, allowing a crafted USB stick to restore files into arbitrary home paths (e.g. `~/.bashrc`). | Rejected NUL bytes and `Component::ParentDir` (`..`) in `read_note()`, rejected absolute `Path=` on non-root disks (with unit tests), and set `0o600` on `valkyrie-clipboard`. |
| **Medium** | `valkyrie-core/src/once.rs` & `odin-wm/src/ipc.rs` | `once::listen` called `read_to_string()` with no byte limit (local OOM DoS); Unix sockets relied solely on directory permissions even if `XDG_RUNTIME_DIR` fell back to `~/.cache`. | Capped `once::listen` reads to `4096` bytes (`stream.take(4096)`) and set explicit `0o600` mode on both `valkyrie-*.sock` and `odin.sock`. |
| **Medium** | `valkyrie-core/src/run.rs`, `printers.rs`, `system_pages.rs` | `as_admin()` omitted `--` before command in `sudo -n` / `sudo`; `lpinfo` network-discovered URIs/drivers were not scheme/flag-validated before `sudo lpadmin`. | Added `--` to `sudo` in `as_admin()`; added `valid_device_uri`, `valid_driver`, and `valid_queue_name` allowlist checks (with unit tests) enforced in `parse_devices()` and `system_pages.rs`. |
| **Medium** | `valkyrie-core/src/archive.rs` | `bsdtar -xf` lacked `--no-same-owner`, and a literal `-` filename would hang reading stdin. | Added `--no-same-owner` and guarded `-` archive path (`./-`). |
| **Medium** | `iso/airootfs/opt/valkyrie-shell/scripts/{ipc-send,gamemode-toggle,replay}.sh` | Legacy Quickshell scripts used `/tmp/valkyrie_*` predictable files/FIFOs and `ipc-send.sh` interpolated `$1` into `bash -c "echo '$1' > '$FIFO'"` (command injection). | Eliminated shell interpolation (`printf "%s\n" "$1" > "$2"`) and moved state/FIFO paths to `0700` `"${XDG_RUNTIME_DIR:-$HOME/.cache/valkyrie}"`. |
| **Low** | `pkgbuilds/valkyrie-shell/PKGBUILD` | `etc/zsh/zshrc` and `etc/xdg/xdg-desktop-portal-wlr/config` were not listed in `backup=()`. | Added both to `backup=()`. |

### Residual / Architecture Notes (Not Bugs, Keep in Mind)
- **`valkyrie-branding.service`** runs `/bin/cp -a /opt/valkyrie-shell/overrides/etc/. /etc/` on every boot to keep
  branding/PAM overrides in place; after installation `shellprocess_valkyrie_finish.conf` removes the Calamares
  override dir, leaving only `lsb-release`, `pam.d/{sddm,sudo}`, and `plymouth/plymouthd.conf`. Consider eventually
  converting those to pacman-managed files or a drop-in so manual sysadmin edits to `/etc/pam.d/sudo` aren't reverted
  on reboot.
- **`zwlr_screencopy` & `zwlr_data_control` in Odin:** Like Sway/Hyprland, any local Wayland client in the user's
  session can capture the screen or read the clipboard (documented in `odin-wm/README.md`).

---

## 3. Quality-of-Life Review (Ranked List for Owner Approval)

*Excludes items already planned in **Run 8** (Discord/WebRTC screen-share freeze), **Run 9** (live drag visuals,
Windows-style desktop click-and-drag, stuck desktop highlight, Quick Settings audio output arrow), and **Run 10**
(KDE Plasma 6.8.4 Settings/Wallpaper/Display/Tray popups & bottom-right/Steam notifications).*

| Rank | Area | Feature | Why it matters day-to-day |
| :---: | :--- | :--- | :--- |
| **1** | **Odin + Settings** | **Fit Settings/Welcome on scale or resolution change + single-instance `valkyrie-settings`** | Implemented in Qt/QML and release-built on 2026-12-14; still needs rebuilt-ISO validation under Odin, including 150% scale and Settings deep links. |
| **2** | **Yggdrasil Files** | **Tabs (`Ctrl+T` / middle-click), Split View (`F3`), and Copy/Move Progress + Cancel bar** | Tabs, cancellable byte progress and F3 two-pane browsing with cross-pane copy/move were tried in a VM. The bounded transfer queue and Keep both / Skip / Replace / Cancel conflict choices are implemented; queue pausing and conflict handling still need deliberate VM tests. |
| **3** | **Yggdrasil Files** | **Recursive folder search (`Ctrl+F` toggle) + LUKS encrypted USB drive unlock** | Recursive search and UDisks2 unlock were tried in a VM; a wrong passphrase was refused, a correct one opened the virtual USB, and Eject locked it again. A modified-date filter was added to recursive search and still needs VM verification. Real encrypted hardware remains untried. |
| **4** | **Odin** | **Explicit sync (`linux-drm-syncobj`), single-window screen capture, and live Overview thumbnails** | Overview now shows bounded per-window snapshots using Odin's existing surface renderer; this still needs a VM check. Explicit sync can prevent NVIDIA Wayland flicker, while single-window capture lets Discord/OBS share one app instead of the whole monitor. |
| **5** | **Odin** | **Remember window sizes + "Always on Top" / "Show on All Workspaces"** | All three are implemented and release-built; the size-memory and Always on Top changes need VM checks, as does Show on All Workspaces, including switching spaces, minimizing/restoring and moving a shared window back to one workspace. |
| **6** | **Shell (Dock)** | **Taskbar hover window previews + middle-click (new instance / close)** | Implemented: hover previews show each window; middle-clicking an app button launches another instance, and middle-clicking a preview closes that window. |
| **7** | **Shell (Quick / Lock)** | **MPRIS2 mini media player card in Quick Settings (and optional Lock Screen)** | Quick Settings has Previous / Play-Pause / Next; Settings can now opt in to a lock-screen now-playing label. Hardware media keys continue to control playback while locked. |
| **8** | **Settings** | **VPN import/toggle (WireGuard `.conf` & OpenVPN `.ovpn`) + flexible Default Apps** | VPN import already exists. Default Apps now assigns common or custom MIME types to visible apps and can clear the user override to restore the system default; the Settings flow still needs VM verification. |
| **9** | **Yggdrasil Files** | **Undo (`Ctrl+Z`) coverage for rename, move, and Trash** | These actions already have bounded in-memory undo. Extending recovery to permanent delete, Trash restore and Empty Trash remains open. |
| **10** | **Odin** | **Touchpad pinch-to-zoom forwarding + hybrid GPU second-card outputs** | Lets laptop users pinch-zoom in Firefox/Viewer and drive external monitors wired directly to a dGPU on MUX-less laptops. |

---

## Testing & Packaging Status
- **Built & unit-tested:** `valkyrie-core` (127 + 4 + 2), `valkyrie-qt` (78), `valkyrie-lock` (8), `odin-wm` (44), plus
  `bash -n` on all modified shell scripts.
- **Not yet tried in QEMU/KVM:** the updated `valkyrie-lock` (`pam_acct_mgmt`), `odin-wm` (`0o600` `odin.sock`), and
  the rebuilt ISO installer window (`windowExpanding: normal`) + clean post-install `~/Desktop`. **Do not publish
  `odin-wm` or `valkyrie-lock` to `[valkyrieos]` until verified in QEMU/KVM!**
