# StrataOS Round 4 — Advanced System Intelligence, Predictive Resilience & Autonomous Operations

> **Status:** Implemented & Verified on branch `feat/subsystem-expansion` (uncommitted working tree atop `9d33d4f`, Zero-IFD, 0 new external crates, 0 new flake inputs, `x86_64-linux` + `aarch64-linux` verified).

---

## 1. Architectural Audit & Round 4 Motivation

Building atop **Round 1** (Boot Health Guard, pre-rebuild Btrfs snapshots, Chrony NTS, `auditd`, filtered Btrfs balance, Kernel PSI), **Round 2** (`strata-watch`, anomaly detection, storage exhaustion forecasting, SHA-256 baseline integrity, adaptive thermal/PSI power, DNS watchdog, circuit-breaker self-healing), and **Round 3** (cross-subsystem human-approval decision queue, dependency-aware multi-stage recovery + verification, cgroup v2 `strata-background.slice` + `user.slice` `MemoryLow` + `maintenance-gate`, zero-trust `/proc` + EDAC + DNS-privacy posture, deployment risk assessor), an architectural audit of the entire codebase exposed six remaining operational gaps:

1. **No Live Runtime Configuration Drift Detection or Lifecycle Attribution:** StrataOS compared `manifest.json` against `/etc/strata/activated-manifest.json`, but did not continuously inspect live runtime kernel sysctls (`kptr_restrict`, `dmesg_restrict`, `yama.ptrace_scope`, `tcp_syncookies`, `protected_hardlinks`, `protected_symlinks`), mount topology (`/` tmpfs, `/persist`), AppArmor LSM active state, or critical core systemd units — nor distinguish *expected pending lifecycle changes* from *unexpected runtime tampering*.
2. **Single-Signal Security Alerts Without Multi-Stage Incident Correlation:** Auth bursts, SHA-256 baseline drift, zero-trust `/proc` findings, and sysctl mutations fired independently without chaining multi-stage compromise sequences or preserving a bounded forensic incident timeline (`/var/log/strata-incidents.jsonl`).
3. **Point-in-Time Hardware Counters Without Longitudinal Degradation Trends:** Round 3 read instant EDAC CE/UE counts and Round 2 read instant NVMe/thermal temperatures, but neither tracked 24-hour EDAC CE acceleration velocity, rolling thermal creep, or repeated thermal-guard excursions.
4. **Snapshot Counting Without Recovery-Point Verification, RPO SLA & Off-Host Readiness:** Recovery checks verified whether *any* snapshot existed, without validating snapshot integrity safely (rejecting symlinks via `symlink_metadata`), ranking the best verified recovery point (`pre-rebuild` / `auto` / `manual`), enforcing declarative RPO hours & minimum verified snapshots, or validating an optional off-host encrypted replication target.
5. **Point-in-Time Network Checks Without Interface Error Deltas & Link-Flap Tracking:** Round 2 probed local DNS and gateway state, but did not track per-interface `/sys/class/net/<iface>/statistics/{rx,tx}_{errors,dropped}` deltas, `carrier_changes` flapping, rolling 1-hour connectivity transition counts, or declarative Tailscale VPN health.
6. **No Predictive Short-Horizon Contention Engine or Post-Activation Health Guard:** `systemd-oomd` reacted after memory pressure spiked, and `nixos-rebuild` had no dedicated post-activation verification service confirming zero failed units, zero critical runtime drift, healthy `/persist`, and intact security posture (with automatic human-approved rollback proposals on failed deployments).

---

## 2. Brainstormed Subsystem Proposals & Ranked Priority Matrix

