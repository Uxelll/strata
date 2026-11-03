#!/usr/bin/env bash
# StrataOS Automated Performance Benchmark Suite (hyperfine + Nix evaluation profiling).
set -euo pipefail

STRATA_BIN="${1:-strata}"
THEME_BIN="${2:-strata-theme}"
HYPERFINE_BIN="${HYPERFINE_BIN:-hyperfine}"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/strata-bench.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

cp /home/mehti/Documents/distro/manifest.example.json "$WORK_DIR/manifest.json"
mkdir -p "$WORK_DIR/persist/secrets" "$WORK_DIR/persist/.snapshots"
chmod 0700 "$WORK_DIR/persist/secrets"

echo "== StrataOS Quantitative Performance Benchmark Suite =="

"$HYPERFINE_BIN" --warmup 5 --runs 30 \
  --export-json "$WORK_DIR/cli-bench.json" \
  --export-markdown "$WORK_DIR/cli-bench.md" \
  "$STRATA_BIN --version" \
  "$STRATA_BIN --manifest $WORK_DIR/manifest.json --persist-root $WORK_DIR/persist status --json" \
  "$STRATA_BIN --manifest $WORK_DIR/manifest.json --persist-root $WORK_DIR/persist doctor --json" \
  "$THEME_BIN --manifest $WORK_DIR/manifest.json list --json"

cat "$WORK_DIR/cli-bench.md"
