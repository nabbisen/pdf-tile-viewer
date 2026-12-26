---
project: PDF Tile Viewer
document_family: 2.2 RFCs
language: English
date: 2026-12-26
status: Proposed (waits for the owner's decisions D1–D6 in `.git-exclude/reviewed/omriss-release-pipeline-letter-review-2026-12-26.md`)
baseline: PDF Tile Viewer 2.1.1; RFC 036 (release hardening), RFC 047 (MSIX validation)
depends_on: DEC-001 (the owner tags and publishes), RFC 036 § 5.2/§ 5.4a/§ 5.7, RFC 047
origin: Owner, 2026-12-26: a pioneer team's letter on publishing to the Microsoft Store from CI; the owner created the GitHub environment `microsoft-store` with its five secrets
---

# RFC 052 — The Store Submission Is Made by the Tag, After the Checks

## 1. Summary

Today the owner builds nothing by hand but **uploads the MSIX to Partner Center by hand** (RFC 047). This RFC lets the pushed tag also submit the Store package, **after read-only checks, before the GitHub Release is published**, so that a mistake in the Store's credentials, the app identity or a pending draft is found before anything irreversible happens. The owner's authorization stays what it is (DEC-001: the owner says "authorized" for the version and pushes the tag); nothing is submitted without a tag. Until the owner switches it on, **nothing changes for anyone**.

## 2. What exists (verified 2026-12-26)

`release.yml` (tag push → `verify-tag`, `licences`, builds, `source`, `release`; manual = build-only), `msix-store.yml` (after a successful Release by `workflow_run`, on a published release, or by hand; builds and checks the MSIX; QA copy on request; never uploads), `prepare-release.yml` (never tags). The GitHub environment `microsoft-store` exists with five secrets (names: `AZURE_AD_TENANT_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, `AZURE_AD_APPLICATION_SECRET`, `SELLER_ID`, `STORE_PRODUCT_ID`), **no deployment rule**, and **no workflow names it yet**. No repository variable exists.

## 3. Design (as proposed; each point is a decision in the review record, D1–D6)

1. **Environment rule first (D6).** `microsoft-store` accepts deployments from tags only (the owner sets it; no workflow names the environment before). The rule is **proved** by a throw-away branch probe that reads no secret and is refused (the other team's method); not trusted from the setting alone.
2. **One workflow, started by the tag (D4).** The MSIX is built in a job of `release.yml` (through a reusable workflow so that `msix-store.yml` keeps the manual start and the QA package, and no MSIX is built twice). A `workflow_run` job cannot carry a tag rule (it runs on the default branch).
3. **`store-check` (read-only), before `release`.** On a tag only, a stable version only (no `-alpha`, `-beta`, `-rc`; a pre-release never reaches the Store), and only if the repository variable `STORE_PUBLISH` is `true` (D3). It refuses an empty credential **by name**, signs in, finds the app by the Store ID, and **fails if a submission is pending** (a pending draft would be deleted by the publish step, as the other team reports). It publishes nothing. With `STORE_PUBLISH` not `true` it passes with a notice, so the jobs that need it are not skipped.
4. **`publish` after `release`** (a Store submission never exists without its GitHub Release): uploads the MSIX built in the same run, commits the submission, reads the status itself with a time limit; fails on any failed status. Messages say which side of the commit a failure is on (before: rerun the job; after: look in Partner Center first).
5. **The Store CLI is installed at a fixed version with its SHA-256 kept in the repository** (`ci/tool-checksums.txt` pattern), over https, and unpacks nothing on a mismatch. The Store credentials go to the program as environment variables, never as text in a script.
6. **Every manual run is a rehearsal and never submits** (no secrets are reachable by the environment rule); the Windows path is rehearsed on a Windows runner against a fake Store CLI and a fake upload, every time.
7. **Tests of the workflow's structure with mutations** (we have `ci/*-self-test.sh` of that kind): a Store job that can run on a manual run, that stops needing a check, a pre-release that can publish, a permission wider than needed, a new trigger — each caught.
8. **"What's new" is not in the first slice (D5).** A new submission copies the previous listing; the owner keeps writing the listing text in Partner Center until a first CI submission has worked.
9. **Pinned actions, no new write scope** beyond what `release.yml` already has (the Store jobs need none on the repository).

## 4. What this does not change
DEC-001; the signing situation (the Store re-signs; our releases stay unsigned); the archives; `prepare-release.yml`; the rule that the dev team never runs `release.yml` with a tag and never sees a secret value.

## 5. Risks and what bounds them
- A wrong credential or an expired application key: found by `store-check` before anything is published.
- A pending draft: found by `store-check`; nothing is deleted.
- A Store-side change in the CLI's behaviour: the CLI is pinned; the rehearsal runs fakes; the first real run is a tag with the owner present.
- The first real submission is the first real proof of `publish`; that is why `STORE_PUBLISH` stays unset until the owner chooses.

## 6. Plan
After the owner's answers: a dev handoff for the workflow, the install script with its pin, the check and publish scripts with fakes and mutation tests, the documentation (`release-qa`, `dev.md`), and a readiness check of mine that includes the read-only environment check. No tag is made by anyone but the owner.
