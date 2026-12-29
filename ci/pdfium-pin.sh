#!/usr/bin/env bash
# The PDFium pin (RFC 054 § 3): that it is ONE pin, and when it has become old.
#
# Usage:
#   ci/pdfium-pin.sh check   no network, BLOCKING: the pin is written in five places and they must agree
#                            (ci/fetch-pdfium.sh, ci/package-linux.sh, and PDFIUM_RELEASE_TAG in ci.yml,
#                            release.yml, msix-build.yml), and ci/pdfium-checksums.txt has the five assets of it
#   ci/pdfium-pin.sh age     network, NEVER blocking: one summary line (pin and latest, their dates); a
#                            ::warning:: only when the pin is older than 56 days AND a newer release exists
#
# Environment (tests and CI):
#   PDFIUM_PIN_ROOT       repository root to read (default: the one this script is in)
#   PDFIUM_PIN_API_DIR    read the two API answers from <dir>/pin.json and <dir>/latest.json instead of GitHub
#   PDFIUM_PIN_NOW        "today" as YYYY-MM-DD (default: the clock)
#   GITHUB_STEP_SUMMARY   when set, the summary line is appended to it
#
# Text that comes from outside (tag names, dates) is checked against a strict pattern before it reaches a
# workflow command (::warning::); anything else is ignored with a notice.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${PDFIUM_PIN_ROOT:-$(cd "${SCRIPT_DIR}/.." && pwd)}"
REPO="bblanchon/pdfium-binaries"
WARN_AFTER_DAYS=56
TAG_RE='^chromium/[0-9]+$'
DATE_RE='^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$'
ASSETS=(pdfium-linux-x64.tgz pdfium-linux-arm64.tgz pdfium-win-x64.tgz pdfium-mac-arm64.tgz pdfium-mac-x64.tgz)

fail() { echo "pdfium-pin: $*" >&2; exit 1; }

# The pin as one script file or workflow writes it: PDFIUM_RELEASE_TAG="chromium/N" or PDFIUM_RELEASE_TAG: chromium/N
pin_in_script()   { sed -n 's/^PDFIUM_RELEASE_TAG="\([^"]*\)".*$/\1/p' "${ROOT}/$1" | head -1 | tr -d '\r'; }
pin_in_workflow() { sed -n 's/^  PDFIUM_RELEASE_TAG: *\([^ #]*\).*$/\1/p' "${ROOT}/$1" | head -1 | tr -d '\r'; }

check() {
    local status=0 file value first="" first_file=""
    local -a places=(
        "script:ci/fetch-pdfium.sh" "script:ci/package-linux.sh"
        "workflow:.github/workflows/ci.yml" "workflow:.github/workflows/release.yml" "workflow:.github/workflows/msix-build.yml"
    )
    local p
    for p in "${places[@]}"; do
        file="${p#*:}"
        [[ -f "${ROOT}/${file}" ]] || { echo "pdfium-pin: MISSING ${file}" >&2; status=1; continue; }
        if [[ "${p%%:*}" == script ]]; then value="$(pin_in_script "${file}")"; else value="$(pin_in_workflow "${file}")"; fi
        if [[ ! "${value}" =~ ${TAG_RE} ]]; then
            echo "pdfium-pin: ${file} has no PDFium pin of the form chromium/<number> (found '${value}')" >&2; status=1; continue
        fi
        if [[ -z "${first}" ]]; then first="${value}"; first_file="${file}"
        elif [[ "${value}" != "${first}" ]]; then
            echo "pdfium-pin: ${file} pins ${value}, but ${first_file} pins ${first}: one build must not test one PDFium and ship another" >&2; status=1
        fi
    done
    if [[ -n "${first}" ]]; then
        local sums="${ROOT}/ci/pdfium-checksums.txt" asset
        if [[ ! -f "${sums}" ]]; then echo "pdfium-pin: MISSING ci/pdfium-checksums.txt" >&2; status=1
        else
            for asset in "${ASSETS[@]}"; do
                if ! tr -d '\r' < "${sums}" | grep -q -E "^[0-9a-f]{64}  ${first}  ${asset}$"; then
                    echo "pdfium-pin: ci/pdfium-checksums.txt has no checksum for ${first} ${asset}" >&2; status=1
                fi
            done
        fi
    fi
    [[ "${status}" == 0 ]] || fail "the PDFium pin does not agree (see above)"
    echo "pdfium-pin: OK ${first} in all five places, with the checksums of its ${#ASSETS[@]} assets"
}

