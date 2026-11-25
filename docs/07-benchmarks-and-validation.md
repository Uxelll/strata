# Phase 7: Performance Benchmarks, Automated Testing & Validation Results

## 1. Native Desktop Application Architecture & Performance

`strata-desktop` and `strata-priv-helper` compile offline with `rustc --edition 2021 -C opt-level=2 -D warnings` with zero external crates.io dependencies (`strata-desktop` links directly against `GTK 4` and `GLib/GIO` shared libraries in the Nix store, while `strata-priv-helper` has zero GUI linkage).

- **Self-Test & Controller Startup (`STRATA_SELF_TEST=1`)**: Loads configuration across all 3 layers, inspects system status, enumerates block devices and hardware preflight metrics, executes full system diagnostics, and generates all 7 GTK 4 palette CSS stylesheets in milliseconds.
- **Automated Benchmark Recipe**: Run `just bench` (`scripts/bench.sh`) using `hyperfine` to measure `STRATA_SELF_TEST=1 strata-desktop` wall-clock latency against `jq` baselines.

---

## 2. Flake Dependency & Zero-IFD Evaluation Metrics

| Architectural Metric | **StrataOS 2.0 Verified Value** | Engineering Benefit |
| :--- | :--- | :--- |
| **Locked Flake Inputs (`flake.lock`)** | **`2`** (`nixpkgs`, `disko`) | Minimal supply-chain surface and deterministic lockfile maintenance |
| **`nix flake show` IFD Status** | **100% Clean (Zero IFD)** across all checks, configs, and packages | Fast, deterministic evaluation without realizing derivations during eval |
| **Desktop Control Center Workspaces** | **`12` Workspaces** | Full transactional control over lifecycle, packages, persistence, themes, displays, security, snapshots, diagnostics, setup, and installation |
| **WCAG 2.1 Verified Palettes** | **`7` Dual-Polarity** (5 Dark + 2 Daylight, AAA body text `15.41:1 – 17.06:1`) | Accessible in both dark studios and high-ambient-light environments |

---

## 3. Automated Verification Matrix (`checks/*.nix`)

All 9 automated check derivations in [`checks/default.nix`](../checks/default.nix) build and pass in a hermetic Nix sandbox:

| Check Attribute (`.#checks.x86_64-linux.<name>`) | Source File | What It Verifies |
| :--- | :--- | :--- |
| `stateless` | [`checks/stateless.nix`](../checks/stateless.nix) | Ephemeral `tmpfs` `/`, `/sysroot/var/lib/nixos` initrd mount, `/etc/machine-id` bind mount, multi-user homes (`alice` + `bob`), and `minimal`/`workstation`/`developer` preset differentiation. |
| `storage` | [`checks/storage.nix`](../checks/storage.nix) | Disko GPT layout, 1G ESP (`umask=0077`), LUKS2 (`cryptstrata`, `allowDiscards`), Btrfs subvolumes (`/nix`, `/persist`, `/persist/.snapshots`), Zram swap, and idle-priority scrub/trim. |
| `performance` | [`checks/performance.nix`](../checks/performance.nix) | Profile-driven `sched_ext` via `services.scx-loader` (`scx_bpfland`, `scx_lavd` `PowerSave`, `scx_cake`, `none`), SCX PolicyKit action, `ananicy-cpp` nice/sched yield coordination, PSI `systemd-oomd`, and adaptive power scripts. |
| `network` | [`checks/network.nix`](../checks/network.nix) | Adaptive `wifi.powersave`, DNS profiles, TCP BBR + `fq` + MTU probing, CAKE SQM dispatcher script, and `networking.nftables.tables.strata_qos` DSCP EF / WMM priority table. |
| `security` | [`checks/security.nix`](../checks/security.nix) | `relaxed`/`standard`/`strict` sysctl tiers, OpenSSH host key persistence, SSH lockout prevention, `fail2ban`, `mutableUsers = false`, and `sudo.execWheelOnly`. |
| `desktop` | [`checks/desktop.nix`](../checks/desktop.nix) | KDE Plasma 6 Wayland, `plasma-login-manager`, headless `server` mode, declarative multi-monitor `strata-display-apply` script, PipeWire, and `strata-shader-cache-prune`. |
| `design-system` | [`checks/design-system.nix`](../checks/design-system.nix) | Executes [`scripts/design-audit.py`](../scripts/design-audit.py) verifying WCAG 2.1 AAA/AA contrast across all 7 themes, plus verifies all 42 compiled toolkit files. |
| `matrix` | [`checks/matrix.nix`](../checks/matrix.nix) | Evaluates **10 positive hardware/feature configurations** and **14 negative contract configurations** (verifying eval-time rejection of reserved users, bad disks, duplicate usernames, invalid ports, missing PRIME bus IDs, SSH lockout, path traversal, etc.). |
| `app` | [`checks/app.nix`](../checks/app.nix) | Runs `shellcheck` on all scripts, compiles and executes all **Rust unit & integration tests** across all 3 crates (`strata-core`, `strata-priv-helper`, `strata-desktop`), verifies zero GTK/GLib linkage on standalone `strata-priv-helper`, verifies `STRATA_SELF_TEST=1 strata-desktop`, and validates `.desktop` files, SVG icons, and Polkit policy. |
