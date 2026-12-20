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


def capture(window, name, expected, *, light=False, size="1200x760", crop=None, absent=None):
    """Wait for a meaningful render, retaining the last frame on failure.

    A crop limits OCR to a region of interest (for example, a centered modal
    dialog) while still retaining the complete screenshot for inspection.
    """
    path = f"/shots/{name}.png"
    ocr_path = f"/shots/{name}-ocr.png" if crop else path
    deadline = time.monotonic() + 18
    time.sleep(0.03)
    while True:
        run("magick", "import", "-window", window, path)
        if crop:
            geometry, brightness = run(
                "magick", path,
                "(", "+clone", "-crop", crop, "+repage", "-resize", "400%", "-write", ocr_path, "+delete", ")",
                "-colorspace", "gray", "-format", "%wx%h %[fx:mean]", "info:",
            ).split()
        else:
            geometry, brightness = run(
                "magick", path, "-colorspace", "gray", "-format", "%wx%h %[fx:mean]", "info:",
            ).split()
        text = " ".join(run("tesseract", ocr_path, "stdout", "--psm", "11", "quiet").lower().split())
        brightness_ok = float(brightness) > 0.65 if light else float(brightness) < 0.4
        if expected in text and (not absent or absent not in text) and geometry == size and brightness_ok:
            print(f"{name}: {geometry}, mean {brightness}, found {expected!r}", flush=True)
            return
        if time.monotonic() >= deadline:
            raise RuntimeError(
                f"{name}: expected {expected!r}, {size}, light={light}. "
                f"Got {geometry}, mean {brightness}, text {text[:400]!r}"
            )
        time.sleep(0.05)


def search(query):
    x("key", "ctrl+k")
    time.sleep(0.04)
    x("type", "--delay", "1", query)


def main():
    if Path.home() != Path("/home/test") or not Path("/shots").is_dir():
        raise RuntimeError("Use just test-ui")
    os.chmod("/run/test", 0o700)
    themes = Path.home() / "themes"
    linen = themes / "origin-linen"
    linen.mkdir(parents=True)
    (linen / "gtk.css").write_text("/* full palette */")
    (linen / "gnome-gtk.css").write_text("/* accent only */")
    project = Path.home() / "Projects" / "sample"
    project.mkdir(parents=True)
    (project / "Cargo.toml").write_text("[package]\n")
    for mode in ("simulate", "apply"):
        with launch(STRATA_PAGE="packages", STRATA_DRY_RUN="1" if mode == "simulate" else "0") as window:
            capture(window, mode + "-packages", "installed apps")
            x("mousemove", "--window", window, "581", "96", "click", "1")
            capture(window, mode + "-projects", "sample")
            x("mousemove", "--window", window, "1080", "267", "click", "1")
            capture(window, mode + "-preview", "review project files", crop="400x60+397+211")
            assert sorted(p.name for p in project.iterdir()) == ["Cargo.toml"]
            x("mousemove", "--window", window, "780", "513", "click", "1")
            capture(window, mode + "-result", "sample", absent="review project files")
        if mode == "simulate":
            assert sorted(p.name for p in project.iterdir()) == ["Cargo.toml"]
        else:
            assert "languages.rust.enable = true;" in (project / "devenv.nix").read_text()
            assert (project / ".envrc").read_text() == 'eval "$(devenv direnvrc)"\nuse devenv\n'

    with launch(XDG_CURRENT_DESKTOP="GNOME", STRATA_THEMES_DIR=str(themes)) as window:
        capture(window, "overview", "first build")
        search("zzzzzz")
        capture(window, "empty-search", "no matches", crop="620x340+290+70")
        x("key", "ctrl+j")
        capture(window, "modal-preserved", "no matches", crop="620x340+290+70")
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
        capture(window, "light", "origin linen", light=True)
        # Persist the preview from the page's action row.
        x("mousemove", "--window", window, "1115", "196", "click", "1")
        theme = Path.home() / ".config/strata/current-theme"
        for _ in range(100):
            if theme.exists() and theme.read_text().strip() == "origin-linen":
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("Applying Linen did not save the local theme")

    for version in ("gtk-3.0", "gtk-4.0"):
        gtk = Path.home() / ".config" / version
        assert (gtk / "gtk.css").read_text() == "/* accent only */"
        settings = (gtk / "settings.ini").read_text().splitlines()
        assert "gtk-theme-name=Adwaita" in settings
        assert "gtk-icon-theme-name=Adwaita" in settings

    with launch(STRATA_PAGE="themes") as window:
        capture(window, "reloaded", "signature themes", light=True)
        x("windowsize", "--sync", window, "900", "640")
        capture(window, "compact", "signature themes", light=True, size="900x640")

    with launch(STRATA_INSTALLER_MODE="1", STRATA_DRY_RUN="1") as window:
        capture(window, "installer", "no available drive", light=True)
        badge = "84x15+15+18"
        capture(window, "simulation", "exit simulation", light=True, crop=badge)
        x("mousemove", "--window", window, "85", "26", "click", "1")
        capture(window, "simulation-exited", "disabled", light=True)
        assert float(run("magick", "/shots/simulation-exited.png", "-crop", badge,
                         "-format", "%[fx:standard_deviation]", "info:")) < 0.01
        x("mousemove", "--window", window, "620", "600", "click", "--repeat", "18", "5")
        capture(window, "drive-footer", "installation tools and repair", light=True)
        x("mousemove", "--window", window, "867", "650", "click", "1")
        capture(window, "encrypted", "argon2", light=True)
        x("mousemove", "--window", window, "895", "578", "click", "1")
        capture(window, "unencrypted", "disk encryption is off", light=True, absent="argon2")


if __name__ == "__main__":
    main()