| Rank | Domain | Proposal | Security | Reliability | Overhead | Complexity | Status |
|---:|---|---|---:|---:|---:|---:|---|
| **1** | A. Config Drift | **Intelligent Runtime Configuration Drift Detection & Lifecycle Attribution** (`detect_runtime_config_drift_in`) | Very High | Very High | Negligible (<1 ms) | Low | **Implemented** |
| **2** | D. Security | **Multi-Signal Security Incident Correlation & Bounded Forensic Timeline** (`correlate_security_incidents`, `/var/log/strata-incidents.jsonl`) | Very High | High | Negligible | Low | **Implemented** |
| **3** | B. Hardware | **Predictive Hardware Reliability & Multi-Sensor Degradation Trends** (`evaluate_hardware_reliability`, `/var/log/strata-hardware-trends.jsonl`) | High | Very High | Negligible | Low | **Implemented** |
| **4** | C & H. DR & Backup | **Disaster Recovery & Backup Readiness Intelligence** (symlink-safe snapshot verification, RPO SLA, best checkpoint ranking, validated `offHostTarget`) | High | Very High | Negligible | Low | **Implemented** |
| **5** | E. Networking | **Network Resilience, Interface Error Deltas & Transition Flap Intelligence** (`read_net_interface_stats_in`, `evaluate_network_resilience`) | High | Very High | Negligible (<1 ms) | Low | **Implemented** |
| **6** | F & G. Resource & Lifecycle | **Predictive Resource Contention Engine & Confined Post-Activation Health Guard** (`predict_resource_contention`, `strata-watch verify-activation`, `strata-post-activation-verify.service`) | Very High | Very High | Negligible | Low | **Implemented** |
| 7 | H. Backup | Live encrypted `btrfs send \| ssh` off-host replication daemon | Medium (requires SSH/KMS secrets) | High | Medium | High | Deferred (Round 4 adds validated target schema + readiness check) |
| 8 | B. Security | Kernel eBPF/LSM dynamic syscall confinement | High | Medium (kernel ABI coupling) | Medium | Very High | Deferred |
| 9 | F. Resource | Dynamic per-tick `systemctl set-property` cgroup mutation | Medium | Risky (oscillation) | Low | Medium | Deferred (declarative slices + `maintenance-gate` are cleaner) |
| 10 | B. Hardware | Active `smartctl` / `nvme` destructive self-test scheduling | Medium | Medium | Low | Medium | Deferred (needs physical NVMe CI) |
| 11 | G. Lifecycle | Unattended automatic rollback execution / cloud telemetry | Low | Risky | Low | Medium | Rejected (violates human-in-the-loop & offline-first invariants) |

---

## 3. Architecture & Data-Flow Integration

```mermaid
flowchart TD
    subgraph Inputs["Live Runtime & Declarative Signals"]
        DEC_M["manifest.json + /etc/strata/activated-manifest.json"]
        SYSCTL["/proc/sys/* + /proc/mounts + AppArmor LSM"]
        NET["/sys/class/net/*/statistics + carrier_changes + Tailscale sock"]
        SNAPS["/persist/.snapshots (symlink-safe scan)"]
        R2R3["HealthSnapshot + RuntimeSecurityAudit + Telemetry Ring"]
    end

    subgraph Core["strata-core::resilience (Pure Rust, Zero GUI, Zero Unsafe)"]
        DRIFT["detect_runtime_config_drift_in()"]
        INC["correlate_security_incidents()"]
        HW["evaluate_hardware_reliability()"]
        DR["assess_disaster_recovery_in()"]
        NETR["evaluate_network_resilience()"]
        CONT["predict_resource_contention()"]
        ACTV["verify_post_activation()"]
        SYN["synthesize_resilience_decisions()"]
    end

    subgraph Runtime["Confined Oneshot Services & Bounded Artifacts"]
        WATCH["strata-watch tick / resilience"]
        POST["strata-post-activation-verify.service (verify-activation)"]
        RSNAP["/run/strata/resilience-snapshot.json"]
        AVJSON["/run/strata/activation-verify.json"]
        INCJ["/var/log/strata-incidents.jsonl (cap 200)"]
        HWJ["/var/log/strata-hardware-trends.jsonl (cap 360)"]
        DQ["/run/strata/decision-queue.json (Human-Approved)"]
    end

    subgraph UI["strata-desktop & Doctor"]
        INTEL["Intelligence Workspace (Drift, Incidents, HW, DR, Resilience Policy)"]
        LIFE["Lifecycle Workspace (Deployment Risk + Post-Activation Badge)"]
        SNAPUI["Snapshots Workspace (DR Coverage & RPO Pill)"]
        DOC["Doctor Diagnostics (6 Round 4 Checks)"]
    end

    DEC_M & SYSCTL --> DRIFT
    R2R3 & DRIFT --> INC
    R2R3 --> HW & CONT
    SNAPS --> DR
    NET --> NETR
    DRIFT & INC & HW & DR & NETR & CONT --> WATCH --> RSNAP & INCJ & HWJ
    WATCH --> SYN --> DQ
    DEC_M & SYSCTL --> POST --> ACTV --> AVJSON
    ACTV -- "Failed Deployment" --> DQ
    RSNAP & INCJ & DQ & AVJSON --> INTEL & LIFE & SNAPUI & DOC
```

---

## 4. Security & Threat Model

