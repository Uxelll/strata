# 7 Perceptually Uniform, WCAG 2.1 AA/AAA Verified StrataOS Palettes.
# Self-contained Base24 definitions (5 Dark Architectural + 2 Daylight High-Contrast).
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
  "obsidian-cyan" = mkTheme {
    name = "Obsidian Cyan";
    scheme = "Strata Obsidian Cyan";
    slug = "StrataObsidianCyan";
    polarity = "dark";
    family = "Architectural Slate & Electric Cyan";
    contrast = "15.41:1";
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
    contrast = "16.50:1";
    description = "Calm polar slate engineered for extended software engineering sessions.";
    primary = "#2dd4bf";
    surfaces = {
      base00 = "#0f172a";
      base01 = "#1e293b";
      base02 = "#273549";
      base03 = "#7c8ba1";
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
    contrast = "16.82:1";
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
    contrast = "15.47:1";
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
    contrast = "15.88:1";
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
    contrast = "15.65:1";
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
}
