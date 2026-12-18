#!/usr/bin/env bash
# Build, GPG-sign, and index the ValkyrieOS [valkyrieos] pacman repository.
#
# Usage:
#   pkgbuilds/build-repo.sh [OPTIONS]
#
# Options:
#   --init-key             Generate a dedicated ValkyrieOS GPG signing key and export
#                          ONLY its public key into pkgbuilds/valkyrie-keyring/.
#   --export-key <KEY_ID>  Export an existing GPG public key + trust entry into valkyrie-keyring.
#   --add-key <FILE>       Add another maintainer's public key file to valkyrie-keyring (keeps the others).
#   --sign [KEY_ID]        GPG-sign every .pkg.tar.zst and the repo DB (valkyrieos.db.tar.gz).
#                          Falls back to $VALKYRIE_GPG_KEY or the key in valkyrieos-trusted.
#   --no-sign              Build an unsigned local repo (default when no GPG key is configured).
#   --offline              Build Rust crates offline (--offline --locked).
#   --nocheck              Skip PKGBUILD check() unit tests (faster local rebuilds).
#   --only <a,b,...>       Build only the comma-separated subset of packages.
#   --dereference-db       Replace repo-add symlinks (.db/.files) with real files (required for
#                          static HTTP hosts like GitHub Pages).
#   --out <DIR>            Output directory (default: pkgbuilds/repo/x86_64).
#   --publish <GIT_URL>    Push the built repo/ tree to a separate PUBLIC binary repo's gh-pages
#                          branch (refuses to push to DarkSaber203/ValkyrieOS).
#   -h, --help             Show this help text.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
KEYRING_DIR="$ROOT_DIR/valkyrie-keyring"
REPO_ROOT="$ROOT_DIR/repo"
REPO_OUT="$REPO_ROOT/x86_64"
# The GitHub Pages custom domain packages are served from (also in valkyrie-keyring/valkyrieos-mirrorlist).
REPO_DOMAIN="repo.valkyrieos.org"

ALL_PKGS=(
  valkyrie-keyring
  xwayland-satellite-valkyrie
  xdg-desktop-portal-wlr-valkyrie
  odin-wm
  valkyrie-lock
  valkyrie-themes
  yggdrasil-files
  valkyrie-shell
  bragi-music
  freyja-video
  mimir-notes
  saga-editor
  skadi-weather
  baldr-gallery
  tyr-terminal
  forseti-docs
  hermod-browser
)

SIGN_MODE="auto"
SIGN_KEY="${VALKYRIE_GPG_KEY:-}"
OFFLINE=0
NOCHECK=0
DEREF_DB=0
ONLY_LIST=""
PUBLISH_URL=""
INIT_KEY=0
EXPORT_KEY=""
ADD_KEY=""

usage() {
  sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --init-key) INIT_KEY=1; shift ;;
    --export-key) EXPORT_KEY="${2:?--export-key requires a KEY_ID}"; shift 2 ;;
    --add-key) ADD_KEY="${2:?--add-key requires a public key file}"; shift 2 ;;
    --sign)
      SIGN_MODE="yes"
      if [[ $# -ge 2 && "$2" != --* ]]; then
        SIGN_KEY="$2"; shift 2
      else
        shift
      fi
      ;;
    --no-sign) SIGN_MODE="no"; shift ;;
    --offline) OFFLINE=1; shift ;;
    --nocheck) NOCHECK=1; shift ;;
    --dereference-db) DEREF_DB=1; shift ;;
    --only) ONLY_LIST="${2:?--only requires a comma-separated package list}"; shift 2 ;;
    --out) REPO_OUT="${2:?--out requires a directory}"; shift 2 ;;
    --publish) PUBLISH_URL="${2:?--publish requires a git remote URL}"; DEREF_DB=1; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

# The keyring holds every trusted signer: the owner's key and any maintainer's added with --add-key.
# Adding or re-exporting a key replaces only that key's entry; the others stay.
add_to_keyring() {
  local fpr="$1" keyfile="$2" tmp
  tmp="$(mktemp -d)"
  if [[ -s "$KEYRING_DIR/valkyrieos.gpg" ]]; then
    gpg --homedir "$tmp" --quiet --import "$KEYRING_DIR/valkyrieos.gpg" 2>/dev/null
  fi
  gpg --homedir "$tmp" --quiet --batch --yes --delete-keys "$fpr" 2>/dev/null || true
  gpg --homedir "$tmp" --quiet --import "$keyfile"
  gpg --homedir "$tmp" --export > "$KEYRING_DIR/valkyrieos.gpg"
  rm -rf "$tmp"
  touch "$KEYRING_DIR/valkyrieos-trusted"
  awk -F: -v f="$fpr" '$1 == f { print f ":4:"; seen = 1; next } { print } END { if (!seen) print f ":4:" }' \
    "$KEYRING_DIR/valkyrieos-trusted" > "$KEYRING_DIR/valkyrieos-trusted.new"
  mv "$KEYRING_DIR/valkyrieos-trusted.new" "$KEYRING_DIR/valkyrieos-trusted"
  echo "==> $fpr is in the keyring. Trusted signers now:"
  sed 's/^/    /' "$KEYRING_DIR/valkyrieos-trusted"
  echo "    Bump valkyrie-keyring's pkgrel and publish it so installed systems trust the change."
}

