# Phase 2: System Architecture & Engineering Trade-Offs

## 1. High-Level Architectural Overview

**StrataOS** is architected around four strictly decoupled strata:
1. **Stratum 0 — Immutable Store & Boot Layer (`/nix`, `/boot`)**: Content-addressed Nix store subvolume on Btrfs (`compress=zstd:1,noatime`) paired with `systemd-boot` (1 GiB ESP) and `systemd` Stage-1 initrd.
2. **Stratum 1 — Ephemeral Runtime Root (`/`, `/tmp`)**: Volatile `tmpfs` root (`mode=0755`) and isolated `/tmp` (`tmpfs`) wiped completely on every reboot, guaranteeing zero configuration drift across boots.
3. **Stratum 2 — Selective Persistent State (`/persist`, `/persist/.snapshots`)**: Explicit bind-mount and `systemd-tmpfiles` projection engine ([`modules/stateless.nix`](../modules/stateless.nix)) backed by automated read-only Btrfs snapshots ([`modules/recovery.nix`](../modules/recovery.nix)).
4. **Stratum 3 — Native GPUI Control Center & Desktop (`strata-desktop`, KDE Plasma 6 Wayland)**: GPU-accelerated compiled Rust + GPUI `0.2.2` desktop application ([`crates/strata-desktop/`](../crates/strata-desktop/)) transacting against a unified Schema v2 JSON manifest (`manifest.json`), paired with a pure-Nix multi-toolkit desktop and design system ([`modules/desktop.nix`](../modules/desktop.nix), [`modules/design-system.nix`](../modules/design-system.nix)).

```mermaid
flowchart TD
    subgraph UserSpace["Stratum 3: Control Center & Desktop Experience"]
        App["Native GPUI Control Center & Installer\n(strata-desktop · gpui 0.2.2)"]
        Manifest["Declarative System Manifest\n(/persist/etc/nixos/manifest.json — Schema v2)"]
        Desktop["KDE Plasma 6 Wayland + PipeWire\n+ 7 WCAG 2.1 Dual-Polarity Themes"]
    end

    subgraph EvalLayer["Pure-Nix Zero-IFD Evaluation Layer"]
        Contract["Unified Schema Contract\n(modules/contract.nix)"]
        Options["Typed Option Hierarchy\n(modules/options.nix)"]
        Modules["12 Modular Subsystems\n(core, stateless, storage, performance, hardware,\nnetwork, security, cache, design-system, desktop, recovery, app)"]
    end

    subgraph RuntimeOS["Stratum 1 & 2: Stateless Runtime & Persistence"]
        TmpfsRoot["Ephemeral Root (/ on tmpfs)\nWiped Every Reboot"]
        Persist["Selective Persistence (/persist on Btrfs)\nSystem + Secrets (0600) + Multi-User Homes"]
        Snapshots["Read-Only Recovery Snapshots\n(/persist/.snapshots — Daily + Pre-Rebuild)"]
    end

    subgraph HardwareLayer["Stratum 0: Kernel, Schedulers & Storage"]
        Kernel["Linux Kernel (Mainline / LTS)\n+ sched_ext BPF (scx_bpfland / scx_lavd / scx_cake)"]
        Disko["Disko GPT + Optional LUKS2 (Argon2id)\n+ Btrfs (zstd:1) + Zram Swap"]
    end

    App <-->|"flock + Atomic Rename"| Manifest
    Manifest --> Options
    Contract --> Options
    Contract --> App
    Options --> Modules
    Modules --> TmpfsRoot
    Modules --> Persist
    Modules --> Desktop
    Modules --> Kernel
    Persist --> Snapshots
    TmpfsRoot --> Disko
    Persist --> Disko
```

---

## 2. Deliberate Technology Evaluations & Trade-Off Decisions

Every major subsystem was selected based on measurable performance, reliability, security, ecosystem maturity, and integration cost rather than popularity.

