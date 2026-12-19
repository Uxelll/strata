{ pkgs, ui, desktop }:
let
  # Only the two read-only fixtures needed by the existing Bubblewrap harness.
  fixture = pkgs.runCommandLocal "strata-ui-fixture" { } ''
    mkdir -p "$out/tests"
    cp ${./desktop.py} "$out/tests/desktop.py"
    cp ${../manifest.example.json} "$out/manifest.example.json"
  '';
  run = pkgs.writeShellScript "run-strata-ui" ''
    set -eu
    cd ${fixture}
    export PATH=${pkgs.lib.makeBinPath (ui.packages ++ [ pkgs.bash pkgs.coreutils ])}
    export STRATA_TEST_FONTS=${ui.STRATA_TEST_FONTS}
    export STRATA_TEST_ICD=${ui.STRATA_TEST_ICD}
    exec bash ${../scripts/test-ui.sh} /home/test ${desktop}
  '';
in
pkgs.testers.runNixOSTest {
  name = "strata-ui";
  nodes.machine = {
    virtualisation.memorySize = 4096;
    virtualisation.cores = 4;
    users.users.test.isNormalUser = true;
  };
  testScript = ''
    machine.start()
    machine.wait_for_unit("multi-user.target")
    try:
        machine.succeed("su - test -c ${run}", timeout=240)
    finally:
        if machine.execute("test -d /home/test/screenshots")[0] == 0:
            machine.copy_from_machine("/home/test/screenshots")
  '';
}
