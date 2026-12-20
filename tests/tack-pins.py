"""Exercise pin recovery without updating the repository or using the network."""
import importlib.util
import json
import os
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
        for name, text in zip(pins.FILES, self.base):
            (pins.LIVE / name).write_text(text)
        self.addCleanup(self.restore_paths)

    def restore_paths(self):
        pins.LIVE, pins.BACKUP = self.saved_live, self.saved_backup

    def candidate(self, rev):
        return [text.replace(pins.revision(self.base), rev) for text in self.base]

    def test_interruption_and_edits(self):
        old = self.base
        rev = pins.revision(old)
        new = [text.replace(rev, "a" * 40) for text in old]
        pins.BACKUP.write_text(json.dumps([old, new]))
        for name, text in zip(pins.FILES, [new[0], old[1]]):
            (pins.LIVE / name).write_text(text)
        with self.assertRaises(ValueError):
            pins.revision(pins.read(pins.LIVE))
        pins.recover()
        self.assertEqual(pins.read(pins.LIVE), old)
        pins.publish(old, new)
        self.assertEqual(pins.revision(pins.read(pins.LIVE)), "a" * 40)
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
                def interrupt(path, staged):
                    exchange(path, staged)
                    if path.name == name:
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


if __name__ == "__main__":
    unittest.main()