- **Strict Privilege Separation & Human-in-the-Loop:** Neither `strata-watch` nor `strata-post-activation-verify.service` ever executes destructive operations (rollbacks, rebuilds, snapshot pruning, network resets) autonomously. Failed deployments or unexpected runtime drifts synthesize human-approved proposals in `/run/strata/decision-queue.json`; clicking the primary action in `strata-desktop` navigates directly to the audited Polkit-gated workspace (`lifecycle`, `snapshots`, or `security`).
- **Path-Traversal & Symlink Guards:**
  - `assess_disaster_recovery_in` inspects `/persist/.snapshots` strictly via `fs::symlink_metadata`, silently skipping symlinks and non-directories to defeat symlink redirection attacks.
  - `is_valid_off_host_target` (enforced symmetrically in both Rust `schema.rs`/`state.rs` and NixOS `modules/resilience.nix`) rejects whitespace, control characters, `..` traversal, and shell metacharacters (`; & | \` $ ( ) < > " ' \`).
- **Confined Systemd Sandboxing:** `strata-post-activation-verify.service` enforces `Type=oneshot`, `RemainAfterExit=true`, `MemoryMax=64M`, `CPUQuota=10%`, `ProtectHome=true`, `ProtectKernelTunables=true`, `ProtectKernelModules=true`, `ProtectControlGroups=true`, `PrivateTmp=true`, `RestrictRealtime=true`, and `LockPersonality=true`.
- **Verified Zero-GUI / Zero-GTK Isolation (`ldd`):**
  - `strata-priv-helper`: **0 GUI/GTK/GLib libraries**.
  - `strata-watch`: **0 GUI/GTK/GLib libraries**.
  - `.strata-desktop-wrapped`: **0 GTK/GLib libraries**.

---

## 5. Declarative Configuration (`strata.resilience.*`)

```json
"resilience": {
  "enable": true,
  "configDriftCheck": true,
  "incidentCorrelation": true,
  "hardwareTrends": true,
  "postActivationVerify": true,
  "maxRpoHours": 36,
  "minVerifiedSnapshots": 1,
  "networkFlapThreshold": 3,
  "offHostTarget": null
}
```

| Option | Type / Range | Default | Operational Behavior |
|---|---|---|---|
| `resilience.enable` | `bool` | `true` | Master toggle for Round 4 engines and `strata-post-activation-verify.service`. |
| `resilience.configDriftCheck` | `bool` | `true` | Audits live sysctls, `/proc/mounts`, AppArmor LSM, and core units with lifecycle attribution. |
| `resilience.incidentCorrelation` | `bool` | `true` | Chains multi-signal security anomalies into `/var/log/strata-incidents.jsonl` (max 200). |
| `resilience.hardwareTrends` | `bool` | `true` | Appends rolling NVMe/thermal/EDAC samples to `/var/log/strata-hardware-trends.jsonl` (max 360). |
| `resilience.postActivationVerify` | `bool` | `true` | Enables confined `strata-post-activation-verify.service` writing `/run/strata/activation-verify.json`. |
| `resilience.maxRpoHours` | `1..=720` | `36` | RPO freshness ceiling for newest verified `/persist/.snapshots` checkpoint. |
| `resilience.minVerifiedSnapshots` | `1..=30` | `1` | Minimum count of verified read-only snapshots required for full DR coverage. |
| `resilience.networkFlapThreshold` | `2..=20` | `3` | Rolling 1-hour connectivity state transitions triggering flapping alerts. |
| `resilience.offHostTarget` | `null` or URI/path | `null` | Validated `ssh://`, `btrfs://`, `s3://`, `/mnt/`, `/media/`, or `/run/media/` target for future off-host replication. |

---

## 6. Operational Procedures & Failure/Recovery Scenarios

- **Inspect live Round 4 resilience telemetry:**
  ```bash
  strata-watch resilience
  strata-watch resilience --json
  ```
- **Run transactional post-activation verification manually (strict exit code for CI/scripts):**
  ```bash
  strata-watch verify-activation --strict --json
  ```
- **Failure Scenario — Failed Activation / Missing `/persist`:**
  `strata-post-activation-verify.service` records `passed: false` and `rollbackRecommended: true` in `/run/strata/activation-verify.json`, logs `activation_verify_failed` to `/var/log/strata-events.jsonl`, and enqueues `rollback-failed-activation` (`requiresHumanApproval: true`) in `/run/strata/decision-queue.json`. The operator reviews the banner in the **Lifecycle** or **Intelligence** workspace and executes an audited rollback through Polkit + `strata-priv-helper`.
- **Failure Scenario — Unexpected Kernel Hardening Tampering + Auth Burst:**
  `detect_runtime_config_drift_in` flags `fs.protected_symlinks` or `kernel.yama.ptrace_scope` as `unexpected-runtime-drift`; `correlate_security_incidents` chains it with SSH/sudo/auditd threat signals into `incident_control_downgrade` (`Critical`, 88% confidence), appends forensic evidence to `/var/log/strata-incidents.jsonl`, and queues `contain-incident_control_downgrade`.

---

## 7. Verified Test, Multi-Arch & QEMU/KVM Results

| Suite | Command / Scope | Verified Result |
|---|---|---|
| Rust Formatting | `cargo fmt --all -- --check` | **PASS** (0 formatting diffs) |
| Rust Lints | `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** (0 warnings) |
| Rust Unit & Integration Tests | `cargo test --workspace` | **PASS — 98 passed, 0 failed** (`61` `strata-core`, `32` `strata-desktop`, `4` `strata-priv-helper`, `1` `strata-watch`) |
| NixOS Architectural Checks (`x86_64-linux`) | All **12** `checks.x86_64-linux.*` (`stateless`, `storage`, `performance`, `network`, `security`, `desktop`, `design-system`, `intelligence`, `orchestration`, `resilience`, `matrix`, `app`) | **PASS (12/12)** |
| `aarch64-linux` Flake Evaluations | `checks.aarch64-linux.resilience`, `packages.aarch64-linux.strata-watch`, `nixosConfigurations.strata-arm64` | **PASS (3/3)** |
| QEMU/KVM Stateless VM & Failure-Injection Suite | `nix build .#vm-test-stateless --no-link -L` (Steps 1–12) | **PASS in 23.71 s** — verified `strata-post-activation-verify.service` (`passed: true`), `strata-watch resilience --json` (`reliabilityScore >= 80`, `verifiedSnapshots >= 1`, `rpoMet: true`, `unexpectedCount: 0`), `/var/log/strata-hardware-trends.jsonl`, and failure-injection (`verify-activation --strict` against missing persist root failing cleanly + emitting `rollback-failed-activation` with `requiresHumanApproval: true`), **0 failed systemd units** |
| Live Wayland GPUI Launch | `STRATA_AUTO_CLOSE_MS=500 strata-desktop` | **PASS** (`exit 0`) |

---

## 8. Before-and-After Benchmarks, Closure & Dependency Impact

Measured with `hyperfine` (3 warmups, 25 runs) against release Nix store outputs:

| Metric | Pre-Round-4 Baseline (`9d33d4f`) | Post-Round-4 | Delta |
|---|---:|---:|---:|
| `STRATA_SELF_TEST=1 strata-desktop` wall time | `14.6 ± 0.4 ms` | `14.6 ± 0.4 ms` | **`+0.0 ms`** |
| `STRATA_SELF_TEST=1 strata-desktop` peak RSS | `10.8 ± 0.1 MiB` | `10.5 ± 0.1 MiB` | **`-0.3 MiB`** |
| `strata-watch self-test` wall time (now includes all 6 Round 4 engines + `verify-activation`) | `34.1 ± 3.2 ms` | `39.9 ± 2.6 ms` | `+5.8 ms` |
| `strata-watch self-test` peak RSS | `8.9 ± 0.1 MiB` | `9.1 ± 0.1 MiB` | **`+0.2 MiB`** |
| `strata-watch maintenance-gate` wall time / RSS | `1.6 ± 0.5 ms` / `4.0 ± 0.0 MiB` | **`1.5 ± 0.3 ms` / `4.0 ± 0.0 MiB`** | **`-0.1 ms` / `+0.0 MiB`** |
| `strata-watch` idle background RAM | `0 B` | **`0 B`** | **`0 B`** |
| `strata-priv-helper` binary / Nix closure | `1,527,536 B` / `611.7 MiB` | `1,543,792 B` / `611.7 MiB` | `+16.3 KiB` / **`+0.0 MiB`** |
| `strata-watch` binary / Nix closure | `1,610,760 B` / `48.5 MiB` | `1,930,984 B` / `48.8 MiB` | `+320 KiB` / **`+0.3 MiB`** |
| `.strata-desktop-wrapped` binary / Nix closure | `30,989,248 B` / `667.3 MiB` | `31,298,888 B` / `667.9 MiB` | `+310 KiB` / **`+0.6 MiB`** |
| External crates added (`Cargo.lock`) | `0` | **`0`** | **`0`** |
| Flake inputs added (`flake.nix`) | `0` | **`0`** | **`0`** |

---

## 9. Deferred Work & Hardware Validation Gaps

- **Hardware-Only Validation Gaps:** Real ECC/EDAC DIMM error progression, physical NVMe thermal/wear transitions, physical Wi-Fi/Ethernet NIC link carrier-flapping under packet loss, and bare-metal `aarch64-linux` boot (all logic verified via deterministic unit tests + `x86_64-linux` QEMU/KVM VM tests + `aarch64-linux` Nix evaluations).
- **Deferred Capabilities:** Encrypted off-host `btrfs send` replication transport (schema & URI validator ready), eBPF/LSM syscall confinement, and physical NVMe active SMART self-tests.
