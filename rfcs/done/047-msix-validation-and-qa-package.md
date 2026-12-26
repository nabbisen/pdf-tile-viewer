---
project: PDF Tile Viewer
document_family: 2.1 RFCs
language: English
date: 2026-12-07
status: Implemented (v2.1.0)
accepted: 2026-12-07 (owner; the owner may amend the text)
baseline: PDF Tile Viewer 2.0.2
priority: v2.1 committed
depends_on: RFC 014, RFC 018, RFC 036 (§ 5.4a, workflow hardening)
origin: Owner request after 2.0.2: a CI that builds the `.msix` for Microsoft Store submission; the 2.0.2 Windows QA could not install the unsigned package (error `0x800B010A`)
---

# RFC 047 — MSIX Validation and QA Package

## 1. Summary

`msix-store.yml` already builds the Store package for every release. This RFC adds the
two things it lacks: **(1) a check that finds what Partner Center would reject before
the owner uploads**, and **(2) a clearly separate, installable QA package** so a
release candidate can be tried on a real Windows machine as an installed app.
Uploading to Partner Center stays a manual act.

> **Amended by RFC 052:** the tag run may now put its package into a Store *draft* (never committed or submitted;
> the owner finishes and submits in Partner Center), and `msix-store.yml` is now only the manual start of the
> reusable `msix-build.yml`. The rest of this RFC (the checks and the QA package) stands.

## 2. What exists (2.0.2, verified)

On every successful *Release*, a manual dispatch, or a manually published release:
Windows binary, bundled PDFium and VC++ runtime DLLs, staging by `ci/stage-msix.sh`
(version `X.Y.Z.0`, checked against Cargo), PDFium bind smoke test, `makeappx pack`,
artifact `pdf-tile-viewer-msix` (14 days). Signing runs only if two repository secrets
exist (they do not); Partner Center re-signs Store submissions.

Gaps seen in practice: the unsigned package cannot be installed for QA, so QA ran the
unpacked files (not the package as installed); and nothing checks the package against
the Store's technical requirements until the owner uploads it.

## 3. Design

### 3.1 Pre-submission validation (report first, then enforce)

1. A **probe step** records whether the hosted Windows runner has the Windows App
   Certification Kit (`appcert.exe` under `Windows Kits\10\App Certification Kit`) and
   what the SDK offers (first handoff task; its result is written into this RFC's
   status note). Whether the runner ships the Kit is **not known** at the time of
   writing.
2. If the Kit is available: run its tests on the built package, upload the report as
   an artifact, and mark the step **report-only** for one release. After a release in
   which it ran without false alarms, the architect proposes making it blocking
   (owner decides; recorded in `dev.md`).
3. The script is not only a fallback: it **always runs and blocks** (it is deterministic; clarified in the S3c handoff), and the Kit check, when present, stays report-only. The script in `ci/` checks the **documented static
   requirements** that can be verified without the Kit: manifest identity, version
   rule `X.Y.Z.0`, required logo sizes and files present, declared capabilities limited
   to `runFullTrust` (what the manifest has today), no file outside the package root,
   no debug-only DLLs. The Kit-based check is then listed as manual in the release QA.
   (The RFC does not install the Kit from the internet in CI.)

### 3.2 QA package (separate, never released)

A `workflow_dispatch` boolean input `qa_package` (default **off**). When on:

- The run creates a **throw-away self-signed certificate** in the runner's user store
  (`New-SelfSignedCertificate`, code-signing EKU, **subject equal to the manifest's
  `Publisher`**, validity 7 days). The private key never leaves the runner: it is not
  exported and not stored in any secret. The public `.cer` is exported.
- It signs a **copy** of the package with `signtool` using the certificate from the
  store, and uploads one artifact, `pdf-tile-viewer-msix-QA`, containing
  `pdf-tile-viewer-<version>-QA.msix` and `pdf-tile-viewer-QA.cer`, retention 7 days.
- The step set for this path is **separate** from the release path: the unsigned
  package that goes to Partner Center is built exactly as today and uploaded as
  `pdf-tile-viewer-msix`; the QA artifact can never be produced by the automatic
  triggers and is never attached to a GitHub Release.
- The job summary prints the QA install steps (§ 3.3) and a warning that the package is
  for testing only.

### 3.3 Documented QA install steps (in `release-qa.md`)

1. Download the QA artifact. 2. As administrator: import the `.cer` into
**Trusted People** (`Import-Certificate -CertStoreLocation Cert:\LocalMachine\TrustedPeople`),
**not** into Trusted Root. 3. Double-click the `.msix` (App Installer). 4. After QA:
uninstall the app and remove the certificate from Trusted People (the commands are
given). The QA package has the same package identity as the Store app, so it replaces
a Store installation on that machine; the document says so.

### 3.4 Not in this RFC

Automatic upload or submission to Partner Center (it needs long-lived credentials in
the repository and removes the human step of DEC-001); ARM64 packages; a packaged
Store *listing* (text and screenshots stay manual); winget.

## 4. Compatibility and versioning