### 2.1 Base System & Declarative Configuration: Pure NixOS vs. OSTree / Container-Native (`bootc`)
| Criterion | Pure NixOS Flake (Selected) | OSTree / rpm-ostree | OCI Image-Based (`bootc`) |
| :--- | :--- | :--- | :--- |
| **Fine-Grained Modularity** | **High** — arbitrary kernel, sysctl, service, and package composition without building monolithic container layers. | Medium — package layering (`rpm-ostree install`) is slow and brittle. | Medium — requires rebuilding and pulling multi-gigabyte OCI layers. |
| **Offline Local Mutability** | **High** — `strata-desktop` (**Packages**, **Nix Profiles**, **Profiles & Features**) evaluates locally against `/nix/store`. | Low — depends on remote ostree commits/RPM repos. | Low — requires container registry or local container build daemon. |
| **Atomic Rollback** | **High** — `systemd-boot` + `/nix/var/nix/profiles/system` generations. | High — two-deployment boot model. | High — image digest rollback. |

### 2.2 Stateless Persistence Engine: Native `modules/stateless.nix` vs. `impermanence` / `preservation`
- **Decision**: Engineer a first-principles, zero-dependency persistence synthesizer in [`modules/stateless.nix`](../modules/stateless.nix).
- **Justification**: External flakes (`nix-community/preservation` and `nix-community/impermanence`) introduce external flake input coupling and broke on NixOS 26.11 due to upstream removal of `boot.initrd.systemd.suppressedStorePaths`. By synthesizing `systemd.mounts`, `boot.initrd.systemd.mounts`, and `systemd.tmpfiles.settings` directly in pure Nix, StrataOS achieves:
  - Zero external flake inputs for persistence.
  - Multi-user home projection (`strata.username` + `strata.extraUsers`).
  - Automatic parent directory ownership synthesis (`0755 <user>:users` on `~/.config` and `~/.local` so root-owned parent directories never break user sessions).
  - Three curated persistence tiers (`minimal`, `workstation`, `developer`).

### 2.3 Control Plane Implementation: Privilege-Separated Rust + GPUI `0.2.2` vs. GTK 4 / Shell / Python
- **Decision**: Keep `strata-core` and `strata-priv-helper` strictly zero-crate and zero-GUI (`rustc --edition 2021 -C opt-level=2 -D warnings`), and implement the unprivileged `strata-desktop` presentation layer with **GPUI (`gpui 0.2.2`)** via `rustPlatform.buildRustPackage` + `Cargo.lock` ([`crates/`](../crates/)).
- **Justification**:
  - **GPU-Accelerated Rendering & Zero GTK/GLib Coupling**: Eliminates raw C GTK 4/GLib FFI handles (`gtk_ffi.rs`) from `strata-desktop` (`ldd` confirms zero `libgtk`/`libglib`/`libgio`/`libgobject` linkage) while rendering all 13 Control Center workspaces and the 6-step System Installer at hardware frame rates on Wayland and X11 via Blade/Vulkan, achieving `17 ms` average `STRATA_SELF_TEST=1` latency.
  - **Hermetic Offline Packaging**: `strata-core` and `strata-priv-helper` continue to compile cleanly with standalone `rustc` without external dependencies (maintaining a `1.3 MiB` privileged binary with zero GUI/display linkage), while `strata-desktop` builds hermetically offline in `nix/packages.nix` via `cargoLock.lockFile` and a local `crates/xattr-compat` patch (`ENODATA` on Linux).
  - **Modular Architecture**: `strata-core::hardware` uses zero-subprocess POSIX `statvfs` FFI and single-pass PCI GPU enumeration; `strata-core::installer` is split cleanly into `disks.rs`, `pipeline.rs` (with pure-Rust single-pass `stage_clean_flake_copy`, buffered install logging, and concurrent preparation via `std::thread::scope`), and `ipc.rs`; `strata-core::lock` centralizes symlink traversal guards and UTC timestamp formatting shared across `strata-priv-helper` and `strata-desktop`. `strata-desktop` separates domain engines (`nix_profiles.rs` for v2/v3 Nix profiles/generations/closures/dependencies/diffs/conflicts, `history.rs` for bounded `0600` operation history, `telemetry.rs` for live CPU/RAM/load/mounts/GPU/display/network/systemd health, `packages.rs`, `snapshot.rs`, `doctor.rs`, `lifecycle.rs`, `theme.rs`) cleanly from the GPUI presentation layer (`ui/mod.rs`, `ui/state.rs`, `ui/design_system.rs`, `ui/text_input.rs`, and 13 focused `ui/page_*.rs` workspace views).
  - **Transactional Integrity**: Built-in RFC 8259 JSON parser/serializer, Schema v2 validator, advisory `flock` locking, and scoped PolicyKit privilege escalation via standalone `strata-priv-helper` guarantee that `manifest.json` and `/persist/secrets` can never be written in a corrupted or schema-violating state.

