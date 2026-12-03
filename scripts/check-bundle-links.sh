#!/bin/sh
# Check that every binary in Mneme.app loads only what the app ships and what
# macOS has.
#
#   scripts/check-bundle-links.sh path/to/Mneme.app
#
# Each library the main binary and the dylibs in Contents/Frameworks link must
# be either:
#   - @rpath/<name>, with <name> present in Contents/Frameworks, or
#   - under /usr/lib/ or /System/Library/ (part of macOS).
#
# Anything else, such as /opt/homebrew/opt/openssl@4/lib/libssl.4.dylib, is a
# file on the build machine that a user's Mac may not have. dyld then stops
# the app at launch and macOS says only "Mneme cannot be opened because of a
# problem". That is how 0.2.1 shipped.
set -eu

APP="${1:?usage: $0 path/to/Mneme.app}"
FRAMEWORKS="$APP/Contents/Frameworks"
[ -d "$APP/Contents/MacOS" ] || { echo "error: $APP is not an app bundle." >&2; exit 1; }

bad=0
for bin in "$APP"/Contents/MacOS/* "$FRAMEWORKS"/*.dylib; do
    [ -f "$bin" ] || continue
    # The first line is the file's own path. For a dylib the next line is its
    # own install name, which is @rpath/<itself> and passes the rules below.
    for lib in $(otool -L "$bin" | tail -n +2 | awk '{print $1}'); do
        case "$lib" in
            /usr/lib/* | /System/Library/*) ;;
            @rpath/*)
                if [ ! -f "$FRAMEWORKS/${lib#@rpath/}" ]; then
                    echo "error: $(basename "$bin") links $lib, which is not in Contents/Frameworks." >&2
                    bad=1
                fi
                ;;
            *)
                echo "error: $(basename "$bin") links $lib, which is neither in the app nor part of macOS." >&2
                bad=1
                ;;
        esac
    done
done

if [ "$bad" -ne 0 ]; then
    cat >&2 <<'EOF'
If it is libssl or libcrypto in libllama-common: llama.cpp was built before
.cargo/config.toml turned OpenSSL off, and its build script does not rerun
when that changes. Rebuild it with
    cargo clean --release -p llama-cpp-sys-2
and build the app again.
EOF
    exit 1
fi
echo "  ok: every binary links only the app's own dylibs and macOS's"
