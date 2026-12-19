# Networking Stack Verification Check: Adaptive Wi-Fi Power, DNS Profiles, TCP BBR, CAKE SQM, and DSCP QoS.
{ lib, strataLib, pkgs }:

let
  netCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "desktop";
      storage.disk = "/dev/vda";
      network = {
        dns = "cloudflare";
        dnsOverTls = "opportunistic";
        dnssec = "allow-downgrade";
        mdns = true;
        tailscale = true;
        nts = true;
        sqm = {
          enable = true;
          uploadMbit = 85;
          downloadMbit = 400;
          rtt = "30ms";
          interface = "wlan0";
        };
        qos = {
          enable = true;
          udpPorts = [ "27015-27050" "3478" ];
          dscp = "ef";
          priority = 6;
        };
      };
    };
  }).config;

  plainDnsCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "desktop";
      storage.disk = "/dev/vda";
      network = {
        dns = "cloudflare";
        dnsOverTls = "off";
        dnssec = "off";
      };
    };
  }).config;

  strictDotCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "laptop";
      storage.disk = "/dev/vda";
      network = {
        dns = "quad9";
        dnsOverTls = "strict";
        dnssec = "strict";
      };
    };
  }).config;

  laptopNetCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "laptop";
      network.macRandomization = true;
      network.sqm = {
        enable = true;
        interface = "wlan0";
        connection = "Home";
      };
      storage.disk = "/dev/vda";
    };
  }).config;

  dispatcher = cfg: cfg.environment.etc."NetworkManager/dispatcher.d/90-strata-sqm".source;

  assertions = [
    # 1. Adaptive Wi-Fi power saving & MAC randomization
    (!strictDotCfg.networking.networkmanager.wifi.scanRandMacAddress)
    (netCfg.networking.networkmanager.wifi.powersave == false)
    (laptopNetCfg.networking.networkmanager.wifi.powersave == true)
    (laptopNetCfg.networking.networkmanager.wifi.scanRandMacAddress == true)
    (laptopNetCfg.networking.networkmanager.wifi.macAddress == "random")

    # 2. NetworkManager-wait-online is disabled for fast boot
    (netCfg.systemd.services.NetworkManager-wait-online.enable == false)

    # 3. Encrypted DNS-over-TLS / DNSSEC (systemd-resolved) vs plain DNS mode
    (netCfg.services.resolved.enable == true)
    (netCfg.services.resolved.settings.Resolve.DNSOverTLS == "opportunistic")
    (netCfg.services.resolved.settings.Resolve.DNSSEC == "allow-downgrade")
    (netCfg.services.resolved.settings.Resolve.MulticastDNS == false)
    (builtins.elem "1.1.1.1#cloudflare-dns.com" netCfg.networking.nameservers)
    (plainDnsCfg.services.resolved.enable == false)
    (builtins.elem "1.1.1.1" plainDnsCfg.networking.nameservers)
    (strictDotCfg.services.resolved.settings.Resolve.DNSOverTLS == "yes")
    (strictDotCfg.services.resolved.settings.Resolve.DNSSEC == "yes")
    (builtins.elem "9.9.9.9#dns.quad9.net" strictDotCfg.networking.nameservers)

    # 4. mDNS (Avahi) & Tailscale mesh VPN
    (netCfg.services.avahi.enable == true)
    (netCfg.services.avahi.nssmdns4 == true)
    (netCfg.services.tailscale.enable == true)
    (builtins.elem "tailscale0" netCfg.networking.firewall.trustedInterfaces)

    # 5. TCP BBR + fq + MTU probing sysctls
    (netCfg.boot.kernel.sysctl."net.ipv4.tcp_congestion_control" == "bbr")
    (netCfg.boot.kernel.sysctl."net.core.default_qdisc" == "fq")
    (netCfg.boot.kernel.sysctl."net.ipv4.tcp_mtu_probing" == 1)

    # 6. CAKE SQM dispatcher & declarative QoS nftables table generated
    (netCfg.environment.etc ? "NetworkManager/dispatcher.d/90-strata-sqm")
    (netCfg.networking.nftables.tables ? strata_qos)
    (netCfg.networking.nftables.tables.strata_qos.family == "inet")
    (lib.hasInfix "ip dscp set ef" netCfg.networking.nftables.tables.strata_qos.content)

    # 7. RFC 8915 Chrony NTS authenticated time sync & /var/lib/chrony stateless persistence
    (netCfg.services.chrony.enable == true)
    (netCfg.services.chrony.enableNTS == true)
    (netCfg.services.timesyncd.enable == false)
    (builtins.elem "time.cloudflare.com" netCfg.services.chrony.servers)
    (builtins.elem "/var/lib/chrony" netCfg.strata.stateless.resolvedSystemDirectories)
    (!(plainDnsCfg.services.chrony.enable))
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-network" { } ''
  # Exercise the generated dispatcher without touching real links.
  mkdir bin
  cat > bin/tc <<'EOF'
  #!${pkgs.runtimeShell}
  echo "''${0##*/} $*" >> calls
  EOF
  chmod +x bin/tc
  ln -s tc bin/ip
  ln -s tc bin/modprobe
  prepare() {
    sed -e "s|${pkgs.iproute2}/bin|$PWD/bin|g" \
        -e "s|${pkgs.kmod}/bin|$PWD/bin|g" "$1" > dispatch
    : > calls
  }
  prepare ${dispatcher laptopNetCfg}
  bash dispatch wlan0 down
  export CONNECTION_ID=Home
  bash dispatch eth0 down
  bash dispatch wlan0 dhcp4-change
  test ! -s calls
  bash dispatch wlan0 up
  bash dispatch wlan0 down
  diff -u - calls <<'EOF'
  tc qdisc replace dev wlan0 root cake bandwidth 50Mbit rtt 50ms diffserv4 nat dual-srchost no-split-gso
  tc qdisc del dev wlan0 root
  EOF

  prepare ${dispatcher netCfg}
  bash dispatch wlan0 down
  diff -u - calls <<'EOF'
  tc qdisc del dev wlan0 root
  tc qdisc del dev wlan0 ingress
  ip link del ifb4wlan0
  EOF

  echo "PASS: Networking stack (DNS, BBR, CAKE SQM, DSCP/WMM QoS) verified." > "$out"
''
