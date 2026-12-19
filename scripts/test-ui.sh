#!/usr/bin/env bash
set -euo pipefail

: "${STRATA_TEST_ICD:?Run via nix develop -c just test-ui}"
: "${STRATA_TEST_FONTS:?Missing test font configuration}"
mkdir -p "$1/screenshots"
# Start X inside a private namespace. Only the screenshot directory is writable
# outside the sandbox. Never inherit live display, D-Bus or credential variables.
exec bwrap --unshare-all --die-with-parent --new-session --clearenv \
  --ro-bind /nix/store /nix/store \
  --symlink "$(readlink -f "$(command -v bash)")" /bin/sh \
  --dev /dev --proc /proc --tmpfs /tmp --dir /tmp/.X11-unix \
  --dir /home/test --dir /run/test --dir /fixture --chdir /fixture \
  --ro-bind "$PWD/tests/desktop.py" /test.py \
  --ro-bind "$PWD/manifest.example.json" /fixture/manifest.json \
  --bind "$1/screenshots" /shots \
  --setenv OMP_THREAD_LIMIT 1 --setenv HOME /home/test --setenv USER test --setenv LANG C.UTF-8 \
  --setenv PATH "$PATH" --setenv XDG_RUNTIME_DIR /run/test \
  --setenv FONTCONFIG_FILE "$STRATA_TEST_FONTS" \
  --setenv VK_DRIVER_FILES "$STRATA_TEST_ICD" --setenv RUST_BACKTRACE 1 \
  --setenv STRATA_FLAKE_DIR /fixture \
  -- "$(command -v xvfb-run)" -e /shots/xvfb.log -a -s '-screen 0 1440x960x24 -nolisten tcp' \
  python3 /test.py "$2/bin/strata-desktop"
