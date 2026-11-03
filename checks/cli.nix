# StrataOS Native Rust Control Plane, ShellCheck, Spec Parity, and Behavioral Test Check.
{ pkgs }:

let
  strataPkgs = import ../nix/packages.nix { inherit pkgs; };
  strataCli = strataPkgs.strata-cli;

  cliSrc = builtins.path {
    path = ../crates/strata-cli;
    name = "strata-cli-src";
  };
  manifestExample = builtins.path {
    path = ../manifest.example.json;
    name = "manifest.example.json";
  };
  specTsv = builtins.path {
    path = ../scripts/spec.tsv;
    name = "spec.tsv";
  };
  genAssetsSh = builtins.path {
    path = ../scripts/gen-assets.sh;
    name = "gen-assets.sh";
  };
  checkSpecSh = builtins.path {
    path = ../scripts/check-spec.sh;
    name = "check-spec.sh";
  };
  testCliSh = builtins.path {
    path = ../tests/test-cli.sh;
    name = "test-cli.sh";
  };
  testInstallerSh = builtins.path {
    path = ../tests/test-installer.sh;
    name = "test-installer.sh";
  };
in
pkgs.runCommandCC "check-strata-cli" {
  nativeBuildInputs = [
    pkgs.rustc
    pkgs.shellcheck
    pkgs.jq
    pkgs.util-linux
    pkgs.coreutils
    pkgs.gnugrep
    pkgs.gawk
  ];
} ''
  set -euo pipefail

  echo ":: 1. Running ShellCheck on all StrataOS scripts and test suites..."
  shellcheck ${genAssetsSh} ${checkSpecSh} ${testCliSh} ${testInstallerSh}

  echo ":: 2. Compiling & executing Rust unit test suite..."
  mkdir -p work/crates/strata-cli
  cp -r ${cliSrc}/* work/crates/strata-cli/
  cp ${manifestExample} work/manifest.example.json
  (
    cd work/crates/strata-cli
    rustc --edition 2021 -D warnings --test src/lib.rs -o ./lib_tests
    ./lib_tests
  )

  echo ":: 3. Verifying CLI Spec Parity..."
  bash ${checkSpecSh} ${specTsv} "${strataCli}/bin/strata" "work/crates/strata-cli/src/bin/strata.rs"

  echo ":: 4. Running strata & strata-theme behavioral test suite..."
  JQ_BIN="${pkgs.jq}/bin/jq" bash ${testCliSh} "${strataCli}/bin/strata" "${strataCli}/bin/strata-theme"

  echo ":: 5. Running strata-install behavioral & safety test suite..."
  JQ_BIN="${pkgs.jq}/bin/jq" bash ${testInstallerSh} "${strataCli}/bin/strata-install"

  echo "PASS: All StrataOS CLI unit, lint, spec, and behavioral checks passed." > "$out"
''
