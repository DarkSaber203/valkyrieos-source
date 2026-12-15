#!/usr/bin/env bash
WALL="${1:-/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg}"
[ -f "$WALL" ] || exit 1

mkdir -p ~/.config
echo "$WALL" > ~/.config/valkyrie-wallpaper

pkill -x swaybg 2>/dev/null || true
nohup swaybg -i "$WALL" -m fill >/dev/null 2>&1 &
