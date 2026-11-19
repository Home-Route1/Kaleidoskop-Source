#!/usr/bin/env python3
"""Third-party notices for all libraries built into the released programs.

Reads from `cargo metadata` which packages are actually linked for Linux (x86_64) and Android (arm64, x86_64)
(normal dependencies only, no build or test dependencies) and collects their license texts from the local
Cargo cache. Nothing is downloaded.

    python3 tools/third_party_notices.py > THIRD-PARTY-NOTICES.md
"""

import hashlib
import json
import os
import subprocess
import sys

TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-unknown-linux-musl", "aarch64-linux-android", "x86_64-linux-android"]
MIT_TEMPLATE = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the
following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial
portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO
EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN
AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE
OR OTHER DEALINGS IN THE SOFTWARE."""
LICENSE_PREFIXES = ("license", "licence", "copying", "notice", "ofl", "ufl", "unlicense")


def shipped_packages(root):
    """All packages that reach one of the targets through normal dependencies"""
    found = {}
    for target in TARGETS:
        meta = json.loads(
            subprocess.check_output(
                ["cargo", "metadata", "--format-version", "1", "--filter-platform", target], cwd=root
            )
        )
        pkgs = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        todo = [meta["resolve"]["root"]]
        seen = set()
        while todo:
            pid = todo.pop()
            if pid in seen:
                continue
            seen.add(pid)
            for dep in nodes[pid]["deps"]:
                if any(k["kind"] is None for k in dep["dep_kinds"]):
                    todo.append(dep["pkg"])
        for pid in seen:
            if pid != meta["resolve"]["root"]:
                found[pid] = pkgs[pid]
    return sorted(found.values(), key=lambda p: (p["name"], p["version"]))


def license_files(pkg):
    """License files in the package folder and one level below (e.g. fonts/OFL.txt)"""
    base = os.path.dirname(pkg["manifest_path"])
    out = []
    for d in [base] + [os.path.join(base, x) for x in sorted(os.listdir(base)) if os.path.isdir(os.path.join(base, x))]:
        for f in sorted(os.listdir(d)):
            path = os.path.join(d, f)
            low = f.lower()
            if os.path.isfile(path) and (low.startswith(LICENSE_PREFIXES) or low.endswith("-license.txt")):
                out.append(path)
    if pkg.get("license_file"):
        lf = os.path.join(base, pkg["license_file"])
        if os.path.isfile(lf) and lf not in out:
            out.append(lf)
    return out


def main():
    root = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..")
    pkgs = shipped_packages(root)
    texts = {}  # hash -> (text, [packages])
    lines = [
        "# Third-party notices",
        "",
        "Kaleidoskop includes the following open-source components. Their licenses permit redistribution in",
        "binary form on the condition that these notices are included. The full license texts follow below.",
        "",
        "Fonts bundled through `epaint_default_fonts` (part of egui): Ubuntu Light (Ubuntu Font Licence 1.0),",
        "Hack and Noto Emoji (SIL Open Font License 1.1), emoji-icon-font (MIT).",
        "",
        "`option-ext` is licensed under the Mozilla Public License 2.0 and is used unmodified; its source code is",
        "available at https://crates.io/crates/option-ext.",
        "",
        "| Component | Version | License |",
        "|---|---|---|",
    ]
    for p in pkgs:
        lines.append(f"| {p['name']} | {p['version']} | {p.get('license') or 'see license file'} |")
        for f in license_files(p):
            try:
                t = open(f, encoding="utf-8", errors="replace").read().strip()
            except OSError:
                continue
            h = hashlib.sha256(t.encode()).hexdigest()
            texts.setdefault(h, [t, []])[1].append(f"{p['name']} {p['version']} ({os.path.basename(f)})")
    # Packages without a license file of their own: standard text of their license with the authors from the metadata
    bare = [p for p in pkgs if not license_files(p)]
    apache = next(
        (open(f, encoding="utf-8").read().strip() for p in pkgs for f in license_files(p) if "apache" in os.path.basename(f).lower()),
        None,
    )
    lines += ["", f"{len(pkgs)} components.", "", "## License texts", ""]
    if bare:
        lines += [
            "### Components that ship without a license file",
            "",
            "These components state their license in their package metadata only. The standard texts of those",
            "licenses follow, with the authors named in the package metadata as copyright holders.",
            "",
        ]
        for p in bare:
            authors = ", ".join(p.get("authors") or []) or "the authors of " + p["name"]
            lines.append(f"- {p['name']} {p['version']} — {p.get('license')} — Copyright (c) {authors}")
        lines += ["", "#### MIT License (for the components above that offer MIT)", "", "```", MIT_TEMPLATE, "```", ""]
        if apache:
            lines += ["#### Apache License 2.0 (for the components above that offer Apache-2.0)", "", "```", apache, "```", ""]
    for t, users in sorted(texts.values(), key=lambda v: v[1][0]):
        lines.append("### " + ", ".join(users[:6]) + (f" and {len(users) - 6} more" if len(users) > 6 else ""))
        lines += ["", "```", t, "```", ""]
    print("\n".join(lines))


if __name__ == "__main__":
    main()
