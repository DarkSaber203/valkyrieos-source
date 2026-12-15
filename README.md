# ValkyrieOS ISO Builder (`archiso` + CachyOS Kernel + Wayland DE)

Build a full, bootable **ValkyrieOS** `.iso` featuring:
- **Kernel:** `linux-cachyos` + `linux-cachyos-nvidia-open` + Mesa/Vulkan for AMD & Intel
- **Desktop:** Wayland **Valkyrie Shell** (X11 programs run through XWayland) in Rust + Qt6/QML (`valkyrie-qt/`, pure-Rust lock screen in `valkyrie-lock/`, pure-local `iced` apps in `apps/`: Bragi music, Freyja video, Mímir notes, Saga text editor, Skaði weather) on the **Odin** compositor. See `valkyrie-qt/README.md`, `valkyrie-lock/README.md`, and `apps/README.md`.
- **Login:** `greetd`, signing in automatically on the live system; SDDM (theme `valkyrieos`, greeter on weston) on an installed system
- **Installer:** `Calamares` (`cachyos-calamares` 3.4), systemd-boot, with ValkyrieOS clean-up steps (`/opt/valkyrie-shell/overrides/etc/calamares`)

## Build Requirements (Arch / CachyOS Host)
Install `archiso` and `qemu-desktop` (optional, for VM testing):
```bash
sudo pacman -S --needed archiso qemu-desktop edk2-ovmf rust seatd systemd-libs libinput mesa pixman libxkbcommon \
  qt6-base qt6-declarative qt6-wayland qt6-svg qt6-multimedia qt6-multimedia-ffmpeg layer-shell-qt \
  alsa-lib sqlite mpv pkgconf base-devel
```

## Build the ISO
```bash
# Optional (once): generate your ValkyrieOS GPG signing key so packages & the ISO repo are signed
./pkgbuilds/build-repo.sh --init-key

./build-iso.sh
```
`build-iso.sh` builds all 12 ValkyrieOS packages (see `pkgbuilds/README.md`) into a local `[valkyrieos]` pacman repo and installs them via `mkarchiso`. See `pkgbuilds/README.md` for GPG signing, publishing to a separate public binary repo, and the conflict-free local dev override workflow (`tools/dev-override.sh`).
The finished `.iso` will be output to `out/valkyrieos-YYYY.MM.DD-x86_64.iso`.

## Test the ISO in QEMU (UEFI)
```bash
run_archiso -u -i out/valkyrieos-*.iso
```

## Safe graphics boot entry
The boot menu has a "safe graphics" entry (`nomodeset`) for machines whose graphics driver gives a
black screen: the firmware framebuffer (`simpledrm`) and software drawing instead. Tried in the UEFI VM
only, by adding `nomodeset` by hand: the desktop came up and worked, but QEMU's view of the screen
sometimes left small rectangles not updated, while Odin's own screenshot of the same moment was
complete. Whether real hardware shows that is not known. Drawing the whole screen every frame made
it worse, not better, and was taken out again. The UEFI menu entry was booted from a built ISO and
reached the desktop. On BIOS, `nomodeset` alone stopped at a text-mode cursor; with `vga=0x318`
(1024x768) the desktop came up, and the BIOS entry built with that option was booted to the desktop
too. The BIOS menu has a ValkyrieOS background (`tools/make-splash.py`) instead of releng's Arch logo.

## License
Copyright 2026 The ValkyrieOS project. ValkyrieOS's own code, documentation, website and artwork are licensed under the
[Apache License 2.0](LICENSE). Outside code, data and fonts in this repository keep their own licenses, and so does
every package on the ISO: see [`CREDITS.md`](CREDITS.md).

Where to find the source of everything on the ISO: [`SOURCES.md`](SOURCES.md).
