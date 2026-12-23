# Installs Ebb on an empty disk. Wrapped by installer.nix, which sets SOURCE and
# RELEASE and puts the tools on PATH.

usage() {
  cat <<'TEXT'
ebb-install: put NixOS with Ebb on a disk. Everything on that disk is erased.

  --disk DEVICE            whole disk, such as /dev/nvme0n1
  --host NAME              name of the machine
  --user NAME              your login name
  --desktop KIND           plasma, gnome or none
  --timezone ZONE          such as Europe/Zurich (default UTC)
  --encrypt                encrypt the disk with a passphrase

Anything left out is asked for. For unattended use:

  --password-file FILE     login password, in plain text
  --passphrase-file FILE   disk passphrase
  --system PATH            install this built system instead of building one
  --yes                    erase without asking
TEXT
}

die() { echo "ebb-install: $*" >&2; exit 1; }
step() { printf '\n\033[1m%s\033[0m\n' "$*"; }

# With --yes nothing may stop to ask, even in a terminal.
interactive() { [ -z "$yes" ] && [ -t 0 ]; }

ask() { # ask VARIABLE QUESTION DEFAULT
  [ -z "${!1}" ] || return 0
  if interactive; then read -rp "$2${3:+ [$3]}: " "$1"; fi
  [ -n "${!1}" ] || printf -v "$1" %s "$3"
  [ -n "${!1}" ] || die "$2? It has to be given, see --help"
}

disk='' host='' user='' desktop='' timezone='' encrypt=''
password_file='' passphrase_file='' system='' yes=''
while [ $# -gt 0 ]; do
  case $1 in
    --encrypt) encrypt=yes; shift; continue ;;
    --yes) yes=yes; shift; continue ;;
    -h | --help) usage; exit ;;
  esac
  [ $# -ge 2 ] || die "$1 needs a value, or is unknown; see --help"
  case $1 in
    --disk) disk=$2 ;;
    --host) host=$2 ;;
    --user) user=$2 ;;
    --desktop) desktop=$2 ;;
    --timezone) timezone=$2 ;;
    --password-file) password_file=$2 ;;
    --passphrase-file) passphrase_file=$2 ;;
    --system) system=$2 ;;
    *) die "unknown option $1; see --help" ;;
  esac
  shift 2
done

[ "$(id -u)" = 0 ] || die "needs root"
[ -d /sys/firmware/efi ] || die "this machine was not started in UEFI mode"

# --- Questions, all before anything is touched ---------------------------------

if [ -z "$disk" ]; then
  lsblk -dpo NAME,SIZE,MODEL,TYPE | grep -E 'NAME|disk$' || true
fi
ask disk "Disk to erase" ""
ask host "Machine name" ebb
ask user "Login name" ""
ask desktop "Desktop (plasma, gnome, none)" plasma
ask timezone "Time zone" UTC

