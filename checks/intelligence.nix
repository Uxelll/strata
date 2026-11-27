# Autonomous Intelligence, Self-Healing, Adaptive Thermal & Observability Verification Check.
{ lib, strataLib, pkgs }:

let
  laptopCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "laptop";
      storage.disk = "/dev/nvme0n1";
      selfHeal = {
        enable = true;
        mode = "aggressive";
        intervalSecs = 45;
        cooldownSecs = 180;
        maxRetriesPerHour = 4;
      };
      performance.thermalGuardC = 82;
    };
  }).config;

  serverOffCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "server";
      storage.disk = "/dev/vda";
      selfHeal.enable = false;
    };
  }).config;

  assertions = [
    # 1. Autonomous intelligence defaults & profile-aware adaptive power
    (laptopCfg.strata.selfHeal.enable == true)
    (laptopCfg.strata.selfHeal.mode == "aggressive")
    (laptopCfg.strata.performance.adaptive == true)
    (laptopCfg.strata.performance.thermalGuardC == 82)
    (laptopCfg.strata.storage.intelligence == true)
    (laptopCfg.strata.security.integrityMonitor == true)
    (laptopCfg.strata.network.watchdog == true)
    (serverOffCfg.strata.performance.adaptive == false)

    # 2. Confined systemd service, timer cadence, and OnFailure recovery template
    (laptopCfg.systemd.services ? strata-watch)
    (laptopCfg.systemd.timers ? strata-watch)
    (laptopCfg.systemd.services ? "strata-watch-heal@")
    (laptopCfg.systemd.timers.strata-watch.timerConfig.OnUnitActiveSec == "45s")
    (laptopCfg.systemd.services.strata-watch.serviceConfig.MemoryMax == "64M")
    (laptopCfg.systemd.services.strata-watch.serviceConfig.ProtectHome == true)
    (laptopCfg.systemd.services.strata-watch.serviceConfig.ProtectKernelModules == true)
    (laptopCfg.systemd.services.strata-watch.serviceConfig.IOSchedulingClass == "idle")
    (lib.hasInfix "strata-watch tick" laptopCfg.systemd.services.strata-watch.serviceConfig.ExecStart)
    (lib.hasInfix "strata-watch heal-unit --unit %i" laptopCfg.systemd.services."strata-watch-heal@".serviceConfig.ExecStart)
    (builtins.elem "strata-watch-heal@%n.service" laptopCfg.systemd.services.strata-persist-snapshot.unitConfig.OnFailure)

    # 3. Disabling selfHeal cleanly removes timer & service while keeping binary available
    (!(serverOffCfg.systemd.timers ? strata-watch))
    (!(serverOffCfg.systemd.services ? strata-watch))
    (builtins.any (p: (p.pname or "") == "strata-watch") serverOffCfg.environment.systemPackages)
    (builtins.any (p: (p.pname or "") == "strata-watch") laptopCfg.environment.systemPackages)
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-intelligence" { } ''
  echo "PASS: Autonomous intelligence, self-healing circuit-breaker units, and sandboxing verified." > "$out"
''
