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
  config = lib.mkMerge [
    (lib.mkIf recCfg.enable {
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
          avail_pct="$(btrfs filesystem usage -b "${persistRoot}" 2>/dev/null | awk '
            /Device size:/ { total = $3 }
            /Free \(estimated\):/ { free = $3 }
            END { if (total > 0 && free >= 0) printf "%d\n", (free * 100) / total }
          ')"
          if [ -z "$avail_pct" ]; then
            avail_pct="$(df -P "${persistRoot}" 2>/dev/null | awk 'NR==2 { gsub(/%/, "", $5); print 100 - $5 }')"
          fi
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
            if [ -n "$old_snap" ]; then
              if ! btrfs subvolume delete "$old_snap" >/dev/null; then
                echo "Warning: failed to delete expired Btrfs snapshot $old_snap" >&2
              fi
            fi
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
    })

    (lib.mkIf recCfg.bootHealthCheck {
      systemd.services.strata-boot-health = {
        description = "StrataOS Boot Health Attestation & Readiness Guard";
        wantedBy = [ "multi-user.target" ];
        after = [ "local-fs.target" "systemd-tmpfiles-setup.service" ];
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
          RuntimeDirectory = "strata";
          RuntimeDirectoryMode = "0755";
        };
        path = [ pkgs.coreutils pkgs.jq pkgs.systemd pkgs.util-linux ];
        script = ''
          set -eu
          ts="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
          kernel="$(uname -r)"
          root_fs="$(findmnt -n -o FSTYPE / 2>/dev/null || echo unknown)"
          persist_fs="$(findmnt -n -o FSTYPE "${persistRoot}" 2>/dev/null || echo unmounted)"
          persist_ok=false
          if [ "$persist_fs" != "unmounted" ] && [ -w "${persistRoot}" ]; then
            persist_ok=true
          fi
          failed_json="$(systemctl --failed --no-legend --plain 2>/dev/null | jq -R -s 'split("\n") | map(select(length > 0) | split(" ")[0])')"
          failed_count="$(printf '%s\n' "$failed_json" | jq 'length')"
          ok=false
          if [ "$persist_ok" = "true" ] && [ "$failed_count" -eq 0 ]; then
            ok=true
          fi
          report="$(jq -cn \
            --arg ts "$ts" \
            --arg kernel "$kernel" \
            --arg rootFs "$root_fs" \
            --arg persistFs "$persist_fs" \
            --argjson persistOk "$persist_ok" \
            --argjson failedUnits "$failed_json" \
            --argjson ok "$ok" \
            '{ok: $ok, timestampUtc: $ts, kernel: $kernel, rootFs: $rootFs, persistFs: $persistFs, persistOk: $persistOk, failedUnits: $failedUnits}')"
          tmp="/run/strata/boot-health.json.tmp"
          printf '%s\n' "$report" > "$tmp"
          mv -f "$tmp" /run/strata/boot-health.json
          if [ -d /var/log ] && [ -w /var/log ]; then
            printf '%s\n' "$report" >> /var/log/strata-boot-health.jsonl
          fi
        '';
      };
    })
  ];
}
