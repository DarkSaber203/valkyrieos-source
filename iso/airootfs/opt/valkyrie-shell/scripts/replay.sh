#!/usr/bin/env bash
set -euo pipefail

OUT_DIR="$HOME/Videos/Valkyrie-Replays"
dir="${XDG_RUNTIME_DIR:-$HOME/.cache/valkyrie}"
mkdir -p -m 700 "$dir"
STATE_FILE="$dir/valkyrie_replay_on"
mkdir -p "$OUT_DIR"

cmd="${1:-toggle}"

case "$cmd" in
  toggle)
    if pgrep -x gpu-screen-recorder >/dev/null 2>&1; then
      pkill -SIGINT -x gpu-screen-recorder || true
      rm -f "$STATE_FILE"
      notify-send "ValkyrieOS" "Instant Replay stopped" 2>/dev/null || true
    else
      if command -v gpu-screen-recorder >/dev/null 2>&1; then
        touch "$STATE_FILE"
        nohup gpu-screen-recorder -w screen -f 60 -a default_output -r 60 -c mp4 -o "$OUT_DIR" >/dev/null 2>&1 &
        notify-send "ValkyrieOS" "Instant Replay active (60s buffer)" 2>/dev/null || true
      else
        notify-send "ValkyrieOS" "gpu-screen-recorder not installed" 2>/dev/null || true
      fi
    fi
    ;;
  save)
    if pgrep -x gpu-screen-recorder >/dev/null 2>&1; then
      pkill -SIGUSR1 -x gpu-screen-recorder
      notify-send "ValkyrieOS" "Saved last 60s replay to ~/Videos/Valkyrie-Replays" 2>/dev/null || true
    else
      notify-send "ValkyrieOS" "Instant Replay is not running (enable in Valkyrie HUD)" 2>/dev/null || true
    fi
    ;;
esac
