---
project: PDF Tile Viewer
document_family: Post-2.0 / v2.1 candidate RFCs
language: English
date: 2026-07-10
status: Accepted 2026-12-28 (owner: "Approved as suggested", 2.2.0 item B1; the design points of § 7 were decided by the architect against the owner's philosophy and are open to the owner's veto)
baseline: PDF Tile Viewer 2.1.1 plus the unreleased 2.2.0 work
priority: 2.2.0 Tier B item B1
depends_on: RFC 002, RFC 016, RFC 025
---

# RFC 028 — File Picker Initial Directory Memory

## 1. Summary

Remember the parent directory of the last successfully opened PDF during the
current app session, and use it as the initial directory for the next
**Open PDF...** picker.

This is a convenience improvement. The default design should be memory-only so
it does not introduce persistent path privacy concerns.

## 2. Motivation

Users often open several PDFs from the same directory. Restarting the picker in
the last successful directory reduces repeated navigation without needing
persistent history.

## 3. Goals

- Store the last successful PDF parent directory in memory only.
- Use that directory as the next picker starting location when the platform
  picker API supports it.
- Update the remembered directory only after a successful document open.
- Preserve all current validation and password-protected PDF behavior.

## 4. Non-Goals

- Persisting the directory across app launches.
- Adding recent-file history.
- Adding global settings for picker behavior.
- Recording failed picker selections.

## 5. Proposed Behavior

The app should keep a session-scoped optional `PathBuf` for the most recent
successful PDF parent directory. Picker open should pass this path to the
native picker as the initial directory if the current picker crate supports
that option. If the directory no longer exists or the platform ignores the
hint, the picker should fall back to its current default behavior.

Drag/drop should not update this memory in the first implementation unless the
owner explicitly chooses that behavior. Keeping the first slice picker-only is
more predictable and avoids blending it with history semantics.

## 6. Acceptance / QA Checklist

- [ ] First picker open uses the platform default location.
- [ ] After opening a PDF, the next picker starts in that PDF's parent
      directory where supported.
- [ ] Failed opens do not update the remembered directory.
- [ ] Non-`.pdf` rejection does not update the remembered directory.
- [ ] Password cancellation does not update the remembered directory.
- [ ] The remembered directory is cleared when the app exits.
- [ ] No path is written to settings, logs, or release artifacts.

## 7. Design points decided 2026-12-28 (checked against "clean, safe, secure, robust, never confusing")

1. **One rule, stated in one sentence: the picker starts in the folder of the document you opened last.** The first draft (§ 5) left out documents opened by drag and drop (or any other way than the picker). That would make the rule "the folder of the last document you opened *with the picker*", which a person cannot predict. **So every successful open updates the memory, whatever the way** (picker, drop, a file handed to the app at start). One place does it: where an open ends in `Opened`. A document that opens only after the password was given counts; one whose password was cancelled does not (§ 6).
2. **Memory only, and not even a log line.** The folder is held in process memory, never written (settings, logs, error texts, test output), and is gone when the app exits. Nothing about it is shown in the interface.
3. **No test of the folder on our side.** A check that the folder exists could block the interface on an unreachable network share. The folder is **passed as a hint**; the platform picker ignores a folder that does not exist and starts where it always does. (A test must show that nothing in our code touches the file system for this.)
4. **Where the platform picker cannot honour the hint** (a sandbox that hands out its own paths, a picker without the option) the picker starts where it starts today. Nothing breaks and nothing is said.
5. **Release QA gets lines** (Linux and Windows: the next *Open PDF…* starts in the last document's folder; after a failed open and after a cancelled password it does not move; after a drop it follows the dropped document). The CHANGELOG line is written only after the owner's check on Windows (the platform picker differs).

