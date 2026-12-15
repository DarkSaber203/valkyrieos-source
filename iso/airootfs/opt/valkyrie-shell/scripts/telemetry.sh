#!/usr/bin/env bash
# Outputs: CPU_PCT|GPU_TEMP|RAM_USED|RAM_TOTAL|RAM_RATIO

# CPU usage (1-second sample via /proc/stat)
read -r _ u1 n1 s1 i1 w1 q1 sq1 _ < /proc/stat
sleep 0.2
read -r _ u2 n2 s2 i2 w2 q2 sq2 _ < /proc/stat
t1=$((u1+n1+s1+i1+w1+q1+sq1))
t2=$((u2+n2+s2+i2+w2+q2+sq2))
dt=$((t2-t1))
di=$((i2-i1))
cpu_pct=0
if [ "$dt" -gt 0 ]; then
  cpu_pct=$(( (100 * (dt - di)) / dt ))
fi

# GPU temperature (NVIDIA first, fallback to AMD/Intel hwmon)
gpu_temp=0
if command -v nvidia-smi >/dev/null 2>&1; then
  gpu_temp=$(nvidia-smi --query-gpu=temperature.gpu --format=csv,noheader,nounits 2>/dev/null | head -n1 || echo 0)
else
  for f in /sys/class/drm/card*/device/hwmon/hwmon*/temp1_input; do
    if [ -r "$f" ]; then
      raw=$(cat "$f")
      gpu_temp=$((raw / 1000))
      break
    fi
  done
fi

# RAM usage
mem_total_kb=$(awk '/MemTotal:/ {print $2}' /proc/meminfo)
mem_avail_kb=$(awk '/MemAvailable:/ {print $2}' /proc/meminfo)
mem_used_kb=$((mem_total_kb - mem_avail_kb))
ram_used=$(awk -v u="$mem_used_kb" 'BEGIN {printf "%.1fG", u/1048576}')
ram_total=$(awk -v t="$mem_total_kb" 'BEGIN {printf "%.0fG", t/1048576}')
ram_ratio=$(awk -v u="$mem_used_kb" -v t="$mem_total_kb" 'BEGIN {printf "%.2f", (t>0 ? u/t : 0)}')

echo "${cpu_pct}|${gpu_temp}|${ram_used}|${ram_total}|${ram_ratio}"
