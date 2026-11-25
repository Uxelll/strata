# Phase 6: Native Desktop Control Center (`strata-desktop`) & Graphical Installer Guide

## 1. Split 3-Crate Rust Architecture (`crates/strata-{core,priv-helper,desktop}/`)

StrataOS separates its native zero-external-crate Rust control plane into three focused crates: shared domain core (`strata-core`), minimal zero-GUI root Polkit helper (`strata-priv-helper`), and unprivileged GTK 4 desktop application (`strata-desktop`), installed via [`modules/app.nix`](../modules/app.nix):

- **Minimalist Technical Workbench UI (`crates/strata-desktop/src/ui/`)**: Persistent logically grouped sidebar, clean top header bar with live manifest sync state & `Ctrl+K` Command Palette, progressive-disclosure forms, and a collapsible bottom Operation Console Drawer.
- **One-Command LiveCD Quick Start (`./install.sh` / `nix run .#install`)**: Bundles `disko`, `mkpasswd`, and partitioning utilities in `strata-priv-helper`, plus wrapped GTK 4/Adwaita/icons in `strata-desktop`. Launching `STRATA_INSTALLER_MODE=1 strata-desktop` opens directly to the **System Installer** workspace with live RAM/Swap telemetry while streaming install plans over stdin directly to elevated zero-GUI `strata-priv-helper exec-install` / `exec-repair` via passwordless `sudo -n` or `pkexec` (never writing secret plans to `/tmp`).
- **Freeze Prevention (GTK Main Thread & LiveCD OOM Guards)**:
  - All potentially blocking operations (diagnostics, hardware preflight, theme toolkit sync, Btrfs snapshots, password updates, privileged manifest writes, rebuilds, rollbacks, GC, and installation) run on background worker threads with batched 600-line bounded console output.
  - On LiveCD installations: binary-cached `kde-gtk-config` wrapper (no C++/Qt6 source rebuild), automatic temporary compressed `zram` swap when absent, disk-backed `TMPDIR` / `XDG_CACHE_HOME` / `build-dir` under `/mnt/nix/var/nix/builds`, adaptive RAM-aware Nix parallelism throttling, and build-time compiler cache reclamation in `install.sh`.

### 1.1 Three-Layer Runtime Configuration Precedence
`strata-desktop` resolves its operational paths and simulation mode across three layers (highest to lowest priority), inspectable inside **Setup & Config → Runtime Env**:
1. **Layer 3 — Session Overrides (`ConfigOverrides`)**: In-app Simulation (Dry-Run) toggle or temporary session settings.
2. **Layer 2 — Environment Variables**: `STRATA_FLAKE_DIR`, `STRATA_MANIFEST`, `STRATA_PERSIST_ROOT`, `STRATA_LOCK_FILE`, `STRATA_VERBOSE`, `STRATA_DRY_RUN`.
3. **Layer 1 — Built-in Canonical Defaults**: `/persist/etc/nixos` (fallback `/etc/strata/flake` or `/etc/nixos`), `/persist`, `/run/lock/strata.lock`.

---

## 2. Twelve Graphical Workspaces

All state mutations acquire an exclusive `flock` on `/run/lock/strata.lock`, validate the resulting JSON against the Schema v2 contract before writing, create an atomic `.bak` backup, and write via `sync_all()` + atomic `rename()`:

1. **Overview**: Live OS version, profile, palette, kernel track, persistence tier, current generation, snapshot count, Schema v2 validity badge, one-click template initialization when missing, and a live desired `manifest.json` vs activated NixOS generation (`/run/current-system/etc/strata/activated-manifest.json`, with staged profile and `.bak` fallback) diff viewer with backup restoration.
2. **System Lifecycle**:
   - **Single-Build Closure Preview & Activation**: Builds once into a temporary link, computes `nix store diff-closures`, presents a scrollable confirmation dialog, and activates (`switch` or `boot`) without redundant rebuilds.
   - **Flake Lockfile Management**: Inspects locked input revisions and ages in days, updates `flake.lock` with 5-backup rotation, and optionally commits to Git and rebuilds.
   - **System Generations & Rollback**: Lists `/nix/var/nix/profiles/system-*-link` generations and rolls back atomically after confirmation.
   - **Store Cleanup & GC**: Prunes old generations (by count or duration, always preserving the active generation), runs `nix-collect-garbage`, and optionally runs `nix store optimise`.
