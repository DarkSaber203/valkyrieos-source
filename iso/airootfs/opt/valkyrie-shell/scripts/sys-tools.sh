#!/usr/bin/env bash
cmd="${1:-printers}"

case "$cmd" in
  printers)
    lpstat -p 2>/dev/null | awk '{print $2}' | paste -sd, - || echo "None"
    ;;
  wifi-list)
    nmcli -t -f SSID,SIGNAL,SECURITY dev wifi list 2>/dev/null | head -n 8
    ;;
  power-get)
    powerprofilesctl get 2>/dev/null || echo "balanced"
    ;;
  power-set)
    powerprofilesctl set "${2:-balanced}" 2>/dev/null || true
    ;;
  nightlight-toggle)
    if pgrep -x wlsunset >/dev/null 2>&1; then
      pkill -x wlsunset
    else
      nohup wlsunset -t 4200 -T 6500 >/dev/null 2>&1 &
    fi
    ;;
esac
