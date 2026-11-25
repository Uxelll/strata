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

### 1.2 Hardening Controls, Secret Isolation & Immutable Users
- **Immutable Users (`users.mutableUsers = false`)**: Local user accounts cannot drift from `manifest.json`. The `root` account password hash is locked (`"!"`), and `security.sudo.execWheelOnly = true` restricts `sudo` execution strictly to `@wheel`.
- **MAC, Peripheral & Kernel Controls (`modules/security.nix`)**: Supports AppArmor mandatory access control (`security.apparmor`, defaulted on in `strict`), USBGuard (`security.usbGuard`), FIDO2/PC/SC hardware security keys (`security.fido2`), declarative inbound firewall TCP/UDP ports & ranges (`security.allowedTcpPorts`, `security.allowedUdpPorts`), and strict-tier kernel module blacklisting + slab/allocator hardening (`slab_nomerge`, `init_on_alloc=1`, `init_on_free=1`, `page_alloc.shuffle=1`).
- **Encrypted DNS & Mesh Networking (`modules/network.nix`)**: Configures `systemd-resolved` DNS-over-TLS (`off`/`opportunistic`/`strict`) and DNSSEC validation, Wi-Fi MAC randomization, Avahi mDNS LAN discovery, and Tailscale VPN (`services.tailscale`).
- **Zero Secrets in `manifest.json`**: User password hashes (`yescrypt`) are stored exclusively at `/persist/secrets/<user>.passwd` with mode `0600` (`root:root`), created atomically with `0600` permissions. The `strata-desktop` installer strips any transient preseed `password`/`passwordHash`/`luksPassword` keys before writing `/persist/etc/nixos/manifest.json` (`0644`), and the Diagnostics workspace audits `/persist/secrets/*.passwd` permissions on every run.
- **Scoped PolicyKit Privilege Escalation**: `modules/security.nix` enables setuid `security.wrappers.pkexec`, and the standalone zero-GUI `strata-priv-helper` binary strictly scopes root-escalated operations (`write-manifest`, `write-secret`, `mkdir`, `chmod`, `backup-flake-lock`, `activate-closure`, `rebuild`, `rollback`, `clean-generations`, `update-flake`, `snapshot-create`, `snapshot-prune`, `snapshot-restore`, `exec-install`, `exec-repair` via stdin pipe without `/tmp` secret plan files) to canonical StrataOS paths with schema/format validation, symlink rejection (`O_NOFOLLOW`), and forbidden setuid/setgid/sticky bits.
- **Bootloader Hardening**: `systemd-boot` is configured with `editor = false` to prevent kernel command-line tampering (`init=/bin/sh`) at the boot menu.

### 1.3 OpenSSH Hardening & Lockout Prevention
When `strata.security.ssh.enable = true`:
- `PermitRootLogin = "no"`, `PermitEmptyPasswords = "no"`, `KbdInteractiveAuthentication = false`, `X11Forwarding = false`, listening on `strata.security.ssh.port` (default `22`).
- Host keys are persisted at `/persist/etc/ssh/ssh_host_ed25519_key`.
- `services.fail2ban` is automatically enabled (`maxretry = 5`, `bantime = "1h"`).
- **Eval-Time & Desktop Lockout Guard**: Both [`modules/security.nix`](../modules/security.nix) and [`crates/strata-core/src/schema.rs`](../crates/strata-core/src/schema.rs) (as well as [`pages_env.rs`](../crates/strata-desktop/src/ui/pages_env.rs) counting primary and `extraUsers` SSH keys) reject or warn on any configuration where `passwordAuthentication = false` and `authorizedKeys = []`.

---

## 2. Transactional Reliability & Recovery Architecture

```mermaid
sequenceDiagram
    participant User
    participant Strata as strata-desktop (GTK 4 / Rust)
    participant Lock as /run/lock/strata.lock
    participant Manifest as manifest.json
    participant Nix as Nix / switch-to-configuration
    participant Btrfs as /persist/.snapshots

    User->>Strata: Click "Build & Preview Closure"
    Strata->>Lock: flock(LOCK_EX | LOCK_NB)
    Strata->>Manifest: Validate Schema v2 Contract
    Strata->>Nix: nix build .#nixosConfigurations.strata... --out-link <private-runtime-link>
    Strata->>Nix: nix store diff-closures /run/current-system <candidate>
    Strata->>User: Display scrollable closure diff confirmation modal
    User->>Strata: Click "Activate Generation"
    Strata->>Nix: nix-env --set + switch-to-configuration switch (Single Build!)
    Note over Btrfs: Daily strata-persist-snapshot.timer maintains 14 read-only Btrfs snapshots
```

### 2.1 Dual-Axis Recovery Model
1. **Axis 1 — Operating System Closure Rollback**:
   - At runtime: Open **System Lifecycle** in `strata-desktop` and select **Roll Back to Previous Generation** (or choose a specific generation from the Generations list).
   - At boot time: Select any of the 10 pinned generations in the `systemd-boot` menu.
2. **Axis 2 — Persistent Data (`/persist`) Snapshot Recovery**:
   - Open the **Btrfs Snapshots** workspace in `strata-desktop` to create labeled read-only checkpoints (e.g. `pre-upgrade`), browse existing snapshots in `/persist/.snapshots`, prune old snapshots, or restore a relative path (e.g. `homes/alice/.config`) using copy-on-write reflinks.
