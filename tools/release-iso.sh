#!/usr/bin/env bash
# Get a built ISO ready for the website. Try that ISO in the VM first, installing from it as well.
#
# Usage: tools/release-iso.sh ISO            signs the ISO: website/download/NAME.sha256 and NAME.sig
#        tools/release-iso.sh ISO ADDRESS    the same, and puts the download on the website's pages
#   ADDRESS is where people will download the ISO (https://...). Upload the ISO there first.
#   Run it again for a later ISO: it replaces the earlier download.
# Nothing is uploaded: look at the pages, then upload website/ as usual.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
iso="${1:?usage: tools/release-iso.sh ISO [ADDRESS]}"
address="${2:-}"
site="${VALKYRIE_SITE:-$root/website}"
key="B30BD7C0AB0A2F62FE3FBC31E24D12E541996307"
name="$(basename "$iso")"
[[ "$name" =~ ^valkyrieos-([0-9.]+)-x86_64\.iso$ ]] || { echo "Error: $name is not a ValkyrieOS ISO." >&2; exit 1; }
version="${BASH_REMATCH[1]}"
[[ -z "$address" || "$address" =~ ^https://[^[:space:]\"\<\>]+$ ]] || { echo "Error: the address has to start with https://" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
echo "==> Reading $name (it is large, so this takes a moment)..."
(cd "$(dirname "$iso")" && sha256sum "$name") > "$work/$name.sha256"
gpg --batch --yes --local-user "$key" --detach-sign --output "$work/$name.sig" "$iso"
gpg --batch --verify "$work/$name.sig" "$iso" 2>/dev/null || { echo "Error: the new signature does not check out." >&2; exit 1; }

if [[ -n "$address" ]]; then
  python3 - "$site" "$address" "$name" "$version" "$(stat -Lc %s "$iso")" <<'PY'
import html, re, sys
site, address, name, version, size = sys.argv[1:]
address, gb = html.escape(address), f"{int(size) / 1e9:.1f} GB"
pages = {}
def change(page, pattern, new):
    text = pages.get(page) or open(f"{site}/{page}", encoding="utf-8").read()
    text, n = re.subn(pattern, lambda _: new, text, flags=re.S)
    if n != 1:
        sys.exit(f"Error: {page} changed shape ({n} matches for {pattern[:50]!r}); no page was changed.")
    pages[page] = text

change("index.html", r"It is early, and (?:it has no public download yet|you can download it and try it)\.",
       "It is early, and you can download it and try it.")
change("index.html", r"(?:There is no ISO download yet, but the|The) apps are (?:already|also) published as signed Arch packages\.",
       "The apps are also published as signed Arch packages.")
change("index.html", r'<div class="get" id="get">.*?</div></div>', f'''<div class="get" id="get"><h2>Download ValkyrieOS</h2><p class="lead">Version {version}, {gb}, for 64-bit computers with x86-64-v3. It is early software, tried mostly in virtual machines. Start it from a USB stick and look around before you install it, and back up first. The <a href="https://github.com/DarkSaber203/valkyrieos-source">source is public</a>.</p><div class="btns"><a class="btn" href="{address}">Download the ISO</a><a class="btn quiet" href="guide.html">Read the install guide</a></div></div>''')
change("guide.html", r'<section(?: id="download")?><div class="note">.*?</section>', f'''<section id="download"><div class="note"><p><strong><a href="{address}">Download ValkyrieOS {version}</a></strong> ({gb}). Installing has been tried in virtual machines only, so back up first.</p></div>
<h2 style="margin:2rem 0">Check the download</h2><p>Get the <a href="download/{name}.sha256">checksum</a> and the <a href="download/{name}.sig">signature</a> into the same folder as the ISO. The first command finds a broken download. The others show that the file came from this project.</p><pre><code>sha256sum -c {name}.sha256
curl -LO https://repo.valkyrieos.org/x86_64/valkyrieos.gpg
gpg --import valkyrieos.gpg
gpg --verify {name}.sig {name}</code></pre><p>Look for “Good signature” and this fingerprint: <code>B30B D7C0 AB0A 2F62 FE3F BC31 E24D 12E5 4199 6307</code>. A warning that the key is not certified is normal.</p></section>''')
for page, text in pages.items():
    open(f"{site}/{page}", "w", encoding="utf-8").write(text)
PY
fi

mkdir -p "$site/download"
rm -f "$site"/download/valkyrieos-*.sha256 "$site"/download/valkyrieos-*.sig
install -m644 "$work/$name.sha256" "$work/$name.sig" "$site/download/"
echo "==> Done: $site/download/"
cat "$work/$name.sha256"
