#!/usr/bin/env bash
# Builds the installer's "Disk security" page into DESTDIR (the live system only: it is not a
# package, as installed systems have no Calamares).
#
#   installer/build.sh DESTDIR
#
# Needs: g++, qt6-base, yaml-cpp and cachyos-calamares (for its headers). The page only loads in a
# Calamares of the same minor version; build-iso.sh compares the two.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:?destination}/usr/lib/calamares/modules/valkyriesecurity"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

[[ -e /usr/include/libcalamares/CalamaresConfig.h ]] || { echo "Error: cachyos-calamares is not installed (its headers are needed)." >&2; exit 1; }
flags=(-std=c++20 -O2 -fPIC -Wall -Wextra -I"$here" -I/usr/include/libcalamares)
read -ra qt <<< "$(pkg-config --cflags Qt6Widgets)"
read -ra libs <<< "$(pkg-config --libs Qt6Widgets)"
/usr/lib/qt6/moc -I/usr/include/libcalamares "$here/valkyriesecurity.h" -o "$work/moc.cpp"
g++ "${flags[@]}" "${qt[@]}" -include valkyriesecurity.h -shared \
  "$here/valkyriesecurity.cpp" "$work/moc.cpp" -o "$work/plugin.so" \
  -Wl,--no-undefined "${libs[@]}" -lcalamares -lcalamaresui
install -Dm755 -s "$work/plugin.so" "$out/libcalamares_viewmodule_valkyriesecurity.so"
install -Dm644 "$here/module.desc" "$out/module.desc"
