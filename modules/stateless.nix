# StrataOS Native Stateless Root & Selective Persistence Synthesizer (`modules/stateless.nix`).
#
# Replaces external `nix-community/preservation` and its broken NixOS 26.11 shims
# with a first-principles, zero-dependency, pure-Nix state projection engine.
#
# Architecture:
#   - `/` is an ephemeral tmpfs wiped on every reboot.
#   - `/persist` holds all explicitly declared state across 3 domains:
#       1. `/persist/system/...`  -> bind-mounted to `/etc/...`, `/var/...`
#       2. `/persist/secrets/...` -> mode 0750 root:wheel password & key store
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
    "/var/lib/libvirt"
  ];

  workstationDirs = lib.optionals (p.preset == "workstation" || p.preset == "developer") [
    "/var/lib/flatpak"
    "/var/lib/fwupd"
  ];

  printingDirs = lib.optionals cfg.features.printing [
    "/var/lib/cups"
    "/var/spool/cups"
  ];

  baseSystemDirs = [
    "/etc/strata"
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
    { directory = "/var/lib/plasmalogin"; user = "plasmalogin"; group = "plasmalogin"; mode = "0755"; }
    "/var/lib/AccountsService"
  ] ++ workstationDirs ++ developerDirs ++ printingDirs ++ p.directories;

  baseSystemFiles = [
    { file = "/etc/machine-id"; inInitrd = true; }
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
    ".bashrc"
    ".profile"
    ".zshrc"
    ".zprofile"
    ".zshenv"
    ".zlogin"
    ".zlogout"
  ] ++ p.user.files;

  allSysDirs = map normSysDir baseSystemDirs;
  allSysFiles = map normSysFile baseSystemFiles;

  allUsers = [ cfg.username ] ++ map (u: u.username) cfg.extraUsers;
  allUserDirs = lib.concatMap (u: map (normUserDir u) baseUserDirs) allUsers;
  allUserFiles = lib.concatMap (u: map (normUserFile u) baseUserFiles) allUsers;

  # Helper to get all parent relative directories (e.g. ".local/share" -> [".local"])
  parentPaths = relPath:
    let
      parts = lib.init (lib.splitString "/" relPath);
    in
    lib.genList (i: lib.concatStringsSep "/" (lib.take (i + 1) parts)) (builtins.length parts);

  mkSysDirMount = d: {
    where = d.directory;
    what = "${persistRoot}${d.directory}";
    type = "none";
    options = "bind,X-mount.mkdir";
    wantedBy = [ "local-fs.target" ];
    before = [ "local-fs.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" ];
    requires = [ "persist.mount" ];
  };

  mkInitrdSysDirMount = d: {
    where = "/sysroot${d.directory}";
    what = "/sysroot${persistRoot}${d.directory}";
    type = "none";
    options = "bind,X-mount.mkdir";
    wantedBy = [ "initrd-fs.target" ];
    before = [ "initrd-fs.target" ];
    after = [ "sysroot-persist.mount" ];
    requires = [ "sysroot-persist.mount" ];
    unitConfig.DefaultDependencies = false;
  };

  mkSysFileMount = f: {
    where = f.file;
    what = "${persistRoot}${f.file}";
    type = "none";
    options = "bind";
    wantedBy = [ "local-fs.target" ];
    before = [ "local-fs.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" "systemd-tmpfiles-setup.service" ];
    requires = [ "persist.mount" ];
  };

  mkUserDirMount = ud: {
    where = ud.target;
    what = ud.source;
    type = "none";
    options = "bind,X-mount.mkdir";
    wantedBy = [ "local-fs.target" ];
    before = [ "local-fs.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" "systemd-tmpfiles-setup.service" ];
    requires = [ "persist.mount" ];
  };

  mkUserFileMount = uf: {
    where = uf.target;
    what = uf.source;
    type = "none";
    options = "bind";
    wantedBy = [ "local-fs.target" ];
    before = [ "local-fs.target" ];
    unitConfig.DefaultDependencies = false;
    after = [ "persist.mount" "systemd-tmpfiles-setup.service" ];
    requires = [ "persist.mount" ];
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

  tmpfilesRules = lib.foldl' (acc: item: acc // item) { } (
    [
      {
        "${persistRoot}".d = { user = "root"; group = "root"; mode = "0755"; };
        "${persistRoot}/secrets".d = { user = "root"; group = "wheel"; mode = "0750"; };
        "${persistRoot}/homes".d = { user = "root"; group = "root"; mode = "0755"; };
        "${persistRoot}/.snapshots".d = { user = "root"; group = "root"; mode = "0755"; };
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

  initrdTmpfilesRules = lib.foldl' (acc: d: acc // {
    "/sysroot${persistRoot}${d.directory}".d = { user = "root"; group = "root"; mode = d.mode; };
    "/sysroot${d.directory}".d = { user = "root"; group = "root"; mode = d.mode; };
  }) { } ( builtins.filter (d: d.inInitrd) allSysDirs );
in
{
  config = {
    # Suppress systemd-machine-id-commit because /etc/machine-id is bind-mounted from /persist.
    systemd.suppressedSystemUnits = [ "systemd-machine-id-commit.service" ];

    strata.stateless = {
      resolvedSystemDirectories = map (d: d.directory) allSysDirs;
      resolvedSystemFiles = map (f: f.file) allSysFiles;
      resolvedUserDirectories = map (d: d.rel) (map (normUserDir cfg.username) baseUserDirs);
      resolvedUserFiles = map (f: f.rel) (map (normUserFile cfg.username) baseUserFiles);
    };

    boot.initrd.systemd = {
      mounts = map mkInitrdSysDirMount (builtins.filter (d: d.inInitrd) allSysDirs);
      tmpfiles.settings."10-strata-initrd-stateless" = initrdTmpfilesRules;
    };

    systemd.tmpfiles.settings."10-strata-stateless" = tmpfilesRules;

    systemd.mounts =
      (map mkSysDirMount allSysDirs)
      ++ (map mkSysFileMount allSysFiles)
      ++ (map mkUserDirMount allUserDirs)
      ++ (map mkUserFileMount allUserFiles);
  };
}
