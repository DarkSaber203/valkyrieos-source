#!/usr/bin/env python3
import json
import subprocess

CATALOG = [
    {"id": "steam", "name": "Steam", "cat": "Gaming", "pkg": "steam", "source": "pacman", "desc": "PC gaming platform & Proton library"},
    {"id": "lutris", "name": "Lutris", "cat": "Gaming", "pkg": "lutris", "source": "pacman", "desc": "Open gaming platform for Wine, GOG & emulators"},
    {"id": "heroic", "name": "Heroic Games Launcher", "cat": "Gaming", "pkg": "com.heroicgameslauncher.hgl", "source": "flatpak", "desc": "Epic Games, GOG & Amazon Prime Gaming client"},
    {"id": "protonup", "name": "ProtonUp-Qt", "cat": "Gaming", "pkg": "net.davidotek.pupgui2", "source": "flatpak", "desc": "Install & manage Proton-GE and Wine-GE"},
    {"id": "lact", "name": "LACT GPU Tuner", "cat": "Gaming", "pkg": "lact", "source": "pacman", "desc": "GPU fan curves, power limits & clocks"},
    {"id": "discord", "name": "Vesktop (Discord)", "cat": "Daily", "pkg": "dev.vencord.Vesktop", "source": "flatpak", "desc": "Wayland-native Discord client with audio share"},
    {"id": "firefox", "name": "Firefox", "cat": "Daily", "pkg": "firefox", "source": "pacman", "desc": "Wayland-native web browser"},
    {"id": "obs", "name": "OBS Studio", "cat": "Daily", "pkg": "obs-studio", "source": "pacman", "desc": "Wayland PipeWire streaming & recording"},
    {"id": "vlc", "name": "VLC Media Player", "cat": "Daily", "pkg": "vlc", "source": "pacman", "desc": "Universal audio & video player"},
    {"id": "btop", "name": "btop++", "cat": "System", "pkg": "btop", "source": "pacman", "desc": "Terminal resource & GPU monitor"},
]

installed_pac = set()
try:
    out = subprocess.check_output(["pacman", "-Qq"], text=True, stderr=subprocess.DEVNULL)
    installed_pac = set(out.splitlines())
except Exception:
    pass

installed_flat = set()
try:
    out = subprocess.check_output(["flatpak", "list", "--app", "--columns=application"], text=True, stderr=subprocess.DEVNULL)
    installed_flat = set(out.splitlines())
except Exception:
    pass

for app in CATALOG:
    if app["source"] == "pacman":
        app["installed"] = app["pkg"] in installed_pac
    else:
        app["installed"] = app["pkg"] in installed_flat

print(json.dumps(CATALOG))
