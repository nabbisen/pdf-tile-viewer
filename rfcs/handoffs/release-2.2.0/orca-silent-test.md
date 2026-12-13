# 2.2.0 — first task: can Orca be tested silently, with no effect on the owner's session?

Owner request (2026-12-12): "I want it if available and reasonable." The 2.1.0 attempt (`settings-accessibility-check.md`, Step 3)
could not show silence or isolation without starting Orca and stopped there. This handoff is that question, asked properly. Plan:
`.git-exclude/plans/release-plan-2.2.0.md` § 5. The keyboard work of 2.2.0 (tiles, scrolling, search navigation) is mostly about what a
screen reader says, so this comes first.

## What "reasonable" means (stop and report "not reasonable" if any of these fails)

- **Nothing audible** on the owner's machine, at any moment. Proof, not belief (below).
- **Nothing of the owner's changes**: not their Orca or speech-dispatcher settings, not their dconf/GSettings (including
  `org.gnome.desktop.a11y.applications screen-reader-enabled`), not their session bus, not their audio sinks.
- **No install** (check presence only; if something is missing say which package, the owner installs it) and no change to the project's
  product code.
- **No more than a small script** (about 100 lines of shell/Python) for the whole method. A bigger method is the answer "not reasonable".
- No window in Part B1 and none in B2 without the owner's explicit "go" (a window opens on the owner's display).

## Rules (as before)

Files stay inside the project: work folder `.git-exclude/tmp/orca-silent/` only (inside the existing `tmp/`, removed at the end; record
the entries of `.git-exclude/tmp/` first). Reports in `.git-exclude/review-request/220-orca-silent/`. The owner's real settings
(`~/.config/pdf-tile-viewer`, Orca, speech-dispatcher, dconf) are never read for writing and never started against. One app instance, no
loops, never re-send a key, abort on the first anomaly (the first failure is the diagnosis). If a command is refused by the permission
check, stop and report the command and the refusal. No commit, no push, no tag.

## Part A (no window, 10 minutes): the GUI tool's PDFium pin

`.git-exclude/tools/gui-session/fixtures.sh` still names `chromium/7920` and records the 7920 library's checksum, so `fixtures.sh verify`
reports one difference. Update it to `chromium/8206` as `ci/fetch-pdfium.sh` and `ci/pdfium-checksums.txt` have it (git-excluded tool;
the checksums it records come from the verified archive, not from a file you happened to have). Run its self-tests and `verify`.

## Part B1 (no window): can the isolated stack be started, silent and separate?

Question: can Orca run **against a private session bus and private configuration directories**, with speech sent nowhere audible, and
write what it would say to a log file?

Record first (read-only) the owner's state, to compare at the end: `gsettings get org.gnome.desktop.a11y.applications
screen-reader-enabled`, the list of running `orca`, `speech-dispatcher` and `sd_*` processes, `pactl list short sink-inputs` (or the
audio server's equivalent), the session bus address, the checksums of the owner's Orca and speech-dispatcher config files (not their
contents).

Then, in the work folder, find out by reading documentation and the programs' own `--help` (and the `speech-dispatcher` module list
under `/usr/lib/speech-dispatcher-modules/`, the `AudioOutputMethod` values of its configuration):
1. a **private bus**: `dbus-run-session` (present) with `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME` and
   `XDG_RUNTIME_DIR` in the work folder, so that `dconf`, `at-spi-bus-launcher` and the registry start inside it. Is the AT-SPI launcher
   installed (look for `at-spi-bus-launcher` under `/usr/lib` and `/usr/libexec`)? Does it start on the private bus?
2. **speech without sound**: which `AudioOutputMethod` or output module of speech-dispatcher discards, or writes to a file, instead
   of playing (report what exists; do not assume one); a private speech-dispatcher configuration in the work folder that selects it;
   and Orca's own log of what it speaks (`orca --help`: `--debug-file`, debug level; a plain log line per spoken string is what is wanted).
3. **proof of silence**: during the whole run no new sink input appears in the audio server, no process of the owner's session changes,
   and the owner's state recorded above is **equal** at the end. If you cannot demonstrate silence by such a check, that is "not
   reasonable"; do not run Orca.
4. **a source of speech without a window**: something that exposes accessible objects on the private bus without opening a window on the
   owner's display (a tiny script using the AT-SPI registry to emit a focus event, or any other way you can name). If none exists, say so
   and go to B2 as the first thing that needs a window.

Run it only as far as 1–3 are shown to hold. Report what holds, what does not, and the script (as a file in the report folder).

## Part B2 (a window: only after the owner's "go" in the gate line below)

If B1 holds: one English session of the 2.1.1 build (`fixtures.sh add-build` of the commit named in the gate line), the app started on the
**private** bus (pass the private bus address and the isolated XDG directories as the tool does for the app), Orca on the same private
bus. Repeat moments 2–6 of the Settings accessibility check (`settings-accessibility-check.md`): open Settings, move through the controls,
open the reset question, Escape twice. After each step record the lines Orca's log shows as spoken, next to the tree snapshot of that
step. Known: Orca cannot inject its own navigation keys on this Wayland session; it needs none here, because the tool moves focus. If
Orca does not speak at all, say that and show its log, not a guess.

Questions to answer from the log: is the group's help text spoken once or on every radio? is the reset question spoken when focus is on
Cancel? are the control names and states spoken as the tree holds them? Anything the log shows that the tree does not predict.

## Out of scope

Voice choice and speech quality (the owner's ears), other screen readers (Narrator, VoiceOver), reading page content.

## Report

`.git-exclude/review-request/220-orca-silent/README.md`: Part A result; B1: what holds, what does not, the comparison of the owner's
state before and after (equal or not), the script; B2 only if it ran. End with a verdict in one word: **reasonable** (method works, with
the file), **not reasonable** (why), or **partly** (what works). Close: remove the work folder, record that `.git-exclude/tmp/` has its
earlier entries, nothing installed, nothing committed or pushed.

## Gate line

- 2026-12-13: Part A and B1 may start (no window). B2: not yet; the owner says "go" for one short window session, naming the commit.
