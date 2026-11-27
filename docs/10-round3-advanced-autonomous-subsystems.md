# StrataOS Round 3 — Advanced Autonomous Subsystems, Cgroup v2 Orchestration & Zero-Trust Runtime Governance

> **Status:** Implemented & Verified on branch `feat/subsystem-expansion` (uncommitted working tree, Zero-IFD, 0 new external crates, 0 new flake inputs, `x86_64-linux` + `aarch64-linux` verified).

---

## 1. Executive Summary & Architectural Audit (Pre-Round 3)

Following **Round 1** (Boot Health Guard, pre-rebuild Btrfs checkpoints, Chrony RFC 8915 NTS, `auditd` watch rules, weekly filtered Btrfs balance, live Kernel PSI telemetry) and **Round 2** (`strata-watch` zero-GUI intelligence engine, statistical anomaly detection, NVMe/Btrfs/capacity exhaustion forecasting, SHA-256 baseline integrity + journald threat correlation, adaptive thermal/PSI power profiles, DNS watchdog, circuit-breaker self-healing, and the GPUI Intelligence workspace), a comprehensive codebase audit identified five high-value architectural gaps:

1. **No Cross-Subsystem Decision Engine or Human-in-the-Loop Governance:** Round 2 detected individual signals (storage exhaustion, quarantined units, integrity findings), and Round 1 logged boot-health attestations to `/var/log/strata-boot-health.jsonl`, but no layer correlated signals *across* subsystems to synthesize explainable, confidence-scored proposals (such as recommending a NixOS generation rollback after consecutive degraded boots + quarantined services) while respecting explicit operator overrides (`Approve` / `Defer` / `Dismiss`).
2. **Flat Service Recovery Without Dependency Awareness or Post-Restart Verification:** `strata-watch` iterated failed systemd units in flat order without healing failed upstream root causes (e.g. `NetworkManager.service` → `systemd-resolved.service` → `tailscaled.service` / `chronyd.service`) first, and did not verify `systemctl is-active` post-restart to confirm recovery succeeded.
3. **Unbounded Background Maintenance Contention:** Periodic maintenance jobs (`strata-btrfs-balance`, `fstrim`, `strata-persist-snapshot`, `strata-shader-cache-prune`) set `Nice=19` and `IOSchedulingClass=idle`, but lacked dedicated cgroup v2 slice isolation (`CPUWeight`, `IOWeight`, `MemoryHigh`, `ManagedOOMPreference=kill`), lacked `MemoryLow` protection on interactive `user.slice`, and ran even while on battery power or under active CPU/I/O/Memory PSI stalls.
4. **No Zero-Trust Runtime Process/Capability, Hardware EDAC, or DNS-Privacy Posture Auditing:** Security monitoring checked static files and journal logs, but did not inspect live `/proc/<pid>` processes for fileless `(deleted)` binaries, execution from writable `/tmp` / `/dev/shm` / `/var/tmp`, or untrusted root processes outside `/nix/store` holding elevated `CapEff` without `NoNewPrivs`. Nor did it surface kernel EDAC/ECC hardware RAM error counters (`/sys/devices/system/edac/mc/mc*/{ce,ue}_count`) or score declarative DNS-over-TLS/DNSSEC/NTS privacy posture.
5. **No Pre-Activation Deployment Risk / Blast-Radius Assessment:** The Lifecycle workspace showed raw leaf manifest diffs before rebuilds, without scoring blast radius (kernel/GPU/LUKS/TPM2/profile/firewall mutations) or guiding operators on when staged `--boot` activation and a pre-rebuild snapshot are recommended over live `switch`.

---

## 2. Brainstormed Proposals & Ranked Selection Matrix

