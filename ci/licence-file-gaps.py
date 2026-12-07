#!/usr/bin/env python3
"""Report the crates of a cargo-about JSON result that have no readable licence file (RFC 046).

usage: licence-file-gaps.py CRATES.json RECORDED.txt [--section]

CRATES.json  output of `cargo about generate --format json`
RECORDED.txt ci/third-party-no-licence-file.txt (`<crate>  <reason>` lines, `#` comments)

A crate has no readable licence file when the licence entry it is listed under has no `source_path`:
the tool then fell back to the standard text of the declared licence (without a copyright line).
Exit 1, naming the crates, when such a crate is not recorded in RECORDED.txt. With --section the text
of the "crates without a licence file" section of THIRD-PARTY-LICENSES.txt is printed to stdout.
"""
import json
import sys


def recorded_names(path):
    names = {}
    with open(path, encoding="utf-8") as fh:
        for raw in fh:
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            name, _, reason = line.partition(" ")
            if not reason.strip():
                raise SystemExit("recorded crate without a reason: %r" % name)
            names[name] = reason.strip()
    return names


def gaps(result):
    """{crate name: sorted list of (version, authors tuple)} for crates without a readable licence file."""
    found = {}
    for lic in result.get("licenses", []):
        if lic.get("source_path"):
            continue
        for used in lic.get("used_by", []):
            crate = used["crate"]
            found.setdefault(crate["name"], set()).add(
                (crate["version"], tuple(crate.get("authors") or ()))
            )
    return {name: sorted(versions) for name, versions in found.items()}


def section(found):
    out = [
        "================================================================================",
        "Crates without a licence file of their own",
        "================================================================================",
        "",
        "The published packages of the crates below contain no licence file that could be",
        "read (or none in a standard form). Their licence is the one declared in their",
        "Cargo.toml and shown above; the text reproduced above is the standard text of that",
        "licence and carries no copyright line. The authors named in the crates' metadata are:",
        "",
    ]
    for name, versions in sorted(found.items()):
        authors = sorted({a for _, auth in versions for a in auth})
        out.append("  - %s %s: %s" % (name, ", ".join(v for v, _ in versions),
                                      "; ".join(authors) if authors else "(no authors stated)"))
    return "\n".join(out) + "\n"


def main(argv):
    flags = [a for a in argv if a.startswith("--")]
    args = [a for a in argv if not a.startswith("--")]
    if len(args) != 2 or set(flags) - {"--section"}:
        raise SystemExit(__doc__)
    with open(args[0], encoding="utf-8") as fh:
        result = json.load(fh)
    found = gaps(result)
    known = recorded_names(args[1])
    missing = sorted(set(found) - set(known))
    if missing:
        sys.stderr.write(
            "licence-file-gaps: crate(s) without a readable licence file that are not recorded in %s:\n" % args[1]
            + "".join("  %s %s\n" % (n, ", ".join(v for v, _ in found[n])) for n in missing)
            + "Record each with a reason (look at the crate's package and repository first).\n"
        )
        return 1
    if "--section" in flags:
        sys.stdout.write(section(found))
    else:
        sys.stderr.write("licence-file-gaps: %d crate(s) without a readable licence file, all recorded\n" % len(found))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
