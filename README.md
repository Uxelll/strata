# Ebb

A NixOS that forgets by default, and lets you change your mind.

Every boot starts with a fresh root filesystem. What you chose to keep is still
there, everything else is gone from the running system. It is not gone for good:
the roots of earlier boots stay on disk for 30 days, so the file you forgot to
keep is one command away.

```console
$ sudo ebb
drift    3 items (48M) would be lost at the next boot
kept     19 paths, 2 of them added by you
history  14 snapshots, last 6h ago; 9 old roots, last 2d ago
disk     83% free

$ sudo ebb keep /var/lib/my-app
keeping /var/lib/my-app
```

## Ideas

- **Forgetting is safe.** The old root is renamed into the history, not wiped.
- **Keeping takes effect at once.** `ebb keep` needs no rebuild and no reboot.
- **Enabled services keep their data.** Ebb reads state directories from your
  configuration, so there are no presets to pick.
- **It stays NixOS.** Ebb adds one small module. Desktops, users, drivers and
  packages are normal NixOS options.

## Commands

| | |
|---|---|
| `ebb` | overview |
| `ebb drift` | what the next boot would forget |
| `ebb review` | go through that list and decide, on screen |
| `ebb keep PATH` / `ebb drop PATH` | start or stop keeping something |
| `ebb ignore PATH` | hide something from the drift list |
| `ebb log` | snapshots and old roots |
| `ebb find PATH` | earlier versions of a file or directory |
| `ebb restore PATH [--from ID] [--to DEST]` | bring one back; the current version is moved aside |
| `ebb snap [NOTE]` | snapshot now (also happens daily and before every system switch) |
| `ebb tidy [--days N]` | delete old history |

All of them need root, because history holds everyone's files.

## Install

Start any NixOS installer image in UEFI mode, get online, copy this repository
onto the machine, and run this inside it. **It erases the disk you choose**,
after asking you to type its name.

```bash
sudo nix --extra-experimental-features "nix-command flakes" run .#install
```

It asks for the disk, names, desktop (Plasma, GNOME or none) and password. Add
`--encrypt` for full-disk encryption, or see `--help` for unattended use. Your
configuration ends up in `/etc/nixos`, including a copy of Ebb.

## Options

```nix
{
  ebb.enable = true;
  ebb.keep = [ "/var/lib/my-app/" ];    # in addition to what is found
  ebb.forget = [ "/home" ];             # leave out something that is found
  ebb.ignore = [ "/home/*/Downloads" ]; # not worth reporting
  ebb.history.days = 30;
  ebb.history.snapshots = "daily";
}
```

`/home` is kept as a whole. Put it in `ebb.forget` to have fresh homes too, and
then keep single paths inside it.

## How it works

One btrfs filesystem holds `root`, `nix`, `keep` and `past`. In the initrd, before
the root is mounted, `ebb boot turn`:

1. collects kept files from the last root into `keep`,
2. creates a new root next to it and copies the kept files in,
3. moves the last root to `past/roots` and the new one into place.

These are renames, so a power cut leaves either the old root or a complete new
one. `ebb boot bind` then mounts the kept directories from `keep`.

| | |
|---|---|
| `src/boot.rs` | the two boot steps |
| `src/rules.rs` | what is kept and ignored |
| `src/drift.rs` | finding what would be lost |
| `src/history.rs` | timeline, restore, pruning |
| `src/keep.rs` | changing the rules on a running system |
| `src/review.rs`, `src/ui.rs` | terminal interface |
| `nix/module.nix`, `nix/state.nix` | NixOS integration, finding state |
| `nix/install.sh`, `template/` | installer and what it writes |

## Limits

- Kept *files* are copied at boot and collected at the next one. Directories are
  live. Deleting a kept file does not last; use `ebb drop`.
- History is on the same disk. It is not a backup.
- To undo a system change, pick an older generation in the boot menu. That does
  not touch your data, and `ebb restore` does not touch the system.
- Ebb needs btrfs and UEFI. It can't convert an existing installation.
- Data left over from a dropped path is moved to `/keep/.ebb/replaced` when you
  keep that path again.
- Hibernation is accounted for in the boot order, but not tested.

## Development

```bash
nix develop -c cargo test
```

```bash
nix flake check -L -j3
```

The second one installs Ebb in a virtual machine, then boots copies of that disk
side by side through reboots, a crash, drops and restores.
