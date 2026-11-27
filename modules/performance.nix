# StrataOS Hardware-Aware Performance Engine: sched_ext BPF Schedulers, Adaptive Power Policy,
# Memory Pressure Management (systemd-oomd), I/O Schedulers, THP, and Process Priorities.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;

  effectiveScheduler =
    if !cfg.performance.tuning then "none"
    else if cfg.performance.scheduler != "auto" then cfg.performance.scheduler
    else if cfg.profile == "powersave" || cfg.profile == "server" then "none"
    else if cfg.features.gaming || cfg.profile == "gaming" then "scx_cake"
    else if cfg.profile == "laptop" then "scx_lavd"
    else "scx_bpfland";

  scxEnabled = cfg.performance.tuning && effectiveScheduler != "none";
  isLowLatency = cfg.performance.tuning && builtins.elem cfg.profile [ "desktop" "laptop" "gaming" ];

  scxMode =
    if cfg.profile == "powersave" || cfg.profile == "laptop" then "PowerSave"
    else if cfg.profile == "gaming" || cfg.features.gaming then "Gaming"
    else if cfg.profile == "server" then "Server"
    else "Auto";

  effectiveScxMode =
    if effectiveScheduler == "scx_cake" then "Auto"
    else scxMode;

  targetPowerProfile =
    if cfg.profile == "powersave" then "power-saver"
    else if cfg.profile == "laptop" || cfg.profile == "server" then "balanced"
    else "performance";
