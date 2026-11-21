# Phase 3: Distribution Identity, Branding & Dual-Polarity Design System

## 1. Brand Identity: **StrataOS**

**StrataOS** derives its name from geological and architectural *strata*—precisely engineered, immutable horizontal layers that form an unshakeable foundation while supporting an adaptable living surface above.

### 1.1 Design Philosophy
1. **Architectural Precision**: Clean typographic hierarchy (`Inter` UI + `JetBrainsMono Nerd Font` code), high-contrast surfaces, and zero visual clutter.
2. **Dual-Polarity Ergonomics**: Unlike typical Linux distributions that only offer dark themes (or broken light themes with unreadable terminal ANSI colors), StrataOS ships **5 Dark Architectural Themes** and **2 True Daylight High-Contrast Themes**.
3. **Mathematical Accessibility (WCAG 2.1 AA/AAA)**: Every palette is defined with semantic Base24 tokens ([`modules/design/themes.nix`](../modules/design/themes.nix)) and audited by [`scripts/design-audit.py`](../scripts/design-audit.py):
   - Primary body text (`base05` vs `base00`) achieves **15.41:1 to 17.06:1** contrast ($\ge 7.0:1$ WCAG 2.1 AAA).
   - Muted comments/labels (`base03` vs `base00`) achieve $\ge 4.5:1$ contrast (WCAG 2.1 AA).
   - All 14 semantic and bright accent slots (`base08..base0F`, `base12..base17`) achieve $\ge 4.5:1$ contrast against `base00` with zero duplicate hex values and enforced minimum hue-angle separation ($\Delta H \ge 12^\circ$).

---

## 2. The 7 StrataOS Palettes

| Palette ID | Scheme Name | Polarity | Canvas (`base00`) | Text (`base05`) | Primary (`primary`) | Body Contrast | Architectural Character |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `obsidian-cyan` | **Strata Obsidian Cyan** *(Default)* | Dark | `#0b0f17` | `#e2e8f0` | `#22d3ee` | **15.41:1 (AAA)** | Deep carbon-slate dark theme with precision sky-cyan and emerald accents. |
| `nordic-aurora` | **Strata Nordic Aurora** | Dark | `#0f172a` | `#f1f5f9` | `#2dd4bf` | **16.50:1 (AAA)** | Arctic navy workspace with aurora teal, glacier white, and borealis indigo highlights. |
| `carbon-violet` | **Strata Carbon Violet** | Dark | `#090b10` | `#eaecef` | `#c084fc` | **16.82:1 (AAA)** | OLED-friendly abyssal carbon theme with ultraviolet, orchid, and rose highlights. |
| `evergreen-mist` | **Strata Evergreen Mist** | Dark | `#0a120e` | `#e2e8f0` | `#4ade80` | **15.47:1 (AAA)** | Calm botanical forest slate with jade, sage, and warm ochre accents. |
| `titanium-amber` | **Strata Titanium Amber** | Dark | `#111318` | `#eaecef` | `#f59e0b` | **15.88:1 (AAA)** | Industrial gunmetal engineering theme with high-visibility amber and cobalt telemetry accents. |
| `alabaster-ink` | **Strata Alabaster Ink** | **Light (Daylight)** | `#f8fafc` | `#0f172a` | `#1d4ed8` | **17.06:1 (AAA)** | High-contrast daylight engineering theme with crisp ink typography on alabaster paper. |
| `solar-parchment` | **Strata Solar Parchment** | **Light (Daylight)** | `#f5f3ef` | `#1c1917` | `#4338ca` | **15.65:1 (AAA)** | Warm editorial daylight theme on stone parchment for zero-glare long-session reading. |

---

## 3. Pure-Nix Multi-Toolkit Asset Compilation & Two-Tier XDG Sync

```mermaid
flowchart LR
    Pool["Palette Pool\n(20 Hue Families x 7 Steps\n+ 24 Neutrals)"]
    Themes["7 Semantic Base24 Themes\n(modules/design/themes.nix)"]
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

    Pool --> Themes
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
Users can switch themes instantaneously in a running Wayland session without rebooting or rebuilding via the **Themes** workspace in `strata-desktop`:
- Preview all 7 WCAG 2.1 AA/AAA verified palettes with Base24 surface/accent token parity.
- Apply any dark or daylight palette live across KDE Plasma 6 (color scheme, `AccentColor`, desktop theme, wallpaper), GTK 3/4, Kitty, btop, Neovim, and the running `strata-desktop` window.
- Optionally persist the selected palette directly into `manifest.json` using transactional atomic writes.
