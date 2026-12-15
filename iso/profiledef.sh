#!/usr/bin/env bash
# shellcheck disable=SC2034

iso_name="valkyrieos"
iso_label="VALKYRIEOS_$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y%m)"
iso_publisher="ValkyrieOS Project"
iso_application="ValkyrieOS Live/Install ISO"
iso_version="$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y.%m.%d)"
install_dir="arch"
buildmodes=('iso')
bootmodes=('bios.syslinux'
           'uefi.systemd-boot'
           )
arch="x86_64"
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '15' '-b' '1M')
bootstrap_tarball_compression=('zstd' '-c' '-T0' '--auto-threads=logical' '--long' '-19')
# Permissions here cover ONLY live-ISO-only overlay files; all ValkyrieOS binaries,
# scripts, configs, themes, and systemd units are installed with proper permissions
# directly from the [valkyrieos] pacman packages.
file_permissions=(
  ["/etc/shadow"]="0:0:400"
  ["/etc/sudoers.d/valkyrie"]="0:0:440"
  ["/etc/polkit-1/rules.d/49-valkyrie-live.rules"]="0:0:644"
  ["/usr/local/bin/valkyrie-install"]="0:0:755"
  ["/root"]="0:0:750"
  # Kept from archiso's releng profile, whose file_permissions this file replaces.
  ["/root/.automated_script.sh"]="0:0:755"
  ["/root/.gnupg"]="0:0:700"
  ["/usr/local/bin/choose-mirror"]="0:0:755"
  ["/usr/local/bin/Installation_guide"]="0:0:755"
  ["/usr/local/bin/livecd-sound"]="0:0:755"
  ["/etc/sudoers.d"]="0:0:750"
)
