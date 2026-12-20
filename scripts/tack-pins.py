"""Review and build a candidate MangoHud pin before replacing the local pair."""
import argparse
import ctypes
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import stat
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


def validation_pair(pair, label="pin pair"):
    if not isinstance(pair, list) or len(pair) != len(FILES):
        raise ValueError(f"{label} must contain exactly {len(FILES)} file contents")
    if not all(isinstance(item, str) for item in pair):
        raise ValueError(f"{label} contents must be strings")
    return pair


def revision(pair):
    validation_pair(pair)
    try:
        specs = tomllib.loads(pair[0])["inputs"]
        pins = json.loads(pair[1])
    except (KeyError, TypeError, tomllib.TOMLDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"Invalid pin file contents: {error}") from error
    if not isinstance(specs, dict) or not isinstance(pins, dict):
        raise ValueError("Pin declarations must be JSON/TOML objects")
    if set(specs) != {"mangohud"} or set(pins) != set(specs):
        raise ValueError("Only the reviewed MangoHud recipe is supported")
    pin, spec = pins["mangohud"], specs["mangohud"]
    if not isinstance(pin, dict) or not isinstance(spec, dict):
        raise ValueError("Pin declarations must be objects")
    rev = pin.get("rev")
    url = "https://github.com/flightlessmango/MangoHud"
    if not (isinstance(rev, str) and re.fullmatch("[0-9a-f]{40}", rev)
            and pin.get("type") == "git"
            and pin.get("url") == url and spec.get("url") == f"git+{url}?rev={rev}"
            and spec.get("type") == "fetch" and pin.get("submodules") is True
            and spec.get("submodules") is True
            and isinstance(pin.get("narHash"), str)
            and pin["narHash"].startswith("sha256-")):
        raise ValueError("Invalid source or mismatched spec and lock")
    return rev


def validate_backup_payload(data):
    if not isinstance(data, list) or len(data) != 2:
        raise ValueError("Backup must contain exactly previous and attempted pairs")
    old, attempted = data
    validation_pair(old, "previous pair")
    validation_pair(attempted, "attempted pair")
    revision(old)
    revision(attempted)
    return old, attempted


def fsync_dir(path):
    fd = os.open(path, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def stage_text(directory, text):
    with tempfile.NamedTemporaryFile(dir=directory, delete=False, mode="w") as tmp:
        tmp.write(text)
        tmp.flush()
        os.fsync(tmp.fileno())
        return Path(tmp.name)


def replace(path, text):
    tmp = stage_text(path.parent, text)
    os.replace(tmp, path)
    fsync_dir(path.parent)


def conflict_path(path, suffix, nonce):
    candidate = path.with_name(f"{path.name}.conflict-{nonce}-{suffix}")
    counter = 0
    while candidate.exists() or candidate.is_symlink():
        counter += 1
        candidate = path.with_name(f"{path.name}.conflict-{nonce}-{counter}-{suffix}")
    return candidate


def preserve_conflict(path, content, suffix, nonce):
    destination = conflict_path(path, suffix, nonce)
    tmp = stage_text(path.parent, content)
    try:
        os.link(tmp, destination)
    finally:
        try:
            os.unlink(tmp)
        except FileNotFoundError:
            pass
    fsync_dir(path.parent)
    return destination


def exchange(path, staged):
    at_fdcwd, rename_exchange = -100, 2
    renameat2 = ctypes.CDLL(None, use_errno=True).renameat2
    renameat2.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int,
                          ctypes.c_char_p, ctypes.c_uint]
    if renameat2(at_fdcwd, os.fsencode(path), at_fdcwd, os.fsencode(staged), rename_exchange):
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error), path)


def publish(before, after):
    validation_pair(before, "current pair")
    validation_pair(after, "replacement pair")
    current = read(LIVE)
    if len(current) != len(FILES) or len(current) != len(before):
        raise ValueError("Local edits detected. Recovery stopped")
    if current != before:
        for name, old, new in zip(FILES, before, after, strict=True):
            path = LIVE / name
            if path.read_text() != old:
                preserve_conflict(path, new, "proposed", os.getpid())
        raise ValueError("Local edits detected. Recovery stopped")
    nonce = f"{os.getpid()}-{hashlib.sha256(json.dumps([before, after]).encode()).hexdigest()[:12]}"
    staged = []
    published = []
    try:
        for name, text in zip(FILES, after, strict=True):
            staged.append((name, stage_text(LIVE, text)))
        for (name, tmp), old, new in zip(staged, before, after, strict=True):
            path = LIVE / name
            if path.is_symlink():
                raise ValueError(f"Refusing symlinked pins: {name}")
            exchange(path, tmp)
            published.append((path, old, new, tmp))
            fsync_dir(LIVE)
            if tmp.is_symlink() or tmp.read_text() != old:
                preserve_conflict(path, new, "proposed", nonce)
                raise ValueError(
                    f"{name} changed during publication. Conflicting versions preserved for manual recovery"
                )
        if read(LIVE) != after:
            raise ValueError("Verification failed. Inspect preserved conflicts")
        for path, old, new, held_path in published:
            if held_path.exists() and held_path.read_text() != old:
                preserve_conflict(path, held_path.read_text(), "concurrent", nonce)
                preserve_conflict(path, new, "proposed", nonce)
                raise ValueError(
                    f"{path.name} was modified through an open descriptor during publication. Conflicting versions preserved for manual recovery"
                )
    except Exception:
        for path, old, new, held_path in reversed(published):
            if not path.is_symlink() and path.read_text() == new:
                exchange(path, held_path)
            if held_path.is_symlink() or held_path.read_text() not in (old, new):
                held_path.rename(conflict_path(path, "concurrent", nonce))
            fsync_dir(LIVE)
        for _, tmp in staged:
            tmp.unlink(missing_ok=True)
        raise
    for _, tmp in staged:
        tmp.unlink()
    fsync_dir(LIVE)


def recover():
    if BACKUP.is_symlink():
        raise ValueError("Refusing symlinked backup")
    try:
        backup_stat = os.lstat(BACKUP)
    except FileNotFoundError as error:
        raise ValueError("No backup available for recovery") from error
    if not stat.S_ISREG(backup_stat.st_mode):
        raise ValueError("Refusing non-regular backup")
    try:
        data = json.loads(BACKUP.read_text())
    except json.JSONDecodeError as error:
        raise ValueError(f"Malformed backup JSON: {error}") from error
    old, attempted = validate_backup_payload(data)
    current = read(LIVE)
    if (len(current) != len(FILES) or len(old) != len(FILES)
            or len(attempted) != len(FILES)):
        raise ValueError("Local edits detected. Recovery stopped")
    if len(current) != len(old) or len(old) != len(attempted):
        raise ValueError("Local edits detected. Recovery stopped")
    if any(c not in (a, b) for c, a, b in zip(current, old, attempted, strict=True)):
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
    except Exception as error:
        try:
            recover()
        except Exception as recovery:
            raise ValueError(
                f"{error}; automatic recovery stopped: {recovery}"
            ) from error
        raise
    print("Verified", revision(read(LIVE)))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        raise SystemExit(f"Pin operation stopped: {error}") from error
