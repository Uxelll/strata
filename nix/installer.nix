{ lib, writeShellApplication, source
, btrfs-progs, coreutils, cryptsetup, dosfstools, gawk, gnugrep, gnused, mkpasswd
, nix, nixos-install-tools, systemd, util-linux }:
writeShellApplication {
  name = "ebb-install";
  runtimeInputs = [
    btrfs-progs coreutils cryptsetup dosfstools gawk gnugrep gnused mkpasswd
    nix nixos-install-tools systemd util-linux
  ];
  text = ''
    SOURCE=${source}
    RELEASE=${lib.trivial.release}
    ${builtins.readFile ./install.sh}
  '';
}
