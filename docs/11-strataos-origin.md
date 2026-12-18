# Choosing an edition

Choose **Origin** for a lean desktop. It starts with the Origin Stone palette, minimal persistence, and Flatpak and KDE Connect disabled. Choose **Standard** for workstation defaults. Both editions support hardware profiles, declarative packages, generation rollback and recovery snapshots.

## Switching editions

Use Overview in the control center to switch editions. Review the pending changes before rebuilding. Switching to Origin applies the minimal persistence preset, disables Flatpak and KDE Connect, and enables AppArmor, the firewall and recovery snapshots. Switching to Standard selects workstation persistence and enables Flatpak. Check which paths will persist before rebooting.

## Networking and desktop preferences

New installs use the resolver supplied by the network, opportunistic DNS over TLS and DNSSEC with downgrade support. Wi-Fi MAC randomization is opt-in. Strict DNS over TLS requires a compatible provider such as Quad9, Cloudflare or Mullvad.

Existing manifests retain explicit network settings across edition changes. To use the new defaults with an older Origin manifest, set DNS over TLS to opportunistic, DNSSEC to allow-downgrade and the resolver to system. Review MAC randomization and authenticated time separately.

Origin leaves Firefox preferences and KDE feedback to the applications and their users. Rebuilding removes the previous edition policies without editing user profiles.

See the [Origin manifest](../manifest.origin.json) and [edition module](../modules/origin.nix) for the current defaults.
