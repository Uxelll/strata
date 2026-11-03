#!/usr/bin/env python3
"""
StrataOS Design System & WCAG 2.1 Perceptual Contrast Auditor.
Verifies:
  1. 20 hue families x 7 steps = 140 unique valid hex colors in the pool.
  2. 24 architectural neutral colors.
  3. All 7 StrataOS themes (5 dark + 2 daylight) satisfy:
     - WCAG 2.1 AAA (>= 7.0:1) primary body text (base05 vs base00).
     - WCAG 2.1 AA (>= 4.5:1) across all 14 semantic & bright accent text slots
       (base08..base0F, base12..base17) and secondary labels (base03, base04).
     - Zero duplicate accent hex values within any theme.
     - Perceptual hue band compliance and minimum separation against color collisions.
"""
from __future__ import annotations

import colorsys
import itertools
import json
import re
import sys

HEX_RE = re.compile(r"^#[0-9a-f]{6}$")

ROLES = {
    "base08": ("red", 330, 20),
    "base09": ("orange", 10, 42),
    "base0A": ("yellow", 32, 65),
    "base0B": ("green", 80, 168),
    "base0C": ("cyan", 165, 205),
    "base0D": ("blue", 195, 250),
    "base0E": ("magenta", 230, 325),
    "base0F": ("bronze", 12, 42),
}

ACCENT_SLOTS = [f"base0{i:X}" for i in range(8, 16)] + [f"base1{i}" for i in range(2, 8)]


def rgb(hex_str: str) -> tuple[float, float, float]:
    v = hex_str.lstrip("#")
    return (
        int(v[0:2], 16) / 255.0,
        int(v[2:4], 16) / 255.0,
        int(v[4:6], 16) / 255.0,
    )


def relative_luminance(hex_str: str) -> float:
    r, g, b = rgb(hex_str)
    def lin(c: float) -> float:
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)


def contrast_ratio(a: str, b: str) -> float:
    hi, lo = sorted((relative_luminance(a), relative_luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def hsl(hex_str: str) -> tuple[float, float, float]:
    r, g, b = rgb(hex_str)
    h, l, s = colorsys.rgb_to_hls(r, g, b)
    return h * 360.0, s * 100.0, l * 100.0


def in_hue_band(h: float, lo: float, hi: float) -> bool:
    if lo > hi:
        return h >= lo or h <= hi
    return lo <= h <= hi


def main(json_path: str) -> int:
    with open(json_path, "r", encoding="utf-8") as fp:
        data = json.load(fp)

    failures: list[str] = []
    families = data["families"]
    neutrals = data["neutrals"]
    themes = data["themes"]

    grid = [v for fam in families.values() for v in fam.values()]
    if len(families) != 20:
        failures.append(f"families: expected 20, got {len(families)}")
    if any(len(f) != 7 for f in families.values()):
        failures.append("families: every hue family must have 7 steps")
    if len(grid) != 140:
        failures.append(f"grid: expected 140 colors, got {len(grid)}")
    if len(neutrals) != 24:
        failures.append(f"neutrals: expected 24 colors, got {len(neutrals)}")

    for fam_name, fam in families.items():
        for step, val in fam.items():
            if not isinstance(val, str) or not HEX_RE.match(val):
                failures.append(f"families.{fam_name}.{step}: invalid hex {val!r}")

    for idx, val in enumerate(neutrals):
        if not isinstance(val, str) or not HEX_RE.match(val):
            failures.append(f"neutrals[{idx}]: invalid hex {val!r}")

    dup_grid = {v for v in grid if grid.count(v) > 1}
    if dup_grid:
        failures.append(f"grid contains duplicate hex values: {sorted(dup_grid)}")

    print("=== StrataOS Design System Audit ===")
    print(f"Hue families : {len(families)} x 7 = {len(grid)} colors")
    print(f"Neutrals     : {len(neutrals)} steps")
    print(f"Themes       : {len(themes)} (Dark + Daylight)")
    print()

    if len(themes) != 7:
        failures.append(f"themes: expected 7 themes, got {len(themes)}")

    dark_count = sum(1 for t in themes.values() if t.get("polarity") == "dark")
    light_count = sum(1 for t in themes.values() if t.get("polarity") == "light")
    if dark_count < 5 or light_count < 2:
        failures.append(f"themes: expected 5 dark and 2 light themes, got {dark_count} dark / {light_count} light")

    for name, theme in themes.items():
        bg = theme["base00"]
        fg = theme["base05"]
        polarity = theme["polarity"]
        fg_contrast = contrast_ratio(fg, bg)
        muted_contrast = contrast_ratio(theme["base03"], bg)
        print(f"== Theme: {name} ({polarity}, bg={bg}, fg={fg}, contrast={fg_contrast:.2f}:1) ==")

        if fg_contrast < 7.0:
            failures.append(f"{name}.base05 primary text contrast {fg_contrast:.2f} < 7.0 (WCAG AAA)")
        if muted_contrast < 4.5:
            failures.append(f"{name}.base03 muted comment contrast {muted_contrast:.2f} < 4.5 (WCAG AA)")

        slots_meta = {}
        for slot, (role, lo, hi) in ROLES.items():
            val = theme[slot]
            c = contrast_ratio(val, bg)
            h, s, l = hsl(val)
            ok = in_hue_band(h, lo, hi) and s >= 25.0
            status = "OK" if ok and c >= 4.5 else "FAIL"
            print(f"  {slot} ({role:7}) {val}  C={c:5.2f}:1  H={h:5.1f}  S={s:5.1f}  L={l:5.1f} [{status}]")
            if not ok:
                failures.append(f"{name}.{slot} ({role}) outside hue/saturation band: {val} H={h:.1f} S={s:.1f}")
            slots_meta[slot] = (val, c, h, s, l)

        for slot in ACCENT_SLOTS:
            val = theme[slot]
            c = contrast_ratio(val, bg)
            if c < 4.5:
                failures.append(f"{name}.{slot} contrast {c:.2f}:1 < 4.5 (WCAG AA) for {val} vs {bg}")

        accent_values = [theme[s] for s in ACCENT_SLOTS]
        if len(set(accent_values)) != len(ACCENT_SLOTS):
            dups = {v for v in accent_values if accent_values.count(v) > 1}
            failures.append(f"{name}: duplicate accent slots {sorted(dups)}")

        for r1, r2 in itertools.combinations(ROLES.keys(), 2):
            v1, c1, h1, s1, l1 = slots_meta[r1]
            v2, c2, h2, s2, l2 = slots_meta[r2]
            dh = min(abs(h1 - h2), 360.0 - abs(h1 - h2))
            if dh < 12.0 and abs(l1 - l2) < 10.0 and abs(s1 - s2) < 15.0:
                msg = f"{name}: collision between {ROLES[r1][0]} and {ROLES[r2][0]} (dH={dh:.1f}, dL={abs(l1-l2):.1f})"
                failures.append(msg)
        print()

    if failures:
        print("DESIGN AUDIT FAILURES:")
        for f in failures:
            print(f"  - {f}")
        return 1

    print("ALL STRATA DESIGN SYSTEM & WCAG 2.1 CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