### 2.4 Theme & Desktop Configuration: Two-Tier Pure-Nix XDG Engine vs. `stylix` + `home-manager`
- **Decision**: Replace `stylix` and `home-manager` with a pure-Nix asset compiler ([`modules/design/assets.nix`](../modules/design/assets.nix)) and a Two-Tier XDG Configuration Engine ([`modules/design-system.nix`](../modules/design-system.nix)).
- **Justification**:
  - `stylix` + `home-manager` pulled in 14+ transitive flake inputs and triggered Import-From-Derivation (IFD) failures during `nix flake show`.
  - `home-manager` symlinks read-only Nix store files into `~/.config`, breaking applications (like KDE System Settings or Dolphin) that write runtime state into their config files.
  - StrataOS's **Tier 1** places immutable system defaults in `/etc/xdg`, while **Tier 2** (`strata-user-seeds.service`) idempotently copies writable starter configs into `~/.config` only when missing—preserving full user customizability and runtime theme switching via `strata-desktop`.

### 2.5 CPU Scheduling & Memory Pressure: `sched_ext` (`scx`) + `systemd-oomd` + `ananicy-cpp`
- **Decision**: Coordinate `sched_ext` BPF schedulers with `ananicy-cpp` and PSI-based `systemd-oomd` in [`modules/performance.nix`](../modules/performance.nix).
- **Justification**:
  - Running `ananicy-cpp` with CPU `nice`/scheduler overrides simultaneously with `sched_ext` causes scheduling priority inversions. StrataOS automatically sets `apply_nice = false` and `apply_sched = false` in `ananicy-cpp` whenever a `sched_ext` BPF scheduler (`scx_bpfland`, `scx_lavd`, `scx_cake`) is active, keeping `ananicy-cpp` focused strictly on I/O priority (`apply_ionice = true`) and OOM scoring (`apply_oom_score_adj = true`).
  - `systemd-oomd` is configured on `system.slice` and `user.slice` using PSI memory pressure (`ManagedOOMMemoryPressure = "kill"`, `80%` threshold) while **omitting `ManagedOOMSwap = "kill"`**, preventing false-positive kills when compressed Zram swap is heavily utilized during compilation or gaming.

---

## 3. Module Dependency & Interface Map

