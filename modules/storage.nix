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
    assertions = [
      {
        assertion = !cfg.storage.tpm2Unlock || cfg.storage.encryption;
        message = "strata.storage.tpm2Unlock requires strata.storage.encryption = true.";
      }
    ];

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
    # NixOS 26.11 instantiates `btrfs-scrub@.service` (which already configures
    # Nice = 19, IOSchedulingClass = "idle", and CPUSchedulingPolicy = "idle").
    services.btrfs.autoScrub = {
      enable = true;
      interval = "monthly";
      fileSystems = [ "/persist" ];
    };

    # ── Predictive S.M.A.R.T. Disk Health & TPM 2.0 Unlock ──────────────────
    services.smartd.enable = cfg.storage.smartd;
    systemd.services.smartd = lib.mkIf cfg.storage.smartd {
      unitConfig.ConditionVirtualization = false;
    };

    security.tpm2 = lib.mkIf cfg.storage.tpm2Unlock {
      enable = true;
      pkcs11.enable = true;
      tctiEnvironment.enable = true;
    };
    boot.initrd.systemd.tpm2.enable = lib.mkIf cfg.storage.tpm2Unlock true;

    environment.systemPackages =
      [ pkgs.btrfs-progs ]
      ++ lib.optional cfg.storage.smartd pkgs.smartmontools
      ++ lib.optional cfg.storage.tpm2Unlock pkgs.tpm2-tools;
  };
}
