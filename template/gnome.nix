{
  services.desktopManager.gnome.enable = true;
  services.displayManager.gdm.enable = true;
  services.pipewire = {
    enable = true;
    alsa.enable = true;
    pulse.enable = true;
  };
  programs.firefox.enable = true;
}
