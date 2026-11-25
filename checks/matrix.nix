# StrataOS 10-Profile Hardware/Feature Matrix & Negative Contract Assertion Check.
{ lib, strataLib, pkgs }:

let
  evalSystem = strata: (strataLib.mkStrataSystem { inherit strata; }).config;

  # 10 valid configurations spanning all profiles, GPU vendors, virtualization, and palettes
  validMatrix = [
    { hostname = "strata-desktop"; profile = "desktop"; storage.disk = "/dev/nvme0n1"; theme.palette = "obsidian-cyan"; }
    { hostname = "strata-laptop"; profile = "laptop"; storage.disk = "/dev/nvme0n1"; storage.encryption = true; theme.palette = "nordic-aurora"; hardware.gpu = [ "intel" ]; }
    { hostname = "strata-gaming"; profile = "gaming"; storage.disk = "/dev/nvme0n1"; features.gaming = true; theme.palette = "carbon-violet"; hardware.gpu = [ "amd" ]; }
    { hostname = "strata-hybrid"; profile = "laptop"; storage.disk = "/dev/nvme0n1"; theme.palette = "evergreen-mist"; hardware.gpu = [ "intel" "nvidia" ]; hardware.prime = { intelBusId = "PCI:0:2:0"; nvidiaBusId = "PCI:1:0:0"; }; }
    { hostname = "strata-workstation"; profile = "workstation"; storage.disk = "/dev/sda"; features.containers = true; persistence.preset = "developer"; theme.palette = "titanium-amber"; hardware.kernel = "lts"; }
    { hostname = "strata-daylight"; profile = "desktop"; storage.disk = "/dev/vda"; theme.palette = "alabaster-ink"; desktop.profile = "reduced-motion"; }
    { hostname = "strata-editorial"; profile = "laptop"; storage.disk = "/dev/vda"; theme.palette = "solar-parchment"; features.printing = true; }
    { hostname = "strata-server"; profile = "server"; storage.disk = "/dev/vda"; security.hardening = "strict"; security.ssh = { enable = true; passwordAuthentication = false; authorizedKeys = [ "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4f1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0 admin@strata" ]; }; }
    { hostname = "strata-powersave"; profile = "powersave"; storage.disk = "/dev/mmcblk0"; persistence.preset = "minimal"; }
    { hostname = "strata-kvm"; profile = "desktop"; storage.disk = "/dev/vda"; hardware.virtualization = "kvm"; extraPackages = [ "htop" "jq" "kdePackages.kate" ]; }
  ];

  # Negative contract configurations that MUST trigger eval-time assertion failures
  negativeMatrix = [
    # 1. Reserved username ("root")
    { username = "root"; storage.disk = "/dev/vda"; }
    # 2. Invalid disk path (missing /dev/)
    { storage.disk = "nvme0n1"; }
    # 3. Invalid timezone
    { timezone = "Mars/Olympus_Mons"; storage.disk = "/dev/vda"; }
    # 4. Hybrid GPU without PRIME Bus IDs
    { storage.disk = "/dev/vda"; hardware.gpu = [ "intel" "nvidia" ]; }
    # 5. Hex PCI Bus ID instead of decimal
    { storage.disk = "/dev/vda"; hardware.gpu = [ "intel" "nvidia" ]; hardware.prime = { intelBusId = "PCI:00:02:0"; nvidiaBusId = "PCI:01:00.0"; }; }
    # 6. Relative path in system persistence
    { storage.disk = "/dev/vda"; persistence.directories = [ "var/lib/custom" ]; }
    # 7. Path traversal in user persistence
    { storage.disk = "/dev/vda"; persistence.user.directories = [ "../etc" ]; }
    # 8. SSH lockout (passwordAuthentication = false with empty authorizedKeys)
    { storage.disk = "/dev/vda"; security.ssh = { enable = true; passwordAuthentication = false; authorizedKeys = [ ]; }; }
    # 9. Invalid UDP port range in QoS
    { storage.disk = "/dev/vda"; network.qos = { enable = true; udpPorts = [ "70000" ]; }; }
    # 10. Non-existent package in extraPackages
    { storage.disk = "/dev/vda"; extraPackages = [ "definitely-not-a-valid-nixpkgs-package-xyz" ]; }
    # 11. User file overlapping built-in user directory (.config)
    { storage.disk = "/dev/vda"; persistence.user.files = [ ".config" ]; }
    # 12. System directory overlapping built-in system file (/etc/machine-id)
    { storage.disk = "/dev/vda"; persistence.directories = [ "/etc/machine-id" ]; }
    # 13. Duplicate username across primary username and extraUsers
    { username = "user"; storage.disk = "/dev/vda"; extraUsers = [ { username = "user"; } ]; }
    # 14. Leading-zero UDP port spec in QoS (would fail lib.toInt without regex guard)
    { storage.disk = "/dev/vda"; network.qos = { enable = true; udpPorts = [ "080" ]; }; }
  ];

  checkPositive = idx: strata:
    let
      cfg = evalSystem strata;
      failed = map (a: a.message) (builtins.filter (a: !a.assertion) cfg.assertions);
    in
    if failed == [ ] then true
    else builtins.throw "validMatrix[${toString idx}] (${strata.hostname or "?"}) had failed assertions: ${lib.concatStringsSep "; " failed}";

  checkNegative = idx: strata:
    let
      cfg = evalSystem strata;
      failed = builtins.filter (a: !a.assertion) cfg.assertions;
    in
    if failed != [ ] then true
    else builtins.throw "negativeMatrix[${toString idx}] unexpectedly had 0 failed assertions";

  assertions =
    (lib.imap0 checkPositive validMatrix)
    ++ (lib.imap0 checkNegative negativeMatrix);
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-matrix" { } ''
  echo "PASS: 10-profile positive matrix and 14 negative contract assertions verified." > "$out"
''
