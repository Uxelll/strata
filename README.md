# StrataOS Origin

**A lightweight Linux desktop with hardware-aware performance settings and built-in rollback.**

StrataOS combines a guided installer and native control center with a reproducible NixOS configuration. Choose a hardware profile, review changes before rebuilding, and return to an earlier system generation if a change causes trouble.

[Compare Origin and Standard](docs/11-strataos-origin.md) to choose between minimal persistence and workstation defaults.

---

## Core Architectural Pillars

1. **Origin defaults** ([module](modules/origin.nix), [example manifest](manifest.origin.json))
- **Networking** uses the resolver supplied by your network. Both editions support custom providers and encrypted DNS.
   - **Background maintenance** keeps recovery snapshots and passive cgroup limits. Both editions run without the autonomous watcher.
   - **Manual cleanup** is under **System → Updates & rollback → Free up space**. To prune shader caches, run `sudo systemctl start strata-shader-cache-prune.service`. Neither job runs on a schedule.
- **Security and recovery** include AppArmor, a firewall and snapshots before a rebuild.
2. **Privilege-Separated Native GPUI Rust Stack ([`crates/`](crates/))**:
   - Split cleanly along Unix & security boundaries:
     - `strata-core`: zero-GUI core providing JSON parsing, Nix-generated Schema v2 contract, atomic I/O, SHA-256 compare-and-swap locking, zero-subprocess `statvfs`/PCI hardware telemetry, and modular installer pipeline.
     - `strata-priv-helper`: minimal root Polkit helper depending **only** on `strata-core` (verified zero GUI/display/GTK/Vulkan linkage via `ldd`).
     - `strata-desktop`: unprivileged GPU-accelerated native GPUI (`gpui 0.2.2` over Wayland/X11 & Vulkan/Blade) Control Center & Guided System Installer packaged hermetically with `rustPlatform.buildRustPackage` and zero GTK/GLib linkage (verified via `ldd`).
- **Navigation** groups the control center into Home, System, Software, Protection, and Personalization. Use **Show all pages** for the complete list or **Ctrl+K** to find a page or action.
   - Protected by advisory `flock` locking + SHA-256 compare-and-swap on privileged writes, Schema v2 validation before write, atomic `.bak` backups, and graphical confirmation dialogs for destructive operations.
3. **True Stateless Ephemeral Root ([`modules/stateless.nix`](modules/stateless.nix), [`modules/storage.nix`](modules/storage.nix))**:
   - `/` and `/tmp` are mounted as volatile `tmpfs` instances wiped clean on every reboot.
   - All persistent system state, isolated `0600` password secrets (`/persist/secrets/<user>.passwd`), and multi-user home directories are projected from `/persist` on Btrfs (`compress=zstd:1,noatime`) using native `systemd.mounts` and `systemd.tmpfiles`—with zero third-party persistence flake dependencies.
   - Automated daily read-only Btrfs snapshots in `/persist/.snapshots` ([`modules/recovery.nix`](modules/recovery.nix)).
4. **Hardware-Aware Performance Engine ([`modules/performance.nix`](modules/performance.nix))**:
   - Six system role profiles (`desktop`, `laptop`, `gaming`, `workstation`, `server`, `powersave`) dynamically coordinating `sched_ext` BPF schedulers (`scx_bpfland`, `scx_lavd` in `PowerSave` mode via `services.scx-loader`, `scx_cake`, or kernel EEVDF), adaptive AC/battery power policies, `ananicy-cpp` I/O priorities, PSI-based `systemd-oomd`, and Zram swap.
5. **WCAG 2.1 AA/AAA Dual-Polarity Desktop & Design System ([`modules/design-system.nix`](modules/design-system.nix), [`modules/desktop.nix`](modules/desktop.nix))**:
   - Choose KDE Plasma 6 (default) or GNOME in **Step 4 → Desktop** during installation. Both use PipeWire. Declarative monitor layouts and automatic VRR use Plasma’s `kscreen-doctor`.
   - **13 themes** include Origin Stone and Origin Linen, seven classic palettes and four new choices. Ember Rose and Midnight Tide are dark. Sage Paper and Apricot Clay are light. Each palette includes a 4K SVG wallpaper and colors for StrataOS Control, KDE, GTK, Kitty, btop and Neovim.

