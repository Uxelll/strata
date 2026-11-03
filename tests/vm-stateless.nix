# StrataOS Stateless Ephemeral Root & Reboot Persistence NixOS VM Test Specification.
{ pkgs, strataModule }:

pkgs.testers.runNixOSTest {
  name = "strata-vm-stateless-persistence";

  nodes.machine = { ... }: {
    imports = [ strataModule ];

    strata = {
      hostname = "strata-vm";
      username = "alice";
      profile = "server";
      storage.disk = "/dev/vda";
      persistence = {
        preset = "minimal";
        directories = [ "/var/lib/strata-test" ];
        user.directories = [ "PersistedWork" ];
      };
    };

    virtualisation = {
      memorySize = 2048;
      cores = 2;
    };
  };

  testScript = ''
    start_all()
    machine.wait_for_unit("multi-user.target")

    # 1. Verify / is mounted as tmpfs
    machine.succeed("findmnt -n -o FSTYPE / | grep -q '^tmpfs$'")

    # 2. Write both ephemeral and persistent files before reboot
    machine.succeed("echo 'ephemeral-root-file' > /root-transient.txt")
    machine.succeed("mkdir -p /var/lib/strata-test && echo 'survived' > /var/lib/strata-test/state.txt")
    machine.succeed("mkdir -p /home/alice/PersistedWork && echo 'user-data' > /home/alice/PersistedWork/note.txt")

    # 3. Reboot VM and verify ephemeral root is wiped while /persist state survives
    machine.shutdown()
    machine.start()
    machine.wait_for_unit("multi-user.target")

    machine.fail("test -e /root-transient.txt")
    machine.succeed("grep -q '^survived$' /var/lib/strata-test/state.txt")
    machine.succeed("grep -q '^user-data$' /home/alice/PersistedWork/note.txt")
    machine.succeed("strata --version")
  '';
}
