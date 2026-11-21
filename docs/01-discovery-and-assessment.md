# Phase 1: Systems Research, Problem Statement & Requirements Specification

## 1. Executive Summary

**StrataOS** was conceived from first principles to solve the fundamental tension in modern desktop Linux distributions between **system reliability/reproducibility** and **everyday ergonomics/performance**.

Conventional mutable distributions suffer from configuration drift, non-atomic package upgrades, and fragile state accumulation across `/etc`, `/var`, and `$HOME`. Conversely, existing immutable or declarative approaches often impose heavy evaluation overhead, slow shell-based wrapper tooling, complex third-party framework sprawl, or restrictive desktop configurations that hinder daily workflows.

---

## 2. Core Engineering Challenges Addressed by StrataOS

| # | Subsystem | Industry Challenge | StrataOS Clean-Sheet Solution |
| :--- | :--- | :--- | :--- |
| **C1** | **Control Plane Performance & Safety** | Interpreted shell/Python wrapper scripts spawning dozens of `jq`/`awk` subprocesses introduce latency and fragile string-escaping bugs. | **Native GTK 4 Rust Control Plane** ([`crates/strata-desktop/`](../crates/strata-desktop/)) with an embedded RFC 8259 JSON parser, zero external crates.io dependencies, and direct system library linking. |
| **C2** | **Post-Install Declarative State Mutation** | Declarative systems frequently require users to manually edit Nix or JSON files for routine operations like adding packages, persisting directories, or toggling features. | **Transactional State Engine** ([`crates/strata-core/src/state.rs`](../crates/strata-core/src/state.rs)): graphical management for packages, persistence, features, profiles, SSH, displays, and system setup with advisory `flock` locking and pre-commit Schema v2 validation. |
| **C3** | **Redundant Rebuild Overhead** | Previewing closure diffs prior to switching often requires building the system twice (once for diffing, once for activation). | **Single-Build Closure Activation** ([`crates/strata-desktop/src/lifecycle.rs`](../crates/strata-desktop/src/lifecycle.rs)): builds once to a temporary root, computes `nix store diff-closures` in a scrollable confirmation dialog, and activates the pre-built store path directly via `switch-to-configuration`. |
| **C4** | **Flake Sprawl & Import-From-Derivation (IFD)** | Third-party wrapper frameworks (`flakelight`, `stylix`, `home-manager`) introduce 15+ transitive flake inputs and Import-From-Derivation (IFD) stalls during evaluation. | **Zero-IFD Pure-Nix Architecture** ([`flake.nix`](../flake.nix), [`modules/design/assets.nix`](../modules/design/assets.nix)): restricted to **2 foundational inputs** (`nixpkgs` and `disko`) with 100% IFD-free evaluation. |
| **C5** | **Stateless Root & Multi-User Persistence** | External persistence modules often break across upstream initrd changes and lack clean multi-user home projection or parent ownership guarantees. | **First-Principles Stateless Synthesizer** ([`modules/stateless.nix`](../modules/stateless.nix)): native pure-Nix module generating `systemd.mounts`, `boot.initrd.systemd.mounts`, and `systemd.tmpfiles` across multi-user homes and 3 persistence tiers (`minimal`, `workstation`, `developer`). |
| **C6** | **Hardware-Aware Power & Scheduling** | Static desktop power governors and Wi-Fi policies either waste battery on laptops or throttle frame pacing on desktops. | **Hardware-Aware Profile Engine** ([`modules/performance.nix`](../modules/performance.nix), [`modules/network.nix`](../modules/network.nix)): 6 role profiles (`desktop`, `laptop`, `gaming`, `workstation`, `server`, `powersave`) adapting `sched_ext` (`scx_bpfland`, `scx_lavd` in `PowerSave` mode via `services.scx-loader`, `scx_cake`), power policies, and Wi-Fi power saving automatically. |
| **C7** | **Declarative Wayland Display Topology** | Multi-monitor layouts, fractional scaling, and Variable Refresh Rate (VRR) are rarely integrated into the declarative system manifest. | **Declarative Multi-Monitor & Capability-Checked VRR Engine** ([`modules/desktop.nix`](../modules/desktop.nix)): `strata-display-apply.service` applies `strata.desktop.monitors` (mode, position, scale, rotation, VRR) via `kscreen-doctor` on session start. |
| **C8** | **Persistent State Snapshot Recovery** | OS generation rollbacks revert `/nix/store` closures but do not protect persistent state in `/persist` against accidental deletion or corruption. | **Automated Btrfs Snapshot Architecture** ([`modules/storage.nix`](../modules/storage.nix), [`modules/recovery.nix`](../modules/recovery.nix), [`crates/strata-desktop/src/snapshot.rs`](../crates/strata-desktop/src/snapshot.rs)): dedicated `/persist/.snapshots` subvolume, daily `strata-persist-snapshot.timer` with 14-snapshot retention, and graphical snapshot creation, pruning, and restoration in `strata-desktop`. |
| **C9** | **Dual-Polarity Visual Accessibility** | Desktop themes frequently neglect daylight/high-ambient-light readability or fail WCAG contrast ratios on terminal ANSI slots. | **StrataOS Dual-Polarity Design System** ([`modules/design/themes.nix`](../modules/design/themes.nix)): 7 original WCAG 2.1 AA/AAA verified palettes (**5 Dark** + **2 True Daylight High-Contrast**) audited by [`scripts/design-audit.py`](../scripts/design-audit.py). |

