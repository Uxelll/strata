"""Regression test: swapping a virtual disk during preflight must abort before Disko."""
import argparse
import hashlib
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

loader = importlib.util.spec_from_file_location("install_vm", Path(__file__).with_name("install-vm.py"))
vm = importlib.util.module_from_spec(loader)
loader.loader.exec_module(vm)

MARKER = b"STRATA-REPLACEMENT-UNCHANGED"
MARKER_OFFSETS = (4096, 2 * 1024 * 1024)

GUEST = r'''#!/usr/bin/env bash
set -euo pipefail
exec >/dev/ttyS0 2>&1
trap 'echo "STRATA FAILED replace at line $LINENO"; systemctl poweroff' ERR
echo "STRATA START replace"
test -d /sys/firmware/efi
test -b /dev/vda
test "$(cat /sys/block/vda/serial)" = chosen
old_dev="$(cat /sys/block/vda/dev)"
old_seq="$(cat /sys/block/vda/diskseq)"
install -m 600 /dev/null /run/plan.json
major=${old_dev%:*}
minor=${old_dev#*:}
test "$minor" = 0
jq --argjson major "$major" --argjson seq "$old_seq" \
  --argjson sectors "$(cat /sys/block/vda/size)" \
  '.storage.disk="/dev/vda" | .storage.encryption=false | .password="replacement-test" |
   .diskIdentity={path:"/dev/vda",major:$major,minor:0,rdev:($major*256),
                  diskseq:$seq,serial:"chosen",sizeBytes:($sectors*512)}' \
  /etc/strata/flake/manifest.origin.json > /run/plan.json
strata-priv-helper exec-install --target-root /mnt --flake-dir /etc/strata/flake \
  </run/plan.json >/run/install-result 2>&1 &
pid=$!
for _ in $(seq 1 600); do
  if grep -q 'Phase 1/5: Preflight' /run/install-result 2>/dev/null; then
    break
  fi
  kill -0 "$pid"
  sleep 0.05
done
grep -q 'Phase 1/5: Preflight' /run/install-result
kill -STOP "$pid"
echo "SWAP READY $old_dev $old_seq" >/dev/ttyS0
for _ in $(seq 1 600); do
  if [ "$(cat /sys/block/vda/serial 2>/dev/null || true)" = other ]; then
    break
  fi
  sleep 0.05
done
test "$(cat /sys/block/vda/serial)" = other
new_dev="$(cat /sys/block/vda/dev)"
new_seq="$(cat /sys/block/vda/diskseq)"
test "$new_dev" = "$old_dev"
test "$new_seq" != "$old_seq"
echo "SWAP DONE dev=$new_dev seq=$old_seq->$new_seq" >/dev/ttyS0
kill -CONT "$pid"
status=0
wait "$pid" || status=$?
echo "HELPER STATUS $status"
test "$status" != 0
if ! grep -q 'identity changed since confirmation' /run/install-result; then
  tail -c 4000 /run/install-result >/dev/ttyS0
  false
fi
grep -q 'Disk unchanged' /run/install-result
if grep -q 'Phase 2/5: Disko Partitioning' /run/install-result; then
  echo "Disko script was invoked"
  false
fi
if strata-priv-helper exec-install --target-root /mnt --flake-dir /etc/strata/flake \
    </run/plan.json >/run/stale-result 2>&1; then
  false
fi
grep -q 'identity changed since confirmation' /run/stale-result
if grep -q 'Phase 1/5: Preflight' /run/stale-result; then
  false
fi
echo "STRATA PASS replace"
sync
systemctl poweroff
exit 0
'''


