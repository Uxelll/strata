# StrataOS Declarative Option Hierarchy (`strata.*`, canonical Schema v2).
{ config, lib, ... }:

let
  inherit (lib) mkOption mkEnableOption types;
  contract = import ./contract.nix;
  cfg = config.strata;

  sshSubmodule = types.submodule {
    options = {
      enable = mkEnableOption "OpenSSH server daemon";
      port = mkOption {
        type = types.ints.between 1 65535;
        default = 22;
        description = "OpenSSH listening TCP port.";
      };
      authorizedKeys = mkOption {
        type = types.listOf types.str;
        default = [ ];
        description = "Declarative SSH public keys for the primary login user.";
      };
      passwordAuthentication = mkOption {
        type = types.bool;
        default = true;
        description = "Allow password authentication over SSH (bootstrap default; set false once authorizedKeys are configured).";
      };
    };
  };

  monitorSubmodule = types.submodule {
    options = {
      output = mkOption {
        type = types.str;
        description = "Display connector name (e.g. DP-1, HDMI-A-1, eDP-1).";
      };
      mode = mkOption {
        type = types.str;
        default = "preferred";
        description = "Resolution and refresh mode (e.g. 2560x1440@144 or preferred).";
      };
      position = mkOption {
        type = types.str;
        default = "auto";
        description = "Logical coordinates x,y (e.g. 0,0 or 2560,0) or auto.";
      };
      scale = mkOption {
        type = types.str;
        default = "1";
        description = "Fractional or integer scale factor (e.g. 1, 1.25, 1.5, 2).";
      };
      vrr = mkOption {
        type = types.enum [ "automatic" "always" "never" ];
        default = "automatic";
        description = "Variable refresh rate policy applied via kscreen-doctor.";
      };
      rotation = mkOption {
        type = types.enum [ "normal" "left" "right" "inverted" ];
        default = "normal";
        description = "Output rotation.";
      };
    };
  };

  extraUserSubmodule = types.submodule {
    options = {
      username = mkOption {
        type = types.strMatching contract.username.regex;
        description = "Additional local user login name.";
      };
      wheel = mkOption {
        type = types.bool;
        default = false;
        description = "Grant sudo/wheel administrative privileges.";
      };
      authorizedKeys = mkOption {
        type = types.listOf types.str;
        default = [ ];
        description = "SSH public keys for this user.";
      };
    };
  };
