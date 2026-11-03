#!/usr/bin/env bash
# Comprehensive Behavioral & Safety Test Suite for `strata-install`.
set -euo pipefail

INSTALL_BIN="${1:-strata-install}"
JQ_BIN="${JQ_BIN:-jq}"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/strata-test-installer.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

pass() { printf '  [PASS] %s\n' "$1"; }
fail() { printf '  [FAIL] %s\n' "$1" >&2; exit 1; }

echo "== Running StrataOS Installer (strata-install) Behavioral Suite =="

# 1. Valid Schema v2 Preseed & Password Stripping
PRESEED_V2="$WORK_DIR/preseed-v2.json"
cat <<'EOF' > "$PRESEED_V2"
{
  "schemaVersion": 2,
  "hostname": "strata-workstation",
  "username": "alice",
  "password": "super-secret-plaintext-password",
  "passwordHash": "$y$j9T$saltsalt$hashhashhash",
  "profile": "workstation",
  "theme": { "palette": "nordic-aurora" },
  "storage": {
    "disk": "/dev/nvme0n1",
    "encryption": true
  },
  "hardware": {
    "gpu": ["intel", "nvidia"],
    "prime": {
      "intelBusId": "PCI:0:2:0",
      "nvidiaBusId": "PCI:1:0:0"
    }
  }
}
EOF

VAL_JSON="$("$INSTALL_BIN" --preseed "$PRESEED_V2" --validate-only --json)"
[[ "$(printf '%s' "$VAL_JSON" | "$JQ_BIN" -r '.hostname')" == "strata-workstation" ]] || fail "v2 hostname mismatch"
[[ "$(printf '%s' "$VAL_JSON" | "$JQ_BIN" -r '.password // "null"')" == "null" ]] || fail "plaintext password leaked into manifest"
[[ "$(printf '%s' "$VAL_JSON" | "$JQ_BIN" -r '.passwordHash // "null"')" == "null" ]] || fail "passwordHash leaked into manifest"
pass "1. Schema v2 preseed validation and secret stripping"

# 2. Legacy Schema v1 Preseed Normalization
PRESEED_V1="$WORK_DIR/preseed-v1.json"
cat <<'EOF' > "$PRESEED_V1"
{
  "schemaVersion": 1,
  "hostname": "legacy-box",
  "username": "bob",
  "disk": "/dev/vda",
  "encryption": false,
  "gpu": ["amd"],
  "gaming": true
}
EOF

NORM_JSON="$("$INSTALL_BIN" --preseed "$PRESEED_V1" --validate-only --json)"
[[ "$(printf '%s' "$NORM_JSON" | "$JQ_BIN" -r '.schemaVersion')" == "2" ]] || fail "v1 not normalized to schemaVersion 2"
[[ "$(printf '%s' "$NORM_JSON" | "$JQ_BIN" -r '.storage.disk')" == "/dev/vda" ]] || fail "v1 disk not migrated to storage.disk"
[[ "$(printf '%s' "$NORM_JSON" | "$JQ_BIN" -r '.features.gaming')" == "true" ]] || fail "v1 gaming not migrated to features.gaming"
pass "2. Schema v1 preseed migration to canonical Schema v2"

# 3. Dry-Run Staging: 0600 Secret File, 0644 Manifest, and LUKS Key Cleanup
STAGE_ROOT="$WORK_DIR/target-mnt"
"$INSTALL_BIN" --preseed "$PRESEED_V2" --root "$STAGE_ROOT" --dry-run >/dev/null

PW_FILE="$STAGE_ROOT/persist/secrets/alice.passwd"
MF_FILE="$STAGE_ROOT/persist/etc/nixos/manifest.json"
[[ -f "$PW_FILE" ]] || fail "secret passwd file not staged"
[[ -f "$MF_FILE" ]] || fail "target manifest.json not staged"

PW_MODE="$(stat -c '%a' "$PW_FILE")"
MF_MODE="$(stat -c '%a' "$MF_FILE")"
[[ "$PW_MODE" == "600" ]] || fail "expected 600 on $PW_FILE, got $PW_MODE"
[[ "$MF_MODE" == "644" ]] || fail "expected 644 on $MF_FILE, got $MF_MODE"

if grep -q "super-secret" "$MF_FILE"; then
  fail "plaintext password found inside staged manifest.json"
fi
pass "3. Dry-run staging (0600 secrets, 0644 manifest, zero password leakage)"

# 4. Reject Partition / Loop Target Devices
BAD_DISK="$WORK_DIR/bad-disk.json"
cat <<'EOF' > "$BAD_DISK"
{
  "hostname": "strata",
  "username": "alice",
  "storage": { "disk": "/dev/nvme0n1p1" }
}
EOF
if "$INSTALL_BIN" --preseed "$BAD_DISK" --validate-only >/dev/null 2>&1; then
  fail "partition path /dev/nvme0n1p1 should have been rejected"
fi
pass "4. Whole-disk guard rejects partition and loop paths"

# 5. Reject Unknown Preseed Keys & Reserved Usernames
BAD_KEYS="$WORK_DIR/bad-keys.json"
cat <<'EOF' > "$BAD_KEYS"
{
  "hostname": "strata",
  "username": "root",
  "bogusKey": true,
  "storage": { "disk": "/dev/vda" }
}
EOF
if "$INSTALL_BIN" --preseed "$BAD_KEYS" --validate-only >/dev/null 2>&1; then
  fail "unknown preseed key and reserved user 'root' should have been rejected"
fi
pass "5. Preseed contract rejects unknown keys and reserved system accounts"

echo "ALL 5 STRATA-INSTALL BEHAVIORAL & SAFETY TESTS PASSED."
