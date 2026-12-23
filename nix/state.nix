# Works out which paths hold state, from what is enabled.
{ config, lib }:
let
  inherit (lib) optionals concatMap attrValues toList;

  # Most NixOS services name their state directory in their unit. Reading it from
  # there means that enabling a service is enough to keep its data.
  fromUnit = service:
    let
      value = service.serviceConfig.StateDirectory or [ ];
      names = concatMap (lib.splitString " ") (toList value);
      # "name:link" also creates a symlink. "name/%i" depends on the instance, so
      # the fixed part in front is kept.
      clean = name:
        let plain = lib.head (lib.splitString ":" name); in
        if lib.hasInfix "%" plain then dirOf (lib.head (lib.splitString "%" plain)) else plain;
      isDynamic = lib.elem (service.serviceConfig.DynamicUser or false) [ true "true" "yes" ];
      base = if isDynamic then "/var/lib/private" else "/var/lib";
    in
    map (name: "${base}/${name}/") (lib.filter (name: name != "" && name != ".") (map clean names));

  # Units that come ready-made in packages can't be read during evaluation.
  has = path: lib.attrByPath (path ++ [ "enable" ]) false config;
  packaged = lib.concatLists (lib.mapAttrsToList (_: { on, paths }: optionals on paths) {
    network = { on = has [ "networking" "networkmanager" ]; paths = [ "/etc/NetworkManager/system-connections/" "/var/lib/NetworkManager/" ]; };
    iwd = { on = has [ "networking" "wireless" "iwd" ]; paths = [ "/var/lib/iwd/" ]; };
    bluetooth = { on = has [ "hardware" "bluetooth" ]; paths = [ "/var/lib/bluetooth/" ]; };
    upower = { on = has [ "services" "upower" ]; paths = [ "/var/lib/upower/" ]; };
    accounts = { on = has [ "services" "accounts-daemon" ]; paths = [ "/var/lib/AccountsService/" ]; };
    power = { on = has [ "services" "power-profiles-daemon" ]; paths = [ "/var/lib/power-profiles-daemon/" ]; };
    fwupd = { on = has [ "services" "fwupd" ]; paths = [ "/var/lib/fwupd/" ]; };
    bolt = { on = has [ "services" "hardware" "bolt" ]; paths = [ "/var/lib/boltd/" ]; };
    colord = { on = has [ "services" "colord" ]; paths = [ "/var/lib/colord/" ]; };
    fprintd = { on = has [ "services" "fprintd" ]; paths = [ "/var/lib/fprint/" ]; };
    flatpak = { on = has [ "services" "flatpak" ]; paths = [ "/var/lib/flatpak/" ]; };
    printing = { on = has [ "services" "printing" ]; paths = [ "/var/lib/cups/" ]; };
    tailscale = { on = has [ "services" "tailscale" ]; paths = [ "/var/lib/tailscale/" ]; };
    postgresql = { on = has [ "services" "postgresql" ]; paths = [ "/var/lib/postgresql/" ]; };
    docker = { on = has [ "virtualisation" "docker" ]; paths = [ "/var/lib/docker/" ]; };
    podman = { on = has [ "virtualisation" "podman" ]; paths = [ "/var/lib/containers/" ]; };
    libvirt = { on = has [ "virtualisation" "libvirtd" ]; paths = [ "/var/lib/libvirt/" ]; };
    waydroid = { on = has [ "virtualisation" "waydroid" ]; paths = [ "/var/lib/waydroid/" ]; };
    gdm = { on = has [ "services" "displayManager" "gdm" ]; paths = [ "/var/lib/gdm/" ]; };
    plasma = { on = has [ "services" "displayManager" "plasma-login-manager" ]; paths = [ "/var/lib/plasmalogin/" ]; };
    ssh = {
      on = has [ "services" "openssh" ];
      paths = concatMap (key: [ key.path "${key.path}.pub" ]) config.services.openssh.hostKeys;
    };
  });
in
{
  keep = lib.unique ([
    "/home/"
    "/etc/nixos/"
    "/etc/machine-id"
    "/var/log/"
    # User and group ids. Losing them would hand files to the wrong owner.
    "/var/lib/nixos/"
    # Remembers who has seen the sudo lecture.
    "/var/db/sudo/"
    # The time of last logins.
    "/var/lib/lastlog/"
    # Timer stamps, the random seed, core dumps, backlight and rfkill state.
    "/var/lib/systemd/"
  ] ++ packaged ++ concatMap fromUnit (attrValues config.systemd.services));

  # Written afresh by NixOS or by services, so not worth reporting as drift.
  ignore = [
    "/tmp" "/var/tmp" "/var/cache" "/var/.updated" "/var/lib/machines" "/var/lib/portables"
    "/home/*/.cache" "/root/.cache" "/root/.nix-*" "/root/.local/state/nix"
    "/usr/bin/env" "/etc/NIXOS" "/etc/.*" "/etc/mtab" "/etc/resolv.conf*"
    "/etc/passwd*" "/etc/shadow*" "/etc/group*" "/etc/gshadow*" "/etc/subuid*" "/etc/subgid*"
  ] ++ lib.concatMap
    (file: lib.optional (file.enable && file.mode != "symlink") "/etc/${file.target}")
    (attrValues config.environment.etc);
}
