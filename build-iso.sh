#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORK_PROFILE="$ROOT_DIR/work_profile"
# Not /tmp: it is often a RAM-backed tmpfs, too small for the unpacked package set.
WORK_TMP="${VALKYRIE_WORK_DIR:-$ROOT_DIR/work}"
OUT_DIR="$ROOT_DIR/out"
LOCAL_REPO="$ROOT_DIR/pkgbuilds/repo/x86_64"
KEYRING_DIR="$ROOT_DIR/pkgbuilds/valkyrie-keyring"

if ! command -v mkarchiso >/dev/null 2>&1; then
  echo "Error: mkarchiso not found. Install it with: sudo pacman -S archiso"
  exit 1
fi

# Check every library and packaging tool the Rust & PKGBUILD builds need before compiling anything.
missing=()
for bin in cargo makepkg repo-add qmake6 meson scdoc; do
  command -v "$bin" >/dev/null 2>&1 || missing+=("$bin")
done
for lib in libseat libudev libinput gbm pixman-1 xkbcommon Qt6Quick Qt6WaylandClient alsa sqlite3 mpv inih libpipewire-0.3 wayland-protocols poppler-cpp; do
  pkg-config --exists "$lib" 2>/dev/null || missing+=("$lib")
done
[ -e /usr/lib/qt6/qml/org/kde/layershell/qmldir ] || missing+=(layer-shell-qt)
[ -e /usr/lib/qt6/qml/QtMultimedia/qmldir ] || missing+=(qt6-multimedia)
if (( ${#missing[@]} )); then
  echo "Error: missing build requirements: ${missing[*]}"
  echo "Install them with:"
  echo "  sudo pacman -S --needed rust seatd systemd-libs libinput mesa pixman libxkbcommon \\"
  echo "    qt6-base qt6-declarative qt6-wayland qt6-svg qt6-multimedia qt6-multimedia-ffmpeg layer-shell-qt \\"
  echo "    alsa-lib sqlite mpv pkgconf base-devel meson scdoc libinih pipewire wayland-protocols poppler"
  exit 1
fi

echo "==> Building ValkyrieOS pacman packages into local [valkyrieos] repository..."
# Skip re-running full cargo test inside makepkg during ISO builds if VALKYRIE_ISO_NOCHECK=1.
repo_flags=()
[[ "${VALKYRIE_ISO_NOCHECK:-0}" == "1" ]] && repo_flags+=(--nocheck)
"$ROOT_DIR/pkgbuilds/build-repo.sh" "${repo_flags[@]}"

# Determine whether the local [valkyrieos] repository is GPG-signed.
VALKYRIE_SIGNED=0
if [[ -s "$LOCAL_REPO/valkyrieos.db.tar.gz.sig" && -s "$KEYRING_DIR/valkyrieos.gpg" && -s "$KEYRING_DIR/valkyrieos-trusted" ]]; then
  VALKYRIE_SIGNED=1
fi

echo "==> Ensuring CachyOS signing key is trusted on host..."
if ! sudo pacman-key --list-keys F3B607488DB35A47 >/dev/null 2>&1; then
  sudo pacman-key --recv-keys F3B607488DB35A47 --keyserver keyserver.ubuntu.com
  sudo pacman-key --lsign-key F3B607488DB35A47
fi

if [[ "$VALKYRIE_SIGNED" == "1" ]]; then
  echo "==> Ensuring the ValkyrieOS signing keys are imported and locally signed on host..."
  sudo pacman-key --add "$KEYRING_DIR/valkyrieos.gpg"
  while read -r VALKYRIE_FPR; do
    [[ -n "$VALKYRIE_FPR" ]] && sudo pacman-key --lsign-key "$VALKYRIE_FPR"
  done < <(awk -F: 'NF >= 1 && $1 !~ /^#/ { print $1 }' "$KEYRING_DIR/valkyrieos-trusted")
else
  echo "==> Note: building ISO with an unsigned local [valkyrieos] repo (run ./pkgbuilds/build-repo.sh --init-key to enable GPG signing)."
fi

echo "==> Preparing clean archiso profile from releng..."
sudo rm -rf "$WORK_PROFILE" "$WORK_PROFILE.held" "$WORK_TMP"
# ValkyrieOS packages in the host pacman cache. Cleared before the build, so rebuilt archives
# with unchanged pkgver-pkgrel don't trip pacstrap checksum validation against the fresh repo DB,
# and again afterwards (even when the build fails): mkarchiso leaves the locally built archives
# in the host cache, and when the same versions are later published from CI (different bytes,
# same file names) `pacman -Syu` would skip the download and call the cached ones corrupted.
clear_cached_valkyrie_packages() {
  sudo rm -f /var/cache/pacman/pkg/odin-wm-*.pkg.tar.* /var/cache/pacman/pkg/valkyrie-*.pkg.tar.* /var/cache/pacman/pkg/xwayland-satellite-valkyrie-*.pkg.tar.* /var/cache/pacman/pkg/xdg-desktop-portal-wlr-valkyrie-*.pkg.tar.* /var/cache/pacman/pkg/yggdrasil-files-*.pkg.tar.* /var/cache/pacman/pkg/bragi-music-*.pkg.tar.* /var/cache/pacman/pkg/freyja-video-*.pkg.tar.* /var/cache/pacman/pkg/mimir-notes-*.pkg.tar.* /var/cache/pacman/pkg/saga-editor-*.pkg.tar.* /var/cache/pacman/pkg/skadi-weather-*.pkg.tar.* /var/cache/pacman/pkg/baldr-gallery-*.pkg.tar.* /var/cache/pacman/pkg/tyr-terminal-*.pkg.tar.* /var/cache/pacman/pkg/forseti-docs-*.pkg.tar.* /var/cache/pacman/pkg/hermod-browser-*.pkg.tar.*
}
clear_cached_valkyrie_packages
trap clear_cached_valkyrie_packages EXIT
cp -r /usr/share/archiso/configs/releng "$WORK_PROFILE"

# Remove releng's root tty1 autologin so it never conflicts with SDDM on tty1
rm -rf "$WORK_PROFILE/airootfs/etc/systemd/system/getty@tty1.service.d"

# NetworkManager runs the network on ValkyrieOS. Turn off releng's systemd-networkd (service,
# socket, wait-online and its .network files) so the two do not fight over interfaces.
# systemd-resolved stays: NetworkManager uses it through releng's resolv.conf stub link.
# releng also starts sshd on the live system; ValkyrieOS does not.
# ModemManager is not installed, so releng's links to it only make systemd warn at boot.
rm -f "$WORK_PROFILE/airootfs/etc/systemd/system/multi-user.target.wants/systemd-networkd.service" \
      "$WORK_PROFILE/airootfs/etc/systemd/system/sockets.target.wants/systemd-networkd.socket" \
      "$WORK_PROFILE/airootfs/etc/systemd/system/dbus-org.freedesktop.network1.service" \
      "$WORK_PROFILE/airootfs/etc/systemd/system/network-online.target.wants/systemd-networkd-wait-online.service" \
      "$WORK_PROFILE/airootfs/etc/systemd/system/multi-user.target.wants/sshd.service" \
      "$WORK_PROFILE/airootfs/etc/systemd/system/multi-user.target.wants/ModemManager.service" \
      "$WORK_PROFILE/airootfs/etc/systemd/system/dbus-org.freedesktop.ModemManager1.service"
rm -rf "$WORK_PROFILE/airootfs/etc/systemd/system/systemd-networkd-wait-online.service.d" \
       "$WORK_PROFILE/airootfs/etc/systemd/network"

echo "==> Overlaying ValkyrieOS configuration and live-only airootfs..."
cp "$ROOT_DIR/iso/profiledef.sh" "$WORK_PROFILE/profiledef.sh"
cp "$ROOT_DIR/iso/packages.x86_64" "$WORK_PROFILE/packages.x86_64"
cp "$ROOT_DIR/iso/pacman.conf" "$WORK_PROFILE/pacman.conf"

# Wire the locally built [valkyrieos] repository into the ISO build pacman.conf so mkarchiso
# installs odin-wm, valkyrie-shell, valkyrie-lock, valkyrie-themes, yggdrasil-files, bragi-music,
# freyja-video, mimir-notes, saga-editor, skadi-weather, baldr-gallery, tyr-terminal, forseti-docs,
# hermod-browser and valkyrie-keyring directly via pacman.
if [[ "$VALKYRIE_SIGNED" == "1" ]]; then
  valkyrie_sig="Required DatabaseOptional"
else
  valkyrie_sig="Optional TrustAll"
fi
cat >> "$WORK_PROFILE/pacman.conf" <<EOF

[valkyrieos]
SigLevel = $valkyrie_sig
Server = file://$LOCAL_REPO
EOF

# Keep the installer and the library it was built for together, or nobody could install from the ISO.
"$ROOT_DIR/tools/hold-kpmcore.sh" "$WORK_PROFILE/pacman.conf" "$WORK_PROFILE.held"

cp -a "$ROOT_DIR/iso/airootfs/." "$WORK_PROFILE/airootfs/"

# Strip paths now owned by the [valkyrieos] pacman packages from the live airootfs overlay
# so pacman owns every ValkyrieOS binary, script, desktop file, icon, theme, sound, and unit
# under /usr/ with zero loose copies in /usr/local/bin/.
rm -rf \
  "$WORK_PROFILE/airootfs/opt/valkyrie-shell" \
  "$WORK_PROFILE/airootfs/usr/local/share/dbus-1" \
  "$WORK_PROFILE/airootfs/usr/share/backgrounds/valkyrieos" \
  "$WORK_PROFILE/airootfs/usr/share/sddm/themes/valkyrieos" \
  "$WORK_PROFILE/airootfs/usr/share/plymouth/themes/valkyrieos" \
  "$WORK_PROFILE/airootfs/usr/share/sounds/valkyrieos" \
  "$WORK_PROFILE/airootfs/usr/share/valkyrieos" \
  "$WORK_PROFILE/airootfs/usr/share/icons/hicolor" \
  "$WORK_PROFILE/airootfs/usr/share/konsole" \
  "$WORK_PROFILE/airootfs/usr/share/glib-2.0/schemas/90_valkyrieos.gschema.override" \
  "$WORK_PROFILE/airootfs/usr/share/polkit-1" \
  "$WORK_PROFILE/airootfs/usr/share/libalpm/hooks/zz-valkyrie-boot-title.hook" \
  "$WORK_PROFILE/airootfs/usr/share/libalpm/hooks/10-valkyrie-boot-keep.hook" \
  "$WORK_PROFILE/airootfs/usr/share/libalpm/hooks/95-valkyrie-boot.hook" \
  "$WORK_PROFILE/airootfs/usr/lib/initcpio/post/zz-valkyrie-boot" \
  "$WORK_PROFILE/airootfs/usr/lib/systemd/system/valkyrie-boot.service" \
  "$WORK_PROFILE/airootfs/usr/share/wayland-sessions" \
  "$WORK_PROFILE/airootfs/usr/share/xdg-desktop-portal" \
  "$WORK_PROFILE/airootfs/usr/lib/systemd/system-sleep/valkyrie-fprintd-resume" \
  "$WORK_PROFILE/airootfs/etc/pam.d/valkyrie-lock" \
  "$WORK_PROFILE/airootfs/etc/pam.d/valkyrie-lock-fingerprint" \
  "$WORK_PROFILE/airootfs/etc/polkit-1/rules.d/50-valkyrie-pacman.rules" \
  "$WORK_PROFILE/airootfs/etc/systemd/system/valkyrie-branding.service" \
  "$WORK_PROFILE/airootfs/etc/systemd/user/valkyrie-session.target" \
  "$WORK_PROFILE/airootfs/etc/udev/rules.d/99-valkyrie-charge-limit.rules" \
  "$WORK_PROFILE/airootfs/etc/sysctl.d/99-valkyrie-gaming.conf" \
  "$WORK_PROFILE/airootfs/etc/xdg/mimeapps.list" \
  "$WORK_PROFILE/airootfs/etc/xdg/fastfetch" \
  "$WORK_PROFILE/airootfs/etc/xdg/xdg-desktop-portal-wlr" \
  "$WORK_PROFILE/airootfs/etc/gamemode.ini" \
  "$WORK_PROFILE/airootfs/etc/firefox/policies/policies.json" \
  "$WORK_PROFILE/airootfs/etc/sddm.conf.d/10-valkyrie.conf" \
  "$WORK_PROFILE/airootfs/etc/zsh/zshrc" \
  "$WORK_PROFILE/airootfs/usr/share/applications"/org.valkyrieos.*.desktop

# Keep only the live-ISO installer launcher in /usr/local/bin/; remove all packaged scripts/binaries.
find "$WORK_PROFILE/airootfs/usr/local/bin" -mindepth 1 -maxdepth 1 ! -name 'valkyrie-install' -delete

# The installer's Disk security page (live system only). It is C++ against the installer's own
# library, so it must be built for the same minor version the ISO will carry.
have="$({ pacman -Q cachyos-calamares 2>/dev/null || true; } | sed -E 's/^[^ ]+ ([0-9]+\.[0-9]+).*/\1/')"
want="$({ pacman -Sp --print-format '%v' --config "$ROOT_DIR/iso/pacman.conf" cachyos-calamares 2>/dev/null || true; } | tail -n 1 | sed -E 's/^([0-9]+\.[0-9]+).*/\1/')"
if [[ -z "$have" || ( -n "$want" && "$have" != "$want" ) ]]; then
  echo "Error: the installer page needs cachyos-calamares ${want:-} on this computer (found: ${have:-none})." >&2
  echo "Install or update it with pacman, then build again." >&2
  exit 1
fi
"$ROOT_DIR/installer/build.sh" "$WORK_PROFILE/airootfs"

# Update systemd wants symlink for valkyrie-branding.service to its packaged /usr/lib/systemd/system path.
ln -sf /usr/lib/systemd/system/valkyrie-branding.service \
  "$WORK_PROFILE/airootfs/etc/systemd/system/multi-user.target.wants/valkyrie-branding.service"

# The live user must be in the profile's /etc/passwd with a normal UID (1000-59999): only then does
# mkarchiso copy /etc/skel (dotfiles and Desktop) into its home and make it the owner. The
# password stays locked ("!*"), as systemd-sysusers would leave it; greetd signs in without one.
if ! grep -q '^liveuser:' "$WORK_PROFILE/airootfs/etc/passwd"; then
  echo 'liveuser:x:1000:1000:ValkyrieOS Live User:/home/liveuser:/bin/zsh' >> "$WORK_PROFILE/airootfs/etc/passwd"
  echo 'liveuser:!*:14871::::::' >> "$WORK_PROFILE/airootfs/etc/shadow"
fi

echo "==> Patching bootloader configs for linux-cachyos..."
find "$WORK_PROFILE/efiboot" "$WORK_PROFILE/grub" "$WORK_PROFILE/syslinux" -type f -exec \
  sed -i 's/vmlinuz-linux\b/vmlinuz-linux-cachyos/g; s/initramfs-linux\.img/initramfs-linux-cachyos.img/g; s/Arch Linux/ValkyrieOS/g' {} +

# The live session keeps its changes in memory. Give that more than the 256 MB default,
# or installing anything sizeable there fails for lack of space.
find "$WORK_PROFILE/efiboot" "$WORK_PROFILE/grub" "$WORK_PROFILE/syslinux" -type f -exec \
  sed -i 's/archisobasedir=%INSTALL_DIR%/& cow_spacesize=50%/g' {} +

# The BIOS boot menu's background: ValkyrieOS's (made by tools/make-splash.py), not releng's Arch logo.
install -m644 "$ROOT_DIR/iso/syslinux/splash.png" "$WORK_PROFILE/syslinux/splash.png"

echo "==> Adding the safe graphics boot entries..."
sed -e 's/^title .*/title    ValkyrieOS (%ARCH%, UEFI) safe graphics/' \
    -e 's/^sort-key .*/sort-key 015/' \
    -e '/^options/s/ %KERNEL_PARAMS%/ nomodeset %KERNEL_PARAMS%/' \
  "$WORK_PROFILE/efiboot/loader/entries/01-archiso-linux.conf" \
  > "$WORK_PROFILE/efiboot/loader/entries/015-valkyrie-safe-graphics.conf"
cat >> "$WORK_PROFILE/syslinux/archiso_sys-linux.cfg" <<'EOF'

# Safe graphics: no GPU driver, software drawing (see build-iso.sh)
LABEL archsafe
TEXT HELP
Boot ValkyrieOS without the graphics driver, for when the normal entry gives a black screen.
ENDTEXT
MENU LABEL ValkyrieOS (%ARCH%, BIOS) safe ^graphics
LINUX /%INSTALL_DIR%/boot/%ARCH%/vmlinuz-linux-cachyos
INITRD /%INSTALL_DIR%/boot/%ARCH%/initramfs-linux-cachyos.img
APPEND archisobasedir=%INSTALL_DIR% cow_spacesize=50% archisosearchuuid=%ARCHISO_UUID% nomodeset vga=0x318 %KERNEL_PARAMS%
EOF
grep -q nomodeset "$WORK_PROFILE/efiboot/loader/entries/015-valkyrie-safe-graphics.conf" ||
  { echo "safe graphics entry: the releng entry changed shape" >&2; exit 1; }

mkdir -p "$OUT_DIR"
echo "==> Building ValkyrieOS ISO with mkarchiso..."
sudo mkarchiso -v -w "$WORK_TMP" -o "$OUT_DIR" "$WORK_PROFILE"

echo "==> Checking that the installer on the ISO has every library it needs..."
root="$WORK_TMP/x86_64/airootfs"
# The loader itself, not ldd: ldd is a script that wants /dev, which this folder does not have.
libs="$(for f in /usr/bin/calamares /usr/lib/calamares/modules/partition/libcalamares_viewmodule_partition.so \
    /usr/lib/calamares/modules/valkyriesecurity/libcalamares_viewmodule_valkyriesecurity.so; do
  sudo chroot "$root" /usr/lib/ld-linux-x86-64.so.2 --list "$f" 2>&1 || true
done)"
if [[ "$libs" != *"libkpmcore.so"*"=> /"* || "$libs" == *"not found"* || "$libs" == *"cannot open"* ]]; then
  echo "Error: the installer on this ISO cannot start. Do not give this ISO to anyone." >&2
  grep -E 'not found|cannot open|chroot' <<<"$libs" | sort -u >&2 || true
  exit 1
fi

echo "==> Done! ISO available in: $OUT_DIR"
