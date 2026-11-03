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
      mSingle = builtins.match "^([0-9]+)$" spec;
      mRange = builtins.match "^([0-9]+)-([0-9]+)$" spec;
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

  dnsServers = {
    system = [ ];
    cloudflare = [ "1.1.1.1" "1.0.0.1" "2606:4700:4700::1111" "2606:4700:4700::1001" ];
    quad9 = [ "9.9.9.9" "149.112.112.112" "2620:fe::fe" "2620:fe::9" ];
    mullvad = [ "194.242.2.2" "2a07:e340::2" ];
  }.${net.dns};

  nftRuleset = pkgs.writeText "strata-qos.nft" ''
    table inet strata_qos
    delete table inet strata_qos
    table inet strata_qos {
      chain output {
        type filter hook output priority mangle; policy accept;
        ip protocol udp udp dport { ${lib.concatStringsSep ", " net.qos.udpPorts} } ip dscp set ${net.qos.dscp} meta priority set 0:${toString net.qos.priority}
        ip6 nexthdr udp udp dport { ${lib.concatStringsSep ", " net.qos.udpPorts} } ip6 dscp set ${net.qos.dscp} meta priority set 0:${toString net.qos.priority}
      }
    }
  '';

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
    ];

    networking = {
      networkmanager = {
        enable = true;
        wifi.powersave = effectiveWifiPowerSave;
      };
      nftables.enable = true;
      firewall.enable = cfg.security.firewall;
      nameservers = lib.mkIf (net.dns != "system") dnsServers;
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
    systemd.services.strata-qos = lib.mkIf net.qos.enable {
      description = "StrataOS Interactive UDP QoS (DSCP ${lib.toUpper net.qos.dscp} / WMM Priority ${toString net.qos.priority})";
      after = [ "network-pre.target" "nftables.service" ];
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        ExecStart = "${pkgs.nftables}/bin/nft -f ${nftRuleset}";
        ExecStop = "${pkgs.nftables}/bin/nft delete table inet strata_qos";
      };
    };
  };
}
