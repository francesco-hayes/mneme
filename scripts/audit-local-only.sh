#!/usr/bin/env bash
# Local-only audit for Mneme.
#
# Fails (exit 1) if anything that can open a network connection is reachable
# from the app outside the three crates and the one plugin allowed to use the
# network, or if the app's configuration lets the webview reach a remote host.
# Read-only: it runs `cargo tree` and `cargo metadata` with `--locked
# --offline`, `jq` and `grep`, and writes nothing.
#
# The rule it enforces (prds/00-foundation.md, "Local-only rules"):
#   - Exactly three workspace crates may open a network connection: the
#     model downloader in crates/mneme-transcribe, the notes server client in
#     crates/mneme-chat-client and the update check in
#     crates/mneme-update-check. Each does so only through ureq. A fourth
#     crate that reaches the network fails.
#   - One plugin may too: tauri-plugin-updater, which downloads a new version
#     when the user presses Install (issue 047), through its own HTTP client
#     (reqwest). The features that client switches on in crates the rest of
#     the app also uses (tokio's `net`) are accepted only when nothing else
#     switches them on. Its config must check signatures and versions, and
#     the webview gets no updater permission: it is called from Rust only.
#   - No other updater, and no analytics or crash-reporting plugin.
#   - The webview's content security policy allows nothing remote.
#
# Usage:
#   scripts/audit-local-only.sh              run every check
#   scripts/audit-local-only.sh --deny NAME  also treat crate NAME as
#                                            network-capable (repeatable); used
#                                            to show that the check can fail
#   scripts/audit-local-only.sh --list       print the denylist and exit
#   scripts/audit-local-only.sh --help
#
# Exit codes: 0 all checks pass, 1 at least one violation, 2 could not run.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# The workspace crates allowed to reach the network, and the one client crate
# they may use to do so. Everything on the denylist must sit behind both:
# reachable from the app only through one of NETWORK_CRATES, and inside that
# crate only through HTTP_CLIENT. Each line is "crate:dir", the dir being the
# only place in that crate's sources allowed to name a standard-library
# socket type (check 5).
#   mneme-transcribe    the model downloader (PRD 02)
#   mneme-chat-client   the notes server client (PRD 07)
#   mneme-update-check  the opt-in check for a new version (issue 046)
NETWORK_CRATES="
mneme-transcribe:crates/mneme-transcribe/src/models
mneme-chat-client:crates/mneme-chat-client/src
mneme-update-check:crates/mneme-update-check/src
"
HTTP_CLIENT="ureq"
# The one plugin allowed to reach the network, outside the crates above
# (issue 047). Everything only it brings in is its HTTP stack.
UPDATER_PLUGIN="tauri-plugin-updater"
# The crate names, space-separated, and the dirs, one per line.
NETWORK_CRATE_NAMES="$(echo "$NETWORK_CRATES" | awk -F: 'NF { printf "%s%s", sep, $1; sep = " " }')"
NETWORK_DIRS="$(echo "$NETWORK_CRATES" | awk -F: 'NF { print $2 }')"

# Crates that open sockets, speak a network protocol, or exist to do TLS.
# Type-only crates are deliberately absent: Tauri itself depends on `http` and
# `url`, which parse and hold values and cannot connect to anything.
DENY_CRATES="
actix-web async-h1 async-io async-native-tls async-net async-std async-tls
async-tungstenite attohttpc axum boring boring-sys c-ares curl curl-sys ehttp
embedded-websocket fastwebsockets git2 h2 h3 hickory-proto hickory-resolver
http-client hyper hyper-rustls hyper-tls hyper-util isahc lettre libcurl-sys
libgit2-sys libp2p libssh2-sys minreq native-tls nng openssl openssl-sys
paho-mqtt quiche quinn quinn-proto quinn-udp reqwest reqwest-middleware rouille
rumqttc rustls rustls-native-certs rustls-platform-verifier rustls-webpki s2n-quic
s2n-tls salvo schannel smol socket2 ssh2 surf tarpc tiny_http tokio-native-tls
tokio-rustls tokio-tungstenite tonic trust-dns-proto trust-dns-resolver
tungstenite ureq ureq-proto warp webpki webpki-roots websocket ws zmq
"

