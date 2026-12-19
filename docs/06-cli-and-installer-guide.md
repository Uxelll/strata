# Phase 6: Native Desktop Control Center (`strata-desktop`) & Graphical Installer Guide

## 1. Split 3-Crate Rust Architecture (`crates/strata-{core,priv-helper,desktop}/`)

StrataOS separates its native Rust control plane along strict privilege and dependency boundaries: zero-external-crate shared domain core (`strata-core`), zero-crate zero-GUI root Polkit helper (`strata-priv-helper`), and GPU-accelerated unprivileged GPUI (`gpui 0.2.2`) desktop application (`strata-desktop`), installed via [`modules/app.nix`](../modules/app.nix):

- **Control Center** follows GNOME Human Interface Guidelines with a single sidebar (Device, Software, Data & access, Advanced), neutral Adwaita-style surfaces, grouped preference cards, and palette accents. Press `Ctrl+K` for search and actions, `Ctrl+J` for the Activity sheet, `Ctrl+R` to refresh, and `Esc` to close an overlay.
- **One-Command LiveCD Quick Start (`./install.sh` / `nix run .#install`)**: Bundles `disko`, `mkpasswd`, and partitioning utilities in `strata-priv-helper`, plus GPUI Vulkan/Wayland/X11 runtime libraries and SVG icons in `strata-desktop`. `./install.sh` reuses cached `strata-desktop` binaries when present and runs conditional LiveCD GC only when `/nix/.rw-store` (or `/nix`) free space drops below `2048 MiB`. Launching `STRATA_INSTALLER_MODE=1 strata-desktop` opens directly to the 6-step **System Installer** wizard with live RAM/Swap telemetry while streaming install plans over stdin directly to elevated zero-GUI `strata-priv-helper exec-install` / `exec-repair` via passwordless `sudo -n` or `pkexec` (never writing secret plans to `/tmp`).
- **Freeze Prevention (UI Render Loop & LiveCD OOM Guards)**:
  - All potentially blocking operations (diagnostics, hardware preflight, theme toolkit sync, Btrfs snapshots, password updates, privileged manifest writes, rebuilds, rollbacks, GC, and installation) run on background worker threads streaming `WorkerMsg` updates over non-blocking channels to GPUI tasks (`cx.spawn`), with bounded 600-line console `VecDeque` buffers and zero-subprocess `statvfs` mount checks.
  - On LiveCD installations: binary-cached `kde-gtk-config` wrapper (no C++/Qt6 source rebuild), automatic temporary compressed `zram` swap when absent, single-pass pure-Rust flake staging (skipping `.git`/`target`/build artifacts with symlink-escape rejection), concurrent non-destructive target prep, direct `config.system.build.diskoScript` execution, disk-backed `TMPDIR` / `XDG_CACHE_HOME` / `build-dir` under `/mnt/nix/var/nix/builds`, adaptive RAM-aware Nix parallelism with `--option eval-cache true`, and conditional build-time cache reclamation in `install.sh`.

### 1.1 Three-Layer Runtime Configuration Precedence
`strata-desktop` resolves its operational paths and simulation mode across three layers (highest to lowest priority), inspectable inside **Advanced settings → Environment**:
1. **Layer 3 — Session Overrides (`ConfigOverrides`)**: In-app Simulation (Dry-Run) toggle or temporary session settings.
2. **Layer 2 — Environment Variables**: `STRATA_FLAKE_DIR`, `STRATA_MANIFEST`, `STRATA_PERSIST_ROOT`, `STRATA_LOCK_FILE`, `STRATA_VERBOSE`, `STRATA_DRY_RUN`.
3. **Layer 1 — Built-in Canonical Defaults**: `/persist/etc/nixos` (fallback `/etc/strata/flake` or `/etc/nixos`), `/persist`, `/run/lock/strata.lock`.

---

## 2. Control Center workspaces

Manifest saves validate Schema v2, use locking and compare-and-swap protection, and keep a backup. Open **Activity** with Ctrl+J to view progress. Press Ctrl+K to search across all pages and actions. The Control Center no longer writes an operation history.

