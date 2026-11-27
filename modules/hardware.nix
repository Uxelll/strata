# StrataOS Hardware Abstraction Layer: Multi-Vendor GPU, Hybrid PRIME Offload,
# CPU Microcode, Firmware Updates (fwupd), Bluetooth, and Hypervisor Guest Agents.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  contract = import ./contract.nix;
  isX86 = pkgs.stdenv.hostPlatform.isx86;
  has = v: builtins.elem v cfg.hardware.gpu;
  isHybrid = has "nvidia" && (has "intel" || has "amd");
  virt = cfg.hardware.virtualization;
  validBus = id: id != null && builtins.match contract.pciBusIdRegex id != null;
in
{
  config = {
    assertions = [
      {
        assertion = !isHybrid || (
          cfg.hardware.prime.nvidiaBusId != null
          && (cfg.hardware.prime.intelBusId != null || cfg.hardware.prime.amdgpuBusId != null)
        );
        message = "Hybrid GPU configurations (NVIDIA + Intel/AMD) require strata.hardware.prime.nvidiaBusId and either intelBusId or amdgpuBusId.";
      }
    ];

    # ── Early KMS & Graphics / Vulkan / VA-API Acceleration ─────────────────
    boot.initrd.kernelModules =
      lib.optional (has "amd") "amdgpu"
      ++ lib.optionals (has "intel") [ "i915" "xe" ];

    hardware.graphics = {
      enable = true;
      enable32Bit = isX86 && (cfg.features.gaming || has "nvidia");
      extraPackages = lib.optional (isX86 && has "intel") pkgs.intel-media-driver;
    };

    services.xserver.videoDrivers =
      (lib.optional (has "amd") "amdgpu")
      ++ (lib.optional (has "intel") "modesetting")
      ++ (lib.optional (has "nvidia") "nvidia");

    hardware.nvidia = lib.mkIf (has "nvidia") {
      modesetting.enable = true;
      powerManagement = {
        enable = true;
        finegrained = isHybrid;
      };
      dynamicBoost.enable = isHybrid || cfg.profile == "laptop";
      open = cfg.hardware.nvidiaOpen;
      nvidiaSettings = true;
      package = config.boot.kernelPackages.nvidiaPackages.stable;

      prime = lib.mkIf isHybrid ({
        offload = {
          enable = true;
          enableOffloadCmd = true;
        };
      }
      // lib.optionalAttrs (validBus cfg.hardware.prime.nvidiaBusId) {
        nvidiaBusId = cfg.hardware.prime.nvidiaBusId;
      }
      // lib.optionalAttrs (validBus cfg.hardware.prime.intelBusId) {
        intelBusId = cfg.hardware.prime.intelBusId;
      }
      // lib.optionalAttrs (validBus cfg.hardware.prime.amdgpuBusId) {
        amdgpuBusId = cfg.hardware.prime.amdgpuBusId;
      });
    };

    # ── Firmware, Microcode & Peripherals ───────────────────────────────────
    hardware.enableAllFirmware = true;
    hardware.cpu.intel.updateMicrocode = isX86;
    hardware.cpu.amd.updateMicrocode = isX86;

    hardware.bluetooth = {
      enable = cfg.features.bluetooth;
      powerOnBoot = cfg.features.bluetooth;
    };

    services.fwupd.enable = cfg.hardware.fwupd;
    services.hardware.bolt.enable = cfg.hardware.thunderbolt;
    hardware.sensor.iio.enable = cfg.hardware.sensors;
    hardware.steam-hardware.enable = cfg.features.gaming;
    hardware.uinput.enable = cfg.features.gaming;
    services.colord.enable = cfg.desktop.enable || cfg.features.printing || cfg.features.scanning;

    systemd.services.strata-battery-charge-limit = lib.mkIf (cfg.hardware.batteryChargeLimit != null) {
      description = "StrataOS Battery Charge End Threshold Enforcer (${toString cfg.hardware.batteryChargeLimit}%)";
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = false;
      };
      script = ''
        for f in /sys/class/power_supply/BAT*/charge_control_end_threshold; do
          [ -w "$f" ] && printf '%s\n' "${toString cfg.hardware.batteryChargeLimit}" > "$f" 2>/dev/null || true
        done
      '';
    };

    services.udev.extraRules = lib.mkIf (cfg.hardware.batteryChargeLimit != null) ''
      SUBSYSTEM=="power_supply", ACTION=="add|change", TAG+="systemd", ENV{SYSTEMD_WANTS}="strata-battery-charge-limit.service"
    '';

    # ── Hypervisor Guest Integrations ───────────────────────────────────────
    services.qemuGuest.enable = lib.mkDefault (virt == "kvm" || virt == "qemu");
    services.spice-vdagentd.enable = lib.mkDefault ((virt == "kvm" || virt == "qemu") && cfg.desktop.enable);
    virtualisation.vmware.guest.enable = lib.mkDefault (virt == "vmware");
    virtualisation.virtualbox.guest.enable = lib.mkDefault (virt == "virtualbox");
    virtualisation.hypervGuest.enable = lib.mkDefault (virt == "hyperv");
  };
}