export_public_key() {
  local key_id="$1" fpr tmpkey
  fpr="$(gpg --with-colons --fingerprint "$key_id" | awk -F: '$1 == "fpr" { print $10; exit }')"
  if [[ -z "$fpr" ]]; then
    echo "Error: GPG key '$key_id' not found in keyring (${GNUPGHOME:-$HOME/.gnupg})." >&2
    exit 1
  fi
  tmpkey="$(mktemp)"
  gpg --export "$fpr" > "$tmpkey"
  add_to_keyring "$fpr" "$tmpkey"
  rm -f "$tmpkey"
}

# --add-key FILE: a maintainer's public key (armored or binary), exactly one primary key that can sign.
add_key_file() {
  local file="$1" fprs
  [[ -s "$file" ]] || { echo "Error: $file is missing or empty." >&2; exit 1; }
  if grep -q "PRIVATE KEY" "$file"; then
    echo "Error: $file holds a PRIVATE key. Only public keys go in the keyring; delete that file." >&2; exit 1
  fi
  fprs="$(gpg --with-colons --import-options show-only --import "$file" 2>/dev/null | awk -F: '$1 == "pub" { want = 1; next } want && $1 == "fpr" { print $10; want = 0 }')"
  if [[ "$(printf '%s\n' "$fprs" | grep -c .)" != "1" ]]; then
    echo "Error: $file must hold exactly one public key (found: ${fprs:-none})." >&2; exit 1
  fi
  echo "==> Adding $fprs. Check this fingerprint with its owner in person or by phone before publishing."
  add_to_keyring "$fprs" "$file"
}

if [[ "$INIT_KEY" == "1" ]]; then
  command -v gpg >/dev/null || { echo "Error: gpg not found" >&2; exit 1; }
  echo "==> Generating dedicated ValkyrieOS Ed25519 package signing key..."
  batch_file="$(mktemp)"
  trap 'rm -f "$batch_file"' EXIT
  cat > "$batch_file" <<'EOF'
Key-Type: eddsa
Key-Curve: ed25519
Key-Usage: sign
Name-Real: ValkyrieOS Package Signing Key
Name-Email: packages@valkyrieos.org
Expire-Date: 0
%no-protection
%commit
EOF
  gpg --batch --generate-key "$batch_file"
  rm -f "$batch_file"
  trap - EXIT
  export_public_key "packages@valkyrieos.org"
  echo ""
  echo "Next steps:"
  echo "  1. Commit ONLY the public files pkgbuilds/valkyrie-keyring/{valkyrieos.gpg,valkyrieos-trusted}."
  echo "  2. NEVER commit your private key! For GitHub Actions, export it to the secret VALKYRIE_GPG_PRIVATE_KEY:"
  echo "       gpg --armor --export-secret-keys packages@valkyrieos.org | gh secret set VALKYRIE_GPG_PRIVATE_KEY"
  exit 0
fi

if [[ -n "$ADD_KEY" ]]; then
  command -v gpg >/dev/null || { echo "Error: gpg not found" >&2; exit 1; }
  add_key_file "$ADD_KEY"
  exit 0
fi

if [[ -n "$EXPORT_KEY" ]]; then
  command -v gpg >/dev/null || { echo "Error: gpg not found" >&2; exit 1; }
  export_public_key "$EXPORT_KEY"
  exit 0
fi

# Auto-detect signing key from valkyrieos-trusted if --sign was requested without explicit key ID.
if [[ -z "$SIGN_KEY" && -s "$KEYRING_DIR/valkyrieos-trusted" ]]; then
  # The first trusted signer whose private key is on this machine signs.
  while read -r candidate; do
    if [[ -n "$candidate" ]] && gpg --list-secret-keys "$candidate" >/dev/null 2>&1; then
      SIGN_KEY="$candidate"; break
    fi
  done < <(awk -F: 'NF >= 1 && $1 !~ /^#/ { print $1 }' "$KEYRING_DIR/valkyrieos-trusted")
fi

if [[ "$SIGN_MODE" == "auto" ]]; then
  if [[ -n "$SIGN_KEY" ]]; then
    SIGN_MODE="yes"
  else
    SIGN_MODE="no"
  fi
