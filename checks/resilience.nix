# Round 4 Predictive Resilience, Post-Activation Verification & Off-Host Validation Check.
{ lib, strataLib, pkgs }:

let
  workstationCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "workstation";
      storage.disk = "/dev/nvme0n1";
      resilience = {
        enable = true;
        configDriftCheck = true;
        incidentCorrelation = true;
        hardwareTrends = true;
        postActivationVerify = true;
        maxRpoHours = 24;
        minVerifiedSnapshots = 2;
        networkFlapThreshold = 4;
        offHostTarget = "ssh://backup@vault.lan/pool/strata";
      };
    };
  }).config;

  disabledCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
      resilience.enable = false;
    };
  }).config;

  assertions = [
    # 1. Options & activated manifest parity
    (workstationCfg.strata.resilience.enable == true)
    (workstationCfg.strata.resilience.maxRpoHours == 24)
    (workstationCfg.strata.resilience.minVerifiedSnapshots == 2)
    (workstationCfg.strata.resilience.offHostTarget == "ssh://backup@vault.lan/pool/strata")
    (lib.hasInfix "\"resilience\"" workstationCfg.environment.etc."strata/activated-manifest.json".text)
    (lib.hasInfix "\"maxRpoHours\":24" workstationCfg.environment.etc."strata/activated-manifest.json".text)

    # 2. Confined post-activation verification service
    (workstationCfg.systemd.services ? strata-post-activation-verify)
    (workstationCfg.systemd.services.strata-post-activation-verify.serviceConfig.MemoryMax == "64M")
    (workstationCfg.systemd.services.strata-post-activation-verify.serviceConfig.ProtectHome == true)
    (workstationCfg.systemd.services.strata-post-activation-verify.serviceConfig.ProtectKernelModules == true)
    (workstationCfg.systemd.services.strata-post-activation-verify.serviceConfig.LockPersonality == true)
    (lib.hasInfix "strata-watch verify-activation" workstationCfg.systemd.services.strata-post-activation-verify.serviceConfig.ExecStart)

    # 3. Clean disable when resilience.enable = false
    (disabledCfg.strata.resilience.enable == false)
    (!(disabledCfg.systemd.services ? strata-post-activation-verify))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-resilience" { } ''
  echo "PASS: Round 4 resilience policy, confined post-activation verify service, and manifest parity verified." > "$out"
''
