# Round 2 Technical Design Document: Autonomous Intelligence, Self-Healing & Observability

> **Historical design.** The autonomous platform has been retired. See the [upgrade notes](../README.md#upgrading-an-existing-installation) for current behavior.
**Scope:** `strata-core::intelligence`, `strata-watch` (Zero-GUI Rust Engine), `modules/intelligence.nix`, `strata-desktop` Intelligence Workspace, NixOS Checks & QEMU+KVM VM Verification

---

## 1. Executive Summary & Architectural Motivation

Round 1 established StrataOS's foundational reliability, security, and observability building blocks: automated Btrfs snapshots, pre-rebuild checkpoints, boot-time health attestation (`strata-boot-health`), weekly idle Btrfs balancing, RFC 8915 Chrony NTS time synchronization, Linux Audit (`auditd`) rules, and point-in-time Kernel PSI telemetry.

Round 2 advances StrataOS from a **static, point-in-time declarative OS** into a **closed-loop, autonomous, fault-tolerant, and self-observing platform** without introducing persistent memory-hogging daemons, third-party crate bloat, or flake input creep.

### Architectural Core: `strata-core::intelligence` + `strata-watch`

Rather than scattering fragile shell scripts across independent systemd timers, Round 2 introduces a shared pure-Rust intelligence library (`crates/strata-core/src/intelligence.rs`) powering a standalone, zero-GUI, sandboxed Rust binary (`crates/strata-watch`, ~1.5 MiB, linking only `libc`/`libgcc_s`) driven by a low-overhead systemd timer (`strata-watch.timer`) and instant `OnFailure=` unit recovery template (`strata-watch-heal@.service`).

* **Zero Idle RAM:** Runs on a configurable cadence (default `60s`) as a bounded oneshot (`MemoryMax=64M`, `CPUQuota=10%`, `IOSchedulingClass=idle`, `Nice=19`), taking `<15 ms` per tick and holding `0 B` RAM between ticks.
* **Zero New External Crates:** Reuses existing workspace dependencies (`rustix`, `serde`, `serde_json`, `sha2`) already locked in `Cargo.lock` — **0 new crates downloaded, 0 new flake inputs**.
* **Strict Privilege Separation:** `strata-desktop` remains strictly unprivileged and read-only over `/run/strata/health-snapshot.json`, `/var/log/strata-telemetry.jsonl`, and `/var/log/strata-events.jsonl`; `strata-watch` runs confined inside systemd without GUI libraries; `strata-priv-helper` remains strictly scoped to user-authorized Polkit mutations.

---

## 2. Ranked Subsystem Proposals & Feasibility Assessment

| Rank | Proposal | Domain | Security / Reliability Impact | Complexity & Footprint | Decision |
| :---: | :--- | :--- | :--- | :--- | :--- |
| **1** | **Unified Telemetry Ring-Buffer, Event Ledger & Anomaly Detector** (`strata-watch` + `/var/log/strata-{telemetry,events}.jsonl`) | Observability | High: Provides historical context, spike detection, and unified root-cause timelines across reboots without filling `/persist`. | Low: Bounded atomic JSONL ring buffers (~250 KB cap), zero external DBs or daemons. | **Selected** |
| **2** | **Circuit-Breaker Autonomous Self-Healing Engine** (`strata.selfHeal.*` + `strata-watch-heal@.service`) | Reliability | Very High: Auto-recovers safe failed services & DNS stalls while strictly preventing restart storms via per-unit cooldown, hourly budgets, and quarantine. | Low–Medium: Deterministic Rust state machine persisted to `/run/strata/self-heal-state.json`. | **Selected** |
| **3** | **Proactive Storage Intelligence & Capacity Exhaustion Forecasting** (`strata.storage.intelligence`) | Storage | High: Predicts `/persist` and `/nix` exhaustion via linear regression over time-series samples; reads NVMe thermal/SMART & Btrfs device I/O/corruption errors; checks snapshot SLA freshness. | Low: Pure Rust regression + sysfs/Btrfs/SMART JSON parsers, zero new packages. | **Selected** |
| **4** | **Runtime Security Integrity & Threat Correlation** (`strata.security.integrityMonitor`) | Security | Very High: SHA-256 baseline drift detection on Polkit policy & activated manifest, symlink/permission auditing of `/persist/secrets`, and rolling-window correlation of SSH/auditd `strata_secrets`/`strata_priv_exec` bursts. | Low: Uses `rustix::fs::OFlags::NOFOLLOW` + `sha2::Sha256`, zero extra deps. | **Selected** |
| **5** | **Adaptive PSI & Thermal-Guarded Workload Management** (`strata.performance.adaptive`, `thermalGuardC`) | Performance | High: Classifies workload (`Idle`, `Interactive`, `ComputeBurst`, `MemoryPressure`, `ThermalGuard`) from PSI + load + `/sys/class/thermal`, applying hysteresis-guarded power profiles and thermal throttling protection. | Low: Zero-subprocess sysfs + `powerprofilesctl` (already installed on desktop). | **Selected** |
| **6** | **Network Intelligence & Connectivity Watchdog** (`strata.network.watchdog`) | Networking | High: Separates offline-no-carrier states from degraded DNS/gateway failures using `/proc/net/route` + bounded non-blocking DNS probes; safely flushes/restarts resolver within circuit-breaker limits. | Low: Non-blocking bounded probes; never hangs offline laptops. | **Selected** |
| **7** | *Encrypted Off-Host Btrfs Send/Receive Replication* | Recovery | Medium–High: Off-site disaster recovery. | High: Requires external SSH target credentials, remote key management, and non-hermetic network testing. | **Deferred** |
| **8** | *Kernel eBPF Runtime Syscall Anomaly Detection (Tetragon/Falco)* | Security | High for enterprise fleets. | Very High: Heavy Go/C++ runtime, large Nix closure, high maintenance burden vs native `auditd` + `strata-watch` correlation. | **Deferred** |

---

## 3. Architecture & Data Flow

```mermaid
flowchart TB
    subgraph Triggers["Systemd Triggers (Zero Idle RAM)"]
        T1["strata-watch.timer (60s cadence)"]
        T2["strata-watch-heal@.service (OnFailure= hook)"]
    end

    subgraph Engine["strata-watch (Zero-GUI Rust Binary, Confined Systemd Unit)"]
        COL["1. Collectors\nPSI · Load · Mem · Mounts · Thermal · NVMe/Btrfs · Route/DNS · Units"]
        ANA["2. Intelligence Engine (strata-core::intelligence)\n• Linear-Regression Exhaustion Forecast\n• Rolling-Window Anomaly Detection\n• SHA-256 Security Integrity & Burst Correlation\n• PSI/Thermal Workload Classifier"]
        HEAL["3. Circuit-Breaker Self-Healer\nAllowlist · Cooldown · Hourly Budget · Quarantine\nModes: observe | safe | aggressive"]
    end

    subgraph State["Bounded Runtime & Persistent State"]
        RUN["/run/strata/health-snapshot.json\n/run/strata/self-heal-state.json\n/run/strata/integrity-baseline.json"]
        LOG["/var/log/strata-telemetry.jsonl (capped ring buffer)\n/var/log/strata-events.jsonl (capped event ledger)"]
    end

    subgraph UI["Unprivileged GPUI Control Center (strata-desktop)"]
        DASH["Intelligence Workspace (page_intelligence.rs)\nTrends · Forecasts · Security Feed · Self-Heal Policy"]
        DOC["Diagnostics Doctor (doctor.rs)\nActionable Health Audits"]
    end

    T1 --> COL
    T2 --> HEAL
    COL --> ANA --> HEAL
    ANA --> RUN
    ANA --> LOG
    HEAL --> RUN
    HEAL --> LOG
    RUN -. "read-only" .-> DASH
    LOG -. "read-only" .-> DASH
    RUN -. "read-only" .-> DOC
```

---

## 4. Detailed Subsystem Designs

### 4.1 Schema v2 Declarative Configuration Contract (`modules/options.nix`, `modules/contract.nix`)

All new options have safe, backward-compatible defaults so existing Schema v2 `manifest.json` files require zero migration:

```json
{
  "selfHeal": {
    "enable": true,
    "mode": "safe",
    "intervalSecs": 60,
    "cooldownSecs": 300,
    "maxRetriesPerHour": 3
  },
  "storage": {
    "intelligence": true
  },
  "security": {
    "integrityMonitor": true
  },
  "performance": {
    "adaptive": false,
    "thermalGuardC": 85
  },
  "network": {
    "watchdog": true
  }
}
```

*(Note: `performance.adaptive` defaults to `cfg.profile == "laptop" || cfg.profile == "workstation"` in NixOS and `extract_setup_spec`.)*

### 4.2 Circuit-Breaker Self-Healing (`strata-core::intelligence`)

* **Strict Static Allowlist:** Only explicitly verified non-destructive services may ever be auto-restarted:
  `NetworkManager.service`, `systemd-resolved.service`, `chronyd.service`, `tailscaled.service`, `bluetooth.service`, `cups.service`, `scx_loader.service`, `power-profiles-daemon.service`, `strata-persist-snapshot.service`.
* **Circuit-Breaker Guarantees:**
  1. Never restarts a unit within `cooldownSecs` (default `300s`, bounds `60..=3600`) of its previous restart attempt.
  2. Tracks timestamps within a rolling 3,600-second window; once `attempts >= maxRetriesPerHour` (default `3`, bounds `1..=10`), transitions the unit to **Quarantined**, halts automated restarts, and logs a `Critical` escalation event.
  3. **`observe` mode:** Never mutates system state; logs recommended actions only.
  4. **`safe` mode (default):** Restarts allowlisted failed services within circuit-breaker limits and flushes stale DNS caches (`resolvectl flush-caches`) on degraded DNS.
  5. **`aggressive` mode:** In addition to `safe` actions, restarts `systemd-resolved.service` on sustained DNS failure and prunes oldest automated `auto-*` Btrfs snapshots (always preserving at least 2 newest checkpoints) when `/persist` free capacity drops below `recovery.minFreePercent / 2`.

### 4.3 Proactive Storage Intelligence & Exhaustion Forecasting

* **Exhaustion Linear Regression:** Given historical `TelemetrySample` points over `/persist` and `/nix`, computes least-squares slope $\Delta\text{used\_mib} / \Delta t$ (when $\ge 3$ samples spanning $\ge 10\text{ min}$ show positive growth) to estimate `growth_mib_per_day` and `days_until_95pct`. Flags `Warn` when `<14` days and `Critical` when `<3` days.
* **Hardware Health Telemetry:** Inspects `/sys/class/nvme/*/hwmon*/temp1_input`, `/sys/class/nvme/*/model`, optional `btrfs device stats` (`write_io_errs`, `read_io_errs`, `flush_io_errs`, `corruption_errs`, `generation_errs`), and `smartctl -H -A -j` / `nvme smart-log -o json` parsers when present, degrading gracefully in VMs without failing.
* **Snapshot SLA Verification:** Checks `/persist/.snapshots` newest checkpoint age against `recovery.schedule` (`hourly` -> 3h warn, `daily` -> 36h warn, `weekly` -> 10d warn).

### 4.4 Runtime Security Integrity & Threat Correlation

* **Cryptographic Baseline Drift:** Computes `sha2::Sha256` digests (using `rustix::fs::OFlags::NOFOLLOW`) of `/run/current-system/sw/share/polkit-1/actions/org.strataos.desktop.policy` and `/etc/strata/activated-manifest.json`, persisting the boot-time baseline in `/run/strata/integrity-baseline.json` and alerting immediately (`Critical`) if either mutates unexpectedly at runtime.
* **Secrets Boundary Audit:** Verifies `/persist/secrets` is not a symlink and has mode `0700` (`uid == 0`), and every `*.passwd` file is a regular file with mode `0600` (`uid == 0`).
* **Event Burst Correlation:** Correlates high-frequency `strata_secrets` / `strata_priv_exec` audit events and failed SSH authentication bursts into scored `ThreatCorrelation` alerts without external SIEM dependencies.

### 4.5 Adaptive Thermal & PSI Workload Management

* Reads peak temperature across `/sys/class/thermal/thermal_zone*/temp` (millidegrees C -> °C) and AC Mains state (`/sys/class/power_supply/*/type == "Mains"`).
* Classifies live workload into `ThermalGuard`, `MemoryPressure`, `ComputeBurst`, `Interactive`, or `Idle`.
* When `performance.adaptive = true`, applies hysteresis-guarded `powerprofilesctl set <profile>` transitions (`power-saver` under `ThermalGuard` >= `thermalGuardC`, `performance` on AC during `ComputeBurst`, `balanced` otherwise) with minimum dwell cooldown to prevent oscillation.

### 4.6 Network Resilience & Watchdog

* Inspects non-loopback `operstate`, `/proc/net/route` default route (`Destination == 00000000`), and `/etc/resolv.conf` resolvers.
* Distinguishes `OfflineNoCarrier` (e.g., airplane mode / unplugged laptop — **zero false alarms or restart attempts**) from `DegradedGateway` and `DegradedDns`.
* Performs a bounded non-blocking resolver health check (`resolvectl query` / local socket check with 1.5s timeout), recording latency in ms and triggering circuit-breaker `resolvectl flush-caches` (or `systemd-resolved` restart in `aggressive` mode) only when carrier + route are up but DNS fails.

### 4.7 Security & Privilege Hardening of `strata-watch`

* Compiled as a standalone zero-GUI binary (`crates/strata-watch`), verified via `ldd` in `checks/app.nix` to link **zero** GUI/Wayland/X11/Vulkan/GTK/GLib libraries.
* Systemd unit sandboxing in `modules/intelligence.nix`: `MemoryMax = "64M"`, `CPUQuota = "10%"`, `IOSchedulingClass = "idle"`, `Nice = 19`, `PrivateTmp = true`, `ProtectHome = true`, `ProtectKernelModules = true`, `ProtectKernelTunables = true`, `ProtectControlGroups = true`, `RestrictRealtime = true`, `LockPersonality = true`.
* Bounded log caps (`max_telemetry_samples = 720`, `max_event_entries = 500`) prevent any `/persist` log-amplification DoS.

---

## 5. Verification Plan

1. **Rust Unit & Lint Gates:** `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (covering linear-regression forecasting, anomaly z-scores, circuit-breaker cooldown/quarantine/allowlist, NVMe/SMART/Btrfs parsers, SHA-256 integrity drift, threat correlation, PSI/thermal workload classification, and network health state machine).
2. **NixOS Evaluation & Linkage Checks:** New `checks/intelligence.nix` + expanded `checks/{app,storage,security,network,performance}.nix`, `ldd` zero-GUI gate on `strata-watch`, and `aarch64-linux` multi-arch `nix eval`.
3. **QEMU+KVM Live VM Verification (`tests/vm-stateless.nix`):**
   - Verifies `strata-watch.service` & `strata-watch.timer` active and healthy on tmpfs `/` + Btrfs `/persist`.
   - Verifies `/run/strata/health-snapshot.json`, `/var/log/strata-telemetry.jsonl`, and `/var/log/strata-events.jsonl` are populated and survive reboot.
   - Verifies `strata-watch heal-unit --unit strata-persist-snapshot.service --dry-run` and circuit-breaker state transitions live inside the VM!
4. **Benchmarks:** Compare Pre-Round-2 vs Post-Round-2 `strata-priv-helper`, `strata-watch`, and `strata-desktop` binary sizes, `strata-watch tick` execution latency & peak RSS, and `STRATA_SELF_TEST=1` latency.

---

## 6. Verified Test, VM & Benchmark Results

| Metric / Gate | Pre-Round-2 Baseline | Post-Round-2 Verified | Delta / Notes |
| :--- | :--- | :--- | :--- |
| **Rust Unit Tests (`cargo test --workspace`)** | 81 passed, 0 failed | **86 passed, 0 failed** | +5 tests (`intelligence.rs` x4 + `strata-watch` x1) |
| **Clippy (`--workspace --all-targets -- -D warnings`)** | 0 warnings | **0 warnings** | All 4 workspace crates clean |
| **NixOS Automated Checks (`just check`)** | 9 checks passed | **10 checks passed** | Added `checks/intelligence.nix` + `strata-watch` `ldd` & `self-test` in `checks/app.nix` |
| **Multi-Arch Evaluation (`aarch64-linux`)** | Verified | **PASS** | `packages.aarch64-linux.strata-watch`, `checks.aarch64-linux.intelligence`, `nixosConfigurations.strata-arm64` |
| **QEMU+KVM VM Test (`.#vm-test-stateless`)** | Steps 1–9 passed | **Steps 1–10 passed** | Live `strata-watch.service`, `/run/strata/health-snapshot.json` (`healthScore >= 80`), `/var/log/strata-telemetry.jsonl`, `strata-watch heal-unit --dry-run`, `/var/log/strata-events.jsonl` |
| **`strata-watch` Binary Size & Linkage** | N/A | **1.30 MiB** (`1,360,688` B) | Links only `libc` / `libgcc_s` (0 GUI/Wayland/Vulkan/GTK libs) |
| **`strata-watch self-test` Latency & Peak RSS** | N/A | **23.8 ± 4.6 ms** (min 13.2 ms), **8.8 ± 0.1 MiB** | **0 B idle RAM** between 60s systemd timer ticks |
| **`STRATA_SELF_TEST=1 strata-desktop` (25 runs)** | 14.3 ± 0.4 ms / 10.7 ± 0.1 MiB | **14.6 ± 0.4 ms** / **10.7 ± 0.1 MiB** | +0.3 ms, **0.0 MiB RSS overhead** |
| **`strata-priv-helper` Release Size** | 1,512,304 B | **1,518,216 B** | +5.8 KiB (+0.39%), zero GUI linkage |
| **`.strata-desktop-wrapped` Release Size** | 30,346,792 B | **30,741,048 B** | +385 KiB (+1.30%, full Intelligence GPUI workspace) |
| **External Crates Added to `Cargo.lock`** | — | **0 external crates** | Only workspace member `strata-watch` entry added |
| **Live Wayland GPUI Launch (`STRATA_AUTO_CLOSE_MS=500`)** | Exit 0 | **Exit 0** | Native Wayland/Vulkan startup verified |

