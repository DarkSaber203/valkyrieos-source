#!/usr/bin/env bash
# Zero-config process-based game watcher (no Hyprland dependency)

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
AUTO_ACTIVE=0

while true; do
  if pgrep -fE 'steam_app_|gamescope|wine64-preloader' >/dev/null 2>&1; then
    if [ "$AUTO_ACTIVE" -eq 0 ]; then
      AUTO_ACTIVE=1
      "$DIR/gamemode-toggle.sh" on
    fi
  else
    if [ "$AUTO_ACTIVE" -eq 1 ]; then
      AUTO_ACTIVE=0
      "$DIR/gamemode-toggle.sh" off
    fi
  fi
  sleep 3
done
