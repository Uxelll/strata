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
  gamingOnlyCfg = mkProf "desktop" { features.gaming = true; performance.tuning = false; };
  untunedCfg = mkProf "desktop" { features.gaming = false; performance.tuning = false; };
  gamingBpflandCfg = mkProf "gaming" { performance.scheduler = "scx_bpfland"; };
  gamingNoScxCfg = mkProf "gaming" { performance.scheduler = "none"; };
  customOomdCfg = mkProf "desktop" { performance.oomdMemoryPressureLimit = 72; };
  serverCfg = mkProf "server" { };
  powersaveCfg = mkProf "powersave" { };
  noScxCfg = mkProf "desktop" { performance.scheduler = "none"; };

  laptopPolicy = pkgs.writeShellScript "test-laptop-policy" (builtins.replaceStrings
    [ "/sys/class/power_supply" "${pkgs.power-profiles-daemon}/bin/powerprofilesctl" ]
    [ "$PWD/supplies" "$PWD/ctl" ]
    laptopCfg.systemd.services.strata-power-policy.script);

  assertions = [
    # 1. sched_ext profile selection via scx-loader
    (desktopCfg.services.scx-loader.enable == true)
    (desktopCfg.services.scx-loader.config.default_sched == "scx_bpfland")
    (desktopCfg.services.scx-loader.config.default_mode == "Auto")

    (laptopCfg.services.scx-loader.enable == true)
    (laptopCfg.services.scx-loader.config.default_sched == "scx_lavd")
    (laptopCfg.services.scx-loader.config.default_mode == "Auto")

    (gamingCfg.services.scx-loader.enable == true)
    (gamingCfg.services.scx-loader.config.default_sched == "scx_cake")
    (gamingCfg.services.scx-loader.config.default_mode == "Auto")
    (gamingCfg.strata.features.gaming == true)
    (gamingCfg.boot.kernel.sysctl."vm.max_map_count" == 2147483642)
    (desktopCfg.boot.kernel.sysctl."vm.max_map_count" == 2147483642)
    (gamingOnlyCfg.boot.kernel.sysctl."vm.max_map_count" == 2147483642)
    ((untunedCfg.boot.kernel.sysctl."vm.max_map_count" or null) != 2147483642)
    (gamingCfg.programs.steam.enable == true)

    (gamingBpflandCfg.services.scx-loader.config.default_sched == "scx_bpfland")
    (gamingBpflandCfg.services.scx-loader.config.default_mode == "Gaming")

    # scx_loader systemd unit integration
    (desktopCfg.systemd.services.scx_loader.restartTriggers != [ ])
    (desktopCfg.systemd.services.scx_loader.unitConfig.ConditionPathIsDirectory == "/sys/kernel/sched_ext")
    (builtins.elem "dbus.service" desktopCfg.systemd.services.scx_loader.after)

    # Low-latency kernel params & split_lock_mitigate=0 stay scoped to interactive profiles, not server
    (builtins.elem "preempt=full" desktopCfg.boot.kernelParams)
    (!(builtins.elem "preempt=full" serverCfg.boot.kernelParams))
    (!(builtins.elem "threadirqs" serverCfg.boot.kernelParams))
    (!(serverCfg.boot.kernel.sysctl ? "kernel.split_lock_mitigate"))

    (powersaveCfg.services.scx-loader.enable == false)
    (noScxCfg.services.scx-loader.enable == false)

    # 2. PolicyKit authorization comes from pkgs.scx-loader without duplicate writeTextDir collisions
    (builtins.elem pkgs.scx-loader desktopCfg.environment.systemPackages)
    (!(builtins.elem pkgs.scx-loader powersaveCfg.environment.systemPackages))
    (!(builtins.any (p: (p.name or "") == "org.scx.Loader.policy") desktopCfg.environment.systemPackages))

    # 3. ananicy-cpp yields CPU nice/sched to scx when scx is enabled
    (desktopCfg.services.ananicy.enable == true)
    (desktopCfg.services.ananicy.settings.apply_nice == false)
    (desktopCfg.services.ananicy.settings.apply_sched == false)
    (desktopCfg.services.ananicy.settings.apply_ionice == true)
    (desktopCfg.services.ananicy.settings.cgroup_load == false)
    (desktopCfg.systemd.services.ananicy-cpp.restartTriggers != [ ])
    (noScxCfg.services.ananicy.settings.apply_nice == true)
    (noScxCfg.services.ananicy.settings.apply_sched == true)

    # 4. systemd-oomd PSI memory pressure without ManagedOOMSwap
    (desktopCfg.systemd.oomd.enable == true)
    (desktopCfg.systemd.slices."user".sliceConfig.ManagedOOMMemoryPressure == "kill")
    (desktopCfg.systemd.slices."user".sliceConfig.ManagedOOMMemoryPressureLimit == "80%")
    (!(desktopCfg.systemd.slices."user".sliceConfig ? ManagedOOMSwap))

    # 5. Adaptive power policy script reflects profile and avoids multi-user.target ordering cycle
    (lib.hasInfix "target=\"performance\"" desktopCfg.systemd.services.strata-power-policy.script)
    (lib.hasInfix "target=\"performance\"" laptopCfg.systemd.services.strata-power-policy.script)
    (lib.hasInfix "target=\"power-saver\"" powersaveCfg.systemd.services.strata-power-policy.script)
    (!(builtins.elem "multi-user.target" desktopCfg.systemd.services.strata-power-policy.wantedBy))
    (lib.hasInfix "ENV{DEVTYPE}==\"disk\"" desktopCfg.services.udev.extraRules)
    (lib.hasInfix "SUBSYSTEM==\"power_supply\"" desktopCfg.services.udev.extraRules)
    (lib.hasInfix "ACTION==\"change\"" desktopCfg.services.udev.extraRules)
    (lib.hasInfix "POWER_SUPPLY_TYPE" desktopCfg.services.udev.extraRules)
    (lib.hasInfix "SUBSYSTEM==\"power_supply\"" powersaveCfg.services.udev.extraRules)
    (lib.hasInfix "\"Mains\"" laptopCfg.systemd.services.strata-power-policy.script)

    # 6. nix-daemon cgroup isolation, GameMode (yielding renice to scx), thermald, irqbalance & custom OOMD threshold
    ((desktopCfg.systemd.services.nix-daemon.serviceConfig.CPUWeight or null) == 20)
    ((desktopCfg.systemd.services.nix-daemon.serviceConfig.IOWeight or null) == 20)
    ((serverCfg.systemd.services.nix-daemon.serviceConfig.CPUWeight or null) == null)
    (gamingCfg.programs.gamemode.enable == true)
    (gamingCfg.programs.gamemode.enableRenice == false)
    (gamingNoScxCfg.programs.gamemode.enableRenice == true)
    (laptopCfg.services.thermald.enable == true)
    (!(desktopCfg.services.thermald.enable))
    (serverCfg.services.irqbalance.enable == true)
    (!(desktopCfg.services.irqbalance.enable))
    (customOomdCfg.systemd.slices."user".sliceConfig.ManagedOOMMemoryPressureLimit == "72%")
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-performance" { } ''
  test -f "${pkgs.scx-loader}/share/polkit-1/actions/org.scx.Loader.policy"
  mkdir -p supplies/AC supplies/Dock
  cat > ctl <<'EOF'
  #!${pkgs.runtimeShell}
  echo "$@" >> calls
  [ "$2" != "$reject" ]
  EOF
  chmod +x ctl
  expect() {
    : > calls
    ${laptopPolicy}
    diff -u <(printf '%s\n' "$@") calls
  }
  echo Mains > supplies/AC/type
  : > supplies/AC/online
  expect "set performance"
  echo 0 > supplies/AC/online
  expect "set power-saver"
  reject=power-saver expect "set power-saver" "set balanced"
  echo Mains > supplies/Dock/type
  echo 1 > supplies/Dock/online
  expect "set performance"

  echo "PASS: Hardware-aware performance profiles, sched_ext, oomd, and ananicy verified." > "$out"
''
