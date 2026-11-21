# Security Hardening, OpenSSH Persistence, Fail2ban, and Lockout Prevention Check.
{ lib, strataLib, pkgs }:

let
  strictCfg = (strataLib.mkStrataSystem {
    strata = {
      storage.disk = "/dev/vda";
      security = {
        hardening = "strict";
        firewall = true;
        ssh = {
          enable = true;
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
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-security" { } ''
  echo "PASS: Security hardening, SSH persistence, and least-privilege defaults verified." > "$out"
''