fi

if [[ "$SIGN_MODE" == "yes" ]]; then
  if [[ -z "$SIGN_KEY" ]]; then
    echo "Error: --sign requested, but no secret GPG key found." >&2
    echo "Run 'pkgbuilds/build-repo.sh --init-key' or pass '--sign <KEY_ID>'." >&2
    exit 1
  fi
  if ! gpg --list-secret-keys "$SIGN_KEY" >/dev/null 2>&1; then
    echo "Error: secret GPG key '$SIGN_KEY' is not in the active keyring (${GNUPGHOME:-$HOME/.gnupg})." >&2
    exit 1
  fi
  # Ensure valkyrie-keyring has the matching public key exported before packaging it.
  export_public_key "$SIGN_KEY"
fi

# Select packages to build (strictly allowlisted against ALL_PKGS).
if [[ -n "$ONLY_LIST" ]]; then
  IFS=',' read -r -a PKGS <<< "$ONLY_LIST"
  for pkg in "${PKGS[@]}"; do
    valid=0
    for allowed in "${ALL_PKGS[@]}"; do
      [[ "$pkg" == "$allowed" ]] && valid=1 && break
    done
    if [[ "$valid" != "1" ]]; then
      echo "Error: unknown package '$pkg' in --only (allowed: ${ALL_PKGS[*]})" >&2
      exit 1
    fi
  done
else
  PKGS=("${ALL_PKGS[@]}")
fi

mkdir -p "$REPO_OUT"
export VALKYRIE_OFFLINE="$OFFLINE"
# Used by makepkg.conf, which also keeps this computer's compiler settings out of the packages.
VALKYRIE_SOURCE="$(dirname "$ROOT_DIR")"
export VALKYRIE_SOURCE
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CFLAGS CXXFLAGS

makepkg_flags=(--config "$ROOT_DIR/makepkg.conf" -f --noconfirm --nodeps)
[[ "$NOCHECK" == "1" ]] && makepkg_flags+=(--nocheck)

gpg_sign_file() {
  local target="$1"
  local gpg_args=(--batch --yes --detach-sign --no-armor --local-user "$SIGN_KEY")
  if [[ -n "${VALKYRIE_GPG_PASSPHRASE:-}" ]]; then
    gpg_args+=(--pinentry-mode loopback --passphrase-fd 0)
    printf '%s' "$VALKYRIE_GPG_PASSPHRASE" | gpg "${gpg_args[@]}" --output "${target}.sig" "$target"
  else
    gpg "${gpg_args[@]}" --output "${target}.sig" "$target"
  fi
}

for pkg in "${PKGS[@]}"; do
  pkg_dir="$ROOT_DIR/$pkg"
  if [[ ! -f "$pkg_dir/PKGBUILD" ]]; then
    echo "Error: PKGBUILD not found for '$pkg' at $pkg_dir/PKGBUILD" >&2
    exit 1
  fi
  echo "==> Building package: $pkg"
  # Remove any previous built archive/signature for this exact package name before rebuilding.
  for old in "$REPO_OUT"/"${pkg}"-[0-9]*.pkg.tar.zst "$REPO_OUT"/"${pkg}"-[0-9]*.pkg.tar.zst.sig; do
    [[ -e "$old" ]] && rm -f "$old"
  done
  (
    cd "$pkg_dir"
    # Keep build artifacts cleanly inside pkg/src and place finished packages straight into REPO_OUT.
    PKGDEST="$REPO_OUT" makepkg "${makepkg_flags[@]}"
  )
  # makepkg's .BUILDINFO names the folder it ran in and every package on this computer. pacman has no
  # use for it, so it stays out of what other people get.
  for built in "$REPO_OUT"/"${pkg}"-[0-9]*.pkg.tar.zst; do
    bsdtar -cf - --exclude .BUILDINFO "@$built" | zstd -q -T0 --long -19 -o "$built.new" -f -
    mv -f "$built.new" "$built"
  done
done

# Packages that were renamed: their old archives leave the repository, or the database would
# list them beside the new names (which replace them on update).
RETIRED_PKGS=(valkyrie-music valkyrie-video valkyrie-mimir)
for old in "${RETIRED_PKGS[@]}"; do
  rm -f "$REPO_OUT/$old"-[0-9]*.pkg.tar.zst "$REPO_OUT/$old"-[0-9]*.pkg.tar.zst.sig
done

