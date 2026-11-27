#!/usr/bin/env bash
# StrataOS Automated Performance Benchmark Suite (hyperfine).
# Measures CLI preflight latency (`STRATA_SELF_TEST=1`) and, when a Wayland/X11
# compositor is present, real GPUI window startup-to-first-frame (`STRATA_AUTO_CLOSE_MS=1`).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_BIN="${1:-${STRATA_DESKTOP_BIN:-strata-desktop}}"
HYPERFINE_BIN="${HYPERFINE_BIN:-hyperfine}"

if ! command -v "$HYPERFINE_BIN" >/dev/null 2>&1; then
  echo "error: hyperfine not found (set HYPERFINE_BIN or run inside 'nix develop')" >&2
  exit 1
fi
if ! command -v "$APP_BIN" >/dev/null 2>&1 && [[ ! -x "$APP_BIN" ]]; then
  echo "error: strata-desktop binary not found at '$APP_BIN'" >&2
  exit 1
fi

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/strata-bench.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

mkdir -p "$WORK_DIR/etc/nixos" "$WORK_DIR/persist/secrets" "$WORK_DIR/persist/.snapshots" "$WORK_DIR/home/.config"
cp "$ROOT_DIR/manifest.example.json" "$WORK_DIR/etc/nixos/manifest.json"
chmod 0700 "$WORK_DIR/persist/secrets"

unset STRATA_CONFIG_FILE STRATA_MANIFEST STRATA_DRY_RUN
export STRATA_FLAKE_DIR="$WORK_DIR/etc/nixos"
export STRATA_PERSIST_ROOT="$WORK_DIR/persist"
export STRATA_LOCK_FILE="$WORK_DIR/strata.lock"
export HOME="$WORK_DIR/home"
export XDG_CONFIG_HOME="$WORK_DIR/home/.config"

printf -v CMD_APP 'STRATA_SELF_TEST=1 %q' "$APP_BIN"
printf -v CMD_JQ 'jq -r %q %q >/dev/null' '{hostname: .hostname, profile: .profile, palette: .theme.palette}' "$WORK_DIR/etc/nixos/manifest.json"

echo "== StrataOS Desktop Quantitative Performance Benchmark Suite =="

"$HYPERFINE_BIN" --shell=default --warmup 5 --runs 40 \
  --export-markdown "$WORK_DIR/desktop-bench.md" \
  "$CMD_APP" \
  "$CMD_JQ"

cat "$WORK_DIR/desktop-bench.md"

if [[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]]; then
  echo ""
  echo "== GPUI Window Startup & First-Frame Benchmark (STRATA_AUTO_CLOSE_MS=1) =="
  printf -v CMD_GUI 'STRATA_AUTO_CLOSE_MS=1 %q' "$APP_BIN"
  "$HYPERFINE_BIN" --shell=default --warmup 1 --runs 5 \
    --export-markdown "$WORK_DIR/gpui-bench.md" \
    "$CMD_GUI"
  cat "$WORK_DIR/gpui-bench.md"
fi
