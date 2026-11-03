# Hardware-Aware Performance Engine Verification Check.
{ lib, strataLib, pkgs }:

let
  mkProf = profile: extra:
    (strataLib.mkStrataSystem {
      strata = lib.recursiveUpdate {
        inherit profile;
        storage.disk = "/dev/vda";
      } extra;
    }).config;

  desktopCfg = mkProf "desktop" { };
  laptopCfg = mkProf "laptop" { };
  gamingCfg = mkProf "gaming" { };
  powersaveCfg = mkProf "powersave" { };
  noScxCfg = mkProf "desktop" { performance.scheduler = "none"; };

  assertions = [
    # 1. sched_ext profile selection
    (desktopCfg.services.scx.enable == true)
    (desktopCfg.services.scx.scheduler == "scx_bpfland")

    (laptopCfg.services.scx.enable == true)
    (laptopCfg.services.scx.scheduler == "scx_lavd")
    (laptopCfg.services.scx.extraArgs == [ "--autopower" ])

    (gamingCfg.services.scx.enable == true)
    (gamingCfg.services.scx.scheduler == "scx_cake")

    (powersaveCfg.services.scx.enable == false)
    (noScxCfg.services.scx.enable == false)

    # 2. ananicy-cpp yields CPU nice/sched to scx when scx is enabled
    (desktopCfg.services.ananicy.enable == true)
    (desktopCfg.services.ananicy.settings.apply_nice == false)
    (desktopCfg.services.ananicy.settings.apply_sched == false)
    (desktopCfg.services.ananicy.settings.apply_ionice == true)
    (noScxCfg.services.ananicy.settings.apply_nice == true)
    (noScxCfg.services.ananicy.settings.apply_sched == true)

    # 3. systemd-oomd PSI memory pressure without ManagedOOMSwap
    (desktopCfg.systemd.oomd.enable == true)
    (desktopCfg.systemd.slices."user".sliceConfig.ManagedOOMMemoryPressure == "kill")
    (desktopCfg.systemd.slices."user".sliceConfig.ManagedOOMMemoryPressureLimit == "80%")
    (!(desktopCfg.systemd.slices."user".sliceConfig ? ManagedOOMSwap))

    # 4. Adaptive power policy script reflects profile
    (lib.hasInfix "target=\"performance\"" desktopCfg.systemd.services.strata-power-policy.script)
    (lib.hasInfix "target=\"balanced\"" laptopCfg.systemd.services.strata-power-policy.script)
    (lib.hasInfix "target=\"power-saver\"" powersaveCfg.systemd.services.strata-power-policy.script)
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-performance" { } ''
  echo "PASS: Hardware-aware performance profiles, sched_ext, oomd, and ananicy verified." > "$out"
''