# Crates that are harmless without one feature and network-capable with it.
# Tauri pulls in tokio for its runtime, without `net`.
DENY_FEATURES="tokio:net mio:net"

# Tauri plugins and SDKs that update, phone home, or report crashes. Matched
# as a regular expression against every crate name in the tree and every
# package name in package.json.
DENY_PLUGIN_RE='(^|[/@-])(tauri-plugin-(updater|http|websocket|upload|aptabase|sentry|posthog)|plugin-(updater|http|websocket|upload)|sentry|aptabase|posthog|bugsnag|crashpad|minidump|minidumper|crash-handler|backtrace-io|opentelemetry|mixpanel|amplitude|segment|rudderstack|datadog|logrocket|fullstory|hotjar|plausible|google-analytics|gtag|rollbar|honeybadger|raygun|countly|matomo|self_update|cargo-packager-updater|sparkle|sparkle-sys)([/_-]|$)'

# One line, so it can be handed to awk as a variable.
DENY_CRATES="$(echo "$DENY_CRATES" | tr '\n' ' ')"

EXTRA_DENY=""

usage() {
    sed -n '2,33p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --deny)
            [ $# -ge 2 ] || { echo "error: --deny needs a crate name" >&2; exit 2; }
            EXTRA_DENY="$EXTRA_DENY $2"
            shift 2
            ;;
        --list)
            echo "Network-capable crates (denied outside $NETWORK_CRATE_NAMES, each -> $HTTP_CLIENT):"
            # shellcheck disable=SC2086
            printf '  %s\n' $DENY_CRATES
            echo "Denied crate features:"
            # shellcheck disable=SC2086
            printf '  %s\n' $DENY_FEATURES
            echo "Denied plugin and SDK name pattern:"
            echo "  $DENY_PLUGIN_RE"
            exit 0
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

for tool in cargo jq; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "error: $tool is not on PATH; the audit needs it." >&2
        exit 2
    }
done

cd "$ROOT"

FAILURES=0
fail() {
    FAILURES=$((FAILURES + 1))
    echo "  FAIL: $*"
}
pass() {
    echo "  ok:   $*"
}

# Prints "name|features" for every package in a `cargo tree` selection, one per
# line, deduplicated. Normal and build dependencies only: dev-dependencies
# (test servers and the like) are not part of the app. The host target only,
# which is the one Mneme ships for.
tree() {
    local out
    if ! out="$(cargo tree --locked --offline -e normal,build --prefix none \
        --format '{p}|{f}' "$@" 2>&1)"; then
        echo "error: cargo tree failed:" >&2
        echo "$out" >&2
        echo "(the audit runs offline; run \`cargo fetch\` once if crates are missing)" >&2
        exit 2
    fi
    # "name v1.2.3 (/path) (proc-macro)|feat,feat (*)"  ->  "name|feat,feat"
    echo "$out" | awk -F'|' 'NF >= 2 {
        split($1, head, " ")
        feats = $2
        sub(/ \(\*\)$/, "", feats)
        print head[1] "|" feats
    }' | sort -u
}

# Reads "name|features" lines on stdin and prints each one that is on the
# denylist, as "name" or "name (feature X)".
denied() {
    awk -F'|' -v crates="$DENY_CRATES $EXTRA_DENY" -v feats="$DENY_FEATURES" '
        BEGIN {
            n = split(crates, c, /[ \n\t]+/)
            for (i = 1; i <= n; i++) if (c[i] != "") deny[c[i]] = 1
            m = split(feats, f, /[ \n\t]+/)
            for (i = 1; i <= m; i++) if (f[i] != "") {
                split(f[i], pair, ":")
                denyfeat[pair[1]] = pair[2]
            }
        }
        {
            if ($1 in deny) { print $1; next }
            if ($1 in denyfeat) {
                k = split($2, have, ",")
                for (i = 1; i <= k; i++)
                    if (have[i] == denyfeat[$1]) print $1 " (feature " have[i] ")"
            }
        }' | sort -u
}

