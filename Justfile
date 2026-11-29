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

# Run WCAG 2.1 AA/AAA and perceptual hue audit across all 9 palettes (including Origin Stone & Origin Linen)
audit-design:
    nix build .#checks.x86_64-linux.design-system --no-link

# Verify StrataOS Origin edition defaults, privacy posture, and user override sovereignty
check-origin:
    nix build .#checks.x86_64-linux.origin --no-link

# Run Rust unit tests, self-test, and desktop bundle checks
test:
    nix build .#checks.x86_64-linux.app --no-link

# Run all 13 NixOS architectural, Origin, stateless, storage, performance, security, intelligence, orchestration, resilience, and desktop app checks
check:
    nix build \
      .#checks.x86_64-linux.origin \
      .#checks.x86_64-linux.stateless \
      .#checks.x86_64-linux.storage \
      .#checks.x86_64-linux.performance \
      .#checks.x86_64-linux.network \
      .#checks.x86_64-linux.security \
      .#checks.x86_64-linux.desktop \
      .#checks.x86_64-linux.design-system \
      .#checks.x86_64-linux.intelligence \
      .#checks.x86_64-linux.orchestration \
      .#checks.x86_64-linux.resilience \
      .#checks.x86_64-linux.matrix \
      .#checks.x86_64-linux.app \
      --no-link

# Run hyperfine startup & controller self-test latency benchmarks
bench:
    bash scripts/bench.sh "$(nix build .#strata-desktop --no-link --print-out-paths | head -n 1)/bin/strata-desktop"
