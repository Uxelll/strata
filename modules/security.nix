# StrataOS Security Architecture: Tiered Kernel/Sysctl Hardening, SSH Lockout Prevention,
# Fail2ban Intrusion Mitigation, Polkit/Sudo Least-Privilege, and Transaction Locks.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  level = cfg.security.hardening;
  sshCfg = cfg.security.ssh;

  allSshKeys =
    sshCfg.authorizedKeys
    ++ lib.concatMap (u: u.authorizedKeys) cfg.extraUsers;

  validSshKey = k:
    k != ""
    && !(lib.hasInfix "\n" k)
    && !(lib.hasInfix "\r" k)
    && builtins.match "^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521)|sk-ssh-ed25519@openssh\\.com|sk-ecdsa-sha2-nistp256@openssh\\.com) [A-Za-z0-9+/=]+.*$" k != null;
in
{
  config = {
    assertions = [
      {
        assertion = builtins.all validSshKey allSshKeys;
        message = "All SSH public keys in strata.security.ssh.authorizedKeys and strata.extraUsers must be valid single-line OpenSSH public keys.";
      }
      {
        assertion = !sshCfg.enable || sshCfg.passwordAuthentication || allSshKeys != [ ];
        message = "SSH lockout prevention: strata.security.ssh.passwordAuthentication cannot be false when authorizedKeys is empty.";
      }
    ];

    # ── Kernel & Network Stack Hardening Sysctls ────────────────────────────
    boot.kernel.sysctl = {
      "kernel.kptr_restrict" = if level == "relaxed" then 1 else 2;
      "kernel.dmesg_restrict" = if level == "relaxed" then 0 else 1;
      "kernel.yama.ptrace_scope" = if level == "strict" then 2 else 1;
      "kernel.unprivileged_bpf_disabled" = if level == "strict" then 1 else 0;
      "net.core.bpf_jit_harden" = if level == "strict" then 2 else 1;

      "net.ipv4.conf.all.rp_filter" = 1;
      "net.ipv4.conf.default.rp_filter" = 1;
      "net.ipv4.tcp_syncookies" = 1;
      "net.ipv4.conf.all.accept_redirects" = 0;
      "net.ipv4.conf.default.accept_redirects" = 0;
      "net.ipv4.conf.all.secure_redirects" = 0;
      "net.ipv4.conf.default.secure_redirects" = 0;
      "net.ipv4.conf.all.send_redirects" = 0;
      "net.ipv4.conf.default.send_redirects" = 0;
      "net.ipv6.conf.all.accept_redirects" = 0;
      "net.ipv6.conf.default.accept_redirects" = 0;

      "fs.protected_hardlinks" = 1;
      "fs.protected_symlinks" = 1;
      "fs.protected_fifos" = 2;
      "fs.protected_regular" = 2;
    };

    # ── OpenSSH Server & Intrusion Prevention ───────────────────────────────
    services.openssh = lib.mkIf sshCfg.enable {
      enable = true;
      openFirewall = true;
      hostKeys = [
        {
          path = "${cfg.stateless.persistRoot}/etc/ssh/ssh_host_ed25519_key";
          type = "ed25519";
        }
      ];
      settings = {
        PermitRootLogin = "no";
        PermitEmptyPasswords = "no";
        KbdInteractiveAuthentication = false;
        PasswordAuthentication = sshCfg.passwordAuthentication;
        X11Forwarding = false;
      };
    };

    services.fail2ban = lib.mkIf sshCfg.enable {
      enable = true;
      maxretry = 5;
      bantime = "1h";
    };

    # ── Privilege Escalation & Transaction Lock ─────────────────────────────
    security = {
      polkit.enable = true;
      rtkit.enable = true;
      wrappers.pkexec = {
        enable = lib.mkForce true;
        setuid = true;
        owner = "root";
        group = "root";
        source = "${lib.getBin pkgs.polkit}/bin/pkexec";
      };
      sudo = {
        enable = true;
        execWheelOnly = true;
        wheelNeedsPassword = true;
      };
    };

    systemd.tmpfiles.rules = [
      "f /run/lock/strata.lock 0660 root wheel -"
    ];
  };
}