# The allowed crates must exist as named, or the checks below would be vacuous
# (`cargo tree --prune` of a missing package errors, but be explicit).
ALL="$(tree --workspace)"
EXCLUDE_ARGS=()
ALL_PRUNE_ARGS=()
for crate in $NETWORK_CRATE_NAMES; do
    echo "$ALL" | grep -q "^$crate|" || {
        echo "error: workspace has no crate named $crate; update this script." >&2
        exit 2
    }
    EXCLUDE_ARGS+=(--exclude "$crate")
    ALL_PRUNE_ARGS+=(--prune "$crate")
done
# `--prune` refuses a crate that is not in the selected graph, and an allowed
# crate nothing else depends on yet is not, once excluded. Prune only the
# allowed crates the other members actually reach.
OTHERS="$(tree --workspace "${EXCLUDE_ARGS[@]}")"
PRUNE_ARGS=()
for crate in $NETWORK_CRATE_NAMES; do
    if echo "$OTHERS" | grep -q "^$crate|"; then
        PRUNE_ARGS+=(--prune "$crate")
    fi
done

# The updater plugin, if the app has it: pruned like the network crates, and
# the packages only it brings in (its HTTP stack) are listed, so a feature
# they switch on elsewhere can be told apart from one the app asks for.
UPDATER_ONLY=""
if echo "$ALL" | grep -q "^$UPDATER_PLUGIN|"; then
    PRUNE_ARGS+=(--prune "$UPDATER_PLUGIN")
    ALL_PRUNE_ARGS+=(--prune "$UPDATER_PLUGIN")
    UPDATER_ONLY="$(comm -23 \
        <(echo "$ALL" | cut -d'|' -f1 | sort -u) \
        <(tree --workspace --prune "$UPDATER_PLUGIN" | cut -d'|' -f1 | sort -u))"
fi
is_updater_only() { [ -n "$UPDATER_ONLY" ] && echo "$UPDATER_ONLY" | grep -q -x -F "$1"; }

# Prints what switches on feature $2 of crate $1, one per line: a package
# name, or "CRATE:FEATURE" for a feature (of this crate or another) that
# switches it on.
direct_enablers() {
    cargo tree --locked --offline -e normal,build,features --workspace -i "$1" \
        --no-dedupe --prefix depth --depth 2 2>/dev/null \
        | awk -v want="$1 feature \"$2\"" '
            {
                match($0, /^[0-9]+/)
                d = substr($0, 1, RLENGTH) + 0
                node = substr($0, RLENGTH + 1)
                sub(/ \(\*\)$/, "", node)
            }
            d == 1 { inside = (node == want); next }
            inside && d == 2 {
                split(node, w, " ")
                if (w[2] == "feature") {
                    f = node
                    sub(/^[^"]*"/, "", f)
                    sub(/"$/, "", f)
                    print w[1] ":" f
                } else print w[1]
            }' | sort -u
}

# True when feature $2 of crate $1 is switched on only by packages that only
# the updater brings in, following the features that switch it on (a feature
# of one of those packages counts as the package). Prints those packages.
updater_enabled() {
    local todo="$1:$2" seen=" " pair enablers found="" e
    while :; do
        todo="${todo#"${todo%%[! ]*}"}"
        [ -n "$todo" ] || break
        pair="${todo%% *}"
        todo="${todo#"$pair"}"
        case "$seen" in *" $pair "*) continue ;; esac
        seen="$seen$pair "
        enablers="$(direct_enablers "${pair%%:*}" "${pair#*:}")"
        [ -n "$enablers" ] || return 1
        for e in $enablers; do
            case "$e" in
                *:*)
                    if is_updater_only "${e%%:*}"; then
                        found="$found ${e%%:*}"
                    else
                        todo="$todo $e"
                    fi
                    ;;
                *)
                    is_updater_only "$e" || return 1
                    found="$found $e"
                    ;;
            esac
        done
    done
    echo "$found" | tr ' ' '\n' | sed '/^$/d' | sort -u | paste -s -d ' ' -
}