3. **Packages**: Locked-flake `nixpkgs` attribute search (including scoped prefixes such as `kdePackages.` or `nerd-fonts.`), batched pre-rebuild attribute verification & metadata inspection (`VERIFIED`/`UNFREE`/`BROKEN`/`NOT FOUND`), active-generation sync tracking (`ACTIVE` / `PENDING ADD` / `PENDING REMOVAL` with 1-click restore), StrataOS built-in base/desktop overlap detection & pruning, 5 categorized non-redundant package bundles, A–Z/Z–A sorting, status filters, bulk multi-select removal/clear with confirmation dialogs, and `.txt`/`.json` list import/export.
4. **Persistence**: Selects `minimal`, `workstation`, or `developer` preset and adds/removes system or user `$HOME` persistent directories and files with path-traversal rejection.
5. **Profiles & Features**: Switches between the 6 hardware profiles (`desktop`, `laptop`, `gaming`, `workstation`, `server`, `powersave`), toggles all 9 subsystem features (`gaming`, `containers`, `virtualization`, `flatpak`, `printing`, `scanning`, `bluetooth`, `shell`, `nixLd`), and configures `sched_ext`, `nix-daemon` isolation, GameMode, `thermald`, `irqbalance`, OOMD PSI thresholds, and shader cache quotas.
6. **Design Themes**: Showcases all 7 WCAG 2.1 AAA palettes (5 dark + 2 daylight) with instant live re-styling of the running GTK 4 application window alongside KDE Plasma 6, GTK 3/4, Kitty, btop, Neovim, and wallpaper synchronization.
7. **Display & Monitors**: Configures desktop motion profile (`standard` / `reduced-motion`), PipeWire audio latency profile (`balanced` / `low-latency`), KDE Night Light & KDE Connect, and per-output Wayland monitor topology (`mode`, `position`, `scale`, `vrr`, `rotation`).
8. **Security & SSH**: Configures kernel hardening tier (`relaxed`, `standard`, `strict`), nftables firewall + declarative TCP/UDP ports, AppArmor MAC, USBGuard, FIDO2/PC/SC keys, OpenSSH (with custom TCP port and lockout prevention), authorized public keys, and isolated `0600` yescrypt password updates in `/persist/secrets/<user>.passwd`.
9. **Btrfs Snapshots**: Creates read-only Btrfs snapshots in `/persist/.snapshots`, prunes oldest snapshots beyond retention count, configures automated snapshot schedule/retention/free-space guard (`strata.recovery.*`), and restores relative paths via CoW reflink copies.
10. **Diagnostics & Audit**: Runs comprehensive mount, `/persist` free-space, `0600` secret mode, `sched_ext`, THP, PSI OOM, `ananicy-cpp`, TPM2/DoT/Tailscale/AppArmor/USBGuard/KVM/battery limit, and GPU/battery alignment checks, detects unpersisted `$HOME` folders with one-click **Persist Folder** buttons, and runs safe auto-remediation.
11. **Setup & Config**: Tabbed studio providing a complete Schema v2 system setup form (with PCI GPU & PRIME auto-detection and JSON import), a raw `manifest.json` editor with live validation/formatting, and a Runtime Env configuration provenance viewer.
12. **System Installer**: Graphical preflight dashboard, live-media-protected disk selector, LUKS2 & user password setup, Schema v2 preseed import/export (`0600`), dry-run staging, bootloader repair mode, and a 5-phase background installation pipeline with real-time progress bar and streaming log console.
