# StrataOS Stateless Ephemeral Root & Reboot Persistence NixOS VM Test Specification.
{ pkgs, strataModule }:

pkgs.testers.runNixOSTest {
  name = "strata-vm-stateless-persistence";

  nodes.machine = { lib, ... }: {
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
      # Ephemeral tmpfs root with dedicated Btrfs /persist subvolume drive
      emptyDiskImages = [ 2048 ];
      fileSystems = {
        "/" = lib.mkForce {
          device = "none";
          fsType = "tmpfs";
          options = [ "defaults" "size=1G" "mode=755" ];
          neededForBoot = true;
        };
        "/persist" = {
          device = "/dev/vdb";
          fsType = "btrfs";
          autoFormat = true;
          neededForBoot = true;
        };
      };
    };
    boot.initrd.supportedFilesystems = [ "btrfs" ];
  };

  testScript = ''
    start_all()
    machine.wait_for_unit("multi-user.target")

    # 1. Verify / is mounted as tmpfs, /persist is mounted as btrfs, and no units failed
    machine.succeed("findmnt -n -o FSTYPE / | grep -q '^tmpfs$'")
    machine.succeed("findmnt -n -o FSTYPE /persist | grep -q '^btrfs$'")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")
    mid_before = machine.succeed("cat /etc/machine-id").strip()
    assert len(mid_before) == 32, f"unexpected machine-id: {mid_before}"

    # 2. Write both ephemeral and persistent files before reboot
    machine.succeed("echo 'ephemeral-root-file' > /root-transient.txt")
    machine.succeed("mkdir -p /var/lib/strata-test && echo 'survived' > /var/lib/strata-test/state.txt")
    machine.succeed("mkdir -p /home/alice/PersistedWork && echo 'user-data' > /home/alice/PersistedWork/note.txt && chown -R alice:users /home/alice/PersistedWork")
    machine.succeed("mkdir -p /home/alice/.config/strata-app && echo 'key=value' > /home/alice/.config/strata-app/settings.conf && chown -R alice:users /home/alice/.config")

    # 3. Reboot VM and verify ephemeral root is wiped while /persist state survives
    machine.shutdown()
    machine.start()
    machine.wait_for_unit("multi-user.target")

    # 4. Verify root is wiped clean, no units failed, and machine-id persisted
    machine.fail("test -e /root-transient.txt")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")
    mid_after = machine.succeed("cat /etc/machine-id").strip()
    assert mid_before == mid_after, f"machine-id changed across reboot: {mid_before} != {mid_after}"

    # 5. Verify persistent system state survived
    machine.succeed("grep -q '^survived$' /var/lib/strata-test/state.txt")

    # 6. Verify persistent user state survived with correct ownership
    machine.succeed("grep -q '^user-data$' /home/alice/PersistedWork/note.txt")
    machine.succeed("grep -q '^key=value$' /home/alice/.config/strata-app/settings.conf")
    machine.succeed("stat -c '%U:%G' /home/alice/PersistedWork | grep -q '^alice:users$'")

    # 7. Verify zero-GUI strata-priv-helper (headless server profile omits strata-desktop) and exported NixOS metadata
    machine.succeed("test -x /run/current-system/sw/bin/strata-priv-helper")
    machine.fail("test -e /run/current-system/sw/bin/strata-desktop")
    machine.succeed("test -s /etc/strata/activated-manifest.json")
    machine.succeed("test -s /etc/strata/contract.json")
    machine.succeed("test -s /etc/strata/persistence.json")

    # 8. Verify automated Btrfs recovery snapshot service (using btrfs filesystem usage -b) creates a read-only snapshot
    machine.succeed("systemctl start strata-persist-snapshot.service")
    machine.succeed("ls -d /persist/.snapshots/auto-* | grep -q '/persist/.snapshots/auto-'")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")

    # 9. Verify Boot Health Guard attestation survived reboot & filtered Btrfs balance runs cleanly
    machine.succeed("${pkgs.jq}/bin/jq -e '.ok == true and .rootFs == \"tmpfs\" and .persistFs == \"btrfs\" and .persistOk == true and (.failedUnits | length == 0)' /run/strata/boot-health.json")
    machine.succeed("test \"$(wc -l < /var/log/strata-boot-health.jsonl)\" -ge 2")
    machine.succeed("systemctl start strata-btrfs-balance.service")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")

    machine.succeed("systemctl show -p Slice strata-btrfs-balance.service | grep -q 'Slice=strata-background.slice'")
    machine.succeed("systemctl show -p Slice strata-persist-snapshot.service | grep -q 'Slice=strata-background.slice'")
    machine.succeed("systemctl show -p CPUWeight strata-background.slice | grep -q 'CPUWeight=25'")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")
  '';
}