1. **Overview** shows a status-first summary, pending changes, at-a-glance health, quick links, device details, and edition controls.
2. **Updates**:
   - **Single-Build Closure Preview & Activation**: Builds once into a temporary link, computes `nix store diff-closures`, presents a scrollable confirmation dialog, and activates (`switch` or `boot`) without redundant rebuilds.
   - **Store usage** shows space available under `/nix`. Use `nix flake update` in the flake directory to update inputs.
   - **System Generations, Diffs & Rollback**: Lists `/nix/var/nix/profiles/system-*-link` generations with UTC creation timestamps, NixOS labels, interactive **Diff vs Active** closure comparison, and atomic confirmation-gated rollback.
   - **Store Cleanup & GC**: Run cleanup manually when needed. StrataOS no longer schedules weekly generation deletion. The cleanup tool prunes old generations (by count or duration, always preserving the active generation), runs `nix-collect-garbage`, and optionally runs `nix store optimise`.
3. **Diagnostics** checks storage, permissions, failed services, boot health, the Nix daemon socket and persistence drift on demand.
4. **Apps** separates installed declarations from software discovery, searches locked nixpkgs, verifies attributes, and opens a pushed app detail view. Import or export package lists and rebuild to activate changes. Use `nix profile` separately for imperative packages.
5. **Persistence**: Selects `minimal`, `workstation`, or `developer` preset, searches and filters custom declared paths alongside built-in persistence defaults (`stateless.nix` baseline), and adds/removes system or user `$HOME` persistent directories and files with path-traversal rejection.
6. **Usage & features** selects a hardware profile, validates compatibility, toggles features and imports or exports presets. Hardware, network, and performance controls live in **Advanced settings**.
7. **Appearance** previews and applies the 13 built-in palettes over shared Adwaita-style surfaces. Configure monitors in KDE or declare them under `desktop.monitors` in the manifest.
8. **Security**: Configures kernel hardening tier (`relaxed`, `standard`, `strict`), nftables firewall + declarative TCP/UDP ports, AppArmor MAC, USBGuard, FIDO2/PC/SC keys, OpenSSH (with custom TCP port and lockout prevention), authorized public keys, declarative additional local users (`extraUsers` with `wheel` role & confirmation-gated removal), and isolated `0600` yescrypt password updates in `/persist/secrets/<user>.passwd`.
9. **Btrfs Snapshots**: Displays live `/persist` mount usage alongside `/persist/.snapshots`, lists snapshots with UTC timestamps, creates read-only Btrfs snapshots, prunes oldest snapshots beyond retention count, configures automated snapshot schedule/retention/free-space guard (`strata.recovery.*`), and restores relative paths via CoW reflink copies.
10. **Advanced settings**: Tabbed studio for Device, Storage, Graphics, Network, Performance, raw `manifest.json` editing with validation/formatting, and Environment provenance. A shared toolbar provides schema-v2 save, JSON import/export, and PCI GPU/PRIME auto-detection.
11. **System Installer (6-Step Guided Wizard)**:
   - **Step 1 — Welcome & Hardware**: Deferred live hardware readiness overview (CPU model & uarch, RAM/Swap & RAM-tiered Nix parallelism guard, UEFI/BIOS boot mode, PCI GPUs, network connectivity, kernel/compatibility warnings, and repair mode entry). Open **Installation tools and repair** to rescan drives or load a saved setup.
   - **Step 2 — Disk & Partitions**: Live-media-protected candidate disk selector, visual proportional **GPT + EFI ESP (512 MiB) + LUKS2 encrypted Btrfs (`/`, `/nix`, `/persist`, `/var/log`)** partition layout bar, explicit destructive-format warnings, and LUKS2 passphrase setup.
   - **Step 3 — Identity & Region**: Hostname, primary user account & live password confirmation match indicator, keyboard layout, timezone, and locale configuration.
   - **Step 4 — Desktop** lets you select a profile and preview the theme. Graphical profiles offer KDE Plasma 6 or GNOME. The server profile runs without a desktop.
   - **Step 5 — Review & Confirm**: Complete target/configuration summary, inline validation blockers, saved setup export (`0600`), dry-run staging toggle, and destructive wipe confirmation dialog.
   - **Step 6 — Install & Complete**: 5-stage live progress timeline, real elapsed timer, real per-stage timings (`Preflight`, `Disko`, `Target Prep`, `nixos-install`), expandable technical console log, actionable error recovery guidance on failure, and post-install summary with confirmation-gated `Reboot System`.