# These end up inside Nix strings.
[[ $host =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || die "machine name: use a-z, 0-9 and -"
[[ $user =~ ^[a-z_][a-z0-9_-]{0,30}$ && $user != root ]] || die "login name: use a-z, 0-9, _ and -"
[[ $timezone =~ ^[A-Za-z0-9_+/-]+$ ]] || die "unknown time zone $timezone"
[[ $desktop =~ ^(plasma|gnome|none)$ ]] || die "desktop: plasma, gnome or none"

[ -b "$disk" ] || die "$disk is not a disk"
disk=$(realpath "$disk")
[ "$(lsblk -dno TYPE "$disk")" = disk ] || die "$disk is not a whole disk"
[ "$(lsblk -dno RO "$disk" | tr -d ' ')" = 0 ] || die "$disk is read-only"
if lsblk -nro MOUNTPOINTS "$disk" | grep -q .; then
  die "$disk is in use (mounted, or swap)"
fi
# LVM, RAID or an open encrypted volume may use it without a mount.
if lsblk -nro TYPE "$disk" | grep -qvE '^(disk|part)$'; then
  die "$disk is part of an active volume"
fi
! mountpoint -q /mnt || die "something is mounted at /mnt"

if [ -n "$encrypt" ] && [ -z "$passphrase_file" ]; then
  interactive || die "--passphrase-file is needed"
fi
if [ -n "$password_file" ]; then
  password=$(cat "$password_file")
else
  interactive || die "--password-file is needed"
  read -rsp "Password for $user: " password; echo
  read -rsp "Once more: " again; echo
  [ "$password" = "$again" ] || die "the passwords differ"
fi
[ -n "$password" ] || die "the password is empty"
hash=$(printf %s "$password" | mkpasswd --stdin)

if [ -z "$yes" ]; then
  step "This erases everything on $disk:"
  lsblk -o NAME,SIZE,FSTYPE,LABEL,MODEL "$disk"
  read -rp "Type $disk to go on: " answer
  [ "$answer" = "$disk" ] || die "stopped, nothing was changed"
fi

# --- Disk ----------------------------------------------------------------------

opened=''
cleanup() {
  if mountpoint -q /mnt; then umount -R /mnt || true; fi
  if [ -n "$opened" ]; then cryptsetup close ebb || true; fi
}
trap cleanup EXIT

step "Preparing $disk"
wipefs -qaf "$disk"
sfdisk -q --wipe always --wipe-partitions always "$disk" <<'TEXT'
label: gpt
size=1GiB, type=uefi, name=ebb-boot
type=linux, name=ebb
TEXT
udevadm settle
mapfile -t parts < <(lsblk -nrpo NAME,TYPE "$disk" | awk '$2 == "part" { print $1 }')
[ "${#parts[@]}" = 2 ] || die "partitioning did not work"
boot=${parts[0]} main=${parts[1]}

mkfs.vfat -F32 -n EBB-BOOT "$boot" >/dev/null
if [ -n "$encrypt" ]; then
  key=(--verify-passphrase)
  unlock=()
  if [ -n "$passphrase_file" ]; then
    key=(--key-file "$passphrase_file")
    unlock=("${key[@]}")
  fi
  cryptsetup luksFormat --batch-mode --type luks2 "${key[@]}" "$main"
  cryptsetup open --allow-discards "${unlock[@]}" "$main" ebb
  opened=yes
  device=/dev/mapper/ebb
else
  device=$main
fi
mkfs.btrfs -q -f -L ebb "$device"

mount --mkdir -t btrfs -o subvolid=5 "$device" /mnt
chmod 0700 /mnt
for volume in root nix keep; do btrfs -q subvolume create "/mnt/$volume"; done
umount /mnt

attach() { mount --mkdir -t btrfs -o "noatime,compress=zstd:1,subvol=$1" "$device" "$2"; }
attach root /mnt
attach nix /mnt/nix
attach keep /mnt/keep
mount --mkdir -o umask=0077 "$boot" /mnt/boot

# --- Configuration -------------------------------------------------------------

step "Writing the configuration"
udevadm settle
uuid() { blkid -s UUID -o value "$1"; }
etc=/mnt/keep/etc/nixos
mkdir -p $etc
install -d -m 0700 /mnt/keep/.ebb /mnt/keep/.ebb/passwords
(umask 077; printf '%s\n' "$hash" > "/mnt/keep/.ebb/passwords/$user")

cp -r --no-preserve=mode,ownership "$SOURCE" $etc/ebb
for file in flake.nix configuration.nix; do
  sed -e "s|@HOST@|$host|g" -e "s|@USER@|$user|g" -e "s|@TIMEZONE@|$timezone|g" \
    -e "s|@RELEASE@|$RELEASE|g" "$SOURCE/template/$file" > $etc/$file
done
cp --no-preserve=mode "$SOURCE/template/$desktop.nix" $etc/desktop.nix
nixos-generate-config --root /mnt --no-filesystems --show-hardware-config > $etc/hardware.nix

{
  echo "# Written by ebb-install."
  echo "{"
  if [ -n "$encrypt" ]; then
    echo "  boot.initrd.luks.devices.ebb = {"
    echo "    device = \"/dev/disk/by-uuid/$(uuid "$main")\";"
    echo "    # Lets the SSD reclaim space. Reveals which blocks are unused."
    echo "    allowDiscards = true;"
    echo "  };"
    echo "  ebb.device = \"/dev/mapper/ebb\";"
  else
    echo "  ebb.device = \"/dev/disk/by-uuid/$(uuid "$main")\";"
  fi
  echo "  fileSystems.\"/boot\" = {"
  echo "    device = \"/dev/disk/by-uuid/$(uuid "$boot")\";"
  echo "    fsType = \"vfat\";"
  echo "    options = [ \"umask=0077\" ];"
  echo "  };"
  echo "}"
} > $etc/disk.nix

# --- System --------------------------------------------------------------------

step "Installing (this downloads several gigabytes for a desktop)"
if [ -n "$system" ]; then
  nixos-install --root /mnt --no-root-password --no-channel-copy --system "$system"
else
  export NIX_CONFIG="extra-experimental-features = nix-command flakes"
  nix flake lock "path:$etc"
  nixos-install --root /mnt --no-root-password --no-channel-copy --flake "path:$etc#$host"
fi

cleanup
trap - EXIT
step "Done. Restart, and log in as $user."
echo "The configuration is in /etc/nixos. \`sudo ebb\` shows what the next boot will forget."
