"""Black-box GPUI checks. Run only inside scripts/test-ui.sh."""
import os
import subprocess as sp
import sys
import time
from contextlib import contextmanager
from pathlib import Path


def run(*args):
    return sp.check_output(args, timeout=12, text=True).strip()


def x(*args):
    return run("xdotool", *args)


@contextmanager
def launch(**env):
    app = sp.Popen([sys.argv[1]], env={**os.environ, **env})
    try:
        window = x("search", "--sync", "--onlyvisible", "--name", "StrataOS").splitlines()[0]
        x("windowfocus", "--sync", window)
        yield window
        x("key", "ctrl+q")
        if app.wait(timeout=10) != 0:
            raise RuntimeError("Desktop exited unsuccessfully")
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()


def capture(window, name, expected, *, light=False, size="1200x760", crop=None):
    """Wait for a meaningful render, retaining the last frame on failure.

    A crop limits OCR to a region of interest (for example, a centered modal
    dialog) while still retaining the complete screenshot for inspection.
    """
    path = f"/shots/{name}.png"
    ocr_path = f"/shots/{name}-ocr.png" if crop else path
    deadline = time.monotonic() + 18
    while True:
        time.sleep(0.45)
        run("magick", "import", "-window", window, path)
        geometry, brightness = run(
            "magick", path, "-colorspace", "gray", "-format", "%wx%h %[fx:mean]", "info:"
        ).split()
        if crop:
            run("magick", path, "-crop", crop, "+repage", ocr_path)
        text = " ".join(run("tesseract", ocr_path, "stdout", "--psm", "11", "quiet").lower().split())
        brightness_ok = float(brightness) > 0.65 if light else float(brightness) < 0.4
        if expected in text and geometry == size and brightness_ok:
            print(f"{name}: {geometry}, mean {brightness}, found {expected!r}", flush=True)
            return
        if time.monotonic() >= deadline:
            raise RuntimeError(
                f"{name}: expected {expected!r}, {size}, light={light}. "
                f"Got {geometry}, mean {brightness}, text {text[:400]!r}"
            )


def search(query):
    x("key", "ctrl+k")
    time.sleep(0.25)
    x("type", "--delay", "45", query)


def main():
    if Path.home() != Path("/home/test") or not Path("/shots").is_dir():
        raise RuntimeError("Use just test-ui")
    os.chmod("/run/test", 0o700)
    with launch() as window:
        capture(window, "overview", "first build")
        search("zzzzzz")
        capture(window, "empty-search", "no matches", crop="620x340+290+70")
        x("key", "Escape")
        for page, heading in [
            ("lifecycle", "generations"), ("diagnostics", "system health"),
            ("packages", "installed apps"), ("persistence", "survives"),
            ("profiles", "how do you use"), ("security", "device protection"),
            ("snapshots", "read-only"), ("settings", "advanced settings"),
            ("themes", "signature themes"),
        ]:
            search(page)
            x("key", "Return")
            capture(window, page, heading)
        # The second signature card selects Origin Linen and previews it live.
        x("mousemove", "--window", window, "950", "390", "click", "1")
        time.sleep(0.5)
        capture(window, "light", "origin linen", light=True)
        # Persist the preview from the page's action row.
        x("mousemove", "--window", window, "1115", "196", "click", "1")
        theme = Path.home() / ".config/strata/current-theme"
        for _ in range(50):
            if theme.exists() and theme.read_text().strip() == "origin-linen":
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("Applying Linen did not save the local theme")

    with launch(STRATA_PAGE="themes") as window:
        capture(window, "reloaded", "signature themes", light=True)
        x("windowsize", "--sync", window, "900", "640")
        capture(window, "compact", "signature themes", light=True, size="900x640")

    with launch(STRATA_INSTALLER_MODE="1") as window:
        capture(window, "installer", "no available drive", light=True)


if __name__ == "__main__":
    main()