in
{
  options.strata = {
    schemaVersion = mkOption {
      type = types.int;
      default = contract.schemaVersion;
      description = "Manifest schema version (Schema v2).";
    };

    edition = mkOption {
      type = types.enum contract.editions;
      default = "standard";
      description = "StrataOS product edition (`origin` for the focused, privacy-first, quiet experience; `standard` for the full autonomous workstation suite).";
    };

    hostname = mkOption {
      type = types.strMatching contract.hostname.regex;
      default = contract.hostname.default;
      description = "RFC 1123 system hostname.";
    };

    username = mkOption {
      type = types.strMatching contract.username.regex;
      default = contract.username.default;
      description = "Primary interactive user account.";
    };

    timezone = mkOption {
      type = types.str;
      default = "UTC";
      description = "IANA timezone identifier (validated against tzdata).";
    };

    locale = mkOption {
      type = types.str;
      default = "en_US.UTF-8";
      description = "Default system locale.";
    };

    formatsLocale = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "Regional formatting locale (LC_TIME, LC_MONETARY, LC_MEASUREMENT, etc.). Null inherits `locale`.";
    };

    profile = mkOption {
      type = types.enum contract.profiles;
      default = "desktop";
      description = "Hardware-aware system role profile (desktop, laptop, gaming, workstation, server, powersave).";
    };

    keyboard = {
      layout = mkOption { type = types.str; default = "us"; description = "XKB keyboard layout."; };
      variant = mkOption { type = types.str; default = ""; description = "XKB keyboard variant."; };
      options = mkOption { type = types.str; default = ""; description = "XKB options string."; };
    };

    desktop = {
      enable = mkOption {
        type = types.bool;
        default = cfg.profile != "server";
        defaultText = lib.literalExpression ''config.strata.profile != "server"'';
        description = "Enable the KDE Plasma 6 Wayland desktop environment.";
      };
      profile = mkOption {
        type = types.enum [ "standard" "reduced-motion" ];
        default = "standard";
        description = "Desktop motion and compositor effects preset.";
      };
      audioProfile = mkOption {
        type = types.enum contract.audioProfiles;
        default =
          if cfg.profile == "gaming" || cfg.profile == "workstation"
          then "low-latency"
          else "balanced";
        defaultText = lib.literalExpression ''
          if config.strata.profile == "gaming" || config.strata.profile == "workstation"
          then "low-latency"
          else "balanced"
        '';
        description = "PipeWire pro-audio quantum and sample-rate latency profile (balanced or low-latency).";
      };
      kdeConnect = mkOption {
        type = types.bool;
        default = false;
        description = "Enable KDE Connect phone/device integration and firewall ports.";
      };
      nightLight = {
        enable = mkOption {
          type = types.bool;
          default = false;
          description = "Enable KDE KWin Night Light warm color temperature seed.";
        };
        temperature = mkOption {
          type = types.ints.between 1500 6500;
          default = 3500;
          description = "Night Light target color temperature in Kelvin (1500-6500).";
        };
      };
      monitors = mkOption {
        type = types.listOf monitorSubmodule;
        default = [ ];
        description = "Declarative monitor layout applied via kscreen-doctor on session startup.";
      };
    };

    theme = {
      palette = mkOption {
        type = types.enum contract.palettes;
        default = "obsidian-cyan";
        description = "Active StrataOS design system palette (5 dark + 2 daylight WCAG-verified schemes).";
      };
    };

    hardware = {
      gpu = mkOption {
        type = types.listOf (types.enum contract.gpuVendors);
        default = [ ];
        description = "Detected GPU vendors (intel, amd, nvidia).";
      };
      nvidiaOpen = mkOption {
        type = types.bool;
        default = true;
        description = "Use NVIDIA open-source kernel modules (Turing/RTX 20xx and newer).";
      };
      prime = {
        intelBusId = mkOption { type = types.nullOr types.str; default = null; };
        amdgpuBusId = mkOption { type = types.nullOr types.str; default = null; };
        nvidiaBusId = mkOption { type = types.nullOr types.str; default = null; };
      };
      virtualization = mkOption {
        type = types.enum contract.virtualizationTypes;
        default = "none";
        description = "Hypervisor guest integration profile.";
      };
      kernel = mkOption {
        type = types.enum contract.kernels;
        default = "latest";
        description = "Kernel track (`latest` mainline or `lts` long-term support).";
      };
      fwupd = mkOption {
        type = types.bool;
        default = true;
        description = "Enable LVFS firmware update service (`fwupd`).";
      };
      thunderbolt = mkOption {
        type = types.bool;
        default = cfg.profile == "laptop" || cfg.profile == "workstation";
        defaultText = lib.literalExpression ''config.strata.profile == "laptop" || config.strata.profile == "workstation"'';
        description = "Enable Thunderbolt / USB4 device authorization daemon (`boltd`).";
      };
      sensors = mkOption {
        type = types.bool;
        default = cfg.profile == "laptop";
        defaultText = lib.literalExpression ''config.strata.profile == "laptop"'';
        description = "Enable IIO accelerometer and ambient light sensor proxy (`iio-sensor-proxy`).";
      };
      batteryChargeLimit = mkOption {
        type = types.nullOr (types.ints.between 40 100);
        default = null;
        description = "Optional laptop battery charge end threshold percentage (40-100; null disables).";
      };
    };

    storage = {
      disk = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "Target whole-disk block device path (e.g. /dev/nvme0n1 or /dev/vda).";
      };
      encryption = mkOption {
        type = types.bool;
        default = false;
        description = "Enable LUKS2 full-disk encryption with Argon2id.";
      };
      smartd = mkOption {
        type = types.bool;
        default = false;
        description = "Enable S.M.A.R.T. predictive disk failure monitoring (auto-skipped inside VMs).";
      };
      tpm2Unlock = mkOption {
        type = types.bool;
        default = false;
        description = "Enable TPM 2.0 stack and systemd initrd TPM2 LUKS2 unlock support (requires storage.encryption).";
      };
      luksKeyFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        internal = true;
        description = "Transient format-time LUKS keyfile path.";
      };
      tmpfsRootSize = mkOption {
        type = types.str;
        default = "25%";
        description = "Maximum RAM allocation for the ephemeral `/` tmpfs mount.";
      };
      tmpfsTmpSize = mkOption {
        type = types.str;
        default = "25%";
        description = "Maximum RAM allocation for the isolated `/tmp` tmpfs mount.";
      };
      zramPercent = mkOption {
        type = types.ints.between 10 200;
        default = 100;
        description = "Compressed Zram swap size as a percentage of physical RAM.";
      };
      zramMaxGiB = mkOption {
        type = types.ints.positive;
        default = 8;
        description = "Hard cap on Zram compressed swap in GiB.";
      };
      btrfsAutoBalance = mkOption {
        type = types.bool;
        default = true;
        description = "Enable weekly idle-priority filtered Btrfs data/metadata chunk balancing on /persist to prevent ENOSPC.";
      };
      intelligence = mkOption {
        type = types.bool;
        default = true;
        description = "Enable proactive NVMe/SMART/Btrfs error monitoring and capacity exhaustion forecasting in strata-watch.";
      };
    };

    security = {
      hardening = mkOption {
        type = types.enum contract.hardeningLevels;
        default = "standard";
        description = "Kernel, sysctl, and service security hardening tier (relaxed, standard, strict).";
      };
      firewall = mkOption {
        type = types.bool;
        default = true;
        description = "Enable stateful nftables host firewall.";
      };
      allowedTcpPorts = mkOption {
        type = types.listOf types.str;
        default = [ ];
        description = "Declarative allowed inbound TCP ports or ranges (e.g. '8080', '8000-8010').";
      };
      allowedUdpPorts = mkOption {
        type = types.listOf types.str;
        default = [ ];
        description = "Declarative allowed inbound UDP ports or ranges.";
      };
      apparmor = mkOption {
        type = types.bool;
        default = cfg.security.hardening == "strict";
        defaultText = lib.literalExpression ''config.strata.security.hardening == "strict"'';
        description = "Enable AppArmor mandatory access control kernel LSM.";
      };
      usbGuard = mkOption {
        type = types.bool;
        default = false;
        description = "Enable USBGuard device authorization policy with /var/lib/usbguard persistence.";
      };
      fido2 = mkOption {
        type = types.bool;
        default = false;
        description = "Enable PC/SC smartcard daemon and FIDO2/YubiKey hardware security key udev rules.";
      };
      auditd = mkOption {
        type = types.bool;
        default = cfg.security.hardening == "strict";
        defaultText = lib.literalExpression ''config.strata.security.hardening == "strict"'';
        description = "Enable Linux Audit Framework (auditd) with StrataOS watch rules on /persist/secrets, manifest.json, and strata-priv-helper.";
      };
      integrityMonitor = mkOption {
        type = types.bool;
        default = true;
        description = "Enable SHA-256 baseline integrity verification and audit/SSH burst threat correlation in strata-watch.";
      };
      runtimeAudit = mkOption {
        type = types.bool;
        default = true;
        description = "Enable zero-trust /proc runtime process, capability, EDAC hardware error, and DNS-privacy posture auditing in strata-watch.";
      };
      ssh = mkOption {
        type = sshSubmodule;
        default = { enable = false; port = 22; authorizedKeys = [ ]; passwordAuthentication = true; };
        description = "OpenSSH daemon configuration with lockout prevention and fail2ban.";
      };
    };

    features = {
      gaming = mkOption {
        type = types.bool;
        default = cfg.profile == "gaming";
        defaultText = lib.literalExpression ''config.strata.profile == "gaming"'';
        description = "Enable Steam, Proton/Wine ntsync, 32-bit graphics/audio, and gaming sysctl tuning.";
      };
      containers = mkOption {
        type = types.bool;
        default = false;
        description = "Enable Podman rootless/rootful container runtime with Docker CLI compatibility.";
      };
      virtualization = mkOption {
        type = types.bool;
        default = false;
        description = "Enable KVM/QEMU/libvirtd host hypervisor with swtpm and virt-manager (on desktop).";
      };
      flatpak = mkOption {
        type = types.bool;
        default = true;
        description = "Enable sandboxed Flatpak desktop application support with XDG portals.";
      };
      printing = mkOption {
        type = types.bool;
        default = false;
        description = "Enable CUPS printing subsystem with Gutenprint drivers.";
      };
      scanning = mkOption {
        type = types.bool;
        default = false;
        description = "Enable SANE + AirScan document scanning subsystem.";
      };
      bluetooth = mkOption {
        type = types.bool;
        default = true;
        description = "Enable BlueZ Bluetooth stack.";
      };
      shell = mkOption {
        type = types.bool;
        default = true;
        description = "Enable curated Zsh/Bash aliases and history ergonomics.";
      };
      nixLd = mkOption {
        type = types.bool;
        default = false;
        description = "Enable programs.nix-ld dynamic linker shim for running unpatched Linux ELF binaries.";
      };
    };

    network = {
      wifiPowerSave = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Wi-Fi power saving policy (null = adaptive by profile: enabled on laptop/powersave, disabled on desktop/gaming).";
      };
      tcpBbr = mkOption {
        type = types.bool;
        default = true;
        description = "Enable TCP BBR congestion control with Fair Queueing (`fq`).";
      };
      tcpMtuProbing = mkOption {
        type = types.bool;
        default = true;
        description = "Enable RFC 4821 Packetization Layer Path MTU Discovery for VPN/PPPoE links.";
      };
      dns = mkOption {
        type = types.enum contract.dnsModes;
        default = "system";
        description = "DNS resolver profile (system, cloudflare, quad9, mullvad).";
      };
      dnsOverTls = mkOption {
        type = types.enum contract.dnsOverTlsModes;
        default = "opportunistic";
        description = "DNS-over-TLS policy via systemd-resolved (off, opportunistic, strict).";
      };
      dnssec = mkOption {
        type = types.enum contract.dnssecModes;
        default = "allow-downgrade";
        description = "DNSSEC validation policy via systemd-resolved (off, allow-downgrade, strict).";
      };
      mdns = mkOption {
        type = types.bool;
        default = cfg.features.printing || cfg.features.scanning;
        defaultText = lib.literalExpression ''config.strata.features.printing || config.strata.features.scanning'';
        description = "Enable Avahi mDNS/DNS-SD zero-config LAN discovery.";
      };
      macRandomization = mkOption {
        type = types.bool;
        default = cfg.profile == "laptop" || cfg.profile == "powersave";
        defaultText = lib.literalExpression ''config.strata.profile == "laptop" || config.strata.profile == "powersave"'';
        description = "Randomize Wi-Fi scan and association MAC addresses via NetworkManager.";
      };
      tailscale = mkOption {
        type = types.bool;
        default = false;
        description = "Enable Tailscale mesh VPN daemon with persistent node state and firewall trust.";
      };
      nts = mkOption {
        type = types.bool;
        default = cfg.security.hardening == "strict";
        defaultText = lib.literalExpression ''config.strata.security.hardening == "strict"'';
        description = "Enable RFC 8915 Network Time Security (NTS) authenticated time synchronization via Chrony (replaces unauthenticated timesyncd).";
      };
      watchdog = mkOption {
        type = types.bool;
        default = true;
        description = "Enable non-blocking gateway/DNS connectivity watchdog and safe resolver cache recovery in strata-watch.";
      };
      sqm = {
        enable = mkOption {
          type = types.bool;
          default = false;
          description = "Enable CAKE Smart Queue Management (SQM) upload/download shaping.";
        };
        uploadMbit = mkOption {
          type = types.ints.positive;
          default = 50;
          description = "CAKE egress shaping bandwidth in Mbit/s (~90% of measured uplink).";
        };
        downloadMbit = mkOption {
          type = types.ints.unsigned;
          default = 0;
          description = "Optional CAKE ingress shaping bandwidth in Mbit/s (0 disables ingress shaping).";
        };
        rtt = mkOption {
          type = types.str;
          default = "50ms";
          description = "CAKE target RTT estimate (e.g. 30ms, 50ms, 100ms).";
        };
        connection = mkOption {
          type = types.nullOr types.str;
          default = null;
          description = "Optional NetworkManager connection name or UUID filter.";
        };
        interface = mkOption {
          type = types.nullOr types.str;
          default = null;
          description = "Optional network interface filter (null applies to all wireless interfaces).";
        };
      };
      qos = {
        enable = mkOption {
          type = types.bool;
          default = true;
          description = "Mark latency-sensitive UDP traffic with DSCP EF and 802.11 WMM AC_VO priority.";
        };
        udpPorts = mkOption {
          type = types.listOf types.str;
          default = [ "27015-27050" "3478" "4379-4380" ];
          description = "UDP destination ports or port ranges classified as real-time interactive traffic.";
        };
        dscp = mkOption {
          type = types.enum [ "ef" "cs5" "cs6" ];
          default = "ef";
          description = "DSCP marking class for interactive UDP packets.";
        };
        priority = mkOption {
          type = types.ints.between 0 7;
          default = 6;
          description = "802.11 WMM user priority (6 = AC_VO voice queue, 5 = AC_VI video queue).";
        };
      };
    };

    performance = {
      tuning = mkOption {
        type = types.bool;
        default = cfg.profile != "powersave";
        defaultText = lib.literalExpression ''config.strata.profile != "powersave"'';
        description = "Enable kernel preemption, I/O scheduler udev rules, THP defer+madvise, and ananicy-cpp process priorities.";
      };
      scheduler = mkOption {
        type = types.enum contract.schedulers;
        default = "auto";
        description = "sched_ext BPF CPU scheduler (`auto`, `scx_bpfland`, `scx_lavd`, `scx_cake`, or `none` for kernel EEVDF).";
      };
      shaderCacheMaxGiB = mkOption {
        type = types.ints.between 1 64;
        default = 4;
        description = "Maximum persistent disk quota per GPU shader cache directory in GiB.";
      };
      nixDaemonIsolation = mkOption {
        type = types.bool;
        default = cfg.profile != "server";
        defaultText = lib.literalExpression ''config.strata.profile != "server"'';
        description = "Isolate background nix-daemon builds to lower CPU/IO cgroup weights to prevent UI stutter.";
      };
      gamemode = mkOption {
        type = types.bool;
        default = cfg.features.gaming || cfg.profile == "gaming";
        defaultText = lib.literalExpression ''config.strata.features.gaming || config.strata.profile == "gaming"'';
        description = "Enable Feral GameMode (yielding renice when sched_ext is active).";
      };
      thermald = mkOption {
        type = types.bool;
        default = cfg.profile == "laptop" || cfg.profile == "powersave";
        defaultText = lib.literalExpression ''config.strata.profile == "laptop" || config.strata.profile == "powersave"'';
        description = "Enable Intel thermald dynamic thermal management.";
      };
      irqbalance = mkOption {
        type = types.bool;
        default = cfg.profile == "workstation" || cfg.profile == "server";
        defaultText = lib.literalExpression ''config.strata.profile == "workstation" || config.strata.profile == "server"'';
        description = "Enable irqbalance multi-core hardware interrupt distribution.";
      };
      oomdMemoryPressureLimit = mkOption {
        type = types.ints.between 50 95;
        default = 80;
        description = "PSI memory pressure percentage threshold (50-95) for systemd-oomd.";
      };
      adaptive = mkOption {
        type = types.bool;
        default = cfg.profile == "laptop" || cfg.profile == "workstation";
        defaultText = lib.literalExpression ''config.strata.profile == "laptop" || config.strata.profile == "workstation"'';
        description = "Enable PSI and thermal-guarded adaptive workload power profile management in strata-watch.";
      };
      thermalGuardC = mkOption {
        type = types.ints.between 65 100;
        default = 85;
        description = "Peak thermal sensor threshold in degrees Celsius (65-100) triggering thermal-guard power throttling.";
      };
    };

    recovery = {
      enable = mkOption {
        type = types.bool;
        default = true;
        description = "Enable automated read-only Btrfs snapshots of /persist.";
      };
      schedule = mkOption {
        type = types.enum contract.recoverySchedules;
        default = "daily";
        description = "Automated snapshot cadence (hourly, daily, weekly).";
      };
      retention = mkOption {
        type = types.ints.between 1 90;
        default = 14;
        description = "Maximum automated read-only snapshots retained.";
      };
      minFreePercent = mkOption {
        type = types.ints.between 5 50;
        default = 10;
        description = "Skip automated snapshots if /persist free space drops below this percentage.";
      };
      preRebuildSnapshot = mkOption {
        type = types.bool;
        default = true;
        description = "Automatically create a labeled read-only Btrfs checkpoint of /persist before system activation/rebuilds.";
      };
      bootHealthCheck = mkOption {
        type = types.bool;
        default = true;
        description = "Run boot-time health attestation verifying /persist mount integrity and failed systemd units, logging to /run/strata/boot-health.json.";
      };
    };

    selfHeal = {
      enable = mkOption {
        type = types.bool;
        default = true;
        description = "Enable autonomous strata-watch intelligence sampling, anomaly detection, and circuit-breaker self-healing.";
      };
      mode = mkOption {
        type = types.enum contract.selfHealModes;
        default = "safe";
        description = "Autonomous recovery aggressiveness (observe, safe, or aggressive).";
      };
      intervalSecs = mkOption {
        type = types.ints.between 30 3600;
        default = 60;
        description = "Periodic strata-watch telemetry & health evaluation cadence in seconds (30-3600).";
      };
      cooldownSecs = mkOption {
        type = types.ints.between 60 3600;
        default = 300;
        description = "Minimum cooldown seconds between automated restarts of the same allowlisted unit.";
      };
      maxRetriesPerHour = mkOption {
        type = types.ints.between 1 10;
        default = 3;
        description = "Maximum automated restart attempts per allowlisted unit within a rolling 1-hour window before quarantine.";
      };
    };

    orchestration = {
      enable = mkOption {
        type = types.bool;
        default = true;
        description = "Enable cgroup v2 autonomous resource orchestration (strata-background.slice, interactive user.slice memory protection, and predictive maintenance gating).";
      };
      backgroundCpuWeight = mkOption {
        type = types.ints.between 10 100;
        default = 25;
        description = "Cgroup v2 CPUWeight for background maintenance tasks in strata-background.slice (10-100).";
      };
      backgroundIoWeight = mkOption {
        type = types.ints.between 10 100;
        default = 25;
        description = "Cgroup v2 IOWeight for background maintenance tasks in strata-background.slice (10-100).";
      };
      backgroundMemoryHighPct = mkOption {
        type = types.ints.between 15 80;
        default = 40;
        description = "Cgroup v2 MemoryHigh percentage throttle cap for strata-background.slice (15-80).";
      };
      interactiveMemoryLowPct = mkOption {
        type = types.ints.between 5 50;
        default = 20;
        description = "Cgroup v2 MemoryLow best-effort protection percentage for interactive user.slice workloads (5-50).";
      };
      deferMaintenanceOnBattery = mkOption {
        type = types.bool;
        default = true;
        description = "Defer heavy background maintenance (Btrfs balance, fstrim) automatically when AC power is offline.";
      };
      deferMaintenancePsiLimit = mkOption {
        type = types.ints.between 5 60;
        default = 15;
        description = "PSI 10s stall percentage threshold above which background maintenance defers cleanly (5-60).";
      };
    };

    resilience = {
      enable = mkOption {
        type = types.bool;
        default = true;
        description = "Enable Round 4 predictive resilience engines (runtime configuration drift, multi-signal incident correlation, hardware trends, DR readiness, network transition tracking, and post-activation verification).";
      };
      configDriftCheck = mkOption {
        type = types.bool;
        default = true;
        description = "Compare live kernel sysctls, mounts, AppArmor, and core units against declared NixOS manifest with lifecycle attribution.";
      };
      incidentCorrelation = mkOption {
        type = types.bool;
        default = true;
        description = "Correlate auth/audit bursts, integrity drift, zero-trust /proc anomalies, and security control drift into bounded forensic incidents.";
      };
      hardwareTrends = mkOption {
        type = types.bool;
        default = true;
        description = "Track rolling NVMe, thermal, and EDAC memory error trends for predictive hardware degradation warnings.";
      };
      postActivationVerify = mkOption {
        type = types.bool;
        default = true;
        description = "Run confined post-activation verification service (strata-post-activation-verify.service) writing /run/strata/activation-verify.json and recommending rollback on deployment failure.";
      };
      maxRpoHours = mkOption {
        type = types.ints.between 1 720;
        default = 36;
        description = "Maximum allowed age in hours of the newest verified /persist Btrfs recovery point (RPO target, 1-720).";
      };
      minVerifiedSnapshots = mkOption {
        type = types.ints.between 1 30;
        default = 1;
        description = "Minimum required number of verified read-only snapshots under /persist/.snapshots (1-30).";
      };
      networkFlapThreshold = mkOption {
        type = types.ints.between 2 20;
        default = 3;
        description = "Connectivity state transitions per hour above which recurring network instability is flagged (2-20).";
      };
      offHostTarget = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "Optional validated replication URI or mount path (ssh://, btrfs://, s3://, /mnt/, /media/, /run/media/) preparing for encrypted off-host Btrfs send.";
      };
    };

    persistence = {
      preset = mkOption {
        type = types.enum contract.persistencePresets;
        default = "workstation";
        description = "Selective persistence tier (`minimal`, `workstation`, or `developer` which persists container/VM volumes).";
      };
      directories = mkOption {
        type = types.listOf (types.either types.str (types.attrsOf types.anything));
        default = [ ];
        description = "Additional absolute system directory paths to persist on `/persist`.";
      };
      files = mkOption {
        type = types.listOf (types.either types.str (types.attrsOf types.anything));
        default = [ ];
        description = "Additional absolute system file paths to persist on `/persist`.";
      };
      user = {
        directories = mkOption {
          type = types.listOf (types.either types.str (types.attrsOf types.anything));
          default = [ ];
          description = "Additional user directories relative to `$HOME` to persist on `/persist/homes/<user>`.";
        };
        files = mkOption {
          type = types.listOf (types.either types.str (types.attrsOf types.anything));
          default = [ ];
          description = "Additional user files relative to `$HOME` to persist on `/persist/homes/<user>`.";
        };
      };
    };

    extraUsers = mkOption {
      type = types.listOf extraUserSubmodule;
      default = [ ];
      description = "Additional declarative local user accounts.";
    };

    extraPackages = mkOption {
      type = types.listOf types.str;
      default = [ ];
      description = "Additional top-level nixpkgs package names to install system-wide.";
    };

    # ── Read-Only Evaluated Introspection Outputs ───────────────────────────
    stateless = {
      persistRoot = mkOption {
        type = types.str;
        default = "/persist";
        readOnly = true;
        description = "Backing persistent Btrfs mountpoint.";
      };
      resolvedSystemDirectories = mkOption {
        type = types.listOf types.str;
        internal = true;
        readOnly = true;
      };
      resolvedSystemFiles = mkOption {
        type = types.listOf types.str;
        internal = true;
        readOnly = true;
      };
      resolvedUserDirectories = mkOption {
        type = types.listOf types.str;
        internal = true;
        readOnly = true;
      };
      resolvedUserFiles = mkOption {
        type = types.listOf types.str;
        internal = true;
        readOnly = true;
      };
    };
  };
}