Minor release by the project's rule (a new packaging capability); no change to the
product. The release path and artifact names stay as they are.

## 5. Risks

| Risk | Severity | Mitigation |
|---|---:|---|
| A QA package is mistaken for a release | Medium | Different artifact name and file suffix, default off, short retention, never attached to a Release, a banner in the job summary |
| A user trusts a certificate and forgets it | Medium | Trusted People only (not Root), 7-day validity, removal commands in the doc; the key never leaves the runner |
| The Kit is absent or flaky on the runner | Medium | Probe first; report-only before blocking; static checks as fallback |
| Workflow change | Medium | `actionlint` in CI; pinned actions; the dry-run rule of `dev.md` (a dry run on a throw-away repository before the release, authorized by the owner) |

## 6. Tests and acceptance

CI: a dispatch run with `qa_package` off is byte-for-byte the same flow as today
(artifact name, version check). A run with it on yields the QA artifact; `signtool
verify /pa` fails on the unsigned package and succeeds after the certificate is
trusted on a test machine. Owner: installs the QA package on the Windows test machine
by the steps in § 3.3 and removes it again. The Kit report (or the static-check
report) is attached to the release candidate's readiness check. Docs (`dev.md`,
`release-qa.md`) and CHANGELOG updated.

## 7. Dry-run record (2026-12-08, throw-away repository, tag `2.1.0-rc.3`)

The probe question of § 3.1 is answered by the first real run (runner image `20261129.326.1`, Windows Server 2025):

- **The Windows App Certification Kit is on `windows-latest`** (Kit version `10.0.26100.9457`; SDKs 10.0.14393 … 10.0.26100). `appcert.exe reset` and `appcert.exe test -appxpackagepath … -reportoutputpath …` ran without an interactive session and produced the report. The Kit step stays report-only.
- **The static check (blocking) ran on Windows without false alarms.** The report-only check of the unpacked package raised one false alarm (`[Content_Types].xml`, which `makeappx unpack` does not write); fixed in `b891fcd`.
- **The Kit's overall result for the 2.1.0 package is WARNING**, with two FAIL tests and one WARNING test (details for the architect's decision, not blockers by themselves):
  1. *Platform appropriate files* — FAIL: the manifest's `Identity` has no `ProcessorArchitecture` (= neutral) while every binary is x64-only. A proposed change (add `ProcessorArchitecture="x64"`) is with the owner; Partner Center's acceptance of an x64 package over earlier neutral ones is to be seen at upload.
  2. *Blocked executables* — FAIL: references to `CreateProcessW`, `cmd.exe` in the application and `CDB`/`Reg` in `pdfium.dll` (standard-library process APIs and PDFium strings; no call path of ours launches them). Informational.
  3. *DPI awareness* — WARNING: the Kit finds no DPI-awareness declaration in the executable's manifest (the toolkit sets awareness at run time; the owner's Windows QA showed no blurring).
- **The QA-package path works end to end on the real runner.** The throw-away certificate (Subject = the manifest's Publisher, code-signing EKU, 7 days, non-exportable key) signed a copy; `signtool verify /pa` failed on the unsigned original ("No signature found") and on the signed copy before trusting ("terminated in a root"), and **succeeded after trusting the public certificate in Trusted People alone** — no Root store is needed, so the Root fallback was removed from the workflow. The artifact held exactly the QA `.msix` (with `AppxSignature.p7x`) and the public `.cer`. Whether Windows App Installer installs it on a real machine is the owner's check (§ 3.3).

### 7.1 Build-only run in this repository (2026-12-11, `3223efc` "Prepare release 2.1.0")

Store run 48743728152 (manual, `qa_package=true`), runner image `20261129.326.1`:

- **Probe:** the Kit is PRESENT (`10.0.26100.9457`); SDKs 10.0.14393 … 10.0.26100. The probe question of § 3.1 is answered twice now.
- **Kit result: WARNING**, 24 tests, 22 PASS. *Platform appropriate files* now **passes** (item 1 above, fixed by
  `ProcessorArchitecture="x64"`). Items 2 (*Blocked executables*, FAIL, marked optional by the Kit) and 3 (*DPIAwarenessValidation*,
  WARNING) are unchanged and remain informational. The Kit step stays report-only (§ 3.1.2): this is its first release.
- **Static check** passed on the staged root and, report-only, on the unpacked package.
- **QA package:** signed and `signtool verify /pa` passed after trusting in Trusted People only.
- **Found in the inspection, fixed before the release:** the package carried all ten files of Visual Studio's runtime folder,
  twice, while the licences notice named three, and it had no `LICENSE` or `NOTICE` although its licences file refers to them.
  The workflow now bundles exactly `vcruntime140.dll`, `vcruntime140_1.dll` and `msvcp140.dll` at the root (the executable
  imports the first two; `pdfium.dll` imports none) and fails on any other DLL; `ci/stage-msix.sh` adds `LICENSE` and `NOTICE`.
  The notice also names the runtime folder of the building Visual Studio installation (the runner has Visual Studio 2026,
  not 2022 as the notice said) and cites both redistribution pages. The Store run is repeated on the final commit.
