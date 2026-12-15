#!/usr/bin/env bash
dir="${XDG_RUNTIME_DIR:-$HOME/.cache/valkyrie}"
mkdir -p -m 700 "$dir"
FIFO="$dir/valkyrie_ipc"
[ -p "$FIFO" ] || mkfifo -m 600 "$FIFO"
# Non-blocking write with timeout so it never hangs if shell isn't listening
timeout 0.5 bash -c 'printf "%s\n" "$1" > "$2"' _ "${1:-}" "$FIFO" 2>/dev/null || true
