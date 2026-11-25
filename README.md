# StrataOS 2.0

**A Next-Generation Stateless, Reproducible, High-Performance Linux Distribution Engineered From First Principles.**

StrataOS is a clean-sheet operating system built on a pure, Zero-IFD NixOS foundation (`2` locked flake inputs: `nixpkgs` and `disko`) paired with a **native GTK 4 compiled Rust desktop control center & installer (`strata-desktop`)**, a **first-principles ephemeral-root persistence synthesizer**, **hardware-aware `sched_ext` BPF CPU scheduling**, and a **7-palette WCAG 2.1 AA/AAA verified dual-polarity design system**.

---

## Core Architectural Pillars

1. **Privilege-Separated Native GTK 4 Rust Stack ([`crates/`](crates/))**:
   - Split cleanly along Unix & security boundaries with **zero external crates.io dependencies**:
     - `strata-core`: zero-GUI JSON, Nix-generated Schema v2 contract, atomic I/O, SHA-256 compare-and-swap locking, and runtime env config.
     - `strata-priv-helper`: minimal root Polkit helper depending **only** on `strata-core` (verified zero GTK/GLib linkage via `ldd`).
     - `strata-desktop`: unprivileged native GTK 4 Control Center & Guided System Installer linking directly against `GTK 4` and `GLib/GIO` from the Nix store.
   - Replaces terminal commands with **12 graphical workspaces**: Overview & Diff, System Lifecycle (Single-Build Closure Preview & Activation, Flake Updates, Generations & Rollback, Store GC), Declarative Packages, Selective Persistence (`/persist`), Profiles & Features, WCAG 2.1 AAA Themes, Display & Monitors, Security & OpenSSH + `0600` Passwords, Btrfs Snapshots, Diagnostics & Drift Auditor (backed by `/etc/strata/persistence.json`), System Setup / Raw Manifest Studio / Runtime Environment, and the Guided Graphical System Installer.
   - Protected by advisory `flock` locking + SHA-256 compare-and-swap on privileged writes, Schema v2 validation before write, atomic `.bak` backups, and graphical confirmation dialogs for destructive operations.
2. **True Stateless Ephemeral Root ([`modules/stateless.nix`](modules/stateless.nix), [`modules/storage.nix`](modules/storage.nix))**:
   - `/` and `/tmp` are mounted as volatile `tmpfs` instances wiped clean on every reboot.
   - All persistent system state, isolated `0600` password secrets (`/persist/secrets/<user>.passwd`), and multi-user home directories are projected from `/persist` on Btrfs (`compress=zstd:1,noatime`) using native `systemd.mounts` and `systemd.tmpfiles`—with zero third-party persistence flake dependencies.
   - Automated daily read-only Btrfs snapshots in `/persist/.snapshots` ([`modules/recovery.nix`](modules/recovery.nix)).
3. **Hardware-Aware Performance Engine ([`modules/performance.nix`](modules/performance.nix))**:
   - Six system role profiles (`desktop`, `laptop`, `gaming`, `workstation`, `server`, `powersave`) dynamically coordinating `sched_ext` BPF schedulers (`scx_bpfland`, `scx_lavd` in `PowerSave` mode via `services.scx-loader`, `scx_cake`, or kernel EEVDF), adaptive AC/battery power policies, `ananicy-cpp` I/O priorities, PSI-based `systemd-oomd`, and Zram swap.
4. **WCAG 2.1 AA/AAA Dual-Polarity Desktop & Design System ([`modules/design-system.nix`](modules/design-system.nix), [`modules/desktop.nix`](modules/desktop.nix))**:
   - KDE Plasma 6 Wayland + PipeWire pro-audio + capability-checked `kscreen-doctor` multi-monitor/VRR topology.
   - **7 original themes** (**5 Dark**: `obsidian-cyan`, `nordic-aurora`, `carbon-violet`, `evergreen-mist`, `titanium-amber` + **2 True Daylight High-Contrast**: `alabaster-ink`, `solar-parchment`) achieving **15.41:1 – 17.06:1** body text contrast (WCAG AAA) across KDE, GTK 3/4, Kitty, btop, Neovim, 4K SVG wallpapers, and `strata-desktop` itself.

