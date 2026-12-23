
boot()

with subtest("the first boot is healthy"):
    check_health()
    machine.succeed("test -e /etc/nixos/flake.nix", "grep -q '^ada:\\$' /etc/shadow")
    assert lines("stat -c '%U %a' /home/ada") == ["ada 700"]
    machine.fail("su ada -c 'ls /.ebb'")
    identity = machine.succeed("cat /etc/machine-id /etc/ssh/ssh_host_ed25519_key.pub")

with subtest("a machine left alone has no drift"):
    restart()
    drift = machine.succeed("ebb; ebb drift")
    print(drift)
    assert "nothing would be lost" in drift

with subtest("drift shows what is not kept"):
    machine.succeed(
        "su ada -c 'echo hi > ~/note'",
        "mkdir -p /opt/tool /srv/site",
        "echo x > /opt/tool/bin; echo page > /srv/site/index; echo late > /etc/late.conf",
    )
    drift = machine.succeed("ebb drift")
    assert "/opt/tool/" in drift and "/srv/site/" in drift, drift
    assert "late.conf" not in drift
    machine.succeed("ebb keep /srv/site")
    assert "/srv/site" not in machine.succeed("ebb drift")
    machine.succeed("echo more >> /srv/site/index")

with subtest("identity, homes and service state stay, the rest goes"):
    restart()
    check_health()
    assert machine.succeed("cat /etc/machine-id /etc/ssh/ssh_host_ed25519_key.pub") == identity
    assert lines("cat /home/ada/note") == ["hi"]
    assert lines("cat /srv/site/index") == ["page", "more"]
    assert lines("cat /etc/late.conf") == ["late"]
    machine.fail("test -e /opt/tool")
    assert len(lines("cat /var/lib/plain/boots")) == 3
    assert len(lines("cat /var/lib/dynamic/boots")) == 3
