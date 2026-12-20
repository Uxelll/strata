# Tack Upstream Package Pins (`overlays.tack-pins`)

StrataOS includes an **opt-in** overlay for keeping selected fast-moving open-source packages pinned directly to their newest upstream Git revisions — without bumping all of `nixpkgs` or needing the `tack` binary at build time.

- **Default builds are untouched:** `overlays.tack-pins` is opt-in.
- **Zero runtime overhead:** Nix reads [`.tack/pins.toml`](../.tack/pins.toml) and [`.tack/pins.lock.json`](../.tack/pins.lock.json) directly via `builtins.fetchTree`.
- **Single-app rollback:** Run `tack undo` to revert just one broken update without rolling back your entire OS.

## Enable the overlay

In your NixOS module or custom flake configuration:

```nix
{
  nixpkgs.overlays = [ strata.overlays.tack-pins ];
}
```

## Add, bump, or roll back a package

1. **Add or update a pin** (from the repo root):
   ```sh
   tack rm <name>   # only when replacing an existing pin
   tack add --fetch [--submodules] <name> 'git+https://github.com/<org>/<repo>?rev=<commit-sha>'
   ```
2. **Add a recipe** in [`nix/tack-pins.nix`](../nix/tack-pins.nix) (only needed the first time for a new package):
   ```nix
   recipes = prev: {
     <name> = pin: prev.<name>.overrideAttrs (_: {
       version = versionFor "<name>" pin;
       src = (builtins.fetchTree pin).outPath;
     });
   };
   ```
3. **Verify:**
   ```sh
   nix build --no-link .#checks.x86_64-linux.tack-pins
   ```
4. **Roll back** if an upstream update breaks:
   ```sh
   tack undo
   ```

## Currently pinned
- `mangohud` (`0.8.4`, submodules enabled)

## Good candidates for Tack pins vs. Flatpak/Distrobox
- **Great for Tack** (small, fast-moving open-source builds that reuse `nixpkgs` patches): `mangohud`, `gamescope`, `gamemode`, `vkbasalt`, `btop`, `fastfetch`, `ripgrep`, `fd`, `zoxide`, `fzf`.
- **Better via Flatpak / AppImage / Distrobox (Arch/AUR):** large closed-source or heavy GUI apps (Discord, Slack, Spotify, browsers, daily GitHub AppImages) where compiling from source is slow.
