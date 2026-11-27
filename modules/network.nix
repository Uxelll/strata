# StrataOS Networking Stack: NetworkManager, Adaptive Wi-Fi Power Policy, DNS Profiles,
# TCP BBR / Path MTU Probing, CAKE Smart Queue Management (SQM), and DSCP/WMM QoS.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  net = cfg.network;

  effectiveWifiPowerSave =
    if net.wifiPowerSave != null
    then net.wifiPowerSave
    else (cfg.profile == "laptop" || cfg.profile == "powersave");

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

  dotEnabled = net.dnsOverTls != "off";
  useResolved = dotEnabled || net.dnssec != "off";

  dnsServers = {
    system = [ ];
    cloudflare =
      if dotEnabled then [
        "1.1.1.1#cloudflare-dns.com"
        "1.0.0.1#cloudflare-dns.com"
        "2606:4700:4700::1111#cloudflare-dns.com"
        "2606:4700:4700::1001#cloudflare-dns.com"
      ] else [
        "1.1.1.1"
        "1.0.0.1"
        "2606:4700:4700::1111"
        "2606:4700:4700::1001"
      ];
    quad9 =
      if dotEnabled then [
        "9.9.9.9#dns.quad9.net"
        "149.112.112.112#dns.quad9.net"
        "2620:fe::fe#dns.quad9.net"
        "2620:fe::9#dns.quad9.net"
      ] else [
        "9.9.9.9"
        "149.112.112.112"
        "2620:fe::fe"
        "2620:fe::9"
      ];
    mullvad =
      if dotEnabled then [
        "194.242.2.2#dns.mullvad.net"
        "2a07:e340::2#dns.mullvad.net"
      ] else [
        "194.242.2.2"
        "2a07:e340::2"
      ];
  }.${net.dns};

  resolvedDotSetting = {
    off = "no";
    opportunistic = "opportunistic";
    strict = "yes";
  }.${net.dnsOverTls};

  resolvedDnssecSetting = {
    off = "no";
    allow-downgrade = "allow-downgrade";
    strict = "yes";
  }.${net.dnssec};

  sqmScript = pkgs.writeShellScript "90-strata-sqm" ''
    IFACE="$1"
    ACTION="$2"
    [ -z "$IFACE" ] && exit 0

    ${lib.optionalString (net.sqm.interface != null) ''
      [ "$IFACE" = ${lib.escapeShellArg net.sqm.interface} ] || exit 0
    ''}
    ${lib.optionalString (net.sqm.interface == null) ''
      [ -d "/sys/class/net/$IFACE/wireless" ] || exit 0
    ''}
    ${lib.optionalString (net.sqm.connection != null) ''
      if [ "''${CONNECTION_ID:-}" != ${lib.escapeShellArg net.sqm.connection} ] && \
         [ "''${CONNECTION_UUID:-}" != ${lib.escapeShellArg net.sqm.connection} ]; then
        exit 0
      fi
    ''}

    TC="${pkgs.iproute2}/bin/tc"
    IP="${pkgs.iproute2}/bin/ip"
    IFB="ifb4''${IFACE:0:11}"

    case "$ACTION" in
      up)
        "$TC" qdisc replace dev "$IFACE" root cake \
          bandwidth "${toString net.sqm.uploadMbit}Mbit" \
          rtt ${lib.escapeShellArg net.sqm.rtt} \
          diffserv4 nat dual-srchost no-split-gso
        ${lib.optionalString (net.sqm.downloadMbit > 0) ''
          ${pkgs.kmod}/bin/modprobe ifb 2>/dev/null || true
          "$IP" link add "$IFB" type ifb 2>/dev/null || true
          "$IP" link set dev "$IFB" up
          "$TC" qdisc replace dev "$IFACE" handle ffff: ingress
          "$TC" filter replace dev "$IFACE" parent ffff: protocol all u32 match u32 0 0 \
            action mirred egress redirect dev "$IFB"
          "$TC" qdisc replace dev "$IFB" root cake \
            bandwidth "${toString net.sqm.downloadMbit}Mbit" \
            rtt ${lib.escapeShellArg net.sqm.rtt} \
            diffserv4 nat dual-dsthost ingress no-split-gso
        ''}
        ;;
      down)
        "$TC" qdisc del dev "$IFACE" root 2>/dev/null || true
        "$TC" qdisc del dev "$IFACE" ingress 2>/dev/null || true
        "$IP" link del "$IFB" 2>/dev/null || true
        ;;
    esac
  '';
