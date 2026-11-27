# StrataOS Autonomous Cgroup v2 Resource Orchestration & Predictive Maintenance Gating.
#
# Protects interactive desktop/session latency by confining heavy background maintenance
# (Btrfs balance, snapshots, shader-cache pruning, fstrim) inside `strata-background.slice`
# with bounded CPU/IO weights and MemoryHigh throttling, while reserving best-effort MemoryLow
# for `user.slice` and gating heavy jobs with `strata-watch maintenance-gate` via ExecCondition.
{ config, lib, pkgs, strataDiskoPkg ? null, ... }:

let
  cfg = config.strata;
  orch = cfg.orchestration;
  strataPkgs = import ../nix/packages.nix {
    inherit pkgs;
    diskoPkg = strataDiskoPkg;
  };
  watchBin = "${strataPkgs.strata-watch}/bin/strata-watch";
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
        ExecCondition = "${watchBin} maintenance-gate";
      };
    };

    systemd.services.fstrim = {
      serviceConfig = {
        Slice = "strata-background.slice";
        ExecCondition = "${watchBin} maintenance-gate";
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
