#!/usr/bin/env bash
cmd="${1:-status}"

case "$cmd" in
  status)
    wifi=$(nmcli -t -f ACTIVE,SSID dev wifi 2>/dev/null | awk -F: '$1=="yes"{print $2; exit}')
    bt=$(bluetoothctl show 2>/dev/null | awk '/Powered:/{print $2; exit}')
    sink=$(wpctl inspect @DEFAULT_AUDIO_SINK@ 2>/dev/null | awk -F'"' '/node.description/{print $2; exit}')
    echo "${wifi:-Offline}|${bt:-no}|${sink:-Default Audio}"
    ;;
  bt-toggle)
    cur=$(bluetoothctl show 2>/dev/null | awk '/Powered:/{print $2; exit}')
    if [ "$cur" = "yes" ]; then bluetoothctl power off; else bluetoothctl power on; fi
    ;;
  wifi-toggle)
    cur=$(nmcli radio wifi 2>/dev/null)
    if [ "$cur" = "enabled" ]; then nmcli radio wifi off; else nmcli radio wifi on; fi
    ;;
esac
