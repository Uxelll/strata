"""Review and build a candidate MangoHud pin before replacing the local pair."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
LIVE = ROOT / ".tack"
FILES = ("pins.toml", "pins.lock.json")
BACKUP = LIVE / "previous.bak"


def read(directory):
    if directory.is_symlink() or any((directory / f).is_symlink() for f in FILES):
        raise ValueError("Refusing symlinked pins")
    return [(directory / name).read_text() for name in FILES]


def revision(pair):
    specs = tomllib.loads(pair[0])["inputs"]
    pins = json.loads(pair[1])
    if set(specs) != {"mangohud"} or set(pins) != set(specs):
        raise ValueError("Only the reviewed MangoHud recipe is supported")
    pin, spec = pins["mangohud"], specs["mangohud"]
    rev = pin["rev"]
    url = "https://github.com/flightlessmango/MangoHud"
    if not (re.fullmatch("[0-9a-f]{40}", rev) and pin["type"] == "git"
            and pin["url"] == url and spec["url"] == f"git+{url}?rev={rev}"
            and spec["type"] == "fetch" and pin["submodules"] is True
            and spec["submodules"] is True and pin["narHash"].startswith("sha256-")):
        raise ValueError("Invalid source or mismatched spec and lock")
    return rev


def replace(path, text):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False, mode="w") as tmp:
        tmp.write(text)
        tmp.flush()
        os.fsync(tmp.fileno())
    os.replace(tmp.name, path)


def publish(before, after):
    for name, old, new in zip(FILES, before, after):
        path = LIVE / name
        if path.is_symlink() or path.read_text() != old:
            raise ValueError(f"{name} changed. Inspect before recovery")
        replace(path, new)
    if read(LIVE) != after:
        raise ValueError("Verification failed. Inspect previous.bak")


def recover():
    if BACKUP.is_symlink():
        raise ValueError("Refusing symlinked backup")
    old, attempted = json.loads(BACKUP.read_text())
    current = read(LIVE)
    revision(old)
    if any(c not in (a, b) for c, a, b in zip(current, old, attempted)):
        raise ValueError("Local edits detected. Recovery stopped")
    publish(current, old)
    print("Restored", revision(old))


def build(pair):
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp) / ".tack"
        stage.mkdir()
        for name, content in zip(FILES, pair):
            (stage / name).write_text(content)
        expr = """
          let
            flake = builtins.getFlake ("git+file:" + toString ./.);
            pkgs = flake.inputs.nixpkgs.legacyPackages.${builtins.currentSystem};
            pins = import ./nix/tack-pins.nix {
              inherit (pkgs) lib;
              root = builtins.toPath (builtins.getEnv "STRATA_PIN_STAGE");
            };
          in (pkgs.extend pins.overlay).mangohud
        """
        subprocess.run(["nix", "build", "--no-link", "--impure", "--expr", expr],
                       cwd=ROOT, env=dict(os.environ, STRATA_PIN_STAGE=tmp),
                       check=True, timeout=1800)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["preview", "test", "apply", "recover"])
    parser.add_argument("candidate", type=Path, nargs="?")
    parser.add_argument("--reviewed")
    args = parser.parse_args()
    fd = os.open(LIVE, os.O_DIRECTORY | os.O_NOFOLLOW)
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    if args.action == "recover":
        return recover()
    if not args.candidate:
        parser.error("Provide the candidate .tack directory")
    old, new = read(LIVE), read(args.candidate)
    token = hashlib.sha256(json.dumps([old, new]).encode()).hexdigest()
    print("MangoHud", revision(old), "→", revision(new), flush=True)
    print("Review token", token, flush=True)
    if args.action == "preview":
        return
    if args.action == "apply" and args.reviewed != token:
        parser.error("Preview again and pass --reviewed with the displayed token")
    build(new)
    if args.action == "test" or old == new:
        return
    if read(LIVE) != old or read(args.candidate) != new:
        raise ValueError("Pins changed during build. Preview again")
    replace(BACKUP, json.dumps([old, new]))
    try:
        publish(old, new)
    except Exception:
        recover()
        raise
    print("Verified", revision(read(LIVE)))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        raise SystemExit(f"Pin operation stopped: {error}") from error