| Rank | Domain | Proposal | Security | Reliability | Performance / Overhead | Complexity | Selected for Round 3? |
|---:|---|---|---:|---:|---:|---:|---|
| **1** | H. Decision Engine | **Cross-Subsystem Decision Engine & Human-Approval Queue** (`DecisionQueue`, confidence scoring, evidence chains, `Approve`/`Defer`/`Dismiss` persistence) | High (Polkit-gated) | Very High | Negligible (<1 ms) | Low | **Yes** |
| **2** | C. Fault Tolerance | **Dependency-Aware Multi-Stage Recovery, Post-Restart Verification & Rollback Intelligence** | High (allowlisted) | Very High | Negligible | Low | **Yes** |
| **3** | A & G. Orchestration & Maintenance | **Cgroup v2 Resource Orchestration (`strata-background.slice` + `user.slice` `MemoryLow`) & Predictive Maintenance Gate (`ExecCondition=`)** | High (confined) | Very High | Positive (prevents UI stutter; 1.6 ms gate) | Low | **Yes** |
| **4** | B, D & E. Security, Hardware & Privacy | **Zero-Trust `/proc` Process/Capability Auditor, EDAC Hardware RAM Error Telemetry & DNS/NTS Privacy Posture Engine** | Very High | High | Low (~10 ms pure-Rust `/proc` scan) | Low | **Yes** |
| **5** | F. Lifecycle | **System Lifecycle Deployment Risk & Blast-Radius Assessor** (`assess_deployment_risk` in Lifecycle workspace) | High | High | Negligible (<0.1 ms) | Low | **Yes** |
| 6 | B. Security | Dynamic eBPF/LSM syscall confinement (`bpftool` + custom CO-RE probes) | High | Medium (kernel ABI coupling) | Medium | Very High | Deferred (heavy toolchain & kernel drift risk) |
| 7 | D. Hardware | Active `smartctl` / `nvme-cli` destructive self-test scheduling | Medium | Medium | Low | Medium | Deferred (requires bare-metal NVMe/SATA hardware validation) |
| 8 | E. Network | Continuous external ICMP/DoT endpoint probing & active multi-WAN failover | Medium (outbound traffic) | Medium | Low | High | Deferred (violates offline/airgapped privacy-first principle) |
| 9 | F. Lifecycle | Automated unattended `nixos-rebuild switch` on flake updates | Low (high blast radius) | Risky | High | High | Rejected (violates human-in-the-loop safety invariant) |
| 10 | H. Intelligence | Embedded local ML/LLM runtime for anomaly inference | Medium | Low | Very High (RAM/GPU bloat) | Very High | Rejected (violates StrataOS zero-idle-RAM, lightweight Rust ethos) |

---

## 3. Architecture & Closed-Loop Data Flow

```mermaid
flowchart TD
    subgraph Inputs["Zero-Subprocess Telemetry & Declarative Inputs"]
        M["manifest.json (Schema v2)"]
        PROC["/proc/&lt;pid&gt;/{exe,status}"]
        EDAC["/sys/devices/system/edac/mc*"]
        PSI["Kernel PSI + Thermal + AC Mains"]
        BH["/var/log/strata-boot-health.jsonl"]
        SH["/run/strata/self-heal-state.json"]
    end

    subgraph Core["strata-core::autonomy (Pure Rust, Zero GUI, Zero Unsafe)"]
        DEP["plan_dependency_aware_recovery()"]
        ZT["scan_proc_zero_trust() + assess_security_posture()"]
        GATE["evaluate_maintenance_gate()"]
        DEC["synthesize_cross_subsystem_decisions()"]
        RISK["assess_deployment_risk()"]
    end

    subgraph Watch["strata-watch (Confined Oneshot, 0 B Idle RAM)"]
        TICK["strata-watch tick"]
        MG["strata-watch maintenance-gate (exit 0 / 75)"]
        CLI["strata-watch decisions | decide"]
    end

    subgraph Runtime["Systemd Cgroup v2 & State Artifacts"]
        SLICE["strata-background.slice (CPUWeight/IOWeight/MemoryHigh)"]
        USER["user.slice (MemoryLow interactive floor)"]
        AUDIT["/run/strata/runtime-audit.json"]
        QUEUE["/run/strata/decision-queue.json"]
    end

    subgraph Desktop["strata-desktop (GPUI Control Center)"]
        INTEL["Intelligence Workspace (Decision Queue, Posture, Orchestration)"]
        LIFE["Lifecycle Workspace (Deployment Risk Panel)"]
        DOC["Diagnostics / Doctor"]
        POLKIT["Polkit + strata-priv-helper (Rollback / GC / Prune)"]
    end

    M & PROC & EDAC & PSI & BH & SH --> TICK
    TICK --> DEP & ZT & DEC
    ZT --> AUDIT
    DEC --> QUEUE
    M & PSI --> MG --> GATE
    MG -- "ExecCondition= (exit 75 skips cleanly)" --> SLICE
    SLICE --- USER
    AUDIT & QUEUE --> INTEL & DOC
    M --> RISK --> LIFE
    INTEL -- "Human Approval Routes Here" --> POLKIT
    CLI --> QUEUE
```

