"""Run only inside the disposable VM started by vm.nix."""

import json
import os
import signal
import subprocess
import sys
import time

from PIL import Image, ImageChops


def windows(node):
    if node.get("shell"):
        yield node
    for child in node["nodes"] + node["floating_nodes"]:
        yield from windows(child)


def window_ready(backend, pid):
    tree = subprocess.check_output(["swaymsg", "-t", "get_tree", "-r"], timeout=5)
    views = list(windows(json.loads(tree)))
    if not views:
        return False
    (view,) = views
    expected = "xdg_shell" if backend == "wayland" else "xwayland"
    if view["shell"] != expected or view["pid"] != pid:
        raise AssertionError(
            f"Expected {expected} pid {pid}, got {view['shell']} pid {view['pid']}"
        )
    return True


def capture(backend, api, command, enabled):
    mode = "on" if enabled else "off"
    x11 = backend == "x11"
    name = f"{api}-{mode}" if x11 else f"{backend}-{api}-{mode}"
    path = f"/tmp/{name}.png"
    screenshot = ["scrot", "-o", path] if x11 else ["grim", path]
    env = os.environ.copy()
    if backend == "wayland":
        env.pop("DISPLAY", None)
    elif backend == "xwayland":
        env.pop("WAYLAND_DISPLAY", None)
    if enabled:
        command = ["mangohud", *command]
        env["MANGOHUD_CONFIG"] = (
            "legacy_layout=0,position=top-left,background_alpha=1,"
            "background_color=AA00AA,text_color=FFFFFF,fps,frame_timing"
        )

    with subprocess.Popen(command, env=env) as app:
        try:
            moving = panel = text = None
            previous = None
            deadline = time.monotonic() + 25
            while time.monotonic() < deadline:
                time.sleep(0.6)
                if app.poll() is not None:
                    raise RuntimeError(f"{command} exited with {app.returncode}")
                if not x11 and not window_ready(backend, app.pid):
                    continue
                subprocess.run(screenshot, check=True, timeout=5)
                frame = Image.open(path).convert("RGB")
                # Without a window manager vkcube starts at (100, 100).
                offset = 100 if x11 and api == "vulkan" else 0
                frame = frame.crop((offset, offset, offset + 640, offset + 480))
                # Require motion away from the HUD, even in the control run.
                scene = frame.crop((160, 150, 480, 420))
                moving = previous is not None and ImageChops.difference(
                    previous, scene
                ).getbbox()
                previous = scene
                colors = frame.crop((10, 10, 340, 100)).getcolors(330 * 90)
                panel = sum(n for n, (r, g, b) in colors if min(r, b) > 110 and g < 50)
                text = sum(n for n, rgb in colors if min(rgb) > 210)
                if moving and (not enabled or (panel > 15000 and text > 100)):
                    if not enabled and panel > 100:
                        raise AssertionError(f"Unexpected HUD color in {path}")
                    print(f"{name} pid={app.pid}: {panel} panel pixels, {text} bright pixels")
                    return
            raise RuntimeError(f"{path}: motion={moving}, panel={panel}, text={text}")
        finally:
            app.terminate()
            try:
                status = app.wait(timeout=3)
            except subprocess.TimeoutExpired:
                app.kill()
                raise
            if status not in (0, -signal.SIGTERM):
                raise RuntimeError(f"{name} exited with {app.returncode}")


backends = {"x11": ["x11"], "sway": ["wayland", "xwayland"]}[sys.argv[1]]
if "wayland" in backends:
    # Wait until the headless seat has a keyboard before starting any clients.
    for _ in range(50):
        devices = subprocess.check_output(["swaymsg", "-t", "get_inputs", "-r"], timeout=5)
        if any(device["type"] == "keyboard" for device in json.loads(devices)):
            break
        time.sleep(0.1)
    else:
        raise RuntimeError("No virtual keyboard on the Sway seat")


for backend in backends:
    native = backend == "wayland"
    wsi = "wayland" if native else "xcb"
    cube = ["vkcube", "--wsi", wsi, "--width", "640", "--height", "480"]
    gears = ["eglgears_wayland"] if native else ["glxgears", "-geometry", "640x480+0+0"]
    for api, command in (("vulkan", cube), ("opengl", gears)):
        capture(backend, api, command, False)
        capture(backend, api, command, True)
