# RFC 051 spike S5 — the run on the owner's documents (done by the dev team, at the owner's request)

Governing: `rfcs/accepted/051-pdfium-process-isolation.md` § 12 (S5), `.git-exclude/reviewed/051-spike-s5-review-2026-12-27.md`, `.git-exclude/reviewed/052-follow-ups-review-2026-12-27.md`, and RFC 049 (the same run supplies its real-document numbers). Rules of the earlier handoffs hold: main only, no install, no tag or release action, no repository setting, no `/tmp`, scratch only below `.git-exclude/tmp/`, no write outside it except the one output folder named here. **This task changes no source file and makes no commit.**

## Why the dev team runs it now
The owner asked (2026-12-28) that the dev team or the architect run the S5 mode instead of the owner. The mode was built so that the person who starts it learns **only numbers, fixed words and system-call names**. That is why it can be handed over. It does not change the owner's rules: **nothing is copied, written, uploaded or looked at.**

## The folder
**The folder is named by the owner, in one of two places: in the message that hands you this file, or in the one-line file `.git-exclude/review-request/051-s5-real/folder.txt`** (the owner writes the path there; it is the only place the real path appears; read that one line and nothing else of the owner's folder). If neither names a folder, **stop and say so in the report; do not choose one.** Run on that folder and no other. Do not copy the path into any report; delete `folder.txt` when the run is finished (the architect does not need it).

## Addendum 2026-12-30 — the folder is a public set, named by the architect at the owner's request

The owner asked (2026-12-30) that the architect or the dev team proceed instead of the owner, simply. **`folder.txt` now exists and names `.git-exclude/tmp/s5-docs`: six public PDFs downloaded by the architect** (list, sources and checksums: `.git-exclude/review-request/051-s5-real/corpus.txt`; none is the owner's document). So: run on that folder as written below; the rules below stay **unchanged** (no listing of the folder, no reading of any file, numbers only, run once, no strace) because they are simple and keep the mode's guarantees the same for any later run on the owner's own folder. Two differences only: (1) the sanity-check "name parts" are `s5-docs`, `tmp` and the six file names of `corpus.txt` (counts must still be 0); (2) the path of the folder may be written in the report (it is public data). The folder's files stay where they are after the run; do not delete them (the architect needs them for any decision later); **do delete nothing else than `.git-exclude/tmp/051s5-owner`** as before. **The machine must be quiet** while the run takes tens of minutes: tell the owner in your first line of the report whether anything heavy ran. The owner's own folder is optional and later; this run does not need it.

## What you must not do (binding)
1. **Do not open, list, read, copy, move or inspect anything in the folder yourself.** No `ls`, `find`, `file`, `cat`, `head`, `stat`, no file manager, no PDF viewer. The program lists it; you do not. (A `--docs` argument that does not exist or is not a folder makes the program say so; that is all you need.)
2. **Do not print, paste or summarise anything from the folder in any file or report:** the real path, a name inside it, a count of files, a size. Write the folder as `<folder>` everywhere.
3. **Run the mode once.** No rerun, no variation of the options, no second folder, no `--s5-max-docs`. If it stops early, report why and the exit code; the architect decides about another run.
4. **Never use `strace`, `ltrace`, `gdb`, a debugger, `perf`, `bpftrace`, a packet capture or anything else that watches the run.** The mode names refused calls itself.
5. **No other heavy work on the machine while it runs** (no build, no test run, no CI wait that runs locally); the numbers are timings.
6. The crash gate stays as built: if the program says `REFUSED by the crash gate` (exit 86) or exits with another non-zero code, **stop, do not rerun, report the code and the output file as it is.**

## The run
From the project folder (this is the command of the S5 review, with `nice -n 19` and the folder):
```
test ! -e .git-exclude/tmp/051s5-owner && mkdir -p .git-exclude/review-request/051-s5-real && nice -n 19 cargo run --release -p pdf_engine --example sandbox_probe -- --pdfium-probe --world .git-exclude/tmp/051s5-owner --s5 --docs <folder> > .git-exclude/review-request/051-s5-real/output.txt 2> .git-exclude/review-request/051-s5-real/progress.txt
```
Before it: record `nproc`, `cat /proc/loadavg`, and `coredumpctl list --no-pager --no-legend sandbox_probe | wc -l`. After it: the same three, the exit code, the start and end time (the duration is all you report about time), and that `.git-exclude/tmp/051s5-owner` no longer exists (if it exists because the run was interrupted, remove **that folder only**). The run can take tens of minutes and prints progress lines on standard error (to `progress.txt`); do not shorten it.

## Two sanity checks that do not look at any document
- The output holds **no `/` character, no `.pdf`, no part of the folder's path or name** (check with `grep -c` for each of those; the folder's name parts are known to you from the message that named it; report the **counts only**, which must be 0).
- `progress.txt` holds only lines of the form `measuring document N of M` and the word `done` (check by pattern; report the count of lines that do not match, which must be 0).
If either check fails: **do not hand the output file on, do not read it further**, delete neither file, and report the counts; this would be a defect of the mode.

## Report
`.git-exclude/review-request/051-s5-real/README.md`, short, facts only: the command as run (with `<folder>`), start/end/duration, exit code, `nproc` and the load averages before and after, the dump counts before and after, the two sanity-check counts, whether the scratch world is gone, and the line count of `output.txt` and `progress.txt`. **No numbers from the output, no interpretation, no recommendation** (the architect reads `output.txt` himself). End with one line: what could not be tested and why.