---

## 4. Detailed Subsystem Implementations

### 4.1 Unified Cross-Subsystem Decision Engine & Human-Approval Queue
- **Core module:** [`crates/strata-core/src/autonomy.rs`](../crates/strata-core/src/autonomy.rs) (`DecisionQueue`, `DecisionProposal`, `ProposalStatus`, `ProposalActionKind`, `RiskTier`, `synthesize_cross_subsystem_decisions`).
- **State file:** `/run/strata/decision-queue.json` (written atomically via temp-file rename; bounded to 64 proposals).
- **Correlated synthesis rules:**
  1. **Rollback Intelligence (`rollback-degraded-generation`):** Correlates consecutive failed boot attestations in `/var/log/strata-boot-health.jsonl` (`count_recent_degraded_boots`), quarantined services in `self-heal-state.json`, active failed unit counts, and previous NixOS generations under `/nix/var/nix/profiles`. Emits a human-approval proposal when confidence reaches `>= 55%`.
  2. **Proactive Storage Reclamation (`gc-nix-store-forecast`, `prune-persist-snapshots-forecast`):** Converts critical/warn capacity exhaustion forecasts into actionable GC or snapshot-prune proposals.
  3. **Zero-Trust Runtime Process Anomalies (`proc-anomaly-<rule>-<pid>`):** Escalates fileless/tmp-executed/untrusted-root processes with PID inspection commands.
  4. **Hardware EDAC RAM Errors (`hardware-edac-memory-errors`):** Escalates any uncorrected ECC/EDAC error (`ue_count > 0`, Critical) or sustained corrected errors (`ce_count >= 10`, High).
  5. **Security Posture Hardening (`security-posture-hardening`):** Surfaces prioritized recommendations when continuous security posture falls below `75/100`.
  6. **Quarantined Unit Reset (`reset-quarantine-...`):** Guides operator inspection for units that exhausted their hourly circuit-breaker retry budget.
- **Human-Override Invariant:** `DecisionQueue::upsert` preserves human `Dismissed`, `Deferred`, and `Executed` statuses across future `strata-watch tick` invocations while silently refreshing underlying evidence — eliminating alert fatigue without suppressing audit history.

### 4.2 Dependency-Aware Multi-Stage Recovery & Post-Recovery Verification
- **Directed dependency graph (`SERVICE_DEPENDENCIES`):** Orders failed upstream services before leaf dependents (`NetworkManager.service` → `systemd-resolved.service` → `tailscaled.service` / `chronyd.service` / `cups.service`) using cycle-safe depth-bounded topological traversal (`plan_dependency_aware_recovery`).
- **Allowlist & Circuit-Breaker Preservation:** Every planned stage passes through Round 2's strict `ALLOWLISTED_HEAL_UNITS`, cooldown window, and 1-hour quarantine cap — never bypassing safety bounds.
- **Post-Recovery Verification:** After `systemctl restart <unit>`, `strata-watch` verifies `systemctl is-active <unit>` equals `"active"` and emits structured `unit_recovery_verified` (`Warn`) or `unit_recovery_unverified` (`Critical`) events to `/var/log/strata-events.jsonl`.

