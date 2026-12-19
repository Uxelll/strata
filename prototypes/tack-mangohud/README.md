# Optional MangoHud with Tack

From the Strata root, build without installing or activating anything.

```sh
nix build --cores 4 --no-link --print-out-paths -f prototypes/tack-mangohud out
```

This standalone expression reads Strata's locked nixpkgs and overrides MangoHud's
source and version. It keeps nixpkgs' patches and build dependencies. It disables
the separate i686 build so a second source pin cannot slip into the output.
Use this for native games only. No flake output or system profile enables it.

Tack 1.0.1 manages the exact Git revision and submodules. For this single
fetch-only input, Nix reads the lock entry with `builtins.fetchTree` directly.
No Tack executable or generated flake loader is needed to build. The first
build needs access to upstream sources and dependencies.

## Rebuild and rollback drill

Run in Bash from the Strata root. The test changes only a temporary copy.
It needs network access for Tack and enough space for two native builds.
Nix checks the actual rebuilt outputs with `--rebuild`. The two undo steps
reverse the add and remove operations. The final build can reuse the store.

```bash
(
  set -euo pipefail
  root=$PWD
  p=prototypes/tack-mangohud
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$tmp/$p"
  cp flake.lock "$tmp/"
  cp -R "$p/." "$tmp/$p/"
  nixpkgs=$(nix eval --impure --raw --expr '(builtins.getFlake (toString ./.)).inputs.nixpkgs.outPath')
  tools=$(nix build --no-link --print-out-paths "path:$nixpkgs#tack")
  export PATH="$tools/bin:$PATH"
  cd "$tmp/$p"
  build=(nix build --cores 4 --no-link --print-out-paths -f . out)
  original=$("${build[@]}")
  test "$("$original/bin/mangohud" --version)" = 0.8.4
  nix build --cores 4 --offline --rebuild --no-link -f .
  tack rm mangohud
  tack add --fetch --submodules mangohud 'git+https://github.com/flightlessmango/MangoHud?rev=330c42a5956e005a4d102473f5782bb0e3d94b6f'
  alternate=$("${build[@]}")
  test "$alternate" != "$original"
  test "$("$alternate/bin/mangohud" --version)" = 0.8.3
  tack undo
  tack undo
  diff -r "$root/$p/.tack" .tack
  restored=$(nix build --offline --no-link --print-out-paths -f . out)
  test "$restored" = "$original"
  nix hash path "$restored"
)
```

For a new release, review the upstream tag, add its revision and version to
`versions`, and regenerate both pin files together. Recheck compatibility with
the nixpkgs patches and Meson dependencies. Keep both pin files in version
control for recovery when local Tack history is unavailable.

## Render the overlay in a disposable VM

On x86_64 Linux with KVM available to Nix, run from the Strata root.

```sh
nix build --no-link --print-out-paths -L -f prototypes/tack-mangohud/vm.nix
```

The test saves 12 PNGs in the printed store directory. Each row runs with
MangoHud off and on for both APIs. Nix can reuse a previous test result.

| Display | Vulkan | OpenGL | Example capture |
| --- | --- | --- | --- |
| X11 on Xvfb | vkcube (XCB) | glxgears | `vulkan-on.png` |
| Native Wayland on Sway | vkcube (Wayland) | eglgears_wayland | `wayland-opengl-on.png` |
| XWayland on Sway | vkcube (XCB) | glxgears | `xwayland-vulkan-off.png` |

The guest runs headless Sway as an unprivileged user. A virtual keyboard
provides the seat capability needed by the EGL demo and MangoHud 0.8.4
during cleanup. The test checks the client PID and shell type reported by
Sway (`xdg_shell` or `xwayland`) before capturing the compositor output with
grim. The Xvfb control uses scrot.

Each scene must move outside the HUD area. Enabled runs must show a magenta
panel and bright text. Controls must lack the panel. Unexpected process
exits fail the test. Inspect the PNGs for API labels, FPS and frame times.

Mesa renders in software with Lavapipe and llvmpipe. These animated frames
vary between runs. Use the package rebuild above for reproducibility checks.
Hardware drivers, 32-bit applications and full desktop sessions are outside
this test.
