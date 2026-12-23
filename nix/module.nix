{ config, lib, pkgs, utils, ... }:
let
  cfg = config.ebb;
  state = import ./state.nix { inherit config lib; };
  inherit (lib) mkOption types;

  bare = lib.removeSuffix "/";
  forgotten = map bare cfg.forget;
  list = name: lines: pkgs.writeText "ebb-${name}" (lib.concatLines lines);
  rules = {
    keep = list "keep" (lib.filter (p: !lib.elem (bare p) forgotten) (lib.unique (state.keep ++ cfg.keep)));
    ignore = list "ignore" (lib.unique (state.ignore ++ cfg.ignore));
  };
  paths = description: example: mkOption {
    type = types.listOf (types.strMatching "/[^\n]+");
    default = [ ];
    inherit description example;
  };
  device = "${utils.escapeSystemdPath cfg.device}.device";
  tools = [ cfg.package pkgs.btrfs-progs pkgs.coreutils pkgs.util-linux ];
in
{
  options.ebb = {
    enable = lib.mkEnableOption "a root filesystem that starts fresh on every boot";

    package = mkOption {
      type = types.package;
      default = pkgs.callPackage ./package.nix { };
      defaultText = lib.literalMD "the `ebb` package of this repository";
      description = "The ebb program.";
    };

    device = mkOption {
      type = types.path;
      default = "/dev/disk/by-label/ebb";
      description = "The btrfs filesystem, as created by the installer.";
    };

    keep = paths ''
      Paths to keep in addition to the ones found from enabled services and the
      ones added with `ebb keep`. End directories with a slash to have them
      created if they are missing.
    '' [ "/var/lib/my-app/" "/etc/my-app.conf" ];

    forget = paths ''
      Paths that would be kept because of an enabled service, but should not be.
    '' [ "/home" ];

    ignore = paths ''
      Paths to leave out of the drift list. `*` matches within a name.
    '' [ "/home/*/Downloads" ];

    history = {
      days = mkOption {
        type = types.ints.unsigned;
        default = 30;
        description = ''
          How long old roots and snapshots stay. The newest three of each always
          stay. When less than 10% of the disk is free, older ones go early.
        '';
      };
      snapshots = mkOption {
        type = types.str;
        default = "daily";
        description = "When to take snapshots, as a systemd calendar expression.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = !config.system.etc.overlay.enable;
        message = "ebb does not work with system.etc.overlay.enable";
      }
    ];

    fileSystems = import ./filesystems.nix cfg.device;
    environment.systemPackages = [ cfg.package ];
    environment.etc."ebb/keep".source = rules.keep;
    environment.etc."ebb/ignore".source = rules.ignore;

    boot.initrd = {
      supportedFilesystems.btrfs = true;
      systemd = {
        initrdBin = tools;
        contents."/etc/ebb/keep".source = rules.keep;
        contents."/etc/ebb/ignore".source = rules.ignore;

        services.ebb-turn = {
          description = "Start with a fresh root";
          requiredBy = [ "sysroot.mount" ];
          before = [ "sysroot.mount" ];
          requires = [ device ];
          # A machine waking from hibernation must find its root untouched. On a
          # successful resume the initrd never gets past this unit.
          after = [ device "systemd-hibernate-resume.service" ];
          unitConfig = {
            DefaultDependencies = false;
            # The initrd reloads its units along the way, and a unit that has
            # finished could be started again. Turning a root that is in use
            # would file the running system away as history.
            ConditionPathIsMountPoint = "!/sysroot";
          };
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
          };
          script = ''
            pool=/run/ebb-pool
            mkdir -p $pool
            mount -t btrfs -o subvolid=5 ${lib.escapeShellArg cfg.device} $pool
            # If this fails and the old root is still there, use it once more.
            ebb boot turn $pool /etc/ebb || [ -d $pool/root ]
            umount $pool
          '';
        };

        services.ebb-bind = {
          description = "Connect the kept directories";
          wantedBy = [ "initrd.target" ];
          after = [ "initrd-fs.target" ];
          before = [ "initrd.target" "initrd-nixos-activation.service" "initrd-switch-root.target" ];
          unitConfig = {
            DefaultDependencies = false;
            RequiresMountsFor = [ "/sysroot" "/sysroot/keep" ];
          };
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
          };
          script = "ebb boot bind /sysroot /etc/ebb";
        };
      };
    };

    systemd.services.ebb-snapshot = {
      description = "Snapshot what is kept, and remove old history";
      path = tools;
      startAt = cfg.history.snapshots;
      unitConfig.RequiresMountsFor = [ "/keep" "/.ebb" ];
      serviceConfig = {
        Type = "oneshot";
        IOSchedulingClass = "idle";
      };
      script = ''
        ebb snap scheduled
        ebb tidy --days ${toString cfg.history.days}
      '';
    };
    systemd.timers.ebb-snapshot.timerConfig.Persistent = true;

    # A way back from every configuration change, however it is applied.
    system.preSwitchChecks.ebb-snapshot = ''
      # Not while installing, when there is no past to go back to.
      if [ -d /.ebb/keep ] && [ "''${2-}" != dry-activate ]; then
        PATH=${lib.makeBinPath tools}:$PATH ebb snap "before ''${2-}" \
          || echo "ebb: no snapshot was taken"
      fi
    '';

    # On btrfs, tmpfiles would make some directories subvolumes. Those can't be
    # moved or copied along with the root like normal directories.
    systemd.services.systemd-tmpfiles-setup.environment.SYSTEMD_TMPFILES_FORCE_SUBVOL = "0";
    systemd.services.systemd-tmpfiles-resetup.environment.SYSTEMD_TMPFILES_FORCE_SUBVOL = "0";
  };
}
