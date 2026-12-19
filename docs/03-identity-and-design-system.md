# Phase 3: Distribution Identity, Branding & Dual-Polarity Design System

## 1. Brand Identity: **StrataOS**

**StrataOS** derives its name from geological and architectural *strata*—precisely engineered, immutable horizontal layers that form an unshakeable foundation while supporting an adaptable living surface above.

### 1.1 Design Philosophy
1. **Architectural Precision**: Clean typographic hierarchy (`Inter` UI + `JetBrainsMono Nerd Font` code), high-contrast surfaces, and zero visual clutter.
2. **Dark and light themes**. StrataOS includes eight dark palettes and five light palettes.
3. **Mathematical Accessibility (WCAG 2.1 AA/AAA)**: Every palette is defined with semantic Base24 tokens ([`modules/design/themes.nix`](../modules/design/themes.nix)) and audited by [`scripts/design-audit.py`](../scripts/design-audit.py):
   - Primary body text (`base05` vs `base00`) achieves **at least 7:1** contrast ($\ge 7.0:1$ WCAG 2.1 AAA).
   - Muted comments/labels (`base03` vs `base00`) achieve $\ge 4.5:1$ contrast (WCAG 2.1 AA).
   - All 14 semantic and bright accent slots (`base08..base0F`, `base12..base17`) achieve $\ge 4.5:1$ contrast against `base00` with zero duplicate hex values and enforced minimum hue-angle separation ($\Delta H \ge 12^\circ$).

---

## 2. StrataOS palettes

| Palette ID | Scheme Name | Polarity | Canvas (`base00`) | Text (`base05`) | Primary (`primary`) | Body Contrast | Architectural Character |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `origin-stone` | Strata Origin Stone | dark | `#0c0e11` | `#e6e9ee` | `#67b7d1` | 15.88:1 | Mineral Basalt & Glacier Slate |
| `origin-linen` | Strata Origin Linen | light | `#f7f6f2` | `#17191d` | `#27537a` | 16.27:1 | Gallery Linen & Deep Slate Ink |
| `obsidian-cyan` | Strata Obsidian Cyan | dark | `#0b0f17` | `#e2e8f0` | `#22d3ee` | 15.56:1 | Architectural Slate & Electric Cyan |
| `nordic-aurora` | Strata Nordic Aurora | dark | `#0f172a` | `#f1f5f9` | `#2dd4bf` | 16.30:1 | Polar Slate & Boreal Teal |
| `carbon-violet` | Strata Carbon Violet | dark | `#090b10` | `#eaecef` | `#c084fc` | 16.63:1 | Deep Carbon & Luminous Iris |
| `evergreen-mist` | Strata Evergreen Mist | dark | `#0a120e` | `#e2e8f0` | `#4ade80` | 15.41:1 | Basalt Slate & Alpine Jade |
| `titanium-amber` | Strata Titanium Amber | dark | `#111318` | `#eaecef` | `#f59e0b` | 15.70:1 | Industrial Titanium & Precision Amber |
| `alabaster-ink` | Strata Alabaster Ink | light | `#f8fafc` | `#0f172a` | `#1d4ed8` | 17.06:1 | Pure Alabaster & Deep Cobalt Ink |
| `solar-parchment` | Strata Solar Parchment | light | `#f5f3ef` | `#1c1917` | `#4338ca` | 15.78:1 | Editorial Ivory & Ultramarine Ink |
| `ember-rose` | Strata Ember Rose | dark | `#190f17` | `#fae9ed` | `#ff90a6` | 15.99:1 | Mulberry & Rose |
| `midnight-tide` | Strata Midnight Tide | dark | `#061422` | `#e1f1ff` | `#82adff` | 16.12:1 | Ocean Blue & Periwinkle |
| `sage-paper` | Strata Sage Paper | light | `#f1f6ee` | `#15261c` | `#216343` | 14.45:1 | Eucalyptus & Moss |
| `apricot-clay` | Strata Apricot Clay | light | `#fff3e9` | `#2d1b16` | `#a13e20` | 15.04:1 | Peach & Terracotta |

---

## 3. Pure-Nix Multi-Toolkit Asset Compilation & Two-Tier XDG Sync

```mermaid
flowchart LR
    Themes["13 Semantic Base24 Themes\n(modules/design/themes.nix)"]
    Audit["Automated WCAG 2.1 Auditor\n(scripts/design-audit.py)"]
    Compiler["Pure-Nix Zero-IFD Compiler\n(modules/design/assets.nix)"]

    subgraph Toolkits["Synchronized Desktop & CLI Toolkits"]
        KDE["KDE Plasma 6 (.colors + kwinrc)"]
        GTK["GTK 3 & GTK 4 (gtk.css + dconf)"]
        Kitty["Kitty Terminal (kitty.conf + SIGUSR1)"]
        Btop["btop++ Monitor (.theme)"]
        Nvim["Neovim (init.lua colorscheme)"]
        SVG["4K Vector Wallpapers (.svg)"]
    end

    Themes --> Audit
    Themes --> Compiler
    Compiler --> KDE
    Compiler --> GTK
    Compiler --> Kitty
    Compiler --> Btop
    Compiler --> Nvim
    Compiler --> SVG
```

### 3.1 Runtime Theme Switching (`strata-desktop`)
Users can switch themes instantaneously in a running Wayland session without rebooting or rebuilding via the **Appearance** page in `strata-desktop`:
- Preview all 13 WCAG 2.1 AA/AAA verified palettes. The Control Center uses shared neutral Adwaita-style light/dark surfaces; the selected palette supplies polarity and the accent color.
- Apply any dark or daylight palette live across KDE Plasma 6 (color scheme, `AccentColor`, desktop theme, wallpaper), GTK 3/4, Kitty, btop, Neovim, and the running `strata-desktop` window.
- On GNOME, keep stock Adwaita surfaces and apply only accent/semantic color overrides plus the matching GNOME accent-color preference; on Plasma, continue using the full generated Base24 GTK CSS.
- Persist the selected palette directly into `manifest.json` using transactional atomic writes.
