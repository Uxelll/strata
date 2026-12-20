# Tack Upstream Package Pins (`overlays.tack-pins`)

StrataOS includes an **opt-in** overlay for keeping selected fast-moving open-source packages pinned directly to their newest upstream Git revisions — without bumping all of `nixpkgs` or needing the `tack` binary at build time.

- **Default builds are untouched:** `overlays.tack-pins` is opt-in.
- **Zero runtime overhead:** Nix reads [`.tack/pins.toml`](../.tack/pins.toml) and [`.tack/pins.lock.json`](../.tack/pins.lock.json) directly via `builtins.fetchTree`.
- **Single-app rollback:** Use the recovery command below to revert just one broken update without rolling back your entire OS.

## Enable the overlay

In your NixOS module or custom flake configuration:

```nix
{
  nixpkgs.overlays = [ strata.overlays.tack-pins ];
}
```

## Review a MangoHud revision

Prepare the candidate in a separate Tack checkout. Keep both generated files together in its `.tack` directory. Run these commands in the Strata development shell. Preview reads both pairs without fetching or writing files.

```sh
python3 scripts/tack-pins.py preview /path/to/candidate/.tack
python3 scripts/tack-pins.py test /path/to/candidate/.tack
python3 scripts/tack-pins.py apply /path/to/candidate/.tack --reviewed TOKEN
```

Replace TOKEN with the preview token. Apply builds MangoHud from an isolated copy with the repository’s pinned nixpkgs, then checks both pairs again. A failed build leaves the current pins untouched. The two files are replaced individually, so avoid running a rebuild during publication. If interrupted, run `python3 scripts/tack-pins.py recover` to restore the previous pair from `.tack/previous.bak`. Recovery validates both backup pairs and refuses unrelated edits; concurrent conflicting versions are preserved as sibling `.conflict-*` files for manual recovery. Rebuild the opted-in system separately to activate a change.

## Currently pinned
- `mangohud` (`0.8.4`, submodules enabled)

## Good candidates for Tack pins vs. Flatpak/Distrobox
- **Great for Tack** (small, fast-moving open-source builds that reuse `nixpkgs` patches): `mangohud`, `gamescope`, `gamemode`, `vkbasalt`, `btop`, `fastfetch`, `ripgrep`, `fd`, `zoxide`, `fzf`.
- **Better via Flatpak / AppImage / Distrobox (Arch/AUR):** large closed-source or heavy GUI apps (Discord, Slack, Spotify, browsers, daily GitHub AppImages) where compiling from source is slow.
