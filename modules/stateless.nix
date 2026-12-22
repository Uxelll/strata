# StrataOS Native Stateless Root & Selective Persistence Synthesizer (`modules/stateless.nix`).
#
# Replaces external `nix-community/preservation` and its broken NixOS 26.11 shims
# with a first-principles, zero-dependency, pure-Nix state projection engine.
#
# Architecture:
#   - `/` is an ephemeral tmpfs wiped on every reboot.
#   - `/persist` holds all explicitly declared state across 3 domains:
#       1. `/persist/system/...`  -> bind-mounted to `/etc/...`, `/var/...`
#       2. `/persist/secrets/...` -> mode 0700 root:root password & key store
#       3. `/persist/homes/<user>/...` -> bind-mounted into `/home/<user>/...`
#   - Generates deterministic `systemd.mounts`, `boot.initrd.systemd.mounts`,
#     and `systemd.tmpfiles.settings.strata-stateless` rules with zero IFD.
{ config, lib, ... }:

let
  cfg = config.strata;
  persistRoot = cfg.stateless.persistRoot;
  p = cfg.persistence;

  shaderCachePaths = [
    ".cache/nvidia"
    ".cache/mesa_shader_cache"
    ".cache/mesa_shader_cache_db"
    ".cache/dxvk"
    ".cache/vkd3d"
    ".cache/vkd3d-proton"
  ];

  # Normalize string or attrset directory specification:
  normSysDir = item:
    if builtins.isString item then {
      directory = item;
      user = "root";
      group = "root";
      mode = "0755";
      inInitrd = false;
    } else {
      directory = item.directory;
      user = item.user or "root";
      group = item.group or "root";
      mode = item.mode or "0755";
      inInitrd = item.inInitrd or false;
    };

  normSysFile = item:
    if builtins.isString item then {
      file = item;
      user = "root";
      group = "root";
      mode = "0644";
      inInitrd = false;
    } else {
      file = item.file;
      user = item.user or "root";
      group = item.group or "root";
      mode = item.mode or "0644";
      inInitrd = item.inInitrd or false;
    };

  normUserDir = username: item:
    let
      rel = if builtins.isString item then item else item.directory;
      mode = if builtins.isString item then "0755" else (item.mode or "0755");
    in {
      inherit rel mode username;
      target = "/home/${username}/${rel}";
      source = "${persistRoot}/homes/${username}/${rel}";
    };

  normUserFile = username: item:
    let
      rel = if builtins.isString item then item else item.file;
      mode = if builtins.isString item then "0644" else (item.mode or "0644");
    in {
      inherit rel mode username;
      target = "/home/${username}/${rel}";
      source = "${persistRoot}/homes/${username}/${rel}";
    };

  developerDirs = lib.optionals (p.preset == "developer" || cfg.features.containers) [
    "/var/lib/containers"
    "/var/lib/docker"
  ];

  libvirtDirs = lib.optionals (p.preset == "developer" || cfg.features.virtualization) [
    "/var/lib/libvirt"
  ];

  waydroidDirs = lib.optionals (cfg.desktop.enable && cfg.features.waydroid) [
    "/var/lib/waydroid"
  ];

  tailscaleDirs = lib.optionals cfg.network.tailscale [
    { directory = "/var/lib/tailscale"; mode = "0700"; }
  ];

  chronyDirs = lib.optionals cfg.network.nts [
    { directory = "/var/lib/chrony"; user = "chrony"; group = "chrony"; mode = "0750"; }
  ];

  usbGuardDirs = lib.optionals cfg.security.usbGuard [
    { directory = "/var/lib/usbguard"; mode = "0700"; }
  ];

  thunderboltDirs = lib.optionals cfg.hardware.thunderbolt [
    { directory = "/var/lib/boltd"; mode = "0700"; }
  ];

  colordDirs = lib.optionals (cfg.desktop.enable || cfg.features.printing || cfg.features.scanning) [
    { directory = "/var/lib/colord"; user = "colord"; group = "colord"; mode = "0755"; }
  ];

  workstationDirs = lib.optionals (p.preset == "workstation" || p.preset == "developer") [
    "/var/lib/flatpak"
    "/var/lib/fwupd"
  ];

  printingDirs = lib.optionals cfg.features.printing [
    "/var/lib/cups"
    "/var/spool/cups"
  ];

  plasmaLoginDirs = lib.optionals config.services.displayManager.plasma-login-manager.enable [
    { directory = "/var/lib/plasmalogin"; user = "plasmalogin"; group = "plasmalogin"; mode = "0750"; }
  ];

  baseSystemDirs = [
    "/etc/nixos"
    "/var/log"
    { directory = "/var/lib/nixos"; inInitrd = true; }
    "/var/lib/systemd/timers"
    "/var/lib/systemd/backlight"
    "/var/lib/systemd/rfkill"
    "/var/lib/systemd/coredump"
    { directory = "/var/lib/bluetooth"; mode = "0700"; }
    "/var/lib/NetworkManager"
    { directory = "/etc/NetworkManager/system-connections"; mode = "0700"; }
    "/var/lib/upower"
    "/var/lib/power-profiles-daemon"
    "/var/lib/AccountsService"
  ]
  ++ plasmaLoginDirs
  ++ workstationDirs
  ++ developerDirs
  ++ libvirtDirs
  ++ waydroidDirs
  ++ tailscaleDirs
  ++ chronyDirs
  ++ usbGuardDirs
  ++ thunderboltDirs
  ++ colordDirs
  ++ printingDirs
  ++ p.directories;

  baseSystemFiles = [
    { file = "/etc/machine-id"; mode = "0444"; inInitrd = true; }
  ] ++ p.files;

  baseUserDirs = [
    "Desktop"
    "Documents"
    "Downloads"
    "Music"
    "Pictures"
    "Videos"
    "Projects"
    ".config"
    ".local/share"
    ".local/state"
    ".local/bin"
    { directory = ".ssh"; mode = "0700"; }
    { directory = ".gnupg"; mode = "0700"; }
  ] ++ shaderCachePaths ++ p.user.directories;

  baseUserFiles = [
    ".bash_history"
    ".zsh_history"
    ".bashrc"
    ".profile"
    ".zshrc"
    ".zprofile"
    ".zshenv"
    ".zlogin"
    ".zlogout"
  ] ++ p.user.files;

  dedupBy = keyFn: items:
    (lib.foldl' (acc: item:
      let k = keyFn item; in
      if acc.seen ? ${k} then acc
      else { seen = acc.seen // { ${k} = true; }; list = acc.list ++ [ item ]; }
    ) { seen = { }; list = [ ]; } items).list;

  allSysDirs = dedupBy (d: d.directory) (map normSysDir baseSystemDirs);
  allSysFiles = dedupBy (f: f.file) (map normSysFile baseSystemFiles);

  allUsers = lib.unique ([ cfg.username ] ++ map (u: u.username) cfg.extraUsers);
  allUserDirs = dedupBy (d: d.target) (lib.concatMap (u: map (normUserDir u) baseUserDirs) allUsers);
  allUserFiles = dedupBy (f: f.target) (lib.concatMap (u: map (normUserFile u) baseUserFiles) allUsers);

  # Helper to get all parent relative directories (e.g. ".local/share" -> [".local"])
  parentPaths = relPath:
    let
      parts = lib.init (lib.splitString "/" relPath);
    in
    lib.genList (i: lib.concatStringsSep "/" (lib.take (i + 1) parts)) (builtins.length parts);

  # Helper to get all parent absolute directories (e.g. "/etc/wireguard/wg0.conf" -> ["/etc" "/etc/wireguard"])
  absParentPaths = absPath:
    let
      trimmed = lib.removePrefix "/" absPath;
      parts = lib.init (lib.splitString "/" trimmed);
    in
    lib.genList (i: "/" + lib.concatStringsSep "/" (lib.take (i + 1) parts)) (builtins.length parts);

  mkSysDirMount = d: {
    where = d.directory;
    what = "${persistRoot}${d.directory}";
    type = "none";
    options = "bind,X-mount.mkdir";
    wantedBy = [ "local-fs.target" ];
    before = [ "local-fs.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" "strata-stateless-prep.service" ];
    requires = [ "persist.mount" ];
    wants = [ "strata-stateless-prep.service" ];
  };

  mkInitrdSysDirMount = d: {
    where = "/sysroot${d.directory}";
    what = "/sysroot${persistRoot}${d.directory}";
    type = "none";
    options = "bind,X-mount.mkdir";
    wantedBy = [ "initrd-fs.target" ];
    before = [ "initrd-fs.target" ];
    after = [ "sysroot-persist.mount" "strata-initrd-stateless-prep.service" ];
    requires = [ "sysroot-persist.mount" "strata-initrd-stateless-prep.service" ];
    unitConfig.DefaultDependencies = false;
  };

  mkInitrdSysFileMount = f: {
    where = "/sysroot${f.file}";
    what = "/sysroot${persistRoot}${f.file}";
    type = "none";
    options = "bind";
    wantedBy = [ "initrd-fs.target" ];
    before = [ "initrd-fs.target" ];
    after = [ "sysroot-persist.mount" "strata-initrd-stateless-prep.service" ];
    requires = [ "sysroot-persist.mount" "strata-initrd-stateless-prep.service" ];
    unitConfig.DefaultDependencies = false;
  };

  mkSysFileMount = f:
    if f.inInitrd then {
      where = f.file;
      what = "${persistRoot}${f.file}";
      type = "none";
      options = "bind";
      wantedBy = [ "local-fs.target" ];
      before = [ "local-fs.target" ];
      unitConfig.DefaultDependencies = false;
      after = [ "persist.mount" "strata-stateless-prep.service" ];
      requires = [ "persist.mount" ];
      wants = [ "strata-stateless-prep.service" ];
    } else {
      where = f.file;
      what = "${persistRoot}${f.file}";
      type = "none";
      options = "bind";
      wantedBy = [ "multi-user.target" ];
      before = [ "systemd-user-sessions.service" "multi-user.target" ];
      unitConfig.DefaultDependencies = false;
      after = [ "persist.mount" "local-fs.target" "systemd-tmpfiles-setup.service" "systemd-tmpfiles-resetup.service" ];
      requires = [ "persist.mount" ];
      wants = [ "systemd-tmpfiles-setup.service" ];
    };

  mkUserDirMount = ud: {
    where = ud.target;
    what = ud.source;
    type = "none";
    options = "bind,X-mount.mkdir";
    wantedBy = [ "multi-user.target" ];
    before = [ "systemd-user-sessions.service" "multi-user.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" "local-fs.target" "systemd-tmpfiles-setup.service" "systemd-tmpfiles-resetup.service" ];
    requires = [ "persist.mount" ];
    wants = [ "systemd-tmpfiles-setup.service" ];
  };

  mkUserFileMount = uf: {
    where = uf.target;
    what = uf.source;
    type = "none";
    options = "bind";
    wantedBy = [ "multi-user.target" ];
    before = [ "systemd-user-sessions.service" "multi-user.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" "local-fs.target" "systemd-tmpfiles-setup.service" "systemd-tmpfiles-resetup.service" ];
    requires = [ "persist.mount" ];
    wants = [ "systemd-tmpfiles-setup.service" ];
  };

  # Generate tmpfiles rules ensuring backing directories/files and intermediate
  # home parents have the right ownership (never root-owned ~/.local or ~/.cache!).
  userIntermediateParents = lib.unique (lib.concatMap (ud:
    map (pRel: {
      username = ud.username;
      homePath = "/home/${ud.username}/${pRel}";
      persistPath = "${persistRoot}/homes/${ud.username}/${pRel}";
    }) (parentPaths ud.rel)
  ) (allUserDirs ++ allUserFiles));

  sysFileIntermediateParents = lib.unique (lib.concatMap (f: absParentPaths f.file) allSysFiles);

  tmpfilesRules = lib.foldl' (acc: item: acc // item) { } (
    [
      {
        "${persistRoot}".d = { user = "root"; group = "root"; mode = "0755"; };
        "${persistRoot}/secrets".d = { user = "root"; group = "root"; mode = "0700"; };
        "${persistRoot}/homes".d = { user = "root"; group = "root"; mode = "0755"; };
        "${persistRoot}/.snapshots".d = { user = "root"; group = "wheel"; mode = "0750"; };
      }
    ]
    ++ map (u: {
      "/home/${u}".d = { user = u; group = "users"; mode = "0700"; };
      "${persistRoot}/homes/${u}".d = { user = u; group = "users"; mode = "0700"; };
    }) allUsers
    ++ map (pInfo: {
      "${pInfo.homePath}".d = { user = pInfo.username; group = "users"; mode = "0755"; };
      "${pInfo.persistPath}".d = { user = pInfo.username; group = "users"; mode = "0755"; };
    }) userIntermediateParents
    ++ map (pDir: {
      "${persistRoot}${pDir}".d = { user = "root"; group = "root"; mode = "0755"; };
      "${pDir}".d = { user = "root"; group = "root"; mode = "0755"; };
    }) sysFileIntermediateParents
    ++ map (d: {
      "${persistRoot}${d.directory}".d = { user = d.user; group = d.group; mode = d.mode; };
      "${d.directory}".d = { user = d.user; group = d.group; mode = d.mode; };
    }) allSysDirs
    ++ map (f: {
      "${persistRoot}${f.file}".f = { user = f.user; group = f.group; mode = f.mode; };
      "${f.file}".f = { user = f.user; group = f.group; mode = f.mode; };
    }) allSysFiles
    ++ map (ud: {
      "${ud.source}".d = { user = ud.username; group = "users"; mode = ud.mode; };
      "${ud.target}".d = { user = ud.username; group = "users"; mode = ud.mode; };
    }) allUserDirs
    ++ map (uf: {
      "${uf.source}".f = { user = uf.username; group = "users"; mode = uf.mode; };
      "${uf.target}".f = { user = uf.username; group = "users"; mode = uf.mode; };
    }) allUserFiles
  );

  initrdSysDirs = builtins.filter (d: d.inInitrd) allSysDirs;
  initrdSysFiles = builtins.filter (f: f.inInitrd) allSysFiles;

  mkEarlyFilePrep = rootPrefix: f: ''
    mkdir -p ${lib.escapeShellArg "${rootPrefix}${persistRoot}${builtins.dirOf f.file}"} ${lib.escapeShellArg "${rootPrefix}${builtins.dirOf f.file}"}
    ${lib.optionalString (f.file == "/etc/machine-id") ''
      if [ ! -s ${lib.escapeShellArg "${rootPrefix}${persistRoot}${f.file}"} ]; then
        if [ -s ${lib.escapeShellArg "${rootPrefix}${f.file}"} ]; then
          cp -f ${lib.escapeShellArg "${rootPrefix}${f.file}"} ${lib.escapeShellArg "${rootPrefix}${persistRoot}${f.file}"}
        elif [ -r /proc/sys/kernel/random/uuid ]; then
          tr -d '-' < /proc/sys/kernel/random/uuid > ${lib.escapeShellArg "${rootPrefix}${persistRoot}${f.file}"}
        fi
      fi
    ''}
    [ -e ${lib.escapeShellArg "${rootPrefix}${persistRoot}${f.file}"} ] || : > ${lib.escapeShellArg "${rootPrefix}${persistRoot}${f.file}"}
    chmod ${lib.escapeShellArg f.mode} ${lib.escapeShellArg "${rootPrefix}${persistRoot}${f.file}"} 2>/dev/null || true
    [ -e ${lib.escapeShellArg "${rootPrefix}${f.file}"} ] || : > ${lib.escapeShellArg "${rootPrefix}${f.file}"}
  '';

  sysDirPrepCommands =
    lib.concatMapStringsSep "\n" (d: ''
      mkdir -p ${lib.escapeShellArg "${persistRoot}${d.directory}"} ${lib.escapeShellArg d.directory}
      chmod ${lib.escapeShellArg d.mode} ${lib.escapeShellArg "${persistRoot}${d.directory}"} 2>/dev/null || true
    '') allSysDirs
    + "\n"
    + lib.concatMapStringsSep "\n" (mkEarlyFilePrep "") initrdSysFiles;

  resolvedUserDirs = dedupBy (d: d.rel) (map (normUserDir cfg.username) baseUserDirs);
  resolvedUserFiles = dedupBy (f: f.rel) (map (normUserFile cfg.username) baseUserFiles);

  initrdDirPrepCommands =
    lib.concatMapStringsSep "\n" (d: ''
      mkdir -p ${lib.escapeShellArg "/sysroot${persistRoot}${d.directory}"} ${lib.escapeShellArg "/sysroot${d.directory}"}
      chmod ${lib.escapeShellArg d.mode} ${lib.escapeShellArg "/sysroot${persistRoot}${d.directory}"} 2>/dev/null || true
    '') initrdSysDirs
    + "\n"
    + lib.concatMapStringsSep "\n" (mkEarlyFilePrep "/sysroot") initrdSysFiles;
