#!/usr/bin/env bash
# Comprehensive Behavioral Test Suite for `strata` and `strata-theme`.
set -euo pipefail

STRATA_BIN="${1:-strata}"
THEME_BIN="${2:-strata-theme}"
JQ_BIN="${JQ_BIN:-jq}"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/strata-test-cli.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

FLAKE_DIR="$WORK_DIR/etc/nixos"
PERSIST_DIR="$WORK_DIR/persist"
HOME_DIR="$WORK_DIR/home"
LOCK_FILE="$WORK_DIR/strata.lock"
CFG_FILE="$WORK_DIR/config.yaml"

mkdir -p "$FLAKE_DIR" "$PERSIST_DIR/secrets" "$PERSIST_DIR/.snapshots" "$HOME_DIR/.config"
chmod 0700 "$PERSIST_DIR/secrets"

export HOME="$HOME_DIR"
export STRATA_FLAKE_DIR="$FLAKE_DIR"
export STRATA_PERSIST_ROOT="$PERSIST_DIR"
export STRATA_LOCK_FILE="$LOCK_FILE"

pass() { printf '  [PASS] %s\n' "$1"; }
fail() { printf '  [FAIL] %s\n' "$1" >&2; exit 1; }

echo "== Running StrataOS Control Plane Behavioral Suite =="

# 1. Version & Help
"$STRATA_BIN" --version | grep -q "strata 2.0.0" || fail "version mismatch"
"$STRATA_BIN" --help | grep -q "DECLARATIVE STATE COMMANDS" || fail "help output missing section"
pass "1. CLI version and help output"

# 2. 4-Layer Configuration Precedence (Flag > Env > File > Default)
cat <<EOF > "$CFG_FILE"
flake_dir: /from/config/file
verbose: true
color: never
EOF

CFG_JSON="$(STRATA_CONFIG_FILE="$CFG_FILE" STRATA_FLAKE_DIR="/from/env" "$STRATA_BIN" --flake "$FLAKE_DIR" config show --origin --json)"
[[ "$(printf '%s' "$CFG_JSON" | "$JQ_BIN" -r '.flake_dir.value')" == "$FLAKE_DIR" ]] || fail "flag did not override env"
[[ "$(printf '%s' "$CFG_JSON" | "$JQ_BIN" -r '.flake_dir.origin')" == "flag" ]] || fail "expected flag origin"
[[ "$(printf '%s' "$CFG_JSON" | "$JQ_BIN" -r '.verbose.value')" == "true" ]] || fail "file verbose not loaded"
[[ "$(printf '%s' "$CFG_JSON" | "$JQ_BIN" -r '.verbose.origin')" == "file" ]] || fail "expected file origin"
pass "2. 4-layer config hierarchy & origin tracking"

# 3. Manifest Initialization (`strata setup`) & Status
"$STRATA_BIN" setup --hostname strata-dev --username alice --profile desktop --palette obsidian-cyan --disk /dev/vda >/dev/null
[[ -f "$FLAKE_DIR/manifest.json" ]] || fail "manifest.json not created"
STATUS_JSON="$("$STRATA_BIN" status --json)"
[[ "$(printf '%s' "$STATUS_JSON" | "$JQ_BIN" -r '.hostname')" == "strata-dev" ]] || fail "status hostname mismatch"
[[ "$(printf '%s' "$STATUS_JSON" | "$JQ_BIN" -r '.manifest_valid')" == "true" ]] || fail "manifest should be valid"
pass "3. Manifest setup and status --json"

# 4. Transactional Package Management (`strata pkg`)
"$STRATA_BIN" pkg add htop ripgrep >/dev/null
"$STRATA_BIN" pkg add htop >/dev/null # idempotency check
[[ -f "$FLAKE_DIR/manifest.json.bak" ]] || fail "atomic backup manifest.json.bak not created"
PKG_JSON="$("$STRATA_BIN" pkg list --json)"
[[ "$(printf '%s' "$PKG_JSON" | "$JQ_BIN" 'length')" == "2" ]] || fail "expected 2 packages"
"$STRATA_BIN" pkg remove htop >/dev/null
PKG_JSON2="$("$STRATA_BIN" pkg list --json)"
[[ "$(printf '%s' "$PKG_JSON2" | "$JQ_BIN" -r '.[0]')" == "ripgrep" ]] || fail "expected ripgrep remaining"
pass "4. Transactional package mutations (add/list/remove/idempotency)"

# 5. Selective Persistence Management (`strata persist`)
"$STRATA_BIN" persist add --system /srv/containers >/dev/null
"$STRATA_BIN" persist add --user Work >/dev/null
PERSIST_JSON="$("$STRATA_BIN" persist status --json)"
[[ "$(printf '%s' "$PERSIST_JSON" | "$JQ_BIN" -r '.system_directories[0]')" == "/srv/containers" ]] || fail "system persist dir missing"
[[ "$(printf '%s' "$PERSIST_JSON" | "$JQ_BIN" -r '.user_directories[0]')" == "Work" ]] || fail "user persist dir missing"
if "$STRATA_BIN" persist add --user "../escape" >/dev/null 2>&1; then
  fail "path traversal '../escape' should have been rejected"
fi
pass "5. Selective persistence mutations and path traversal rejection"

