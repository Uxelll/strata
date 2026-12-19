# Base24 palettes shared by the desktop and application toolkits.
let
  mkTheme = { name, scheme, slug, polarity, family, contrast, description, surfaces, accents, primary ? accents.blue }:
    surfaces // {
      inherit name scheme slug polarity family contrast description primary;
      author = "StrataOS Design System";
      system = "base24";
      base08 = accents.red;
      base09 = accents.orange;
      base0A = accents.yellow;
      base0B = accents.green;
      base0C = accents.cyan;
      base0D = accents.blue;
      base0E = accents.magenta;
      base0F = accents.bronze;
      base12 = accents.bright_red;
      base13 = accents.bright_yellow;
      base14 = accents.bright_green;
      base15 = accents.bright_cyan;
      base16 = accents.bright_blue;
      base17 = accents.bright_magenta;
    };
in
{
  "origin-stone" = mkTheme {
    name = "Origin Stone";
    scheme = "Strata Origin Stone";
    slug = "StrataOriginStone";
    polarity = "dark";
    family = "Mineral Basalt & Glacier Slate";
    contrast = "15.88:1";
    description = "Signature StrataOS Origin dark palette: quiet mineral basalt surfaces with restrained glacier-slate accents.";
    primary = "#67b7d1";
    surfaces = {
      base00 = "#0c0e11";
      base01 = "#14171c";
      base02 = "#20252d";
      base03 = "#7d8796";
      base04 = "#9ca5b3";
      base05 = "#e6e9ee";
      base06 = "#f2f4f7";
      base07 = "#fafbfc";
      base10 = "#090a0d";
      base11 = "#050608";
    };
    accents = {
      red = "#e87c7c";
      orange = "#e59966";
      yellow = "#e0bd66";
      green = "#68c796";
      cyan = "#5ec2cf";
      blue = "#72a8e8";
      magenta = "#b296e8";
      bronze = "#c97d55";
      bright_red = "#f4a3a3";
      bright_yellow = "#ebd28a";
      bright_green = "#94d9b5";
      bright_cyan = "#8cd5df";
      bright_blue = "#9cc2f2";
      bright_magenta = "#cab7f2";
    };
  };

  "origin-linen" = mkTheme {
    name = "Origin Linen";
    scheme = "Strata Origin Linen";
    slug = "StrataOriginLinen";
    polarity = "light";
    family = "Gallery Linen & Deep Slate Ink";
    contrast = "16.27:1";
    description = "Signature StrataOS Origin daylight palette: unbleached gallery linen with calm architectural slate ink.";
    primary = "#27537a";
    surfaces = {
      base00 = "#f7f6f2";
      base01 = "#edeae3";
      base02 = "#dcd7cd";
      base03 = "#545b66";
      base04 = "#3a404a";
      base05 = "#17191d";
      base06 = "#0f1114";
      base07 = "#07080a";
      base10 = "#efeae0";
      base11 = "#e4dfd5";
    };
    accents = {
      red = "#ad2b2b";
      orange = "#a84a16";
      yellow = "#7c5a0a";
      green = "#1c6b4b";
      cyan = "#146675";
      blue = "#27537a";
      magenta = "#5f3994";
      bronze = "#783f22";
      bright_red = "#b32454";
      bright_yellow = "#8a6209";
      bright_green = "#25703a";
      bright_cyan = "#146e66";
      bright_blue = "#1a5c8a";
      bright_magenta = "#6e329e";
    };
  };
  "obsidian-cyan" = mkTheme {
    name = "Obsidian Cyan";
    scheme = "Strata Obsidian Cyan";
    slug = "StrataObsidianCyan";
    polarity = "dark";
    family = "Architectural Slate & Electric Cyan";
    contrast = "15.56:1";
    description = "Flagship high-contrast obsidian slate paired with precision electric cyan.";
    primary = "#22d3ee";
    surfaces = {
      base00 = "#0b0f17";
      base01 = "#151c28";
      base02 = "#1e293b";
      base03 = "#7c8ba1";
      base04 = "#94a3b8";
      base05 = "#e2e8f0";
      base06 = "#f1f5f9";
      base07 = "#f8fafc";
      base10 = "#090b10";
      base11 = "#05070b";
    };
    accents = {
      red = "#f87171";
      orange = "#fb923c";
      yellow = "#fbbf24";
      green = "#34d399";
      cyan = "#22d3ee";
      blue = "#4da3f5";
      magenta = "#a78bfa";
      bronze = "#df8553";
      bright_red = "#fca5a5";
      bright_yellow = "#facc15";
      bright_green = "#6ee7b7";
      bright_cyan = "#67e8f9";
      bright_blue = "#7dd3fc";
      bright_magenta = "#c4b5fd";
    };
  };

  "nordic-aurora" = mkTheme {
    name = "Nordic Aurora";
    scheme = "Strata Nordic Aurora";
    slug = "StrataNordicAurora";
    polarity = "dark";
    family = "Polar Slate & Boreal Teal";
    contrast = "16.30:1";
    description = "Calm polar slate engineered for extended software engineering sessions.";
    primary = "#2dd4bf";
    surfaces = {
      base00 = "#0f172a";
      base01 = "#1e293b";
      base02 = "#273549";
      base03 = "#93a4bd";
      base04 = "#94a3b8";
      base05 = "#f1f5f9";
      base06 = "#f8fafc";
      base07 = "#ffffff";
      base10 = "#0b0f17";
      base11 = "#05070b";
    };
    accents = {
      red = "#f87171";
      orange = "#fb923c";
      yellow = "#fbbf24";
      green = "#4ade80";
      cyan = "#2dd4bf";
      blue = "#4da3f5";
      magenta = "#818cf8";
      bronze = "#eba47a";
      bright_red = "#fca5a5";
      bright_yellow = "#facc15";
      bright_green = "#86efac";
      bright_cyan = "#5eead4";
      bright_blue = "#82bef9";
      bright_magenta = "#a5b4fc";
    };
  };

  "carbon-violet" = mkTheme {
    name = "Carbon Violet";
    scheme = "Strata Carbon Violet";
    slug = "StrataCarbonViolet";
    polarity = "dark";
    family = "Deep Carbon & Luminous Iris";
    contrast = "16.63:1";
    description = "Studio-grade neutral carbon canvas with luminous iris and cobalt accents.";
    primary = "#c084fc";
    surfaces = {
      base00 = "#090b10";
      base01 = "#111318";
      base02 = "#1e293b";
      base03 = "#7c8ba1";
      base04 = "#94a3b8";
      base05 = "#eaecef";
      base06 = "#f1f5f9";
      base07 = "#ffffff";
      base10 = "#05070b";
      base11 = "#05070b";
    };
    accents = {
      red = "#f87171";
      orange = "#fb923c";
      yellow = "#fbbf24";
      green = "#34d399";
      cyan = "#22d3ee";
      blue = "#60a5fa";
      magenta = "#c084fc";
      bronze = "#df8553";
      bright_red = "#f9a8d4";
      bright_yellow = "#facc15";
      bright_green = "#6ee7b7";
      bright_cyan = "#67e8f9";
      bright_blue = "#93c5fd";
      bright_magenta = "#d8b4fe";
    };
  };

  "evergreen-mist" = mkTheme {
    name = "Evergreen Mist";
    scheme = "Strata Evergreen Mist";
    slug = "StrataEvergreenMist";
    polarity = "dark";
    family = "Basalt Slate & Alpine Jade";
    contrast = "15.41:1";
    description = "Organic basalt slate with crisp alpine jade and mint accents.";
    primary = "#4ade80";
    surfaces = {
      base00 = "#0a120e";
      base01 = "#132019";
      base02 = "#1a4830";
      base03 = "#7c8ba1";
      base04 = "#94a3b8";
      base05 = "#e2e8f0";
      base06 = "#f1f5f9";
      base07 = "#f8fafc";
      base10 = "#062619";
      base11 = "#05070b";
    };
    accents = {
      red = "#f87171";
      orange = "#fb923c";
      yellow = "#d49b42";
      green = "#4ade80";
      cyan = "#2dd4bf";
      blue = "#38bdf8";
      magenta = "#c084fc";
      bronze = "#df8553";
      bright_red = "#fca5a5";
      bright_yellow = "#e3b66b";
      bright_green = "#86efac";
      bright_cyan = "#5eead4";
      bright_blue = "#7dd3fc";
      bright_magenta = "#d8b4fe";
    };
  };

  "titanium-amber" = mkTheme {
    name = "Titanium Amber";
    scheme = "Strata Titanium Amber";
    slug = "StrataTitaniumAmber";
    polarity = "dark";
    family = "Industrial Titanium & Precision Amber";
    contrast = "15.70:1";
    description = "Instrumentation-inspired titanium dark theme with high-visibility amber.";
    primary = "#f59e0b";
    surfaces = {
      base00 = "#111318";
      base01 = "#151c28";
      base02 = "#273549";
      base03 = "#7c8ba1";
      base04 = "#94a3b8";
      base05 = "#eaecef";
      base06 = "#f1f5f9";
      base07 = "#ffffff";
      base10 = "#090b10";
      base11 = "#05070b";
    };
    accents = {
      red = "#f87171";
      orange = "#fb923c";
      yellow = "#f59e0b";
      green = "#5bb884";
      cyan = "#22d3ee";
      blue = "#60a5fa";
      magenta = "#a78bfa";
      bronze = "#df8553";
      bright_red = "#fca5a5";
      bright_yellow = "#fbbf24";
      bright_green = "#88d1a7";
      bright_cyan = "#67e8f9";
      bright_blue = "#93c5fd";
      bright_magenta = "#c4b5fd";
    };
  };

  "alabaster-ink" = mkTheme {
    name = "Alabaster Ink";
    scheme = "Strata Alabaster Ink";
    slug = "StrataAlabasterInk";
    polarity = "light";
    family = "Pure Alabaster & Deep Cobalt Ink";
    contrast = "17.06:1";
    description = "True daylight paper-white theme with deep cobalt ink for bright ambient light.";
    primary = "#1d4ed8";
    surfaces = {
      base00 = "#f8fafc";
      base01 = "#f1f5f9";
      base02 = "#e2e8f0";
      base03 = "#475569";
      base04 = "#334155";
      base05 = "#0f172a";
      base06 = "#0b0f17";
      base07 = "#05070b";
      base10 = "#f1f5f9";
      base11 = "#e2e8f0";
    };
    accents = {
      red = "#b91c1c";
      orange = "#c2410c";
      yellow = "#825b06";
      green = "#047857";
      cyan = "#0e7490";
      blue = "#1d4ed8";
      magenta = "#6d28d9";
      bronze = "#6e3219";
      bright_red = "#be185d";
      bright_yellow = "#7c560c";
      bright_green = "#15803d";
      bright_cyan = "#0f766e";
      bright_blue = "#0369a1";
      bright_magenta = "#7e22ce";
    };
  };

  "solar-parchment" = mkTheme {
    name = "Solar Parchment";
    scheme = "Strata Solar Parchment";
    slug = "StrataSolarParchment";
    polarity = "light";
    family = "Editorial Ivory & Ultramarine Ink";
    contrast = "15.78:1";
    description = "Soft editorial daylight theme engineered for long-form reading and documentation.";
    primary = "#4338ca";
    surfaces = {
      base00 = "#f5f3ef";
      base01 = "#ebe7df";
      base02 = "#cbd5e1";
      base03 = "#475569";
      base04 = "#334155";
      base05 = "#1c1917";
      base06 = "#0b0f17";
      base07 = "#05070b";
      base10 = "#ebe7df";
      base11 = "#e2e8f0";
    };
    accents = {
      red = "#b91c1c";
      orange = "#c2410c";
      yellow = "#7c560c";
      green = "#166534";
      cyan = "#0f766e";
      blue = "#4338ca";
      magenta = "#7e22ce";
      bronze = "#6e3219";
      bright_red = "#be185d";
      bright_yellow = "#946205";
      bright_green = "#047857";
      bright_cyan = "#0e7490";
      bright_blue = "#1d4ed8";
      bright_magenta = "#6d28d9";
    };
  };

  "ember-rose" = mkTheme {
    name = "Ember Rose";
    scheme = "Strata Ember Rose";
    slug = "StrataEmberRose";
    polarity = "dark";
    family = "Mulberry & Rose";
    contrast = "15.99:1";
    description = "Rose highlights and warm white text on a deep plum background.";
    primary = "#ff90a6";
    surfaces = {
      base00 = "#190f17";
      base01 = "#271820";
      base02 = "#412734";
      base03 = "#b095a3";
      base04 = "#d1bbc5";
      base05 = "#fae9ed";
      base06 = "#fff1f4";
      base07 = "#fff8fa";
      base10 = "#120b11";
      base11 = "#0b060a";
    };
    accents = {
      red = "#ff8585";
      orange = "#ffa275";
      yellow = "#f7ce76";
      green = "#97d49d";
      cyan = "#72d6cf";
      blue = "#93baff";
      magenta = "#d9a4ff";
      bronze = "#e5a078";
      bright_red = "#ffacac";
      bright_yellow = "#ffe29a";
      bright_green = "#b9efba";
      bright_cyan = "#9ef0ea";
      bright_blue = "#b7d1ff";
      bright_magenta = "#eac6ff";
    };
  };

  "midnight-tide" = mkTheme {
    name = "Midnight Tide";
    scheme = "Strata Midnight Tide";
    slug = "StrataMidnightTide";
    polarity = "dark";
    family = "Ocean Blue & Periwinkle";
    contrast = "16.12:1";
    description = "Deep marine panels with cool blue controls and sea-glass details.";
    primary = "#82adff";
    surfaces = {
      base00 = "#061422";
      base01 = "#0d2335";
      base02 = "#18364c";
      base03 = "#89a8bf";
      base04 = "#b3cada";
      base05 = "#e1f1ff";
      base06 = "#eff8ff";
      base07 = "#f7fcff";
      base10 = "#04101b";
      base11 = "#020912";
    };
    accents = {
      red = "#ff868f";
      orange = "#ffa673";
      yellow = "#f5d579";
      green = "#73dfac";
      cyan = "#55dce8";
      blue = "#82adff";
      magenta = "#bca2ff";
      bronze = "#d49b73";
      bright_red = "#ffaab2";
      bright_yellow = "#ffe9a6";
      bright_green = "#a3f5cb";
      bright_cyan = "#95f1f8";
      bright_blue = "#b3ceff";
      bright_magenta = "#d8c4ff";
    };
  };

  "sage-paper" = mkTheme {
    name = "Sage Paper";
    scheme = "Strata Sage Paper";
    slug = "StrataSagePaper";
    polarity = "light";
    family = "Eucalyptus & Moss";
    contrast = "14.45:1";
    description = "Pale green paper with pine accents and dark olive text.";
    primary = "#216343";
    surfaces = {
      base00 = "#f1f6ee";
      base01 = "#e2ecdf";
      base02 = "#cbdcc9";
      base03 = "#4e6556";
      base04 = "#354d3e";
      base05 = "#15261c";
      base06 = "#0d1e14";
      base07 = "#07140c";
      base10 = "#eaf1e6";
      base11 = "#d6e4d3";
    };
    accents = {
      red = "#af2938";
      orange = "#9b450e";
      yellow = "#806000";
      green = "#216343";
      cyan = "#00676e";
      blue = "#2259a3";
      magenta = "#754496";
      bronze = "#875132";
      bright_red = "#962335";
      bright_yellow = "#694e00";
      bright_green = "#155531";
      bright_cyan = "#005960";
      bright_blue = "#17478f";
      bright_magenta = "#693283";
    };
  };

  "apricot-clay" = mkTheme {
    name = "Apricot Clay";
    scheme = "Strata Apricot Clay";
    slug = "StrataApricotClay";
    polarity = "light";
    family = "Peach & Terracotta";
    contrast = "15.04:1";
    description = "Warm peach panels and burnt orange controls with espresso lettering.";
    primary = "#a13e20";
    surfaces = {
      base00 = "#fff3e9";
      base01 = "#f8e5d6";
      base02 = "#eaced0";
      base03 = "#785946";
      base04 = "#5c4034";
      base05 = "#2d1b16";
      base06 = "#21120e";
      base07 = "#160906";
      base10 = "#fbeadd";
      base11 = "#f2daca";
    };
    accents = {
      red = "#b62742";
      orange = "#a13e20";
      yellow = "#815900";
      green = "#286338";
      cyan = "#006470";
      blue = "#2f539e";
      magenta = "#863886";
      bronze = "#67371d";
      bright_red = "#991f38";
      bright_yellow = "#704800";
      bright_green = "#18562a";
      bright_cyan = "#005361";
      bright_blue = "#234183";
      bright_magenta = "#722b71";
    };
  };
}
