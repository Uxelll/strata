# StrataOS Declarative Storage Architecture: Ephemeral Root, Disko GPT, LUKS2, and Btrfs Subvolumes.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;

  btrfsContent = {
    type = "btrfs";
    extraArgs = [ "-f" "-L" "strata" ];
    subvolumes = {
      "/nix" = {
        mountpoint = "/nix";
        mountOptions = [ "compress=zstd:1" "noatime" ];
      };
      "/persist" = {
        mountpoint = "/persist";
        mountOptions = [ "compress=zstd:1" "noatime" ];
      };
      "/persist/.snapshots" = {
        mountpoint = "/persist/.snapshots";
        mountOptions = [ "compress=zstd:1" "noatime" ];
      };
    };
  };
in
{
  config = {
    # ── Ephemeral Root & Early Boot Mounts ──────────────────────────────────
    fileSystems."/" = {
      device = "none";
      fsType = "tmpfs";
      options = [
        "defaults"
        "size=${cfg.storage.tmpfsRootSize}"
        "mode=755"
      ];
      neededForBoot = true;
    };

    fileSystems."/nix".neededForBoot = true;
    fileSystems."/persist".neededForBoot = true;

    # ── Declarative Disko Partition & Subvolume Layout ──────────────────────
    disko.devices.disk.main = {
      type = "disk";
      device = cfg.storage.disk;
      content = {
        type = "gpt";
        partitions = {
          ESP = {
            size = "1G";
            type = "EF00";
            content = {
              type = "filesystem";
              format = "vfat";
              mountpoint = "/boot";
              mountOptions = [ "umask=0077" ];
            };
          };
          root = {
            size = "100%";
            content =
              if cfg.storage.encryption then {
                type = "luks";
                name = "cryptstrata";
                settings = {
                  allowDiscards = true;
                };
                content = btrfsContent;
              } // lib.optionalAttrs (cfg.storage.luksKeyFile != null) {
                passwordFile = cfg.storage.luksKeyFile;
              }
              else btrfsContent;
          };
        };
      };
    };

    # ── Compressed Zram Swap ────────────────────────────────────────────────
    zramSwap = {
      enable = true;
      algorithm = "zstd";
      memoryPercent = cfg.storage.zramPercent;
      memoryMax = cfg.storage.zramMaxGiB * 1024 * 1024 * 1024;
    };

    # ── Background Storage Maintenance (Idle I/O Priority) ──────────────────
    services.fstrim = {
      enable = true;
      interval = "weekly";
    };
    systemd.services.fstrim.serviceConfig = {
      IOSchedulingClass = "idle";
      Nice = 19;
    };

    # Scrub only `/persist` (since `/nix` and `/persist` share the same Btrfs pool).
    services.btrfs.autoScrub = {
      enable = true;
      interval = "monthly";
      fileSystems = [ "/persist" ];
    };
    systemd.services."btrfs-scrub--persist".serviceConfig = {
      IOSchedulingClass = "idle";
      Nice = 19;
    };

    systemd.tmpfiles.rules = [
      "d /persist/.snapshots 0750 root wheel -"
    ];

    environment.systemPackages = [ pkgs.btrfs-progs ];
  };
}