### 4.3 Autonomous Cgroup v2 Resource Orchestration & Predictive Maintenance Gate
- **NixOS module:** [`modules/orchestration.nix`](../modules/orchestration.nix) (enabled by default, cleanly removable when `strata.orchestration.enable = false`).
- **Slice topology:**
  - `strata-background.slice`: `CPUAccounting=true`, `IOAccounting=true`, `MemoryAccounting=true`, `CPUWeight` (default `25`), `IOWeight` (default `25`), `MemoryHigh` (default `40%`), `ManagedOOMPreference="kill"`.
  - `user.slice`: `MemoryAccounting=true`, `CPUWeight=150`, `IOWeight=150`, `MemoryLow` (default `20%`) for best-effort interactive session memory protection.
  - Background maintenance units placed inside `strata-background.slice`: `strata-btrfs-balance.service`, `fstrim.service`, `strata-persist-snapshot.service`, `strata-shader-cache-prune.service`.
- **Predictive Maintenance Gate (`strata-watch maintenance-gate`):**
  - Wired via `ExecCondition = "${watchBin} maintenance-gate"` on `strata-btrfs-balance.service` and `fstrim.service`.
  - Evaluates AC power state (`deferMaintenanceOnBattery`), Kernel PSI 10s stalls (`cpu_some`, `io_some`, `memory_some` vs `deferMaintenancePsiLimit`), thermal headroom (`thermalGuardC - 5°C`), and 1-minute load average (`>= 3.50`).
  - Exits `0` when allowed or `75` (`EX_TEMPFAIL`) when deferred. Because systemd treats `ExecCondition=` exit codes `1..=254` as a clean condition skip, deferred maintenance jobs **never enter `failed` state** and trigger zero false alerts.

### 4.4 Zero-Trust Runtime Process/Capability, Hardware EDAC & DNS-Privacy Posture Auditor
- **Pure-Rust `/proc` scanner (`scan_proc_zero_trust`):** Zero subprocesses, zero `unsafe` FFI. Evaluates every userland `/proc/<pid>` against three high-signal rules:
  - `proc_deleted_exe` (Critical): Non-`/nix/store` executable running from a deleted binary (`(deleted)`), indicating fileless/in-memory execution.
  - `proc_untrusted_tmp_exec` (Critical): Execution from writable ephemeral directories (`/tmp/`, `/dev/shm/`, `/var/tmp/`).
  - `proc_untrusted_root_caps` (Warn): `euid == 0` process outside `/nix/store`, `/run/current-system`, or `/run/wrappers` holding non-zero `CapEff` without `NoNewPrivs=1`.
- **Hardware EDAC Memory Telemetry (`read_edac_memory_errors_in`):** Reads `/sys/devices/system/edac/mc/mc*/{ce_count,ue_count}` directly from sysfs.
- **DNS & Time Privacy Assessment (`assess_dns_privacy`):** Scores declarative `network.dns`, `dnsOverTls`, `dnssec`, and `nts` settings (`0..100`).
- **Continuous Security Posture (`assess_security_posture`):** Combines host firewall, hardening tier, AppArmor, `auditd`, SSH password/key configuration, DNS privacy, SHA-256 integrity findings, and live `/proc` findings into a `0..100` score + prioritized remediation list written to `/run/strata/runtime-audit.json`.

### 4.5 System Lifecycle Deployment Risk Assessment
- **Risk scorer (`assess_deployment_risk`):** Evaluates pending canonical manifest diff keys (`storage.{disk,encryption,tpm2Unlock}`, `hardware.{kernel,gpu,prime}`, `security.{firewall,ssh,hardening,apparmor}`, `profile`, `desktop.enable`, `persistence.*`, `network.*`, `extraPackages`).
- **GPUI integration:** Surfaced directly in the **Lifecycle** workspace (`page_lifecycle.rs`) with a color-coded risk badge (`LOW` / `MODERATE` / `HIGH` / `CRITICAL`), per-change weighted breakdown, and a one-click **"Enable Recommended `--boot` Mode"** button when high-blast-radius changes are detected.

---

## 5. Declarative Schema v2 Options & Defaults

