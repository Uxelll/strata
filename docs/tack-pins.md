# Tack Upstream Package Pins (`overlays.tack-pins`)

StrataOS maintainers can review upstream Git revisions independently of the `nixpkgs` and `disko` inputs in `flake.lock`. The **opt-in** overlay reuses nixpkgs package recipes. Nix reads [the spec](../.tack/pins.toml) and [the lock](../.tack/pins.lock.json) directly and fetches sources with `builtins.fetchTree`. Only candidate preparation needs Tack.

In Control Center, open **Apps → Sources → Tack pins** to browse the configured flake by package or repository. Filter tabs (**All**, **Installed**, **Tracked**, **Updates**) narrow the list by install status (including built-in system tools and `-unwrapped` aliases like `fastfetch-unwrapped`), tracked overrides, or discovered updates. Badges highlight **Installed**, **Built-in**, **Tracked**, **Not installed** (when tracking an uninstalled package), and **Catalog differs** (when a tracked revision differs from Strata's reviewed catalog). The browser validates the pin files against the catalog shipped with Control Center. **Check tags** contacts the selected upstream for numeric release tags; **Check tracked** checks every tracked pin concurrently in one click. **Reload pins** refreshes local data and clears previous results.

When Tack is off, the browser only inspects pins and checks tags. The toggle enables the overlay for the selected packages saved in the manifest. Tracking, untracking, reviewing an update, and rolling back a pin write `strata.tack` in the manifest and require a normal rebuild review to take effect. Pins describe the checkout and may differ from installed versions. Enabling the overlay changes package resolution without installing a package. Control Center still declares nixpkgs attributes in `strata.extraPackages`. Flatpak installation and AppImage execution remain separate.

## Enable the overlay

Control Center manages selected pins through `strata.tack` in `manifest.json`:

```json
{
  "tack": {
    "enabled": true,
    "pins": {
      "btop": {
        "current": {
          "rev": "<40-character lowercase git revision>",
          "narHash": "sha256-<SRI hash>"
        },
        "previous": null
      }
    }
  }
}
```

The overlay applies only when `enabled` is true and at least one pin is selected. `previous` defaults to `null`; after an update it keeps one earlier revision for rollback. Names must come from the reviewed catalog, and revisions and hashes must use canonical forms. Invalid or unknown settings fail manifest validation and system evaluation.

Maintainers can also apply the full reviewed catalog from a NixOS module or custom flake configuration:

```nix
{
  nixpkgs.overlays = [ strata.overlays.tack-pins ];
}
```

Control Center's `strata.tack` selection overrides only the selected pins' revision and NAR hash while reusing the catalog's reviewed URL, submodule policy, and recipe. An untracked pin is not overridden. Updates chosen in Control Center change the manifest, not `.tack/pins.toml` or `.tack/pins.lock.json`.

## Track, update, and roll back in Control Center

Enable Tack with the switch in **Apps → Sources → Tack pins**. With Tack enabled:

- **Track** saves the catalog revision for that package in `strata.tack.pins`; **Untrack** removes it after confirmation.
- **Check tags** (single pin) and **Check tracked** (all tracked pins in parallel) check tracked or catalog revisions against upstream numeric release tags (`vX.Y.Z`, `<name>-vX.Y.Z`, `release-X.Y.Z`). A newer tag shows **Review update**. Reviewing a candidate verifies that the tag still points to the expected revision, fetches its source NAR hash with Nix, and opens a confirmation (including app install status) before saving. The saved change opens the normal Updates review.
- **Use catalog** appears when a tracked pin differs from Strata's reviewed catalog revision, letting you sync back to the catalog pin while keeping the prior revision for rollback.
- **Roll back** restores the one saved previous revision for a tracked pin, clears `previous`, and opens the Updates review. A pin stores at most one previous revision; a second update replaces it. Rollback clears `previous`, so another rollback is unavailable until the next update.

Control Center performs no background polling and makes no network request until you click **Check tags**, **Check tracked**, or connect via **Review update**. Failed fetches, stale pin files, stale manifests, invalid hashes, and validation failures leave the manifest unchanged. The same pin files are still required for the catalog; Control Center does not rewrite them.

## Review a revision

Every pin stays at its exact revision until explicitly changed. To list validated catalog pins, run `python3 scripts/tack-pins.py list` (or `--json`). To check for updates, run `python3 scripts/tack-pins.py look btop fd` or `python3 scripts/tack-pins.py look --all --json` in the development shell. This reads Git tags for the selected sources (concurrently for multiple pins) without changing any files. It compares numeric tags such as `1.2.3`, `v1.2.3`, `<name>-v1.2.3`, or `release-1.2.3` using the prefix on the pinned commit. It skips prerelease suffixes and reports the latest numeric tag even when the current commit is untagged. Review release notes before adopting a tag.

Copy both pin files to a separate project’s `.tack` directory. Review the upstream commit and any submodule changes, edit the full `?rev=` in that copy, and run `tack update btop` from its project root (replace `btop` with the pin name). An exact revision stays pinned until you change it. Tack 2’s optional `$declared` map must match every spec URL. Run the following in the Strata development shell. Preview reads both pairs without fetching or writing files.

```sh
python3 scripts/tack-pins.py preview /path/to/candidate/.tack
python3 scripts/tack-pins.py test /path/to/candidate/.tack
python3 scripts/tack-pins.py apply /path/to/candidate/.tack --reviewed TOKEN
```

Check the source, version, full revision and NAR hash for each pin. Investigate any hash change at an unchanged revision. The token binds the current and candidate file contents. Nix checks source content against the locked hash; neither the token nor the hash authenticates the upstream signer. This workflow does not verify commit signatures.

Replace TOKEN with the preview token. Preview shows changed pins. Test and apply build those packages and their required dependencies from an isolated pair with the repository’s pinned nixpkgs. Formatting-only changes do nothing. Use `preview --all` or `test --all` to include unchanged pins, including potential downstream consumers. Without a candidate, `--all` uses the current files.

Apply rechecks both pairs before writing. A failed build leaves the current pins untouched. The script locks out other instances, but each file is replaced separately. Avoid concurrent editors, installer staging and rebuilds during publication.

## Roll back one pin

For a package changed by the last apply, use the same review process:

```sh
python3 scripts/tack-pins.py preview --rollback btop
python3 scripts/tack-pins.py test --rollback btop
python3 scripts/tack-pins.py apply --rollback btop --reviewed TOKEN
```

The current files must still match the last applied pair. This restores only the selected entry and keeps the other packages at their current revisions. Each successful apply replaces the one available backup, including when applying a rollback.

Run `python3 scripts/tack-pins.py recover` after interruption or to restore the **entire previous pair** from `.tack/previous.bak`. Recovery validates both backup pairs against the current catalog and refuses unrelated edits. Inspect `.conflict-*` siblings for preserved concurrent versions. For older or incompatible backups, recover the matching catalog, recipes and pin files together from a reviewed repository revision. Tack’s `undo` acts on the candidate project’s own history. Rebuild separately to activate restored pins, or switch to a previous system generation for immediate OS rollback.

## Adding a recipe

Review the URL, submodule policy and revision labels in [the catalog](../nix/tack-sources.json) alongside a package-specific [Nix override](../nix/tack-pins.nix) and both pin files. All four name sets must agree. Unknown revisions use `unstable-` plus seven revision characters. Test the actual package, including patches and dependency hashes, before enabling it.

Strata accepts only `type = "fetch"` with an exact Git revision and canonical SHA-256 NAR hash. Keep other [Tack features](https://docs.manic.systems/tack/pins-toml.html), including tag tracking, fixed downloads, upstream flakes, signer settings and patches, out of the published pair. Unsupported fields are rejected.

## Currently pinned

The [catalog](../nix/tack-sources.json) lists upstream sources and known versions. Check that the source tree matches the one packaged by locked nixpkgs when binary cache reuse matters. For Rust and Go upgrades, check dependency hashes and patches in the nixpkgs recipe as well.

- Standard tools include `btop`, `fd`, `ripgrep` and `fastfetch` (pin `fastfetch-unwrapped` to retain the nixpkgs wrapper).
- Desktop and gaming tools include `wl-clipboard`, `playerctl`, `fzf` and `vkbasalt`.
- Other examples include `distrobox`, `direnv`, `lazygit`, `bat`, `eza`, `tmux` and `zoxide`.

List the complete set with `nix eval --json .#lib.tackPins.pinNames`. Enabling the overlay can also change transitive dependencies. The standard recipe reuses the nixpkgs source derivation when its store path matches the verified Tack tree exactly. This allows Nix to reuse cached package builds. A first test or apply still needs space for the entire set. Recovery requires a backup with the same set of pins.
