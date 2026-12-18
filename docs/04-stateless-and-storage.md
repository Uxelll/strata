# Phase 4: Stateless Architecture, Selective Persistence & Storage Topology

## 1. Ephemeral Root & Stateless Separation Model

StrataOS treats the root filesystem (`/`) as a **disposable, volatile execution projection** backed by an in-memory `tmpfs` (`mode=0755`, default `size=25%`). Every reboot wipes `/` and `/tmp` completely, eliminating configuration rot, orphaned temporary files, and undeclared state drift.

All state is partitioned into six strictly separated domains:

| Domain | Mountpoint / Backing Path | Lifecycle | Management Mechanism |
| :--- | :--- | :--- | :--- |
| **1. Immutable OS Store** | `/nix` (Btrfs subvolume `/nix`) | Persistent, content-addressed, garbage-collected | Nix daemon + `strata-desktop` System Lifecycle cleanup (`auto-optimise-store = true`) |
| **2. Ephemeral Root & Runtime** | `/` (`tmpfs`), `/tmp` (`tmpfs`), `/run` (`tmpfs`) | Wiped on every reboot | `fileSystems."/"` + `boot.tmp.useTmpfs = true` ([`modules/storage.nix`](../modules/storage.nix)) |
| **3. Machine-Level Persistent State** | `/persist/etc/...`, `/persist/var/...` | Persistent across reboots; snapshotted daily | Synthesized `systemd.mounts` + `boot.initrd.systemd.mounts` ([`modules/stateless.nix`](../modules/stateless.nix)) + `/etc/strata/persistence.json` |
| **4. Cryptographic & User Secrets** | `/persist/secrets` (`0700 root:root`), `<user>.passwd` (`0600`) | Persistent, isolated from `manifest.json` | `systemd.tmpfiles` + `strata-priv-helper` (Security & Installer) |
| **5. User Personal Data & Configs** | `/persist/homes/<user>/...` $\rightarrow$ `/home/<user>/...` | Persistent per-user bind mounts | Multi-user `strata.persistence.user.{directories,files}` + `strata-desktop` Persistence workspace |
| **6. GPU Shader Caches** | `/persist/homes/<user>/.cache/{mesa_shader_cache,nvidia,dxvk,vkd3d,vkd3d-proton}` | Persistent with driver limits for Mesa and NVIDIA. Run cleanup manually for all listed caches. | `sudo systemctl start strata-shader-cache-prune.service` ([`modules/cache.nix`](../modules/cache.nix)) |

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

- **`minimal`**: Core system identity (`/etc/machine-id`, `/etc/nixos`, `/var/log`, `/var/lib/nixos`, `/var/lib/NetworkManager`, `/var/lib/bluetooth`, `/var/lib/plasmalogin`) + core user directories (`Desktop`, `Documents`, `Downloads`, `Music`, `Pictures`, `Videos`, `Projects`, `.config`, `.local/share`, `.ssh`, `.gnupg`, shell RC/history files, and GPU shader caches). NixOS exports the resolved persistence ledger to `/etc/strata/persistence.json`.
- **`workstation`** *(Default)*: Everything in `minimal` plus `/var/lib/flatpak` and `/var/lib/fwupd` (plus `/var/lib/colord` when desktop/printing/scanning is active).
- **`developer`**: Everything in `workstation` plus `/var/lib/containers`, `/var/lib/docker`, and `/var/lib/libvirt` (`/var/lib/libvirt`, `/var/lib/tailscale`, `/var/lib/usbguard`, and `/var/lib/boltd` are also projected automatically whenever their corresponding subsystem features are enabled).
- **Storage Health & Unlock ([`modules/storage.nix`](../modules/storage.nix), [`modules/recovery.nix`](../modules/recovery.nix))**: Supports predictive `smartd` disk monitoring, optional initrd TPM 2.0 LUKS2 unlock (`storage.tpm2Unlock`), and configurable Btrfs snapshot scheduling (`hourly`/`daily`/`weekly`), retention (`1-90`), and `/persist` free-space watermark guards (`recovery.minFreePercent`).

### 3.1 Managing Persistent Paths Post-Install
Users never need to edit Nix files to persist a new directory or file:
1. Open **`strata-desktop`** and navigate to **Diagnostics** to audit `$HOME` for unpersisted top-level directories (or click **Auto-Remediate Safe Drift**).
2. Navigate to **Persistence** to switch presets (`minimal`, `workstation`, `developer`) or add/remove system paths (e.g. `/srv/postgres`) and user paths (e.g. `Workspace`).
3. Navigate to **System Lifecycle** and click **Rebuild & Switch** to activate the updated bind mounts atomically.
