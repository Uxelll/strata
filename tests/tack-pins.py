"""Exercise pin recovery without updating the repository or using the network."""
import importlib.util
import io
import json
import os
import subprocess
from pathlib import Path
import tempfile
import unittest
from unittest import mock

script = Path(__file__).resolve().parents[1] / "scripts/tack-pins.py"
spec = importlib.util.spec_from_file_location("pins", script)
pins = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pins)


class Recovery(unittest.TestCase):
    def setUp(self):
        self.base = pins.read(pins.LIVE)
        self.saved_live, self.saved_backup = pins.LIVE, pins.BACKUP
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        pins.LIVE = Path(self.tmp.name)
        pins.BACKUP = pins.LIVE / "previous.bak"
        for name, text in zip(pins.FILES, self.base, strict=True):
            (pins.LIVE / name).write_text(text)
        self.addCleanup(self.restore_paths)

    def restore_paths(self):
        pins.LIVE, pins.BACKUP = self.saved_live, self.saved_backup

    def candidate(self, rev):
        old = pins.validated_pins(self.base)["fd"]["rev"]
        return [text.replace(old, rev) for text in self.base]

    def cli(self, *args):
        output = io.StringIO()
        with mock.patch("sys.argv", [str(script), *map(str, args)]), \
                mock.patch("sys.stdout", output), mock.patch("sys.stderr", output):
            pins.main()
        return output.getvalue()

    def stage(self, pair):
        directory = pins.LIVE / "candidate"
        directory.mkdir(exist_ok=True)
        for name, text in zip(pins.FILES, pair, strict=True):
            (directory / name).write_text(text)
        return directory

    def test_multiple_sources_review_apply_and_restore(self):
        source = {"url": "https://example.invalid/sample", "submodules": True, "versions": {}}
        with mock.patch.dict(pins.SOURCES, sample=source), mock.patch.object(pins, "build") as build:
            spec, text = self.base
            lock = json.loads(text)
            rev = "b" * 40
            spec += f'\n[inputs.sample]\ntype="fetch"\nsubmodules=true\nurl="git+{source["url"]}?rev={rev}"\n'
            lock["$declared"]["sample"] = f"git+{source['url']}?rev={rev}"
            lock["sample"] = dict(type="git", url=source["url"], rev=rev,
                                  submodules=True, narHash=lock["fd"]["narHash"])
            old = [spec, json.dumps(lock)]
            pins.publish(self.base, old)
            new_hash = "sha256-" + "A" * 43 + "="
            lock["sample"]["narHash"] = new_hash
            new = [spec, json.dumps(lock)]
            directory = self.stage(new)
            preview = self.cli("preview", directory, "--all")
            build.assert_not_called()
            for value in ("fd:", source["url"], "unstable-bbbbbbb", rev, new_hash,
                          lock["fd"]["narHash"]):
                self.assertIn(value, preview)
            self.cli("test", directory)
            build.assert_called_once_with(new, ["sample"])
            self.assertEqual(pins.read(pins.LIVE), old)
            self.assertFalse(pins.BACKUP.exists())
            build.reset_mock()
            self.cli("apply", directory, "--reviewed", preview.split()[-1])
            build.assert_called_once_with(new, ["sample"])
            self.assertEqual(pins.read(pins.LIVE), new)
            self.assertEqual(json.loads(pins.BACKUP.read_text()), [old, new])
            self.cli("recover")
            self.assertEqual(pins.read(pins.LIVE), old)
            with self.assertRaises(ValueError):
                pins.validated_pins(self.base)

    def test_tack_declared_urls(self):
        spec, text = self.base
        lock = json.loads(text)
        urls = lock.pop("$declared")
        self.assertEqual(pins.validated_pins(self.base), lock)
        self.assertEqual(pins.validated_pins([spec, json.dumps(lock)]), lock)
        for invalid in [None, [], {}, dict(urls, extra=urls["fd"]),
                        dict(urls, fd=urls["btop"])]:
            with self.subTest(declared=invalid), self.assertRaises(ValueError):
                pins.validated_pins([spec, json.dumps({**lock, "$declared": invalid})])

    def test_single_package_update_preserves_other_sources(self):
        current = pins.validated_pins(self.base)
        rev = current["btop"]["rev"]
        new = [text.replace(rev, "c" * 40) for text in self.base]
        directory = self.stage(new)
        preview = self.cli("preview", directory)
        self.assertIn("btop:", preview)
        self.assertNotIn("fd:", preview)
        token = preview.split()[-1]
        with mock.patch.object(pins, "build") as build:
            self.cli("apply", directory, "--reviewed", token)
            build.assert_called_once_with(new, ["btop"])
        updated = pins.validated_pins(pins.read(pins.LIVE))
        self.assertEqual(updated, {**current, "btop": dict(current["btop"], rev="c" * 40)})
        self.cli("recover")
        self.assertEqual(pins.read(pins.LIVE), self.base)

    def test_unchanged_files_and_full_test(self):
        directory = self.stage([self.base[0] + "\n", self.base[1]])
        token = self.cli("preview", directory).split()[-1]
        with mock.patch.object(pins, "build") as build:
            self.cli("test", directory)
            self.cli("apply", directory, "--reviewed", token)
            build.assert_not_called()
            self.assertFalse(pins.BACKUP.exists())
            self.assertEqual(pins.read(pins.LIVE), self.base)
            self.cli("test", "--all")
            build.assert_called_once_with(self.base, sorted(pins.SOURCES))

    def test_rollback_one_of_two_changes(self):
        current = pins.validated_pins(self.base)
        new = [text.replace(current["btop"]["rev"], "c" * 40)
               for text in self.candidate("d" * 40)]
        directory = self.stage(new)
        with mock.patch.object(pins, "build") as build:
            token = self.cli("preview", directory).split()[-1]
            self.cli("apply", directory, "--reviewed", token)
            build.assert_called_once_with(new, ["btop", "fd"])
            build.reset_mock()
            with self.assertRaises(ValueError):
                self.cli("preview", "--rollback", "bat")
            rollback = ["--rollback", "btop"]
            token = self.cli("preview", *rollback).split()[-1]
            self.assertEqual(pins.read(pins.LIVE), new)
            with self.assertRaises(SystemExit):
                self.cli("apply", "--rollback", "fd", "--reviewed", token)
            build.assert_not_called()
            self.cli("apply", *rollback, "--reviewed", token)
            restored = pins.read(pins.LIVE)
            build.assert_called_once_with(restored, ["btop"])
            self.assertEqual(pins.validated_pins(restored),
                             pins.validated_pins(self.candidate("d" * 40)))
            self.assertEqual(json.loads(pins.BACKUP.read_text()), [new, restored])
            self.cli("recover")
            self.assertEqual(pins.read(pins.LIVE), new)
            with self.assertRaises(ValueError):
                self.cli("preview", *rollback)

    def test_inspect_validates_snapshot_before_and_after_lookup(self):
        directory = self.stage(self.base)
        with mock.patch.object(pins, "release_status", return_value="result") as lookup:
            catalog = json.loads(self.cli("inspect", directory))
            self.assertEqual([p["name"] for p in catalog["pins"]], sorted(pins.SOURCES))
            check = ["inspect", directory, "--check", "fd", catalog["snapshot"]]
            self.stage(self.candidate("a" * 40))
            with self.assertRaisesRegex(ValueError, "Reload"):
                self.cli(*check)
            lookup.assert_not_called()
            self.stage(self.base)
            self.assertEqual(json.loads(self.cli(*check)), "result")
            lookup.assert_called_once_with("fd", pins.validated_pins(self.base)["fd"])
            self.assertEqual(pins.read(directory), self.base)
            lookup.side_effect = lambda *_: self.stage(self.candidate("b" * 40))
            with self.assertRaisesRegex(ValueError, "changed during check"):
                self.cli(*check)

    def test_prepare_checks_selected_revision_and_rejects_moved_tags(self):
        directory = self.stage(self.base)
        snapshot = json.loads(self.cli("inspect", directory))["snapshot"]
        current, new = "a" * 40, "b" * 40
        args = ["inspect", directory, "--check", "fd", snapshot, "--current", current]
        tree = {"rev": new, "narHash": json.loads(self.base[1])["fd"]["narHash"]}
        tags = mock.Mock(stdout=f"{current}\trefs/tags/v1.0\n{new}\trefs/tags/v1.1\n")
        with mock.patch.object(subprocess, "run") as run:
            run.return_value = tags
            self.assertEqual(json.loads(self.cli(*args))["rev"], new)
            with self.assertRaisesRegex(ValueError, "Release changed"):
                self.cli(*args, "--prepare", "c" * 40)
            self.assertEqual(run.call_count, 2)
            run.side_effect = [tags, mock.Mock(stdout=json.dumps(tree))]
            self.assertEqual(json.loads(self.cli(*args, "--prepare", new)), tree)
            request = json.loads(run.call_args.kwargs["env"]["STRATA_TACK_SOURCE"])
            self.assertEqual(request["url"], pins.SOURCES["fd"]["url"])
            self.assertEqual(request["rev"], new)
            run.side_effect = [tags, mock.Mock(stdout=json.dumps(dict(tree, rev=current)))]
            with self.assertRaisesRegex(ValueError, "Unexpected source"):
                self.cli(*args, "--prepare", new)
        self.assertEqual(pins.read(directory), self.base)

    def test_inspect_rejects_unreviewed_sources_and_special_files(self):
        url = pins.SOURCES["fd"]["url"]
        directory = self.stage([text.replace(url, "https://example.invalid") for text in self.base])
        with mock.patch.object(subprocess, "run") as git:
            with self.assertRaisesRegex(ValueError, "Invalid source"):
                self.cli("inspect", directory, "--check", "fd", "invalid")
            git.assert_not_called()
        path = directory / pins.FILES[0]
        path.unlink()
        path.symlink_to(pins.LIVE / pins.FILES[0])
        with self.assertRaises(OSError):
            self.cli("inspect", directory)
        path.unlink()
        os.mkfifo(path)
        with self.assertRaisesRegex(ValueError, "Invalid pin file"):
            self.cli("inspect", directory)

    def test_look_uses_matching_numeric_tags_and_peels_commits(self):
        rev = pins.validated_pins(self.base)["btop"]["rev"]
        refs = [(rev, "v1.9.0"), ("a"*40, "v1.10.0"), ("b"*40, "v1.10.0^{}"),
                ("c"*40, "v2.0.0-rc1"), ("d"*40, "3.0.0")]
        with mock.patch.object(subprocess, "run") as git:
            with self.assertRaises(SystemExit):
                self.cli("look", "btop", "unknown")
            git.assert_not_called()
            git.return_value.stdout = "".join(f"{sha}\trefs/tags/{tag}\n" for sha, tag in refs)
            output = self.cli("look", "btop")
            self.assertIn("v1.9.0 → v1.10.0 " + "b"*40, output)
            self.assertEqual(git.call_args.args[0], ["git", "ls-remote", "--tags",
                                                     pins.SOURCES["btop"]["url"]])
            git.return_value.stdout = ""
            self.assertIn("no numeric release", self.cli("look", "btop"))
            git.side_effect = subprocess.TimeoutExpired("git", 30)
            with self.assertRaises(subprocess.TimeoutExpired):
                self.cli("look", "btop")
        self.assertEqual(pins.read(pins.LIVE), self.base)
        self.assertFalse(pins.BACKUP.exists())

    def test_release_tag_parsing_variants_and_untagged_latest(self):
        rev = pins.validated_pins(self.base)["btop"]["rev"]
        self.assertEqual(pins.parse_release_tag("btop", "refs/tags/v1.4.8"), ("v", "v1.4.8", (1, 4, 8)))
        self.assertEqual(pins.parse_release_tag("btop", "refs/tags/btop-1.4.8"), ("btop-", "btop-1.4.8", (1, 4, 8)))
        self.assertEqual(pins.parse_release_tag("btop", "refs/tags/btop-v2.0.1"), ("btop-v", "btop-v2.0.1", (2, 0, 1)))
        self.assertEqual(pins.parse_release_tag("btop", "refs/tags/release-3.1"), ("release-", "release-3.1", (3, 1)))
        self.assertIsNone(pins.parse_release_tag("btop", "refs/tags/v1.4.8-rc1"))
        self.assertIsNone(pins.parse_release_tag("btop", "refs/tags/other-1.4.8"))
        with mock.patch.object(subprocess, "run") as git:
            git.return_value.stdout = (
                f"{'a' * 40}\trefs/tags/btop-1.5.0\n"
                f"{'b' * 40}\trefs/tags/btop-1.5.0^{{}}\n"
                f"{'c' * 40}\trefs/tags/btop-2.0.0-beta1\n"
            )
            info = pins.release_info("btop", rev)
            self.assertEqual(info["state"], "untagged")
            self.assertEqual(info["latest_tag"], "btop-1.5.0")
            self.assertIn("latest btop-1.5.0", info["message"])
            self.assertNotIn("rev", info)

            git.return_value.stdout = (
                f"{rev}\trefs/tags/release-1.0.0\n"
                f"{'d' * 40}\trefs/tags/release-1.2.0\n"
            )
            update = pins.release_info("btop", rev)
            self.assertEqual(update["state"], "update")
            self.assertEqual(update["current_tag"], "release-1.0.0")
            self.assertEqual(update["latest_tag"], "release-1.2.0")
            self.assertEqual(update["rev"], "d" * 40)

    def test_inspect_check_batch_isolation_and_guards(self):
        directory = self.stage(self.base)
        catalog = json.loads(self.cli("inspect", directory))
        snapshot = catalog["snapshot"]
        current = pins.validated_pins(self.base)
        targets = {"fd": current["fd"]["rev"], "btop": current["btop"]["rev"]}

        def fake_release(name, rev):
            if name == "fd":
                return {
                    "state": "update",
                    "current_tag": "v10.0.0",
                    "latest_tag": "v10.1.0",
                    "message": "v10.0.0 → v10.1.0",
                    "rev": "e" * 40,
                }
            raise subprocess.TimeoutExpired("git", 30)

        with mock.patch.object(pins, "release_info", side_effect=fake_release):
            reply = json.loads(self.cli(
                "inspect", directory, "--check-batch", snapshot,
                "--targets", json.dumps(targets),
            ))
        self.assertEqual(reply["results"]["fd"]["state"], "update")
        self.assertEqual(reply["results"]["fd"]["rev"], "e" * 40)
        self.assertEqual(reply["results"]["btop"]["state"], "error")
        self.assertIn("timed out", reply["results"]["btop"]["message"])
        self.assertEqual(
            pins.format_subprocess_error(
                subprocess.CalledProcessError(128, ["git"], stderr="fatal: Could not resolve host: github.com\n")
            ),
            "fatal: Could not resolve host: github.com",
        )

        with self.assertRaisesRegex(ValueError, "Reload"):
            self.cli("inspect", directory, "--check-batch", "stale", "--targets", json.dumps(targets))
        with self.assertRaisesRegex(ValueError, "Invalid batch target"):
            self.cli("inspect", directory, "--check-batch", snapshot, "--targets", json.dumps({"fd": "short"}))
        with self.assertRaisesRegex(ValueError, "non-empty JSON object"):
            self.cli("inspect", directory, "--check-batch", snapshot, "--targets", "{}")

        def mutate_mid_check(_targets):
            self.stage(self.candidate("f" * 40))
            return {}

        with mock.patch.object(pins, "check_batch", side_effect=mutate_mid_check):
            with self.assertRaisesRegex(ValueError, "changed during check"):
                self.cli(
                    "inspect", directory, "--check-batch", snapshot,
                    "--targets", json.dumps(targets),
                )

    def test_list_and_look_all_json(self):
        listed = json.loads(self.cli("list", "--json"))
        self.assertEqual([entry["name"] for entry in listed], sorted(pins.SOURCES))
        self.assertTrue(all(len(entry["rev"]) == 40 for entry in listed))
        text_list = self.cli("list")
        self.assertIn("btop\t", text_list)
        with mock.patch.object(
            pins,
            "release_info",
            side_effect=lambda name, rev: {"state": "current", "message": "v1.0.0 (current)"},
        ):
            payload = json.loads(self.cli("look", "--all", "--json"))
        self.assertEqual(sorted(payload.keys()), sorted(pins.SOURCES))
        self.assertEqual(payload["btop"]["state"], "current")

    def test_rollback_stops_if_backup_changes_during_build(self):
        pins.BACKUP.write_text(json.dumps([self.candidate("a" * 40), self.base]))
        args = ["--rollback", "fd"]
        token = self.cli("preview", *args).split()[-1]
        replacement = json.dumps([self.candidate("b" * 40), self.base])
        with mock.patch.object(pins, "build", side_effect=lambda *_: pins.BACKUP.write_text(replacement)):
            with self.assertRaisesRegex(ValueError, "changed during build"):
                self.cli("apply", *args, "--reviewed", token)
        self.assertEqual(pins.read(pins.LIVE), self.base)
        self.assertEqual(pins.BACKUP.read_text(), replacement)

    def test_unsupported_sources_and_metadata(self):
        spec, text = self.base
        url = pins.SOURCES["fd"]["url"]
        bad = [[spec.replace(url, "https://other.invalid"), text.replace(url, "https://other.invalid")],
               [spec + '\ntag="v{version}"', text], [spec + "\n[tack]", text],
               [spec.replace('"fetch"', '"fixed"'), text], [spec, "{}"]]
        for key, value in [("narHash", "sha256-invalid"), ("narHash", "sha256-" + "A"*42 + "B="),
                           ("lastModified", False), ("lastModified", -1), ("ref", "main"),
                           ("shallow", True), ("submodules", 1), ("rev", "abcdef")]:
            lock = json.loads(text)
            lock["fd"][key] = value
            bad.append([spec, json.dumps(lock)])
        for pair in bad:
            with self.subTest(pair=pair), self.assertRaises(ValueError):
                pins.validated_pins(pair)

    def test_stale_review_failed_build_and_contention(self):
        directory = self.stage(self.candidate("a" * 40))
        token = self.cli("preview", directory).split()[-1]
        self.stage(self.candidate("b" * 40))
        pins.BACKUP.write_text("existing")
        with mock.patch.object(pins, "build") as build:
            with self.assertRaises(SystemExit):
                self.cli("apply", directory, "--reviewed", token)
            with pins.locked(), self.assertRaises(BlockingIOError):
                self.cli("preview", directory)
            build.assert_not_called()
            token = self.cli("preview", directory).split()[-1]
            build.side_effect = subprocess.CalledProcessError(1, "nix")
            with self.assertRaises(subprocess.CalledProcessError):
                self.cli("apply", directory, "--reviewed", token)
            build.side_effect = lambda *_: self.stage(self.candidate("c" * 40))
            with self.assertRaisesRegex(ValueError, "changed during build"):
                self.cli("apply", directory, "--reviewed", token)
        self.assertEqual(pins.read(pins.LIVE), self.base)
        self.assertEqual(pins.BACKUP.read_text(), "existing")

    def test_interruption_and_edits(self):
        old = self.base
        rev = pins.validated_pins(old)["fd"]["rev"]
        new = [text.replace(rev, "a" * 40) for text in old]
        pins.BACKUP.write_text(json.dumps([old, new]))
        for name, text in zip(pins.FILES, [new[0], old[1]], strict=True):
            (pins.LIVE / name).write_text(text)
        with self.assertRaises(ValueError):
            pins.validated_pins(pins.read(pins.LIVE))
        pins.recover()
        self.assertEqual(pins.read(pins.LIVE), old)
        pins.publish(old, new)
        self.assertEqual(pins.validated_pins(pins.read(pins.LIVE))["fd"]["rev"], "a" * 40)
        pins.recover()
        self.assertEqual(pins.read(pins.LIVE), old)
        (pins.LIVE / pins.FILES[0]).write_text("local edit")
        with self.assertRaises(ValueError):
            pins.recover()
        self.assertEqual(pins.read(pins.LIVE)[0], "local edit")

    def test_malformed_backups_rejected_before_any_write(self):
        old = self.base
        new = self.candidate("a" * 40)
        bad_payloads = [
            [old, []],
            [old, [new[0]]],
            [old, [new[0], 123]],
            [old],
            [old, new, old],
            {"old": old, "new": new},
            [old, [new[0], new[1].replace("sha256-", "md5-")]],
            [old, ["not json", new[1]]],
            ["not-a-pair", new],
        ]
        for payload in bad_payloads:
            with self.subTest(payload=payload):
                pins.BACKUP.write_text(json.dumps(payload))
                before = pins.read(pins.LIVE)
                with self.assertRaises(ValueError):
                    pins.recover()
                self.assertEqual(pins.read(pins.LIVE), before)

    def test_killed_after_each_exchange(self):
        new = self.candidate("d" * 40)
        pins.BACKUP.write_text(json.dumps([self.base, new]))
        exchange = pins.exchange
        for name in pins.FILES:
            with self.subTest(name=name):
                def interrupt(path, staged, target=name):
                    exchange(path, staged)
                    if path.name == target:
                        os._exit(42)

                pid = os.fork()
                if not pid:
                    with mock.patch.object(pins, "exchange", interrupt):
                        pins.publish(self.base, new)
                    os._exit(1)
                self.assertEqual(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), 42)
                self.assertEqual((pins.LIVE / name).read_text(), new[pins.FILES.index(name)])
                pins.recover()
                self.assertEqual(pins.read(pins.LIVE), self.base)

    def test_concurrent_writer_is_preserved_not_overwritten(self):
        old = self.base
        new = self.candidate("b" * 40)
        real_replace = pins.exchange

        def racing_replace(src, dst):
            if Path(src) == pins.LIVE / "pins.toml" and Path(src).read_text() == old[0]:
                Path(src).write_text("competing edit")
            return real_replace(src, dst)

        with mock.patch.object(pins, "exchange", side_effect=racing_replace):
            with self.assertRaises(ValueError):
                pins.publish(old, new)
        self.assertEqual((pins.LIVE / "pins.toml").read_text(), "competing edit")
        self.assertEqual((pins.LIVE / "pins.lock.json").read_text(), old[1])
        proposed = [
            path for path in pins.LIVE.glob("pins.toml.conflict-*")
            if path.read_text() == new[0]
        ]
        self.assertTrue(proposed, "competing proposed pins.toml was not preserved")

    def test_concurrent_writer_on_second_file_rolls_back_first(self):
        old = self.base
        new = self.candidate("c" * 40)
        real_replace = pins.exchange

        def racing_replace(src, dst):
            if Path(src) == pins.LIVE / "pins.lock.json" and Path(src).read_text() == old[1]:
                Path(src).write_text("competing lock edit")
            return real_replace(src, dst)

        with mock.patch.object(pins, "exchange", side_effect=racing_replace):
            with self.assertRaises(ValueError):
                pins.publish(old, new)
        self.assertEqual((pins.LIVE / "pins.toml").read_text(), old[0])
        self.assertEqual((pins.LIVE / "pins.lock.json").read_text(), "competing lock edit")
        proposed = [
            path for path in pins.LIVE.glob("pins.lock.json.conflict-*")
            if path.read_text() == new[1]
        ]
        self.assertTrue(proposed, "competing proposed pins.lock.json was not preserved")

    def test_exhaustive_crash_recovery_states(self):
        old = self.base
        new = self.candidate("e" * 40)
        pins.BACKUP.write_text(json.dumps([old, new]))
        for toml_idx in (0, 1):
            for lock_idx in (0, 1):
                state = [old[0] if toml_idx == 0 else new[0],
                         old[1] if lock_idx == 0 else new[1]]
                with self.subTest(state=(toml_idx, lock_idx)):
                    for name, text in zip(pins.FILES, state, strict=True):
                        (pins.LIVE / name).write_text(text)
                    pins.recover()
                    self.assertEqual(pins.read(pins.LIVE), old)
                    pins.validated_pins(pins.read(pins.LIVE))
        for corrupt_idx in (0, 1):
            with self.subTest(corrupt=pins.FILES[corrupt_idx]):
                for name, text in zip(pins.FILES, old, strict=True):
                    (pins.LIVE / name).write_text(text)
                (pins.LIVE / pins.FILES[corrupt_idx]).write_text("untracked manual edit")
                with self.assertRaisesRegex(ValueError, "Local edits detected"):
                    pins.recover()
                self.assertEqual(
                    (pins.LIVE / pins.FILES[corrupt_idx]).read_text(),
                    "untracked manual edit",
                )


if __name__ == "__main__":
    unittest.main()
