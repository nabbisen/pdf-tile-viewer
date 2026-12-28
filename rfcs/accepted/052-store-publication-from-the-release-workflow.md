---
project: PDF Tile Viewer
document_family: 2.2 RFCs
language: English
date: 2026-12-26
status: Accepted 2026-12-26; implemented 2026-12-27 (`5491a53`), reviewed 2026-12-27, NOT yet proven (the Windows rehearsal of the scripts and the owner's first tag are the proofs) (owner: D1–D6 "as recommended", with the philosophy check of § 9a, which corrects one of the recommendations: R2)
baseline: PDF Tile Viewer 2.1.1; RFC 036 (release hardening), RFC 047 (MSIX validation)
depends_on: DEC-001 (the owner tags and publishes), RFC 036 § 5.2/§ 5.4a/§ 5.7, RFC 047
origin: Owner, 2026-12-26: a pioneer team's letter on publishing to the Microsoft Store from CI; the owner created the GitHub environment `microsoft-store` with its five secrets
---

# RFC 052 — The Tag Prepares the Store Submission, After the Checks

## 1. Summary

Today the owner **uploads the MSIX to Partner Center by hand** (RFC 047). This RFC lets the pushed tag also **prepare the Store submission** — package uploaded into a draft — **after read-only checks and before the GitHub Release is published**, so that a mistake in the Store's credentials, the app identity or a pending draft is found before anything irreversible happens. **The owner's last click stays the owner's** in this first slice (§ 9a R2): the draft is finished and submitted in Partner Center. The owner's authorization stays what it is (DEC-001: the owner says "authorized" for the version and pushes the tag). Until the owner switches it on, **the Store jobs do nothing and the tag run behaves as it does today, except for R3**.

## 2. What exists (verified 2026-12-26)

`release.yml` (tag push → `verify-tag`, `licences`, builds, `source`, `release`; manual = build-only), `msix-store.yml` (after a successful Release by `workflow_run`, on a published release, or by hand; builds and checks the MSIX; QA copy on request; never uploads), `prepare-release.yml` (never tags). The GitHub environment `microsoft-store` exists with five secrets (names: `AZURE_AD_TENANT_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, `AZURE_AD_APPLICATION_SECRET`, `SELLER_ID`, `STORE_PRODUCT_ID`), **a tag-only deployment rule, set 2026-12-26 by the architect on the owner's explicit authorization** (pattern `[0-9]*.[0-9]*.[0-9]*`, type tag; read back; the five secrets before and after: 5 and 5; before it, the environment had none), and **no workflow names it**. No repository variable exists.

## 3. Design

1. **Environment rule first (D6, owner).** `microsoft-store` accepts deployments from tags only; **no workflow names the environment before the architect has read the rule back (read-only) and said so.** The rule is **proved**, not trusted (§ 9a R6).
2. **One workflow, started by the tag (D4).** The MSIX is built in a job of `release.yml`, through a reusable workflow (`workflow_call`) that `msix-store.yml` also uses for the manual start and the QA package; `msix-store.yml` loses its automatic triggers (`release: published`, `workflow_run`), so no MSIX is built twice. The artifact names (`pdf-tile-viewer-msix`, `…-QA`) and RFC 047's checks stay.
3. **`store-check` (read-only), before `release`.** Tag runs only; stable versions only (no `-alpha`, `-beta`, `-rc`: a pre-release never reaches the Store); only if the repository variable `STORE_PUBLISH` is `true` (D3). It refuses an empty credential **by name**, signs in, finds the app by the Store ID, and **fails if a submission is pending** (the other team reports that publishing deletes a pending draft). It publishes nothing. The decision "is the Store on for this tag?" is made **once, in `verify-tag`** (output `store`), which writes the plain line; when it is off, `store-check` and `publish` are **skipped** (so they never name the environment or read a secret on a manual run or a pre-release), and `release` accepts a skipped `store-check` only in that case, by an explicit condition without `always()` (as built and reviewed 2026-12-27; this replaces the earlier wording "passes with a notice").
4. **`publish` after `release`** (a Store draft never exists without its GitHub Release): uploads the MSIX built **in the same run** into a **draft that is not committed** (§ 9a R2), reads the draft back and checks it holds this version's package, and says in plain words what the owner does next. Messages say which side of any commit a failure is on.
5. **The Store CLI is installed at a fixed version with its SHA-256 kept in the repository** (the `ci/tool-checksums.txt` pattern), over https, and unpacks nothing on a mismatch. The Store credentials reach programs only as environment variables; no step prints the Store's answers whole; any upload address is masked.
6. **Every manual run is a rehearsal and never reaches the Store**: the environment rule keeps secrets from non-tag runs; the Windows path is rehearsed on a Windows runner against a fake Store CLI and a fake upload every time.
7. **Tests of the workflow's structure by mutation** (as `ci/*-self-test.sh`): a Store job that can run on a manual run; a pre-release that can reach a Store job; a Store job that stops needing a check; `secrets.` of the environment used anywhere but `store-check` and `publish`; a new trigger on a job that holds the environment; an `always()` on a gate — each caught.
8. **"What's new" and the commit by CI are a later slice (D5, § 9a R2):** a new submission copies the previous listing; automating the listing text and the commit belongs together and comes after one successful draft.
9. **Pinned actions; no new write scope** on the repository beyond what `release.yml` already has.

## 4. What this does not change
DEC-001; the signing situation (the Store re-signs; our archives stay unsigned); `prepare-release.yml`; that the dev team never pushes a tag, never runs `release.yml` with one, and never receives a secret value.

## 5. Risks and what bounds them
- A wrong credential or an expired application key: found by `store-check` before anything is published. A pending draft: found by `store-check`; nothing is deleted. A change in the Store CLI's behaviour: the CLI is pinned, the rehearsal runs fakes, and the first real run is a tag with the owner present.
- The first real draft is the first real proof of `publish`; `STORE_PUBLISH` stays unset until the owner chooses.

## 9a. Philosophy check (architect, 2026-12-26, on the owner's "as recommended")

Each decision was read against "clean, safe, secure, robust, sophisticated; never confusing". **One recommendation was wrong and is corrected (R2).**

- **R1 (D1, D3) — the authorization names the channels.** A permanent `STORE_PUBLISH=true` would let a stable tag reach the Store without the owner thinking of it. Therefore: `verify-tag` writes one plain line into the run's log and summary ("Store: on/off for this tag; no draft pending"), and **my readiness check states, before the owner authorizes, the three facts read-only: the tag rule, the variable, the pending-draft state.** The owner's words authorizing the version name what it will do ("GitHub Release; Store draft: on/off"). For a release that must not reach the Store, the owner sets the variable to `false` before the tag.
- **R2 (D5) — correction of my own recommendation.** I recommended that the owner keep writing the listing text in Partner Center "as today" **and** that CI commit the submission. These cannot both hold: once CI commits, the owner has no window to edit the listing, and since a submission copies the previous one, **the Store page would show the previous version's "What's new"** — a confusing page for users. First slice therefore: **CI prepares the draft (`--noCommit`) and the owner finishes the listing and submits in Partner Center.** The next tag's `store-check` fails while that draft is still pending, with a message that says what to do ("A Store draft is still pending. Submit it or delete it in Partner Center, then rerun this job. Nothing was published."). The CLI's exact behaviour of "no commit" and of an existing draft is **verified from the CLI's own help and a rehearsal**, not from the other team's letter. If the owner prefers CI to commit, the "What's new" step comes first (own decision).
- **R3 (D2, D4) — one complete rehearsal; a flake can block, never half-publish.** `release` needs the MSIX build and `store-check` in addition to today's jobs, so a Windows packaging failure is found **before** the GitHub Release exists (today it is found after). With the switch off this is the only change of the tag run; a flaky runner is answered by rerunning the failed job. *If the owner prefers the Release not to depend on the MSIX, say so in the review record.*
- **R4 (all Store jobs) — failures speak plainly and name the safe action;** every message begins with what did and did not happen ("Nothing was published.").
- **R5 (secrets) — least reach:** the five secrets only on the environment; only `store-check` and `publish` name it; the mutation test of § 3.7 enforces it; no job summary or log line contains the Store's answers, the Store ID, the Seller ID or an upload address.
- **R6 (D6) — proof without a branch:** the working model has no branches, so the negative proof is **a manual run on `main` of a probe workflow** that names the environment, reads no secret and must be refused by the rule; the positive proof is the **first tag**, where `store-check` runs before anything is published and fails safely if the rule's pattern were wrong. The pattern is the project's tag shape; the Store jobs additionally exclude pre-releases by their own `if`. Clean-up of the refused run's deployment records is the owner's, optional.
- **R7 — the Store CLI is a new tool in the supply chain:** its version is chosen from the vendor's releases at implementation time (the other team used `v0.4.5`; **not assumed**), its hash checked three ways before it is recorded, its licence noted; it is not shipped and not in the app's dependencies (`cargo tree -p app` unchanged).
- **R8 — documentation:** RFC 047's sentence "uploading stays manual" is amended; `release-qa.md` and `dev.md` describe the new order, the owner's remaining steps, the variable, and what to do on each failure.

## 6. Plan
Handoff `rfcs/handoffs/release-2.2.0/052-store-draft-from-the-tag.md`, started only after the architect has read the environment rule back. A readiness check of mine includes the three read-only facts (R1). No tag is made by anyone but the owner.

**Follow-ups reviewed 2026-12-27 (`.git-exclude/reviewed/052-follow-ups-review-2026-12-27.md`; `5a6907a`, `6e7498f`).** The Windows rehearsal of the scripts runs and passes on `windows-latest` (44 cases) and the real CLI is rehearsed against the telemetry file. From the CLI's source (v0.4.5, checked by the architect): with its default, every event carries the seller id; the scripts therefore write `{"TelemetryEnabled":false}` into `%LOCALAPPDATA%\Microsoft\MSStore.CLI\telemetrySettings.json` **before** `reconfigure`. Not verifiable: the receiver's address, what the Application Insights library adds itself, and that no event is sent. The two conditions for switching `STORE_PUBLISH` on are met; the real Store path remains unproven until the first stable tag with the variable set.

