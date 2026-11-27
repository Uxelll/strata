# Security Hardening, OpenSSH Persistence, Fail2ban, and Lockout Prevention Check.
{ lib, strataLib, pkgs }:

let
  strictCfg = (strataLib.mkStrataSystem {
    strata = {
      storage.disk = "/dev/vda";
      security = {
        hardening = "strict";
        firewall = true;
        allowedTcpPorts = [ "8080" "8000-8010" ];
        allowedUdpPorts = [ "51820" "60000-60010" ];
        usbGuard = true;
        fido2 = true;
        ssh = {
          enable = true;
          port = 2222;
          passwordAuthentication = false;
          authorizedKeys = [
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4f1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0 user@strata"
          ];
        };
      };
    };
  }).config;

  relaxedCfg = (strataLib.mkStrataSystem {
    strata = {
      storage.disk = "/dev/vda";
      security.hardening = "relaxed";
    };
  }).config;

  assertions = [
    # 1. Hardening sysctl tiers
    (strictCfg.boot.kernel.sysctl."kernel.kptr_restrict" == 2)
    (strictCfg.boot.kernel.sysctl."kernel.dmesg_restrict" == 1)
    (strictCfg.boot.kernel.sysctl."kernel.yama.ptrace_scope" == 2)
    (strictCfg.boot.kernel.sysctl."kernel.unprivileged_bpf_disabled" == 1)
    (relaxedCfg.boot.kernel.sysctl."kernel.dmesg_restrict" == 0)

    # 2. OpenSSH hardened configuration & persistent host key
    (strictCfg.services.openssh.enable == true)
    (strictCfg.services.openssh.settings.PermitRootLogin == "no")
    (strictCfg.services.openssh.settings.PasswordAuthentication == false)
    (strictCfg.services.fail2ban.enable == true)
    ((builtins.head strictCfg.services.openssh.hostKeys).path == "/persist/etc/ssh/ssh_host_ed25519_key")

    # 3. Immutable users & sudo wheel enforcement
    (strictCfg.users.mutableUsers == false)
    (strictCfg.users.users.root.hashedPassword == "!")
    (strictCfg.security.sudo.execWheelOnly == true)

    # 4. Setuid pkexec wrapper enabled and Nix trusted-users restricted to root
    (strictCfg.security.wrappers.pkexec.enable == true)
    (strictCfg.security.wrappers.pkexec.setuid == true)
    (strictCfg.nix.settings.trusted-users == [ "root" ])

    # 5. Declarative firewall ports, SSH port, AppArmor MAC, USBGuard, FIDO2 & strict kernel hardening
    (strictCfg.security.apparmor.enable == true)
    (!(relaxedCfg.security.apparmor.enable))
    (strictCfg.services.usbguard.enable == true)
    (strictCfg.services.pcscd.enable == true)
    (strictCfg.hardware.gpgSmartcards.enable == true)
    (strictCfg.services.openssh.ports == [ 2222 ])
    (builtins.elem 8080 strictCfg.networking.firewall.allowedTCPPorts)
    (builtins.elem { from = 8000; to = 8010; } strictCfg.networking.firewall.allowedTCPPortRanges)
    (builtins.elem 51820 strictCfg.networking.firewall.allowedUDPPorts)
    (builtins.elem { from = 60000; to = 60010; } strictCfg.networking.firewall.allowedUDPPortRanges)
    (builtins.elem "sctp" strictCfg.boot.blacklistedKernelModules)
    (builtins.elem "slab_nomerge" strictCfg.boot.kernelParams)
    (!(builtins.elem "slab_nomerge" relaxedCfg.boot.kernelParams))

    # 6. Linux Audit Framework (auditd) enabled under strict hardening with StrataOS watch rules
    (strictCfg.security.auditd.enable == true)
    (strictCfg.security.audit.enable == true)
    (builtins.any (r: lib.hasInfix "/persist/secrets" r) strictCfg.security.audit.rules)
    (builtins.any (r: lib.hasInfix "/persist/etc/nixos/manifest.json" r) strictCfg.security.audit.rules)
    (builtins.any (r: lib.hasInfix "strata-priv-helper" r) strictCfg.security.audit.rules)
    (!(relaxedCfg.security.auditd.enable))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-security" { } ''
  echo "PASS: Security hardening, SSH persistence, and least-privilege defaults verified." > "$out"
''
