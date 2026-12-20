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
  # blkid exits 2 only when it cannot identify any signature.
  status=0
  blkid -p /dev/vda || status=$?
  test "$status" = 2
  systemctl stop display-manager.service
  flake=/etc/strata/flake
  # Keep the secret plan private without restricting the installed Nix store.
  install -m 600 /dev/null /run/plan.json
  gnome="${gnome:-false}" password="$password" jq --argjson encrypted "$encrypted" \
    'if env.gnome == "true" then .desktop.environment="gnome" else . end | .storage.disk="/dev/vda" | .storage.encryption=$encrypted | .password=env.password' \
    "$flake/manifest.origin.json" > /run/plan.json
  # A valid manifest with an unavailable package must fail before Disko.
  install -m 600 /dev/null /run/unbuildable.json
  jq '.extraPackages=["strataMissingPreflightFixture"]' /run/plan.json >/run/unbuildable.json
  if strata-priv-helper exec-install --target-root /mnt --flake-dir "$flake" \
      </run/unbuildable.json >/run/preflight-result 2>&1; then
    echo "Unexpected success for unbuildable target"
    false
  fi
  rm /run/unbuildable.json
  grep -q 'Target build failed' /run/preflight-result
  status=0
  blkid -p /dev/vda || status=$?
  test "$status" = 2
  if ! strata-priv-helper exec-install --target-root /mnt --flake-dir "$flake" \
      </run/plan.json >/run/install-result 2>&1; then
    tail -c 3000 /run/install-result | sed "s/$password/[redacted]/g"
    false
  fi
  rm /run/plan.json
  grep 'Stage timings' /tmp/strata-install.log
  test -s /mnt/persist/etc/nixos/manifest.json
  if [[ ${gnome:-false} == true ]]; then
    jq -e '.desktop.environment == "gnome"' /mnt/persist/etc/nixos/manifest.json
  fi
  jq -e --argjson encrypted "$encrypted" \
    '.storage.encryption == $encrypted and (has("password") or has("luksPassword") or has("passwordHash") or (.storage | has("luksKeyFile")) | not)' \
    /mnt/persist/etc/nixos/manifest.json
  test "$(stat -c %a /mnt/persist/secrets/user.passwd)" = 600
  test -s /mnt/boot/EFI/BOOT/BOOTX64.EFI
else
  test "$SUDO_USER" = user
  test "$(hostname)" = strata-origin
  test ! -e /etc/strata/live-installer
  if [[ ${gnome:-false} == true ]]; then
    if [[ $phase == second ]]; then
      # Inventory the installed closure once, before the memory checkpoint.
      if [[ ${inventory:-false} == true ]]; then
        nix-store -qR /run/current-system | sed 's|^/nix/store/|STORE |'
      fi
      echo "STRATA READY"
      read -r challenge
      [[ $challenge =~ ^x?[0-9a-f]{12}$ ]]
      echo "STRATA RESPONSE $challenge"
      if [[ $challenge == x* ]]; then
        # The first MiB holds this script. Bypass the restored page cache for
        # the new read-only header and Nix export following it.
        dd if=/dev/vdb bs=4096 skip=256 count=1 iflag=direct status=none > /run/strata-header
        read -r token system blocks < /run/strata-header
        test "$token" = "$challenge"
        [[ $system =~ ^/nix/store/[a-z0-9]{32}-nixos-system-strata-origin-[a-zA-Z0-9.+_-]+$ ]]
        [[ $blocks =~ ^[0-9]+$ ]]
        if ((blocks)); then
          dd if=/dev/vdb bs=4096 skip=257 count="$blocks" iflag=direct status=none |
            nix-store --import > /dev/null
        fi
        if ! "$system/bin/switch-to-configuration" test > /run/strata-switch.log 2>&1; then
          tail -20 /run/strata-switch.log
          false
        fi
        test "$(readlink -f /run/current-system)" = "$system"
        echo "STRATA ACTIVE $system"
        desktop="$system/sw/bin/strata-desktop"
        helper="$system/sw/bin/strata-priv-helper"
        readlink -f "$desktop" "$helper"
        sudo -H -u user env STRATA_SELF_TEST=1 "$desktop" |
          grep -F 'self-test OK (edition=origin, host=strata-origin,'
        if rejection=$(sudo -H -u user "$helper" write-manifest </dev/null 2>&1); then
          false
        fi
        grep -F 'write-manifest requires --target' <<<"$rejection"
      fi
    fi
    test "$(nix --extra-experimental-features nix-command eval --impure --expr 'let m = builtins.fromJSON (builtins.readFile /etc/strata/activated-manifest.json); in m.edition == "origin" && m.desktop.environment == "gnome"')" = true
    systemctl is-active display-manager
    executables=$(ps -u user -o exe)
    grep -E "/bin/(gnome-shell|[.]gnome-shell-wrapped)$" <<<"$executables"
  fi
  test "$(findmnt -no FSTYPE /)" = tmpfs
  test "$(findmnt -no FSTYPE /persist)" = btrfs
  source=$(findmnt -no SOURCE /persist)
  source=${source%%\[*}
  if [[ $encrypted == true ]]; then
    test "$(blkid -s TYPE -o value /dev/vda2)" = crypto_LUKS
    test "$source" -ef /dev/mapper/cryptstrata
  else
    test "$(blkid -s TYPE -o value /dev/vda2)" = btrfs
    test "$source" -ef /dev/vda2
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
