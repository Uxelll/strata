# StrataOS Package Derivations (`strata-priv-helper`, `strata-desktop`, `strata-themes-pack`, `strata-wallpapers`).
{ pkgs, diskoPkg ? null }:

let
  inherit (pkgs) lib;
  contract = import ../modules/contract.nix;
  assets = import ../modules/design/assets.nix { inherit lib; };

  contractJson = pkgs.writeText "strata-contract.json" (builtins.toJSON contract);
  themesJson = pkgs.writeText "strata-themes.json" assets.themesJson;
  tackReader = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../scripts/tack-pins.py ../nix/tack-sources.json ];
  };

  manifestExample = builtins.path {
    path = ../manifest.example.json;
    name = "manifest.example.json";
  };
  manifestOrigin = builtins.path {
    path = ../manifest.origin.json;
    name = "manifest.origin.json";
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
      || rel == "clippy.toml"
      || rel == "manifest.example.json"
      || rel == "manifest.origin.json"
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
  # Built hermetically via `buildRustPackage` without any GUI/Wayland/Vulkan `buildInputs`
  # so headless servers avoid GUI store closure bloat.
  strata-priv-helper = pkgs.rustPlatform.buildRustPackage {
    pname = "strata-priv-helper";
    version = "2.0.0";
    # Cargo resolves the whole workspace, but GUI implementation changes
    # cannot affect the core/helper packages or their tests.
    src = lib.cleanSourceWith {
      src = workspaceSrc;
      filter = path: _type:
        let desktop = toString ../crates/strata-desktop + "/";
        in !lib.hasPrefix desktop (toString path)
          || toString path == desktop + "Cargo.toml";
    };

    cargoLock = {
      lockFile = ../Cargo.lock;
    };

    cargoBuildFlags = [ "-p" "strata-priv-helper" ];
    cargoTestFlags = [ "-p" "strata-core" "-p" "strata-priv-helper" ];
    doCheck = false;

    nativeBuildInputs = [
      pkgs.coreutils
    ];
    nativeCheckInputs = [
      pkgs.mkpasswd
      pkgs.util-linux
      pkgs.coreutils
    ];

    STRATA_MKPASSWD_BIN = "${pkgs.mkpasswd}/bin/mkpasswd";
    STRATA_RUNTIME_PATH = lib.makeBinPath installerRuntimeDeps;
    STRATA_CONTRACT_JSON = "${contractJson}";
    STRATA_MANIFEST_EXAMPLE_JSON = "${manifestExample}";
    STRATA_MANIFEST_ORIGIN_JSON = "${manifestOrigin}";

    postInstall = ''
      mkdir -p "$out/share/polkit-1/actions"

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
    '';

    meta = {
      description = "StrataOS Standalone Zero-GUI Privileged Operations Polkit Helper";
      mainProgram = "strata-priv-helper";
      license = lib.licenses.mit;
      platforms = lib.platforms.linux;
    };
  };

  # Compile the locked dependency graph once for both the tested and shipped
  # desktop. Only manifests and the local xattr patch affect this build.
  desktopDeps = pkgs.rustPlatform.buildRustPackage {
    pname = "strata-desktop-deps";
    version = "2.0.0";
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        ../Cargo.toml
        ../Cargo.lock
        ../crates/strata-core/Cargo.toml
        ../crates/strata-desktop/Cargo.toml
        ../crates/strata-priv-helper/Cargo.toml
        ../crates/xattr-compat
      ];
    };
    cargoLock.lockFile = ../Cargo.lock;
    nativeBuildInputs = [ pkgs.pkg-config pkgs.cmake pkgs.makeWrapper pkgs.coreutils ];
    buildInputs = gpuiRuntimeLibs;
    postUnpack = ''
      mkdir -p "$sourceRoot"/crates/strata-{core,desktop,priv-helper}/src
      touch "$sourceRoot"/crates/strata-{core,desktop}/src/lib.rs
      touch "$sourceRoot"/crates/strata-{desktop,priv-helper}/src/main.rs
    '';
    cargoBuildFlags = [ "-p" "strata-desktop" "--lib" ];
    doCheck = false;
    installPhase = ''
      # Never export placeholder workspace artifacts, even with identical mtimes.
      cargo clean --offline --release --target ${pkgs.stdenv.hostPlatform.rust.rustcTarget} -p strata-core -p strata-desktop
      mv target "$out"
    '';
    dontFixup = true;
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
    preBuild = ''
      # Do not preserve store hardlinks between distinct Cargo lock files.
      cp -r ${desktopDeps} target
      chmod -R u+w target
      # The vendor hook copies locked sources with fresh mtimes. Give all
      # restored artifacts one later timestamp so Cargo sees a coherent build.
      touch "$TMPDIR/deps-stamp"
      find target -type f -exec touch -r "$TMPDIR/deps-stamp" {} +
    '';
    passthru.dependencies = desktopDeps;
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
    STRATA_TACK_READER = pkgs.writeShellScript "strata-tack-reader" ''
      export PATH=${lib.makeBinPath [ pkgs.gitMinimal pkgs.nix ]}
      export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_ALLOW_PROTOCOL=https
      export GIT_SSL_CAINFO=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt
      export NIX_SSL_CERT_FILE="$GIT_SSL_CAINFO"
      exec ${pkgs.coreutils}/bin/timeout 160 ${pkgs.python3}/bin/python3 -I ${tackReader}/scripts/tack-pins.py inspect "$@"
    '';
    STRATA_CONTRACT_JSON = "${contractJson}";
    STRATA_THEMES_JSON = "${themesJson}";
    STRATA_APPSTREAM = import ./appstream.nix { inherit pkgs; };
    STRATA_CURL = "${pkgs.curl}/bin/curl";
    STRATA_MANIFEST_EXAMPLE_JSON = "${manifestExample}";
    STRATA_MANIFEST_ORIGIN_JSON = "${manifestOrigin}";

    postInstall = ''
      mkdir -p "$out/share/applications" "$out/share/icons/hicolor/scalable/apps"

      cat > "$out/share/applications/strata-desktop.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Control Center
