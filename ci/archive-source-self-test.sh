#!/usr/bin/env bash
# Self-test for ci/archive-source.sh (RFC 054 § 4): the archive is a function of the commit.
#   - built twice: identical uncompressed tar stream (the .gz bytes may depend on gzip)
#   - the listing equals `git ls-tree -r --name-only <commit>` minus the export-ignore set
#   - untracked and ignored files never get in; a later commit does not change an earlier archive
#   - the name is pdf-tile-viewer-vX.Y.Z.tar.gz, X.Y.Z from the Cargo.toml AT THE COMMIT
#   - modes are 0644 / 0755 whatever the umask; the top directory is pdf-tile-viewer-vX.Y.Z/
#   - the release-asset gate accepts the file name
#   - the real repository at HEAD: the listing is its tracked files (minus the export-ignore set)

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=ci/self-test-fixture.sh
source "${SCRIPT_DIR}/self-test-fixture.sh"

TMP_PARENT="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
WORK="$(mktemp -d "${TMP_PARENT%/}/archive-source-self-test.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT

ok()   { echo "ok: $*"; }
die()  { echo "ERROR: $*" >&2; exit 1; }
# the files of an archive (no directories), without the top directory
listing() { tar -tzf "$1" | grep -v '/$' | sed 's|^[^/]*/||' | LC_ALL=C sort; }
# the uncompressed tar stream of an archive
stream_sum() { gzip -dc "$1" | sha256sum | cut -d' ' -f1; }

# ── a small repository with everything that must and must not ship ───────────────────────────────────
R="${WORK}/repo"
mkdir -p "${R}/ci" "${R}/crates/a/src" "${R}/docs" "${R}/secret-notes"
cp "${SCRIPT_DIR}/archive-source.sh" "${R}/ci/archive-source.sh"
printf '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "1.2.3"\n' > "${R}/Cargo.toml"
echo 'fn main() {}' > "${R}/crates/a/src/main.rs"
printf 'line one\r\nline two\r\n' > "${R}/docs/crlf.txt"
printf '#!/bin/sh\necho hi\n' > "${R}/ci/tool.sh"; chmod 755 "${R}/ci/tool.sh"
echo 'only here for the test' > "${R}/secret-notes/not-for-the-archive.txt"
printf 'secret-notes/ export-ignore\n' > "${R}/.gitattributes"
printf '/target\n/dist\n/.git-exclude\n' > "${R}/.gitignore"
(
    cd "${R}"
    git init --quiet -b main
    git config user.email "self-test@example.invalid"; git config user.name "self-test"
    git add -A; git commit --quiet -m "one"
)
C1="$(git -C "${R}" rev-parse HEAD)"
# files that git does not track: must not get in
mkdir -p "${R}/target/debug" "${R}/dist" "${R}/.git-exclude"
echo junk > "${R}/target/debug/x"; echo old > "${R}/dist/pdf-tile-viewer-v0.0.1.tar.gz"
echo private > "${R}/.git-exclude/notes.md"; echo stray > "${R}/stray-untracked.txt"
echo 'edited but not committed' >> "${R}/crates/a/src/main.rs"

build() { (umask "${3:-022}"; bash "${R}/ci/archive-source.sh" "$1" "${2:-HEAD}" >/dev/null); }

build "${WORK}/a" "${C1}"; build "${WORK}/b" "${C1}" 077
A="${WORK}/a/pdf-tile-viewer-v1.2.3.tar.gz"; B="${WORK}/b/pdf-tile-viewer-v1.2.3.tar.gz"
[[ -f "${A}" && -f "${B}" ]] || die "the archive is not named pdf-tile-viewer-v1.2.3.tar.gz"
ok "the name is pdf-tile-viewer-vX.Y.Z.tar.gz (X.Y.Z from Cargo.toml at the commit)"

[[ "$(stream_sum "${A}")" == "$(stream_sum "${B}")" ]] || die "two builds (different umask, different directory) differ in the tar stream"
ok "built twice (umask 022 and 077): identical uncompressed tar stream"

want="$(git -C "${R}" ls-tree -r --name-only "${C1}" | grep -v '^secret-notes/' | LC_ALL=C sort)"
[[ "$(listing "${A}")" == "${want}" ]] || { diff <(listing "${A}") <(echo "${want}") >&2 || true; die "listing differs from git ls-tree minus the export-ignore set"; }
ok "the listing equals git ls-tree -r of the commit minus the export-ignore set (secret-notes/)"

for bad in 'target/' 'dist/' '.git-exclude/' 'stray-untracked.txt' 'secret-notes/'; do
    if listing "${A}" | grep -q -F -- "${bad}"; then die "'${bad}' is in the archive"; fi
