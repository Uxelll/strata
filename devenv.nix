{ pkgs, lib, ... }:
let
  contract = import ./modules/contract.nix;
  themes = import ./modules/design/themes.nix;
  assets = import ./modules/design/assets.nix { inherit lib themes; };
  libraryPath = with pkgs; [
    vulkan-loader
    libxkbcommon
    wayland
    libxcb
    libx11
    libxext
    libxi
    fontconfig
    freetype
    libglvnd
    openssl
  ];
in
{
  name = "strata";

  packages = with pkgs; [
    git
    just
    shellcheck
    jq
    python3
    curl
    hyperfine
    mkpasswd
    gdb
    lldb
    strace
    lsof
    perf
    qemu
    gcc
    cmake
    pkg-config
    bubblewrap
    xvfb-run
    xdotool
    tesseract
    imagemagick
    mesa
    dejavu_fonts
    vulkan-loader
    libxkbcommon
    wayland
    libxcb
    libx11
    libxext
    libxi
    fontconfig
    freetype
    libglvnd
    openssl
  ];

  languages.rust.enable = true;

  env = {
    LD_LIBRARY_PATH = lib.makeLibraryPath libraryPath;
    STRATA_TEST_FONTS = pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; };
    STRATA_TEST_ICD = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json";
    STRATA_CONTRACT_JSON = "${pkgs.writeText "strata-contract.json" (builtins.toJSON contract)}";
    STRATA_THEMES_JSON = "${pkgs.writeText "strata-themes.json" assets.themesJson}";
    STRATA_APPSTREAM = "${import ./nix/appstream.nix { inherit pkgs; }}";
    STRATA_CURL = "${pkgs.curl}/bin/curl";
    STRATA_TACK_READER = (import ./nix/packages.nix { inherit pkgs; }).strata-desktop.STRATA_TACK_READER;
    STRATA_MANIFEST_EXAMPLE_JSON = "${./manifest.example.json}";
    STRATA_MANIFEST_ORIGIN_JSON = "${./manifest.origin.json}";
  };
}
