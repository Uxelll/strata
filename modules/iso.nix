# StrataOS Bootable Live Installer ISO Configuration (`nixosConfigurations.strata-iso`).
# Preinstalls `strata-desktop`, `disko`, `mkpasswd`, and partitioning tools,
# enables Nix flakes out of the box, bundles the StrataOS flake at `/etc/strata/flake`,
# and provides the "Install StrataOS" graphical launcher.
{ nixpkgs, disko, self }:
{ pkgs, lib, ... }:

let
  diskoPkg = disko.packages.${pkgs.stdenv.hostPlatform.system}.disko;
  strataPkgs = import ../nix/packages.nix { inherit pkgs diskoPkg; };
in
{
  imports = [
    "${nixpkgs}/nixos/modules/installer/cd-dvd/installation-cd-graphical-base.nix"
  ];

  services.desktopManager.plasma6.enable = true;
  services.displayManager = {
    plasma-login-manager.enable = true;
    autoLogin = {
      enable = true;
      user = "nixos";
    };
  };
  security.polkit.enable = true;

  networking.hostName = "strata-live";
  networking.networkmanager.enable = lib.mkDefault true;

  nix.settings.experimental-features = [
    "nix-command"
    "flakes"
  ];

  environment.etc."strata/flake".source = self;

  environment.pathsToLink = [
    "/share/applications"
    "/share/icons"
    "/share/polkit-1"
  ];

  environment.variables = {
    STRATA_FLAKE_DIR = "/etc/strata/flake";
  };

  environment.systemPackages = with pkgs; [
    strataPkgs.strata-desktop
    strataPkgs.strata-priv-helper
    strataPkgs.strata-themes-pack
    diskoPkg
    mkpasswd
    btrfs-progs
    cryptsetup
    gptfdisk
    parted
    dosfstools
    e2fsprogs
    util-linux
    pciutils
    usbutils
    jq
    git
    curl
    neovim
  ];

  services.getty.helpLine = ''

    ========================================================================
      Welcome to the StrataOS 2.0 Live Installer Environment!
      Launch `STRATA_INSTALLER_MODE=1 strata-desktop` in your graphical
      session (or select "Install StrataOS" from the application menu).
    ========================================================================
  '';
}
