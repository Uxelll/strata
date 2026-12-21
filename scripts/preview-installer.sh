#!/usr/bin/env bash
# Run the incremental binary with only a local display socket and read-only inputs.
set -euo pipefail
: "${STRATA_TEST_ICD:?Run nix develop -c just installer}"
display=()
if [[ -n ${WAYLAND_DISPLAY:-} ]]; then
  socket=$WAYLAND_DISPLAY
  [[ $socket = /* ]] || socket="$XDG_RUNTIME_DIR/$socket"
  display=(--ro-bind "$socket" /run/test/wayland-0 --setenv WAYLAND_DISPLAY wayland-0)
elif [[ ${DISPLAY:-} =~ ^:([0-9]+)(\.[0-9]+)?$ ]]; then
  socket="/tmp/.X11-unix/X${BASH_REMATCH[1]}"
  display=(--ro-bind "$socket" "$socket" --setenv DISPLAY "$DISPLAY")
  auth=${XAUTHORITY:-$HOME/.Xauthority}
  if [[ -r $auth ]]; then
    display+=(--ro-bind "$auth" /home/test/.Xauthority)
  fi
else
  echo "Installer preview needs a local Wayland or X11 session." >&2
  exit 1
fi
[[ -S $socket ]] || { echo "Missing display socket: $socket" >&2; exit 1; }

# Reuse the locked Nix sources even with an empty crates.io cache.
vendor=$(nix build --no-link --print-out-paths .#strata-desktop.cargoDeps)
cargo --config 'source.crates-io.replace-with="vendored-sources"' \
  --config "source.vendored-sources.directory=\"$vendor\"" \
  build --offline --locked --target-dir target -p strata-desktop

# Simulation can be switched off in the UI. Keep devices, system buses, network
# and writable host paths outside the namespace for the whole session.
# Model a 64 GiB drive in sysfs only. No /dev/vda exists.
exec bwrap --unshare-all --die-with-parent --new-session --clearenv \
  --ro-bind /nix/store /nix/store --dev /dev --proc /proc --tmpfs /tmp \
  --dir /sys/firmware/efi --ro-bind "$PWD/flake.nix" /fixture/flake.nix \
  --file 3 /sys/block/vda/size 3<<<134217728 \
  --file 4 /sys/block/vda/device/model 4<<<"Strata preview disk" \
  --dir /home/test --perms 0700 --dir /run/test --dir /fixture --chdir /fixture \
  --ro-bind "$PWD/target/debug/strata-desktop" /preview \
  --ro-bind "$PWD/manifest.origin.json" /fixture/manifest.json \
  --setenv HOME /home/test --setenv USER test --setenv LANG C.UTF-8 \
  --setenv PATH "$PATH" --setenv LD_LIBRARY_PATH "$LD_LIBRARY_PATH" \
  --setenv XDG_RUNTIME_DIR /run/test --setenv FONTCONFIG_FILE "$STRATA_TEST_FONTS" \
  --setenv VK_DRIVER_FILES "$STRATA_TEST_ICD" --setenv STRATA_FLAKE_DIR /fixture \
  --setenv STRATA_EDITION origin --setenv STRATA_INSTALLER_MODE 1 --setenv STRATA_DRY_RUN 1 \
  "${display[@]}" -- /preview
