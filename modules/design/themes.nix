# 7 Perceptually Uniform, WCAG 2.1 AA/AAA Verified StrataOS Palettes
# Includes 5 Dark Architectural Themes and 2 True Daylight High-Contrast Themes.
{ pool }:

let
  f = family: step: pool.families.${family}.${toString step};

  mkTheme = { scheme, slug, polarity, description, surfaces, accents }:
    surfaces // {
      inherit scheme slug polarity description;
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

  obsidianSurfaces = {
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

  nordicSurfaces = {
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

  carbonSurfaces = {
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

  evergreenSurfaces = {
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

  titaniumSurfaces = {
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

  alabasterSurfaces = {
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

  parchmentSurfaces = {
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
in
{
  "obsidian-cyan" = mkTheme {
    scheme = "Strata Obsidian Cyan";
    slug = "StrataObsidianCyan";
    polarity = "dark";
    description = "Signature deep carbon-slate dark theme with precision sky-cyan and emerald accents.";
    surfaces = obsidianSurfaces;
    accents = {
      red = f "crimson" 5;
      orange = f "coral" 5;
      yellow = f "amber" 6;
      green = f "emerald" 5;
      cyan = f "cyan" 5;
      blue = f "azure" 5;
      magenta = f "violet" 5;
      bronze = f "bronze" 5;
      bright_red = f "crimson" 6;
      bright_yellow = f "gold" 6;
      bright_green = f "emerald" 6;
      bright_cyan = f "cyan" 6;
      bright_blue = f "sky" 6;
      bright_magenta = f "violet" 6;
    };
  };

  "nordic-aurora" = mkTheme {
    scheme = "Strata Nordic Aurora";
    slug = "StrataNordicAurora";
    polarity = "dark";
    description = "Arctic navy workspace with aurora teal, glacier white, and borealis indigo highlights.";
    surfaces = nordicSurfaces;
    accents = {
      red = f "crimson" 5;
      orange = f "coral" 5;
      yellow = f "amber" 6;
      green = f "jade" 5;
      cyan = f "teal" 5;
      blue = f "azure" 5;
      magenta = f "indigo" 5;
      bronze = f "bronze" 6;
      bright_red = f "crimson" 6;
      bright_yellow = f "gold" 6;
      bright_green = f "jade" 6;
      bright_cyan = f "teal" 6;
      bright_blue = f "azure" 6;
      bright_magenta = f "indigo" 6;
    };
  };

  "carbon-violet" = mkTheme {
    scheme = "Strata Carbon Violet";
    slug = "StrataCarbonViolet";
    polarity = "dark";
    description = "OLED-friendly abyssal carbon theme with ultraviolet, orchid, and rose highlights.";
    surfaces = carbonSurfaces;
    accents = {
      red = f "crimson" 5;
      orange = f "coral" 5;
      yellow = f "amber" 6;
      green = f "emerald" 5;
      cyan = f "cyan" 5;
      blue = f "cobalt" 5;
      magenta = f "orchid" 5;
      bronze = f "bronze" 5;
      bright_red = f "rose" 6;
      bright_yellow = f "gold" 6;
      bright_green = f "emerald" 6;
      bright_cyan = f "cyan" 6;
      bright_blue = f "cobalt" 6;
      bright_magenta = f "orchid" 6;
    };
  };

  "evergreen-mist" = mkTheme {
    scheme = "Strata Evergreen Mist";
    slug = "StrataEvergreenMist";
    polarity = "dark";
    description = "Calm botanical forest slate with jade, sage, and warm ochre accents.";
    surfaces = evergreenSurfaces;
    accents = {
      red = f "crimson" 5;
      orange = f "coral" 5;
      yellow = f "ochre" 5;
      green = f "jade" 5;
      cyan = f "teal" 5;
      blue = f "sky" 5;
      magenta = f "orchid" 5;
      bronze = f "bronze" 5;
      bright_red = f "crimson" 6;
      bright_yellow = f "ochre" 6;
      bright_green = f "jade" 6;
      bright_cyan = f "teal" 6;
      bright_blue = f "sky" 6;
      bright_magenta = f "orchid" 6;
    };
  };

  "titanium-amber" = mkTheme {
    scheme = "Strata Titanium Amber";
    slug = "StrataTitaniumAmber";
    polarity = "dark";
    description = "Industrial gunmetal engineering theme with high-visibility amber and cobalt telemetry accents.";
    surfaces = titaniumSurfaces;
    accents = {
      red = f "crimson" 5;
      orange = f "coral" 5;
      yellow = f "amber" 5;
      green = f "sage" 5;
      cyan = f "cyan" 5;
      blue = f "cobalt" 5;
      magenta = f "violet" 5;
      bronze = f "bronze" 5;
      bright_red = f "crimson" 6;
      bright_yellow = f "amber" 6;
      bright_green = f "sage" 6;
      bright_cyan = f "cyan" 6;
      bright_blue = f "cobalt" 6;
      bright_magenta = f "violet" 6;
    };
  };

  "alabaster-ink" = mkTheme {
    scheme = "Strata Alabaster Ink";
    slug = "StrataAlabasterInk";
    polarity = "light";
    description = "High-contrast daylight engineering theme with crisp ink typography on alabaster paper.";
    surfaces = alabasterSurfaces;
    accents = {
      red = f "crimson" 3;
      orange = f "coral" 3;
      yellow = f "gold" 3;
      green = f "emerald" 3;
      cyan = f "cyan" 3;
      blue = f "cobalt" 3;
      magenta = f "violet" 3;
      bronze = f "bronze" 3;
      bright_red = f "rose" 3;
      bright_yellow = f "ochre" 3;
      bright_green = f "jade" 3;
      bright_cyan = f "teal" 3;
      bright_blue = f "azure" 3;
      bright_magenta = f "orchid" 3;
    };
  };

  "solar-parchment" = mkTheme {
    scheme = "Strata Solar Parchment";
    slug = "StrataSolarParchment";
    polarity = "light";
    description = "Warm editorial daylight theme on stone parchment for zero-glare long-session reading.";
    surfaces = parchmentSurfaces;
    accents = {
      red = f "crimson" 3;
      orange = f "coral" 3;
      yellow = f "ochre" 3;
      green = f "sage" 3;
      cyan = f "teal" 3;
      blue = f "indigo" 3;
      magenta = f "orchid" 3;
      bronze = f "bronze" 3;
      bright_red = f "rose" 3;
      bright_yellow = f "amber" 3;
      bright_green = f "emerald" 3;
      bright_cyan = f "cyan" 3;
      bright_blue = f "cobalt" 3;
      bright_magenta = f "violet" 3;
    };
  };
}
