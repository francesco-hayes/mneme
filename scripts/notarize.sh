#!/usr/bin/env bash
# Sends one file to Apple's notary service with an App Store Connect API key,
# waits for the verdict, and fails unless Apple accepts it. On a refusal it
# prints the notary log. Stapling is left to the caller, because the file sent
# (a zip of the app) is not always the one that gets the ticket (the app).
#
# Used twice by .github/workflows/release.yml: for a zip of Mneme.app and for
# the disk image. scripts/release.sh does the same for the hand-made release.
#
#   APPLE_API_KEY_PATH   the .p8 key file, kept outside the repository
#   APPLE_API_KEY        its key ID
#   APPLE_API_ISSUER     the issuer ID of a team key (leave unset for an
#                        individual key)
#
# Only the key's path and IDs reach notarytool's command line; the key itself
# stays in the file.
#
# Usage: scripts/notarize.sh <file.zip|file.dmg|file.pkg>
# Exit codes: 0 accepted, 1 refused or failed, 2 bad usage.

set -euo pipefail

if [ $# -ne 1 ] || [ ! -f "$1" ]; then
    echo "usage: scripts/notarize.sh <file.zip|file.dmg|file.pkg>" >&2
    exit 2
fi
FILE="$1"

missing=()
[ -n "${APPLE_API_KEY_PATH:-}" ] || missing+=(APPLE_API_KEY_PATH)
[ -n "${APPLE_API_KEY:-}" ] || missing+=(APPLE_API_KEY)
if [ "${#missing[@]}" -gt 0 ]; then
    echo "error: not set: ${missing[*]}" >&2
    exit 1
fi
if [ ! -f "$APPLE_API_KEY_PATH" ]; then
    echo "error: APPLE_API_KEY_PATH does not point to a file." >&2
    exit 1
fi

AUTH=(--key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY")
if [ -n "${APPLE_API_ISSUER:-}" ]; then
    AUTH+=(--issuer "$APPLE_API_ISSUER")
fi

echo "Submitting $(basename "$FILE") to Apple's notary service and waiting..."
STATUS_CODE=0
RESULT="$(xcrun notarytool submit "$FILE" --wait --output-format json "${AUTH[@]}")" || STATUS_CODE=$?

STATUS="$(printf '%s' "$RESULT" | jq -r '.status // "unknown"' 2>/dev/null || echo unknown)"
SUBMISSION="$(printf '%s' "$RESULT" | jq -r '.id // ""' 2>/dev/null || true)"
echo "status: $STATUS${SUBMISSION:+ (submission $SUBMISSION)}"

if [ "$STATUS_CODE" -ne 0 ] || [ "$STATUS" != "Accepted" ]; then
    echo "error: Apple did not accept $(basename "$FILE") (notarytool exit $STATUS_CODE)." >&2
    [ -n "$RESULT" ] && echo "$RESULT" >&2
    if [ -n "$SUBMISSION" ]; then
        echo "The notary log follows." >&2
        xcrun notarytool log "$SUBMISSION" "${AUTH[@]}" >&2 || true
    fi
    exit 1
fi
