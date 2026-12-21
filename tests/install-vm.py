"""Boot the unmodified ISO, install, then cold-boot the target twice under KVM."""
import argparse
import fcntl
import hashlib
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
VCPUS = str(max(4, min(os.cpu_count() or 4, 8)))
BUILD_CORES = str(os.cpu_count() or 4)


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
                return result["return"]

    def key(self, key):
        self.command("human-monitor-command", **{"command-line": "sendkey " + key + " 40"})
        time.sleep(0.03)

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

    def wait_screen(self, words, timeout=90):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            self.check()
            self.command("screendump", filename="screen.ppm")
            bitmap = subprocess.check_output(
                ["magick", "screen.ppm", "-resize", "180%", "-negate", "-colorspace", "Gray", "ppm:-"],
                cwd=self.directory, timeout=10,
            )
            text = subprocess.check_output(
                ["tesseract", "stdin", "stdout", "--psm", "11", "quiet"], input=bitmap, timeout=10,
            ).lower()
            if any(word in text for word in words):
                return
            time.sleep(0.15)
        raise TimeoutError(f"screen missing {words}")

    def checkpoint(self):
        self.sock.settimeout(120)
        output = self.command("human-monitor-command", **{"command-line": "savevm desktop"})
        if output.strip():
            raise RuntimeError(output)
        self.sock.settimeout(10)

    def login(self, live, password, encrypted, gnome=False):
        deadline = time.monotonic() + 210
        # A key during the ten-second GRUB countdown cancels automatic boot.
        # Leave firmware and the unmodified default boot entry undisturbed.
        if gnome and not live:
            self.wait_screen([b"listed"])
            # The user list is drawn before GDM finishes taking keyboard focus.
            time.sleep(2)
            self.key("ret")
            time.sleep(3)
            self.enter(password)
            self.wait_screen([b"search"])
            print("GNOME desktop ready", flush=True)
        else:
            time.sleep(25 if live else 10)
        deadline = time.monotonic() + 210
        unlocked = live or not encrypted
        while time.monotonic() < deadline:
            self.check()
            time.sleep(0.15 if gnome else 4)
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
        time.sleep(0.3 if gnome else 3)
        self.enter("sudo bash /dev/vdb")
        if not live:
            time.sleep(2)
            self.enter(password)


# Fixed geometry lets a memory snapshot read a different payload on each run.
FIXTURE_SIZE = 8 * 1024**3
HEADER_OFFSET = 1024**2
BLOCK = 4096


def write_update(disk, system, inventory, challenge):
    closure = subprocess.check_output(["nix-store", "-qR", system], text=True).splitlines()
    missing = sorted(set(closure) - set(inventory))
    disk.seek(HEADER_OFFSET + BLOCK)
    if missing:
        subprocess.run(["nix-store", "--export", *missing], stdout=disk, check=True)
    if disk.tell() > FIXTURE_SIZE:
        raise RuntimeError("update exceeds fixture capacity; run just vm-install")
    size = disk.tell() - HEADER_OFFSET - BLOCK
    print(f"Transferring {len(missing)} paths ({size / 1024**2:.1f} MiB) for {system}", flush=True)
    blocks = (size + BLOCK - 1) // BLOCK
    disk.seek(HEADER_OFFSET)
    disk.write(f"{challenge} {system} {blocks}\n".encode())


