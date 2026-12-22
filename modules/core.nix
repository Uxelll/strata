# StrataOS Base System, Eval-Time Contract Assertions, Users, and Core Subsystems.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  contract = import ./contract.nix;

  pathOf = item: if builtins.isString item then item else item.directory or item.file;
  sysDirPaths = map pathOf cfg.persistence.directories;
  sysFilePaths = map pathOf cfg.persistence.files;
  userDirPaths = map pathOf cfg.persistence.user.directories;
  userFilePaths = map pathOf cfg.persistence.user.files;
  sysPersistPaths = sysDirPaths ++ sysFilePaths;
  userPersistPaths = userDirPaths ++ userFilePaths;
  overlappingSysPersist = builtins.filter
    (p: builtins.elem p cfg.stateless.resolvedSystemFiles)
    cfg.stateless.resolvedSystemDirectories;
  overlappingUserPersist = builtins.filter
    (p: builtins.elem p cfg.stateless.resolvedUserFiles)
    cfg.stateless.resolvedUserDirectories;

  hasSafePath = p:
    p != ""
    && !(lib.hasInfix ".." p)
    && !(lib.hasInfix "//" p)
    && !(lib.hasInfix "\n" p)
    && !(lib.hasSuffix "/" p);

  isAbsPath = p:
    hasSafePath p
    && lib.hasPrefix "/" p
    && p != "/"
    && p != "/persist"
    && !(lib.hasPrefix "/persist/" p)
    && p != "/nix"
    && !(lib.hasPrefix "/nix/" p)
    && p != "/etc/strata"
    && !(lib.hasPrefix "/etc/strata/" p)
    && builtins.all (seg: seg != "" && seg != "." && seg != "..") (lib.tail (lib.splitString "/" p));

  isRelPath = p:
    hasSafePath p
    && !(lib.hasPrefix "/" p)
    && builtins.all (seg: seg != "" && seg != "." && seg != "..") (lib.splitString "/" p);

  validBusId = id: id == null || builtins.match contract.pciBusIdRegex id != null;

  noQuotes = s:
    !(lib.hasInfix "\"" s)
    && !(lib.hasInfix "'" s)
    && !(lib.hasInfix "\\" s)
    && !(lib.hasInfix "\n" s);

  pkgAttrPath = p: lib.splitString "." p;
  hasValidPkg = p:
    let path = pkgAttrPath p; in
    builtins.all (s: s != "") path
    && lib.hasAttrByPath path pkgs
    && lib.isDerivation (lib.getAttrFromPath path pkgs);

  # One evaluated inventory drives both explicit packages and desktop provenance.
  group = reason: names: lib.genAttrs names (_: reason);
  desktop = cfg.desktop.enable;
  standard = cfg.edition != "origin";
  suite = config.programs.strataSuite;
  explicit =
    group "Core Base" [ "git" "curl" "unzip" "zip" "file" "pciutils" "usbutils" "lm_sensors" ]
    // group "Standard tools" (lib.optionals standard [ "wget" "btop" "fastfetch" "ripgrep" "fd" "tree" "neovim" ])
    // group "Desktop" (lib.optionals desktop [ "kitty" "firefox" "pipewire.jack" "wl-clipboard" ])
    // group "Plasma" (lib.optionals (desktop && cfg.desktop.environment == "plasma")
      [ "kdePackages.dolphin" "kdePackages.ark" "kdePackages.spectacle" ])
    // group "Desktop extras" (lib.optionals (desktop && suite.extras) [ "mpv" "imv" "fzf" "playerctl" ])
    // group "Project environments" (lib.optional (desktop && suite.projectTools) "devenv")
    // group "Containers" (lib.optional cfg.features.containers "distrobox")
    // group "Scanning" (lib.optional (cfg.features.scanning && desktop) "kdePackages.skanpage");
  inventory = explicit // group "Login shell" [ "zsh" ]
    // group "Project environments" (lib.optional (desktop && suite.projectTools) "direnv")
    // group "Gaming" (lib.optionals cfg.features.gaming [ "steam" "gamescope" ])
    // group "Containers" (lib.optional cfg.features.containers "podman")
    // group "Virtualization" (lib.optionals cfg.features.virtualization
      ([ "qemu_kvm" ] ++ lib.optional desktop "virt-manager"))
    // group "Waydroid" (lib.optional (desktop && cfg.features.waydroid) "waydroid")
    // group "Flatpak" (lib.optional (desktop && cfg.features.flatpak) "flatpak");

  invalidPackages = builtins.filter (p: !(hasValidPkg p)) cfg.extraPackages;

  systemAccountNames = builtins.attrNames (
    lib.filterAttrs (_: u: !(u.isNormalUser or false)) config.users.users
  );

  allDeclaredUsernames = [ cfg.username ] ++ map (u: u.username) cfg.extraUsers;
  uniqueExtraUsers = builtins.foldl' (acc: u:
    if u.username == cfg.username || builtins.any (x: x.username == u.username) acc
    then acc
    else acc ++ [ u ]
  ) [ ] cfg.extraUsers;
  collidingUsers = builtins.filter
    (u: builtins.elem u contract.username.reserved || builtins.elem u systemAccountNames)
    allDeclaredUsernames;

  fmtLocale = if cfg.formatsLocale != null then cfg.formatsLocale else cfg.locale;