# 6. Feature & Profile Switching (`strata feature`, `strata profile`)
"$STRATA_BIN" feature enable gaming >/dev/null
FEAT_JSON="$("$STRATA_BIN" feature list --json)"
[[ "$(printf '%s' "$FEAT_JSON" | "$JQ_BIN" -r '.gaming')" == "true" ]] || fail "gaming feature not enabled"
"$STRATA_BIN" profile set laptop >/dev/null
PROF_JSON="$("$STRATA_BIN" profile show --json)"
[[ "$(printf '%s' "$PROF_JSON" | "$JQ_BIN" -r '.active')" == "laptop" ]] || fail "profile not updated to laptop"
set +e
"$STRATA_BIN" profile set invalid-profile >/dev/null 2>&1
RC=$?
set -e
[[ "$RC" -eq 2 ]] || fail "expected exit code 2 for invalid profile, got $RC"
pass "6. Feature toggles and profile switching"

# 7. SSH Key & Lockout Prevention (`strata ssh`)
TEST_KEY="ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4f1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0 alice@strata"
"$STRATA_BIN" ssh add-key "$TEST_KEY" >/dev/null
"$STRATA_BIN" ssh enable >/dev/null
SSH_JSON="$("$STRATA_BIN" ssh list --json)"
[[ "$(printf '%s' "$SSH_JSON" | "$JQ_BIN" -r '.enable')" == "true" ]] || fail "ssh not enabled"
[[ "$(printf '%s' "$SSH_JSON" | "$JQ_BIN" -r '.authorizedKeys[0]')" == "$TEST_KEY" ]] || fail "ssh key mismatch"
pass "7. OpenSSH declarative key management"

# 8. Declarative Monitor Topology (`strata display`)
"$STRATA_BIN" display set-monitor DP-1 --mode 2560x1440@165 --scale 1.25 --vrr automatic >/dev/null
DISP_JSON="$("$STRATA_BIN" display list --json)"
[[ "$(printf '%s' "$DISP_JSON" | "$JQ_BIN" -r '.[0].output')" == "DP-1" ]] || fail "display output DP-1 missing"
[[ "$(printf '%s' "$DISP_JSON" | "$JQ_BIN" -r '.[0].scale')" == "1.25" ]] || fail "display scale mismatch"
"$STRATA_BIN" display clear-monitors >/dev/null
pass "8. Declarative Wayland monitor topology"

# 9. Runtime & Persistent Theme Switching (`strata-theme`)
THEME_LIST="$("$THEME_BIN" --manifest "$FLAKE_DIR/manifest.json" list --json)"
[[ "$(printf '%s' "$THEME_LIST" | "$JQ_BIN" 'length')" == "7" ]] || fail "expected 7 palettes"
"$THEME_BIN" --manifest "$FLAKE_DIR/manifest.json" apply alabaster-ink --persist >/dev/null
CUR_THEME="$("$THEME_BIN" --manifest "$FLAKE_DIR/manifest.json" current --json)"
[[ "$(printf '%s' "$CUR_THEME" | "$JQ_BIN" -r '.id')" == "alabaster-ink" ]] || fail "active theme not switched to alabaster-ink"
[[ "$(printf '%s' "$CUR_THEME" | "$JQ_BIN" -r '.mode')" == "light" ]] || fail "alabaster-ink should be light mode"
pass "9. Multi-toolkit runtime & persistent theme switching"

# 10. Dry-Run Lifecycle & Mutual Exclusion Validation
REBUILD_DRY="$("$STRATA_BIN" --dry-run rebuild --ask --json)"
[[ "$(printf '%s' "$REBUILD_DRY" | "$JQ_BIN" -r '.action')" == "switch" ]] || fail "dry-run rebuild action mismatch"
[[ "$(printf '%s' "$REBUILD_DRY" | "$JQ_BIN" -r '.ask')" == "true" ]] || fail "dry-run rebuild ask mismatch"
set +e
"$STRATA_BIN" clean --keep 5 --keep-since 7d >/dev/null 2>&1
CLEAN_RC=$?
set -e
[[ "$CLEAN_RC" -eq 2 ]] || fail "expected exit code 2 for mutually exclusive --keep and --keep-since"
pass "10. Dry-run lifecycle and clean flag mutual exclusion"

# 11. Doctor & Stateless Drift Audit (`strata doctor`, `strata audit`)
mkdir -p "$HOME_DIR/UnpersistedFolder"
printf 'hash\n' > "$PERSIST_DIR/secrets/alice.passwd"
chmod 0644 "$PERSIST_DIR/secrets/alice.passwd"

set +e
DOC_BAD="$("$STRATA_BIN" doctor --json)"
DOC_RC=$?
set -e
[[ "$DOC_RC" -eq 1 ]] || fail "doctor should fail when secret passwd mode is 0644"
[[ "$(printf '%s' "$DOC_BAD" | "$JQ_BIN" -r '.unpersisted_home[0]')" == "UnpersistedFolder" ]] || fail "doctor did not detect UnpersistedFolder"

chmod 0600 "$PERSIST_DIR/secrets/alice.passwd"
rmdir "$HOME_DIR/UnpersistedFolder"
DOC_OK="$("$STRATA_BIN" doctor --json)"
[[ "$(printf '%s' "$DOC_OK" | "$JQ_BIN" -r '.summary.healthy')" == "true" ]] || fail "doctor should report healthy=true after remediation"
pass "11. Doctor & Audit drift detection and secret mode enforcement"

# 12. Advisory flock Concurrency Lock Contention (Exit Code 4)
(
  flock -x 9
  set +e
  "$STRATA_BIN" pkg add jq >/dev/null 2>&1
  LOCK_RC=$?
  set -e
  [[ "$LOCK_RC" -eq 4 ]] || exit 1
) 9>"$LOCK_FILE" || fail "expected exit code 4 (EXIT_LOCKED) under lock contention"
pass "12. Advisory flock concurrency lock contention (exit code 4)"

echo "ALL 12 STRATA CLI BEHAVIORAL TESTS PASSED."