def image_hash(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def make_image(path, size, marker=False):
    with open(path, "wb") as f:
        if marker:
            for offset in MARKER_OFFSETS:
                f.seek(offset)
                f.write(MARKER)
        f.truncate(size)


def assert_replacement_unchanged(path, digest):
    with open(path, "rb") as f:
        for offset in MARKER_OFFSETS:
            f.seek(offset)
            if f.read(len(MARKER)) != MARKER:
                raise AssertionError(f"replacement marker at offset {offset} was modified")
    if image_hash(path) != digest:
        raise AssertionError("replacement disk contents changed")


def build_lite_iso():
    output = subprocess.check_output([
        "nix", "build", "--no-update-lock-file",
        "--cores", vm.BUILD_CORES, "--max-jobs", "2",
        "--no-link", "--print-out-paths", ".#origin-iso-lite",
    ], text=True).strip()
    iso, = (Path(output) / "iso").glob("*.iso")
    if not iso.is_file():
        raise RuntimeError("missing Lite ISO after build")
    return iso


def run(iso):
    Path("artifacts").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir="artifacts") as work:
        directory = Path(work).resolve()
        target = directory / "target"
        replacement = directory / "replacement"
        fixture = directory / "fixture"
        make_image(target, 4 * 1024**3)
        make_image(replacement, 4 * 1024**3, marker=True)
        replacement_digest = image_hash(replacement)
        fixture.write_text(GUEST + "\n")
        with fixture.open("ab") as f:
            f.truncate(1024 * 1024)
        shutil.copyfile(vm.FIRMWARE / "edk2-i386-vars.fd", directory / "vars.fd")
        (directory / "serial").write_text("")
        (directory / "origin.iso").symlink_to(iso)
        args = [
            vm.QEMU, "-machine", "q35,accel=kvm", "-cpu", "host", "-smp", vm.VCPUS,
            "-m", "6144", "-display", "none", "-no-reboot",
            "-nic", "user,model=virtio-net-pci",
            "-qmp", "unix:control,server=on,wait=off", "-serial", "file:serial",
            "-drive", f"if=pflash,format=raw,readonly=on,file={vm.FIRMWARE}/edk2-x86_64-code.fd",
            "-drive", "if=pflash,format=raw,file=vars.fd",
            "-device", "pcie-root-port,id=rp-target,bus=pcie.0,slot=1,chassis=1",
            "-device", "pcie-root-port,id=rp-fixture,bus=pcie.0,slot=2,chassis=2",
            "-drive", "if=none,id=target,format=raw,file=target",
            "-drive", "if=none,id=replacement,format=raw,file=replacement",
            "-device", "virtio-blk-pci,drive=target,id=virtio-target,bus=rp-target,serial=chosen",
            "-drive", "if=none,id=fixture,format=raw,readonly=on,file=fixture",
            "-device", "virtio-blk-pci,drive=fixture,id=virtio-fixture,bus=rp-fixture,serial=strata-fixture",
            "-cdrom", "origin.iso", "-boot", "order=d",
        ]
        with subprocess.Popen(args, cwd=directory) as proc:
            try:
                console = vm.Console(proc, directory)
                console.login(True, "", False)
                deadline = time.monotonic() + 180
                serial_text = ""
                while "SWAP READY" not in serial_text:
                    if proc.poll() is not None:
                        raise RuntimeError("guest exited before requesting disk swap")
                    if time.monotonic() > deadline:
                        raise TimeoutError(f"guest did not request disk swap: {serial_text[-1000:]}")
                    serial_text = (directory / "serial").read_text(errors="replace")
                    time.sleep(0.05)
                console.command("device_del", id="virtio-target")
                time.sleep(1.0)
                console.command(
                    "device_add",
                    driver="virtio-blk-pci",
                    drive="replacement",
                    id="virtio-replacement",
                    bus="rp-target",
                    serial="other",
                )
                deadline = time.monotonic() + 180
                while proc.poll() is None:
                    if time.monotonic() > deadline:
                        raise TimeoutError("guest did not finish disk replacement check")
                    time.sleep(0.1)
            finally:
                if proc.poll() is None:
                    proc.kill()
                report = (directory / "serial").read_text(errors="replace")
                print(report[-3000:], flush=True)
        assert_replacement_unchanged(replacement, replacement_digest)
        if proc.returncode != 0 or "STRATA PASS replace" not in report:
            raise RuntimeError("disk replacement regression failed")
        if "SWAP DONE" not in report:
            raise RuntimeError("replacement did not reuse the original device number")
        print("PASS: replacement disk with reused device number aborted before Disko and stayed unchanged")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path, nargs="?")
    args = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run unprivileged")
    iso = args.iso.resolve(strict=True) if args.iso else build_lite_iso()
    if not iso.is_file() or iso.suffix != ".iso":
        parser.error("expected a regular ISO file")
    run(iso)
