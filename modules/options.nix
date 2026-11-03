# StrataOS Declarative Option Hierarchy (`strata.*`).
# Supports both structured Schema v2 domains (`storage.*`, `hardware.*`, `security.*`,
# `features.*`, `network.*`, `performance.*`, `persistence.*`, `desktop.*`, `theme.*`)
# and top-level shorthand keys (`disk`, `encryption`, `gpu`, `kernel`, `gaming`, `ssh`, etc.)
# for concise Nix overrides and preseed compatibility.
{ config, lib, ... }:

let
  inherit (lib) mkOption mkEnableOption types;
  contract = import ./contract.nix;
  cfg = config.strata;

  mkToggle = desc: defaultVal: mkOption {
    type = types.either types.bool (types.submodule {
      options.enable = mkEnableOption desc;
    });
    default = { enable = defaultVal; };
    apply = x: if builtins.isBool x then { enable = x; } else x;
    description = "Toggle ${desc} (accepts boolean or { enable = bool; }).";
  };

  sshSubmodule = types.submodule {
    options = {
      enable = mkEnableOption "OpenSSH server daemon";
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
      description = "Manifest schema version (current: 2, supports 1 and 2).";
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
        type = types.enum [ "standard" "reduced-motion" "stock" "low-motion" ];
        default = "standard";
        apply = x: if x == "stock" then "standard" else if x == "low-motion" then "reduced-motion" else x;
        description = "Desktop motion and compositor effects preset.";
      };
      monitors = mkOption {
        type = types.listOf monitorSubmodule;
        default = cfg.monitors;
        defaultText = lib.literalExpression "config.strata.monitors";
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
        default = cfg.gpu;
        defaultText = lib.literalExpression "config.strata.gpu";
        description = "Detected GPU vendors (intel, amd, nvidia).";
      };
      nvidiaOpen = mkOption {
        type = types.bool;
        default = cfg.nvidiaOpen;
        defaultText = lib.literalExpression "config.strata.nvidiaOpen";
        description = "Use NVIDIA open-source kernel modules (Turing/RTX 20xx and newer).";
      };
      prime = {
        intelBusId = mkOption { type = types.nullOr types.str; default = cfg.prime.intelBusId; };
        amdgpuBusId = mkOption { type = types.nullOr types.str; default = cfg.prime.amdgpuBusId; };
        nvidiaBusId = mkOption { type = types.nullOr types.str; default = cfg.prime.nvidiaBusId; };
      };
      virtualization = mkOption {
        type = types.enum contract.virtualizationTypes;
        default = cfg.virtualization;
        defaultText = lib.literalExpression "config.strata.virtualization";
        description = "Hypervisor guest integration profile.";
      };
      kernel = mkOption {
        type = types.nullOr (types.enum contract.kernels);
        default = cfg.kernel;
        defaultText = lib.literalExpression "config.strata.kernel";
        apply = x: if x == null then "latest" else x;
        description = "Kernel track (`latest` mainline or `lts` long-term support).";
      };
      fwupd = mkOption {
        type = types.bool;
        default = true;
        description = "Enable LVFS firmware update service (`fwupd`).";
      };
    };

    storage = {
      disk = mkOption {
        type = types.nullOr types.str;
        default = cfg.disk;
        defaultText = lib.literalExpression "config.strata.disk";
        description = "Target whole-disk block device path (e.g. /dev/nvme0n1 or /dev/vda).";
      };
      encryption = mkOption {
        type = types.bool;
        default = cfg.encryption;
        defaultText = lib.literalExpression "config.strata.encryption";
        description = "Enable LUKS2 full-disk encryption with Argon2id.";
      };
      luksKeyFile = mkOption {
        type = types.nullOr types.str;
        default = cfg.luksKeyFile;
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
      ssh = mkOption {
        type = types.either types.bool sshSubmodule;
        default = cfg.ssh;
        defaultText = lib.literalExpression "config.strata.ssh";
        apply = x: if builtins.isBool x
          then { enable = x; authorizedKeys = [ ]; passwordAuthentication = true; }
          else x;
        description = "OpenSSH daemon configuration with lockout prevention and fail2ban.";
      };
    };

    features = {
      gaming = mkOption {
        type = types.bool;
        default = cfg.gaming.enable or (cfg.profile == "gaming");
        description = "Enable Steam, Proton/Wine ntsync, 32-bit graphics/audio, and gaming sysctl tuning.";
      };
      containers = mkOption {
        type = types.bool;
        default = cfg.containers.enable;
        description = "Enable Podman rootless/rootful container runtime with Docker CLI compatibility.";
      };
      flatpak = mkOption {
        type = types.bool;
        default = cfg.flatpak.enable;
        description = "Enable sandboxed Flatpak desktop application support with XDG portals.";
      };
      printing = mkOption {
        type = types.bool;
        default = cfg.printing.enable;
        description = "Enable CUPS printing subsystem with Gutenprint drivers.";
      };
      bluetooth = mkOption {
        type = types.bool;
        default = cfg.bluetooth.enable;
        description = "Enable BlueZ Bluetooth stack.";
      };
      shell = mkOption {
        type = types.bool;
        default = cfg.shell.enable;
        description = "Enable curated Zsh/Bash aliases and history ergonomics.";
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
    };

    persistence = {
      preset = mkOption {
        type = types.enum contract.persistencePresets;
        default =
          if cfg.persistenceProfile == "standard" then "developer"
          else if cfg.persistenceProfile == "minimal" then "minimal"
          else "workstation";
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

    # ── Top-level Shorthand / Schema v1 Compatibility Aliases ───────────────
    disk = mkOption { type = types.nullOr types.str; default = null; description = "Shorthand alias for `strata.storage.disk`."; };
    encryption = mkOption { type = types.bool; default = false; description = "Shorthand alias for `strata.storage.encryption`."; };
    luksKeyFile = mkOption { type = types.nullOr types.str; default = null; internal = true; };
    gpu = mkOption { type = types.listOf (types.enum contract.gpuVendors); default = [ ]; description = "Shorthand alias for `strata.hardware.gpu`."; };
    nvidiaOpen = mkOption { type = types.bool; default = true; description = "Shorthand alias for `strata.hardware.nvidiaOpen`."; };
    prime = {
      intelBusId = mkOption { type = types.nullOr types.str; default = null; };
      amdgpuBusId = mkOption { type = types.nullOr types.str; default = null; };
      nvidiaBusId = mkOption { type = types.nullOr types.str; default = null; };
    };
    monitors = mkOption { type = types.listOf monitorSubmodule; default = [ ]; description = "Shorthand alias for `strata.desktop.monitors`."; };
    virtualization = mkOption { type = types.enum contract.virtualizationTypes; default = "none"; description = "Shorthand alias for `strata.hardware.virtualization`."; };
    kernel = mkOption {
      type = types.nullOr (types.enum contract.kernels);
      default = "latest";
      apply = x: if x == null then "latest" else x;
      description = "Shorthand alias for `strata.hardware.kernel`.";
    };
    ssh = mkOption {
      type = types.either types.bool sshSubmodule;
      default = { enable = false; authorizedKeys = [ ]; passwordAuthentication = true; };
      apply = x: if builtins.isBool x
        then { enable = x; authorizedKeys = [ ]; passwordAuthentication = true; }
        else x;
      description = "Shorthand alias for `strata.security.ssh`.";
    };
    gaming = mkToggle "Steam and gaming stack" false;
    containers = mkToggle "Podman container stack" false;
    flatpak = mkToggle "Flatpak sandboxed desktop applications" true;
    printing = mkToggle "CUPS printing subsystem" false;
    bluetooth = mkToggle "Bluetooth subsystem" true;
    shell = mkToggle "curated shell defaults" true;
    persistenceProfile = mkOption {
      type = types.nullOr (types.enum [ "minimal" "workstation" "standard" "developer" ]);
      default = null;
      description = "Shorthand alias for `strata.persistence.preset`.";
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
