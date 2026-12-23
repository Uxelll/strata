
setup.start()
setup.wait_for_unit("multi-user.target")
setup.succeed("echo -n secret > /tmp/password")
base = "ebb-install --host box --user ada --desktop none --password-file /tmp/password --yes"

with subtest("refuses a disk in use and wrong input"):
    assert "in use" in setup.fail(f"{base} --disk /dev/vdb 2>&1")
    assert "login name" in setup.fail(f"{base} --disk /dev/vda --user 'a\"b' 2>&1")

with subtest("installs and writes a complete configuration"):
    setup.succeed(f"{base} --disk /dev/vda --system {system} 2>&1")
    setup.succeed("mount -o subvol=keep /dev/vda2 /mnt")
    print(setup.succeed("cat /mnt/etc/nixos/{flake,disk,hardware}.nix; ls /mnt/etc/nixos/ebb"))
    setup.fail("grep -rn '@[A-Z]*@' /mnt/etc/nixos/*.nix")
    setup.succeed("umount /mnt")
setup.shutdown()

import os
import shutil

shutil.copyfile(setup.state_dir / "shared.qcow2", os.environ["out"] + "/disk.qcow2")