def boot(directory, phase, iso, encrypted, target_id, password, *, gnome=False, snapshot=None, update=None, memory_mb=None):
    start = time.monotonic()
    live = phase == "install"
    print(f"Starting {phase}, encrypted={encrypted}", flush=True)
    script = f"phase={phase}\nencrypted={json.dumps(encrypted)}\ntarget_id={target_id}\n"
    if gnome:
        script += "gnome=true\n"
    if live:
        script += f"password={password}\n"
    challenge = ("x" if update else "") + secrets.token_hex(6)
    if snapshot:
        script += "inventory=true\n"
    with (directory / "fixture").open("wb") as disk:
        disk.write((script + GUEST + "\n").encode())
        if update:
            write_update(disk, *update, challenge)
        disk.truncate(FIXTURE_SIZE if snapshot else HEADER_OFFSET)
    serial = directory / "serial"
    serial.write_text("")
    fmt = "qcow2" if gnome else "raw"
    if memory_mb is None:
        memory_mb = (("8192" if live else "4096") if gnome
                     else ("6144" if os.environ.get("GITHUB_ACTIONS") else "4096"))
    args = [
        QEMU, "-machine", "q35,accel=kvm", "-cpu", "host", "-smp", VCPUS,
        "-m", str(memory_mb),
        "-display", "none", "-no-reboot", "-nic", "user,model=virtio-net-pci",
        "-qmp", "unix:control,server=on,wait=off", "-serial", "file:serial",
        "-drive", f"if=pflash,format=raw,readonly=on,file={FIRMWARE}/edk2-x86_64-code.fd",
        "-drive", f"if=pflash,format={fmt},file=vars.fd",
        "-drive", f"if=none,id=target,format={fmt},file=target",
        "-device", f"virtio-blk-pci,drive=target,serial={target_id}",
        "-drive", "if=none,id=fixture,format=raw,readonly=on,file=fixture",
        "-device", "virtio-blk-pci,drive=fixture,serial=strata-fixture",
    ]
    if live:
        (directory / "origin.iso").symlink_to(iso)
        args += ["-cdrom", "origin.iso", "-boot", "order=d"]
    if snapshot == "restore":
        args += ["-loadvm", "desktop"]
    with subprocess.Popen(args, cwd=directory) as proc:
        try:
            console = Console(proc, directory)
            if snapshot != "restore":
                console.login(live, password, encrypted, gnome)
                marker = "STRATA READY" if gnome and phase == "second" else f"STRATA START {phase}"
                deadline = time.monotonic() + 45
                while marker not in serial.read_text(errors="replace"):
                    console.check()
                    if time.monotonic() > deadline:
                        raise TimeoutError("guest script did not reach " + marker)
                    time.sleep(0.2)
            if snapshot == "save":
                paths = ["/nix/store/" + line[6:] for line in serial.read_text(errors="replace").splitlines()
                         if line.startswith("STORE ")]
                if not paths:
                    raise RuntimeError("guest did not report its installed closure")
                (directory / "inventory").write_text(json.dumps(paths))
                console.checkpoint()
            if gnome and phase == "second":
                console.enter(challenge)
            deadline = time.monotonic() + (2100 if live else 180)
            while proc.poll() is None:
                status = serial.read_text(errors="replace")
                if "STRATA FAILED" in status:
                    raise RuntimeError(f"{phase} guest checks failed")
                if time.monotonic() > deadline:
                    raise TimeoutError(f"{phase} exceeded time budget")
                time.sleep(0.2)
        finally:
            if proc.poll() is None:
                proc.kill()
            report = serial.read_text(errors="replace").replace(password, "[redacted]")
            print("\n".join(line for line in report.splitlines()
                            if not line.startswith("STORE "))[-3500:], flush=True)
        if proc.returncode or f"STRATA PASS {phase}" not in report:
            raise RuntimeError(f"{phase} failed")
        if gnome and phase == "second" and f"STRATA RESPONSE {challenge}" not in report:
            raise RuntimeError("no fresh response from guest")
        if update and f"STRATA ACTIVE {update[0]}" not in report.splitlines():
            raise RuntimeError("guest did not activate requested system")
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    allocated = (directory / "target").stat().st_blocks * 512 / 1024**3
    print(f"{phase} finished in {time.monotonic() - start:.1f}s; "
          f"peak child RSS so far {usage.ru_maxrss / 1024:.0f} MiB; "
          f"disk allocated {allocated:.2f} GiB", flush=True)


def copy_disks(source, destination):
    # Reflinks on Btrfs/XFS, sparse copies elsewhere. Never boot the baseline.
    subprocess.run(["cp", "--reflink=auto", "--sparse=always", source / "target",
                    source / "vars.fd", destination], check=True)


def flake_source():
    # Fingerprint the tracked tree (including flake.lock), without re-evaluating
    # the entire ISO derivation every time we replay a checkpoint.
    return json.loads(subprocess.check_output([
        "nix", "flake", "metadata", "--offline", "--no-update-lock-file", "--json", ".",
    ]))["path"]


def checkpoint_key():
    # The test payload changes independently of the checkpoint protocol.
    identity = [str(QEMU), GUEST, str(FIXTURE_SIZE), str(HEADER_OFFSET),
                Path("/proc/sys/kernel/random/boot_id").read_text()]
    return hashlib.sha256(json.dumps(identity).encode()).hexdigest()


def publish_warm(directory, cache):
    warm = directory / "new-warm"
    warm.mkdir()
    for name in ("target", "vars.fd", "inventory"):
        (directory / name).rename(warm / name)
    (warm / "key").write_text(checkpoint_key())
    if (cache / "warm").exists():
        (cache / "warm").rename(directory / "old-warm")
    warm.rename(cache / "warm")


def current_system(root, source):
    link = root / "system"
    record = root / "built"
    if link.exists() and record.exists():
        try:
            cached = json.loads(record.read_text())
        except json.JSONDecodeError:
            cached = None
        if cached == {"source": source, "system": str(link.resolve())}:
            return link.resolve()
    subprocess.run([
        "nix", "build", "--no-update-lock-file", "--cores", BUILD_CORES, "--max-jobs", "2",
        "--out-link", link,
        ".#nixosConfigurations.strata-origin-gnome.config.system.build.toplevel",
    ], check=True)
    if flake_source() != source:
        raise RuntimeError("source changed during build; retry vm-resume")
    system = link.resolve(strict=True)
    record.write_text(json.dumps({"source": source, "system": str(system)}))
    return system


