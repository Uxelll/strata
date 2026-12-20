"""Exercise pin recovery without updating the repository or using the network."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

script = Path(__file__).resolve().parents[1] / "scripts/tack-pins.py"
spec = importlib.util.spec_from_file_location("pins", script)
pins = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pins)


class Recovery(unittest.TestCase):
    def test_interruption_and_edits(self):
        old = pins.read(pins.LIVE)
        rev = pins.revision(old)
        new = [text.replace(rev, "a" * 40) for text in old]
        with tempfile.TemporaryDirectory() as tmp:
            pins.LIVE = Path(tmp)
            pins.BACKUP = pins.LIVE / "previous.bak"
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


if __name__ == "__main__":
    unittest.main()