done
ok "untracked, ignored and export-ignore paths are not in the archive"

tmpx="${WORK}/x"; mkdir -p "${tmpx}"; tar -xzf "${A}" -C "${tmpx}"
if grep -q 'edited but not committed' "${tmpx}/pdf-tile-viewer-v1.2.3/crates/a/src/main.rs"; then die "an uncommitted edit is in the archive"; fi
ok "an uncommitted edit of a tracked file is not in the archive (the commit's content is)"
[[ "$(tr -d '\n' < "${tmpx}/pdf-tile-viewer-v1.2.3/docs/crlf.txt" | od -An -c | tr -s ' ')" == *'\r'* ]] || die "line endings of a tracked file changed"
ok "line endings of tracked files are untouched"

modes="$(tar -tvzf "${A}" | grep -v '/$' | awk '{print $1}' | sort -u | tr '\n' ' ')"
[[ "${modes}" == "-rw-r--r-- -rwxr-xr-x " ]] || die "modes are '${modes}', not -rw-r--r-- and -rwxr-xr-x"
ok "modes are 0644 and 0755 whatever the umask"
if tar -tzf "${A}" | grep -q -v '^pdf-tile-viewer-v1.2.3/'; then die "a path outside the top directory"; fi
ok "everything is under pdf-tile-viewer-v1.2.3/"

# a later commit does not change the archive of the earlier one; its version comes from its own Cargo.toml
(
    cd "${R}"
    sed -i 's/^version = "1.2.3"/version = "1.2.4"/' Cargo.toml; echo two > docs/two.txt
    git add -A; git commit --quiet -m "two"
)
build "${WORK}/c" "${C1}"
[[ "$(stream_sum "${WORK}/c/pdf-tile-viewer-v1.2.3.tar.gz")" == "$(stream_sum "${A}")" ]] || die "the archive of the first commit changed after a later commit"
build "${WORK}/d" HEAD
[[ -f "${WORK}/d/pdf-tile-viewer-v1.2.4.tar.gz" ]] || die "the second commit did not give ...v1.2.4.tar.gz"
listing "${WORK}/d/pdf-tile-viewer-v1.2.4.tar.gz" | grep -qx 'docs/two.txt' || die "the second commit's file is missing"
ok "the archive of an earlier commit does not change; the default commit is HEAD, the version is its own"

run_expect_fail "a commit that does not exist" "not a commit" bash "${R}/ci/archive-source.sh" "${WORK}/e" "0000000000000000000000000000000000000000"
if [[ -e "${WORK}/e/pdf-tile-viewer-v1.2.3.tar.gz" ]]; then die "an archive was left behind after a failure"; fi
if find "${WORK}/e" -name '*.tmp.*' 2>/dev/null | grep -q .; then die "a temporary file was left behind"; fi
ok "a failure leaves no archive and no temporary file"

# the release-asset gate accepts the name (the five-file set with this one as the source archive)
G="${WORK}/gate"; mkdir -p "${G}"; cp "${A}" "${G}/"
for n in linux-x64.tar.gz macos-arm64.tar.gz macos-x64.tar.gz windows-x64.zip; do echo data > "${G}/pdf-tile-viewer-v1.2.3-${n}"; done
run_expect_ok "the release-asset gate accepts the source archive's name" bash "${SCRIPT_DIR}/verify-release-assets.sh" "${G}" 1.2.3

# ── the real repository: the archive of HEAD is its tracked files (minus the export-ignore set) ─────────
REAL="$(cd "${SCRIPT_DIR}/.." && pwd)"
if git -C "${REAL}" rev-parse --verify --quiet 'HEAD^{commit}' >/dev/null; then
    bash "${SCRIPT_DIR}/archive-source.sh" "${WORK}/real" HEAD >/dev/null
    RAS=("${WORK}"/real/pdf-tile-viewer-v*.tar.gz)
    RA="${RAS[0]}"
    ignored="$(git -C "${REAL}" show HEAD:.gitattributes 2>/dev/null | awk '/export-ignore/ {print $1}' || true)"
    expect="$(git -C "${REAL}" ls-tree -r --name-only HEAD | LC_ALL=C sort)"
    while IFS= read -r p; do
        if [[ -n "${p}" ]]; then expect="$(echo "${expect}" | grep -v -F -- "${p#/}" || true)"; fi
    done <<< "${ignored}"
    [[ "$(listing "${RA}")" == "${expect}" ]] || { diff <(listing "${RA}") <(echo "${expect}") | head >&2 || true; die "the real archive's listing is not the tracked files of HEAD"; }
    ok "the real repository at HEAD: the listing is git ls-tree -r (minus export-ignore: ${ignored:-none})"
fi

echo "archive-source self-test passed"
