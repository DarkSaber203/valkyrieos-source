#!/usr/bin/env bash
# The installer (cachyos-calamares) is built against one version of KDE's kpmcore library. When
# the repositories move kpmcore on before CachyOS rebuilds the installer, the installer cannot
# start at all (seen on 2026-12-15: it wanted libkpmcore.so.13, the ISO had .so.14).
#
# Usage: tools/hold-kpmcore.sh PACMAN_CONF HOLD_DIR
#   Looks at what today's repositories would put on the ISO. If the two do not match, downloads
#   the kpmcore the installer wants from Arch's archive (checked by checksum here, and by Arch's
#   own signature when pacman installs it) into HOLD_DIR and puts it first in PACMAN_CONF, as a
#   repository named [valkyrie-held]. If they match, it changes nothing.
set -euo pipefail

conf="${1:?pacman.conf of the ISO profile}"
hold="${2:?folder for the held package}"

# library version the installer may want -> file in Arch's archive, sha256
declare -A FILES=([13]="kpmcore-26.08.3-1-x86_64.pkg.tar.zst")
declare -A SUMS=([13]="1316a7049e3f722e4d5108a9908d1bea1acd1e4574612ffcf57c756d2970c057")

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/db" "$tmp/cache"
pm() { fakeroot pacman --config "$conf" --dbpath "$tmp/db" --cachedir "$tmp/cache" --logfile /dev/null --noconfirm "$@"; }

# Mirrors stall now and then; that should not end a long ISO build.
for try in 1 2 3 4; do
  if pm -Sy >/dev/null; then break; fi
  (( try < 4 )) || { echo "Error: could not read the package repositories." >&2; exit 1; }
  sleep 5
done
fetch() { # package -> its file, unpacked to $tmp/$1
  local url
  url="$(pm -Spdd "$1" | grep -E '^(https?|file)://' | tail -n 1)"
  curl -fsSL --retry 3 -o "$tmp/$1.pkg" "$url"
  mkdir -p "$tmp/$1"
  bsdtar -xf "$tmp/$1.pkg" -C "$tmp/$1"
}
fetch cachyos-calamares
fetch kpmcore
wanted="$(readelf -d "$tmp/cachyos-calamares/usr/lib/libcalamares.so" | sed -n 's/.*\[libkpmcore\.so\.\([0-9]*\)\].*/\1/p')"
[[ -n "$wanted" ]] || { echo "Error: could not tell which kpmcore the installer needs." >&2; exit 1; }

if [[ -e "$tmp/kpmcore/usr/lib/libkpmcore.so.$wanted" ]]; then
  echo "==> The installer and kpmcore match (libkpmcore.so.$wanted); nothing to hold back."
  exit 0
fi
file="${FILES[$wanted]:-}"
if [[ -z "$file" ]]; then
  echo "Error: the installer needs libkpmcore.so.$wanted, the repositories no longer have it, and" >&2
  echo "$0 does not know which older kpmcore has it. Without it the ISO could not install." >&2
  exit 1
fi

echo "==> The installer needs libkpmcore.so.$wanted: holding kpmcore back ($file)."
mkdir -p "$hold"
curl -fsSL --retry 3 -o "$hold/$file" "https://archive.archlinux.org/packages/k/kpmcore/$file"
curl -fsSL --retry 3 -o "$hold/$file.sig" "https://archive.archlinux.org/packages/k/kpmcore/$file.sig"
echo "${SUMS[$wanted]}  $hold/$file" | sha256sum --check --quiet
repo-add -q "$hold/valkyrie-held.db.tar.gz" "$hold/$file"

# The first repository with a package wins, so this one goes above all the others.
section="[valkyrie-held]\nSigLevel = Required DatabaseOptional\nServer = file://$hold\n"
awk -v section="$section" '!done && /^\[/ && !/^\[options\]/ { printf "%s\n", section; done = 1 } { print }' \
  "$conf" > "$tmp/conf"
cat "$tmp/conf" > "$conf"
