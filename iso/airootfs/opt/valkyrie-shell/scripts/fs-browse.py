#!/usr/bin/env python3
import json
import os
import stat
import sys
from datetime import datetime

target = os.path.expanduser(sys.argv[1] if len(sys.argv) > 1 else "~")
if not os.path.isdir(target):
    target = os.path.expanduser("~")

entries = []
try:
    for name in sorted(os.listdir(target), key=lambda s: (not os.path.isdir(os.path.join(target, s)), s.lower())):
        if name.startswith("."):
            continue
        full = os.path.join(target, name)
        try:
            st = os.stat(full)
            is_dir = stat.S_ISDIR(st.st_mode)
            preview = []
            item_count = 0
            if is_dir:
                try:
                    sub = [x for x in sorted(os.listdir(full)) if not x.startswith(".")]
                    item_count = len(sub)
                    preview = sub[:6]
                except PermissionError:
                    pass
            entries.append({
                "name": name,
                "path": full,
                "isDir": is_dir,
                "size": st.st_size,
                "mtime": datetime.fromtimestamp(st.st_mtime).strftime("%b %d %H:%M"),
                "itemCount": item_count,
                "preview": preview,
            })
        except OSError:
            pass
except PermissionError:
    pass

print(json.dumps({"cwd": target, "entries": entries}))
