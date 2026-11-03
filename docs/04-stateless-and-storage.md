# Phase 4: Stateless Architecture, Selective Persistence & Storage Topology

## 1. Ephemeral Root & Stateless Separation Model

StrataOS treats the root filesystem (`/`) as a **disposable, volatile execution projection** backed by an in-memory `tmpfs` (`mode=0755`, default `size=25%`). Every reboot wipes `/` and `/tmp` completely, eliminating configuration rot, orphaned temporary files, and undeclared state drift.

All state is partitioned into six strictly separated domains:

| Domain | Mountpoint / Backing Path | Lifecycle | Management Mechanism |
| :--- | :--- | :--- | :--- |
| **1. Immutable OS Store** | `/nix` (Btrfs subvolume `/nix`) | Persistent, content-addressed, garbage-collected | Nix daemon + `strata clean` (`auto-optimise-store = true`) |
| **2. Ephemeral Root & Runtime** | `/` (`tmpfs`), `/tmp` (`tmpfs`), `/run` (`tmpfs`) | Wiped on every reboot | `fileSystems."/"` + `boot.tmp.useTmpfs = true` ([`modules/storage.nix`](../modules/storage.nix)) |
| **3. Machine-Level Persistent State** | `/persist/etc/...`, `/persist/var/...` | Persistent across reboots; snapshotted daily | Synthesized `systemd.mounts` + `boot.initrd.systemd.mounts` ([`modules/stateless.nix`](../modules/stateless.nix)) |
| **4. Cryptographic & User Secrets** | `/persist/secrets` (`0750 root:wheel`), `<user>.passwd` (`0600`) | Persistent, isolated from `manifest.json` | `systemd.tmpfiles` + `strata passwd` + `strata-install` |
| **5. User Personal Data & Configs** | `/persist/homes/<user>/...` $\rightarrow$ `/home/<user>/...` | Persistent per-user bind mounts | Multi-user `strata.persistence.user.{directories,files}` + `strata persist` |
| **6. Bounded GPU Shader Caches** | `/persist/homes/<user>/.cache/{mesa_shader_cache,nvidia,dxvk,vkd3d}` | Persistent with automated LRU quota eviction | `strata-shader-cache-prune.timer` ([`modules/cache.nix`](../modules/cache.nix)) |

---

## 2. Declarative Disko Partition & Btrfs Subvolume Topology

```mermaid
flowchart LR
    subgraph Disk["Whole Block Device (/dev/nvme0n1 or /dev/vda — GPT)"]
        ESP["Partition 1: ESP (1 GiB)\nvfat mounted at /boot\n(umask=0077, systemd-boot)"]
        RootPart["Partition 2: root (100%)\nOptional LUKS2 Container (cryptstrata)\nArgon2id + allowDiscards=true"]
    end

    subgraph Btrfs["Btrfs Pool (label = strata, compress=zstd:1, noatime)"]
        SubNix["Subvolume: /nix\nMounted at /nix (neededForBoot)"]
        SubPersist["Subvolume: /persist\nMounted at /persist (neededForBoot)"]
        SubSnaps["Subvolume: /persist/.snapshots\nMounted at /persist/.snapshots (0750)"]
    end

    subgraph Volatile["In-Memory Volatile Mounts"]
        TmpfsRoot["/ (tmpfs, mode=0755, size=25%)"]
        TmpfsTmp["/tmp (tmpfs, size=25%)"]
        Zram["zram0 Swap (zstd, 100% RAM up to 8 GiB)"]
    end

    RootPart --> Btrfs
    SubPersist -.->|"systemd.mounts bind projection"| TmpfsRoot
```

### 2.1 Why Dedicated Subvolumes for `/nix`, `/persist`, and `/persist/.snapshots`?
1. **Zero-Cost Snapshot Isolation**: Because `/nix` and `/persist/.snapshots` are separate Btrfs subvolumes from `/persist`, taking a read-only Btrfs snapshot of `/persist` (`btrfs subvolume snapshot -r /persist /persist/.snapshots/auto-...`) is instantaneous ($O(1)$ metadata copy-on-write) and **never duplicates the multi-gigabyte `/nix/store` or recursive snapshots**.
2. **Single-Pool Scrubbing**: [`modules/storage.nix`](../modules/storage.nix) configures `services.btrfs.autoScrub.fileSystems = [ "/persist" ]` at `IOSchedulingClass = "idle"` and `Nice = 19`, avoiding redundant multi-mount scrubs on the same underlying Btrfs pool.

---

## 3. Selective Persistence Presets (`strata.persistence.preset`)

[`modules/stateless.nix`](../modules/stateless.nix) provides three curated persistence presets:

- **`minimal`**: Core system identity (`/etc/machine-id`, `/etc/nixos`, `/etc/strata`, `/var/log`, `/var/lib/nixos`, `/var/lib/NetworkManager`, `/var/lib/bluetooth`, `/var/lib/plasmalogin`) + core user directories (`Desktop`, `Documents`, `Downloads`, `Music`, `Pictures`, `Videos`, `Projects`, `.config`, `.local/share`, `.ssh`, `.gnupg`, shell RC/history files, and GPU shader caches).
- **`workstation`** *(Default)*: Everything in `minimal` plus `/var/lib/flatpak` and `/var/lib/fwupd`.
- **`developer`**: Everything in `workstation` plus `/var/lib/containers`, `/var/lib/docker`, and `/var/lib/libvirt`.

### 3.1 Managing Persistent Paths Post-Install
Users never need to edit Nix files to persist a new directory or file:
```bash
# Audit $HOME for any top-level directories that are not currently persisted
strata audit

# Persist ~/Workspace across reboots
strata persist add --user Workspace

# Persist a system-wide directory /srv/postgres across reboots
strata persist add --system /srv/postgres

# Apply changes
strata rebuild
```
