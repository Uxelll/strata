# Phase 6: Control Plane (`strata`), Installer (`strata-install`) & Theme Engine (`strata-theme`) Guide

## 1. Unified Control Plane Architecture (`crates/strata-cli/`)

The StrataOS control plane is compiled into three self-contained Rust binaries installed system-wide via [`modules/cli.nix`](../modules/cli.nix):
- **`strata`**: System lifecycle, transactional manifest state editor, Btrfs snapshot manager, and health/drift auditor.
- **`strata-install`**: Interactive TUI wizard and unattended JSON preseed installer.
- **`strata-theme`**: Instantaneous multi-toolkit runtime color-scheme switcher.

### 1.1 Four-Layer Configuration Precedence
Every `strata` invocation resolves its operational settings across four layers (highest to lowest priority):
1. **Layer 4 — Explicit CLI Flags**: `--flake`, `--manifest`, `--persist-root`, `--lock-file`, `--color`, `--no-color`, `--verbose`, `--quiet`, `--json`, `--dry-run`, `--yes`.
2. **Layer 3 — Environment Variables**: `STRATA_FLAKE_DIR`, `STRATA_MANIFEST`, `STRATA_PERSIST_ROOT`, `STRATA_LOCK_FILE`, `STRATA_COLOR`, `NO_COLOR`, `STRATA_VERBOSE`, `STRATA_QUIET`, `STRATA_JSON`, `STRATA_DRY_RUN`, `STRATA_YES`.
3. **Layer 2 — User Config File**: `$XDG_CONFIG_HOME/strata/config.yaml` (or `~/.config/strata/config.yaml` / `STRATA_CONFIG_FILE`).
4. **Layer 1 — Built-in Defaults**: `/persist/etc/nixos` (fallback `/etc/nixos`), `/persist`, `/run/lock/strata.lock`.

Inspect active configuration and provenance at any time:
```bash
strata config show --origin
strata config show --origin --json
```

---

## 2. Complete `strata` Command Reference

### 2.1 System Lifecycle Commands
```bash
# View system dashboard (OS version, profile, palette, generation, snapshot count, manifest validity)
strata status [--json]

# Validate manifest.json and switch to a new system generation
strata rebuild [--ask] [--boot] [-- <extra nixos-rebuild args>]

# Stage a new system generation for the next reboot without switching immediately
strata boot [--ask]

# Update flake.lock inputs (rotates newest 5 flake.lock.bak-* backups and prints input revision diffs)
strata update [--commit] [--rebuild]

# Atomically roll back to the previous or a specific system generation
strata rollback [--generation <N>]

# Prune old generations (always preserving the active generation) and run garbage collection
strata clean [--keep <N> | --keep-since <DURATION>] [--optimise]
```

### 2.2 Transactional Declarative State Commands
All state commands acquire an exclusive `flock` on `/run/lock/strata.lock`, validate the resulting JSON against the Schema v2 contract before writing, create an atomic `.bak` backup, and write via atomic rename:
```bash
# Package management (strata.extraPackages)
strata pkg list [--json]
strata pkg add htop jq ripgrep
strata pkg remove htop

# Selective persistence management (strata.persistence.*)
strata persist status [--json]
strata persist add --user Workspace
strata persist add --system /srv/containers
strata persist remove --user Workspace

# Feature subsystem toggles (gaming, containers, flatpak, printing, bluetooth, shell)
strata feature list [--json]
strata feature enable gaming
strata feature enable containers
strata feature disable printing

# Hardware-aware profile switching (desktop, laptop, gaming, workstation, server, powersave)
strata profile show [--json]
strata profile set laptop

# OpenSSH server & authorized public key management
strata ssh list [--json]
strata ssh add-key "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI... user@host"
strata ssh enable

# Declarative Wayland monitor topology & VRR (applied via kscreen-doctor)
strata display list [--json]
strata display set-monitor DP-1 --mode 2560x1440@165 --pos 0,0 --scale 1.25 --vrr automatic
strata display clear-monitors

# Read-only Btrfs snapshot management (/persist/.snapshots)
strata snapshot list [--json]
strata snapshot create pre-experiment
strata snapshot prune --keep 10
strata snapshot restore pre-experiment-1793748000 --path homes/user/.config

# Interactive transactional editor & password management
strata settings
strata passwd [USER]
```

### 2.3 Diagnostics & Stateless Drift Auditing (`doctor` / `audit`)
```bash
# Comprehensive health check with actionable hardware/persistence suggestions
strata doctor --suggest

# Strict machine-readable JSON audit for CI or monitoring
strata audit --strict --json
```

---

## 3. Installing StrataOS (`strata-install`)

### 3.1 Interactive TUI Installation
Run `strata-install` from the live environment to launch the guided hardware-detecting wizard:
```bash
sudo strata-install
```

### 3.2 Unattended Preseed Installation
Provide a Schema v2 (or legacy Schema v1) preseed file via `--preseed` or `STRATA_PRESEED`:
```bash
# Validate a preseed file and preview the normalized Schema v2 target manifest
strata-install --preseed ./my-preseed.json --validate-only --json

# Dry-run stage into a temporary root (verifies 0600 secrets and 0644 manifest)
strata-install --preseed ./my-preseed.json --root /tmp/stage-mnt --dry-run

# Perform unattended installation
sudo strata-install --preseed ./my-preseed.json --yes
```
