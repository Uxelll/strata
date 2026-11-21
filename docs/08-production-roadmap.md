# Phase 8: Release Engineering, Maintenance Policies & Production Roadmap

## 1. Release Engineering & Reproducible Build Pipeline

```mermaid
flowchart LR
    Commit["Git Commit + Pinned flake.lock"]
    Lint["Stage 1: Static & Contract Gates\n(shellcheck + rustc -D warnings + design-audit.py)"]
    Unit["Stage 2: Rust & Nix Checks\n(9 Hermetic Derivations in checks/*.nix)"]
    VM["Stage 3: QEMU VM Integration\n(packages.x86_64-linux.vm-test-stateless)"]
    Closures["Stage 4: Profile Closure Builds\n(strata, strata-laptop, strata-gaming,\nstrata-workstation, strata-daylight, strata-server)"]
    Publish["Stage 5: Signed Binary Cache & ISO\n(Attic/Cachix Narinfo Signing + SLSA Provenance)"]

    Commit --> Lint --> Unit --> VM --> Closures --> Publish
```

### 1.1 Verification Commands for Release Engineers
Every release candidate must pass the full local verification pipeline prior to tagging:
```bash
# 1. Verify zero Import-From-Derivation across all flake outputs
nix flake show --no-write-lock-file

# 2. Build all 9 hermetic architectural & behavioral check derivations
just check

# 3. Run quantitative desktop self-test latency benchmarks
just bench
```

---

## 2. Release & Maintenance Policy

1. **Dual-Track Kernel Cadence (`strata.hardware.kernel`)**:
   - `latest` *(Default)*: Tracks the latest stable mainline Linux kernel (`pkgs.linuxPackages_latest`) for current-generation GPUs, Wi-Fi 7 interfaces, and `sched_ext` BPF scheduler enhancements.
   - `lts`: Tracks the latest Long-Term Support kernel (`pkgs.linuxPackages`) for enterprise workstations and servers.
2. **Lockfile Hygiene & Rollback Guarantee**:
   - Updating flake inputs via `strata-desktop` (**System Lifecycle → Update Flake Inputs**) automatically rotates up to 5 timestamped lockfile backups (`flake.lock.bak-<ts>`) and summarizes input revision diffs before any rebuild.
   - `systemd-boot` retains 10 bootable system generations (`configurationLimit = 10`), and **System Lifecycle → Prune Generations & GC** guarantees the currently booted generation is never garbage-collected.
3. **Persistent Data Safety**:
   - `strata-persist-snapshot.timer` creates daily read-only Btrfs snapshots in `/persist/.snapshots/auto-<timestamp>` and retains the newest 14 snapshots automatically.

---

## 3. Realistic Roadmap Toward Public Production Readiness

| Milestone | Target Horizon | Key Engineering Deliverables |
| :--- | :--- | :--- |
| **M1 — Foundation & Core OS (Completed)** | **v2.0 (Current)** | Clean-sheet Zero-IFD NixOS architecture (`2` flake inputs), native stateless synthesizer (`modules/stateless.nix`), 6 hardware-aware profiles, 7 WCAG 2.1 AA/AAA dual-polarity themes, native Rust GTK 4 desktop application (`strata-desktop`), and 9 automated check derivations. |
| **M2 — Secure Boot & TPM2 Auto-Unlock** | **v2.1 (Q2)** | Integrate `lanzaboote` UEFI Secure Boot signing with custom Platform Keys and `systemd-cryptenroll` TPM2 PCR 7+11 binding for seamless LUKS2 unlock with PIN fallback. |
| **M3 — Expanded Desktop Control Plane & Telemetry** | **v2.2 (Q3)** | Expand `strata-desktop` with live `sched_ext`/PSI telemetry visualizations, Flatpak app management, and guided hardware/PRIME troubleshooting wizards. |
| **M4 — Multi-Architecture & Binary Cache Federation** | **v2.3 (Q4)** | Expand `flake.nix` target matrix to `aarch64-linux` (Apple Silicon / Snapdragon X Elite laptops and ARM64 servers) and deploy geographically distributed signed binary caches (`x86-64-v3` optimized packages). |
| **M5 — Automated Hardware Certification Lab** | **v3.0 (Year 2)** | Continuous bare-metal runner fleet testing suspend-to-idle (`s2idle`), hybrid PRIME power states (`D3cold`), VRR frame-pacing, and LUKS2/Btrfs recovery across Intel, AMD, and NVIDIA reference laptops. |
