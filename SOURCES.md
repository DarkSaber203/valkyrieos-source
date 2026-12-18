# Where the source is

ValkyrieOS is put together from about a thousand packages. Some licenses, above all the GPL and LGPL, say that whoever
passes on the programs also has to say where their source is. This is that list.

## ValkyrieOS's own programs
All of them are built from this repository by the `PKGBUILD`s in `pkgbuilds/`. Their own code is under Apache-2.0.
Freyja (linked to mpv), Forseti (linked to poppler) and the installer's Disk security page (linked to Calamares) are passed on as built programs under the GPL, version 3;
the complete source is here and in the two packages below.

The web browser Hermod (`hermod-browser`, Apache-2.0) is the exception: its source is in its own repository,
<https://github.com/axelmizu/hermod>, and its `PKGBUILD` names the tagged release it is built from.

`xwayland-satellite-valkyrie` and `xdg-desktop-portal-wlr-valkyrie` are other people's programs with a small patch: each
`PKGBUILD` names the original source, and the patch is beside it.

The Rust libraries inside the programs are listed with their versions, addresses and licenses in
`/usr/share/licenses/PACKAGE/THIRD-PARTY-LICENSES.txt` on the system, and pinned in the `Cargo.lock` files here.

## Everything else on the ISO
These packages come unchanged from Arch Linux and CachyOS. `pacman -Q` shows what is installed, `pacman -Si NAME` shows
which of the two a package is from, and the ISO itself lists every version in `arch/pkglist.x86_64.txt`.

- **Arch Linux** (`core`, `extra`, `multilib`): build recipes, which name the source, at
  <https://gitlab.archlinux.org/archlinux/packaging/packages>; ready-made source archives of GPL and similar packages at
  <https://sources.archlinux.org/sources/>; older versions at <https://archive.archlinux.org>
- **CachyOS** (`cachyos`, `cachyos-*-v3`): <https://github.com/CachyOS/CachyOS-PKGBUILDS>, the kernel at
  <https://github.com/CachyOS/linux-cachyos>. Its `v3` packages are Arch's recipes built for newer processors.

If you can't find the source of something on a ValkyrieOS ISO, write to <hello@valkyrieos.org> with the package's name
and version.

## Not free software
Processor microcode, device firmware, the NVIDIA driver and unrar come without full source, under licenses that let
them be passed on unchanged. Their texts are in `/usr/share/licenses/`.