def resume(directory, cache, saved, source):
    system = current_system(cache.parent, source)
    warm = cache / "warm"
    key = warm / "key"
    if not key.exists() or key.read_text() != checkpoint_key():
        print("Refreshing guest checkpoint from installed disk", flush=True)
        copy_disks(cache / "cold", directory)
        boot(directory, "second", None, False, saved["id"], saved["password"],
             gnome=True, snapshot="save")
        publish_warm(directory, cache)
    copy_disks(warm, directory)
    inventory = json.loads((warm / "inventory").read_text())
    boot(directory, "second", None, False, saved["id"], saved["password"],
         gnome=True, snapshot="restore", update=(system, inventory))
    if flake_source() != source:
        raise RuntimeError("source changed during test; retry vm-resume")


def gnome_test(directory, mode):
    root = directory.parent / "vm-gnome"
    root.mkdir(mode=0o700, exist_ok=True)
    if root.is_symlink() or root.stat().st_uid != os.getuid() or root.stat().st_mode & 0o077:
        raise PermissionError("expected private VM cache")
    with (root / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        source = flake_source()
        identity = [source, str(QEMU), os.uname().release, GUEST, Path(__file__).read_text(),
                    Path("/proc/sys/kernel/random/boot_id").read_text()]
        key = hashlib.sha256(json.dumps(identity).encode()).hexdigest()
        cache = root / "baseline"
        if mode != "install":
            if not (cache / "metadata").exists():
                raise RuntimeError("no baseline; run just vm-install")
            saved = json.loads((cache / "metadata").read_text())
            if mode == "resume":
                return resume(directory, cache, saved, source)
            if saved["key"] != key:
                raise RuntimeError("baseline changed; run just vm-install")
            copy_disks(cache / "cold", directory)
            boot(directory, "second", None, False, saved["id"], saved["password"], gnome=True)
            return

        output = subprocess.check_output([
            "nix", "build", "--no-update-lock-file", "--cores", BUILD_CORES, "--max-jobs", "2",
            "--no-link", "--print-out-paths", ".#origin-iso",
        ], text=True).strip()
        iso, = (Path(output) / "iso").glob("*.iso")
        if not iso.is_file() or flake_source() != source:
            raise RuntimeError("missing ISO or source changed during build")
        target_id = "strata-" + secrets.token_hex(6)
        password = secrets.token_hex(12)
        subprocess.run(["qemu-img", "create", "-f", "qcow2", directory / "target", "40G"], check=True)
        subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "qcow2",
                        FIRMWARE / "edk2-i386-vars.fd", directory / "vars.fd"], check=True)
        for phase in ("install", "first", "second"):
            boot(directory, phase, iso, False, target_id, password, gnome=True,
                 snapshot="save" if phase == "second" else None)
            if phase == "first":
                cold = directory / "cold"
                cold.mkdir()
                copy_disks(directory, cold)
        if flake_source() != source:
            raise RuntimeError("source changed during installation; skipping cache update")
        ready = directory / "ready"
        ready.mkdir()
        cold.rename(ready / "cold")
        publish_warm(directory, ready)
        (ready / "metadata").write_text(json.dumps(dict(key=key, id=target_id, password=password)))
        if cache.exists():
            cache.rename(directory / "previous")
        ready.rename(cache)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path, nargs="?")
    parser.add_argument("mode", choices=["plain", "luks"], nargs="?")
    parser.add_argument("--gnome", choices=["install", "smoke", "resume"])
    parser.add_argument("--lite", action="store_true",
                        help="build and install from origin-iso-lite in the documented 6 GiB VM")
    args = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run unprivileged")
    if args.gnome:
        if args.iso or args.mode or args.lite:
            parser.error("--gnome uses the current Origin flake and a plain disk")
    elif args.lite:
        if args.iso or args.mode:
            parser.error("--lite builds and uses the current origin-iso-lite")
    else:
        if not args.iso or not args.mode:
            parser.error("provide an ISO and disk mode, --gnome, or --lite")
        iso = args.iso.resolve(strict=True)
        if not iso.is_file() or iso.suffix != ".iso":
            parser.error("expected a regular ISO file")
    Path("artifacts").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir="artifacts") as work:
        directory = Path(work).resolve()
        if args.gnome:
            gnome_test(directory, args.gnome)
            raise SystemExit(0)
        if args.lite:
            output = subprocess.check_output([
                "nix", "build", "--no-update-lock-file", "--cores", BUILD_CORES, "--max-jobs", "2",
                "--no-link", "--print-out-paths", ".#origin-iso-lite",
            ], text=True).strip()
            iso, = (Path(output) / "iso").glob("*.iso")
            if not iso.is_file():
                raise RuntimeError("missing Lite ISO after build")
        shutil.copyfile(FIRMWARE / "edk2-i386-vars.fd", directory / "vars.fd")
        with (directory / "target").open("xb") as disk:
            disk.truncate(40 * 1024**3)
        target_id = "strata-" + secrets.token_hex(6)
        password = secrets.token_hex(12)
        for phase in ("install", "first", "second"):
            boot(directory, phase, iso, args.mode == "luks" if not args.lite else False,
                 target_id, password, memory_mb=6144 if args.lite else None)
