# StrataOS Autonomous System Intelligence, Self-Healing & Observability (`modules/intelligence.nix`).
#
# Installs the zero-GUI `strata-watch` Rust engine and wires confined, zero-idle-RAM systemd
# timer & `OnFailure=` recovery units enforcing strict circuit-breaker and allowlist safeguards.
{ config, lib, pkgs, strataDiskoPkg ? null, ... }:

let
  cfg = config.strata;
  sh = cfg.selfHeal;
  strataPkgs = import ../nix/packages.nix {
    inherit pkgs;
    diskoPkg = strataDiskoPkg;
  };
  watchBin = "${strataPkgs.strata-watch}/bin/strata-watch";

  hardenedServiceConfig = {
    Type = "oneshot";
    Nice = 19;
    IOSchedulingClass = "idle";
    MemoryMax = "64M";
    CPUQuota = "10%";
    PrivateTmp = true;
    ProtectHome = true;
    ProtectKernelTunables = true;
    ProtectKernelModules = true;
    ProtectControlGroups = true;
    RestrictRealtime = true;
    LockPersonality = true;
    RuntimeDirectory = "strata";
    RuntimeDirectoryPreserve = "yes";
    RuntimeDirectoryMode = "0755";
  };
in
{
  config = {
    environment.systemPackages = [ strataPkgs.strata-watch ];

    systemd.services.strata-watch = lib.mkIf sh.enable {
      description = "StrataOS Autonomous Intelligence, Forecasting & Self-Healing Tick";
      after = [ "local-fs.target" "multi-user.target" ];
      path = [
        pkgs.btrfs-progs
        pkgs.coreutils
        pkgs.systemd
      ] ++ lib.optional cfg.desktop.enable pkgs.power-profiles-daemon;
      serviceConfig = hardenedServiceConfig // {
        ExecStart = "${watchBin} tick --persist-root ${cfg.stateless.persistRoot}";
      };
    };

    systemd.timers.strata-watch = lib.mkIf sh.enable {
      description = "Periodic StrataOS Intelligence & Self-Healing Evaluation (${toString sh.intervalSecs}s)";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "25s";
        OnUnitActiveSec = "${toString sh.intervalSecs}s";
        AccuracySec = "5s";
      };
    };

    systemd.services."strata-watch-heal@" = lib.mkIf sh.enable {
      description = "StrataOS Circuit-Breaker OnFailure Recovery Hook for %i";
      path = [ pkgs.systemd pkgs.coreutils ];
      serviceConfig = hardenedServiceConfig // {
        ExecStart = "${watchBin} heal-unit --unit %i --persist-root ${cfg.stateless.persistRoot}";
      };
    };

    systemd.services.strata-persist-snapshot = lib.mkIf (sh.enable && cfg.recovery.enable) {
      unitConfig.OnFailure = [ "strata-watch-heal@%n.service" ];
    };
  };
}
