# Phase 5: Security by Design, Transactional Reliability & Recovery

## 1. Security Architecture (`modules/security.nix`)

StrataOS enforces least-privilege defaults and defense-in-depth across kernel sysctls, user authentication, network filtering, and secret storage.

### 1.1 Tiered Kernel & Network Hardening (`strata.security.hardening`)

| Sysctl / Policy | `relaxed` | `standard` *(Default)* | `strict` | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `kernel.kptr_restrict` | `1` | `2` | `2` | Hide kernel symbol addresses from unprivileged processes |
| `kernel.dmesg_restrict` | `0` | `1` | `1` | Restrict kernel ring buffer (`dmesg`) to root/privileged users |
| `kernel.yama.ptrace_scope` | `1` | `1` | `2` | Restrict `ptrace` debugging (`1` = parent/child only; `2` = `CAP_SYS_PTRACE` only) |
| `kernel.unprivileged_bpf_disabled` | `0` | `0` | `1` | Disable unprivileged eBPF syscall creation in strict mode |
| `net.core.bpf_jit_harden` | `1` | `1` | `2` | Harden eBPF JIT compiler against constant blinding attacks |
| `net.ipv4.conf.*.rp_filter` | `1` | `1` | `1` | Strict Reverse Path Filtering (RFC 3704 anti-spoofing) |
| `net.ipv4.tcp_syncookies` | `1` | `1` | `1` | SYN flood mitigation |
| `net.ipv4/6.conf.*.accept_redirects` | `0` | `0` | `0` | Reject ICMP routing redirects |
| `fs.protected_{hardlinks,symlinks}` | `1` | `1` | `1` | Prevent TOCTOU symlink/hardlink privilege escalation in world-writable directories |
| `fs.protected_{fifos,regular}` | `2` | `2` | `2` | Block O_CREAT spoofing in sticky directories (`/tmp`) |

### 1.2 Secret Isolation & Immutable User Accounts
- **Immutable Users (`users.mutableUsers = false`)**: Local user accounts cannot drift from `manifest.json`. The `root` account password hash is locked (`"!"`), and `security.sudo.execWheelOnly = true` restricts `sudo` execution strictly to `@wheel`.
- **Zero Secrets in `manifest.json`**: User password hashes (`yescrypt`) are stored exclusively at `/persist/secrets/<user>.passwd` with mode `0600` (`root:root`). `strata-install` strips any transient preseed `password`/`passwordHash` keys before writing `/persist/etc/nixos/manifest.json` (`0644`), and `strata doctor` audits `/persist/secrets/*.passwd` permissions on every run.
- **Bootloader Hardening**: `systemd-boot` is configured with `editor = false` to prevent kernel command-line tampering (`init=/bin/sh`) at the boot menu.

### 1.3 OpenSSH Hardening & Lockout Prevention
When `strata.security.ssh.enable = true`:
- `PermitRootLogin = "no"`, `PermitEmptyPasswords = "no"`, `KbdInteractiveAuthentication = false`, `X11Forwarding = false`.
- Host keys are persisted at `/persist/etc/ssh/ssh_host_ed25519_key`.
- `services.fail2ban` is automatically enabled (`maxretry = 5`, `bantime = "1h"`).
- **Eval-Time & CLI Lockout Guard**: Both [`modules/security.nix`](../modules/security.nix) and [`crates/strata-cli/src/schema.rs`](../crates/strata-cli/src/schema.rs) reject any configuration where `passwordAuthentication = false` and `authorizedKeys = []`.

---

## 2. Transactional Reliability & Recovery Architecture

```mermaid
sequenceDiagram
    participant User
    participant Strata as strata CLI (Rust)
    participant Lock as /run/lock/strata.lock
    participant Manifest as manifest.json
    participant Nix as Nix / switch-to-configuration
    participant Btrfs as /persist/.snapshots

    User->>Strata: strata rebuild --ask
    Strata->>Lock: flock(LOCK_EX | LOCK_NB)
    Strata->>Manifest: Validate Schema v2 Contract
    Strata->>Nix: nix build .#nixosConfigurations.strata... --out-link /tmp/strata-build
    Strata->>Nix: nix store diff-closures /run/current-system /tmp/strata-build
    Strata->>User: Prompt confirmation [y/N]
    User->>Strata: y
    Strata->>Nix: nix-env --set + switch-to-configuration switch (Single Build!)
    Note over Btrfs: Daily strata-persist-snapshot.timer maintains 14 read-only Btrfs snapshots
```

### 2.1 Dual-Axis Recovery Model
1. **Axis 1 — Operating System Closure Rollback**:
   - At runtime: `strata rollback` (or `strata rollback --generation <N>`).
   - At boot time: Select any of the 10 pinned generations in the `systemd-boot` menu.
2. **Axis 2 — Persistent Data (`/persist`) Snapshot Recovery**:
   - Create an immediate read-only checkpoint: `strata snapshot create pre-upgrade`
   - List available Btrfs snapshots: `strata snapshot list`
   - Restore a corrupted config or directory from a snapshot using CoW reflinks:
     ```bash
     strata snapshot restore auto-20261104T000000Z --path homes/alice/.config
     ```
