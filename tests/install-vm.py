"""Boot the unmodified ISO, install, then cold-boot the target twice under KVM."""
import argparse
import json
import os
from pathlib import Path
import resource
import secrets
import shutil
import socket
import subprocess
import tempfile
import time


QEMU = Path(shutil.which("qemu-system-x86_64")).resolve()
FIRMWARE = QEMU.parent.parent / "share/qemu"
GUEST = Path(__file__).with_name("install-guest.sh").read_text()


class Console:
    def __init__(self, process, directory):
        self.proc = process
        self.directory = directory
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(10)
        for _ in range(100):
            self.check()
            try:
                self.sock.connect(str(directory / "control"))
                break
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(0.1)
        self.stream = self.sock.makefile("rb")
        self.stream.readline()
        self.command("qmp_capabilities")

    def check(self):
        if self.proc.poll() is not None:
            raise RuntimeError("guest exited prematurely")

    def command(self, name, **args):
        payload = json.dumps({"execute": name, "arguments": args}) + "\n"
        self.sock.sendall(payload.encode())
        while True:
            result = json.loads(self.stream.readline())
            if "error" in result:
                raise RuntimeError(result["error"]["class"])
            if "return" in result:
                return

    def key(self, key):
        self.command("human-monitor-command", **{"command-line": "sendkey " + key + " 40"})
        time.sleep(0.09)

    def enter(self, text):
        for char in text:
            self.key({" ": "spc", "/": "slash"}.get(char, char))
        self.key("ret")

    def screen(self):
        self.command("screendump", filename="screen.ppm")
        return subprocess.check_output(
            ["tesseract", "screen.ppm", "stdout", "--psm", "6", "quiet"],
            cwd=self.directory, text=True, timeout=15,
        ).lower()

    def login(self, live, password, encrypted):
        deadline = time.monotonic() + 210
        # A key during the ten-second GRUB countdown cancels automatic boot.
        # Leave firmware and the unmodified default boot entry undisturbed.
        time.sleep(25 if live else 10)
        unlocked = live or not encrypted
        while time.monotonic() < deadline:
            self.check()
            time.sleep(4)
            if not unlocked:
                screen = self.screen()
                if any(word in screen for word in ("passphrase", "unlock", "password", "cryptstrata")):
                    self.enter(password)
                    unlocked = True
                continue
            self.key("ctrl-alt-f3")
            time.sleep(1)
            screen = self.screen()
            if live and "nixos@" in screen:
                break
            if "login:" in screen or "login :" in screen:
                self.enter("nixos" if live else "user")
                time.sleep(2)
                if not live:
                    self.enter(password)
                break
        else:
            raise RuntimeError("no guest console login prompt: " + screen[-600:].replace(password, "[redacted]"))
        time.sleep(3)
        self.enter("sudo bash /dev/vdb")
        if not live:
            time.sleep(2)
            self.enter(password)


def boot(directory, phase, iso, encrypted, target_id, password):
    start = time.monotonic()
    live = phase == "install"
    print(f"Starting {phase}, encrypted={encrypted}", flush=True)
    script = f"phase={phase}\nencrypted={json.dumps(encrypted)}\ntarget_id={target_id}\n"
    if live:
        script += f"password={password}\n"
    with (directory / "fixture").open("wb") as disk:
        disk.write((script + GUEST + "\n").encode())
        disk.truncate(1024 * 1024)
    serial = directory / "serial"
    serial.write_text("")
    args = [
        QEMU, "-machine", "q35,accel=kvm", "-cpu", "host", "-smp", "4",
        "-m", "6144" if os.environ.get("GITHUB_ACTIONS") else "4096",
        "-display", "none", "-no-reboot", "-nic", "user,model=virtio-net-pci",
        "-qmp", "unix:control,server=on,wait=off", "-serial", "file:serial",
        "-drive", f"if=pflash,format=raw,readonly=on,file={FIRMWARE}/edk2-x86_64-code.fd",
        "-drive", "if=pflash,format=raw,file=vars.fd",
        "-drive", "if=none,id=target,format=raw,file=target",
        "-device", f"virtio-blk-pci,drive=target,serial={target_id}",
        "-drive", "if=none,id=fixture,format=raw,readonly=on,file=fixture",
        "-device", "virtio-blk-pci,drive=fixture,serial=strata-fixture",
    ]
    if live:
        (directory / "origin.iso").symlink_to(iso)
        args += ["-cdrom", "origin.iso", "-boot", "order=d"]
    with subprocess.Popen(args, cwd=directory) as proc:
        try:
            console = Console(proc, directory)
            console.login(live, password, encrypted)
            deadline = time.monotonic() + 45
            while time.monotonic() < deadline:
                if f"STRATA START {phase}" in serial.read_text(errors="replace"):
                    break
                console.check()
                time.sleep(1)
            else:
                raise RuntimeError("guest script did not start: " + console.screen()[-500:].replace(password, "[redacted]"))
            deadline = time.monotonic() + (2100 if live else 180)
            while proc.poll() is None:
                status = serial.read_text(errors="replace")
                if "STRATA FAILED" in status:
                    raise RuntimeError(f"{phase} guest checks failed")
                if time.monotonic() > deadline:
                    raise TimeoutError(f"{phase} exceeded time budget")
                time.sleep(2)
        finally:
            if proc.poll() is None:
                proc.kill()
            report = serial.read_text(errors="replace").replace(password, "[redacted]")
            print(report[-3500:], flush=True)
        if proc.returncode or f"STRATA PASS {phase}" not in report:
            raise RuntimeError(f"{phase} failed")
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    allocated = (directory / "target").stat().st_blocks * 512 / 1024**3
    print(f"{phase} finished in {time.monotonic() - start:.1f}s; "
          f"peak child RSS so far {usage.ru_maxrss / 1024:.0f} MiB; "
          f"disk allocated {allocated:.2f} GiB", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("mode", choices=["plain", "luks"])
    args = parser.parse_args()
    iso = args.iso.resolve(strict=True)
    if not iso.is_file() or iso.suffix != ".iso" or os.geteuid() == 0:
        parser.error("run unprivileged with a regular ISO file")
    Path("artifacts").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir="artifacts") as work:
        directory = Path(work).resolve()
        shutil.copyfile(FIRMWARE / "edk2-i386-vars.fd", directory / "vars.fd")
        with (directory / "target").open("xb") as disk:
            disk.truncate(40 * 1024**3)
        target_id = "strata-" + secrets.token_hex(6)
        password = secrets.token_hex(12)
        for phase in ("install", "first", "second"):
            boot(directory, phase, iso, args.mode == "luks", target_id, password)
