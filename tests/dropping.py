
boot()
machine.succeed("mkdir -p /srv/site; echo page > /srv/site/index; ebb keep /srv/site")

with subtest("kept files can be replaced by renaming, and survive a crash"):
    machine.succeed("echo newer > /etc/late.tmp && mv /etc/late.tmp /etc/late.conf")
    machine.succeed("echo third >> /srv/site/index; ebb drop /srv/site; ebb keep /srv/site; sync")
    machine.crash()
    boot()
    check_health()
    assert lines("cat /etc/late.conf") == ["newer"]
    assert lines("cat /srv/site/index") == ["page", "third"]

with subtest("dropping forgets, and keeping again does not mix old and new"):
    machine.succeed("ebb drop /srv/site")
    restart()
    machine.fail("test -e /srv/site")
    machine.succeed("mkdir -p /srv/site; echo fresh > /srv/site/new; ebb keep /srv/site")
    assert lines("ls /srv/site") == ["new"]
