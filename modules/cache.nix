# StrataOS Persistent Shader Cache Governance & Quota Enforcement.
{ config, pkgs, ... }:

let
  cfg = config.strata;
  maxGiB = cfg.performance.shaderCacheMaxGiB;
  maxBytes = maxGiB * 1024 * 1024 * 1024;
  maxKiB = maxGiB * 1024 * 1024;
in
{
  config = {
    environment.sessionVariables = {
      MESA_SHADER_CACHE_MAX_SIZE = "${toString maxGiB}G";
      DXVK_STATE_CACHE_PATH = "$HOME/.cache/dxvk";
      VKD3D_SHADER_CACHE_PATH = "$HOME/.cache/vkd3d-proton";
      __GL_SHADER_DISK_CACHE = "1";
      __GL_SHADER_DISK_CACHE_SIZE = toString maxBytes;
      __GL_SHADER_DISK_CACHE_SKIP_CLEANUP = "0";
    };

    systemd.services.strata-shader-cache-prune = {
      description = "StrataOS Persistent GPU Shader Cache Quota Enforcer (${toString maxGiB} GiB)";
      unitConfig.RequiresMountsFor = cfg.stateless.persistRoot;
      serviceConfig = {
        Type = "oneshot";
        IOSchedulingClass = "idle";
        Nice = 19;
      };
      path = [ pkgs.coreutils pkgs.findutils pkgs.gawk ];
      script = ''
        MAX_KIB=${toString maxKiB}
        for home in "${cfg.stateless.persistRoot}"/homes/*; do
          [ -d "$home/.cache" ] || continue
          for sub in mesa_shader_cache mesa_shader_cache_db nvidia/GLCache dxvk vkd3d vkd3d-proton; do
            dir="$home/.cache/$sub"
            [ -d "$dir" ] || continue
            used_kib="$(du -sk "$dir" 2>/dev/null | awk '{print $1}')"
            if [ -n "$used_kib" ] && [ "$used_kib" -gt "$MAX_KIB" ]; then
              find "$dir" -type f -printf '%T@\t%k\t%p\0' 2>/dev/null | sort -z -n | while IFS=$'\t' read -r -d "" _ f_kib f_path; do
                [ "$used_kib" -le "$MAX_KIB" ] && break
                rm -f -- "$f_path" 2>/dev/null || true
                used_kib=$((used_kib - f_kib))
              done
            fi
          done
        done
      '';
    };

    systemd.timers.strata-shader-cache-prune = {
      description = "Daily GPU Shader Cache Quota Check";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = "daily";
        Persistent = true;
        RandomizedDelaySec = "30m";
      };
    };
  };
}
