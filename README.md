# StrataOS Origin

**A Focused, Stateless, Reproducible, Privacy-First Linux Distribution Engineered From First Principles.**

StrataOS Origin distills the StrataOS 2.0 platform into a calm, sovereign, deliberately focused operating system: a pure, Zero-IFD NixOS foundation (`2` locked flake inputs: `nixpkgs` and `disko`) paired with a **GPU-accelerated native GPUI (`gpui 0.2.2`) Rust Control Center & Guided Installer (`strata-desktop`)**, an **ephemeral `tmpfs` root with minimal selective persistence**, **privacy-first encrypted networking & zero-telemetry desktop hygiene**, **hardware-aware `sched_ext` BPF scheduling**, and a **9-palette WCAG 2.1 AA/AAA verified dual-polarity design system** led by **Origin Stone** and **Origin Linen**.

> Both **`edition = "origin"`** (focused, privacy-first, quiet by default) and **`edition = "standard"`** (full autonomous workstation suite) are first-class citizens in Schema v2 and remain 100% compatible and switchable at any time. See [StrataOS Origin Architecture & Specification](docs/11-strataos-origin.md).

---

## Core Architectural Pillars

1. **Focused Origin Posture ([`modules/origin.nix`](modules/origin.nix), [`manifest.origin.json`](manifest.origin.json))**:
   - **Privacy & Security by Default**: Quad9 DNS with strict DNS-over-TLS + strict DNSSEC, Wi-Fi MAC randomization, RFC 8915 authenticated Chrony NTS time sync, AppArmor mandatory access control, stateful `nftables` host firewall, hardened zero-telemetry Firefox policies, and zero-telemetry KDE Plasma configuration.
   - **Quiet, Intentional Runtime**: Zero unsolicited 60-second background polling timers (`selfHeal` and `resilience` are opt-in), while passive cgroup v2 interactive protection (`strata-background.slice`) and automated Btrfs recovery checkpoints remain active.
   - **Full User Sovereignty**: Every Origin default uses `lib.mkOverride 1200`, so any explicit setting in `manifest.json` cleanly overrides it.
2. **Privilege-Separated Native GPUI Rust Stack ([`crates/`](crates/))**:
   - Split cleanly along Unix & security boundaries:
     - `strata-core`: zero-GUI core providing JSON parsing, Nix-generated Schema v2 contract, Origin posture evaluation, atomic I/O, SHA-256 compare-and-swap locking, zero-subprocess `statvfs`/PCI hardware telemetry, and modular installer pipeline.
     - `strata-priv-helper`: minimal root Polkit helper depending **only** on `strata-core` (verified zero GUI/display/GTK/Vulkan linkage via `ldd`).
     - `strata-watch`: zero-GUI autonomous diagnostics & optional self-healing engine (verified zero GUI linkage via `ldd`).
     - `strata-desktop`: unprivileged GPU-accelerated native GPUI (`gpui 0.2.2` over Wayland/X11 & Vulkan/Blade) Control Center & Guided System Installer packaged hermetically with `rustPlatform.buildRustPackage` and zero GTK/GLib linkage (verified via `ldd`).
   - **Origin Focused Navigation (Default)**: Organizes everyday system ownership into **5 calm pillars** (**Home**, **System**, **Software**, **Privacy & State**, **Appearance & Setup**) with contextual sub-tabs and an on-demand console drawer hidden until a build or job runs — with 1-click progressive disclosure (**All Workspaces** or `Ctrl+K`) to all 14 underlying engineering workspaces.
   - Protected by advisory `flock` locking + SHA-256 compare-and-swap on privileged writes, Schema v2 validation before write, atomic `.bak` backups, and graphical confirmation dialogs for destructive operations.
3. **True Stateless Ephemeral Root ([`modules/stateless.nix`](modules/stateless.nix), [`modules/storage.nix`](modules/storage.nix))**:
   - `/` and `/tmp` are mounted as volatile `tmpfs` instances wiped clean on every reboot.
   - All persistent system state, isolated `0600` password secrets (`/persist/secrets/<user>.passwd`), and multi-user home directories are projected from `/persist` on Btrfs (`compress=zstd:1,noatime`) using native `systemd.mounts` and `systemd.tmpfiles`—with zero third-party persistence flake dependencies.
   - Automated daily read-only Btrfs snapshots in `/persist/.snapshots` ([`modules/recovery.nix`](modules/recovery.nix)).
4. **Hardware-Aware Performance Engine ([`modules/performance.nix`](modules/performance.nix))**:
   - Six system role profiles (`desktop`, `laptop`, `gaming`, `workstation`, `server`, `powersave`) dynamically coordinating `sched_ext` BPF schedulers (`scx_bpfland`, `scx_lavd` in `PowerSave` mode via `services.scx-loader`, `scx_cake`, or kernel EEVDF), adaptive AC/battery power policies, `ananicy-cpp` I/O priorities, PSI-based `systemd-oomd`, and Zram swap.
