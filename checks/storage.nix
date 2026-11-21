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
      storage.luksKeyFile = "/tmp/strata-luks.key";
      storage.zramMaxGiB = 12;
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
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-storage" { } ''
  echo "PASS: Storage layout (Disko GPT, LUKS2, Btrfs subvolumes, Zram, idle scrub/trim) verified." > "$out"
''
