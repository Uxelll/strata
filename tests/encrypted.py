
setup.start()
setup.wait_for_unit("multi-user.target")
setup.succeed("echo -n secret > /tmp/password; echo -n 'open sesame' > /tmp/passphrase")
setup.succeed(
    "ebb-install --yes --disk /dev/vda --host box --user ada --desktop none"
    " --password-file /tmp/password --encrypt --passphrase-file /tmp/passphrase"
    f" --system {system} 2>&1"
)
setup.fail("test -e /dev/mapper/ebb")
setup.shutdown()

machine.state_dir = setup.state_dir
boot()
check_health()
machine.succeed("grep -q luks.devices.ebb /etc/nixos/disk.nix")
machine.succeed("mkdir -p /opt/x; echo 1 > /opt/x/y")
restart()
check_health()
machine.fail("test -e /opt/x")
machine.succeed("ebb restore /opt/x; grep 1 /opt/x/y")