---

## 3. Formal Requirements Specification

### 3.1 Functional Requirements
1. **Stateless Ephemeral Root (`FR-1`)**: `/` must mount as an ephemeral `tmpfs` (`mode=0755`) wiped clean on every reboot, with all explicit system state, secrets, and user directories projected from `/persist`.
2. **Unified Declarative Manifest (`FR-2`)**: System state must be describable in a single Schema v2 JSON manifest (`manifest.json`) validated identically by NixOS module assertions and the compiled Rust GTK 4 desktop application (`strata-desktop`).
3. **Transactional Post-Install Control Plane (`FR-3`)**: Users must be able to mutate packages, persistence paths, features, hardware profiles, SSH keys, monitor topology, and themes atomically from `strata-desktop` without manual file editing.
4. **Hardware-Aware Scheduling & Power (`FR-4`)**: The OS must dynamically select `sched_ext` BPF CPU schedulers (`scx_bpfland`, `scx_lavd`, `scx_cake`, or kernel EEVDF), power-profiles-daemon policies, and Wi-Fi power states based on hardware profile and AC/battery status.
5. **Dual-Polarity Accessible Desktop (`FR-5`)**: The desktop environment must provide a cohesive Wayland experience with both dark and daylight WCAG 2.1 AAA/AA verified themes synchronized across KDE Plasma 6, GTK 3/4, Kitty, btop, and Neovim.
6. **Atomic Rollback & Persistent Snapshot Recovery (`FR-6`)**: Both the OS closure (`nixos-rebuild` generations) and persistent data (`/persist/.snapshots` Btrfs read-only snapshots) must support transactional creation, pruning, and rollback.

### 3.2 Non-Functional Requirements
1. **Zero Import-From-Derivation (`NFR-1`)**: `nix flake show` must evaluate all outputs and checks without a single IFD warning or omission.
2. **Minimal Dependency Footprint (`NFR-2`)**: External flake inputs must be restricted to essential foundational upstreams (`nixpkgs` and `disko`), and `strata-desktop` must compile offline with zero external crates.io dependencies.
3. **Sub-5ms Control-Plane Startup (`NFR-3`)**: Headless controller initialization and self-test (`STRATA_SELF_TEST=1 strata-desktop`) must complete in `< 5 ms` mean wall-clock time.
4. **WCAG 2.1 AA/AAA Contrast Compliance (`NFR-4`)**: Every theme must achieve $\ge 7.0:1$ primary text contrast (WCAG AAA) and $\ge 4.5:1$ semantic/accent contrast (WCAG AA) across all 14 accent slots.
