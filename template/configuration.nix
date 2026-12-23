# Your machine. Everything here is plain NixOS: https://search.nixos.org/options
# Apply changes with: sudo nixos-rebuild switch
{ pkgs, ... }:
{
  ebb.enable = true;
  # The state of services you enable is kept automatically. For anything else,
  # use `sudo ebb keep PATH`, or list it here to have it on every install:
  # ebb.keep = [ "/var/lib/my-app/" ];

  networking.hostName = "@HOST@";
  time.timeZone = "@TIMEZONE@";
  i18n.defaultLocale = "en_US.UTF-8";

  boot.loader.systemd-boot.enable = true;
  boot.loader.systemd-boot.configurationLimit = 20;
  boot.loader.efi.canTouchEfiVariables = true;
  zramSwap.enable = true;

  networking.networkmanager.enable = true;
  hardware.bluetooth.enable = true;
  services.fwupd.enable = true;

  # Accounts are fixed by this file. To change a password:
  #   mkpasswd | sudo tee /keep/.ebb/passwords/@USER@
  # and then apply as above.
  users.mutableUsers = false;
  users.users."@USER@" = {
    isNormalUser = true;
    extraGroups = [ "wheel" "networkmanager" ];
    hashedPasswordFile = "/keep/.ebb/passwords/@USER@";
  };

  environment.systemPackages = with pkgs; [
    git
    mkpasswd
  ];

  nixpkgs.config.allowUnfree = true;
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
  nix.gc = {
    automatic = true;
    options = "--delete-older-than 30d";
  };

  # The release this machine was installed with. Leave it as it is.
  system.stateVersion = "@RELEASE@";
}
