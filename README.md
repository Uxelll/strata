# StrataOS 2.0

**A Next-Generation Stateless, Reproducible, High-Performance Linux Distribution Engineered From First Principles.**

StrataOS is a clean-sheet operating system built on a pure, Zero-IFD NixOS foundation (`2` locked flake inputs: `nixpkgs` and `disko`) paired with a **native compiled Rust control plane (`strata`, `strata-install`, `strata-theme`)**, a **first-principles ephemeral-root persistence synthesizer**, **hardware-aware `sched_ext` BPF CPU scheduling**, and a **7-palette WCAG 2.1 AA/AAA verified dual-polarity design system**.

---

## Core Architectural Pillars

1. **Sub-Millisecond Native Rust Control Plane ([`crates/strata-cli/`](crates/strata-cli/))**:
   - Compiled with `-C opt-level=3` and **zero external crates.io dependencies** (`0.64 ms` startup latency, `3.4 MiB` RSS — **11.7x faster** than Bash+`jq` wrapper scripts).
   - Full post-install transactional state management (`strata pkg`, `strata persist`, `strata feature`, `strata profile`, `strata ssh`, `strata display`, `strata snapshot`, `strata theme`) protected by advisory `flock` locking and Schema v2 validation.
   - **Single-build deployment (`strata rebuild --ask`)**: builds once, previews `nix store diff-closures`, and activates the pre-built closure directly without redundant evaluation.
2. **True Stateless Ephemeral Root ([`modules/stateless.nix`](modules/stateless.nix), [`modules/storage.nix`](modules/storage.nix))**:
   - `/` and `/tmp` are mounted as volatile `tmpfs` instances wiped clean on every reboot.
   - All persistent system state, isolated `0600` password secrets (`/persist/secrets/<user>.passwd`), and multi-user home directories are projected from `/persist` on Btrfs (`compress=zstd:1,noatime`) using native `systemd.mounts` and `systemd.tmpfiles`—with zero third-party persistence flake dependencies.
   - Automated daily read-only Btrfs snapshots in `/persist/.snapshots` ([`modules/recovery.nix`](modules/recovery.nix)).
3. **Hardware-Aware Performance Engine ([`modules/performance.nix`](modules/performance.nix))**:
   - Six system role profiles (`desktop`, `laptop`, `gaming`, `workstation`, `server`, `powersave`) dynamically coordinating `sched_ext` BPF schedulers (`scx_bpfland`, `scx_lavd --autopower`, `scx_cake`, or kernel EEVDF), adaptive AC/battery power policies, `ananicy-cpp` I/O priorities, PSI-based `systemd-oomd`, and Zram swap.
4. **WCAG 2.1 AA/AAA Dual-Polarity Desktop & Design System ([`modules/design-system.nix`](modules/design-system.nix), [`modules/desktop.nix`](modules/desktop.nix))**:
   - KDE Plasma 6 Wayland + PipeWire pro-audio + capability-checked `kscreen-doctor` multi-monitor/VRR topology.
   - **7 original themes** (**5 Dark**: `obsidian-cyan`, `nordic-aurora`, `carbon-violet`, `evergreen-mist`, `titanium-amber` + **2 True Daylight High-Contrast**: `alabaster-ink`, `solar-parchment`) achieving **15.41:1 – 17.06:1** body text contrast (WCAG AAA) across KDE, GTK 3/4, Kitty, btop, Neovim, and 4K SVG wallpapers.

---

## Repository Structure

