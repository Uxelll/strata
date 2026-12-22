"""Review and build upstream package pins before replacing the local pair."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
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
SOURCES = json.loads((ROOT / "nix/tack-sources.json").read_text())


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


def validated_pins(pair):
    validation_pair(pair)
    try:
        declaration = tomllib.loads(pair[0])
        specs = declaration["inputs"]
        pins = json.loads(pair[1])
    except (KeyError, TypeError, tomllib.TOMLDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"Invalid pin file contents: {error}") from error
    if not isinstance(specs, dict) or not isinstance(pins, dict):
        raise ValueError("Pin declarations must be JSON/TOML objects")
    if "$declared" in pins:
        urls = {name: spec.get("url") for name, spec in specs.items() if isinstance(spec, dict)}
        if pins.pop("$declared") != urls:
            raise ValueError("Tack declared URLs must match pins.toml")
    if set(declaration) != {"inputs"} or specs.keys() != SOURCES.keys() or pins.keys() != specs.keys():
        raise ValueError("Tack specs and lock must match the reviewed sources")
    for name, source in SOURCES.items():
        pin, spec = pins[name], specs[name]
        if not isinstance(pin, dict) or not isinstance(spec, dict):
            raise ValueError("Pin declarations must be objects")
        rev = pin.get("rev")
        modified = pin.get("lastModified", 0)
        if not (spec.keys() <= {"type", "url", "submodules"}
                and pin.keys() <= {"type", "url", "rev", "ref", "narHash", "lastModified", "submodules"}
                and isinstance(rev, str) and re.fullmatch("[0-9a-f]{40}", rev)
                and pin.get("type") == "git" and pin.get("url") == source["url"]
                and spec.get("url") == f"git+{source['url']}?rev={rev}"
                and spec.get("type") == "fetch"
                and all(entry.get("submodules", False) is source["submodules"] for entry in (spec, pin))
                and pin.get("ref", "HEAD") == "HEAD"
                and type(modified) is int and 0 <= modified < 2**63
                and isinstance(pin.get("narHash"), str)
                and re.fullmatch(r"sha256-[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=", pin["narHash"])):
            raise ValueError(f"Invalid source or mismatched spec and lock for '{name}'")
    return pins


def version_for(name, pin):
    rev = pin["rev"]
    return SOURCES[name]["versions"].get(rev, f"unstable-{rev[:7]}")


def describe(name, pin):
    return (f"{version_for(name, pin)} {pin['rev']} {pin['narHash']} ref={pin.get('ref', '-')}"
            f" submodules={pin.get('submodules', '-')} lastModified={pin.get('lastModified', '-')}")


def parse_release_tag(name, ref):
    escaped = re.escape(name)
    match = re.fullmatch(
        rf"refs/tags/(v?|{escaped}-v?|release-v?)([0-9]+(?:\.[0-9]+){{1,3}})",
        ref,
    )
    if not match:
        return None
    prefix, version = match.groups()
    return prefix, prefix + version, tuple(map(int, version.split(".")))


def release_info(name, pinned):
    result = subprocess.run(
        ["git", "ls-remote", "--tags", SOURCES[name]["url"]],
        env=dict(os.environ, GIT_TERMINAL_PROMPT="0"),
        capture_output=True, text=True, timeout=30, check=True,
    )
    refs = {ref: rev for rev, ref in (line.split("\t") for line in result.stdout.splitlines() if "\t" in line)}
    releases = {}
    for ref, rev in refs.items():
        parsed = parse_release_tag(name, ref)
        if parsed:
            prefix, label, version_tuple = parsed
            commit = refs.get(ref + "^{}", rev)
            if not re.fullmatch("[0-9a-f]{40}", commit):
                raise ValueError(f"{name}: invalid tag revision")
            releases[label] = (prefix, version_tuple, commit)
    current = [tag for tag, (_, _, rev) in releases.items() if rev == pinned]
    if not current:
        if releases:
            latest_any = max(releases, key=lambda t: releases[t][1])
            return {
                "state": "untagged",
                "latest_tag": latest_any,
                "message": f"no numeric release tag for the pinned revision (latest {latest_any})",
            }
        return {
            "state": "untagged",
            "message": "no numeric release tag for the pinned revision",
        }
    tag = max(current, key=lambda t: releases[t][1])
    tag_prefix = releases[tag][0]
    matching = [t for t in releases if releases[t][0] == tag_prefix]
    latest = max(matching, key=lambda t: releases[t][1])
    if releases[latest][1] > releases[tag][1]:
        return {
            "state": "update",
            "current_tag": tag,
            "latest_tag": latest,
            "message": f"{tag} → {latest}",
            "rev": releases[latest][2],
        }
    return {
        "state": "current",
        "current_tag": tag,
        "latest_tag": latest,
        "message": f"{tag} (no newer matching tag)",
    }


def format_subprocess_error(error):
    if isinstance(error, subprocess.CalledProcessError):
        lines = [line.strip() for line in (error.stderr or "").splitlines() if line.strip()]
        if lines:
            return lines[-1][:160]
    return str(error)


def check_batch(targets):
    def one(item):
        name, current_rev = item
        try:
            return name, release_info(name, current_rev)
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            return name, {"state": "error", "message": f"Check failed: {format_subprocess_error(error)}"}

    if not targets:
        return {}
    workers = min(8, len(targets))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        return dict(pool.map(one, targets.items()))


def release_status(name, pin):
    info = release_info(name, pin["rev"])
    return (info["message"] + " " + info.get("rev", "")).rstrip()


def fetch_revision(name, rev):
    source = SOURCES[name]
    request = dict(type="git", url=source["url"], rev=rev, submodules=source["submodules"])
    expr = """
      let tree = builtins.fetchTree (builtins.fromJSON (builtins.getEnv "STRATA_TACK_SOURCE"));
      in { inherit (tree) rev narHash; }
    """
    result = subprocess.run(
        ["nix", "--extra-experimental-features", "nix-command flakes", "eval",
         "--impure", "--json", "--expr", expr],
        env=dict(os.environ, STRATA_TACK_SOURCE=json.dumps(request), GIT_TERMINAL_PROMPT="0"),
        capture_output=True, text=True, timeout=120, check=True,
    )
    tree = json.loads(result.stdout)
    if tree.get("rev") != rev or not re.fullmatch(
            r"sha256-[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=", tree.get("narHash", "")):
        raise ValueError("Unexpected source revision or hash")
    return tree


def read_snapshot(directory):
    pair = []
    with locked(directory) as root:
        for name in FILES:
            fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=root)
            with os.fdopen(fd, "rb") as stream:
                if not stat.S_ISREG(os.fstat(fd).st_mode):
                    raise ValueError("Invalid pin file")
                data = stream.read(1024 * 1024 + 1)
                if len(data) > 1024 * 1024:
                    raise ValueError("Pin file too large")
                pair.append(data.decode())
    return pair


def inspect_pins(directory, check, current=None, prepare=None, check_batch_snapshot=None, targets_json=None):
    pair = read_snapshot(directory)
    pins = validated_pins(pair)
    snapshot = hashlib.sha256(json.dumps(pair).encode()).hexdigest()
    if check_batch_snapshot is not None:
        if check_batch_snapshot != snapshot:
            raise ValueError("Reload the pin list")
        try:
            raw_targets = json.loads(targets_json or "{}")
        except json.JSONDecodeError as error:
            raise ValueError(f"Invalid batch targets: {error}") from error
        if not isinstance(raw_targets, dict) or not raw_targets:
            raise ValueError("Batch targets must be a non-empty JSON object")
        validated_targets = {}
        for name, rev in raw_targets.items():
            if name not in pins or not isinstance(rev, str) or not re.fullmatch("[0-9a-f]{40}", rev):
                raise ValueError(f"Invalid batch target '{name}'")
            validated_targets[name] = rev
        results = check_batch(validated_targets)
        if read_snapshot(directory) != pair:
            raise ValueError("Pins changed during check")
        return {"results": results}
    if not check:
        return {"snapshot": snapshot, "pins": [
            {"name": name, "version": version_for(name, pin), "url": pin["url"],
             "rev": pin["rev"], "narHash": pin["narHash"]}
            for name, pin in sorted(pins.items())
        ]}
    name, expected = check
    if expected != snapshot or name not in pins:
        raise ValueError("Reload the pin list")
    if current is None:
        status = release_status(name, pins[name])
    else:
        if not re.fullmatch("[0-9a-f]{40}", current):
            raise ValueError("Invalid current revision")
        status = release_info(name, current)
        if prepare is not None:
            if status.get("rev") != prepare:
                raise ValueError("Release changed. Check again")
            status = fetch_revision(name, prepare)
    if read_snapshot(directory) != pair:
        raise ValueError("Pins changed during check")
    return status


def validate_backup_payload(data):
    if not isinstance(data, list) or len(data) != 2:
        raise ValueError("Backup must contain exactly previous and attempted pairs")
    old, attempted = data
    validation_pair(old, "previous pair")
    validation_pair(attempted, "attempted pair")
    validated_pins(old)
    validated_pins(attempted)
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


def read_backup():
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
    return validate_backup_payload(data)


def rollback_pair(current, name):
    previous, attempted = read_backup()
    if current != attempted:
        raise ValueError("Current files differ from the last applied pair")
    old = validated_pins(previous)[name]
    lock = json.loads(current[1])
    if old == lock[name]:
        raise ValueError(f"{name} did not change in the last update")
    url = f"git+{old['url']}?rev={old['rev']}"
    current_url = f"git+{old['url']}?rev={lock[name]['rev']}"
    if current[0].count(current_url) != 1:
        raise ValueError(f"Cannot uniquely replace the URL for {name}")
    lock[name] = old
    if "$declared" in lock:
        lock["$declared"][name] = url
    return [current[0].replace(current_url, url), json.dumps(lock, indent=2) + "\n"]


def recover():
    old, attempted = read_backup()
    current = read(LIVE)
    if (len(current) != len(FILES) or len(old) != len(FILES)
            or len(attempted) != len(FILES)):
        raise ValueError("Local edits detected. Recovery stopped")
    if len(current) != len(old) or len(old) != len(attempted):
        raise ValueError("Local edits detected. Recovery stopped")
    if any(c not in (a, b) for c, a, b in zip(current, old, attempted, strict=True)):
        raise ValueError("Local edits detected. Recovery stopped")
    publish(current, old)
    validated_pins(read(LIVE))
    print("Restored previous pin files")


def build(pair, targets):
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp) / ".tack"
        stage.mkdir()
        for name, content in zip(FILES, pair, strict=True):
            (stage / name).write_text(content)
        expr = """
          let
            flake = builtins.getFlake ("git+file:" + toString ./.);
            pkgs = flake.inputs.nixpkgs.legacyPackages.${builtins.currentSystem};
            pins = import ./nix/tack-pins.nix {
              inherit (pkgs) lib;
              root = builtins.toPath (builtins.getEnv "STRATA_PIN_STAGE");
            };
            overlaid = pkgs.extend pins.overlay;
            targets = builtins.fromJSON (builtins.getEnv "STRATA_PIN_TARGETS");
          in map (name: assert builtins.hasAttr name pins.validatedPins; overlaid.${name}) targets
        """
        subprocess.run(["nix", "build", "--no-link", "--impure", "--expr", expr],
                       cwd=ROOT, env=dict(os.environ, STRATA_PIN_STAGE=tmp,
                                          STRATA_PIN_TARGETS=json.dumps(targets)),
                       check=True, timeout=1800)


@contextmanager
def locked(directory=None):
    fd = os.open(directory or LIVE, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield fd
    finally:
        os.close(fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    actions.add_parser("recover")
    list_cmd = actions.add_parser("list", help="List validated catalog pins")
    list_cmd.add_argument("--json", action="store_true", dest="as_json")
    look = actions.add_parser("look")
    look.add_argument("names", nargs="*", metavar="PIN")
    look.add_argument("--all", action="store_true", help="Check every reviewed pin in parallel")
    look.add_argument("--json", action="store_true", dest="as_json")
    inspect = actions.add_parser("inspect", help="Read validated pins for Control Center")
    inspect.add_argument("directory", type=Path)
    inspect.add_argument("--check", nargs=2, metavar=("PIN", "SNAPSHOT"))
    inspect.add_argument("--check-batch", metavar="SNAPSHOT")
    inspect.add_argument("--targets", metavar="JSON")
    inspect.add_argument("--current")
    inspect.add_argument("--prepare")
    for action in ("preview", "test", "apply"):
        command = actions.add_parser(action)
        command.add_argument("candidate", type=Path, nargs="?")
        command.add_argument("--rollback", metavar="PIN")
        if action == "apply":
            command.add_argument("--reviewed", required=True)
        else:
            command.add_argument("--all", action="store_true", help="Include unchanged packages")
    args = parser.parse_args()
    if args.action == "list":
        with locked():
            current = validated_pins(read(LIVE))
        entries = [
            {"name": name, "version": version_for(name, pin), "url": pin["url"], "rev": pin["rev"]}
            for name, pin in sorted(current.items())
        ]
        if args.as_json:
            print(json.dumps(entries, indent=2))
        else:
            for item in entries:
                print(f"{item['name']}\t{item['version']}\t{item['rev'][:10]}\t{item['url']}")
        return
    if args.action == "inspect":
        if args.check_batch is not None:
            if args.check or args.current is not None or args.prepare is not None or args.targets is None:
                parser.error("--check-batch requires --targets and cannot combine with --check")
        elif (args.current is not None and not args.check) or (args.prepare is not None and not args.current):
            parser.error("--prepare needs --current and --check")
        print(json.dumps(inspect_pins(
            args.directory, args.check, args.current, args.prepare,
            args.check_batch, args.targets,
        )))
        return
    if args.action == "look":
        if args.all:
            selected = sorted(SOURCES)
        elif args.names:
            if not set(args.names) <= SOURCES.keys():
                parser.error("Unknown pin name")
            selected = list(dict.fromkeys(args.names))
        else:
            parser.error("Provide one or more PIN names or --all")
        with locked():
            current = validated_pins(read(LIVE))
        if len(selected) == 1 and not args.all:
            only = selected[0]
            results = {only: release_info(only, current[only]["rev"])}
        else:
            results = check_batch({name: current[name]["rev"] for name in selected})
        if args.as_json:
            print(json.dumps(results, indent=2))
        else:
            for name in selected:
                info = results[name]
                line = (info["message"] + " " + info.get("rev", "")).rstrip()
                print(f"{name}: {line}")
        return
    with locked():
        run(args, parser)


def run(args, parser):
    if args.action == "recover":
        return recover()
    full = args.action != "apply" and args.all
    if args.rollback is not None:
        if args.candidate or args.rollback not in SOURCES:
            parser.error("Use --rollback with a known pin instead of a candidate directory")
    elif not args.candidate and not full:
        parser.error("Provide a candidate .tack directory or --rollback PIN")

    def candidate_pair(current):
        if args.rollback:
            return rollback_pair(current, args.rollback)
        return read(args.candidate or LIVE)

    old = read(LIVE)
    new = candidate_pair(old)
    token = hashlib.sha256(json.dumps([old, new]).encode()).hexdigest()
    current, candidate = validated_pins(old), validated_pins(new)
    changed = sorted(name for name in current if current[name] != candidate[name])
    targets = sorted(SOURCES) if full else changed
    print(f"{len(changed)} of {len(current)} pins changed")
    for name in targets:
        print(f"{name}: {SOURCES[name]['url']} (git)")
        print("  current:  ", describe(name, current[name]))
        print("  candidate:", describe(name, candidate[name]))
    print("Review token", token, flush=True)
    if args.action == "preview":
        return
    if args.action == "apply" and args.reviewed != token:
        parser.error("Preview again and pass --reviewed with the displayed token")
    if not targets:
        return
    build(new, targets)
    if args.action == "test":
        return
    if read(LIVE) != old or candidate_pair(old) != new:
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
    validated_pins(read(LIVE))
    print("Verified", ", ".join(changed))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        raise SystemExit(f"Pin operation stopped: {format_subprocess_error(error)}") from error