---

## Upgrading an existing installation

Older v2 manifests are accepted. The installer and system builder ignore retired watcher settings, including `selfHeal` and `resilience`. Remove those settings from any direct NixOS module overrides. Rebuild to apply the service changes. Use Diagnostics for on-demand checks. Background remediation, predictive maintenance deferral and post-activation verification are no longer available.

**Software** shows saved Nix declarations and whether they are active. Review and apply a rebuild to activate pending changes. Built-in package reasons come from the evaluated system inventory in `/etc/strata/builtins.json`. An edited or offline profile can show estimated defaults until activation.

- **Sources** installs Flatpaks immediately after confirmation. The minimal persistence preset uses the user installation. Other presets use the system installation.
- **Apps → Dev Envs** previews files under `~/Projects`. Choose **Enable developer tools** and review the rebuild to install devenv and direnv. Open a new terminal after activation. Review each project before running `direnv allow`. Rescan after an interrupted setup. Recovery requires an unchanged generated `devenv.nix`.
- NixOS modules can set `programs.strataSuite.extras` and `programs.strataSuite.appImages` independently.
- **Apps → Sources → Tack pins** lets you enable Tack, track individual pins, review upstream updates, and roll back one revision. Changes save to `strata.tack` in the manifest and require rebuild review. See [Tack pins](docs/tack-pins.md) for the catalog, CLI maintenance workflow, and recovery.

Existing user profiles remain on disk and can be managed with `nix profile`. Update flake inputs from the flake directory with `nix flake update` and review the lockfile before rebuilding. Use KDE for session display changes or the manifest for reproducible monitor settings.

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
│   ├── desktop.nix                 # KDE Plasma 6 or GNOME, PipeWire latency & BT codecs, KDE Connect, fonts, VRR
│   ├── recovery.nix                # Configurable /persist/.snapshots Btrfs schedule, retention & free-space guard
│   ├── app.nix                     # Always installs zero-GUI strata-priv-helper + Polkit; desktop gates GUI & launchers
│   ├── iso.nix                     # Auto-login graphical Live Installer ISO with strata-desktop, helper & disko
│   └── design/
│       ├── themes.nix              # 13 Base24 palettes (8 dark + 5 light)
│       └── assets.nix              # Pure-Nix compiler & shared themes pack for KDE, GTK, Kitty, btop, Neovim, SVG
├── crates/                         # Privilege-separated Rust workspace (strata-core & priv-helper remain zero-crate)
│   ├── strata-core/                # Zero-GUI core: JSON, contract, config, CAS locking, zero-subprocess statvfs/PCI telemetry (`hardware.rs`) & modular installer (`installer/{mod,disks,pipeline,ipc}.rs`)
│   ├── strata-priv-helper/         # Minimal root Polkit helper (zero GUI/display linkage, verified via ldd)
│   ├── xattr-compat/               # Minimal local patch for transitive `xattr 0.2.3` Linux `ENOATTR -> ENODATA` build compatibility with modern `libc`
│   └── strata-desktop/             # Unprivileged native GPUI (`gpui 0.2.2`) Control Center & 6-step Guided System Installer (zero GTK/GLib linkage)
│       └── src/
│           ├── lib.rs              # Library root (re-exports strata_core + display env init_check)
│           ├── lifecycle.rs        # Single-build closure preview, rebuild, diff, rollback, clean, passwd
│           ├── packages.rs         # Locked nixpkgs search, verification and declarative package changes
│           ├── telemetry.rs        # Failed systemd units and boot health reports
│           ├── snapshot.rs         # Read-only Btrfs snapshot manager (/persist/.snapshots)
│           ├── doctor.rs           # System health, Nix store/symlink & /etc/strata/persistence.json drift auditor
│           ├── theme.rs            # Typed GPUI `DesignTokens` + multi-toolkit asset sync driven by Nix-generated themes.json
│           ├── ui/                 # Modular GPUI 10-page Control Center (`page_*.rs`), reusable primitives (`design_system.rs`, `text_input.rs`) & 6-step Guided Installer (`page_installer.rs`)
│           └── main.rs             # Unprivileged GPUI entry point (`strata-desktop`)
├── checks/                         # 11 hermetic Nix verification derivations
├── tests/                          # NixOS VM stateless lifecycle test suite
├── scripts/                        # WCAG auditor and benchmark automation
└── docs/                           # Complete 8-phase engineering documentation suite
```

---

## Quick Start

### Developing the installer without a USB

From a local Wayland or X11 session, enter the development shell once.

```bash
nix develop
just installer
```

Edit the Rust code, close the window with **Ctrl+Q**, then rerun `just installer`.
The first run compiles the desktop with Cargo using the pinned Nix sources.
Subsequent runs reuse `target/`. The preview starts in simulation with a
synthetic 64 GiB drive and a temporary home. Host disks, network and privilege
services stay unavailable even if you exit simulation. Use dummy data.

For boot and packaging changes, run `nix build .#origin-iso` once, then
`just vm-iso` to boot `result/iso/*.iso` in a UEFI VM. For a different Nix
output link use `just vm-iso result-iso`. Each launch uses 6 GiB RAM and a
fresh 40 GiB sparse disk that is discarded when QEMU exits. Reopening the VM
reuses the image. Rebuild to include source changes. Use `just test-ui` for
automated window checks on a virtual display.