# Offline metadata needs the crates of every platform, also those only Linux
# uses. Checked here so a missing one is not reported as a network crate.
if ! METADATA="$(cargo metadata --locked --offline --format-version 1)"; then
    echo "error: cargo metadata failed (see above)." >&2
    echo "(the audit runs offline; run \`cargo fetch --locked\` once if crates are missing)" >&2
    exit 2
fi
# True when crate $1 depends on $2 only as an optional dependency, and every
# feature of $1 that pulls it in and is switched on is switched on only by
# the updater's packages.
pulled_in_by_updater() {
    local dependent="$1" dep="$2" pulls on f
    [ -n "$UPDATER_ONLY" ] || return 1
    pulls="$(echo "$METADATA" | jq -r --arg d "$dependent" --arg p "$dep" '
        .packages[] | select(.name == $d)
        | if any(.dependencies[]; .name == $p and (.optional | not) and .kind != "dev")
          then "REQUIRED"
          else .features | to_entries[]
            | select(any(.value[]; . == $p or . == "dep:" + $p
                or startswith($p + "/") or startswith($p + "?/")))
            | .key
          end' | sort -u)"
    [ -n "$pulls" ] || return 1
    echo "$pulls" | grep -q -x REQUIRED && return 1
    on="$(echo "$ALL" | awk -F'|' -v n="$dependent" '$1 == n { print $2 }' | tr ',' '\n')"
    for f in $pulls; do
        echo "$on" | grep -q -x -F "$f" || continue
        updater_enabled "$dependent" "$f" >/dev/null || return 1
    done
}

# Prints the packages that depend on crate $1 directly.
dependents() {
    cargo tree --locked --offline -e normal,build --workspace -i "$1" \
        --prefix depth --depth 1 2>/dev/null \
        | awk '/^1/ { sub(/^1/, ""); split($0, w, " "); print w[1] }' | sort -u
}

echo "1. Network-capable crates outside $NETWORK_CRATE_NAMES${UPDATER_ONLY:+ and $UPDATER_PLUGIN}"
# Everything the other workspace members reach without passing through one of
# the allowed crates or the updater plugin. Features are the ones Cargo
# unifies for the whole selection, so a `net` feature switched on anywhere
# shows up here; one the updater's HTTP client switches on, and nothing else
# does, is accepted, as is a crate pulled in only by such a feature. A third
# workspace crate that depends on ureq, or on any other crate on the
# denylist, fails here.
OUTSIDE="$(tree --workspace "${EXCLUDE_ARGS[@]}" ${PRUNE_ARGS[@]+"${PRUNE_ARGS[@]}"} | denied)"
OUTSIDE_OK=1
if [ -n "$OUTSIDE" ]; then
    while IFS= read -r hit; do
        name="${hit%% *}"
        case "$hit" in
            *" (feature "*)
                feature="${hit##* (feature }"
                feature="${feature%)}"
                if [ -n "$UPDATER_ONLY" ] && by="$(updater_enabled "$name" "$feature")"; then
                    pass "$name feature $feature: switched on only by $UPDATER_PLUGIN's HTTP client ($by)"
                    continue
                fi
                ;;
            *)
                accepted=1
                for d in $(dependents "$name"); do
                    is_updater_only "$d" && continue
                    pulled_in_by_updater "$d" "$name" && continue
                    accepted=0
                done
                if [ -n "$UPDATER_ONLY" ] && [ "$accepted" -eq 1 ]; then
                    pass "$name: pulled in only by $UPDATER_PLUGIN's HTTP client"
                    continue
                fi
                ;;
        esac
        OUTSIDE_OK=0
        fail "$hit is reachable without going through $NETWORK_CRATE_NAMES${UPDATER_ONLY:+ or $UPDATER_PLUGIN}"
        echo "        who depends on it:"
        cargo tree --locked --offline -e normal,build --workspace \
            "${ALL_PRUNE_ARGS[@]}" -i "$name" --depth 3 2>&1 | sed 's/^/          /' || true
    done <<EOF
$OUTSIDE
EOF
fi
if [ "$OUTSIDE_OK" -eq 1 ]; then
    pass "none${UPDATER_ONLY:+ besides the above}"
