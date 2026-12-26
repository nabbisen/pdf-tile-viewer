#!/usr/bin/env python3
"""Helpers of the Store scripts (RFC 052). Standard library only.

Subcommands (each prints fixed words, never a value that came from the Store):

  app-state  <apps-get.json> <expected-store-id> <result-file>
      result file lines: id=same|different|missing, pending=yes|no|unknown
  draft-check <submission.json> <apps-get.json> <msix-file-name> <result-file>
      result file lines: id=yes|no, status=<known Store status>|none|unknown,
                         package=yes|no, pending=same|different|none
      The submission's upload address is a credential: a `::add-mask::` line for it is the only thing
      written to stdout.
  unzip <archive.zip> <destination>
      Extracts without the .pdb files; refuses any member that would leave the destination.

The CLI's JSON may be preceded by banner lines and may have CRLF line ends; the first JSON object that
starts a line is read. Keys are matched without regard to case.
"""

import json
import os
import re
import sys
import zipfile

KNOWN_STATUS = {
    "None", "Canceled", "PendingCommit", "CommitStarted", "CommitFailed", "PendingPublication",
    "Publishing", "Published", "PublishFailed", "PreProcessing", "PreProcessingFailed",
    "Certification", "CertificationFailed", "Release", "ReleaseFailed",
}


def load_object(path):
    with open(path, "rb") as handle:
        text = handle.read().decode("utf-8-sig", errors="replace")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    decoder = json.JSONDecoder()
    for match in re.finditer(r"(?m)^[ \t]*\{", text):
        try:
            value, _ = decoder.raw_decode(text, text.index("{", match.start()))
        except ValueError:
            continue
        if isinstance(value, dict):
            return value
    return None


def pick(obj, name):
    if not isinstance(obj, dict):
        return None
    wanted = name.lower()
    for key, value in obj.items():
        if isinstance(key, str) and key.lower() == wanted:
            return value
    return None


def text_of(value):
    return value.strip() if isinstance(value, str) else ""


def write_result(path, pairs):
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        for key, value in pairs:
            handle.write(f"{key}={value}\n")


def pending_id(app):
    """-> (state, id): state 'none', 'yes' or 'unknown'."""
    value = pick(app, "PendingApplicationSubmission")
    if value is None:
        return "none", ""
    if isinstance(value, dict):
        ident = text_of(pick(value, "Id"))
        return ("yes", ident) if ident else ("unknown", "")
    return "unknown", ""


def cmd_app_state(argv):
    path, expected, result = argv
    app = load_object(path)
    if app is None:
        write_result(result, [("id", "missing"), ("pending", "unknown")])
        return 3
    ident = text_of(pick(app, "Id"))
    if not ident:
        idword = "missing"
    elif ident.lower() == expected.strip().lower():
        idword = "same"
    else:
        idword = "different"
    state, _ = pending_id(app)
    write_result(result, [("id", idword), ("pending", state)])
    return 0


def cmd_draft_check(argv):
    sub_path, app_path, msix_name, result = argv
    sub = load_object(sub_path)
    if sub is None:
        write_result(result, [("id", "no"), ("status", "none"), ("package", "no"), ("pending", "none")])
        return 3
    url = text_of(pick(sub, "FileUploadUrl"))
    if url:
        sys.stdout.write(f"::add-mask::{url}\n")
        sys.stdout.flush()
    sub_id = text_of(pick(sub, "Id"))
    status = text_of(pick(sub, "Status"))
    if not status:
        status_word = "none"
    elif status in KNOWN_STATUS:
        status_word = status
    else:
        status_word = "unknown"
    has_package = "no"
    packages = pick(sub, "ApplicationPackages")
    if isinstance(packages, list):
        for item in packages:
            name = text_of(pick(item, "FileName"))
            state = text_of(pick(item, "FileStatus"))
            if name.lower() == msix_name.lower() and state != "PendingDelete":
                has_package = "yes"
    app = load_object(app_path)
    pending_word = "none"
    if app is not None:
        state, pid = pending_id(app)
        if state == "yes":
            pending_word = "same" if sub_id and pid == sub_id else "different"
    write_result(
        result,
        [("id", "yes" if sub_id else "no"), ("status", status_word), ("package", has_package), ("pending", pending_word)],
    )
    return 0


def cmd_unzip(argv):
    archive, dest = argv
    root = os.path.realpath(dest)
    os.makedirs(root, exist_ok=True)
    with zipfile.ZipFile(archive) as zf:
        members = [m for m in zf.infolist() if not m.filename.lower().endswith(".pdb")]
        for member in members:
            target = os.path.realpath(os.path.join(root, member.filename))
            if target != root and not target.startswith(root + os.sep):
                sys.stderr.write("store_tool: a member of the archive would leave the destination; nothing was kept\n")
                return 2
        for member in members:
            zf.extract(member, root)
    return 0


COMMANDS = {
    "app-state": (cmd_app_state, 3),
    "draft-check": (cmd_draft_check, 4),
    "unzip": (cmd_unzip, 2),
}


def main(argv):
    if len(argv) < 2 or argv[1] not in COMMANDS:
        sys.stderr.write("usage: store_tool.py app-state|draft-check|unzip ...\n")
        return 64
    func, count = COMMANDS[argv[1]]
    if len(argv) - 2 != count:
        sys.stderr.write(f"store_tool.py {argv[1]}: expected {count} arguments\n")
        return 64
    return func(argv[2:])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
