# Canonical StrataOS Schema Contract (Schema Version 2).
# Pure Nix data structure shared between:
#   1. NixOS evaluation assertions & option types (`modules/options.nix`, `modules/core.nix`)
#   2. The compiled Rust core, privileged helper, and desktop control center (`crates/`)
{
  schemaVersion = 2;
  supportedSchemaVersions = [ 2 ];
  tackNames = builtins.attrNames (builtins.fromJSON (builtins.readFile ../nix/tack-sources.json));

  editions = [
    "origin"
    "standard"
  ];

  hostname = {
    regex = "^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$";
    default = "strata";
  };

  username = {
    regex = "^[a-z_][a-z0-9_-]{0,30}$";
    default = "user";
    reserved = [
      "root"
      "greeter"
      "nixos"
      "strata"
      "daemon"
      "bin"
      "sys"
      "sync"
      "games"
      "man"
      "lp"
      "mail"
      "news"
      "uucp"
      "proxy"
      "www-data"
      "backup"
      "list"
      "irc"
      "gnats"
      "nobody"
      "systemd-network"
      "systemd-resolve"
      "systemd-timesync"
      "systemd-coredump"
      "systemd-oom"
      "systemd-journal-gateway"
      "systemd-journal-remote"
      "systemd-journal-upload"
      "messagebus"
      "polkitd"
      "polkituser"
      "nscd"
      "pipewire"
      "wireplumber"
      "avahi"
      "colord"
      "rtkit"
      "geoclue"
      "sshd"
      "pulse"
      "plasmalogin"
      "sddm"
      "gdm"
      "lightdm"
      "flatpak"
      "fwupd-refresh"
      "wpa_supplicant"
      "nm-openvpn"
      "nm-iodine"
      "qemu-libvirtd"
      "tss"
      "pcscd"
      "rpc"
      "saned"
      "chrony"
    ];
  };

  profiles = [
    "desktop"
    "laptop"
    "gaming"
    "workstation"
    "server"
    "powersave"
  ];

  palettes = [
    "origin-stone"
    "origin-linen"
    "obsidian-cyan"
    "nordic-aurora"
    "carbon-violet"
    "evergreen-mist"
    "titanium-amber"
    "alabaster-ink"
    "solar-parchment"
    "ember-rose"
    "midnight-tide"
    "sage-paper"
    "apricot-clay"
  ];

  kernels = [
    "latest"
    "lts"
  ];

  schedulers = [
    "auto"
    "scx_bpfland"
    "scx_lavd"
    "scx_cake"
    "none"
  ];

  virtualizationTypes = [
    "none"
    "kvm"
    "qemu"
    "vmware"
    "virtualbox"
    "hyperv"
  ];

  pciBusIdRegex = "^PCI:[0-9]+:[0-9]+:[0-9]+$";

  gpuVendors = [
    "intel"
    "amd"
    "nvidia"
  ];

  hardeningLevels = [
    "relaxed"
    "standard"
    "strict"
  ];

  persistencePresets = [
    "minimal"
    "workstation"
    "developer"
  ];

  dnsModes = [
    "system"
    "cloudflare"
    "quad9"
    "mullvad"
  ];

  dnsOverTlsModes = [
    "off"
    "opportunistic"
    "strict"
  ];

  dnssecModes = [
    "off"
    "allow-downgrade"
    "strict"
  ];

  recoverySchedules = [
    "hourly"
    "daily"
    "weekly"
  ];

  desktopEnvironments = [ "plasma" "gnome" ];
  audioProfiles = [
    "balanced"
    "low-latency"
  ];

  features = [
    "gaming"
    "containers"
    "virtualization"
    "waydroid"
    "flatpak"
    "printing"
    "scanning"
    "bluetooth"
    "shell"
    "nixLd"
    "projectTools"
  ];

  locales = [
    "en_US.UTF-8"
    "en_GB.UTF-8"
    "en_AU.UTF-8"
    "en_CA.UTF-8"
    "de_DE.UTF-8"
    "fr_FR.UTF-8"
    "es_ES.UTF-8"
    "es_MX.UTF-8"
    "it_IT.UTF-8"
    "pt_BR.UTF-8"
    "pt_PT.UTF-8"
    "nl_NL.UTF-8"
    "sv_SE.UTF-8"
    "nb_NO.UTF-8"
    "da_DK.UTF-8"
    "fi_FI.UTF-8"
    "pl_PL.UTF-8"
    "cs_CZ.UTF-8"
    "ru_RU.UTF-8"
    "uk_UA.UTF-8"
    "tr_TR.UTF-8"
    "ja_JP.UTF-8"
    "ko_KR.UTF-8"
    "zh_CN.UTF-8"
    "zh_TW.UTF-8"
  ];

  keyboardLayouts = [
    "us" "gb" "de" "fr" "es" "it" "pt" "br" "se" "no" "dk" "fi" "nl"
    "be" "ch" "at" "pl" "cz" "sk" "hu" "ro" "bg" "ru" "ua" "tr" "gr"
    "il" "ara" "ir" "in" "jp" "kr" "cn" "latam" "ca"
  ];

  # Accept legacy v2 input, but omit retired policies from normalized and activated state.
  retiredFields = {
    "" = [ "selfHeal" "resilience" ];
    storage = [ "intelligence" ];
    security = [ "integrityMonitor" "runtimeAudit" ];
    network = [ "watchdog" ];
    performance = [ "adaptive" "thermalGuardC" ];
    orchestration = [ "deferMaintenanceOnBattery" "deferMaintenancePsiLimit" ];
  };

  preseedAllowedKeys = [
    "schemaVersion"
    "edition"
    "hostname"
    "username"
    "password"
    "passwordHash"
    "luksPassword"
    "timezone"
    "locale"
    "formatsLocale"
    "profile"
    "keyboard"
    "desktop"
    "theme"
    "hardware"
    "storage"
    "security"
    "features"
    "network"
    "performance"
    "persistence"
    "recovery"
    "selfHeal"
    "orchestration"
    "resilience"
    "extraUsers"
    "extraPackages"
    "tack"
    "confirmDisk"
    "diskIdentity"
  ];
}