GenericName=Manage StrataOS
Comment=Manage apps, appearance, persistence, security, snapshots, and updates
Exec=strata-desktop
Icon=strata-desktop
Terminal=false
Categories=System;Settings;
Keywords=strata;origin;nixos;system;settings;performance;themes;snapshots;
DESKTOP

      cat > "$out/share/applications/strata-installer.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Install StrataOS
TryExec=/etc/strata/live-installer
GenericName=System Installer
Comment=Guided installation for StrataOS Origin
Exec=env STRATA_INSTALLER_MODE=1 STRATA_EDITION=origin strata-desktop
Icon=strata-installer
Terminal=false
Categories=System;Settings;
Keywords=linux;installer;strata;origin;nixos;
DESKTOP

      cat > "$out/share/icons/hicolor/scalable/apps/strata-desktop.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">
  <rect x="4" y="4" width="120" height="120" rx="28" fill="#242426"/>
  <rect x="4.5" y="4.5" width="119" height="119" rx="27.5" fill="none" stroke="#3a3a3f" stroke-width="2"/>
  <rect x="28" y="34" width="72" height="12" rx="4" fill="#67b7d1"/>
  <rect x="28" y="58" width="52" height="12" rx="4" fill="#67b7d1"/>
  <rect x="28" y="82" width="32" height="12" rx="4" fill="#67b7d1"/>
</svg>
SVG

      cat > "$out/share/icons/hicolor/scalable/apps/strata-installer.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">
  <rect x="4" y="4" width="120" height="120" rx="28" fill="#242426"/>
  <rect x="4.5" y="4.5" width="119" height="119" rx="27.5" fill="none" stroke="#3a3a3f" stroke-width="2"/>
  <rect x="28" y="30" width="72" height="10" rx="4" fill="#67b7d1"/>
  <rect x="28" y="48" width="52" height="10" rx="4" fill="#67b7d1"/>
  <path d="M64 68v28m0 0l-13-13m13 13l13-13" stroke="#67b7d1" stroke-width="8" stroke-linecap="round" stroke-linejoin="round" fill="none"/>
</svg>
SVG
    '';

    # Minimal live images disable system Fontconfig. GPUI needs a resolvable fallback.
    postFixup = ''
      wrapProgram "$out/bin/strata-desktop" \
        --run 'if [[ ! -r /etc/fonts/fonts.conf && -z "$FONTCONFIG_FILE" ]]; then export FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}; fi' \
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