in
{
  config = {
    # ── sched_ext (BPF Userspace CPU Scheduler Loader) ──────────────────────
    services.scx-loader = lib.mkIf scxEnabled {
      enable = true;
      config = {
        default_sched = effectiveScheduler;
        default_mode = effectiveScxMode;
      };
    };

    systemd.services.scx_loader = lib.mkIf scxEnabled {
      after = [ "dbus.service" ];
      unitConfig.ConditionPathIsDirectory = "/sys/kernel/sched_ext";
      restartTriggers = [ config.environment.etc."scx_loader.toml".source ];
    };

    # PolicyKit authorization (`share/polkit-1/actions/org.scx.Loader.policy`) is shipped
    # natively by `pkgs.scx-loader` (installed when `services.scx-loader.enable = true`).

    # ── Adaptive Power Profile Policy ───────────────────────────────────────
    services.power-profiles-daemon.enable = true;

    systemd.services.strata-power-policy = {
      description = "StrataOS Hardware-Aware Power Profile Policy (${cfg.profile})";
      after = [ "power-profiles-daemon.service" "multi-user.target" ];
      wants = [ "power-profiles-daemon.service" ];
      wantedBy = [ "graphical.target" "power-profiles-daemon.service" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = false;
      };
      script = ''
        ctl="${pkgs.power-profiles-daemon}/bin/powerprofilesctl"
        target="${targetPowerProfile}"
        ${lib.optionalString (cfg.profile == "laptop") ''
          found_mains=0
          any_online=0
          for ps in /sys/class/power_supply/*; do
            [ -r "$ps/type" ] && [ -r "$ps/online" ] || continue
            if [ "$(cat "$ps/type")" = "Mains" ]; then
              found_mains=1
              if [ "$(cat "$ps/online")" = "1" ]; then
                any_online=1
                break
              fi
            fi
          done
          if [ "$found_mains" = "1" ] && [ "$any_online" = "0" ]; then
            target="power-saver"
          fi
        ''}
        "$ctl" set "$target" 2>/dev/null || "$ctl" set balanced 2>/dev/null || true
      '';
    };

    # ── Memory Pressure Protection (PSI-Based systemd-oomd) ─────────────────
    systemd.oomd = {
      enable = true;
      enableRootSlice = false;
      enableSystemSlice = true;
      enableUserSlices = true;
    };

    systemd.slices."system".sliceConfig = {
      ManagedOOMMemoryPressure = "kill";
      ManagedOOMMemoryPressureLimit = "${toString cfg.performance.oomdMemoryPressureLimit}%";
    };

    systemd.slices."user".sliceConfig = {
      ManagedOOMMemoryPressure = "kill";
      ManagedOOMMemoryPressureLimit = "${toString cfg.performance.oomdMemoryPressureLimit}%";
      ManagedOOMMemoryPressureDurationSec = "10s";
    };

    # ── Nix Build Isolation, GameMode, Thermal & IRQ Tuning ─────────────────
    systemd.services.nix-daemon.serviceConfig = lib.mkIf cfg.performance.nixDaemonIsolation {
      CPUWeight = 20;
      IOWeight = 20;
      Nice = 10;
    };

    programs.gamemode = lib.mkIf cfg.performance.gamemode {
      enable = true;
      enableRenice = !scxEnabled;
      settings.general = {
        softrealtime = "auto";
        inhibit_screensaver = 1;
      };
    };

    services.thermald.enable = cfg.performance.thermald;
    services.irqbalance.enable = cfg.performance.irqbalance;

    # ── Process Nice / I/O Priority Classifier (ananicy-cpp) ────────────────
    services.ananicy = lib.mkIf cfg.performance.tuning {
      enable = true;
      package = pkgs.ananicy-cpp;
      rulesProvider = pkgs.ananicy-rules-cachyos;
      settings = {
        # Yield CPU scheduling class/nice to sched_ext when active; keep I/O and OOM scoring active.
        apply_nice = !scxEnabled;
        apply_sched = !scxEnabled;
        apply_ionice = true;
        apply_oom_score_adj = true;
        apply_cgroup = false;
        cgroup_load = false;
        apply_latnice = false;
        loglevel = "warn";
      };
    };

    systemd.services.ananicy-cpp = lib.mkIf cfg.performance.tuning {
      restartTriggers = [ config.environment.etc."ananicy.d".source ];
    };

    # ── Kernel Preemption, VM Sysctls & THP Tuning ──────────────────────────
    boot.kernelParams = lib.mkIf cfg.performance.tuning (
      [ "transparent_hugepage=madvise" ]
      ++ lib.optionals isLowLatency [
        "preempt=full"
        "threadirqs"
      ]
    );

    boot.kernel.sysctl = lib.mkIf cfg.performance.tuning ({
      "vm.swappiness" = 150;
      "vm.vfs_cache_pressure" = 50;
      "vm.dirty_bytes" = 268435456;
      "vm.dirty_background_bytes" = 67108864;
      "vm.watermark_boost_factor" = 0;
      "vm.watermark_scale_factor" = 125;
      "vm.page-cluster" = 0;
      "kernel.nmi_watchdog" = 0;
    } // lib.optionalAttrs isLowLatency {
      "kernel.split_lock_mitigate" = 0;
    });

    systemd.tmpfiles.rules = lib.mkIf cfg.performance.tuning [
      "w /sys/kernel/mm/transparent_hugepage/enabled - - - - madvise"
      "w /sys/kernel/mm/transparent_hugepage/defrag - - - - defer+madvise"
      "w /sys/kernel/mm/transparent_hugepage/khugepaged/max_ptes_none - - - - 0"
    ];

    # ── Block Device I/O Scheduler & Power Supply Udev Rules ────────────────
    # Power-supply AC/DC transitions trigger `strata-power-policy.service` on all profiles
    # (including powersave / tuning=false) via `ACTION=="change"` + `systemctl --no-block start`
    # because `SYSTEMD_WANTS` does not re-activate an already-plugged `.device` unit.
    services.udev.extraRules = ''
      # Dynamic power profile switching on AC/battery (Mains / USB-C PD) state changes
      ACTION=="change", SUBSYSTEM=="power_supply", ENV{POWER_SUPPLY_TYPE}=="Mains", RUN+="${pkgs.systemd}/bin/systemctl --no-block start strata-power-policy.service"
    '' + lib.optionalString cfg.performance.tuning ''

      # Rotational HDD: BFQ
      ACTION=="add|change", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", ATTR{queue/rotational}=="1", ATTR{queue/scheduler}="bfq"
      # SATA SSD and MMC: MQ Deadline
      ACTION=="add|change", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", KERNEL=="sd[a-z]*|mmcblk[0-9]*", ATTR{queue/rotational}=="0", ATTR{queue/scheduler}="mq-deadline"
      # NVMe: None
      ACTION=="add|change", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", KERNEL=="nvme[0-9]*n[0-9]*", ATTR{queue/scheduler}="none"
    '';

    # ── Real-Time Audio PAM Limits ──────────────────────────────────────────
    security.pam.loginLimits = [
      { domain = "@audio"; type = "-"; item = "rtprio"; value = "99"; }
      { domain = "@audio"; type = "-"; item = "memlock"; value = "unlimited"; }
      { domain = "@audio"; type = "-"; item = "nice"; value = "-11"; }
    ];
  };
}
