# Storage Topology Verification Check: Disko GPT, LUKS2, Btrfs Subvolumes, Zram, and Scrub/Trim.
{ lib, strataLib, pkgs }:

let
  plainCfg = (strataLib.mkStrataSystem {
    strata = {
      storage.disk = "/dev/nvme0n1";
      storage.encryption = false;
    };
  }).config;

  luksCfg = (strataLib.mkStrataSystem {
    strata = {
      storage.disk = "/dev/nvme0n1";
      storage.encryption = true;
      storage.smartd = true;
      storage.tpm2Unlock = true;
      storage.luksKeyFile = "/tmp/strata-luks.key";
      storage.zramMaxGiB = 12;
      recovery = {
        enable = true;
        schedule = "hourly";
        retention = 24;
        minFreePercent = 15;
      };
    };
  }).config;

  recOffCfg = (strataLib.mkStrataSystem {
    strata = {
      storage.disk = "/dev/vda";
      storage.btrfsAutoBalance = false;
      recovery.enable = false;
      recovery.bootHealthCheck = false;
    };
  }).config;

  plainRootPart = plainCfg.disko.devices.disk.main.content.partitions.root.content;
  luksRootPart = luksCfg.disko.devices.disk.main.content.partitions.root.content;
  espPart = luksCfg.disko.devices.disk.main.content.partitions.ESP;

  assertions = [
    # 1. ESP partition is 1G vfat with umask=0077
    (espPart.size == "1G")
    (espPart.content.format == "vfat")
    (builtins.elem "umask=0077" espPart.content.mountOptions)

    # 2. Unencrypted root partition is directly btrfs with /nix, /persist, /persist/.snapshots
    (plainRootPart.type == "btrfs")
    (plainRootPart.subvolumes ? "/nix")
    (plainRootPart.subvolumes ? "/persist")
    (plainRootPart.subvolumes ? "/persist/.snapshots")
    (builtins.elem "compress=zstd:1" plainRootPart.subvolumes."/persist".mountOptions)

    # 3. Encrypted root partition is LUKS2 (`cryptstrata`) with allowDiscards and passwordFile
    (luksRootPart.type == "luks")
    (luksRootPart.name == "cryptstrata")
    (luksRootPart.settings.allowDiscards == true)
    (luksRootPart.passwordFile == "/tmp/strata-luks.key")
    (luksRootPart.content.type == "btrfs")

    # 4. Zram swap and idle I/O priority maintenance services
    (luksCfg.zramSwap.enable == true)
    (luksCfg.zramSwap.algorithm == "zstd")
    (luksCfg.zramSwap.memoryMax == 12 * 1024 * 1024 * 1024)
    (luksCfg.services.fstrim.enable == true)
    (luksCfg.systemd.services.fstrim.serviceConfig.IOSchedulingClass == "idle")
    (luksCfg.services.btrfs.autoScrub.fileSystems == [ "/persist" ])
    (!(luksCfg.systemd.services ? "btrfs-scrub--persist"))
    (luksCfg.systemd.services."btrfs-scrub@".serviceConfig.IOSchedulingClass == "idle")
    (luksCfg.systemd.services."btrfs-scrub@".serviceConfig.Nice == 19)
    (builtins.elem "btrfs-scrub@persist.timer" luksCfg.systemd.targets.timers.wants)

    # 5. Predictive S.M.A.R.T., TPM 2.0 initrd unlock & configurable Btrfs recovery policy
    (luksCfg.services.smartd.enable == true)
    (luksCfg.systemd.services.smartd.unitConfig.ConditionVirtualization == false)
    (builtins.elem pkgs.smartmontools luksCfg.environment.systemPackages)
    (luksCfg.security.tpm2.enable == true)
    (luksCfg.security.tpm2.pkcs11.enable == true)
    (luksCfg.boot.initrd.systemd.tpm2.enable == true)
    (builtins.elem "tss" luksCfg.users.users.user.extraGroups)
    (luksCfg.systemd.timers.strata-persist-snapshot.timerConfig.OnCalendar == "hourly")
    (lib.hasInfix "btrfs filesystem usage -b" luksCfg.systemd.services.strata-persist-snapshot.script)
    (lib.hasInfix "tail -n +25" luksCfg.systemd.services.strata-persist-snapshot.script)
    (lib.hasInfix "-lt 15" luksCfg.systemd.services.strata-persist-snapshot.script)
    (!(lib.hasInfix "subvolume delete \"$old_snap\" >/dev/null 2>&1 || true" luksCfg.systemd.services.strata-persist-snapshot.script))
    (!(recOffCfg.systemd.timers ? strata-persist-snapshot))
    (!(recOffCfg.systemd.services ? strata-persist-snapshot))

    # 6. Idle-priority filtered Btrfs balance & Boot Health Guard
    (luksCfg.systemd.timers.strata-btrfs-balance.timerConfig.OnCalendar == "weekly")
    (luksCfg.systemd.services.strata-btrfs-balance.serviceConfig.IOSchedulingClass == "idle")
    (lib.hasInfix "-dusage=50 -musage=30" luksCfg.systemd.services.strata-btrfs-balance.script)
    (!(recOffCfg.systemd.timers ? strata-btrfs-balance))
    (!(recOffCfg.systemd.services ? strata-btrfs-balance))
    (luksCfg.systemd.services ? strata-boot-health)
    (lib.hasInfix "/run/strata/boot-health.json" luksCfg.systemd.services.strata-boot-health.script)
    (lib.hasInfix "/var/log/strata-boot-health.jsonl" luksCfg.systemd.services.strata-boot-health.script)
    (!(recOffCfg.systemd.services ? strata-boot-health))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-storage" { } ''
  echo "PASS: Storage layout (Disko GPT, LUKS2, Btrfs subvolumes, Zram, idle scrub/trim) verified." > "$out"
''
