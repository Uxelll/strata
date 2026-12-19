#!/usr/bin/env bash
# Run the installed binary through the LiveCD launcher without a display or GC.
set -euo pipefail
[[ $EUID != 0 ]] || { echo "Run the launcher tests unprivileged" >&2; exit 1; }
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
test -x "$1/bin/strata-desktop"
desktop="$1/bin/strata-desktop"
mkdir "$fixture/bin"
cat > "$fixture/bin/strata-desktop" <<'SH'
#!/usr/bin/env bash
set -eu
test "$STRATA_INSTALLER_MODE" = 1
test "$STRATA_EDITION" = "$EXPECTED_EDITION"
test "$STRATA_FLAKE_DIR" = "$HOME"
exec "$DESKTOP"
SH
chmod +x "$fixture/bin/strata-desktop"
for tool in nix nix-store; do
  cat > "$fixture/bin/$tool" <<'SH'
#!/usr/bin/env bash
touch "$HOME/unexpected-build"
exit 1
SH
  chmod +x "$fixture/bin/$tool"
done
launch() {
  env -i HOME="$fixture" PATH="$fixture/bin:$PATH" DESKTOP="$desktop" EXPECTED_EDITION="$1" \
    STRATA_FLAKE_DIR="$fixture" STRATA_USE_SYSTEM_BIN=1 "${@:2}" ./install.sh
}
if launch origin >"$fixture/log" 2>&1; then
  echo "Launcher accepted a missing display" >&2
  exit 1
fi
grep -F 'no Wayland or X11 display' "$fixture/log"
cp manifest.origin.json "$fixture/manifest.json"
launch origin STRATA_SELF_TEST=1 | grep -F 'self-test OK (edition=origin, host=strata-origin,'
# An explicit edition takes precedence over the test host's /etc/strata/edition.
jq '.edition = "standard"' manifest.example.json > "$fixture/manifest.json"
launch standard STRATA_SELF_TEST=1 STRATA_EDITION=standard | grep -F 'self-test OK (edition=standard, host=strata,'
test ! -e "$fixture/unexpected-build"