summary() {  # one line, to stdout and to the job summary
    echo "$1"
    if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then echo "$1" >> "${GITHUB_STEP_SUMMARY}"; fi
}
notice() { summary "$1"; echo "::notice::$1"; }

# release_json <which> <path-below-releases>: the answer of the API for one release, or nothing
release_json() {
    local which="$1" path="$2"
    if [[ -n "${PDFIUM_PIN_API_DIR:-}" ]]; then
        [[ -f "${PDFIUM_PIN_API_DIR}/${which}.json" ]] && cat "${PDFIUM_PIN_API_DIR}/${which}.json"
    else
        gh api "repos/${REPO}/releases/${path}"
    fi
}

epoch_of() { date -u -d "$1" +%s 2>/dev/null; }

age() {
    local pin pin_json latest_json tag_p date_p tag_l date_l today now days
    pin="$(pin_in_script ci/fetch-pdfium.sh)"
    if [[ ! "${pin}" =~ ${TAG_RE} ]]; then notice "PDFium pin age not checked: the pin in ci/fetch-pdfium.sh is not of the form chromium/<number>"; return 0; fi

    if ! pin_json="$(release_json pin "tags/${pin}" 2>/dev/null)" || ! latest_json="$(release_json latest latest 2>/dev/null)"; then
        notice "PDFium pin ${pin}: age not checked (the releases of ${REPO} could not be read)"; return 0
    fi
    tag_p="$(jq -r '.tag_name // empty' <<< "${pin_json}" 2>/dev/null || true)"
    date_p="$(jq -r '.published_at // empty' <<< "${pin_json}" 2>/dev/null || true)"
    tag_l="$(jq -r '.tag_name // empty' <<< "${latest_json}" 2>/dev/null || true)"
    date_l="$(jq -r '.published_at // empty' <<< "${latest_json}" 2>/dev/null || true)"

    if [[ "${tag_p}" != "${pin}" || ! "${date_p}" =~ ${DATE_RE} ]]; then
        notice "PDFium pin ${pin}: age not checked (the answer for the pinned release was not understood)"; return 0
    fi
    today="${PDFIUM_PIN_NOW:-$(date -u +%Y-%m-%d)}"
    now="$(epoch_of "${today}")" || { notice "PDFium pin ${pin}: age not checked (no usable date today)"; return 0; }
    days=$(( (now - $(epoch_of "${date_p%%T*}")) / 86400 ))   # calendar days

    if [[ ! "${tag_l}" =~ ${TAG_RE} || ! "${date_l}" =~ ${DATE_RE} ]]; then
        notice "PDFium pin ${pin} (${date_p%%T*}), ${days} days old; the latest release could not be read, the age is not judged"; return 0
    fi
    summary "PDFium pin ${pin} (${date_p%%T*}), ${days} days old; latest ${tag_l} (${date_l%%T*})"

    if (( days > WARN_AFTER_DAYS )) && [[ "${tag_l}" != "${pin}" ]] && (( $(epoch_of "${date_l}") > $(epoch_of "${date_p}") )); then
        echo "::warning::The pinned PDFium ${pin} (${date_p%%T*}) is ${days} days old; a newer release exists: ${tag_l} (${date_l%%T*}). Updating is a deliberate act: new checksums from two independent downloads (RFC 036 section 5.1) and the render comparison. This note appears only when the pin is older than ${WARN_AFTER_DAYS} days."
    fi
}

case "${1:-}" in
    check) check ;;
    age)   age ;;
    *) fail "usage: pdfium-pin.sh check | age" ;;
esac
