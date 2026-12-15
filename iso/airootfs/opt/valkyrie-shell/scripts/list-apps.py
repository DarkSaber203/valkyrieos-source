#!/usr/bin/env python3
import glob
import json
import os
import re

items = []
seen = set()

# 1. Scan .desktop applications
app_dirs = [
    "/usr/share/applications",
    os.path.expanduser("~/.local/share/applications"),
]
for d in app_dirs:
    for path in glob.glob(os.path.join(d, "*.desktop")):
        try:
            with open(path, "r", encoding="utf-8", errors="ignore") as f:
                content = f.read()
            if "NoDisplay=true" in content or "Hidden=true" in content:
                continue
            name_m = re.search(r"^Name=(.+)$", content, re.M)
            exec_m = re.search(r"^Exec=(.+)$", content, re.M)
            if not name_m or not exec_m:
                continue
            name = name_m.group(1).strip()
            cmd = re.sub(r"\s+%[fFuUdDnNickvm]", "", exec_m.group(1).strip())
            if name.lower() in seen:
                continue
            seen.add(name.lower())
            items.append({"type": "APP", "name": name, "cmd": cmd, "sub": "Application"})
        except OSError:
            pass

# 2. Scan installed Steam games
steam_dirs = [
    os.path.expanduser("~/.local/share/Steam/steamapps"),
    os.path.expanduser("~/.steam/steam/steamapps"),
]
for sd in steam_dirs:
    for path in glob.glob(os.path.join(sd, "appmanifest_*.acf")):
        try:
            with open(path, "r", encoding="utf-8", errors="ignore") as f:
                content = f.read()
            appid_m = re.search(r'"appid"\s+"(\d+)"', content)
            name_m = re.search(r'"name"\s+"([^"]+)"', content)
            if appid_m and name_m:
                name = name_m.group(1).strip()
                if "Proton" in name or "Steam Linux Runtime" in name:
                    continue
                items.append({
                    "type": "GAME",
                    "name": name,
                    "cmd": f"steam steam://rungameid/{appid_m.group(1)}",
                    "sub": "Steam Game",
                })
        except OSError:
            pass

items.sort(key=lambda x: (0 if x["type"] == "GAME" else 1, x["name"].lower()))
print(json.dumps(items))
