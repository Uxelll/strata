#!/usr/bin/env bash
# Only executed by the disposable guest. The driver supplies phase and secrets.
set -euo pipefail
: "${target_id:?missing disposable disk id}" "${phase:?missing test phase}" "${encrypted:?missing disk mode}"
[[ $target_id =~ ^strata-[0-9a-f]{12}$ && $encrypted =~ ^(true|false)$ ]]
[[ $phase == install || $phase == first || $phase == second ]]
[[ $(systemd-detect-virt) == kvm || $(systemd-detect-virt) == qemu ]]
[[ -d /sys/firmware/efi && $(cat /sys/block/vda/serial) == "$target_id" ]]
[[ $(cat /sys/block/vdb/ro) == 1 && $(cat /sys/block/vdb/serial) == strata-fixture ]]
exec >/dev/ttyS0 2>&1
trap 'echo "STRATA FAILED $phase at line $LINENO"; systemctl poweroff' ERR
echo "STRATA START $phase"
if [[ $phase == install ]]; then
  : "${password:?missing guest password}"
  test -x /etc/strata/live-installer
  test "$(hostname)" = strata-origin-live
  test "$(lsblk -rn -o TYPE /dev/vda)" = disk
  test -z "$(blkid -p /dev/vda || true)"
  systemctl stop display-manager.service
  flake=/etc/strata/flake
  umask 077
  password="$password" jq --argjson encrypted "$encrypted" \
    '.storage.disk="/dev/vda" | .storage.encryption=$encrypted | .password=env.password' \
    "$flake/manifest.origin.json" > /run/plan.json
  if ! strata-priv-helper exec-install --target-root /mnt --flake-dir "$flake" \
      </run/plan.json >/run/install-result 2>&1; then
    tail -c 3000 /run/install-result | sed "s/$password/[redacted]/g"
    false
  fi
  rm /run/plan.json
  grep 'Stage timings' /tmp/strata-install.log
  test -s /mnt/persist/etc/nixos/manifest.json
  jq -e --argjson encrypted "$encrypted" \
    '.storage.encryption == $encrypted and (has("password") or has("luksPassword") or has("passwordHash") or (.storage | has("luksKeyFile")) | not)' \
    /mnt/persist/etc/nixos/manifest.json
  test "$(stat -c %a /mnt/persist/secrets/user.passwd)" = 600
  test -s /mnt/boot/EFI/BOOT/BOOTX64.EFI
else
  test "$SUDO_USER" = user
  test "$(hostname)" = strata-origin
  test ! -e /etc/strata/live-installer
  test "$(findmnt -no FSTYPE /)" = tmpfs
  test "$(findmnt -no FSTYPE /persist)" = btrfs
  types=$(lsblk -rn -o TYPE /dev/vda)
  if [[ $encrypted == true ]]; then
    grep -qx crypt <<< "$types"
  else
    [[ $types != *crypt* ]]
  fi
  timeout 60 bash -c 'until ip -4 route show default | grep -q "^default"; do sleep 1; done'
  if [[ $phase == first ]]; then
    echo "$target_id" >/root-transient
    echo "$target_id" >/persist/recover-me
    cp /etc/machine-id /persist/test-machine-id
    systemctl start strata-persist-snapshot.service
    rm /persist/recover-me
  else
    test ! -e /root-transient
    cmp /etc/machine-id /persist/test-machine-id
    snapshot=$(find /persist/.snapshots -name recover-me -print -quit)
    test -n "$snapshot"
    btrfs property get "$(dirname "$snapshot")" ro | grep -qx ro=true
    cp "$snapshot" /persist/restored
    grep -qx "$target_id" /persist/restored
  fi
fi
sync
echo "STRATA PASS $phase"
systemctl poweroff
exit 0