fi

echo "2. Network-capable crates inside $NETWORK_CRATE_NAMES but not behind $HTTP_CLIENT"
INSIDE_OK=1
for crate in $NETWORK_CRATE_NAMES; do
    if echo "$ALL" | grep -q "^$HTTP_CLIENT|"; then
        INSIDE="$(tree -p "$crate" --prune "$HTTP_CLIENT" | denied)"
    else
        # The client is gone; nothing in the crate may be denied at all.
        INSIDE="$(tree -p "$crate" | denied)"
    fi
    if [ -n "$INSIDE" ]; then
        INSIDE_OK=0
        while IFS= read -r hit; do
            fail "$hit is used by $crate directly, not through $HTTP_CLIENT"
        done <<EOF
$INSIDE
EOF
    fi
done
if [ "$INSIDE_OK" -eq 1 ]; then
    pass "none"
fi

echo "   Network-capable crates in the whole tree (behind $NETWORK_CRATE_NAMES -> $HTTP_CLIENT${UPDATER_ONLY:+ or $UPDATER_PLUGIN} if 1 and 2 pass):"
FOUND="$(echo "$ALL" | denied)"
if [ -n "$FOUND" ]; then
    echo "$ALL" | awk -F'|' 'NR == FNR { want[$1] = 1; next } ($1 in want) { print "        " $1 " [" $2 "]" }' \
        <(echo "$FOUND" | cut -d' ' -f1) -
else
    echo "        (none)"
fi

echo "3. Updater, analytics and crash-reporting plugins (except $UPDATER_PLUGIN)"
RUST_PLUGINS="$(echo "$ALL" | cut -d'|' -f1 | grep -E -i "$DENY_PLUGIN_RE" \
    | grep -v -x -F "$UPDATER_PLUGIN" || true)"
if [ -n "$RUST_PLUGINS" ]; then
    for p in $RUST_PLUGINS; do fail "crate $p is in the dependency tree"; done
else
    pass "no such crate in the dependency tree"
fi
JS_PLUGINS="$(jq -r '[(.dependencies // {}), (.devDependencies // {}), (.optionalDependencies // {})]
    | map(keys) | add | .[]' package.json | grep -E -i "$DENY_PLUGIN_RE" || true)"
if [ -n "$JS_PLUGINS" ]; then
    for p in $JS_PLUGINS; do fail "package $p is in package.json"; done
else
    pass "no such package in package.json"
fi

echo "4. Tauri configuration"
# jq program: prints one line per problem in a (merged) Tauri config.
# A CSP source is remote if it names a network scheme or a wildcard. The one
# exception is http://ipc.localhost, Tauri's own channel to the Rust side,
# which never leaves the process.
# shellcheck disable=SC2016  # a jq program, not shell
CONFIG_CHECK='
def tokens:
    if type == "string" then [splits("[ ;]+")]
    elif type == "array" then map(tokens) | add // []
    elif type == "object" then [.[] | tokens] | add // []
    else [] end;
def remote:
    . != "http://ipc.localhost"
    and test("^(https?|wss?|ftp|file):|^//|\\*"; "i");
