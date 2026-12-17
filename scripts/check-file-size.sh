#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
case "$#:$*" in
    0:) report=0 ;;
    1:--report) report=1 ;;
    *) printf '%s\n' 'Usage: check-file-size.sh [--report]' >&2; exit 2 ;;
esac

failed=0
sizes=$(find . \( -path './.git' -o -path './target' \) -prune -o \
    -type f \( -name '*.rs' -o -path './extension/*.js' \) -exec sh -c '
        report=$1
        shift
        failed=0
        for file do
            case "$file" in
                *.rs) limit=600 ;;
                *) limit=400 ;;
            esac
            if lines=$(awk "END { print NR + 0 }" "$file"); then
                if [ "$report" -eq 1 ]; then
                    printf "%4s %s\n" "$lines" "${file#./}"
                fi
                if [ "$lines" -gt "$limit" ]; then
                    printf "%s: %s lines (limit: %s)\n" "${file#./}" "$lines" "$limit" >&2
                    failed=1
                elif [ "$limit" -eq 600 ] && [ "$lines" -ge 500 ]; then
                    printf "Warning: %s: %s lines (limit: %s)\n" "${file#./}" "$lines" "$limit" >&2
                fi
            else
                failed=1
            fi
        done
        exit "$failed"
    ' sh "$report" {} +) || failed=1

if [ "$report" -eq 1 ]; then
    printf '%s\n' 'Longest source files (up to 20):'
    printf '%s\n' "$sizes" | LC_ALL=C sort -k1,1nr -k2 | head -n 20
fi

[ "$failed" -eq 0 ] || exit 1
printf '%s\n' 'All Rust source and extension JavaScript files are within their line limits.'
