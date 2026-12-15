#!/usr/bin/env python3
"""Write the license notices a ValkyrieOS package has to carry.

The programs are linked together with Rust libraries whose licenses (MIT, BSD and others) ask
that their notices go along with every copy. Each PKGBUILD runs this in package():

  tools/third-party-licenses.py OUTPUT_FOLDER WORKSPACE[:CRATE] ...

It writes LICENSE (ValkyrieOS's own, unless --only-libraries) and THIRD-PARTY-LICENSES.txt, which
lists every library that goes into the program, with its license texts as the library ships them.
It needs the libraries' sources, so it downloads those that are missing.
"""
import collections
import json
import os
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAMES = ("licen", "copying", "notice", "unlicense", "copyright")
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of
the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS
OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
BSD2 = """Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
   disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following
   disclaimer in the documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def libraries(workspace, crate):
    """The packages from outside that are linked into `crate` (all members when empty)."""
    # `cargo build` fetches only what one program needs; this may have to fetch the rest of the workspace.
    offline = ["--offline"] if os.environ.get("VALKYRIE_OFFLINE") == "1" else []
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked",
         "--filter-platform", "x86_64-unknown-linux-gnu"] + offline, cwd=workspace))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [i for i in meta["workspace_members"] if not crate or packages[i]["name"] == crate]
    if not todo:
        sys.exit(f"third-party-licenses: no crate {crate} in {workspace}")
    seen = set()
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            # What only runs during the build or the tests is not in the program.
            todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    # Without a source it is part of the workspace itself, unless it is a copy kept in vendor/.
    return [p for p in map(packages.get, seen) if p["source"] or "/vendor/" in p["manifest_path"]]


def texts(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    found = []
    for f in sorted(folder.iterdir()):
        if f.name.lower().startswith(NAMES) and f.suffix.lower() not in (".rs", ".html", ".toml"):
            for g in sorted(f.iterdir()) if f.is_dir() else [f]:
                if g.is_file():
                    found.append(g.read_text(encoding="utf-8", errors="replace").strip())
    if found:
        return found
    license = package["license"] or ""
    holder = ", ".join(a.split("<")[0].strip() for a in package["authors"]) or f"the {package['name']} authors"
    if "Apache-2.0" in license:
        return [(ROOT / "LICENSE").read_text(encoding="utf-8").strip()]
    if "MIT" in license:
        return [f"MIT License\n\nCopyright (c) {holder}\n\n{MIT}"]
    if "BSD-2-Clause" in license:
        return [f"BSD 2-Clause License\n\nCopyright (c) {holder}\n\n{BSD2}"]
    if "MPL-2.0" in license:
        return ["Mozilla Public License 2.0: https://www.mozilla.org/MPL/2.0/\n"
                "The source is at the address given for the library above."]
    if "CC0-1.0" in license:
        return ["CC0 1.0 (public domain): https://creativecommons.org/publicdomain/zero/1.0/"]
    sys.exit(f"third-party-licenses: {package['name']} ({license}) ships no license text; add it to this script")


def main():
    args = [a for a in sys.argv[1:] if a != "--only-libraries"]
    if len(args) < 2:
        sys.exit(__doc__)
    out = pathlib.Path(args[0])
    out.mkdir(parents=True, exist_ok=True)
    found = {}
    for target in args[1:]:
        workspace, _, crate = target.partition(":")
        for p in libraries(workspace, crate):
            found[(p["name"], p["version"])] = p
    users = collections.OrderedDict()
    lines = ["These Rust libraries are part of the programs in this package. The license texts follow the list.", ""]
    for (name, version), p in sorted(found.items()):
        where = f"https://crates.io/crates/{name}/{version}" if p["source"] else p["repository"] or ""
        lines.append(f"{name} {version}: {p['license'] or 'see below'}, {where}")
        for t in texts(p):
            users.setdefault(t, []).append(f"{name} {version}")
    for text, names in users.items():
        lines += ["", "=" * 100, "For " + ", ".join(names), "-" * 100, "", text]
    (out / "THIRD-PARTY-LICENSES.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (out / "THIRD-PARTY-LICENSES.txt").chmod(0o644)
    if "--only-libraries" not in sys.argv:
        shutil.copyfile(ROOT / "LICENSE", out / "LICENSE")
        (out / "LICENSE").chmod(0o644)
    print(f"third-party-licenses: {len(found)} libraries, {len(users)} texts")


main()
