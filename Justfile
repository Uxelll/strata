# StrataOS Engineering Automation Recipes

default: check

# Build the native Rust control plane, man pages, and shell completions
build:
    nix build .#strata-cli --no-link

# Build the multi-toolkit WCAG-verified themes pack
build-themes:
    nix build .#strata-themes-pack --no-link

# Run ShellCheck across all shell scripts and test suites
lint:
    shellcheck scripts/*.sh tests/*.sh

# Run WCAG 2.1 AA/AAA and perceptual hue audit across all 7 palettes
audit-design:
    nix build .#checks.x86_64-linux.design-system --no-link

# Run Rust unit tests, CLI spec parity, and behavioral test suites
test:
    nix build .#checks.x86_64-linux.cli --no-link

# Run all 9 NixOS architectural, stateless, storage, performance, security, and CLI checks
check:
    nix build \
      .#checks.x86_64-linux.stateless \
      .#checks.x86_64-linux.storage \
      .#checks.x86_64-linux.performance \
      .#checks.x86_64-linux.network \
      .#checks.x86_64-linux.security \
      .#checks.x86_64-linux.desktop \
      .#checks.x86_64-linux.design-system \
      .#checks.x86_64-linux.matrix \
      .#checks.x86_64-linux.cli \
      --no-link

# Run hyperfine CLI & evaluation benchmarks
bench:
    bash scripts/bench.sh
