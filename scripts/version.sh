#!/bin/sh
# Version policy for tokpress releases.
#
# `VERSION.md` at the repository root is the single source of truth for the
# release version. The release workflow reads it with `version.sh read`, finds
# the greatest existing tag with `version.sh latest`, and asks
# `version.sh decide` whether the version is strictly newer. Keeping the policy
# in this script (instead of only in YAML) makes it testable.
#
# Usage:
#   scripts/version.sh read [file]           # normalized version from VERSION.md
#   scripts/version.sh normalize <value>     # strip a leading v, validate
#   scripts/version.sh compare <a> <b>       # greater | same | lower
#   scripts/version.sh decide <a> <latest>   # true | false (empty latest = true)
#   scripts/version.sh latest                # greatest semver on stdin
#
# A version is `X.Y.Z` with optional `-prerelease` and `+build` metadata.
# Build metadata is accepted, ignored for ordering and dropped by `normalize`.
# A leading `v` is normalized. Malformed values exit 2 with an error on stderr.
# The script never reads or prints credentials.

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
LC_ALL=C
export LC_ALL

usage() {
    cat <<'EOF'
Usage: version.sh <command> [arguments]

Commands:
  read [file]          Print the first non-empty, non-comment version line from
                       VERSION.md (default: the repository root file).
  normalize <value>    Validate a version and print it without a leading v.
  compare <a> <b>      Print greater, same or lower.
  decide <a> <latest>  Print true when <a> is strictly newer than <latest>
                       (empty or "none" means no release exists yet).
  latest               Print the greatest valid version read from stdin.
  -h, --help           Show this help.

Exit status is 2 for malformed versions or usage errors.
EOF
}

fail() {
    printf 'version: error: %s\n' "$*" >&2
    exit 2
}

AWK_PROGRAM='
function verr(msg) {
    print "version: error: " msg > "/dev/stderr"
    exit 2
}

# Parse X.Y.Z[-pre][+build]. Fills out[1..3] with the numeric parts,
# out[4] with the prerelease (possibly empty) and out[5] with the canonical
# X.Y.Z[-pre] form. Returns 1 when valid, 0 when malformed.
function parse(v, out,    d, core, pre, build, n, parts, i, ids, m) {
    sub(/^v/, "", v)
    if (v == "") return 0

    d = index(v, "+")
    if (d > 0) {
        build = substr(v, d + 1)
        v = substr(v, 1, d - 1)
        if (build == "") return 0
        m = split(build, ids, ".")
        for (i = 1; i <= m; i++) {
            if (ids[i] !~ /^[0-9A-Za-z-]+$/) return 0
        }
    }

    d = index(v, "-")
    if (d > 0) {
        pre = substr(v, d + 1)
        core = substr(v, 1, d - 1)
        if (pre == "") return 0
    } else {
        pre = ""
        core = v
    }

    n = split(core, parts, ".")
    if (n != 3) return 0
    for (i = 1; i <= 3; i++) {
        if (parts[i] !~ /^(0|[1-9][0-9]*)$/) return 0
        out[i] = parts[i]
    }

    if (pre != "") {
        m = split(pre, ids, ".")
        for (i = 1; i <= m; i++) {
            if (ids[i] !~ /^[0-9A-Za-z-]+$/) return 0
            if (ids[i] ~ /^[0-9]+$/ && ids[i] ~ /^0[0-9]/) return 0
        }
    }

    out[4] = pre
    out[5] = out[1] "." out[2] "." out[3] (pre == "" ? "" : "-" pre)
    return 1
}

# Compare two non-negative decimal strings of any length. String comparison is
# forced with concatenation so awk does not coerce very long numbers to doubles.
function cmp_num(x, y) {
    if (length(x) != length(y)) return length(x) > length(y) ? 1 : -1
    if ((x "") == (y "")) return 0
    return (x "") > (y "") ? 1 : -1
}