in
{
  config = {
    # Suppress systemd-machine-id-commit because /etc/machine-id is bind-mounted from /persist.
    systemd.suppressedSystemUnits = [ "systemd-machine-id-commit.service" ];

    # Ensure /persist/etc/machine-id and /etc/machine-id are always non-empty 32-hex-char IDs
    # prior to systemd-boot bootloader installation and early boot bind-mounting.
    system.activationScripts.strataMachineId = {
      deps = [ ];
      text = ''
        mkdir -p "${persistRoot}/etc" /etc
        if [ ! -s "${persistRoot}/etc/machine-id" ]; then
          if [ -s /etc/machine-id ]; then
            cp -f /etc/machine-id "${persistRoot}/etc/machine-id"
          elif [ -r /proc/sys/kernel/random/uuid ]; then
            tr -d '-' < /proc/sys/kernel/random/uuid > "${persistRoot}/etc/machine-id"
          fi
          chmod 0444 "${persistRoot}/etc/machine-id" 2>/dev/null || true
        fi
        if [ ! -s /etc/machine-id ] && [ -s "${persistRoot}/etc/machine-id" ]; then
          cp -f "${persistRoot}/etc/machine-id" /etc/machine-id 2>/dev/null || true
          chmod 0444 /etc/machine-id 2>/dev/null || true
        fi
      '';
    };

    strata.stateless = {
      resolvedSystemDirectories = map (d: d.directory) allSysDirs;
      resolvedSystemFiles = map (f: f.file) allSysFiles;
      resolvedUserDirectories = map (d: d.rel) resolvedUserDirs;
      resolvedUserFiles = map (f: f.rel) resolvedUserFiles;
    };

    environment.etc."strata/persistence.json".text = builtins.toJSON {
      schemaVersion = 2;
      persistRoot = persistRoot;
      preset = p.preset;
      systemDirectories = map (d: d.directory) allSysDirs;
      systemFiles = map (f: f.file) allSysFiles;
      userDirectories = map (d: d.rel) resolvedUserDirs;
      userFiles = map (f: f.rel) resolvedUserFiles;
      users = allUsers;
    };

    boot.initrd.systemd = {
      services.strata-initrd-stateless-prep = {
        description = "Prepare persistent backing directories in initrd";
        wantedBy = [ "initrd-fs.target" ];
        after = [ "sysroot-persist.mount" ];
        requires = [ "sysroot-persist.mount" ];
        before = [ "initrd-fs.target" ];
        unitConfig.DefaultDependencies = false;
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
        };
        script = initrdDirPrepCommands;
      };
      mounts = (map mkInitrdSysDirMount initrdSysDirs) ++ (map mkInitrdSysFileMount initrdSysFiles);
    };

    systemd.services.strata-stateless-prep = {
      description = "Prepare persistent system backing directories prior to local-fs bind mounts";
      wantedBy = [ "local-fs.target" ];
      after = [ "persist.mount" ];
      requires = [ "persist.mount" ];
      before = [ "local-fs.target" ];
      unitConfig.DefaultDependencies = false;
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
      };
      script = sysDirPrepCommands;
    };

    systemd.tmpfiles.settings."10-strata-stateless" = tmpfilesRules;

    systemd.mounts =
      (map mkSysDirMount allSysDirs)
      ++ (map mkSysFileMount allSysFiles)
      ++ (map mkUserDirMount allUserDirs)
      ++ (map mkUserFileMount allUserFiles);
  };
}