| Option Path | Type / Bounds | Default | Purpose |
|---|---|---|---|
| `strata.security.runtimeAudit` | `bool` | `true` | Enable pure-Rust `/proc` zero-trust, EDAC, and DNS-privacy auditing in `strata-watch`. |
| `strata.orchestration.enable` | `bool` | `true` | Enable cgroup v2 slices (`strata-background.slice`, `user.slice`) and `ExecCondition` maintenance gating. |
| `strata.orchestration.backgroundCpuWeight` | `int` (`10..=100`) | `25` | `CPUWeight` for `strata-background.slice`. |
| `strata.orchestration.backgroundIoWeight` | `int` (`10..=100`) | `25` | `IOWeight` for `strata-background.slice`. |
| `strata.orchestration.backgroundMemoryHighPct` | `int` (`15..=80`) | `40` | `MemoryHigh` throttle percentage for `strata-background.slice`. |
| `strata.orchestration.interactiveMemoryLowPct` | `int` (`5..=50`) | `20` | Best-effort `MemoryLow` protection for interactive `user.slice`. |
| `strata.orchestration.deferMaintenanceOnBattery` | `bool` | `true` | Defer heavy maintenance when AC power is offline. |
| `strata.orchestration.deferMaintenancePsiLimit` | `int` (`5..=60`) | `15` | 10-second PSI stall % ceiling above which maintenance defers cleanly. |

All options are exported into `/etc/strata/activated-manifest.json` (`modules/app.nix`), whitelisted in `modules/contract.nix`, seeded in `manifest.example.json`, validated in `crates/strata-core/src/schema.rs`, and roundtrip-editable via `crates/strata-core/src/state.rs` and the GPUI Intelligence workspace.

---

## 6. Security & Threat Model

- **Strict Privilege Separation Preserved:** High-impact proposals (NixOS generation rollback, Nix store GC, Btrfs snapshot pruning) are **never auto-executed** by `strata-watch`. In `strata-desktop`, clicking the primary action navigates to the corresponding Lifecycle/Snapshots/Security workspace so execution always crosses the audited Polkit + `strata-priv-helper` boundary.
- **Zero-GUI & Zero-GTK Isolation Verified via `ldd`:**
  - `strata-priv-helper`: **0 GUI/GTK/GLib libraries** (glibc only).
  - `strata-watch`: **0 GUI/GTK/GLib libraries** (glibc only).
  - `strata-desktop`: **0 GTK/GLib libraries**.
- **Zero New External Dependencies:** `Cargo.lock` has **0 external crates added** across Rounds 2 and 3; `flake.nix` has **0 new flake inputs**; Zero-IFD evaluation is strictly preserved.
- **Least-Privilege Confined Services:** `strata-watch.service` remains a `Type=oneshot` unit (`MemoryMax=64M`, `CPUQuota=10%`, `ProtectHome=true`, `ProtectKernelTunables=true`, `ProtectKernelModules=true`, `ProtectControlGroups=true`, `PrivateTmp=true`, `LockPersonality=true`).

---

## 7. Verified Test, Build, Multi-Arch & QEMU/KVM Results

Every verification step below was executed directly after final edits:

| Verification Suite | Command / Target | Result |
|---|---|---|
| Rust Lint (`clippy`) | `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** (0 warnings across all 4 crates) |
| Rust Unit & Integration Tests | `cargo test --workspace` | **PASS — 91 passed, 0 failed** (`54` `strata-core`, `32` `strata-desktop`, `4` `strata-priv-helper`, `1` `strata-watch`) |
| NixOS Architectural Checks (`x86_64-linux`) | All **11** `checks.x86_64-linux.*` (`stateless`, `storage`, `performance`, `network`, `security`, `desktop`, `design-system`, `intelligence`, `orchestration`, `matrix`, `app`) | **PASS (11/11)** |
| `aarch64-linux` Flake Evaluations | `checks.aarch64-linux.orchestration`, `packages.aarch64-linux.strata-watch`, `nixosConfigurations.strata-arm64` | **PASS (3/3)** |
| QEMU/KVM Live VM Integration & Failure-Injection Test | `nix build .#vm-test-stateless --no-link -L` (Steps 1–11) | **PASS in 22.26 s** — verified ephemeral root wipe, `/persist` survival, `strata-background.slice` (`CPUWeight=25`), `Slice=` isolation on `strata-btrfs-balance` & `strata-persist-snapshot`, `maintenance-gate` clean `EX_TEMPFAIL (75)` deferral under post-boot load, live `/run/strata/runtime-audit.json`, and failure-injection (`2 degraded boots` + `quarantined chronyd.service` → rollback proposal synthesized → `strata-watch decide --action defer` → preserved across subsequent ticks, 0 failed units) |
| Live Wayland GPUI Smoke Test | `STRATA_AUTO_CLOSE_MS=500 strata-desktop` | **PASS** (`exit 0`) |