---

## Repository Structure

```text
.
├── flake.nix                       # Zero-IFD entry point (2 inputs: nixpkgs, disko)
├── flake.lock                      # Deterministically pinned input revisions
├── install.sh                      # One-command graphical installer launcher (auto-enables flakes)
├── manifest.example.json           # Canonical Schema v2 declarative system manifest
├── Justfile                        # Build, lint, test, check, and benchmark automation
├── nix/
│   ├── lib.nix                     # mkStrataSystem builder & manifest normalizer
│   ├── module.nix                  # Composite Disko + StrataOS NixOS module
│   └── packages.nix                # Derivations for strata-priv-helper, strata-desktop, themes & wallpapers
├── modules/
│   ├── contract.nix                # Single source of truth for Schema v2 rules & enums (embedded into Rust)
│   ├── options.nix                 # Canonical Schema v2 typed strata.* option hierarchy
│   ├── core.nix                    # Eval assertions, bounded journald/nix GC, kernel, users & 9 features (libvirt, nix-ld, SANE)
│   ├── storage.nix                 # Ephemeral tmpfs /, Disko GPT/LUKS2/Btrfs, Zram, smartd, TPM2 LUKS2, scrub/trim
│   ├── stateless.nix               # Native selective persistence synthesizer (/persist, service state) & early machine-id
│   ├── performance.nix             # sched_ext BPF, nix-daemon isolation, GameMode, thermald, irqbalance, configurable oomd
│   ├── hardware.nix                # GPU drivers, PRIME, microcode, fwupd, Thunderbolt, sensors, battery limit, virt
│   ├── network.nix                 # NetworkManager, MAC rand, DNS-over-TLS/DNSSEC (resolved), mDNS, Tailscale, BBR, CAKE, QoS
│   ├── security.nix                # Hardening tiers, AppArmor, USBGuard, FIDO2, firewall ports, OpenSSH port & fail2ban
│   ├── cache.nix                   # Persistent GPU shader cache quota enforcer
│   ├── design-system.nix           # Pure-Nix theme asset pack, Night Light & Two-Tier XDG seed engine
│   ├── desktop.nix                 # KDE Plasma 6 Wayland, PipeWire latency & BT codecs, KDE Connect, fonts, VRR
│   ├── recovery.nix                # Configurable /persist/.snapshots Btrfs schedule, retention & free-space guard
│   ├── app.nix                     # Always installs zero-GUI strata-priv-helper + Polkit; desktop gates GUI & launchers
│   ├── iso.nix                     # Auto-login graphical Live Installer ISO with strata-desktop, helper & disko
│   └── design/
│       ├── themes.nix              # 7 self-contained semantic Base24 palettes (5 dark + 2 daylight)
│       └── assets.nix              # Pure-Nix compiler & shared themes pack for KDE, GTK, Kitty, btop, Neovim, SVG
├── crates/                         # Zero-crate Rust workspace split by responsibility & privilege boundary
│   ├── strata-core/                # Zero-GUI core: JSON, contract, config, CAS locking, state, hardware & installer
│   ├── strata-priv-helper/         # Minimal root Polkit helper (zero GTK/GLib linkage, verified via ldd)
│   └── strata-desktop/             # Unprivileged native GTK 4 Control Center & Guided System Installer
│       └── src/
│           ├── lib.rs              # Library root (re-exports strata_core)
│           ├── lifecycle.rs        # Single-build closure preview, rebuild, update, rollback, clean, passwd
│           ├── snapshot.rs         # Read-only Btrfs snapshot manager (/persist/.snapshots)
│           ├── doctor.rs           # System health diagnostics & /etc/strata/persistence.json drift auditor
│           ├── theme.rs            # Multi-toolkit & live GTK 4 CSS driven by Nix-generated themes.json
│           ├── gtk_ffi.rs          # Type-safe Widget handle & zero-dead-code GTK 4/GLib C FFI bindings
│           ├── ui/                 # Modular 12-workspace GTK 4 Control Center & Installer UI
│           └── main.rs             # Unprivileged GUI entry point (`strata-desktop`)
├── checks/                         # 9 hermetic Nix verification derivations
├── tests/                          # NixOS VM stateless lifecycle test suite
├── scripts/                        # WCAG auditor and benchmark automation
└── docs/                           # Complete 8-phase engineering documentation suite
```

