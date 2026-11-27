# StrataOS Package Derivations (`strata-priv-helper`, `strata-desktop`, `strata-themes-pack`, `strata-wallpapers`).
{ pkgs, diskoPkg ? null }:

let
  inherit (pkgs) lib;
  contract = import ../modules/contract.nix;
  assets = import ../modules/design/assets.nix { inherit lib; };

  contractJson = pkgs.writeText "strata-contract.json" (builtins.toJSON contract);
  themesJson = pkgs.writeText "strata-themes.json" assets.themesJson;

  cratesSrc = builtins.path {
    path = ../crates;
    name = "strata-crates-src";
  };

  manifestExample = builtins.path {
    path = ../manifest.example.json;
    name = "manifest.example.json";
  };

  installerRuntimeDeps =
    lib.optional (diskoPkg != null) diskoPkg
    ++ [
      pkgs.mkpasswd
      pkgs.btrfs-progs
      pkgs.cryptsetup
      pkgs.gptfdisk
      pkgs.parted
      pkgs.dosfstools
      pkgs.e2fsprogs
      pkgs.util-linux
      pkgs.kmod
      pkgs.coreutils
    ];

  workspaceSrc = lib.cleanSourceWith {
    src = ../.;
    filter = path: _type:
      let
        rel = lib.removePrefix (toString ../. + "/") (toString path);
      in
      rel == "Cargo.toml"
      || rel == "Cargo.lock"
      || rel == "manifest.example.json"
      || rel == "crates"
      || lib.hasPrefix "crates/" rel;
  };

  gpuiRuntimeLibs = [
    pkgs.vulkan-loader
    pkgs.libxkbcommon
    pkgs.wayland
    pkgs.libxcb
    pkgs.libx11
    pkgs.libxext
    pkgs.libxi
    pkgs.fontconfig
    pkgs.freetype
    pkgs.libglvnd
    pkgs.openssl
  ];

  # Standalone Zero-GUI Polkit Privileged Operations Helper (`strata-priv-helper`).
  # Compiled without GTK/GLib/Wayland inputs so headless servers avoid GUI store closure bloat.
  strata-priv-helper = pkgs.stdenv.mkDerivation {
    pname = "strata-priv-helper";
    version = "2.0.0";
    dontUnpack = true;

    nativeBuildInputs = [
      pkgs.rustc
      pkgs.coreutils
    ];

    STRATA_MKPASSWD_BIN = "${pkgs.mkpasswd}/bin/mkpasswd";
    STRATA_RUNTIME_PATH = lib.makeBinPath installerRuntimeDeps;
    STRATA_CONTRACT_JSON = "${contractJson}";
    STRATA_MANIFEST_EXAMPLE_JSON = "${manifestExample}";

    buildPhase = ''
      runHook preBuild
      mkdir -p work/crates
      cp -r ${cratesSrc}/* work/crates/

      rustc --edition 2021 --crate-type=rlib --crate-name=strata_core \
        -C opt-level=2 -C codegen-units=1 -D warnings \
        work/crates/strata-core/src/lib.rs -o work/libstrata_core.rlib

      rustc --edition 2021 -C opt-level=2 -C codegen-units=1 -D warnings \
        work/crates/strata-priv-helper/src/main.rs \
        --extern strata_core=work/libstrata_core.rlib \
        -o strata-priv-helper
      runHook postBuild
    '';

    installPhase = ''
      runHook preInstall
      mkdir -p "$out/bin" "$out/share/polkit-1/actions"
      install -m 0755 strata-priv-helper "$out/bin/strata-priv-helper"

      cat > "$out/share/polkit-1/actions/org.strataos.desktop.policy" <<'POLICY'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE policyconfig PUBLIC
  "-//freedesktop//DTD polkit Policy Configuration 1.0//EN"
  "http://www.freedesktop.org/software/polkit/policyconfig-1.dtd">
<policyconfig>
  <vendor>StrataOS</vendor>
  <vendor_url>https://codeberg.org/vanguard/Strata</vendor_url>
  <action id="org.strataos.desktop.priv-helper">
    <description>Perform scoped StrataOS declarative configuration, lifecycle, snapshot, and installer operations</description>
    <message>Authentication is required to perform privileged StrataOS system operations.</message>
    <defaults>
      <allow_any>auth_admin</allow_any>
      <allow_inactive>auth_admin</allow_inactive>
      <allow_active>auth_admin</allow_active>
    </defaults>
    <annotate key="org.freedesktop.policykit.exec.path">/run/current-system/sw/bin/strata-priv-helper</annotate>
    <annotate key="org.freedesktop.policykit.exec.allow_gui">false</annotate>
  </action>
</policyconfig>
POLICY
      runHook postInstall
    '';

    meta = {
      description = "StrataOS Standalone Zero-GUI Privileged Operations Polkit Helper";
      mainProgram = "strata-priv-helper";
      license = lib.licenses.mit;
      platforms = lib.platforms.linux;
    };
  };

  # Unprivileged Native GPUI Desktop Control Center & Graphical Installer (`strata-desktop`).
  # Compiled hermetically via `buildRustPackage` with zero GTK/GLib dependencies.
  strata-desktop = pkgs.rustPlatform.buildRustPackage {
    pname = "strata-desktop";
    version = "2.0.0";
    src = workspaceSrc;

    cargoLock = {
      lockFile = ../Cargo.lock;
    };

    cargoBuildFlags = [ "-p" "strata-desktop" ];
    cargoTestFlags = [ "-p" "strata-desktop" ];
    # Skip compiling the GPUI test binary during normal package installation (`install.sh` /
    # `nixos-install`) to cut release build time nearly in half. Full unit tests still execute
    # via `checks.${system}.app` (`strataDesktopCheck`) and `cargo test --workspace`.
    doCheck = false;

    nativeBuildInputs = [
      pkgs.pkg-config
      pkgs.cmake
      pkgs.makeWrapper
      pkgs.coreutils
    ];
    nativeCheckInputs = [
      pkgs.mkpasswd
      pkgs.util-linux
      pkgs.coreutils
    ];
    buildInputs = gpuiRuntimeLibs;

    STRATA_MKPASSWD_BIN = "${pkgs.mkpasswd}/bin/mkpasswd";
    STRATA_RUNTIME_PATH = lib.makeBinPath installerRuntimeDeps;
    STRATA_PRIV_HELPER_BIN = "${strata-priv-helper}/bin/strata-priv-helper";
    STRATA_CONTRACT_JSON = "${contractJson}";
    STRATA_THEMES_JSON = "${themesJson}";
    STRATA_MANIFEST_EXAMPLE_JSON = "${manifestExample}";

    postInstall = ''
      mkdir -p "$out/share/applications" "$out/share/icons/hicolor/scalable/apps"

      cat > "$out/share/applications/strata-desktop.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=StrataOS Control Center
GenericName=System Control Center
Comment=Manage StrataOS declarative state, themes, snapshots, diagnostics, and system generations
Exec=strata-desktop
Icon=strata-desktop
Terminal=false
Categories=System;Settings;
Keywords=strata;nixos;system;settings;themes;snapshots;
DESKTOP

      cat > "$out/share/applications/strata-installer.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Install StrataOS
GenericName=System Installer
Comment=Native GPUI Guided & Preseed Installer for StrataOS 2.0
Exec=env STRATA_INSTALLER_MODE=1 strata-desktop
Icon=strata-installer
Terminal=false
Categories=System;Settings;
Keywords=linux;installer;strata;nixos;
DESKTOP

      cat > "$out/share/icons/hicolor/scalable/apps/strata-desktop.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">
  <rect width="128" height="128" rx="24" fill="#0b0f17"/>
  <rect x="16" y="24" width="96" height="20" rx="6" fill="#3b82f6"/>
  <rect x="16" y="54" width="96" height="20" rx="6" fill="#0ea5e9" fill-opacity="0.85"/>
  <rect x="16" y="84" width="96" height="20" rx="6" fill="#e2e8f0" fill-opacity="0.9"/>
</svg>
SVG

      cat > "$out/share/icons/hicolor/scalable/apps/strata-installer.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">
  <rect width="128" height="128" rx="24" fill="#0f172a"/>
  <rect x="20" y="24" width="88" height="16" rx="5" fill="#38bdf8"/>
  <rect x="20" y="48" width="88" height="16" rx="5" fill="#3b82f6"/>
  <path d="M64 70v32m0 0l-14-14m14 14l14-14" stroke="#f1f5f9" stroke-width="8" stroke-linecap="round" stroke-linejoin="round" fill="none"/>
</svg>
SVG
    '';

    postFixup = ''
      wrapProgram "$out/bin/strata-desktop" \
        --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath gpuiRuntimeLibs}" \
        --prefix XDG_DATA_DIRS : "$out/share" \
        --prefix PATH : "${strata-priv-helper}/bin"
    '';

    passthru = {
      privHelper = strata-priv-helper;
    };

    meta = {
      description = "StrataOS Native GPUI Desktop Control Center and System Installer";
      mainProgram = "strata-desktop";
      license = lib.licenses.mit;
      platforms = lib.platforms.linux;
    };
  };

  strata-themes-pack = assets.mkThemesPack pkgs;

  strata-wallpapers = pkgs.runCommandLocal "strata-wallpapers-2.0.0" { } (
    ''
      mkdir -p "$out/share/wallpapers/StrataOS"
    '' + lib.concatStringsSep "\n" (lib.mapAttrsToList (id: t: ''
      cp ${pkgs.writeText "${id}-wallpaper.svg" t.wallpaperSvg} "$out/share/wallpapers/StrataOS/${id}.svg"
    '') assets.byTheme)
  );
in
{
  inherit strata-desktop strata-priv-helper strata-themes-pack strata-wallpapers;
  default = strata-desktop;
}
