
def boot():
    machine.start()
    machine.wait_for_unit("multi-user.target")


def restart():
    machine.shutdown()
    boot()


def lines(command):
    return machine.succeed(command).strip().splitlines()


def check_health():
    assert lines("systemctl --failed --no-legend --plain") == []
    assert "subvol=/root" in lines("findmnt -no OPTIONS /")[0].split(",")
    assert "ebb:" not in machine.succeed("journalctl -b -o cat -u ebb-turn -u ebb-bind")

