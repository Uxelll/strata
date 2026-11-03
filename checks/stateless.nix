# Stateless Ephemeral Root & Selective Persistence Synthesizer Verification Check.
{ lib, strataLib, pkgs }:

let
  evalPreset = preset: extra:
    (strataLib.mkStrataSystem {
      strata = lib.recursiveUpdate {
        hostname = "strata-${preset}";
        username = "alice";
        storage.disk = "/dev/vda";
        persistence.preset = preset;
      } extra;
    }).config;

  minCfg = evalPreset "minimal" { };
  wsCfg = evalPreset "workstation" {
    persistence.directories = [ "/srv/data" ];
    persistence.files = [ "/etc/custom-token" ];
    persistence.user.directories = [ "Work" ];
    persistence.user.files = [ ".npmrc" ];
    extraUsers = [
      { username = "bob"; wheel = false; authorizedKeys = [ ]; }
    ];
  };
  devCfg = evalPreset "developer" { };

  mountWants = cfg: map (m: m.where) cfg.systemd.mounts;
  initrdMountWants = cfg: map (m: m.where) cfg.boot.initrd.systemd.mounts;

  assertions = [
    # 1. Root is ephemeral tmpfs with mode=755 and neededForBoot
    (wsCfg.fileSystems."/".fsType == "tmpfs")
    (wsCfg.fileSystems."/".neededForBoot == true)
    (builtins.elem "mode=755" wsCfg.fileSystems."/".options)

    # 2. /nix and /persist are marked neededForBoot
    (wsCfg.fileSystems."/nix".neededForBoot == true)
    (wsCfg.fileSystems."/persist".neededForBoot == true)

    # 3. Initrd binds /sysroot/var/lib/nixos and main system binds /etc/machine-id
    (builtins.elem "/sysroot/var/lib/nixos" (initrdMountWants wsCfg))
    (builtins.elem "/etc/machine-id" (mountWants wsCfg))

    # 4. System bind mounts exist for core state and custom directories
    (builtins.elem "/var/log" (mountWants wsCfg))
    (builtins.elem "/var/lib/nixos" (mountWants wsCfg))
    (builtins.elem "/srv/data" (mountWants wsCfg))
    (builtins.elem "/etc/custom-token" (mountWants wsCfg))

    # 5. Multi-user home bind mounts exist for both primary user (alice) and extraUser (bob)
    (builtins.elem "/home/alice/Documents" (mountWants wsCfg))
    (builtins.elem "/home/alice/Work" (mountWants wsCfg))
    (builtins.elem "/home/alice/.npmrc" (mountWants wsCfg))
    (builtins.elem "/home/bob/Documents" (mountWants wsCfg))

    # 6. Preset differentiation: minimal omits /var/lib/flatpak; workstation includes /var/lib/flatpak; developer includes /var/lib/containers
    (!(builtins.elem "/var/lib/flatpak" (mountWants minCfg)))
    (builtins.elem "/var/lib/flatpak" (mountWants wsCfg))
    (builtins.elem "/var/lib/containers" (mountWants devCfg))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-stateless" { } ''
  echo "PASS: Stateless ephemeral root & selective persistence synthesizer verified." > "$out"
''
