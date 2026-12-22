"""Black-box GPUI checks. Run only inside scripts/test-ui.sh."""
import json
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
    custom = project.parent / "webapp"
    custom.mkdir()
    (custom / "pyproject.toml").touch()
    (custom / "devenv.nix").write_text("{}")
    fake = Path.home() / "nix"
    fake.write_text("""#!/bin/sh
case " $* " in
  *" build "*)
    echo '@nix {"action":"result","type":101,"fields":["Start of test build"]}'
    for ((i=0;i<750;i++)); do echo "copying source $i"; done
    echo 'error:'
    echo '  … while calling derivationStrict'
    echo '  error: missing test package'
    echo '  at test.nix:10'
    ;;
esac
exit 1
""")
    fake.chmod(0o700)
    with launch(STRATA_PAGE="lifecycle", STRATA_DRY_RUN="0", STRATA_MANIFEST="/fixture/manifest.json",
                STRATA_LOCK_FILE="/tmp/log-test.lock", PATH=f"{Path.home()}:{os.environ['PATH']}") as window:
        capture(window, "build-ready", "generations")
        x("mousemove", "--window", window, "1110", "294", "click", "1")
        capture(window, "build-failure", "missing test package", absent="copying source")
        x("mousemove", "--window", window, "1070", "178", "click", "1")
        capture(window, "build-log", "756 lines", crop="200x80+230+95")
        x("mousemove", "--window", window, "815", "629", "click", "1")
        time.sleep(0.2)
        copied = run("xclip", "-selection", "clipboard", "-o")
        assert "Start of test build" in copied and "at test.nix:10" in copied
        assert copied.count("copying source") == 750
        x("mousemove", "--window", window, "500", "350")
        for _ in range(5):
            x("click", "--repeat", "400", "--delay", "5", "4")
        capture(window, "build-start", "start of test build", crop="460x100+244+233")
    fake.unlink()
    for mode in ("simulate", "apply"):
        with launch(STRATA_PAGE="packages", STRATA_DRY_RUN="1" if mode == "simulate" else "0") as window:
            capture(window, mode + "-packages", "installed apps")
            if mode == "simulate":
                x("mousemove", "--window", window, "443", "170", "click", "1")
                capture(window, "tack-pins", "check tags")
                x("mousemove", "--window", window, "345", "441", "click", "1")
                x("type", "ripgrep")
                capture(window, "tack-search", "ripgrep", absent="bash-preexec")
                x("mousemove", "--window", window, "1110", "549", "click", "1")
                capture(window, "tack-offline", "check failed")
                x("mousemove", "--window", window, "1120", "385", "click", "1")
                capture(window, "tack-reload", "check tags", absent="check failed")
                x("mousemove", "--window", window, "385", "494", "click", "1")
                capture(window, "tack-filter-installed", "ripgrep", absent="ripgrep-all")
            x("mousemove", "--window", window, "525", "170", "click", "1")
            capture(window, mode + "-projects", "sample")
            if mode == "simulate":
                capture(window, "custom-project", "review manually", absent="review recovery")
                x("mousemove", "--window", window, "730", "169", "click", "1")
                x("type", "rust")
                capture(window, "project-filter", "sample", absent="webapp")
            x("mousemove", "--window", window, "1099", "333", "click", "1")
            capture(window, mode + "-preview", "review project files", crop="400x60+397+211")
            assert sorted(p.name for p in project.iterdir()) == ["Cargo.toml"]
            x("mousemove", "--window", window, "741", "530", "click", "1")
            capture(window, mode + "-result", "sample", absent="review project files")
        if mode == "simulate":
            assert sorted(p.name for p in project.iterdir()) == ["Cargo.toml"]
        else:
            assert "languages.rust.enable = true;" in (project / "devenv.nix").read_text()
            assert (project / ".envrc").read_text() == 'eval "$(devenv direnvrc)"\nuse devenv\n'
        assert (custom / "devenv.nix").read_text() == "{}"
        assert not (custom / ".envrc").exists()

    tools_bin = Path.home() / "tools-bin"
    tools_bin.mkdir()
    allowed_db = Path("/tmp/direnv-allowed.txt")
    (tools_bin / "devenv").write_text("#!/bin/sh\nexit 0\n")
    (tools_bin / "devenv").chmod(0o700)
    (tools_bin / "direnv").write_text(f"""#!/bin/sh
db="{allowed_db}"
case "$1" in
  status)
    p="$PWD/.envrc"
    code=1
    if [ -f "$db" ] && grep -Fxq "$p" "$db"; then code=0; fi
    printf '{{"state":{{"foundRC":{{"allowed":%s,"path":"%s"}}}}}}\\n' "$code" "$p"
    ;;
  allow)
    printf '%s\\n' "$2" >> "$db"
    ;;
  deny)
    if [ -f "$db" ]; then grep -Fxv "$2" "$db" > "$db.tmp" || true; mv "$db.tmp" "$db"; fi
    ;;
esac
""")
    (tools_bin / "direnv").chmod(0o700)
    with launch(STRATA_PAGE="packages", STRATA_DRY_RUN="0",
                PATH=f"{tools_bin}:{os.environ['PATH']}") as window:
        capture(window, "direnv-packages", "installed apps")
        x("mousemove", "--window", window, "525", "170", "click", "1")
        capture(window, "direnv-blocked", "direnv blocked")
        x("mousemove", "--window", window, "1099", "333", "click", "1")
        capture(window, "direnv-confirm", "allow direnv for this project", crop="440x60+390+255")
        x("mousemove", "--window", window, "738", "476", "click", "1")
        capture(window, "direnv-allowed", "active (direnv allowed)", absent="direnv blocked")
    assert str(project / ".envrc") in allowed_db.read_text().splitlines()

    manifest = Path.home() / "manifest.json"
    original = json.loads(Path("/fixture/manifest.json").read_text())
    del original["features"]["projectTools"]
    manifest.write_text(json.dumps(original))
    for mode in ("simulate", "apply", "reload"):
        with launch(STRATA_PAGE="packages", STRATA_MANIFEST=str(manifest),
                    STRATA_LOCK_FILE="/tmp/tools.lock",
                    STRATA_DRY_RUN="1" if mode == "simulate" else "0") as window:
            capture(window, mode + "-tools-start", "installed apps")
            x("mousemove", "--window", window, "525", "170", "click", "1")
            capture(window, mode + "-tools", "review rebuild" if mode == "reload" else "enable developer tools",
                    crop="184x48+981+211")
            x("mousemove", "--window", window, "1079", "234", "click", "1")
            if mode == "simulate":
                capture(window, "tools-simulation", "simulation mode")
                assert json.loads(manifest.read_text()) == original
            else:
                capture(window, mode + "-tools-review", "apply your changes")
                saved = json.loads(manifest.read_text())
                assert saved["features"].pop("projectTools") is True
                assert saved == original

    lock = json.loads(Path("/fixture/.tack/pins.lock.json").read_text())
    tack_manifest = Path.home() / "manifest-tack.json"
    tack_original = json.loads(Path("/fixture/manifest.json").read_text())
    tack_original["tack"] = {"enabled": False, "pins": {}}
    tack_manifest.write_text(json.dumps(tack_original))
    with launch(STRATA_PAGE="packages", STRATA_MANIFEST=str(tack_manifest),
                STRATA_FLAKE_DIR="/fixture", STRATA_LOCK_FILE="/tmp/tack.lock") as window:
        capture(window, "tack-manage-start", "installed apps")
        x("mousemove", "--window", window, "443", "170", "click", "1")
        capture(window, "tack-manage-off", "check tags")
        x("mousemove", "--window", window, "909", "388", "click", "1")
        capture(window, "tack-manage-enabled", "0 tracked")
        x("mousemove", "--window", window, "1129", "549", "click", "1")
        capture(window, "tack-manage-tracked", "1 tracked")
        capture(window, "tack-manage-check-btn", "check tracked", crop="150x48+795+364")
        x("mousemove", "--window", window, "868", "388", "click", "1")
        capture(window, "tack-manage-batch", "checked 1 tracked pin")
        saved = json.loads(tack_manifest.read_text())
        assert saved["tack"]["enabled"] is True
        assert list(saved["tack"]["pins"]) == ["bash-git-prompt"]
        selected = saved["tack"]["pins"]["bash-git-prompt"]
        assert selected["current"] == {
            "rev": lock["bash-git-prompt"]["rev"],
            "narHash": lock["bash-git-prompt"]["narHash"],
        }
        assert selected["previous"] is None

    tack_previous = "c" * 40
    tack_original["tack"] = {
        "enabled": True,
        "pins": {
            "bash-git-prompt": {
                "current": {
                    "rev": lock["bash-git-prompt"]["rev"],
                    "narHash": lock["bash-git-prompt"]["narHash"],
                },
                "previous": {
                    "rev": tack_previous,
                    "narHash": lock["bash-git-prompt"]["narHash"],
                },
            }
        },
    }
    tack_manifest.write_text(json.dumps(tack_original))
    with launch(STRATA_PAGE="packages", STRATA_MANIFEST=str(tack_manifest),
                STRATA_FLAKE_DIR="/fixture", STRATA_LOCK_FILE="/tmp/tack.lock") as window:
        capture(window, "tack-manage-reload", "installed apps")
        x("mousemove", "--window", window, "443", "170", "click", "1")
        capture(window, "tack-manage-rollback-start", "roll back")
        x("mousemove", "--window", window, "1029", "549", "click", "1")
        capture(window, "tack-manage-rollback-confirm", "roll back bash-git-prompt",
                crop="400x60+400+230")
        x("mousemove", "--window", window, "716", "504", "click", "1")
        capture(window, "tack-manage-rollback-done", "generations")
        saved = json.loads(tack_manifest.read_text())
        assert saved["tack"]["pins"]["bash-git-prompt"]["current"]["rev"] == tack_previous
        assert saved["tack"]["pins"]["bash-git-prompt"]["previous"] is None
        x("mousemove", "--window", window, "85", "308", "click", "1")
        capture(window, "tack-catalog-differs", "use catalog")
        x("mousemove", "--window", window, "1016", "549", "click", "1")
        capture(window, "tack-use-catalog-confirm", "update bash-git-prompt",
                crop="400x60+400+230")

    with launch(XDG_CURRENT_DESKTOP="GNOME", STRATA_THEMES_DIR=str(themes)) as window:
        capture(window, "overview", "first build")
        x("mousemove", "--window", window, "85", "308", "click", "1")
        capture(window, "sidebar-apps", "installed apps")
        x("mousemove", "--window", window, "890", "26", "click", "1")
        capture(window, "review", "no previous build")
        x("key", "Escape")
        capture(window, "review-dismissed", "installed apps", absent="no previous build")
        search("zzzzzz")
        capture(window, "empty-search", "no matches", crop="620x340+290+70")
        x("key", "ctrl+j")
        capture(window, "modal-preserved", "no matches", crop="620x340+290+70")
        x("key", "Escape")
        for page, heading in [
            ("lifecycle", "generations"), ("diagnostics", "system health"),
            ("packages", "installed apps"), ("persistence", "survives"),
            ("profiles", "how do you use"), ("security", "device protection"),
            ("snapshots", "read-only"), ("settings", "network, and performance"),
            ("themes", "signature themes"),
        ]:
            search(page)
            x("key", "Return")
            capture(window, page, heading)
        # The second signature card selects Origin Linen and previews it live.
        x("mousemove", "--window", window, "820", "430", "click", "1")
        capture(window, "light", "origin linen", light=True)
        # Persist the preview from the page's action row.
        x("mousemove", "--window", window, "1117", "262", "click", "1")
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

        x("mousemove", "--window", window, "30", "26", "click", "1")
        capture(window, "drawer", "security", light=True, size="900x640")
        x("mousemove", "--window", window, "80", "60", "click", "1")
        capture(window, "compact-overview", "first build", light=True, size="900x640")

    with launch(STRATA_INSTALLER_MODE="1", STRATA_DRY_RUN="1") as window:
        capture(window, "installer", "no available drive", light=True)
        capture(window, "simulation", "exit simulation", light=True, crop="84x16+1091+20")
        x("mousemove", "--window", window, "1130", "27", "click", "1")
        capture(window, "simulation-exited", "disabled", light=True, absent="exit simulation")
        x("mousemove", "--window", window, "95", "338", "click", "1")
        capture(window, "no-skip", "no available drive", light=True, absent="installation plan")
        x("mousemove", "--window", window, "480", "541", "click", "1")
        capture(window, "hardware", "cores", light=True)
        x("mousemove", "--window", window, "620", "600", "click", "--repeat", "18", "5")
        capture(window, "drive-footer", "installation tools and repair", light=True)
        x("mousemove", "--window", window, "1110", "728", "click", "1")
        capture(window, "encrypted", "argon2", light=True)
        x("mousemove", "--window", window, "1095", "406", "click", "1")
        capture(window, "unencrypted", "disk encryption is off", light=True, absent="argon2")
        x("mousemove", "--window", window, "97", "138", "click", "1")
        capture(window, "installer-back", "no available drive", light=True)

    with launch(STRATA_INSTALLER_MODE="1", STRATA_DRY_RUN="1") as window:
        capture(window, "wizard-start", "no available drive", light=True)
        for step, expected in [
            ("drive", "no target drives"),
            ("account", "login password"),
            ("desktop", "desktop environment"),
            ("review", "ready to simulate"),
        ]:
            x("mousemove", "--window", window, "1105", "728", "click", "1")
            capture(window, "wizard-" + step, expected, light=True)
            if step == "account":
                for xpos in ("440", "850"):
                    x("mousemove", "--window", window, xpos, "360", "click", "1")
                    x("type", "ExampleSandboxOnly")
                capture(window, "wizard-password", "passwords match", light=True)
        x("mousemove", "--window", window, "1105", "728", "click", "1")
        capture(window, "confirm-simulation", "confirm simulation", light=True,
                crop="350x48+400+210", absent="erase drive")
        x("mousemove", "--window", window, "732", "518", "click", "1")
        capture(window, "simulated", "simulation complete", light=True, absent="restart now")
        x("mousemove", "--window", window, "1050", "198", "click", "1")
        capture(window, "simulation-review", "ready to simulate", light=True)
        x("windowsize", "--sync", window, "850", "600")
        capture(window, "compact-review", "ready to simulate", light=True, size="850x600",
                absent="erase drive")
        x("mousemove", "--window", window, "56", "566", "click", "1")
        capture(window, "compact-desktop", "choose your desktop", light=True, size="850x600")

    fake_helper = Path.home() / "fake-priv-helper"
    fake_helper.write_text(
        "#!/bin/sh\n"
        'echo \'@@STRATA_IPC_JSON@@{"kind":"progress","percent":100,"phase":"Installation Complete","detail":"Installed onto /dev/nvme0n1 in 198.1s","log_line":"ok"}\'\n'
        'echo \'@@STRATA_IPC_JSON@@{"kind":"ok","message":"StrataOS 2.0 installed onto /dev/nvme0n1 (mounted at /mnt) in 198.1s [Preflight 99.0s · Disko 5.0s · Target Prep 0.0s · nixos-install 94.2s · Verify 0.0s]. Verified: NixOS system profile (/nix/var/nix/profiles/system), Declarative manifest (/persist/etc/nixos/manifest.json), Persistent machine-id (/persist/etc/machine-id), UEFI systemd-boot bootloader (/boot/loader)."}\'\n'
    )
    fake_helper.chmod(0o700)
    fake_wrapper = Path.home() / "fake-priv-wrapper"
    fake_wrapper.write_text('#!/bin/sh\nexec "$@"\n')
    fake_wrapper.chmod(0o700)
    with launch(
        STRATA_INSTALLER_MODE="1",
        STRATA_DRY_RUN="0",
        STRATA_PRIV_HELPER_BIN=str(fake_helper),
        STRATA_PRIV_WRAPPER=str(fake_wrapper),
    ) as window:
        capture(window, "install-complete-start", "no available drive", light=True)
        x("mousemove", "--window", window, "620", "600", "click", "--repeat", "18", "5")
        capture(window, "install-complete-tools", "installation tools and repair", light=True)
        x("mousemove", "--window", window, "480", "605", "click", "1")
        time.sleep(0.1)
        x("mousemove", "--window", window, "620", "600", "click", "--repeat", "10", "5")
        capture(window, "install-complete-repair-btn", "repair installation", light=True)
        x("mousemove", "--window", window, "535", "642", "click", "1")
        capture(window, "install-complete-confirm", "confirm target repair", light=True)
        x("mousemove", "--window", window, "720", "462", "click", "1")
        capture(window, "install-complete", "strataos installed successfully", light=True)
        capture(window, "install-complete-actions", "close installer", light=True, crop="140x60+875+185")
        capture(window, "install-complete-next", "strata-install.log", light=True, crop="860x110+280+530")
        x("windowsize", "--sync", window, "850", "600")
        capture(window, "install-complete-compact", "target drive", light=True, size="850x600",
                absent="step 6 of 6")
    fake_helper.unlink()
    fake_wrapper.unlink()


if __name__ == "__main__":
    main()
