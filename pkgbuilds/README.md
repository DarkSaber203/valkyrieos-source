# ValkyrieOS Pacman Packaging (`pkgbuilds/`)

Every custom ValkyrieOS component is packaged as a standard Arch Linux `.pkg.tar.zst` archive so `pacman` owns all binaries, configs, desktop files, icons, and systemd units under `/usr/` and updates flow through the ValkyrieOS Store and tray updater via the `[valkyrieos]` repository.

## Packages

| Package | Contents |
| --- | --- |
| `valkyrie-keyring` | ValkyrieOS GPG public signing key (`/usr/share/pacman/keyrings/valkyrieos.gpg`, `valkyrieos-trusted`, `valkyrieos-revoked`), `pacman-key --populate valkyrieos` install hook, and `/etc/pacman.d/valkyrieos-mirrorlist`. |
| `odin-wm` | **Odin** pure-Wayland Rust compositor (`/usr/bin/odin-wm`, alias `odin`). |
| `valkyrie-lock` | **Heimdall** pure-Rust Wayland lock screen (`/usr/bin/valkyrie-lock`, alias `heimdall`) and PAM configs (`/etc/pam.d/valkyrie-lock*`); optionally queries `playerctl` for a user-enabled lock-screen now-playing label. |
| `valkyrie-shell` | 25 Qt6/QML desktop apps (Files is `yggdrasil-files`) with Norse codenames & CLI aliases (`bifrost`, `sindri`, `huginn`, `muninn`, `thor`, `frigg`, `ullr`, `kvasir`, `fafnir`), `valkyrie-store-helper`, `valkyrie-sounds`, session/helper/boot-brand scripts, `/opt/valkyrie-shell`, `.desktop` & Wayland session files, systemd units, pacman boot-branding hook, polkit action/rules, D-Bus Secret Service, portals, udev/sysctl rules, Konsole profile, and default configs. Settings manages UFW enablement and incoming port rules through polkit. Includes timed quiet hours, searchable notification history, desktop shortcuts, scoped search, slideshows and muted Qt Multimedia wallpapers. Optional external Wallpaper Engine renderers provide scene and web playback, including a unified Wayland backend; see the [Qt README](../valkyrie-qt/README.md). Renderers are not bundled. The ScreenCast portal uses `valkyrie-screencast-picker`; fuzzel remains installed as a manual fallback. |
| `valkyrie-themes` | Nordic wallpapers, SDDM theme, Plymouth theme (+ `.install` initramfs hook), user avatars, system sounds, and desktop/tray SVG icons. |
| `bragi-music` | **Bragi** pure-local `iced` music player (`/usr/bin/valkyrie-music`, alias `bragi`), `.desktop` entry, and SVG icon. |
| `freyja-video` | **Freyja** pure-local `libmpv` video player (`/usr/bin/valkyrie-video`, alias `freyja`), repeat Off/Playlist/One control (Off by default), `.desktop` entry, and SVG icon. |
| `mimir-notes` | **Mímir** quick notes (`/usr/bin/valkyrie-mimir`, alias `mimir`), `.desktop` entry, and SVG icon. |
| `saga-editor` | **Saga** text editor (`/usr/bin/valkyrie-editor`, alias `saga`), `.desktop` entry (text MIME types), and SVG icon. |
| `baldr-gallery` | **Baldr - Gallery** photo and video gallery (`/usr/bin/valkyrie-gallery`, alias `baldr`), `.desktop` entry (offered under "Open with" for pictures and videos; Kvasir and Freyja stay the defaults), SVG icon, local Archive and Memories organization, gocryptfs for Locked Folder, embedded libmpv video playback, and optional ffmpeg thumbnails. |
| `tyr-terminal` | **Týr** terminal (`/usr/bin/valkyrie-term`, alias `tyr`), renameable per-window tabs, `.desktop` entry and SVG icon. The shell's `valkyrie-terminal` wrapper (Super+Return, "Open terminal here", update prompts) starts it, or Konsole where it is missing. |
| `forseti-docs` | **Forseti** document reader (`/usr/bin/valkyrie-docs`, alias `forseti`), `.desktop` entry (the default for PDF, EPUB and comic books) and SVG icon. Draws PDF pages with poppler-cpp (not poppler's core library, whose soname changes with most releases), reads the contents list with poppler's `pdftohtml`, and unpacks comic books and EPUB books with `bsdtar`. Printing needs `cups`. |
| `skadi-weather` | **Skaði** weather (`/usr/bin/valkyrie-weather`, alias `skadi`), `.desktop` entry, and SVG icon; needs `curl`. |
| `hermod-browser` | **Hermod** web browser (`/usr/bin/valkyrie-browser`, alias `hermod`), `.desktop` entry `org.valkyrieos.Browser` and SVG icon. Qt WebEngine (Chromium) and QML, with built-in ad blocking from AdGuard's filter lists and Chrome Web Store installs. Its source is in its own repository ([axelmizu/hermod](https://github.com/axelmizu/hermod)); the PKGBUILD downloads a tagged release and checks its SHA-512. It does not make itself the default browser (Firefox stays). Building it needs `meson` and `qt6-webengine`. |
| `yggdrasil-files` | **Yggdrasil** file manager on its own (`/usr/bin/valkyrie-files`, alias `yggdrasil`), `.desktop` entry and icon. Uses Qt 6 plus gocryptfs/FUSE for named encrypted vaults; other Arch-based systems can install it without Odin. Drives, network places and sftp are optional dependencies. |
| `xwayland-satellite-valkyrie` | Upstream `xwayland-satellite` 0.8.3 plus a patch passing X11 minimize/maximize (Steam's buttons) to Odin; replaces `xwayland-satellite`. |
| `xdg-desktop-portal-wlr-valkyrie` | Upstream `xdg-desktop-portal-wlr` 0.8.4 built as Arch builds it, plus upstream commit c0255d7 (from 0.9.0): without it, screen sharing on Odin (wlr-screencopy only) froze after the first frame. Replaces `xdg-desktop-portal-wlr`; drop it once Arch ships 0.9.0. Needs `meson`, `scdoc`, `libinih` to build. |

## First-time GPG signing setup

Run once on your maintainer machine (never commit private keys!):

```bash
./pkgbuilds/build-repo.sh --init-key
```

This creates a dedicated Ed25519 key (`ValkyrieOS Package Signing Key <packages@valkyrieos.org>`) and exports **only the public key and trust fingerprint** into `pkgbuilds/valkyrie-keyring/{valkyrieos.gpg,valkyrieos-trusted}`. Commit those two public files so future ISOs and `valkyrie-keyring` installs trust your signatures automatically.

## Building & signing locally

```bash
# Build all 17 packages + GPG-sign archives & repo DB (valkyrieos.db.tar.gz)
./pkgbuilds/build-repo.sh --sign

# Build offline (using cached Cargo crates) without signing (local testing)
./pkgbuilds/build-repo.sh --offline --no-sign

# Rebuild a single package and refresh the DB
./pkgbuilds/build-repo.sh --only bragi-music --offline --no-sign
```

The built repository is written to `pkgbuilds/repo/x86_64/` (gitignored).

## Publishing to a separate public binary repo

Three repositories: the working one (`DarkSaber203/ValkyrieOS`, **private**), the [public source](https://github.com/DarkSaber203/valkyrieos-source), and the signed packages. Publish the source with `tools/publish-source.sh` whenever you publish packages, because the GPL ones need it. The packages go to a separate public repo (`DarkSaber203/valkyrieos-repo`, branch `gh-pages`; served by GitHub Pages at `https://repo.valkyrieos.org/$arch`). Publishing replaces the whole `gh-pages` branch, so `build-repo.sh` writes the `CNAME` file that keeps the custom domain; never publish without it:

- **Automated (recommended):** push a tag (`v*`) or trigger `.github/workflows/publish-repo.yml` manually with repository secrets `VALKYRIE_GPG_PRIVATE_KEY`, `VALKYRIE_GPG_KEY_ID`, and `REPO_PUBLISH_TOKEN` (supports optional `only_pkg` input to rebuild a single package while preserving the rest of `gh-pages`).
- **Manual from local machine:**
  ```bash
  ./pkgbuilds/build-repo.sh --sign --publish git@github.com:DarkSaber203/valkyrieos-repo.git
  ```
  That builds every package. For one package, work in a separate clone so the working folder stays clean: copy
  `x86_64/` from a clone of `gh-pages` to `pkgbuilds/repo/`, run `build-repo.sh --sign --dereference-db --only NAME`,
  copy the result back over the `gh-pages` clone (keep `CNAME` and `.nojekyll`), commit and push. No force-push needed.

## Conflict-free local dev workflow (`tools/dev-override.sh`)

Because `pacman` owns `/usr/bin/valkyrie-*` and `/usr/bin/odin-wm`, never overwrite `/usr/bin/` by hand during development. Instead use `/usr/local/bin/` (which precedes `/usr/bin/` in `PATH`):

```bash
# Test a fast local cargo build without touching pacman-owned files
./tools/dev-override.sh install valkyrie-qt

# See active overrides
./tools/dev-override.sh status

# Remove overrides and return to pacman-managed /usr/bin binaries
./tools/dev-override.sh clean
```