---

## Quick Start

### 1. Installing StrataOS from a Fresh NixOS LiveCD (Single Command)

Boot any stock **NixOS Graphical LiveCD** (GNOME or Plasma) and run **one command** as your regular live user (no `sudo` prefix, no `--extra-experimental-features` flags, and no manual multi-package builds required):

```bash
git clone https://codeberg.org/vanguard/Strata.git && cd Strata && ./install.sh
```

Or launch directly via Nix Flakes without running `./install.sh`:

```bash
nix --extra-experimental-features 'nix-command flakes' run .#install
```

**What this does automatically:**
- Enables `nix-command` and `flakes` automatically on stock NixOS LiveCDs.
- Builds **`strata-desktop`** (which bundles `disko`, `mkpasswd`, partitioning utilities, and wrapped GTK 4/Adwaita/SVG icons) and opens directly into the **System Installer** workspace (`STRATA_INSTALLER_MODE=1`).
- Keeps the GTK 4 GUI unprivileged in your native GNOME/KDE Wayland session while automatically elevating only the headless partitioning & `nixos-install` backend via passwordless `sudo` (on NixOS LiveCD) or `pkexec`.
- Prevents LiveCD & UI freezes by reclaiming build-time compiler cache (`rustc`/`gcc`) from RAM-backed `/nix/.rw-store`, enabling temporary compressed `zram` swap when absent, redirecting `nixos-install` scratch & cache onto disk-backed `/mnt/nix/var/nix/builds`, throttling Nix parallelism (`--max-jobs`, `--cores`, `max-substitution-jobs`) according to host RAM, and executing all blocking operations off the GTK 4 main thread.

### 2. Post-Install Control Center & Developer Verification

- **StrataOS Control Center** (installed automatically onto your StrataOS system): Launch `strata-desktop` or select **StrataOS Control Center** from your application menu. Press `Ctrl+K` anywhere to open the global Command Palette.
- **Inspect, Build & Verify the Flake** (works on any host, including stock NixOS LiveCDs without flakes pre-enabled):

```bash
# Inspect all flake outputs (100% Zero-IFD)
nix --extra-experimental-features 'nix-command flakes' flake show --no-write-lock-file

# Build the zero-GUI helper, native GTK 4 desktop application, themes pack, and 4K wallpapers
nix --extra-experimental-features 'nix-command flakes' build .#strata-priv-helper .#strata-desktop .#strata-themes-pack .#strata-wallpapers

# Run all 9 automated NixOS architectural, WCAG contrast, and desktop app checks
just check
```

---

## Engineering Documentation Suite

1. [Phase 1: Systems Research, Problem Statement & Requirements](docs/01-discovery-and-assessment.md)
2. [Phase 2: System Architecture & Engineering Trade-Offs](docs/02-architecture-and-design.md)
3. [Phase 3: Identity, Branding & Dual-Polarity Design System](docs/03-identity-and-design-system.md)
4. [Phase 4: Stateless Architecture, Selective Persistence & Storage](docs/04-stateless-and-storage.md)
5. [Phase 5: Security by Design, Transactional Reliability & Recovery](docs/05-security-and-reliability.md)
6. [Phase 6: Desktop Control Center & Graphical Installer Guide](docs/06-cli-and-installer-guide.md)
7. [Phase 7: Performance Benchmarks, Automated Testing & Validation](docs/07-benchmarks-and-validation.md)
8. [Phase 8: Release Engineering, Maintenance Policies & Roadmap](docs/08-production-roadmap.md)
