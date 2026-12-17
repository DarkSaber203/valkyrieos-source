#!/usr/bin/env bash
# Conflict-free local development override workflow for ValkyrieOS.
#
# Pacman owns all packaged ValkyrieOS binaries under /usr/bin/. Because /usr/local/bin/
# precedes /usr/bin/ in PATH, placing fast local `cargo build` binaries in /usr/local/bin/
# lets you test changes immediately without modifying pacman-owned files or causing
# conflicts on `pacman -Syu`.
#
# Usage:
#   tools/dev-override.sh install <odin-wm|valkyrie-lock|valkyrie-core|valkyrie-qt|apps|all>
#   tools/dev-override.sh status
#   tools/dev-override.sh clean
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOCAL_BIN="/usr/local/bin"

ALL_BINS=(
  odin-wm
  valkyrie-lock
  valkyrie-store-helper
  valkyrie-sounds
  valkyrie-dock
  valkyrie-store
  valkyrie-launcher
  valkyrie-osd
  valkyrie-quick
  valkyrie-notify
  valkyrie-settings
  valkyrie-welcome
  valkyrie-security
  valkyrie-files
  valkyrie-quicklook
  valkyrie-archive
  valkyrie-viewer
  valkyrie-overview
  valkyrie-clipboard
  valkyrie-switcher
  valkyrie-search
  valkyrie-emoji
  valkyrie-hud
  valkyrie-picker
  valkyrie-desktop
  valkyrie-monitor
  valkyrie-notes
  valkyrie-snip
  valkyrie-music
  valkyrie-video
  valkyrie-mimir
  valkyrie-editor
  valkyrie-weather
  valkyrie-gallery
  valkyrie-term
  valkyrie-docs
)

install_bin() {
  local src="$1"
  local name="$2"
  echo "  -> $LOCAL_BIN/$name (overrides /usr/bin/$name)"
  sudo install -Dm755 "$src" "$LOCAL_BIN/$name"
}

cmd_install() {
  local target="${1:-}"
  if [[ -z "$target" ]]; then
    echo "Usage: $0 install <odin-wm|valkyrie-lock|valkyrie-core|valkyrie-qt|apps|all>" >&2
    exit 2
  fi
  case "$target" in
    odin-wm)
      (cd "$ROOT_DIR/odin-wm" && cargo build --release --locked)
      install_bin "$ROOT_DIR/odin-wm/target/release/odin-wm" odin-wm
      ;;
    valkyrie-lock)
      (cd "$ROOT_DIR/valkyrie-lock" && cargo build --release --locked)
      install_bin "$ROOT_DIR/valkyrie-lock/target/release/valkyrie-lock" valkyrie-lock
      ;;
    valkyrie-core)
      (cd "$ROOT_DIR/valkyrie-core" && cargo build --release --locked --bin valkyrie-store-helper --bin valkyrie-sounds)
      install_bin "$ROOT_DIR/valkyrie-core/target/release/valkyrie-store-helper" valkyrie-store-helper
      install_bin "$ROOT_DIR/valkyrie-core/target/release/valkyrie-sounds" valkyrie-sounds
      ;;
    valkyrie-qt)
      (cd "$ROOT_DIR/valkyrie-qt" && cargo build --release --locked)
      for app in valkyrie-dock valkyrie-store valkyrie-launcher valkyrie-osd valkyrie-quick valkyrie-notify \
                 valkyrie-settings valkyrie-welcome valkyrie-security valkyrie-files valkyrie-quicklook valkyrie-archive \
                 valkyrie-viewer valkyrie-overview valkyrie-clipboard valkyrie-switcher valkyrie-search \
                 valkyrie-emoji valkyrie-hud valkyrie-picker valkyrie-desktop valkyrie-monitor \
                 valkyrie-notes valkyrie-snip; do
        install_bin "$ROOT_DIR/valkyrie-qt/target/release/$app" "$app"
      done
      ;;
    apps)
      (cd "$ROOT_DIR/apps" && cargo build --release --locked)
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-music" valkyrie-music
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-video" valkyrie-video
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-mimir" valkyrie-mimir
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-editor" valkyrie-editor
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-weather" valkyrie-weather
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-gallery" valkyrie-gallery
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-term" valkyrie-term
      install_bin "$ROOT_DIR/apps/target/release/valkyrie-docs" valkyrie-docs
      ;;
    all)
      cmd_install odin-wm
      cmd_install valkyrie-lock
      cmd_install valkyrie-core
      cmd_install valkyrie-qt
      cmd_install apps
      ;;
    *)
      echo "Unknown target: $target" >&2
      exit 2
      ;;
  esac
}

cmd_status() {
  local found=0
  for bin in "${ALL_BINS[@]}"; do
    if [[ -e "$LOCAL_BIN/$bin" ]]; then
      echo "OVERRIDE: $LOCAL_BIN/$bin (shadows $(command -v "$bin" 2>/dev/null || echo "/usr/bin/$bin"))"
      found=1
    fi
  done
  if [[ "$found" == "0" ]]; then
    echo "No active /usr/local/bin overrides — all ValkyrieOS binaries come from pacman (/usr/bin)."
  fi
}

cmd_clean() {
  local to_remove=()
  for bin in "${ALL_BINS[@]}"; do
    [[ -e "$LOCAL_BIN/$bin" ]] && to_remove+=("$LOCAL_BIN/$bin")
  done
  if (( ${#to_remove[@]} == 0 )); then
    echo "No local dev overrides found in $LOCAL_BIN."
    return
  fi
  echo "Removing ${#to_remove[@]} local override(s) from $LOCAL_BIN:"
  printf '  %s\n' "${to_remove[@]}"
  sudo rm -f "${to_remove[@]}"
  echo "Done. System is now back on pacman-managed /usr/bin binaries."
}

case "${1:-}" in
  install) shift; cmd_install "$@" ;;
  status) cmd_status ;;
  clean) cmd_clean ;;
  *)
    echo "Usage: $0 {install <target>|status|clean}" >&2
    exit 2
    ;;
esac
