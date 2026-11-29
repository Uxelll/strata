# StrataOS Origin — Focused, Privacy-First, Quiet Operating System Profile (`modules/origin.nix`).
#
# Embodies the Origin philosophy: return to the essential layer of an ephemeral,
# declarative, reproducible Linux system. Eliminates unsolicited background polling,
# telemetry, and ambient bloat while keeping every StrataOS capability opt-in and
# fully user-overridable via `lib.mkOverride 1200`.
{ config, lib, ... }:

let
  cfg = config.strata;
  isOrigin = cfg.edition == "origin";
  mkOriginDefault = lib.mkOverride 1200;

  firefoxPrivacyPolicies = {
    policies = {
      DisableTelemetry = true;
      DisableFirefoxStudies = true;
      DisablePocket = true;
      DisableFirefoxAccounts = true;
      DisableFormHistory = true;
      DisableSetDesktopBackground = true;
      DontCheckDefaultBrowser = true;
      OfferToSaveLogins = false;
      PasswordManagerEnabled = false;
      HttpsOnlyMode = "force_enabled";
      EnableTrackingProtection = {
        Value = true;
        Locked = false;
        Cryptomining = true;
        Fingerprinting = true;
        EmailTracking = true;
      };
      FirefoxHome = {
        Search = true;
        TopSites = false;
        SponsoredTopSites = false;
        Highlights = false;
        Pocket = false;
        SponsoredPocket = false;
        Snippets = false;
      };
      UserMessaging = {
        WhatsNew = false;
        ExtensionRecommendations = false;
        FeatureRecommendations = false;
        UrlbarInterventions = false;
        SkipOnboarding = true;
        MoreFromMozilla = false;
      };
      # Defer DNS resolution to StrataOS Origin's strict system-wide DNS-over-TLS + DNSSEC.
      DNSOverHTTPS = {
        Enabled = false;
      };
    };
  };
in
{
  config = lib.mkIf isOrigin {
    # ── Origin Product Identity ──────────────────────────────────────────────
    system.nixos.distroName = lib.mkOverride 900 "StrataOS Origin";
    system.nixos.distroId = lib.mkOverride 900 "strata-origin";

    # ── Focused, Sovereign, Quiet Defaults (All Overridable by User Manifest) ─
    strata = {
      theme.palette = mkOriginDefault "origin-stone";

      # Ephemeral purity: only essential system and user state survives reboot.
      persistence.preset = mkOriginDefault "minimal";

      # Privacy-first networking: non-profit encrypted DNS-over-TLS + DNSSEC,
      # MAC randomization, authenticated NTS time sync, and no unsolicited probes.
      network = {
        dns = mkOriginDefault "quad9";
        dnsOverTls = mkOriginDefault "strict";
        dnssec = mkOriginDefault "strict";
        macRandomization = mkOriginDefault true;
        nts = mkOriginDefault true;
        mdns = mkOriginDefault false;
        watchdog = mkOriginDefault false;
      };

      # Focused security: AppArmor MAC + stateful firewall on by default, SSH off,
      # no periodic background scanning daemons unless explicitly enabled.
      security = {
        firewall = mkOriginDefault true;
        apparmor = mkOriginDefault true;
        integrityMonitor = mkOriginDefault false;
        runtimeAudit = mkOriginDefault false;
      };

      # Zero ambient background noise: keep passive cgroup v2 isolation and Btrfs
      # recovery checkpoints active while keeping periodic watch/resilience opt-in.
      selfHeal.enable = mkOriginDefault false;
      resilience.enable = mkOriginDefault false;
      orchestration.enable = mkOriginDefault true;
      recovery = {
        enable = mkOriginDefault true;
        preRebuildSnapshot = mkOriginDefault true;
      };

      # Declarative purity: pure Nix packages first; Flatpak & KDE Connect opt-in.
      features.flatpak = mkOriginDefault false;
      desktop.kdeConnect = mkOriginDefault false;
    };

    # ── Zero-Telemetry Desktop & Browser Hygiene ────────────────────────────
    environment.etc = lib.mkMerge [
      {
        "strata/origin-posture.json".text = builtins.toJSON {
          edition = "origin";
          philosophy = "essential-stateless-sovereign";
          ephemeralRoot = true;
          encryptedDns = cfg.network.dnsOverTls != "off";
          authenticatedTime = cfg.network.nts;
          mandatoryAccessControl = cfg.security.apparmor;
          quietBackground = !cfg.selfHeal.enable;
          persistencePreset = cfg.persistence.preset;
        };
      }
      (lib.mkIf cfg.desktop.enable {
        "firefox/policies/policies.json".text = builtins.toJSON firefoxPrivacyPolicies;
        "xdg/PlasmaUserFeedback".text = ''
          [Global]
          FeedbackLevel=0
        '';
      })
    ];
  };
}
