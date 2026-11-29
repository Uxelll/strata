# StrataOS Origin — Product Architecture, Philosophy & Specification

## 1. Product Philosophy: Return to the Essential Layer

**StrataOS Origin** is a focused, privacy-first, quiet interpretation of StrataOS.

Rather than stripping away engineering depth, Origin returns to the fundamental purpose of a stateless, declarative Linux operating system:

1. **Ephemeral Purity**: `/` and `/tmp` remain volatile `tmpfs` instances wiped clean on every reboot; `/persist` defaults to the `minimal` tier so only explicitly declared system and user state survives.
2. **Privacy & Security by Default**: Non-profit encrypted DNS (`quad9`), strict DNS-over-TLS, strict DNSSEC, Wi-Fi MAC address randomization, RFC 8915 authenticated Chrony NTS time synchronization, AppArmor mandatory access control, stateful `nftables` host firewall, zero-telemetry Firefox policies, and zero-telemetry KDE Plasma configuration — all active out of the box without degrading day-to-day usability.
3. **Quiet Runtime Posture**: Periodic background polling daemons (`strata-watch.timer`, resilience verification loops) stay opt-in (`selfHeal.enable = false`, `resilience.enable = false`) so the machine remains silent and predictable, while passive cgroup v2 isolation (`orchestration.enable = true`) and automated Btrfs recovery checkpoints (`recovery.enable = true`, `preRebuildSnapshot = true`) remain active with zero polling overhead.
4. **Calm, Focused Desktop Experience**: The native GPUI Control Center (`strata-desktop`) opens in **Origin Focused Mode** — five essential workspaces (`Home`, `System`, `Software`, `Privacy & State`, `Appearance & Setup`) with contextual sub-tabs and an on-demand console drawer hidden until a build or job runs. Every advanced engineering tool remains one click away via **All Workspaces** or `Ctrl+K`.
5. **User Sovereignty & Full Compatibility**: Every Origin default is layered via `lib.mkOverride 1200` inside [`modules/origin.nix`](../modules/origin.nix) so any explicit setting in `manifest.json` or Nix overrides it cleanly. The full Standard StrataOS 2.0 edition (`edition = "standard"`) remains 100% preserved and switchable at any time.

---

## 2. Origin vs. Standard Edition Comparison

| Dimension | StrataOS Origin (`edition = "origin"`) | StrataOS Standard (`edition = "standard"`) |
| :--- | :--- | :--- |
| **OS Identity** | `StrataOS Origin` (`strata-origin`) | `StrataOS` (`strata`) |
| **Signature Palettes** | `origin-stone` (Dark, 15.88:1 AAA) & `origin-linen` (Daylight, 16.27:1 AAA) | `obsidian-cyan` + 6 classic WCAG AAA palettes |
| **Persistence Tier** | `minimal` (true ephemeral purity) | `workstation` (includes `/var/lib/flatpak`, `/var/lib/fwupd`) |
| **DNS & Network Privacy** | `quad9`, `dnsOverTls = "strict"`, `dnssec = "strict"`, MAC randomization ON, Chrony NTS ON, mDNS OFF | `system`, `opportunistic` DoT, `allow-downgrade` DNSSEC, profile-adaptive MAC |
| **Mandatory Access Control** | `security.apparmor = true` by default | Enabled under `hardening = "strict"` |
| **Background Polling** | Quiet by default (`selfHeal.enable = false`, `resilience.enable = false`) | Periodic `strata-watch.timer` & post-activation verify enabled |
| **Passive Protections** | `orchestration.enable = true` (cgroup v2 slices) + `recovery.enable = true` (Btrfs snapshots) | Enabled |
| **Browser & DE Hygiene** | Hardened `/etc/firefox/policies/policies.json` (zero telemetry, zero Pocket, HTTPS-Only, system DoT) + `FeedbackLevel=0` Plasma | Standard upstream defaults |
| **Flatpak & KDE Connect** | Opt-in (`false` by default — pure declarative Nix first) | Flatpak enabled by default |
| **Control Center Navigation** | 5 Origin Pillars with contextual sub-tabs + hidden-until-needed console (1-click toggle to All Workspaces) | Full 14-workspace workbench always available |

---

## 3. Visual Identity: Origin Stone & Origin Linen

StrataOS Origin introduces two restrained, instrument-grade WCAG 2.1 AAA palettes audited by [`scripts/design-audit.py`](../scripts/design-audit.py) alongside the 7 classic StrataOS palettes (9 palettes total):

| Palette ID | Name | Polarity | Canvas (`base00`) | Text (`base05`) | Primary | Body Contrast | Wallpaper Geometry |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `origin-stone` | **Origin Stone** *(Default)* | Dark | `#0c0e11` | `#e6e9ee` | `#67b7d1` | **15.88:1 (AAA)** | Architectural horizontal mineral strata with subtle hairline accent |
| `origin-linen` | **Origin Linen** | Daylight | `#f7f6f2` | `#17191d` | `#27537a` | **16.27:1 (AAA)** | Quiet unbleached gallery linen with architectural stone bands |

Both palettes synchronize across GPUI (`strata-desktop`), KDE Plasma 6 (`.colors` + 4K SVG wallpaper), GTK 3/4, Kitty, `btop++`, and Neovim with zero IFD.

---

## 4. Declarative Architecture & Flake Outputs

### 4.1 NixOS Configurations
- `nixosConfigurations.strata-origin` — Flagship desktop StrataOS Origin configuration (`manifest.json` or [`manifest.origin.json`](../manifest.origin.json)).
- `nixosConfigurations.strata-origin-laptop` — Mobile Origin configuration with LUKS2 encryption and Intel GPU support.
- `nixosConfigurations.strata-origin-daylight` — Daylight editorial Origin configuration using `origin-linen`.
- `nixosConfigurations.strata-origin-server` — Minimal headless hardened Origin server (`x86_64-linux`).
- `nixosConfigurations.strata-origin-arm64` — Minimal headless Origin server (`aarch64-linux`).
- `nixosConfigurations.strata-origin-iso` — Bootable graphical Live Installer ISO (`packages.<sys>.origin-iso`).

### 4.2 Switching Editions on an Existing System
Switch between **StrataOS Origin** and **StrataOS Standard** at any time from the **Home** workspace in `strata-desktop` (one click under *StrataOS Origin — Essential Safeguards*), or set `"edition": "origin"` in `/persist/etc/nixos/manifest.json` and rebuild via the **System** workspace.

---

## 5. Verification & Quality Assurance

[`checks/origin.nix`](../checks/origin.nix) verifies every StrataOS Origin guarantee hermetically at build time:

```bash
# Verify StrataOS Origin module, privacy posture, browser hygiene, and override sovereignty
nix build .#checks.x86_64-linux.origin --no-link

# Run full WCAG 2.1 AAA/AA audit across all 9 palettes
nix build .#checks.x86_64-linux.design-system --no-link

# Run all 13 NixOS architectural, Origin, Rust, linkage, and desktop bundle checks
just check
```
