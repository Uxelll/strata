# StrataOS Round 4 — Predictive Resilience, Post-Activation Verification & Recovery Readiness.
#
# Runs a confined, zero-idle-RAM post-activation verification service after boot/activation
# to validate runtime configuration drift, /persist health, failed units, and security posture,
# emitting /run/strata/activation-verify.json and human-gated rollback proposals on failure.
{ config, lib, pkgs, strataDiskoPkg ? null, ... }:

let
  cfg = config.strata;
  res = cfg.resilience;
  strataPkgs = import ../nix/packages.nix {
    inherit pkgs;
    diskoPkg = strataDiskoPkg;
  };
  watchBin = "${strataPkgs.strata-watch}/bin/strata-watch";

  validOffHostTarget = t:
    t == null
    || (
      builtins.isString t
      && t != ""
      && builtins.stringLength t <= 256
      && !(lib.hasInfix ".." t)
      && builtins.match "^(ssh://|btrfs://|s3://|/mnt/|/media/|/run/media/)[^[:space:];&|`$()<>\"'\\\\]+$" t != null
    );
in
{
  config = {
    assertions = [
      {
        assertion = validOffHostTarget res.offHostTarget;
        message = "strata.resilience.offHostTarget must be null or a valid ssh://, btrfs://, s3://, /mnt/, /media/, or /run/media/ target without whitespace, '..', or shell metacharacters.";
      }
    ];

    systemd.services.strata-post-activation-verify = lib.mkIf (res.enable && res.postActivationVerify) {
      description = "StrataOS Post-Activation Health & Runtime Drift Verification";
      wantedBy = [ "multi-user.target" ];
      after = [ "local-fs.target" "strata-boot-health.service" ];
      path = [ pkgs.coreutils pkgs.systemd ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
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
        ExecStart = "${watchBin} verify-activation --persist-root ${cfg.stateless.persistRoot}";
      };
    };
  };
}