# Semver prerelease ordering: no prerelease > any prerelease; numeric
# identifiers compare numerically and sort before alphanumeric identifiers.
function cmp_pre(pa, pb,    na, nb, ia, ib, n, i, x, y, xn, yn) {
    if (pa == "" && pb == "") return 0
    if (pa == "") return 1
    if (pb == "") return -1

    na = split(pa, ia, ".")
    nb = split(pb, ib, ".")
    n = na < nb ? na : nb
    for (i = 1; i <= n; i++) {
        x = ia[i]
        y = ib[i]
        if (x == y) continue
        xn = (x ~ /^[0-9]+$/)
        yn = (y ~ /^[0-9]+$/)
        if (xn && yn) return cmp_num(x, y)
        if (xn) return -1
        if (yn) return 1
        return x < y ? -1 : 1
    }
    if (na == nb) return 0
    return na > nb ? 1 : -1
}

function cmp_versions(a, b,    A, B, r) {
    if (!parse(a, A)) verr("invalid semver: " a)
    if (!parse(b, B)) verr("invalid semver: " b)
    r = cmp_num(A[1], B[1]); if (r != 0) return r
    r = cmp_num(A[2], B[2]); if (r != 0) return r
    r = cmp_num(A[3], B[3]); if (r != 0) return r
    return cmp_pre(A[4], B[4])
}

function result_name(r) {
    if (r > 0) return "greater"
    if (r < 0) return "lower"
    return "same"
}

BEGIN {
    if (mode == "normalize") {
        if (!parse(arg1, A)) verr("invalid semver: " arg1)
        print A[5]
        exit 0
    }
    if (mode == "compare") {
        print result_name(cmp_versions(arg1, arg2))
        exit 0
    }
    if (mode == "decide") {
        if (!parse(arg1, A)) verr("invalid semver: " arg1)
        if (arg2 == "" || arg2 == "none") {
            print "true"
            exit 0
        }
        print (cmp_versions(arg1, arg2) > 0 ? "true" : "false")
        exit 0
    }
}

{
    if (mode != "latest") next
    line = $0
    gsub(/^[ \t]+|[ \t]+$/, "", line)
    if (line == "") next
    if (!parse(line, A)) next
    if (best == "" || cmp_versions(A[5], best) > 0) best = A[5]
}

END {
    if (mode == "latest" && best != "") print best
}
'

run_awk() {
    LC_ALL=C awk -v mode="$1" -v arg1="${2:-}" -v arg2="${3:-}" "$AWK_PROGRAM"
}

command=${1:-}
case "$command" in
    read)
        file=${2:-"$ROOT/VERSION.md"}
        [ -f "$file" ] || fail "version file not found: $file"
        value=$(awk '
            {
                sub(/\r$/, "")
                gsub(/^[ \t]+/, "")
                gsub(/[ \t]+$/, "")
            }
            in_comment {
                if ($0 ~ /-->/) in_comment = 0
                next
            }
            $0 ~ /^<!--/ {
                if ($0 !~ /-->/) in_comment = 1
                next
            }
            $0 == "" || $0 ~ /^#/ { next }
            { print; exit }
        ' "$file")
        [ -n "$value" ] || fail "no version line in $file"
        run_awk normalize "$value"
        ;;
    normalize)
        [ "$#" -ge 2 ] || fail "normalize requires a version"
        run_awk normalize "$2"
        ;;
    compare)
        [ "$#" -ge 3 ] || fail "compare requires two versions"
        run_awk compare "$2" "$3"
        ;;
    decide)
        [ "$#" -ge 2 ] || fail "decide requires a version"
        run_awk decide "$2" "${3:-}"
        ;;
    latest)
        run_awk latest
        ;;
    -h|--help|help)
        usage
        ;;
    "")
        usage >&2
        exit 2
        ;;
    *)
        fail "unknown command '$command' (try --help)"
        ;;
esac