# Remove stale older versions of rebuilt packages only if identical pkgname has multiple archives.
shopt -s nullglob
pkg_files=("$REPO_OUT"/*.pkg.tar.zst)
if (( ${#pkg_files[@]} == 0 )); then
  echo "Error: no .pkg.tar.zst archives found in $REPO_OUT" >&2
  exit 1
fi

if [[ "$SIGN_MODE" == "yes" ]]; then
  echo "==> GPG-signing ${#pkg_files[@]} package archives with key $SIGN_KEY..."
  for f in "${pkg_files[@]}"; do
    gpg_sign_file "$f"
  done
  if [[ -s "$KEYRING_DIR/valkyrieos.gpg" ]]; then
    cp -f "$KEYRING_DIR/valkyrieos.gpg" "$REPO_OUT/valkyrieos.gpg"
  fi
fi

echo "==> Generating pacman repository database (valkyrieos.db.tar.gz)..."
rm -f "$REPO_OUT"/valkyrieos.db* "$REPO_OUT"/valkyrieos.files*
if [[ "$SIGN_MODE" == "yes" ]]; then
  repo-add --sign --key "$SIGN_KEY" "$REPO_OUT/valkyrieos.db.tar.gz" "${pkg_files[@]}"
  # Also ensure valkyrieos.files.tar.gz has a detached signature if repo-add did not sign it.
  if [[ -f "$REPO_OUT/valkyrieos.files.tar.gz" && ! -f "$REPO_OUT/valkyrieos.files.tar.gz.sig" ]]; then
    gpg_sign_file "$REPO_OUT/valkyrieos.files.tar.gz"
  fi
else
  repo-add "$REPO_OUT/valkyrieos.db.tar.gz" "${pkg_files[@]}"
fi

if [[ "$DEREF_DB" == "1" ]]; then
  echo "==> Dereferencing repo symlinks for static HTTP / GitHub Pages hosting..."
  for name in valkyrieos.db valkyrieos.db.sig valkyrieos.files valkyrieos.files.sig; do
    if [[ -L "$REPO_OUT/$name" ]]; then
      target="$(readlink -f "$REPO_OUT/$name")"
      rm -f "$REPO_OUT/$name"
      cp -f "$target" "$REPO_OUT/$name"
    fi
  done
fi

# Write a clean static index page for GitHub Pages browsing.
cat > "$REPO_OUT/index.html" <<EOF
<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>ValkyrieOS Package Repository (x86_64)</title></head>
<body style="font-family:system-ui,sans-serif;background:#0d0f14;color:#eceff4;padding:2rem;">
<h1>ValkyrieOS Pacman Repository (x86_64)</h1>
<p>Configure <code>[valkyrieos]</code> in <code>/etc/pacman.conf</code> with <code>Server = https://$REPO_DOMAIN/\$arch</code> and install <code>valkyrie-keyring</code>.</p>
<p>Source code of these packages: <a style="color:#88c0d0" href="https://github.com/DarkSaber203/valkyrieos-source">github.com/DarkSaber203/valkyrieos-source</a></p>
<ul>
$(for f in "$REPO_OUT"/*.pkg.tar.zst; do bn="$(basename "$f")"; echo "  <li><a style=\"color:#88c0d0\" href=\"$bn\">$bn</a></li>"; done)
</ul>
</body>
</html>
EOF

# Publishing force-pushes the whole branch: without this file GitHub Pages drops the custom domain.
mkdir -p "$REPO_ROOT"
printf '%s\n' "$REPO_DOMAIN" > "$REPO_ROOT/CNAME"

echo "==> Repository ready at: $REPO_OUT (signed: $SIGN_MODE)"
ls -lh "$REPO_OUT"

if [[ -n "$PUBLISH_URL" ]]; then
  if [[ "${PUBLISH_URL,,}" =~ darksaber203/valkyrieos(\.git)?/?$ ]]; then
    echo "Error: refusing to publish binaries to the private source repository ($PUBLISH_URL)." >&2
    echo "Point --publish at a separate public binary repository (e.g. DarkSaber203/valkyrieos-repo)." >&2
    exit 1
  fi
  echo "==> Publishing $REPO_ROOT to $PUBLISH_URL (branch: gh-pages)..."
  pub_tmp="$(mktemp -d)"
  trap 'rm -rf "$pub_tmp"' EXIT
  cp -a "$REPO_ROOT/." "$pub_tmp/"
  touch "$pub_tmp/.nojekyll"
  (
    cd "$pub_tmp"
    git init -b gh-pages
    git -c user.name="DarkSaber203" -c user.email="51129540+DarkSaber203@users.noreply.github.com" add -A
    git -c user.name="DarkSaber203" -c user.email="51129540+DarkSaber203@users.noreply.github.com" \
      commit -m "Publish ValkyrieOS pacman repository ($(date -u +%Y-%m-%dT%H:%M:%SZ))"
    git push --force "$PUBLISH_URL" gh-pages:gh-pages
  )
  rm -rf "$pub_tmp"
  trap - EXIT
  echo "==> Published successfully to $PUBLISH_URL (gh-pages)."
fi