---

## 8. Before-and-After Performance & Resource Impact Report

Measured with `hyperfine` (3 warmups, 25 runs) on the release Nix store binaries:

| Metric | Pre-Round-3 Baseline (Post-Round-2) | Post-Round-3 | Delta |
|---|---:|---:|---:|
| `STRATA_SELF_TEST=1 strata-desktop` wall time | `14.6 ± 0.4 ms` | `14.6 ± 0.4 ms` | **`+0.0 ms`** |
| `STRATA_SELF_TEST=1 strata-desktop` peak RSS | `10.7 ± 0.1 MiB` | `10.8 ± 0.1 MiB` | **`+0.1 MiB`** |
| `strata-watch self-test` wall time (now includes live `/proc` scan + EDAC + posture + decision queue + `decide` + `maintenance-gate`) | `23.8 ± 4.6 ms` | `34.1 ± 3.2 ms` | `+10.3 ms` |
| `strata-watch self-test` peak RSS | `8.8 ± 0.1 MiB` | `8.9 ± 0.1 MiB` | **`+0.1 MiB`** |
| `strata-watch maintenance-gate` wall time / RSS | N/A | **`1.6 ± 0.5 ms`** / **`4.0 ± 0.0 MiB`** | New (`ExecCondition=`) |
| `strata-watch` idle background RAM (between timer ticks) | `0 B` | `0 B` | **`0 B`** |
| `strata-priv-helper` release binary size | `1,518,216 B` (1.45 MiB) | `1,527,536 B` (1.46 MiB) | `+9.3 KiB (+0.6%)` |
| `strata-watch` release binary size | `1,360,688 B` (1.30 MiB) | `1,610,760 B` (1.54 MiB) | `+250 KiB (+18.4%)` |
| `.strata-desktop-wrapped` release binary size | `30,741,048 B` (29.32 MiB) | `30,989,248 B` (29.55 MiB) | `+248 KiB (+0.8%)` |
| External crates added (`Cargo.lock`) | `0` | `0` | **`0`** |
| Flake inputs added (`flake.nix`) | `0` | `0` | **`0`** |

---

## 9. Hardware Validation Gaps & Deferred Future Work

### Hardware-Dependent Validation Gaps (Not Testable Inside QEMU/KVM)
- **Physical ECC/EDAC Memory Controllers:** The QEMU guest lacks physical ECC DIMMs; EDAC sysfs parsing (`read_edac_memory_errors_in`) is verified via synthetic sysfs unit tests (`autonomy::tests::test_zero_trust_process_edac_dns_privacy_and_posture`), while real server/workstation ECC DIMMs should be validated on physical hardware.
- **Physical Battery Discharge & Thermal Headroom Gate:** Battery deferral (`ac_online == Some(false)`) and thermal-ceiling deferral (`peak_temp_c >= thermalGuardC - 5°C`) are verified via unit tests; real laptop AC/battery transitions and thermal zones require bare-metal laptop testing.
- **Real `aarch64-linux` Boot:** Full `aarch64-linux` NixOS configuration, `orchestration` check, and `strata-watch` derivation evaluation passed cleanly on the `x86_64-linux` host, but native `aarch64` binary execution/boot requires an ARM64 builder or hardware target.

### Deferred Future Roadmap
1. **Hardware-Backed TPM2 + Signed UKI (Lanzaboote) Attestation:** Bind boot-health attestations and `/persist/secrets` unlock policy to signed Unified Kernel Images.
2. **Opt-In NVMe SMART Self-Test Orchestration:** Schedule non-destructive short/extended NVMe self-tests gated by `strata-watch maintenance-gate` once physical NVMe validation hardware is in CI.
3. **Polkit Action for System-Wide Decision Queue Persistence:** Optionally add a dedicated `strata-priv-helper decide` subcommand if non-root desktop operators need one-click system-wide dismissal without `sudo strata-watch decide`.
