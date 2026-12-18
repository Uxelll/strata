# StrataOS Cgroup v2 resource limits.
#
# Protects interactive desktop/session latency by confining heavy background maintenance
# (Btrfs balance, snapshots, shader-cache pruning, fstrim) inside `strata-background.slice`
# with bounded CPU/IO weights and MemoryHigh throttling, while reserving best-effort MemoryLow
# for `user.slice`.
{ config, lib, ... }:

let
  cfg = config.strata;
  orch = cfg.orchestration;
in
{
  config = lib.mkIf orch.enable {
    systemd.slices.strata-background = {
      description = "StrataOS Isolated Background Maintenance Slice";
      sliceConfig = {
        CPUAccounting = true;
        IOAccounting = true;
        MemoryAccounting = true;
        CPUWeight = orch.backgroundCpuWeight;
        IOWeight = orch.backgroundIoWeight;
        MemoryHigh = "${toString orch.backgroundMemoryHighPct}%";
        ManagedOOMPreference = "kill";
      };
    };

    systemd.slices.user = {
      sliceConfig = {
        MemoryAccounting = true;
        CPUWeight = 150;
        IOWeight = 150;
        MemoryLow = "${toString orch.interactiveMemoryLowPct}%";
      };
    };

    systemd.services.strata-btrfs-balance = lib.mkIf cfg.storage.btrfsAutoBalance {
      serviceConfig = {
        Slice = "strata-background.slice";
      };
    };

    systemd.services.fstrim = {
      serviceConfig = {
        Slice = "strata-background.slice";
      };
    };

    systemd.services.strata-persist-snapshot = lib.mkIf cfg.recovery.enable {
      serviceConfig = {
        Slice = "strata-background.slice";
      };
    };

    systemd.services.strata-shader-cache-prune = {
      serviceConfig = {
        Slice = "strata-background.slice";
      };
    };
  };
}