in
{
  config = {
    assertions = [
      {
        assertion = builtins.match "^[0-9]+(us|ms|s)$" net.sqm.rtt != null;
        message = "strata.network.sqm.rtt must match '<integer>(us|ms|s)' (e.g. 50ms).";
      }
      {
        assertion = !net.qos.enable || (net.qos.udpPorts != [ ] && builtins.all validPortSpec net.qos.udpPorts);
        message = "strata.network.qos.udpPorts must be a non-empty list of valid UDP ports or ranges in 1..65535.";
      }
      {
        assertion = net.dnsOverTls != "strict" || net.dns != "system";
        message = "strata.network.dnsOverTls = 'strict' requires a DoT-capable DNS provider (cloudflare, quad9, or mullvad), not 'system'.";
      }
    ];

    networking = {
      networkmanager = {
        enable = true;
        wifi = {
          powersave = effectiveWifiPowerSave;
          scanRandMacAddress = net.macRandomization;
          macAddress = lib.mkIf net.macRandomization "random";
        };
      };
      nftables.enable = true;
      firewall = {
        enable = cfg.security.firewall;
        trustedInterfaces = lib.optional net.tailscale "tailscale0";
      };
      nameservers = lib.mkIf (net.dns != "system") dnsServers;
    };

    # ── Encrypted DNS (systemd-resolved), LAN mDNS (Avahi), & Tailscale VPN ─
    services.resolved = lib.mkIf useResolved {
      enable = true;
      settings.Resolve = {
        DNSOverTLS = resolvedDotSetting;
        DNSSEC = resolvedDnssecSetting;
        MulticastDNS = !net.mdns;
      };
    };

    services.avahi = lib.mkIf net.mdns {
      enable = true;
      nssmdns4 = true;
      openFirewall = true;
      settings.publish = {
        disable-publishing = false;
        publish-addresses = true;
        publish-workstation = cfg.desktop.enable;
      };
    };

    services.tailscale = lib.mkIf net.tailscale {
      enable = true;
      openFirewall = true;
      useRoutingFeatures = if cfg.profile == "server" then "both" else "client";
    };

    # ── Authenticated Network Time Security (RFC 8915 Chrony NTS) ───────────
    services.timesyncd.enable = lib.mkIf net.nts (lib.mkForce false);
    services.chrony = lib.mkIf net.nts {
      enable = true;
      enableNTS = true;
      servers = [
        "time.cloudflare.com"
        "nts.netnod.se"
        "ptbtime1.ptb.de"
      ];
      extraConfig = ''
        minsources 2
        authselectmode require
      '';
    };

    # Do not block boot on DHCP/carrier link negotiation.
    systemd.services.NetworkManager-wait-online.enable = false;

    # ── TCP BBR & Path MTU Discovery ────────────────────────────────────────
    boot.kernelModules = lib.optional net.tcpBbr "tcp_bbr";

    boot.kernel.sysctl = lib.mkMerge [
      (lib.mkIf net.tcpBbr {
        "net.core.default_qdisc" = "fq";
        "net.ipv4.tcp_congestion_control" = "bbr";
      })
      (lib.mkIf net.tcpMtuProbing {
        "net.ipv4.tcp_mtu_probing" = 1;
      })
    ];

    # ── CAKE Smart Queue Management (Bufferbloat Elimination) ───────────────
    environment.etc."NetworkManager/dispatcher.d/90-strata-sqm" = lib.mkIf net.sqm.enable {
      source = sqmScript;
      mode = "0755";
    };

    # ── DSCP EF / 802.11 WMM Voice Queue Packet Marking ─────────────────────
    networking.nftables.tables.strata_qos = lib.mkIf net.qos.enable {
      family = "inet";
      content = ''
        chain output {
          type filter hook output priority mangle; policy accept;
          ip protocol udp udp dport { ${lib.concatStringsSep ", " net.qos.udpPorts} } ip dscp set ${net.qos.dscp} meta priority set 0:${toString net.qos.priority}
          ip6 nexthdr udp udp dport { ${lib.concatStringsSep ", " net.qos.udpPorts} } ip6 dscp set ${net.qos.dscp} meta priority set 0:${toString net.qos.priority}
        }
      '';
    };
  };
}
