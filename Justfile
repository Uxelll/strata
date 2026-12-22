# StrataOS Engineering Automation Recipes

default: check

# Build the native GPUI 0.2.2 desktop application, launchers, icons, and Polkit policy
build:
    nix --extra-experimental-features 'nix-command flakes' build .#strata-desktop --no-link

# Build the multi-toolkit WCAG-verified themes pack
build-themes:
    nix --extra-experimental-features 'nix-command flakes' build .#strata-themes-pack --no-link

# Run ShellCheck across all shell scripts
lint:
    shellcheck install.sh scripts/*.sh

# Run WCAG 2.1 AA/AAA and perceptual hue audit across all palettes
audit-design:
    nix build .#checks.x86_64-linux.design-system --no-link

# Verify Origin defaults and user overrides
check-origin:
    nix build .#checks.x86_64-linux.origin --no-link

# Run hyperfine startup & controller self-test latency benchmarks
bench:
    bash scripts/bench.sh "$(nix build .#strata-desktop --no-link --print-out-paths | head -n 1)/bin/strata-desktop"

# Quick local diagnostics, without building the desktop
check-fast:
    scripts/verify.sh check-fast

# Rust core and privilege helper tests
test-core:
    scripts/verify.sh test-core

# Incremental Cargo workspace tests (fast inner loop; use test-integration/check before push)
test-fast:
    cargo test --workspace --offline

# Application self-test, Rust suites, linkage and packaging
test-integration:
    scripts/verify.sh test-integration

test: test-integration

# Real GPUI windows in a disposable virtual display
test-ui:
    scripts/verify.sh test-ui

# Check the packaged application and exercise its graphical workflows
test-e2e: test-integration test-ui

# Build the fast, lightweight Origin ISO for quick testing (no offline store seed)
iso-lite:
    nix --extra-experimental-features 'nix-command flakes' build --cores "$(nproc)" --max-jobs 2 .#origin-iso-lite

# Install versioned repository git hooks (.githooks/pre-commit and pre-push)
hooks:
    git config core.hooksPath .githooks

# All 12 host-platform Nix checks
check:
    scripts/verify.sh check

# Evaluate the complete Origin GNOME system without building an image.
vm-fast:
    nix eval --offline --raw .#nixosConfigurations.strata-origin-gnome.config.system.build.toplevel.drvPath

# Boot the verified installation from power-off.
vm-smoke:
    python3 tests/install-vm.py --gnome smoke

# Activate and test the current tracked Origin GNOME build in a disposable guest.
vm-resume:
    python3 tests/install-vm.py --gnome resume

# Always install onto a blank disk and cold boot twice.
vm-install:
    python3 tests/install-vm.py --gnome install

# Preview installer edits incrementally, with host disks and services hidden
installer:
    bash scripts/preview-installer.sh

# Complete a real installation from the lightweight network ISO in the documented 6 GiB VM
vm-lite:
    python3 tests/install-vm.py --lite

# Verify a replacement disk reusing the target device number aborts before Disko
vm-disk-replace:
    python3 -B tests/disk-replacement-vm.py

# Boot the existing ISO in UEFI with a disposable installation target
vm-iso output="result":
    #!/usr/bin/env bash
    set -euo pipefail
    images=({{quote(output)}}/iso/*.iso)
    [[ ${#images[@]} == 1 && -f ${images[0]} ]] || { echo "Build .#origin-iso or run just iso-lite first" >&2; exit 1; }
    temp=$(mktemp -d)
    trap 'rm -rf -- "$temp"' EXIT
    firmware="$(dirname "$(realpath "$(command -v qemu-system-x86_64)")")/../share/qemu"
    cp "$firmware/edk2-i386-vars.fd" "$temp/vars.fd"
    chmod u+w "$temp/vars.fd"
    qemu-img create -f qcow2 "$temp/target" 40G
    qemu-system-x86_64 -machine q35,accel=kvm:tcg -m 6G -smp 4 -vga virtio -device usb-ehci -device usb-tablet \
      -drive if=pflash,format=raw,readonly=on,file="$firmware/edk2-x86_64-code.fd" \
      -drive if=pflash,format=raw,file="$temp/vars.fd" \
      -drive if=virtio,format=qcow2,file="$temp/target" -cdrom "${images[0]}" -boot once=d