in
{
  config = {
    nixpkgs.overlays = lib.optional (cfg.tack.enabled && cfg.tack.pins != { })
      ((import ../nix/tack-pins.nix { inherit lib; }).selectedOverlay cfg.tack.pins);
    assertions = [
      {
        assertion = cfg.schemaVersion == contract.schemaVersion;
        message = "strata.schemaVersion must be ${toString contract.schemaVersion} (got ${toString cfg.schemaVersion}).";
      }
      {
        assertion =
          cfg.storage.disk != null
          && builtins.match "^/dev/[A-Za-z0-9_./-]+$" cfg.storage.disk != null
          && !(lib.hasInfix ".." cfg.storage.disk)
          && !(lib.hasInfix "//" cfg.storage.disk);
        message = "strata.storage.disk must be set to a valid block device path under /dev/ (e.g. /dev/nvme0n1 or /dev/vda).";
      }
      {
        assertion = collidingUsers == [ ];
        message = "strata.username / strata.extraUsers cannot use reserved or system account names: ${lib.concatStringsSep ", " collidingUsers}.";
      }
      {
        assertion = builtins.length allDeclaredUsernames == builtins.length (lib.unique allDeclaredUsernames);
        message = "Duplicate usernames declared across strata.username and strata.extraUsers.";
      }
      {
        assertion =
          cfg.timezone != ""
          && !(lib.hasPrefix "/" cfg.timezone)
          && !(lib.hasInfix ".." cfg.timezone)
          && builtins.match "^(UTC|GMT|Etc/[A-Za-z0-9_+-]+|(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific)/[A-Za-z0-9_+-]+(/[A-Za-z0-9_+-]+)?)$" cfg.timezone != null;
        message = "strata.timezone '${cfg.timezone}' is not a valid IANA timezone identifier.";
      }
      {
        assertion =
          validBusId cfg.hardware.prime.intelBusId
          && validBusId cfg.hardware.prime.amdgpuBusId
          && validBusId cfg.hardware.prime.nvidiaBusId;
        message = "strata.hardware.prime.*BusId must match decimal format 'PCI:bus:device:function' (e.g. PCI:0:2:0).";
      }
      {
        assertion = builtins.all isAbsPath sysPersistPaths;
        message = "strata.persistence.{directories,files} entries must be non-empty absolute paths without '..'.";
      }
      {
        assertion = builtins.all isRelPath userPersistPaths;
        message = "strata.persistence.user.{directories,files} entries must be non-empty paths relative to $HOME without leading '/' or '..'.";
      }
      {
        assertion = overlappingSysPersist == [ ];
        message = "strata.persistence.{directories,files} cannot declare a built-in or custom system path as both a directory and a file: ${lib.concatStringsSep ", " overlappingSysPersist}.";
      }
      {
        assertion = overlappingUserPersist == [ ];
        message = "strata.persistence.user.{directories,files} cannot declare a built-in or custom user path as both a directory and a file: ${lib.concatStringsSep ", " overlappingUserPersist}.";
      }
      {
        assertion =
          noQuotes cfg.keyboard.layout
          && noQuotes cfg.keyboard.variant
          && noQuotes cfg.keyboard.options;
        message = "strata.keyboard.{layout,variant,options} must not contain quotes, backslashes, or newlines.";
      }
      {
        assertion = invalidPackages == [ ];
        message = "strata.extraPackages contains unknown or non-package attributes: ${lib.concatStringsSep ", " invalidPackages}.";
      }
    ];

    # ── OS Identity ─────────────────────────────────────────────────────────
    system.nixos.distroName = lib.mkDefault "StrataOS";
    system.nixos.distroId = lib.mkDefault "strata";
    system.stateVersion = "26.05";

    # ── Nix Store & Daemon Architecture ─────────────────────────────────────
    nix = {
      settings = {
        experimental-features = [ "nix-command" "flakes" ];
        auto-optimise-store = true;
        build-dir = "/nix/var/nix/builds";
        max-jobs = "auto";
        download-buffer-size = 67108864; # 64 MiB
        min-free = 1073741824; # 1 GiB
        max-free = 5368709120; # 5 GiB
      };
    };

    # Bound persistent journald disk usage to keep /var/log predictable on /persist.
    services.journald.settings.Journal = {
      SystemMaxUse = "500M";
      MaxRetentionSec = "14day";
    };

    # ── Bootloader, Initrd & Kernel Selection ───────────────────────────────
    boot = {
      loader = {
        systemd-boot = {
          enable = true;
          configurationLimit = 10;
          editor = false;
        };
        efi.canTouchEfiVariables = true;
        timeout = 2;
      };

      initrd = {
        availableKernelModules = [
          "xhci_pci"
          "ahci"
          "nvme"
          "usbhid"
          "usb_storage"
          "sd_mod"
          "virtio_pci"
          "virtio_blk"
          "virtio_scsi"
        ];
      };

      kernelPackages =
        if cfg.hardware.kernel == "lts"
        then pkgs.linuxPackages
        else pkgs.linuxPackages_latest;

      kernelModules = lib.optional cfg.features.gaming "ntsync";

      kernel.sysctl = lib.mkIf (cfg.features.gaming || cfg.performance.tuning) {
        "vm.max_map_count" = 2147483642;
      };

      tmp = {
        useTmpfs = true;
        tmpfsSize = cfg.storage.tmpfsTmpSize;
        cleanOnBoot = true;
      };
    };

    # ── Localization, Time & Keyboard ───────────────────────────────────────
    networking.hostName = cfg.hostname;
    time.timeZone = cfg.timezone;

    i18n = {
      defaultLocale = cfg.locale;
      extraLocaleSettings = {
        LC_ADDRESS = fmtLocale;
        LC_IDENTIFICATION = fmtLocale;
        LC_MEASUREMENT = fmtLocale;
        LC_MONETARY = fmtLocale;
        LC_NAME = fmtLocale;
        LC_NUMERIC = fmtLocale;
        LC_PAPER = fmtLocale;
        LC_TELEPHONE = fmtLocale;
        LC_TIME = fmtLocale;
      };
    };

    services.xserver.xkb = {
      layout = cfg.keyboard.layout;
      variant = cfg.keyboard.variant;
      options = cfg.keyboard.options;
    };
    console.useXkbConfig = true;

    # ── Immutable Declarative User Management ───────────────────────────────
    users.mutableUsers = false;

    users.users = lib.mkMerge ([
      {
        root.hashedPassword = "!";
      }
      {
        ${cfg.username} = {
          isNormalUser = true;
          description = cfg.username;
          home = "/home/${cfg.username}";
          createHome = true;
          shell = pkgs.zsh;
          hashedPasswordFile = "${cfg.stateless.persistRoot}/secrets/${cfg.username}.passwd";
          extraGroups = lib.unique ([ "wheel" "networkmanager" "video" "audio" "input" ]
            ++ lib.optional cfg.features.containers "podman"
            ++ lib.optionals cfg.features.virtualization [ "libvirtd" "kvm" ]
            ++ lib.optional (cfg.features.printing || cfg.features.scanning) "lp"
            ++ lib.optional cfg.features.scanning "scanner"
            ++ lib.optional cfg.storage.tpm2Unlock "tss");
          openssh.authorizedKeys.keys = cfg.security.ssh.authorizedKeys;
        };
      }
    ] ++ map (u: {
      ${u.username} = {
        isNormalUser = true;
        description = u.username;
        home = "/home/${u.username}";
        createHome = true;
        shell = pkgs.zsh;
        hashedPasswordFile = "${cfg.stateless.persistRoot}/secrets/${u.username}.passwd";
        extraGroups = lib.unique ([ "networkmanager" "video" "audio" "input" ]
          ++ lib.optional u.wheel "wheel"
          ++ lib.optional cfg.features.containers "podman"
          ++ lib.optionals cfg.features.virtualization [ "libvirtd" "kvm" ]
          ++ lib.optional (cfg.features.printing || cfg.features.scanning) "lp"
          ++ lib.optional cfg.features.scanning "scanner");
        openssh.authorizedKeys.keys = u.authorizedKeys;
      };
    }) uniqueExtraUsers);

    # ── Feature Subsystems ──────────────────────────────────────────────────
    # ── Interactive Shell (Zsh): completion, suggestions & syntax colors ────
    programs.zsh = {
      enable = true;
      enableCompletion = true;
      enableBashCompletion = true;
      histSize = 100000;
      setOptions = [
        "HIST_IGNORE_DUPS"
        "SHARE_HISTORY"
        "HIST_IGNORE_SPACE"
        "HIST_REDUCE_BLANKS"
        "HIST_FCNTL_LOCK"
      ];
      autosuggestions = {
        enable = true;
        strategy = [ "history" "match_prev_cmd" ];
      };
      syntaxHighlighting = {
        enable = true;
        highlighters = [ "main" "brackets" "cursor" ];
      };
      interactiveShellInit = ''
        # Case-insensitive, menu-driven completion for typed commands and paths.
        zstyle ':completion:*' matcher-list 'm:{a-zA-Z}={A-Za-z}'
        zstyle ':completion:*' menu select
        setopt AUTO_MENU COMPLETE_IN_WORD
      '';
    };

    environment.shellAliases = lib.mkIf cfg.features.shell ({
      ll = "ls -lah --color=auto";
      la = "ls -A --color=auto";
    } // lib.optionalAttrs cfg.desktop.enable {
      strata-app = "strata-desktop";
    });

    programs.steam = lib.mkIf cfg.features.gaming {
      enable = true;
      remotePlay.openFirewall = true;
      dedicatedServer.openFirewall = true;
      gamescopeSession.enable = true;
    };

    virtualisation.podman = lib.mkIf cfg.features.containers {
      enable = true;
      dockerCompat = true;
      defaultNetwork.settings.dns_enabled = true;
    };

    services.printing = lib.mkIf cfg.features.printing {
      enable = true;
      drivers = [ pkgs.gutenprint ];
    };

    virtualisation.libvirtd = lib.mkIf cfg.features.virtualization {
      enable = true;
      qemu = {
        package = pkgs.qemu_kvm;
        swtpm.enable = true;
      };
    };
    programs.virt-manager.enable = lib.mkIf (cfg.features.virtualization && cfg.desktop.enable) true;
    virtualisation.spiceUSBRedirection.enable = lib.mkIf (cfg.features.virtualization && cfg.desktop.enable) true;

    programs.nix-ld = lib.mkIf cfg.features.nixLd {
      enable = true;
      libraries = with pkgs; [
        stdenv.cc.cc
        zlib
        zstd
        openssl
        curl
        fuse3
        libGL
      ];
    };

    hardware.sane = lib.mkIf cfg.features.scanning {
      enable = true;
      extraBackends = [ pkgs.sane-airscan ];
    };
    services.udev.packages = lib.optional cfg.features.scanning pkgs.sane-airscan;

    # ── Base System Utilities ───────────────────────────────────────────────
    environment.etc."strata/builtins.json".text = builtins.toJSON inventory;
    environment.systemPackages = map (p: lib.getAttrFromPath (pkgAttrPath p) pkgs)
      (builtins.attrNames explicit ++ lib.unique (builtins.filter
        (p: !(builtins.hasAttr p inventory) && hasValidPkg p) cfg.extraPackages));
  };
}
