# Networking Stack Verification Check: Adaptive Wi-Fi Power, DNS Profiles, TCP BBR, CAKE SQM, and DSCP QoS.
{ lib, strataLib, pkgs }:

let
  netCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "desktop";
      storage.disk = "/dev/vda";
      network = {
        dns = "cloudflare";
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

  laptopNetCfg = (strataLib.mkStrataSystem {
    strata = {
      profile = "laptop";
      storage.disk = "/dev/vda";
    };
  }).config;

  assertions = [
    # 1. Adaptive Wi-Fi power saving: false on desktop, true on laptop by default
    (netCfg.networking.networkmanager.wifi.powersave == false)
    (laptopNetCfg.networking.networkmanager.wifi.powersave == true)

    # 2. NetworkManager-wait-online is disabled for fast boot
    (netCfg.systemd.services.NetworkManager-wait-online.enable == false)

    # 3. Cloudflare DNS servers configured
    (builtins.elem "1.1.1.1" netCfg.networking.nameservers)

    # 4. TCP BBR + fq + MTU probing sysctls
    (netCfg.boot.kernel.sysctl."net.ipv4.tcp_congestion_control" == "bbr")
    (netCfg.boot.kernel.sysctl."net.core.default_qdisc" == "fq")
    (netCfg.boot.kernel.sysctl."net.ipv4.tcp_mtu_probing" == 1)

    # 5. CAKE SQM dispatcher & declarative QoS nftables table generated
    (netCfg.environment.etc ? "NetworkManager/dispatcher.d/90-strata-sqm")
    (netCfg.networking.nftables.tables ? strata_qos)
    (netCfg.networking.nftables.tables.strata_qos.family == "inet")
    (lib.hasInfix "ip dscp set ef" netCfg.networking.nftables.tables.strata_qos.content)
  ];
in
assert lib.all (x: x) assertions;
pkgs.runCommandLocal "check-strata-network" { } ''
  echo "PASS: Networking stack (DNS, BBR, CAKE SQM, DSCP/WMM QoS) verified." > "$out"
''
