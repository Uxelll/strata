# StrataOS & StrataOS Origin Bootable Live Installer ISO Configuration.
# Preinstalls `strata-desktop`, `disko`, `mkpasswd`, and partitioning tools,
# enables Nix flakes out of the box, bundles the StrataOS flake at `/etc/strata/flake`,
# and provides the graphical installer launcher.
{ nixpkgs, disko, self, edition ? "standard", session ? "plasma", offlineSeed ? null }:
{ pkgs, lib, ... }:

let
  diskoPkg = disko.packages.${pkgs.stdenv.hostPlatform.system}.disko;
  strataPkgs = import ../nix/packages.nix { inherit pkgs diskoPkg; };
  minimalGui = session == "cage";
  isOrigin = edition == "origin";
  editionName = if isOrigin then "StrataOS Origin" else "StrataOS 2.0";
  installerLaunch = pkgs.writeShellScript "strata-cage-installer" ''
    export STRATA_INSTALLER_MODE=1
    export STRATA_EDITION="${edition}"
    export STRATA_FLAKE_DIR="/etc/strata/flake"
    exec ${strataPkgs.strata-desktop}/bin/strata-desktop
  '';
in
{
  assertions = [{
    assertion = builtins.elem session [ "cage" "plasma" ];
    message = "Unknown installer session";
  }];
  isoImage.storeContents = lib.optionals (offlineSeed != null) [ offlineSeed nixpkgs.outPath disko.outPath ];
  environment.etc."strata/install-media".text =
    if offlineSeed == null then "network" else "seeded";
  imports = [
    "${nixpkgs}/nixos/modules/installer/cd-dvd/installation-cd-minimal.nix"
  ];

  # Align the live ISO kernel with strata-origin so SquashFS stores one kernel/module tree.
  boot.kernelPackages = lib.mkDefault pkgs.linuxPackages_latest;
  hardware.graphics.enable = lib.mkDefault true;
  services.speechd.enable = lib.mkForce false;

  services.desktopManager.plasma6.enable = lib.mkIf (!minimalGui) true;
  services.displayManager = lib.mkIf (!minimalGui) {
    plasma-login-manager.enable = true;
    autoLogin = {
      enable = true;
      user = "nixos";
    };
  };

  # Ultra-lightweight single-app Wayland kiosk session for fast dev/test ISOs.
  services.greetd = lib.mkIf minimalGui {
    enable = true;
    settings = {
      default_session = {
        command = "${pkgs.cage}/bin/cage -s -- ${installerLaunch}";
        user = "nixos";
      };
    };
  };
  security.polkit.enable = true;

  networking.hostName = if isOrigin then "strata-origin-live" else "strata-live";
  networking.networkmanager.enable = lib.mkDefault true;

  # Trim live installer size & speed up squashfs compression (full offline images override as needed).
  documentation.enable = lib.mkDefault false;
  documentation.nixos.enable = lib.mkDefault false;
  isoImage.squashfsCompression = lib.mkDefault "zstd -Xcompression-level 1";

  nix.settings.experimental-features = [
    "nix-command"
    "flakes"
  ];

  environment.etc."strata/flake".source = self;
  # Only live media provide the executable required by the installer desktop entry.
  environment.etc."strata/live-installer".source = "${strataPkgs.strata-desktop}/bin/strata-desktop";
  environment.etc."strata/edition".text = "${edition}\n";

  environment.pathsToLink = [
    "/share/applications"
    "/share/icons"
    "/share/polkit-1"
  ];

  environment.variables = {
    STRATA_FLAKE_DIR = "/etc/strata/flake";
    STRATA_EDITION = edition;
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
      Welcome to the ${editionName} Live Installer Environment!
      Launch `STRATA_INSTALLER_MODE=1 strata-desktop` in your graphical
      session (or select "Install StrataOS Origin" from the application menu).
    ========================================================================
  '';
}
