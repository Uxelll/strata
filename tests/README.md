# Local verification

From the repository root, enter the pinned Linux development shell with
`nix --extra-experimental-features 'nix-command flakes' develop`.
The shell includes Rust, GDB, LLDB, strace, perf, QEMU and the graphical test tools.

| Command | What it exercises |
| --- | --- |
| `just check-fast` | Diff hygiene, ShellCheck, hook behavior, Cargo metadata and Python/Nix parsing |
| `just test-core` | Rust core and privilege helper tests in the Nix build |
| `just test-integration` | Desktop and helper Rust tests, linkage, packaging, policy files and the headless self-test |
| `just test-ui` | Packaged GPUI application under Xvfb with software Vulkan |
| `just test-e2e` | Integration and graphical workflows together |
| `just check` | All 11 host-platform Nix checks, also used by pre-push |

Nix reuses successful builds. A new compilation can take several minutes.
New source files must be visible to Git for flake builds to include them.

## Investigating failures

Each verification target prints its private directory under `artifacts/`.
The `latest` link points to the most recently completed target. Inspect
`summary.json` and `verification.log`, then run `bash artifacts/latest/reproduce.sh`
from the repository root to retry against the current tree. Review logs before
sharing. Runs are ignored by Git and retained until you remove them.

The UI test requires unprivileged user namespaces. Bubblewrap creates a private
home, process tree, network, devices and X server. The manifest fixture is read-only.
Only the run's screenshot directory is writable outside the sandbox.
The test must fail if isolation is unavailable. Never run its input commands
against your own display.

Inspect `screenshots/` for the last frame of each step and the X server log.
The test checks visible text, window size and brightness, navigates through
the command palette, checks an empty result, and clicks the local Linen button
at the default window size. It checks the saved preference and restarts the
app before testing the compact layout. If layouts change, inspect the frame
and verify the button target before adjusting its coordinates.

The installer check stops at the no-drive warning. Installation, reboot and
recovery require separate disposable VM tests. Native Wayland and real GPU
behavior also need separate validation.
