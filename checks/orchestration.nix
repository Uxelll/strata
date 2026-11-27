# Autonomous Cgroup v2 Orchestration, Predictive Maintenance Gating & Runtime Audit Check.
{ lib, strataLib, pkgs }:

let
  workstationCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "workstation";
      storage.disk = "/dev/nvme0n1";
      security.runtimeAudit = true;
      orchestration = {
        enable = true;
        backgroundCpuWeight = 20;
        backgroundIoWeight = 15;
        backgroundMemoryHighPct = 35;
        interactiveMemoryLowPct = 25;
        deferMaintenanceOnBattery = true;
        deferMaintenancePsiLimit = 12;
      };
    };
  }).config;

  disabledCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
      security.runtimeAudit = false;
      orchestration.enable = false;
    };
  }).config;

  assertions = [
    # 1. Options & activated manifest exposure
    (workstationCfg.strata.orchestration.enable == true)
    (workstationCfg.strata.security.runtimeAudit == true)
    (disabledCfg.strata.orchestration.enable == false)
    (disabledCfg.strata.security.runtimeAudit == false)
    (lib.hasInfix "\"orchestration\"" workstationCfg.environment.etc."strata/activated-manifest.json".text)
    (lib.hasInfix "\"runtimeAudit\":true" workstationCfg.environment.etc."strata/activated-manifest.json".text)

    # 2. Cgroup v2 slices & interactive protection
    (workstationCfg.systemd.slices ? strata-background)
    (workstationCfg.systemd.slices.strata-background.sliceConfig.CPUWeight == 20)
    (workstationCfg.systemd.slices.strata-background.sliceConfig.IOWeight == 15)
    (workstationCfg.systemd.slices.strata-background.sliceConfig.MemoryHigh == "35%")
    (workstationCfg.systemd.slices.strata-background.sliceConfig.ManagedOOMPreference == "kill")
    (workstationCfg.systemd.slices.user.sliceConfig.MemoryLow == "25%")

    # 3. Background maintenance services isolated in strata-background.slice & maintenance-gated
    (workstationCfg.systemd.services.strata-btrfs-balance.serviceConfig.Slice == "strata-background.slice")
    (lib.hasInfix "strata-watch maintenance-gate" workstationCfg.systemd.services.strata-btrfs-balance.serviceConfig.ExecCondition)
    (workstationCfg.systemd.services.fstrim.serviceConfig.Slice == "strata-background.slice")
    (lib.hasInfix "strata-watch maintenance-gate" workstationCfg.systemd.services.fstrim.serviceConfig.ExecCondition)
    (workstationCfg.systemd.services.strata-persist-snapshot.serviceConfig.Slice == "strata-background.slice")
    (workstationCfg.systemd.services.strata-shader-cache-prune.serviceConfig.Slice == "strata-background.slice")

    # 4. Clean disable when orchestration.enable = false
    (!(disabledCfg.systemd.slices ? strata-background))
    (!(disabledCfg.systemd.services.strata-btrfs-balance.serviceConfig ? ExecCondition))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-orchestration" { } ''
  echo "PASS: Cgroup v2 orchestration slices, maintenance gating, and runtime audit policy verified." > "$out"
''