| Module File | Primary Responsibility | Key Inputs (`strata.*`) | Generated NixOS / Systemd Outputs |
| :--- | :--- | :--- | :--- |
| [`modules/contract.nix`](../modules/contract.nix) | Canonical Schema v2 constants, regexes, reserved accounts, allowed preseed keys | — | Imported by `options.nix`, `core.nix`, and `/etc/strata/contract.json` |
| [`modules/options.nix`](../modules/options.nix) | Canonical Schema v2 typed `options.strata.*` hierarchy | User `manifest.json` / Nix overrides | Validated `config.strata` tree |
| [`modules/core.nix`](../modules/core.nix) | Eval assertions, bootloader, bounded journald/Nix min-free, kernel, users, 9 subsystem features | `hostname`, `username`, `timezone`, `features.{virtualization,scanning,nixLd,...}` | `assertions`, `boot.*`, `users.users`, `virtualisation.libvirtd`, `programs.nix-ld`, `hardware.sane` |
| [`modules/storage.nix`](../modules/storage.nix) | Ephemeral `tmpfs` `/`, Disko GPT + ESP + LUKS2 + Btrfs, Zram, `smartd`, TPM 2.0 LUKS2, scrub/trim | `storage.{disk,encryption,smartd,tpm2Unlock,tmpfsRootSize,zram*}` | `fileSystems."/"`, `disko.*`, `zramSwap`, `services.smartd`, `security.tpm2`, `boot.initrd.systemd.tpm2` |
| [`modules/stateless.nix`](../modules/stateless.nix) | Selective persistence across system, service state, secrets, and multi-user homes | `persistence.*`, `extraUsers`, `features.virtualization`, `network.tailscale`, `security.usbGuard` | `systemd.mounts`, `boot.initrd.systemd.mounts`, `systemd.tmpfiles.settings`, `/etc/strata/persistence.json` |
| [`modules/performance.nix`](../modules/performance.nix) | `sched_ext`, `nix-daemon` cgroup isolation, GameMode, `thermald`, `irqbalance`, configurable `oomd`, `ananicy-cpp` | `profile`, `performance.{tuning,scheduler,nixDaemonIsolation,gamemode,thermald,irqbalance,oomdMemoryPressureLimit}` | `services.scx-loader`, `systemd.services.nix-daemon`, `programs.gamemode`, `services.thermald`, `systemd.oomd` |
| [`modules/hardware.nix`](../modules/hardware.nix) | Multi-vendor GPU, PRIME, microcode, `fwupd`, Thunderbolt (`boltd`), IIO sensors, battery limit, `colord` | `hardware.{gpu,nvidiaOpen,prime,virtualization,fwupd,thunderbolt,sensors,batteryChargeLimit}` | `hardware.graphics`, `hardware.nvidia`, `services.hardware.bolt`, `strata-battery-charge-limit`, `services.colord` |
| [`modules/network.nix`](../modules/network.nix) | NetworkManager, MAC randomization, DoT/DNSSEC (`resolved`), Avahi mDNS, Tailscale, TCP BBR, CAKE, DSCP QoS | `network.{wifiPowerSave,macRandomization,dns,dnsOverTls,dnssec,mdns,tailscale,tcpBbr,sqm,qos}` | `networking.*`, `services.resolved`, `services.avahi`, `services.tailscale`, `networking.nftables.tables.strata_qos` |
| [`modules/security.nix`](../modules/security.nix) | Hardening tiers, AppArmor, USBGuard, FIDO2, firewall port lists, OpenSSH port + lockout guard, `fail2ban` | `security.{hardening,firewall,allowedTcpPorts,allowedUdpPorts,apparmor,usbGuard,fido2,ssh}` | `boot.kernel.sysctl`, `security.apparmor`, `services.usbguard`, `services.pcscd`, `services.openssh`, `services.fail2ban` |
| [`modules/cache.nix`](../modules/cache.nix) | GPU shader cache environment & daily quota pruner | `performance.shaderCacheMaxGiB` | `environment.sessionVariables`, `strata-shader-cache-prune.{service,timer}` |
| [`modules/design-system.nix`](../modules/design-system.nix) | Pure-Nix 7-palette compiler, `/etc/xdg` layer, dconf defaults, Night Light seed, `strata-user-seeds` | `theme.palette`, `desktop.{profile,nightLight}` | `strata-themes-pack`, `environment.etc."xdg/..."`, `strata-user-seeds.service` |
| [`modules/desktop.nix`](../modules/desktop.nix) | KDE Plasma 6 Wayland, PipeWire latency profiles & BT codecs, KDE Connect, fonts, portals, `strata-display-apply` | `desktop.{enable,profile,audioProfile,kdeConnect,monitors}`, `features.{flatpak,bluetooth}` | `services.desktopManager.plasma6`, `services.pipewire`, `programs.kdeconnect`, `strata-display-apply.service` |
| [`modules/recovery.nix`](../modules/recovery.nix) | Configurable scheduled read-only Btrfs snapshots of `/persist` with retention & space watermark guard | `recovery.{enable,schedule,retention,minFreePercent}` | `strata-persist-snapshot.{service,timer}` |
| [`modules/app.nix`](../modules/app.nix) | Always installs zero-GUI `strata-priv-helper` & Polkit policy; desktop profiles install GPUI `strata-desktop`, `.desktop` launchers & icons | `desktop.enable` | `environment.systemPackages`, `/etc/strata/contract.json`, `org.strataos.desktop.policy` |
