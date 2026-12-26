#!/usr/bin/env bash
# A FAKE of the Microsoft Store Developer CLI (RFC 052 § 3.6): used by ci/store-scripts-self-test.sh, in the
# release-tooling job and in every manual run of release.yml on a Windows runner. It talks to nothing.
#
# Environment: FAKE_MSSTORE_DIR (a scratch folder it keeps its state and its call log in; required),
#              FAKE_MSSTORE_MODE (see below), FAKE_MSSTORE_EOL=crlf, FAKE_MSSTORE_BANNER=1.
# Modes: ok (default), pending (a draft exists already), pending-odd (a pending value of an unknown form),
#   signin-fail, telemetry-fail, apps-fail, apps-bad-json, apps-other-id, publish-fail, ignore-nocommit
#   (the package is committed although --noCommit was given), unknown-status, no-package, draft-other,
#   sub-fail, sub-bad-json.
# It writes the call log "<dir>/calls.txt": the words of each call and which flags were seen, never a value.

# Like the real CLI's `Main`, every command first reads "<STORE_CLI_SETTINGS_DIR>/telemetrySettings.json"; the call
# log says whether telemetry was off (`telemetry=off`) or not (`telemetry=on`) for that call.

set -u
dir="${FAKE_MSSTORE_DIR:?FAKE_MSSTORE_DIR is required}"
mode="${FAKE_MSSTORE_MODE:-ok}"
cmd="${1:-}"
shift || true

emit() {
    # stdin -> stdout; an optional banner line first, an optional CRLF line end
    if [[ "${FAKE_MSSTORE_BANNER:-}" == "1" ]]; then
        printf 'Microsoft Store Developer CLI (fake)\n'
        printf '[INFO] checking the credentials ...\n'
    fi
    if [[ "${FAKE_MSSTORE_EOL:-}" == "crlf" ]]; then sed 's/$/\r/'; else cat; fi
}

app_id() {
    if [[ "${mode}" == "apps-other-id" ]]; then echo "9OTHERSTOREID999"; else echo "${STORE_PRODUCT_ID_EXPECTED:-9FAKESTOREID123}"; fi
}

telemetry=on
if [[ -n "${STORE_CLI_SETTINGS_DIR:-}" && -f "${STORE_CLI_SETTINGS_DIR}/telemetrySettings.json" ]] \
    && grep -q '"TelemetryEnabled" *: *false' "${STORE_CLI_SETTINGS_DIR}/telemetrySettings.json"; then
    telemetry=off
fi

case "${cmd}" in
    settings)
        echo "settings telemetry=${telemetry}" >> "${dir}/calls.txt"
        # like the real CLI: nothing but `reconfigure` works before it ("SellerId is not set", exit -1)
        [[ -f "${dir}/configured" ]] || exit 255
        [[ "${mode}" == "telemetry-fail" ]] && exit 1
        exit 0
        ;;
    reconfigure)
        flags=""
        for a in "$@"; do case "${a}" in --tenantId | --sellerId | --clientId | --clientSecret) flags="${flags} ${a}" ;; esac; done
        echo "reconfigure${flags} telemetry=${telemetry}" >> "${dir}/calls.txt"
        [[ "${mode}" == "signin-fail" ]] && exit 255
        : > "${dir}/configured"
        exit 0
        ;;
    apps)
        echo "apps ${1:-} telemetry=${telemetry}" >> "${dir}/calls.txt"
        [[ "${mode}" == "apps-fail" ]] && exit 255
        if [[ "${mode}" == "apps-bad-json" ]]; then echo "this is not json" | emit; exit 0; fi
        pending="null"
        if [[ "${mode}" == "pending" || -f "${dir}/draft" ]]; then pending='{"Id":"1152921504000000001","ResourceLocation":"applications/x/submissions/1"}'; fi
        if [[ "${mode}" == "draft-other" && -f "${dir}/draft" ]]; then pending='{"Id":"1152921504999999999","ResourceLocation":"applications/x/submissions/9"}'; fi
        if [[ "${mode}" == "pending-odd" ]]; then pending='"yes"'; fi
        {
            echo '{'
            echo "  \"id\": \"$(app_id)\","
            echo '  "PrimaryName": "Fake App",'
            echo "  \"pendingApplicationSubmission\": ${pending},"
            echo '  "LastPublishedApplicationSubmission": { "Id": "1", "ResourceLocation": "applications/x/submissions/1" }'
            echo '}'
        } | emit
        exit 0
        ;;
    publish)
        flags="" msix=""
        for a in "$@"; do
            case "${a}" in
                --noCommit) flags="${flags} --noCommit" ;;
                -id) flags="${flags} -id" ;;
                *.msix) msix="$(basename "${a//\\//}")" ;;
            esac
        done
        tmp_set=no
        if [[ -n "${TMP:-}" && -n "${TEMP:-}" ]]; then tmp_set=yes; fi
        echo "publish${flags} package=${msix} tmp_is_set=${tmp_set} telemetry=${telemetry}" >> "${dir}/calls.txt"
        [[ "${mode}" == "publish-fail" ]] && { echo "the fake upload failed: https://fakestore.invalid/blob/upload?sig=FAKE-SAS-VALUE-7f3a" >&2; exit 255; }
        echo "${msix}" > "${dir}/draft"
        [[ " ${flags} " != *" --noCommit "* ]] && echo committed > "${dir}/committed"
        echo "uploaded to https://fakestore.invalid/blob/upload?sig=FAKE-SAS-VALUE-7f3a" >&2
        exit 0
        ;;
    submission)
        echo "submission ${1:-} telemetry=${telemetry}" >> "${dir}/calls.txt"
        [[ "${mode}" == "sub-fail" ]] && exit 1
        if [[ "${mode}" == "sub-bad-json" ]]; then echo "not json either" | emit; exit 0; fi
        status="PendingCommit"
        [[ -f "${dir}/committed" || "${mode}" == "ignore-nocommit" ]] && status="CommitStarted"
        [[ "${mode}" == "unknown-status" ]] && status="WeirdNewStatus"
        name="$(cat "${dir}/draft" 2>/dev/null || true)"
        packages="[{ \"FileName\": \"${name}\", \"FileStatus\": \"PendingUpload\", \"Id\": \"p1\" }]"
        [[ "${mode}" == "no-package" ]] && packages='[{ "FileName": "some-older-package.msix", "FileStatus": "Uploaded", "Id": "p0" }]'
        {
            echo '{'
            echo '  "Id": "1152921504000000001",'
            echo "  \"Status\": \"${status}\","
            echo '  "FileUploadUrl": "https://fakestore.invalid/blob/upload?sig=FAKE-SAS-VALUE-7f3a",'
            echo "  \"ApplicationPackages\": ${packages},"
            echo '  "Listings": { "en-us": { "BaseListing": { "Description": "Fake listing text that must never be printed" } } }'
            echo '}'
        } | emit
        exit 0
        ;;
    *)
        echo "fake-msstore: unknown command '${cmd}'" >&2
        exit 64
        ;;
esac