(.app.security.csp) as $csp
| (if $csp == null then "app.security.csp is missing or null: the webview has no content security policy"
   else ( $csp | tokens | map(select(remote)) | unique | .[] | "CSP allows a remote source: \(.)" ),
        ( if ($csp | type) == "object" and ($csp | has("default-src") | not)
          then "CSP has no default-src" else empty end ),
        ( if ($csp | type) == "string" and ($csp | test("default-src") | not)
          then "CSP has no default-src" else empty end )
   end),
  (if (.app.security.devCsp // null) != null
   then (.app.security.devCsp | tokens | map(select(remote and (startswith("http://localhost") | not))) | unique | .[]
         | "devCsp allows a remote source: \(.)")
   else empty end),
  ((.plugins // {}) | keys[] | select(. != "updater") | "plugins.\(.) is configured"),
  (if (.plugins // {}) | has("updater") then
     (.plugins.updater) as $u
     | (if (($u.pubkey // "") | length) == 0 then "plugins.updater has no pubkey" else empty end),
       (if ($u.requireSignedVersion // false) != true
        then "plugins.updater.requireSignedVersion is not true" else empty end),
       (if (($u.endpoints // []) | length) > 0
        then "plugins.updater names endpoints; the version must come from Mneme'"'"'s own check" else empty end),
       ($u | to_entries[] | select((.key | test("^dangerous|^allow-?downgrades$"; "i")) and .value == true)
        | "plugins.updater.\(.key) is on")
   else empty end),
  (if (.bundle.createUpdaterArtifacts // false) != false then "bundle.createUpdaterArtifacts is on" else empty end),
  (if (.build.frontendDist // "" | tostring | test("^https?:"; "i")) then "build.frontendDist is a remote URL" else empty end),
  ((.app.windows // [])[] | select((.url // "") | test("^(https?|wss?):"; "i")) | "window \(.label // "?") loads a remote URL: \(.url)")
'
MAIN_CONF="src-tauri/tauri.conf.json"
check_conf() { # label, then the files to merge in order
    local label="$1" problems
    shift
    problems="$(jq -r -s 'reduce .[] as $c ({}; . * $c) | '"$CONFIG_CHECK" "$@")" || {
        echo "error: could not read $label" >&2
        exit 2
    }
    if [ -n "$problems" ]; then
        while IFS= read -r line; do fail "$label: $line"; done <<EOF
$problems
EOF
    else
        pass "$label"
    fi
}
check_conf "$MAIN_CONF" "$MAIN_CONF"
# Every other config file in src-tauri is merged over the main one by the Tauri
# CLI (platform files automatically, the rest with --config), so check each as
# it would be used.
for overlay in src-tauri/tauri.*.conf.json; do
    [ -e "$overlay" ] || continue
    [ "$overlay" = "$MAIN_CONF" ] && continue
    check_conf "$MAIN_CONF + $overlay" "$MAIN_CONF" "$overlay"
done

CAP_PROBLEMS=""
for cap in src-tauri/capabilities/*.json; do
    [ -e "$cap" ] || continue
    found="$(jq -r --arg f "$cap" '
        (if has("remote") then "\($f): grants commands to remote URLs (\"remote\")" else empty end),
        ((.permissions // [])[] | (if type == "object" then .identifier else . end)
         | select(test("^(http|websocket|updater|upload|shell):"))
         | "\($f): permission \(.)")' "$cap")"
    [ -n "$found" ] && CAP_PROBLEMS="$CAP_PROBLEMS$found
"
done
if [ -n "$CAP_PROBLEMS" ]; then
    while IFS= read -r line; do
        [ -n "$line" ] && fail "$line"
    done <<EOF
$CAP_PROBLEMS
EOF
else
    pass "capabilities grant nothing remote and no network, shell or updater permission"
fi

echo "5. Sockets from the standard library, outside the network crates"
# A dependency audit cannot see std::net, which needs no crate. This is a text
# search of our own sources only; it does not look inside dependencies. The
# allowed dirs are plain paths (letters, digits, - and /), so they can be
# joined into a regular expression as they are.
ALLOWED_DIRS_RE="^($(echo "$NETWORK_DIRS" | paste -s -d '|' -))/"
STD_NET="$(grep -rnE 'std::net|TcpStream|TcpListener|UdpSocket|UnixStream|UnixListener|UnixDatagram' \
    --include='*.rs' crates/*/src src-tauri/src 2>/dev/null \
    | grep -v -E "$ALLOWED_DIRS_RE" || true)"
if [ -n "$STD_NET" ]; then
    while IFS= read -r line; do fail "socket type named in $line"; done <<EOF
$STD_NET
EOF
else
    pass "no socket types named in workspace sources outside $(echo "$NETWORK_DIRS" | paste -s -d ' ' -)"
fi

echo
if [ "$FAILURES" -gt 0 ]; then
    echo "Local-only audit FAILED: $FAILURES problem(s)."
    exit 1
fi
echo "Local-only audit passed."
