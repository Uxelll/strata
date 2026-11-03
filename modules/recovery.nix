# StrataOS Recovery & Persistent State Protection: Automated Read-Only Btrfs Snapshots
# of `/persist` into `/persist/.snapshots` with Bounded Retention.
{ config, pkgs, ... }:

let
  cfg = config.strata;
  persistRoot = cfg.stateless.persistRoot;
  snapDir = "${persistRoot}/.snapshots";
in
{
  config = {
    systemd.services.strata-persist-snapshot = {
      description = "StrataOS Automated Read-Only Btrfs Snapshot of ${persistRoot}";
      serviceConfig = {
        Type = "oneshot";
        IOSchedulingClass = "idle";
        Nice = 19;
      };
      path = [ pkgs.btrfs-progs pkgs.coreutils pkgs.findutils pkgs.gnugrep ];
      script = ''
        set -eu
        [ -d "${snapDir}" ] || mkdir -p "${snapDir}"
        if ! ${pkgs.util-linux}/bin/findmnt -n -o FSTYPE "${persistRoot}" 2>/dev/null | grep -q "^btrfs$"; then
          exit 0
        fi
        ts="$(date -u +%Y%m%dT%H%M%SZ)"
        target="${snapDir}/auto-$ts"
        if [ ! -e "$target" ]; then
          btrfs subvolume snapshot -r "${persistRoot}" "$target" >/dev/null
        fi
        # Prune oldest automated snapshots beyond the newest 14
        ls -1dt "${snapDir}"/auto-* 2>/dev/null | tail -n +15 | while read -r old_snap; do
          [ -n "$old_snap" ] && btrfs subvolume delete "$old_snap" >/dev/null 2>&1 || true
        done
      '';
    };

    systemd.timers.strata-persist-snapshot = {
      description = "Daily Read-Only Btrfs Snapshot of ${persistRoot}";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = "daily";
        Persistent = true;
        RandomizedDelaySec = "15m";
      };
    };
  };
}
