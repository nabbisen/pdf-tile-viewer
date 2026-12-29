#!/usr/bin/env bash
# Self-test for ci/pdfium-pin.sh (RFC 054 § 3): the agreement check blocks, the age note never does.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REAL_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
# shellcheck source=ci/self-test-fixture.sh
source "${SCRIPT_DIR}/self-test-fixture.sh"

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
WORK="$(mktemp -d "${TMP_PARENT%/}/pdfium-pin-self-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT
die() { echo "ERROR: $*" >&2; exit 1; }
pin() { bash "${SCRIPT_DIR}/pdfium-pin.sh" "$@"; }

# ── check: the five places and the checksums ───────────────────────────────────────────────────────────
FILES=(ci/fetch-pdfium.sh ci/package-linux.sh .github/workflows/ci.yml .github/workflows/release.yml .github/workflows/msix-build.yml ci/pdfium-checksums.txt)
copy_tree() {
    local d="$1" f; rm -rf "${d:?}"
    for f in "${FILES[@]}"; do mkdir -p "${d}/$(dirname "${f}")"; cp "${REAL_ROOT}/${f}" "${d}/${f}"; done
}
check_in() { PDFIUM_PIN_ROOT="$1" pin check; }

run_expect_ok "the real repository: the pin agrees in five places, with its checksums" pin check
T="${WORK}/t"; copy_tree "${T}"
run_expect_ok "an untouched copy" check_in "${T}"
PIN="$(sed -n 's/^PDFIUM_RELEASE_TAG="\([^"]*\)".*$/\1/p' "${T}/ci/fetch-pdfium.sh" | head -1)"
[[ "${PIN}" =~ ^chromium/[0-9]+$ ]] || die "could not read the pin of the copy"

for f in ci/fetch-pdfium.sh ci/package-linux.sh .github/workflows/ci.yml .github/workflows/release.yml .github/workflows/msix-build.yml; do
    copy_tree "${T}"; sed -i "s#chromium/[0-9][0-9]*#chromium/9999#" "${T}/${f}"
    run_expect_fail "one place edited: ${f}" "${f}" check_in "${T}"
done
copy_tree "${T}"; sed -i 's#^PDFIUM_RELEASE_TAG="[^"]*"#PDFIUM_RELEASE_TAG="chromium/8206; echo hi"#' "${T}/ci/package-linux.sh"
run_expect_fail "a pin of another form" "ci/package-linux.sh has no PDFium pin of the form chromium/<number>" check_in "${T}"
copy_tree "${T}"; sed -i '/pdfium-win-x64.tgz/d' "${T}/ci/pdfium-checksums.txt"
run_expect_fail "a checksum line of the pin missing" "no checksum for ${PIN} pdfium-win-x64.tgz" check_in "${T}"
copy_tree "${T}"; sed -i "s#${PIN}#chromium/1#" "${T}/ci/pdfium-checksums.txt"
run_expect_fail "checksums of another release only" "no checksum for ${PIN}" check_in "${T}"
copy_tree "${T}"; rm "${T}/.github/workflows/msix-build.yml"
run_expect_fail "a place missing altogether" "MISSING .github/workflows/msix-build.yml" check_in "${T}"
copy_tree "${T}"; sed -i 's/$/\r/' "${T}/ci/fetch-pdfium.sh" "${T}/.github/workflows/ci.yml" "${T}/ci/pdfium-checksums.txt"
run_expect_ok "the same pin with Windows line endings in three of the files" check_in "${T}"

# ── age: fake API answers, a fixed "today" (2026-12-29) ────────────────────────────────────────────────
export PDFIUM_PIN_NOW=2026-12-29
api() {  # api <dir> <pin-tag> <pin-date> <latest-tag> <latest-date>
    mkdir -p "$1"
    printf '{"tag_name":"%s","published_at":"%s"}\n' "$2" "$3" > "$1/pin.json"
    printf '{"tag_name":"%s","published_at":"%s"}\n' "$4" "$5" > "$1/latest.json"
}
age_in() { PDFIUM_PIN_API_DIR="$1" pin age; }
out_of() {  # out_of <dir>: stdout+stderr of the age mode; the exit status must be 0
    local out; out="$(PDFIUM_PIN_API_DIR="$1" pin age 2>&1)" || die "the age mode exited non-zero ($1): ${out}"
    echo "${out}"
}
expect_has()  { [[ "$2" == *"$1"* ]] || die "expected '$1' in: $2"; echo "ok: $3"; }
expect_lacks() { [[ "$2" != *"$1"* ]] || die "did not expect '$1' in: $2"; echo "ok: $3"; }

api "${WORK}/a20" "${PIN}" 2026-12-09T10:00:00Z chromium/8230 2026-12-23T11:30:57Z
o="$(out_of "${WORK}/a20")"
expect_has "PDFium pin ${PIN} (2026-12-09), 20 days old; latest chromium/8230 (2026-12-23)" "${o}" "20 days: the summary line"
expect_lacks "::warning::" "${o}" "20 days: no warning"

api "${WORK}/a56" "${PIN}" 2026-11-03T10:00:00Z chromium/8230 2026-12-23T11:30:57Z
o="$(out_of "${WORK}/a56")"; expect_has "56 days old" "${o}" "56 days: the line"; expect_lacks "::warning::" "${o}" "56 days: no warning yet (older than 56 is the rule)"

api "${WORK}/a57" "${PIN}" 2026-11-02T10:00:00Z chromium/8230 2026-12-23T11:30:57Z
o="$(out_of "${WORK}/a57")"
expect_has "::warning::" "${o}" "57 days and a newer release: a warning"
expect_has "${PIN} (2026-11-02)" "${o}" "the warning names the pin and its date"
expect_has "chromium/8230 (2026-12-23)" "${o}" "the warning names the newer release and its date"
expect_has "deliberate act" "${o}" "the warning says that updating is a deliberate act"

api "${WORK}/a57n" "${PIN}" 2026-11-02T10:00:00Z "${PIN}" 2026-11-02T10:00:00Z
o="$(out_of "${WORK}/a57n")"; expect_has "57 days old" "${o}" "57 days, no newer: the line"; expect_lacks "::warning::" "${o}" "57 days and nothing newer: no warning"

api "${WORK}/a-inj" "${PIN}" 2026-11-02T10:00:00Z 'chromium/8230::error::x' 2026-12-23T11:30:57Z
o="$(out_of "${WORK}/a-inj")"
expect_lacks "::warning::" "${o}" "a malformed latest tag: no warning"; expect_lacks "::error::" "${o}" "a malformed latest tag is not printed into a workflow command"
expect_has "::notice::" "${o}" "a malformed latest tag: a notice, exit 0"

api "${WORK}/a-badpin" 'chromium/8206"x' 2026-11-02T10:00:00Z chromium/8230 2026-12-23T11:30:57Z
o="$(out_of "${WORK}/a-badpin")"; expect_lacks "::warning::" "${o}" "a malformed answer for the pinned release: no warning"; expect_has "::notice::" "${o}" "...a notice"

api "${WORK}/a-baddate" "${PIN}" 'yesterday-ish' chromium/8230 2026-12-23T11:30:57Z
o="$(out_of "${WORK}/a-baddate")"; expect_lacks "::warning::" "${o}" "a malformed date: no warning"; expect_has "::notice::" "${o}" "...a notice"

mkdir -p "${WORK}/a-empty"
o="$(out_of "${WORK}/a-empty")"; expect_has "could not be read" "${o}" "no answer (API error): the summary says so"; expect_lacks "::warning::" "${o}" "...and there is no warning"
mkdir -p "${WORK}/a-junk"; echo '<html>rate limited</html>' > "${WORK}/a-junk/pin.json"; echo '<html>' > "${WORK}/a-junk/latest.json"
o="$(out_of "${WORK}/a-junk")"; expect_lacks "::warning::" "${o}" "an answer that is not JSON: no warning, exit 0"

# the summary line goes to the job summary when there is one
S="${WORK}/summary.md"; : > "${S}"
GITHUB_STEP_SUMMARY="${S}" PDFIUM_PIN_API_DIR="${WORK}/a20" pin age > /dev/null
grep -q -F "PDFium pin ${PIN} (2026-12-09), 20 days old" "${S}" || die "the summary line is not in GITHUB_STEP_SUMMARY"
echo "ok: the summary line is appended to GITHUB_STEP_SUMMARY"

run_expect_fail "an unknown mode" "usage: pdfium-pin.sh" pin nonsense
echo "pdfium-pin self-test passed"