### 1. Installing StrataOS

**Fast path: prepare an Origin USB once.** On an x86-64 Linux build machine,
from a clean checkout without personal configuration or secrets, run:

```bash
nix --extra-experimental-features 'nix-command flakes' build .#origin-iso
ls -lh result/iso/*.iso
```

Write the ISO as a disk image to a spare USB drive (this erases the drive).
Boot it in UEFI mode and open **Install StrataOS** from the application
menu. The GUI is already built. The larger image includes the pinned Nix inputs
and the packages used by `manifest.origin.json`. Nix reuses matching store
paths while building your actual configuration. Keep networking available for
hardware-specific packages, custom selections and missing build dependencies.
For a smaller network-dependent image, build `.#origin-iso-lite`. It launches
the installer directly in Cage. The seeded image realizes the selected system
in the live environment before partitioning. The Lite image checks live-store
capacity, evaluates the selected configuration before partitioning, and
realizes it into the target store after partitioning so the default
installation fits the documented 6 GiB VM. If evaluation fails, check the
network and selected profile, then retry with the disk unchanged. Run
`just vm-lite` to complete an installation acceptance test from the Lite ISO
in that 6 GiB configuration.

**Alternative: stock NixOS LiveCD** (builds the installer on first use).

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

- **Control Center** (installed automatically onto your StrataOS system): Launch `strata-desktop` or select **Control Center** from your application menu. Press `Ctrl+K` anywhere to search pages and actions, or `Ctrl+J` to open the Activity sheet.
- **Inspect, Build & Verify the Flake** (works on any host, including stock NixOS LiveCDs without flakes pre-enabled):

```bash
# Inspect all flake outputs (100% Zero-IFD)
nix --extra-experimental-features 'nix-command flakes' flake show --no-write-lock-file

# Build the zero-GUI helper, native GPUI desktop application, themes pack, and 4K wallpapers
nix --extra-experimental-features 'nix-command flakes' build .#strata-priv-helper .#strata-desktop .#strata-themes-pack .#strata-wallpapers

# Run all 11 automated NixOS Origin, architectural, WCAG contrast, and desktop app checks
just check
```

---

## Engineering Documentation Suite

1. [Choosing an edition](docs/11-strataos-origin.md)
2. [Phase 1: Systems Research, Problem Statement & Requirements](docs/01-discovery-and-assessment.md)
2. [Phase 2: System Architecture & Engineering Trade-Offs](docs/02-architecture-and-design.md)
3. [Phase 3: Identity, Branding & Dual-Polarity Design System](docs/03-identity-and-design-system.md)
4. [Phase 4: Stateless Architecture, Selective Persistence & Storage](docs/04-stateless-and-storage.md)
5. [Phase 5: Security by Design, Transactional Reliability & Recovery](docs/05-security-and-reliability.md)
6. [Phase 6: Desktop Control Center & Graphical Installer Guide](docs/06-cli-and-installer-guide.md)
7. [Phase 7: Performance Benchmarks, Automated Testing & Validation](docs/07-benchmarks-and-validation.md)
8. [Phase 8: Release Engineering, Maintenance Policies & Roadmap](docs/08-production-roadmap.md)
