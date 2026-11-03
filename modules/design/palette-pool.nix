# StrataOS Perceptual Color Pool
# 20 Hue Families x 7 Luminance Steps (140 colors) + 24-step Architectural Neutral Ramp.
# Step 1-2: Deep dark surfaces / high-contrast light ink (for daylight themes)
# Step 3: Muted / high-contrast daylight accent (WCAG AA >= 4.5:1 on #f8fafc and #f5f3ef)
# Step 4-5: Balanced dark-mode semantic accents (WCAG AA >= 4.5:1 on dark slate)
# Step 6-7: Bright dark-mode highlight accents (WCAG AA/AAA on dark slate)
let
  families = {
    crimson = {
      "1" = "#290d11";
      "2" = "#541620";
      "3" = "#b91c1c";
      "4" = "#ef4444";
      "5" = "#f87171";
      "6" = "#fca5a5";
      "7" = "#fecaca";
    };
    coral = {
      "1" = "#2c110d";
      "2" = "#5c2118";
      "3" = "#c2410c";
      "4" = "#f97316";
      "5" = "#fb923c";
      "6" = "#fdba74";
      "7" = "#fed7aa";
    };
    amber = {
      "1" = "#2a1905";
      "2" = "#57330a";
      "3" = "#946205";
      "4" = "#d97706";
      "5" = "#f59e0b";
      "6" = "#fbbf24";
      "7" = "#fde68a";
    };
    gold = {
      "1" = "#281e06";
      "2" = "#523d0c";
      "3" = "#825b06";
      "4" = "#ca8a04";
      "5" = "#eab308";
      "6" = "#facc15";
      "7" = "#fef08a";
    };
    bronze = {
      "1" = "#25170e";
      "2" = "#4a2e1b";
      "3" = "#6e3219";
      "4" = "#c86432";
      "5" = "#df8553";
      "6" = "#eba47a";
      "7" = "#f5c6a8";
    };
    ochre = {
      "1" = "#261c0b";
      "2" = "#4c3816";
      "3" = "#7c560c";
      "4" = "#b87d28";
      "5" = "#d49b42";
      "6" = "#e3b66b";
      "7" = "#f0d29e";
    };
    lime = {
      "1" = "#172608";
      "2" = "#2e4c10";
      "3" = "#3f6212";
      "4" = "#65a30d";
      "5" = "#84cc16";
      "6" = "#a3e635";
      "7" = "#bef264";
    };
    emerald = {
      "1" = "#062619";
      "2" = "#0c4c32";
      "3" = "#047857";
      "4" = "#10b981";
      "5" = "#34d399";
      "6" = "#6ee7b7";
      "7" = "#a7f3d0";
    };
    jade = {
      "1" = "#082716";
      "2" = "#104e2c";
      "3" = "#15803d";
      "4" = "#22c55e";
      "5" = "#4ade80";
      "6" = "#86efac";
      "7" = "#bbf7d0";
    };
    sage = {
      "1" = "#0d2418";
      "2" = "#1a4830";
      "3" = "#166534";
      "4" = "#3b9c66";
      "5" = "#5bb884";
      "6" = "#88d1a7";
      "7" = "#b6e6ca";
    };
    teal = {
      "1" = "#062524";
      "2" = "#0c4a48";
      "3" = "#0f766e";
      "4" = "#14b8a6";
      "5" = "#2dd4bf";
      "6" = "#5eead4";
      "7" = "#99f6e4";
    };
    cyan = {
      "1" = "#07222b";
      "2" = "#0e4456";
      "3" = "#0e7490";
      "4" = "#06b6d4";
      "5" = "#22d3ee";
      "6" = "#67e8f9";
      "7" = "#a5f3fc";
    };
    sky = {
      "1" = "#071f2e";
      "2" = "#0e3e5c";
      "3" = "#075985";
      "4" = "#0ea5e9";
      "5" = "#38bdf8";
      "6" = "#7dd3fc";
      "7" = "#bae6fd";
    };
    cobalt = {
      "1" = "#0a192f";
      "2" = "#14325e";
      "3" = "#1d4ed8";
      "4" = "#3b82f6";
      "5" = "#60a5fa";
      "6" = "#93c5fd";
      "7" = "#bfdbfe";
    };
    azure = {
      "1" = "#0c1b33";
      "2" = "#183666";
      "3" = "#0369a1";
      "4" = "#2589e8";
      "5" = "#4da3f5";
      "6" = "#82bef9";
      "7" = "#b5d9fc";
    };
    indigo = {
      "1" = "#12132e";
      "2" = "#24265c";
      "3" = "#4338ca";
      "4" = "#6366f1";
      "5" = "#818cf8";
      "6" = "#a5b4fc";
      "7" = "#c7d2fe";
    };
    violet = {
      "1" = "#1a112e";
      "2" = "#34225c";
      "3" = "#6d28d9";
      "4" = "#8b5cf6";
      "5" = "#a78bfa";
      "6" = "#c4b5fd";
      "7" = "#ddd6fe";
    };
    orchid = {
      "1" = "#23102e";
      "2" = "#46205c";
      "3" = "#7e22ce";
      "4" = "#a855f7";
      "5" = "#c084fc";
      "6" = "#d8b4fe";
      "7" = "#e9d5ff";
    };
    magenta = {
      "1" = "#2b0f26";
      "2" = "#561e4c";
      "3" = "#a21caf";
      "4" = "#d946ef";
      "5" = "#e879f9";
      "6" = "#f0abfc";
      "7" = "#f5d0fe";
    };
    rose = {
      "1" = "#2c0e1b";
      "2" = "#581c36";
      "3" = "#be185d";
      "4" = "#ec4899";
      "5" = "#f472b6";
      "6" = "#f9a8d4";
      "7" = "#fbcfe8";
    };
  };

  neutrals = [
    "#05070b" # 01 abyssal black
    "#090b10" # 02 carbon deep
    "#0b0f17" # 03 obsidian slate (default dark bg)
    "#0f172a" # 04 nordic navy
    "#111318" # 05 titanium gunmetal
    "#151c28" # 06 elevated dark surface
    "#1e293b" # 07 slate border / selection
    "#273549" # 08 active dark highlight
    "#334155" # 09 deep slate
    "#475569" # 10 muted steel
    "#64748b" # 11 dark comment / light muted
    "#7c8ba1" # 12 balanced mid-slate
    "#94a3b8" # 13 secondary dark label
    "#cbd5e1" # 14 soft silver
    "#e2e8f0" # 15 primary dark-mode text
    "#eaecef" # 16 warm platinum
    "#f1f5f9" # 17 glacier white
    "#f8fafc" # 18 alabaster paper (default light bg)
    "#ffffff" # 19 pure white
    "#0a120e" # 20 evergreen deep
    "#132019" # 21 evergreen surface
    "#1c1917" # 22 espresso ink
    "#ebe7df" # 23 stone border
    "#f5f3ef" # 24 solar parchment
  ];
in
{
  inherit families neutrals;

  semanticStatus = {
    addedBg = "#0b291e";
    removedBg = "#2c1014";
    warningBg = "#2b1f08";
    infoBg = "#092234";
  };
}
