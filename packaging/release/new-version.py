#!/usr/bin/env python3
"""Start a new version of Velo: its number everywhere, its name, its notes.

    python3 packaging/release/new-version.py 2.0.1 "Code Name"

Changes files only. See docs/releasing.md for what comes after.
"""

import re
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOCKS = [
    "Cargo.lock",
    "crates/audio/src/web/call_device/tests/Cargo.lock",
    "examples/autoreply/Cargo.lock",
    "examples/template/Cargo.lock",
]


def change(path, pattern, replacement, at_least=1):
    file = ROOT / path
    text, count = re.subn(pattern, replacement, file.read_text("utf-8"), flags=re.M)
    if count < at_least:
        sys.exit(f"{path}: the version was not where it was expected")
    file.write_text(text, "utf-8")
    print(f"{path}: {count}")


def main():
    if len(sys.argv) != 3 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        sys.exit(__doc__)
    new, name = sys.argv[1], sys.argv[2].strip()
    if not name:
        sys.exit("Every release has a name.")
    manifest = (ROOT / "Cargo.toml").read_text("utf-8")
    old = re.search(r'^\[workspace\.package\][^\[]*?^version = "([^"]+)"', manifest, re.M | re.S)
    old = old and old.group(1)
    if not old or tuple(map(int, new.split("."))) <= tuple(map(int, old.split("."))):
        sys.exit(f"{new} does not come after {old}")
    was = re.escape(old)
    change("Cargo.toml", rf'(^\[workspace\.package\][^\[]*?^version = "){was}"', rf'\g<1>{new}"')
    for lock in LOCKS:
        # Velo's own crates have no source; a library may share the number.
        change(lock, rf'(^name = "velo[^"]*"\nversion = "){was}"(?!\nsource)', rf'\g<1>{new}"')
    change("packaging/linux/arch/PKGBUILD", rf"^pkgver={was}$", f"pkgver={new}")
    (ROOT / "packaging/release/CODE_NAME").write_text(name + "\n", "utf-8")

    notes = ROOT / f"packaging/release/plans/{new}.md"
    if not notes.exists():
        notes.write_text(
            f"# TODO: what this release is about, in a few words\n\n"
            f"Velo {new}, the {name} release.\n\n"
            "## New\n\n- TODO\n\n## Fixed\n\n- TODO\n\n"
            "## Updating\n\nVelo installed with Setup on Windows updates itself after you close its window. "
            "On Linux, click Update in Velo's sidebar. On a Mac, quit Velo from its icon in the menu bar "
            "and download the new version below.\n\n"
            "## Good to know\n\n- TODO: what has not been tried on a real WhatsApp account\n",
            "utf-8",
        )
    link = f"https://github.com/Ruchin-Audichya/velo/releases/tag/v{new}"
    day = date.today()
    heading = f"## [{new}]({link}) · {name} · {day.day} {day:%B %Y}\n\n- TODO\n\n"
    change("CHANGELOG.md", rf"^(?=## \[{was}\])", lambda _: heading)
    print(f"Velo {new} · {name}. Now write {notes.relative_to(ROOT)} and CHANGELOG.md.")


if __name__ == "__main__":
    main()
