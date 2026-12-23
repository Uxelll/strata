# The mounts of an Ebb system. All state is on one btrfs filesystem:
#
#   root         /      a new, empty subvolume on every boot
#   nix          /nix   the store
#   keep         /keep  everything that stays, laid out like /
#   past/roots          the roots of earlier boots
#   past/keeps          snapshots of keep
device:
let
  mount = options: {
    inherit device;
    fsType = "btrfs";
    neededForBoot = true;
    options = [ "noatime" "compress=zstd:1" ] ++ options;
  };
in
{
  "/" = mount [ "subvol=root" ];
  "/nix" = mount [ "subvol=nix" ];
  "/keep" = mount [ "subvol=keep" ];
  # The top level, for reaching the past. Only root may enter: old roots hold
  # old copies of everyone's files, and programs that were patched since.
  "/.ebb" = mount [ "subvolid=5" "nosuid" "nodev" ] // { neededForBoot = false; };
}
