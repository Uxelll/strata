
boot()

with subtest("system paths are refused"):
    assert "NixOS manages" in machine.fail("ebb keep /etc 2>&1")
    assert "from your configuration" in machine.fail("ebb keep /etc/fstab 2>&1")
    assert "root" in machine.fail("su ada -c 'ebb drift' 2>&1")

with subtest("forgotten data comes back with its owner"):
    machine.succeed(
        "mkdir -p /var/lib/app; echo one > /var/lib/app/db",
        "chown -R ada:users /var/lib/app; chmod 750 /var/lib/app",
    )
    restart()
    machine.fail("test -e /var/lib/app")
    assert "old root" in machine.succeed("ebb find /var/lib/app")
    assert "not kept yet" in machine.succeed("ebb restore /var/lib/app")
    assert lines("stat -c '%U %a' /var/lib/app") == ["ada 750"]

with subtest("snapshots bring back an earlier version"):
    machine.succeed("ebb keep /var/lib/app; ebb snap before the edit; echo three > /var/lib/app/db")
    assert "before the edit" in machine.succeed("ebb log")
    machine.succeed("ebb restore /var/lib/app/db")
    assert lines("cat /var/lib/app/db") == ["one"]
    assert lines("cat /var/lib/app/db.before-*") == ["three"]
    assert "in use" in machine.fail("ebb restore /var/lib/app 2>&1")
    machine.fail("test -e /var/lib/app.ebb-restoring")

with subtest("review works on a real terminal"):
    machine.succeed("mkdir -p /opt/a /opt/b; echo 1 > /opt/a/x; echo 22 > /opt/b/y")
    machine.succeed(
        "(sleep 1; printf k; sleep .3; printf i; sleep .3; printf '\\r'; sleep 1)"
        " | script -qec 'ebb review' /tmp/typescript"
    )
    assert "nothing would be lost" in machine.succeed("ebb drift")
    assert "/opt/b/" in lines("cat /keep/.ebb/keep")
    assert "/opt/a" in lines("cat /keep/.ebb/ignore")

with subtest("switching takes a snapshot, and tidying spares the newest"):
    machine.succeed("/run/current-system/bin/switch-to-configuration test 2>&1")
    assert "before test" in machine.succeed("ebb log")
    machine.succeed("systemctl start ebb-snapshot.service", "ebb snap; ebb snap; ebb tidy --days 0")
    past = machine.succeed("ebb log")
    print(past)
    assert past.count("snapshot") == 3 and past.count("old root") == 2, past
    check_health()
