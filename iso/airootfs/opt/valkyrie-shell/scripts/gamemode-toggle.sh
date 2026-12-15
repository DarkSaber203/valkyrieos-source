#!/usr/bin/env bash
dir="${XDG_RUNTIME_DIR:-$HOME/.cache/valkyrie}"
mkdir -p -m 700 "$dir"
STATE_FILE="$dir/valkyrie_gamemode"
MODE="${1:-toggle}"

if [ "$MODE" = "toggle" ]; then
  if [ -f "$STATE_FILE" ]; then MODE="off"; else MODE="on"; fi
fi

if [ "$MODE" = "on" ]; then
  touch "$STATE_FILE"
  pw-play /usr/share/sounds/valkyrieos/stereo/gamemode-on.wav >/dev/null 2>&1 &
  notify-send "ValkyrieOS" "Game Mode enabled" 2>/dev/null || true
else
  rm -f "$STATE_FILE"
  pw-play /usr/share/sounds/valkyrieos/stereo/gamemode-off.wav >/dev/null 2>&1 &
  notify-send "ValkyrieOS" "Game Mode disabled" 2>/dev/null || true
fi
