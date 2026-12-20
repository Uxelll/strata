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

# All 11 host-platform Nix checks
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