```text
.
├── flake.nix                       # Zero-IFD entry point (2 inputs: nixpkgs, disko)
├── flake.lock                      # Deterministically pinned input revisions
├── manifest.example.json           # Canonical Schema v2 declarative system manifest
├── Justfile                        # Build, lint, test, check, and benchmark automation
├── nix/
│   ├── lib.nix                     # mkStrataSystem builder & manifest normalizer
│   ├── module.nix                  # Composite Disko + StrataOS NixOS module
│   └── packages.nix                # Derivations for strata-cli, strata-themes-pack, wallpapers
├── modules/
│   ├── contract.nix                # Single source of truth for Schema v2 rules & regexes
│   ├── options.nix                 # Typed strata.* option hierarchy + v1 aliases
│   ├── core.nix                    # Eval-time assertions, boot, kernel, users, features
│   ├── storage.nix                 # Ephemeral tmpfs /, Disko GPT/LUKS2/Btrfs, Zram, scrub/trim
│   ├── stateless.nix               # Native selective persistence synthesizer (/persist)
│   ├── performance.nix             # sched_ext BPF, adaptive power, oomd, ananicy-cpp, udev I/O
│   ├── hardware.nix                # GPU drivers, hybrid PRIME offload, microcode, fwupd, virt
│   ├── network.nix                 # NetworkManager, DNS, TCP BBR, CAKE SQM, DSCP/WMM QoS
│   ├── security.nix                # Hardening tiers, OpenSSH persistence & lockout guard, fail2ban
│   ├── cache.nix                   # Persistent GPU shader cache quota enforcer
│   ├── design-system.nix           # Pure-Nix theme asset pack & Two-Tier XDG seed engine
│   ├── desktop.nix                 # KDE Plasma 6 Wayland, PipeWire, fonts, multi-monitor VRR
│   ├── recovery.nix                # Daily /persist/.snapshots Btrfs snapshot service & timer
│   ├── cli.nix                     # Installs strata, strata-install, strata-theme, man/completions
│   └── design/
│       ├── palette-pool.nix        # 20 hue families x 7 steps + 24 architectural neutrals
│       ├── themes.nix              # 7 semantic Base24 palettes (5 dark + 2 daylight)
│       ├── assets.nix              # Pure-Nix compiler for KDE, GTK, Kitty, btop, Neovim, SVG
│       └── seeds.nix               # Canonical Tier-2 user starter configuration catalogue
├── crates/strata-cli/              # Zero-dependency native Rust control plane
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs                  # Library root & exit code constants
│       ├── json.rs                 # RFC 8259 JSON parser, formatter & path mutator
│       ├── config.rs               # 4-layer config resolver (Flag > Env > YAML > Default)
│       ├── schema.nix / schema.rs  # Schema v1/v2 contract validator & normalizer
│       ├── state.rs                # Transactional manifest mutator (pkg, persist, feature, ...)
│       ├── lifecycle.rs            # Single-build rebuild, update, rollback, clean, passwd
│       ├── snapshot.rs             # Read-only Btrfs snapshot manager (/persist/.snapshots)
│       ├── doctor.rs               # System health diagnostics & stateless $HOME drift auditor
│       ├── installer.rs            # TUI & preseed installer with live-disk/Ventoy guards
│       ├── theme.rs                # Runtime multi-toolkit theme switcher
│       └── bin/{strata,strata-install,strata-theme}.rs
├── checks/                         # 9 hermetic Nix verification derivations
├── tests/                          # Behavioral CLI, installer, and NixOS VM test suites
├── scripts/                        # WCAG auditor, man/completion generator, spec checker, bench
└── docs/                           # Complete 8-phase engineering documentation suite
```

---

## Quick Start

### 1. Inspect & Verify the Flake
```bash
# Inspect all flake outputs (100% Zero-IFD)
nix flake show --no-write-lock-file

# Build the native Rust CLI suite, themes pack, and 4K wallpapers
nix build .#strata-cli .#strata-themes-pack .#strata-wallpapers

# Run all 9 automated NixOS architectural, WCAG contrast, and CLI behavioral checks
just check
```

### 2. Everyday System Management (`strata`)
```bash
strata status                         # View OS profile, palette, generation & manifest validity
strata pkg add ripgrep fd             # Add packages transactionally to manifest.json
strata feature enable gaming          # Enable Steam, ntsync, and gaming sysctls
strata profile set laptop             # Switch to laptop profile (scx_lavd --autopower + balanced power)
strata persist add --user Workspace   # Persist ~/Workspace across ephemeral reboots
strata-theme apply alabaster-ink      # Live-switch to high-contrast daylight theme
strata rebuild --ask                  # Single-build closure diff preview & activation
strata doctor --suggest               # Audit system health, mounts, and unpersisted $HOME drift
```

---

## Engineering Documentation Suite

1. [Phase 1: Systems Research, Problem Statement & Requirements](docs/01-discovery-and-assessment.md)
2. [Phase 2: System Architecture & Engineering Trade-Offs](docs/02-architecture-and-design.md)
3. [Phase 3: Identity, Branding & Dual-Polarity Design System](docs/03-identity-and-design-system.md)
4. [Phase 4: Stateless Architecture, Selective Persistence & Storage](docs/04-stateless-and-storage.md)
5. [Phase 5: Security by Design, Transactional Reliability & Recovery](docs/05-security-and-reliability.md)
6. [Phase 6: Control Plane (`strata`), Installer & Theme Engine Guide](docs/06-cli-and-installer-guide.md)
7. [Phase 7: Performance Benchmarks, Automated Testing & Validation](docs/07-benchmarks-and-validation.md)
8. [Phase 8: Release Engineering, Maintenance Policies & Roadmap](docs/08-production-roadmap.md)
