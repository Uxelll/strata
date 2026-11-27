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

  validPortSpec = spec:
    let
      mSingle = builtins.match "^([1-9][0-9]*)$" spec;
      mRange = builtins.match "^([1-9][0-9]*)-([1-9][0-9]*)$" spec;
      inBounds = n: n >= 1 && n <= 65535;
    in
    if mSingle != null then
      inBounds (lib.toInt (builtins.head mSingle))
    else if mRange != null then
      let
        lo = lib.toInt (builtins.elemAt mRange 0);
        hi = lib.toInt (builtins.elemAt mRange 1);
      in
      inBounds lo && inBounds hi && lo <= hi
    else false;

  parseSinglePorts = specs:
    lib.concatMap (spec:
      let m = builtins.match "^([1-9][0-9]*)$" spec; in
      if validPortSpec spec && m != null then [ (lib.toInt (builtins.head m)) ] else [ ]
    ) specs;

  parsePortRanges = specs:
    lib.concatMap (spec:
      let m = builtins.match "^([1-9][0-9]*)-([1-9][0-9]*)$" spec; in
      if validPortSpec spec && m != null then [
        {
          from = lib.toInt (builtins.elemAt m 0);
          to = lib.toInt (builtins.elemAt m 1);
        }
      ] else [ ]
    ) specs;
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
      {
        assertion = builtins.all validPortSpec cfg.security.allowedTcpPorts;
        message = "strata.security.allowedTcpPorts entries must be valid ports or ranges in 1..65535 without leading zeros.";
      }
      {
        assertion = builtins.all validPortSpec cfg.security.allowedUdpPorts;
        message = "strata.security.allowedUdpPorts entries must be valid ports or ranges in 1..65535 without leading zeros.";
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

    # Strict-tier memory & legacy attack-surface hardening
    boot.blacklistedKernelModules = lib.mkIf (level == "strict") [
      "dccp"
      "sctp"
      "rds"
      "tipc"
      "firewire-core"
      "firewire-ohci"
    ];

    boot.kernelParams = lib.mkIf (level == "strict") [
      "slab_nomerge"
      "init_on_alloc=1"
      "init_on_free=1"
      "page_alloc.shuffle=1"
    ];

    # ── Declarative Firewall Ports & Port Ranges ────────────────────────────
    networking.firewall = {
      allowedTCPPorts = parseSinglePorts cfg.security.allowedTcpPorts;
      allowedTCPPortRanges = parsePortRanges cfg.security.allowedTcpPorts;
      allowedUDPPorts = parseSinglePorts cfg.security.allowedUdpPorts;
      allowedUDPPortRanges = parsePortRanges cfg.security.allowedUdpPorts;
    };

    # ── OpenSSH Server & Intrusion Prevention ───────────────────────────────
    services.openssh = lib.mkIf sshCfg.enable {
      enable = true;
      openFirewall = true;
      ports = [ sshCfg.port ];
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

    # ── MAC, USBGuard & FIDO2 Hardware Keys ─────────────────────────────────
    security.apparmor = lib.mkIf cfg.security.apparmor {
      enable = true;
      killUnconfinedConfinables = false;
    };

    services.usbguard = lib.mkIf cfg.security.usbGuard {
      enable = true;
      dbus.enable = true;
      presentControllerPolicy = "allow";
      presentDevicePolicy = "allow";
      implicitPolicyTarget = "block";
      IPCAllowedUsers = [ "root" cfg.username ];
    };

    services.pcscd.enable = cfg.security.fido2;
    hardware.gpgSmartcards.enable = cfg.security.fido2;
    services.udev.packages = lib.optionals cfg.security.fido2 [
      pkgs.yubikey-personalization
      pkgs.libfido2
    ];

    # ── Linux Audit Framework (StrataOS Secrets, Manifest & Privilege Audit) ─
    security.auditd.enable = cfg.security.auditd;
    security.audit = lib.mkIf cfg.security.auditd {
      enable = true;
      rules = [
        "-w ${cfg.stateless.persistRoot}/secrets -p wa -k strata_secrets"
        "-w ${cfg.stateless.persistRoot}/etc/nixos/manifest.json -p wa -k strata_manifest"
        "-w /run/current-system/sw/bin/strata-priv-helper -p x -k strata_priv_exec"
        "-w /etc/passwd -p wa -k identity"
        "-w /etc/group -p wa -k identity"
        "-w /etc/sudoers -p wa -k priv_esc"
      ];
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
