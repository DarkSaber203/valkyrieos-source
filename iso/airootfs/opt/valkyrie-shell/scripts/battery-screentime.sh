#!/usr/bin/env bash
# Outputs: BAT_PCT|BAT_STATUS|SCREEN_TIME_FMT
# Increments screen time by 1 minute when called with "tick"

DATA_DIR="$HOME/.local/share/valkyrie"
mkdir -p "$DATA_DIR"
TODAY_FILE="$DATA_DIR/screentime-$(date +%Y-%m-%d)"
[ -f "$TODAY_FILE" ] || echo "0" > "$TODAY_FILE"

mins=$(cat "$TODAY_FILE" 2>/dev/null || echo 0)
[[ "$mins" =~ ^[0-9]+$ ]] || mins=0
if [ "${1:-}" = "tick" ]; then
  mins=$((mins + 1))
  echo "$mins" > "$TODAY_FILE"
fi

hrs=$((mins / 60))
rem=$((mins % 60))
if [ "$hrs" -gt 0 ]; then
  st_fmt="${hrs}h ${rem}m"
else
  st_fmt="${rem}m"
fi

bat_pct="-1"
bat_status="AC"
for b in /sys/class/power_supply/BAT*; do
  if [ -r "$b/capacity" ]; then
    bat_pct=$(cat "$b/capacity")
    bat_status=$(cat "$b/status" 2>/dev/null || echo "Unknown")
    break
  fi
done

echo "${bat_pct}|${bat_status}|${st_fmt}"
