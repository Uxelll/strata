# StrataOS Recovery & Persistent State Protection: Automated Read-Only Btrfs Snapshots
# of `/persist` into `/persist/.snapshots` with Space Watermark Guard & Configurable Retention.
{ config, lib, pkgs, ... }:

let
  cfg = config.strata;
  recCfg = cfg.recovery;
  persistRoot = cfg.stateless.persistRoot;
  snapDir = "${persistRoot}/.snapshots";
in
{
  config = lib.mkIf recCfg.enable {
    systemd.services.strata-persist-snapshot = {
      description = "StrataOS Automated Read-Only Btrfs Snapshot of ${persistRoot}";
      unitConfig.RequiresMountsFor = persistRoot;
      serviceConfig = {
        Type = "oneshot";
        IOSchedulingClass = "idle";
        Nice = 19;
      };
      path = [ pkgs.btrfs-progs pkgs.coreutils pkgs.findutils pkgs.gawk pkgs.gnugrep ];
      script = ''
        set -eu
        [ -d "${snapDir}" ] || mkdir -p "${snapDir}"
        if ! ${pkgs.util-linux}/bin/findmnt -n -o FSTYPE "${persistRoot}" 2>/dev/null | grep -q "^btrfs$"; then
          exit 0
        fi
        avail_pct="$(df -P "${persistRoot}" 2>/dev/null | awk 'NR==2 { gsub(/%/, "", $5); print 100 - $5 }')"
        if [ -n "$avail_pct" ] && [ "$avail_pct" -lt ${toString recCfg.minFreePercent} ]; then
          echo "Skipping automated snapshot: ${persistRoot} free space ($avail_pct%) below ${toString recCfg.minFreePercent}% threshold." >&2
          exit 0
        fi
        ts="$(date -u +%Y%m%dT%H%M%SZ)"
        target="${snapDir}/auto-$ts"
        if [ ! -e "$target" ]; then
          btrfs subvolume snapshot -r "${persistRoot}" "$target" >/dev/null
        fi
        # Prune oldest automated snapshots beyond configured retention (ISO-8601 UTC names sort chronologically)
        find "${snapDir}" -mindepth 1 -maxdepth 1 -type d -name 'auto-*' 2>/dev/null | sort -r | tail -n +${toString (recCfg.retention + 1)} | while IFS= read -r old_snap; do
          [ -n "$old_snap" ] && btrfs subvolume delete "$old_snap" >/dev/null 2>&1 || true
        done
      '';
    };

    systemd.timers.strata-persist-snapshot = {
      description = "Automated Read-Only Btrfs Snapshot of ${persistRoot} (${recCfg.schedule})";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = recCfg.schedule;
        Persistent = true;
        RandomizedDelaySec = "15m";
      };
    };
  };
}