5. **WCAG 2.1 AA/AAA Dual-Polarity Desktop & Design System ([`modules/design-system.nix`](modules/design-system.nix), [`modules/desktop.nix`](modules/desktop.nix))**:
   - KDE Plasma 6 Wayland + PipeWire pro-audio + capability-checked `kscreen-doctor` multi-monitor/VRR topology.
   - **9 original themes** led by **Origin Stone** (dark, 15.88:1 AAA) and **Origin Linen** (daylight, 16.27:1 AAA), plus the **7 classic palettes** (`obsidian-cyan`, `nordic-aurora`, `carbon-violet`, `evergreen-mist`, `titanium-amber`, `alabaster-ink`, `solar-parchment`), achieving **15.41:1 – 17.06:1** body text contrast (WCAG AAA) across KDE, GTK 3/4, Kitty, btop, Neovim, 4K SVG wallpapers, and `strata-desktop`.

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
├── crates/                         # Privilege-separated Rust workspace (strata-core & priv-helper remain zero-crate)
│   ├── strata-core/                # Zero-GUI core: JSON, contract, config, CAS locking, zero-subprocess statvfs/PCI telemetry (`hardware.rs`) & modular installer (`installer/{mod,disks,pipeline,ipc}.rs`)
│   ├── strata-priv-helper/         # Minimal root Polkit helper (zero GUI/display linkage, verified via ldd)
│   ├── xattr-compat/               # Minimal local patch for transitive `xattr 0.2.3` Linux `ENOATTR -> ENODATA` build compatibility with modern `libc`
│   └── strata-desktop/             # Unprivileged native GPUI (`gpui 0.2.2`) Control Center & 6-step Guided System Installer (zero GTK/GLib linkage)
│       └── src/
│           ├── lib.rs              # Library root (re-exports strata_core + display env init_check)
│           ├── lifecycle.rs        # Single-build closure preview, rebuild, update, diff, rollback, clean, passwd
│           ├── nix_profiles.rs     # First-class Nix profile, generation, package, diff, conflict & recovery manager
│           ├── packages.rs         # Locked nixpkgs search, attribute verification, inspect & curated bundles
│           ├── history.rs          # Bounded 0600 Control Center operation audit log
│           ├── telemetry.rs        # Live kernel memory, load, statvfs mount capacity, CPU/GPU/network, systemd & warning telemetry
│           ├── snapshot.rs         # Read-only Btrfs snapshot manager (/persist/.snapshots)
│           ├── doctor.rs           # System health, Nix store/symlink & /etc/strata/persistence.json drift auditor
│           ├── theme.rs            # Typed GPUI `DesignTokens` + multi-toolkit asset sync driven by Nix-generated themes.json
│           ├── ui/                 # Modular GPUI 13-workspace Control Center (`page_*.rs`), reusable primitives (`design_system.rs`, `text_input.rs`) & 6-step Guided Installer (`page_installer.rs`)
│           └── main.rs             # Unprivileged GPUI entry point (`strata-desktop`)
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
- Builds **`strata-desktop`** (which bundles `disko`, `mkpasswd`, partitioning utilities, GPUI Vulkan/Wayland/X11 runtime libraries, and SVG icons) and opens directly into the **System Installer** workspace (`STRATA_INSTALLER_MODE=1`).
- Keeps the GPUI GUI unprivileged in your native Wayland/X11 session while automatically elevating only the headless partitioning & `nixos-install` backend via passwordless `sudo` (on NixOS LiveCD) or `pkexec`.
- Prevents LiveCD & UI freezes and accelerates installs via cached `$LINK_DIR/strata-desktop` reuse, conditional LiveCD store GC (only when `/nix` or `/nix/.rw-store` free space `< 2048 MiB`), single-pass pure-Rust flake staging, direct `diskoScript` builds, concurrent non-destructive target preparation, automatic compressed `zram` swap, disk-backed `/mnt/nix/var/nix/builds`, RAM-tiered Nix parallelism with eval-cache enabled, and background-threaded execution off the GPUI UI thread.

### 2. Post-Install Control Center & Developer Verification

- **StrataOS Control Center** (installed automatically onto your StrataOS system): Launch `strata-desktop` or select **StrataOS Control Center** from your application menu. Press `Ctrl+K` anywhere to open the global Command Palette.
- **Inspect, Build & Verify the Flake** (works on any host, including stock NixOS LiveCDs without flakes pre-enabled):

```bash
# Inspect all flake outputs (100% Zero-IFD)
nix --extra-experimental-features 'nix-command flakes' flake show --no-write-lock-file

# Build the zero-GUI helper, native GPUI desktop application, themes pack, and 4K wallpapers
nix --extra-experimental-features 'nix-command flakes' build .#strata-priv-helper .#strata-desktop .#strata-themes-pack .#strata-wallpapers

# Run all 13 automated NixOS Origin, architectural, WCAG contrast, and desktop app checks
just check
```

---

## Engineering Documentation Suite

1. [StrataOS Origin: Product Architecture, Philosophy & Specification](docs/11-strataos-origin.md)
2. [Phase 1: Systems Research, Problem Statement & Requirements](docs/01-discovery-and-assessment.md)
2. [Phase 2: System Architecture & Engineering Trade-Offs](docs/02-architecture-and-design.md)
3. [Phase 3: Identity, Branding & Dual-Polarity Design System](docs/03-identity-and-design-system.md)
4. [Phase 4: Stateless Architecture, Selective Persistence & Storage](docs/04-stateless-and-storage.md)
5. [Phase 5: Security by Design, Transactional Reliability & Recovery](docs/05-security-and-reliability.md)
6. [Phase 6: Desktop Control Center & Graphical Installer Guide](docs/06-cli-and-installer-guide.md)
7. [Phase 7: Performance Benchmarks, Automated Testing & Validation](docs/07-benchmarks-and-validation.md)
8. [Phase 8: Release Engineering, Maintenance Policies & Roadmap](docs/08-production-roadmap.md)
