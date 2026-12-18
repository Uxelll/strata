# Phase 7: Performance Benchmarks, Automated Testing & Validation Results

## 1. Native Desktop Application Architecture & Performance

`strata-core` and `strata-priv-helper` compile offline with standalone `rustc --edition 2021 -C opt-level=2 -D warnings` with zero external crates.io dependencies (`strata-priv-helper` is `1.3M` and verified free of GUI/Wayland/X11/Vulkan/GTK linkage via `ldd`), while unprivileged `strata-desktop` compiles hermetically via `rustPlatform.buildRustPackage` against `gpui 0.2.2` (`28M` wrapped binary, zero `libgtk`/`libglib`/`libgio`/`libgobject` linkage verified via `ldd`).

- **Self-Test & Controller Startup (`STRATA_SELF_TEST=1`)**: Loads configuration across all 3 layers, inspects system status, enumerates block devices and hardware preflight metrics via zero-subprocess `statvfs` & single-pass PCI probing, checks Wayland/X11/headless display readiness, executes **19** system diagnostics checks (including Nix store/root usage, broken symlinks, and Nix profile health), and validates `DesignTokens` across all 7 palettes in **`17 ms` average wall-clock time** (`88 ms` over 5 runs), compared to **`31 ms` average** (`157 ms` over 5 runs) on the previous GTK 4 implementation.
- **Live Display Smoke Benchmarks (`STRATA_AUTO_CLOSE_MS=200`)**:
  - Wayland (`WAYLAND_DISPLAY=wayland-1`): cold Vulkan pipeline startup `1840 ms`, warm Control Center startup `1105 ms`, warm Guided Installer startup `747 ms` (`exit 0`, vs `1442 ms` baseline on GTK 4).
  - X11 (`DISPLAY=:0`, `WAYLAND_DISPLAY=""`): `884 ms` (`exit 0`).
- **Automated Benchmark Recipe**: Run `just bench` (`scripts/bench.sh`) using `hyperfine` to measure `STRATA_SELF_TEST=1 strata-desktop` wall-clock latency against `jq` baselines.

---

## 2. Flake Dependency & Zero-IFD Evaluation Metrics

| Architectural Metric | **StrataOS 2.0 Verified Value** | Engineering Benefit |
| :--- | :--- | :--- |
| **Locked Flake Inputs (`flake.lock`)** | **`2`** (`nixpkgs`, `disko`) | Minimal supply-chain surface and deterministic lockfile maintenance |
| **`nix flake show` IFD Status** | **100% Clean (Zero IFD)** across all checks, configs, and packages | Fast, deterministic evaluation without realizing derivations during eval |
| **Control Center** | 11 workspaces | Includes the guided installer and declarative package manager. |
| **WCAG 2.1 Verified Palettes** | **`7` Dual-Polarity** (5 Dark + 2 Daylight, AAA body text `15.41:1 – 17.06:1`) | Accessible in both dark studios and high-ambient-light environments |

---

## 3. Automated Verification Matrix (`checks/*.nix`)

The verification matrix in [checks/default.nix](../checks/default.nix) defines 11 checks.

| Check Attribute (`.#checks.x86_64-linux.<name>`) | Source File | What It Verifies |
| :--- | :--- | :--- |
| `origin` | [checks/origin.nix](../checks/origin.nix) | Network defaults, overrides and legacy manifest compatibility |
| `orchestration` | [checks/orchestration.nix](../checks/orchestration.nix) | Passive resource limits for maintenance and user sessions |
| `stateless` | [`checks/stateless.nix`](../checks/stateless.nix) | Ephemeral `tmpfs` `/`, `/sysroot/var/lib/nixos` initrd mount, `/etc/machine-id` bind mount, multi-user homes (`alice` + `bob`), `minimal`/`workstation`/`developer` presets, and feature-aware persistence (`/var/lib/libvirt`, `tailscale`, `usbguard`, `boltd`, `colord`). |
| `storage` | [`checks/storage.nix`](../checks/storage.nix) | Disko GPT layout, 1G ESP (`umask=0077`), LUKS2 (`cryptstrata`, `allowDiscards`), Btrfs subvolumes, Zram swap, `smartd`, TPM 2.0 initrd LUKS2 unlock, and configurable `strata-persist-snapshot` schedule/retention/space guard. |
| `performance` | [`checks/performance.nix`](../checks/performance.nix) | Profile-driven `sched_ext` via `services.scx-loader`, `nix-daemon` cgroup isolation, GameMode (`enableRenice` yielding to `scx`), `thermald`, `irqbalance`, `ananicy-cpp`, configurable PSI `systemd-oomd`, and adaptive power scripts. |
| `network` | [`checks/network.nix`](../checks/network.nix) | Adaptive `wifi.powersave`, MAC randomization, DNS profiles, DoT/DNSSEC via `systemd-resolved`, Avahi mDNS, Tailscale VPN, TCP BBR + `fq` + MTU probing, CAKE SQM, and `strata_qos` nftables table. |
| `security` | [`checks/security.nix`](../checks/security.nix) | `relaxed`/`standard`/`strict` sysctls, strict kernel module/allocator hardening, AppArmor MAC, USBGuard, FIDO2, declarative firewall TCP/UDP ports, OpenSSH port & persistence, `fail2ban`, `mutableUsers = false`, and `pkexec`. |
| `desktop` | [`checks/desktop.nix`](../checks/desktop.nix) | KDE Plasma 6 Wayland, PipeWire latency profiles & BT codecs, KDE Connect, Night Light `kwinrc` seed, Thunderbolt, battery charge limits, `virtualization`/`scanning`/`nixLd` features, and expanded `activated-manifest.json`. |
| `design-system` | [`checks/design-system.nix`](../checks/design-system.nix) | Executes [`scripts/design-audit.py`](../scripts/design-audit.py) verifying WCAG 2.1 AAA/AA contrast across all 7 themes, plus verifies all 42 compiled toolkit files. |
| `matrix` | [`checks/matrix.nix`](../checks/matrix.nix) | Evaluates **10 positive hardware/feature configurations** and **18 negative contract configurations** (verifying eval-time rejection of reserved users, bad disks, duplicate usernames, TPM2 without encryption, strict DoT on system DNS, invalid firewall/QoS ports, etc.). |
| `app` | [`checks/app.nix`](../checks/app.nix) | Runs `shellcheck` on all scripts (`install.sh`, `scripts/bench.sh`), executes **68 Rust unit & integration tests** (`38` in `strata-core`, `4` in `strata-priv-helper`, plus `26` in `strata-desktop` via `buildRustPackage` `doCheck`), verifies zero GUI/display linkage on standalone `strata-priv-helper` and zero GTK/GLib linkage on GPUI `.strata-desktop-wrapped`, verifies `STRATA_SELF_TEST=1 strata-desktop`, and validates `.desktop` files, SVG icons, and Polkit policy. |
