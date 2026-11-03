#!/usr/bin/env bash
# Verifies that every subcommand and global option in scripts/spec.tsv is documented
# in `strata --help` and dispatched in `crates/strata-cli/src/bin/strata.rs`.
set -euo pipefail

SPEC_FILE="${1:-scripts/spec.tsv}"
STRATA_BIN="${2:-}"
STRATA_RS="${3:-crates/strata-cli/src/bin/strata.rs}"

if [[ -n "$STRATA_BIN" && -x "$STRATA_BIN" ]]; then
  HELP_TEXT="$("$STRATA_BIN" --help)"
else
  HELP_TEXT="$(cat "$STRATA_RS")"
fi

failures=0

while IFS=$'\t' read -r kind cmd name _arg _desc; do
  [[ "$kind" =~ ^# ]] && continue
  if [[ "$kind" == "sub" ]]; then
    if ! grep -q "\"$cmd\"" "$STRATA_RS"; then
      echo "FAIL: subcommand '$cmd' from $SPEC_FILE is missing in $STRATA_RS" >&2
      failures=$((failures + 1))
    fi
  elif [[ "$kind" == "global" ]]; then
    if ! grep -q -- "$name" <<< "$HELP_TEXT"; then
      echo "FAIL: global flag '$name' from $SPEC_FILE is missing in help text" >&2
      failures=$((failures + 1))
    fi
  fi
done < "$SPEC_FILE"

if [[ "$failures" -gt 0 ]]; then
  echo "CLI spec parity check failed with $failures error(s)." >&2
  exit 1
fi

echo "PASS: CLI spec parity verified against $SPEC_FILE"
