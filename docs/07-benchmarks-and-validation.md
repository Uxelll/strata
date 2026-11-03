# Phase 7: Performance Benchmarks, Automated Testing & Validation Results

## 1. Quantitative Control Plane Benchmarks (`hyperfine`)

All benchmarks were executed on the target `x86_64-linux` host using `hyperfine 2.0.0` (`--warmup 5 --runs 40`) measuring StrataOS's native compiled Rust control plane (`strata`, `strata-theme`, `strata-install`).

### 1.1 Measured Execution Latency & Memory Footprint

| Command | Binary | Mean Wall Time | Min … Max | Peak RSS Memory | Operational Scope |
| :--- | :--- | ---: | ---: | ---: | :--- |
| `strata config show --origin --json` | `strata` | **0.64 ms** (`638.7 ± 65.5 µs`) | `512.0 … 890.1 µs` | **3.5 MiB** | 4-layer config resolution (`Flag > Env > YAML > Default`) + JSON serialization |
| `strata --version` | `strata` | **0.67 ms** (`667.2 ± 389.7 µs`) | `521.5 … 3030.5 µs` | **3.4 MiB** | Cold/warm binary startup latency |
| `strata status --json` | `strata` | **0.67 ms** (`672.5 ± 77.1 µs`) | `548.2 … 912.4 µs` | **3.5 MiB** | Full Schema v2 manifest parse + validation + generation inspection |
| `strata-theme list --json` | `strata-theme` | **0.71 ms** (`708.7 ± 353.2 µs`) | `530.4 … 2610.0 µs` | **3.5 MiB** | Lists all 7 WCAG-verified palettes with active theme detection |
| `strata-install --validate-only --json` | `strata-install` | **0.88 ms** (`879.8 ± 380.5 µs`) | `694.1 … 3160.5 µs` | **3.9 MiB** | Preseed contract validation + Schema v2 normalization + secret stripping |
| `strata doctor --json` | `strata` | **1.63 ms** (`1632.3 ± 519.2 µs`) | `1240.0 … 3890.2 µs` | **3.9 MiB** | Full system health, mount check, PCI GPU scan, CPU uarch & `$HOME` drift audit |

### 1.2 Compiled Binary Footprint
| Binary | Store Path | Stripped / Optimized Size (`-C opt-level=3`) | External Runtime Crate Dependencies |
| :--- | :--- | ---: | :--- |
| `strata` | `/nix/store/...-strata-cli-2.0.0/bin/strata` | **1.1 MiB** | `0` (Pure Rust `std` + `libc`) |
| `strata-install` | `/nix/store/...-strata-cli-2.0.0/bin/strata-install` | **839 KiB** | `0` (Pure Rust `std` + `libc`) |
| `strata-theme` | `/nix/store/...-strata-cli-2.0.0/bin/strata-theme` | **803 KiB** | `0` (Pure Rust `std` + `libc`) |

---

## 2. Flake Dependency & Zero-IFD Evaluation Metrics

| Architectural Metric | **StrataOS 2.0 Target & Measured Value** | Engineering Benefit |
| :--- | :--- | :--- |
| **Locked Flake Inputs (`flake.lock`)** | **`2`** (`nixpkgs`, `disko`) | Minimal supply-chain surface and deterministic lockfile maintenance |
| **`nix flake show` IFD Status** | **100% Clean (Zero IFD)** across all 9 checks, 6 configs, and 4 packages | Fast, deterministic evaluation without realizing derivations during eval |
| **Post-Install CLI State Commands** | **`7` Domains** (`pkg`, `persist`, `feature`, `profile`, `ssh`, `display`, `snapshot`) | Full transactional control plane with `flock` locking |
| **WCAG 2.1 Verified Palettes** | **`7` Dual-Polarity** (5 Dark + 2 Daylight, AAA body text `15.41:1 – 17.06:1`) | Accessible in both dark studios and high-ambient-light environments |

---

## 3. Automated Verification Matrix (`checks/*.nix`)

All 9 automated check derivations in [`checks/default.nix`](../checks/default.nix) build and pass in a hermetic Nix sandbox:

| Check Attribute (`.#checks.x86_64-linux.<name>`) | Source File | What It Verifies | Status |
| :--- | :--- | :--- | :--- |
| `stateless` | [`checks/stateless.nix`](../checks/stateless.nix) | Ephemeral `tmpfs` `/`, `/sysroot/var/lib/nixos` initrd mount, `/etc/machine-id` bind mount, multi-user homes (`alice` + `bob`), and `minimal`/`workstation`/`developer` preset differentiation. | **PASS** |
| `storage` | [`checks/storage.nix`](../checks/storage.nix) | Disko GPT layout, 1G ESP (`umask=0077`), LUKS2 (`cryptstrata`, `allowDiscards`), Btrfs subvolumes (`/nix`, `/persist`, `/persist/.snapshots`), Zram swap, and idle-priority scrub/trim. | **PASS** |
| `performance` | [`checks/performance.nix`](../checks/performance.nix) | Profile-driven `sched_ext` (`scx_bpfland`, `scx_lavd --autopower`, `scx_cake`, `none`), `ananicy-cpp` nice/sched yield coordination, PSI `systemd-oomd`, and adaptive power scripts. | **PASS** |
| `network` | [`checks/network.nix`](../checks/network.nix) | Adaptive `wifi.powersave`, DNS profiles, TCP BBR + `fq` + MTU probing, CAKE SQM dispatcher script, and `strata-qos` DSCP EF / WMM priority nftables service. | **PASS** |
| `security` | [`checks/security.nix`](../checks/security.nix) | `relaxed`/`standard`/`strict` sysctl tiers, OpenSSH host key persistence, SSH lockout prevention, `fail2ban`, `mutableUsers = false`, and `sudo.execWheelOnly`. | **PASS** |
| `desktop` | [`checks/desktop.nix`](../checks/desktop.nix) | KDE Plasma 6 Wayland, `plasma-login-manager`, headless `server` mode, declarative multi-monitor `strata-display-apply` script, PipeWire, and `strata-shader-cache-prune`. | **PASS** |
| `design-system` | [`checks/design-system.nix`](../checks/design-system.nix) | Executes [`scripts/design-audit.py`](../scripts/design-audit.py) verifying WCAG 2.1 AAA/AA contrast across all 164 pool colors and 7 themes, plus verifies all 42 compiled toolkit files. | **PASS** |
| `matrix` | [`checks/matrix.nix`](../checks/matrix.nix) | Evaluates **10 positive hardware/feature configurations** and **10 negative contract configurations** (verifying eval-time rejection of reserved users, bad disks, missing PRIME bus IDs, SSH lockout, path traversal, etc.). | **PASS** |
| `cli` | [`checks/cli.nix`](../checks/cli.nix) | Runs `shellcheck` on all scripts, compiles and executes all **13 Rust unit tests**, verifies CLI spec parity ([`scripts/check-spec.sh`](../scripts/check-spec.sh)), and runs all **17 behavioral & installer tests** ([`tests/test-cli.sh`](../tests/test-cli.sh), [`tests/test-installer.sh`](../tests/test-installer.sh)). | **PASS** |
