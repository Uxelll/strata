# StrataOS

Reproducible NixOS desktop with an ephemeral root (`tmpfs`), Btrfs snapshots on `/persist`, hardware-aware performance profiles, and a privilege-separated native GPUI Control Center and Installer.

## Quick Start

### Install from a StrataOS ISO

Build the seeded or network-lite Origin ISO on x86-64 Linux and write `result/iso/*.iso` to a USB drive:

```bash
nix --extra-experimental-features 'nix-command flakes' build .#origin-iso
# or lightweight network ISO:
nix --extra-experimental-features 'nix-command flakes' build .#origin-iso-lite
```

### Install from a stock NixOS LiveCD

```bash
git clone https://codeberg.org/vanguard/Strata.git && cd Strata && ./install.sh
```

Or run directly via flakes:

```bash
nix --extra-experimental-features 'nix-command flakes' run .#install
```

## Development & Verification

Enter the pinned development shell (`nix develop`) and use `Justfile` recipes:

```bash
just check-fast      # Diff hygiene, ShellCheck, Ruff, deadnix, Clippy, doc/boundary checks
just check           # All 12 hermetic Nix checks (core, helper, desktop, modules, tack-pins)
just test-ui         # Real GPUI desktop & installer checks under isolated Xvfb
just installer       # Preview the installer locally in simulation mode
just hooks           # Enable repository pre-commit and pre-push git hooks
```

## Tack Pins CLI

Inspect, check, preview, test, apply, or roll back upstream package pins in `.tack/`:

```bash
python3 scripts/tack-pins.py list --json
python3 scripts/tack-pins.py look --all
python3 scripts/tack-pins.py --help
```

Control Center manages per-package pins in **Apps → Sources → Tack pins** via `strata.tack` in `manifest.json`.
