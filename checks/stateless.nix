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
    persistence.directories = [ "/srv/data" "/var/log" ];
    persistence.files = [ "/etc/custom-token" "/etc/wireguard/wg0.conf" ];
    persistence.user.directories = [ "Work" "Documents" ];
    persistence.user.files = [ ".npmrc" ];
    extraUsers = [
      { username = "bob"; wheel = false; authorizedKeys = [ ]; }
    ];
  };
  devCfg = evalPreset "developer" { };
  srvCfg = (strataLib.mkStrataSystem {
    strata = {
      hostname = "strata-server-check";
      username = "admin";
      profile = "server";
      storage.disk = "/dev/vda";
      hardware.thunderbolt = false;
    };
  }).config;
  expCfg = (strataLib.mkStrataSystem {
    strata = {
      hostname = "strata-expanded-persist";
      username = "alice";
      profile = "laptop";
      storage.disk = "/dev/vda";
      persistence.preset = "minimal";
      features = { virtualization = true; waydroid = true; scanning = true; };
      network.tailscale = true;
      security.usbGuard = true;
    };
  }).config;

  mountWants = cfg: map (m: m.where) cfg.systemd.mounts;
  initrdMountWants = cfg: map (m: m.where) cfg.boot.initrd.systemd.mounts;
  findMount = cfg: path: lib.findFirst (m: m.where == path) { wants = [ ]; requires = [ ]; after = [ ]; } cfg.systemd.mounts;
  persDoc = builtins.fromJSON wsCfg.environment.etc."strata/persistence.json".text;

  assertions = [
    # 1. Root is ephemeral tmpfs with mode=755 and neededForBoot
    (wsCfg.fileSystems."/".fsType == "tmpfs")
    (wsCfg.fileSystems."/".neededForBoot == true)
    (builtins.elem "mode=755" wsCfg.fileSystems."/".options)

    # 2. /nix and /persist are marked neededForBoot
    (wsCfg.fileSystems."/nix".neededForBoot == true)
    (wsCfg.fileSystems."/persist".neededForBoot == true)

    # 3. Initrd binds /sysroot/var/lib/nixos & /sysroot/etc/machine-id, main system binds /etc/machine-id early, and secrets is 0700
    (builtins.elem "/sysroot/var/lib/nixos" (initrdMountWants wsCfg))
    (builtins.elem "/sysroot/etc/machine-id" (initrdMountWants wsCfg))
    (builtins.elem "/etc/machine-id" (mountWants wsCfg))
    (wsCfg.system.activationScripts ? strataMachineId)
    (wsCfg.systemd.tmpfiles.settings."10-strata-stateless"."/persist/secrets".d.mode == "0700")
    (wsCfg.systemd.tmpfiles.settings."10-strata-stateless"."/persist/secrets".d.group == "root")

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

    # 7. No mount unit creates a circular ordering cycle between local-fs.target and systemd-tmpfiles-setup.service
    (builtins.all (m: !(builtins.elem "local-fs.target" (m.before or [ ]) && builtins.elem "systemd-tmpfiles-setup.service" (m.after or [ ]))) wsCfg.systemd.mounts)

    # 8. Persistence ledger JSON is exported and /etc/strata is not shadowed by a bind mount
    (wsCfg.environment.etc."strata/persistence.json".text != null)
    (!(builtins.elem "/etc/strata" (mountWants wsCfg)))

    # 9. System prep services exist before local-fs and initrd-fs bind mounts
    (wsCfg.systemd.services ? strata-stateless-prep)
    (wsCfg.boot.initrd.systemd.services ? strata-initrd-stateless-prep)

    # 10. Nested system persistence file creates intermediate parent tmpfiles rule and .zsh_history is persisted
    (wsCfg.systemd.tmpfiles.settings."10-strata-stateless" ? "/persist/etc/wireguard")
    (builtins.elem "/home/alice/.zsh_history" (mountWants wsCfg))

    # 11. Duplicate persistence declarations are deduplicated in systemd.mounts
    ((builtins.length (mountWants wsCfg)) == (builtins.length (lib.unique (mountWants wsCfg))))

    # 12. Headless server profile does not emit plasmalogin tmpfiles rules (prevents tmpfiles failure)
    (!(srvCfg.systemd.tmpfiles.settings."10-strata-stateless" ? "/var/lib/plasmalogin"))

    # 13. Live-switch user mounts order after systemd-tmpfiles-resetup.service so backing files/dirs exist before mounting
    (builtins.elem "systemd-tmpfiles-resetup.service" (lib.findFirst (m: m.where == "/home/alice/.npmrc") { after = [ ]; } wsCfg.systemd.mounts).after)

    # 14. Stage-2 early mounts (directories + inInitrd files) weakly depend (wants/after, NOT requires) on strata-stateless-prep.service to prevent cascade unmounts on switch
    (builtins.elem "strata-stateless-prep.service" (findMount wsCfg "/var/log").wants)
    (builtins.elem "strata-stateless-prep.service" (findMount wsCfg "/var/log").after)
    (!(builtins.elem "strata-stateless-prep.service" (findMount wsCfg "/var/log").requires))
    (builtins.elem "strata-stateless-prep.service" (findMount wsCfg "/etc/machine-id").wants)
    (builtins.elem "strata-stateless-prep.service" (findMount wsCfg "/etc/machine-id").after)
    (!(builtins.elem "strata-stateless-prep.service" (findMount wsCfg "/etc/machine-id").requires))
    (builtins.elem "systemd-tmpfiles-resetup.service" (findMount wsCfg "/etc/custom-token").after)
    (builtins.elem "systemd-tmpfiles-setup.service" (findMount wsCfg "/etc/custom-token").wants)
    (!(builtins.elem "systemd-tmpfiles-setup.service" (findMount wsCfg "/etc/custom-token").requires))
    (builtins.elem "systemd-tmpfiles-setup.service" (findMount wsCfg "/home/alice/Documents").wants)
    (!(builtins.elem "systemd-tmpfiles-setup.service" (findMount wsCfg "/home/alice/Documents").requires))
    (builtins.elem "systemd-tmpfiles-setup.service" (findMount wsCfg "/home/alice/.npmrc").wants)
    (!(builtins.elem "systemd-tmpfiles-setup.service" (findMount wsCfg "/home/alice/.npmrc").requires))

    # 15. User directory lists are deduplicated in both resolved state and exported persistence.json
    ((builtins.length wsCfg.strata.stateless.resolvedUserDirectories) == (builtins.length (lib.unique wsCfg.strata.stateless.resolvedUserDirectories)))
    ((builtins.length persDoc.userDirectories) == (builtins.length (lib.unique persDoc.userDirectories)))

    # 16. Feature-aware persistence for libvirt, Waydroid, Tailscale, USBGuard, Thunderbolt (boltd), and colord
    (!(builtins.elem "/var/lib/libvirt" (mountWants minCfg)))
    (!(builtins.elem "/var/lib/waydroid" (mountWants minCfg)))
    (!(builtins.elem "/var/lib/waydroid" (mountWants srvCfg)))
    (!(builtins.elem "/var/lib/tailscale" (mountWants minCfg)))
    (!(builtins.elem "/var/lib/usbguard" (mountWants minCfg)))
    (!(builtins.elem "/var/lib/boltd" (mountWants minCfg)))
    (!(builtins.elem "/var/lib/colord" (mountWants srvCfg)))
    (builtins.elem "/var/lib/libvirt" (mountWants expCfg))
    (builtins.elem "/var/lib/waydroid" (mountWants expCfg))
    (builtins.elem "/var/lib/tailscale" (mountWants expCfg))
    (builtins.elem "/var/lib/usbguard" (mountWants expCfg))
    (builtins.elem "/var/lib/boltd" (mountWants expCfg))
    (builtins.elem "/var/lib/colord" (mountWants expCfg))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-stateless" { } ''
  echo "PASS: Stateless ephemeral root & selective persistence synthesizer verified." > "$out"
''
