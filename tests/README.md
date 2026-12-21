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

## GitHub Actions

PRs and default-branch pushes run all 11 x86-64 checks. The application job
also exercises `install.sh` against the built desktop. A parallel validation
job lints the workflow, runs fast checks, checks package invalidation in a
temporary copy, and evaluates both ARM64 system derivations without building
or booting them. The ISO profile evaluates the image definition only.

Use **Actions → Strata → Run workflow** and uncheck **Build and upload the
Origin image after testing** to run the extended suite without image packaging.
Manual and version-tag runs exercise the graphical workflows and boot the
stateless QEMU guest twice. The graphical tests run as an unprivileged user
inside a separate guest so Bubblewrap can isolate the display without changing
the hosted runner's security settings. Failed runs retain screenshots for one
day. Only version-tag pushes can publish, after all checks pass.

Reproduce the additional checks on Linux from the repository root:

```bash
nix shell --no-update-lock-file .#nixosConfigurations.strata-origin-iso.pkgs.actionlint -c actionlint
bash tests/package-inputs.sh
bash tests/launcher.sh "$(nix build --no-link --print-out-paths .#strata-desktop)"
nix build --no-link -L .#vm-test-ui
nix build --no-link -L .#vm-test-stateless
```

The launcher test needs `jq` and an unprivileged user. The VM test needs KVM.
The package test compares Nix output paths, so it checks dependency tracking
without compiling the modified fixtures.

## End-to-end Origin installation

Image-producing runs reconstruct the uploaded ISO, verify its SHA-256 checksums
and test both plain and encrypted installs on separate KVM runners. Publishing
waits for both. The tests use the same `exec-install` helper as the GUI; the
isolated graphical suite covers navigation and toggles separately.

To reproduce from the repository root on x86-64 Linux, use an unprivileged
account with KVM, network access for Nix substitutes, and room for a disposable
40 GiB sparse disk under `artifacts/`:

```bash
nix build .#origin-iso
nix develop -c python3 tests/install-vm.py result/iso/*.iso plain
nix develop -c python3 tests/install-vm.py result/iso/*.iso luks
```

The driver accepts only a regular ISO and a mode. It creates private UEFI
variables and a new random disk identifier, then presents the guest script
on a separate read-only disk. Never run `install-guest.sh` directly. After
installation, the VM boots twice with the ISO removed. The test logs into a
text console, checks storage and a default route, distinguishes transient
from persistent state, and restores a deleted file from a read-only snapshot.
It does not test a full generation rollback or access to a public website.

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

## Short Origin GNOME feedback loops

Run these inside `nix develop` on x86_64 Linux with KVM. Use an unprivileged
account. Allow 8 GiB guest RAM during installation, 4 GiB during replay and
disk space for two copies of the installed system plus a memory snapshot.
Btrfs or XFS with reflinks makes private copies much faster.

| Command | What it exercises |
| --- | --- |
| `just vm-fast` | Evaluate the Origin GNOME system derivation and assertions offline. No build or VM. |
| `just vm-install` | Build or reuse the current full ISO, reject an invalid plan, install GNOME on a new plain disk, log in graphically twice and test recovery. Creates the local baseline. |
| `just vm-smoke` | Cold boot a copy of the first shutdown, log in graphically and rerun the second boot checks. |
| `just vm-resume` | Build and activate current Origin GNOME changes on a private copy of the running guest. Run desktop, helper, GNOME, network and recovery checks. |
| `just vm-lite` | Build `.#origin-iso-lite` and complete an actual network installation in the documented 6 GiB UEFI VM, then cold-boot the target twice. |
| `just vm-disk-replace` | Replace a virtual target disk with another disk that reuses the same device number during preflight; assert Disko is never invoked and the replacement stays byte-for-byte unchanged. |

Run `just vm-install` once to create the installed disk. Then use
`just vm-resume` after edits. Nix includes changes to tracked files without
a commit. New files must be added to Git to enter the flake. The first run
after a host reboot, QEMU update or guest protocol change refreshes the
memory checkpoint by booting the cached disk. It does not reinstall.

Resume builds the same system as `vm-fast`, sends only missing Nix store
paths on a read-only virtual disk, and runs `switch-to-configuration test`
inside the disposable guest. Look for `STRATA ACTIVE` and the executable
paths in the log. The desktop self-test and a rejected helper request run
as the normal guest user. These checks cover startup and configuration.
Use `just test-ui` for graphical interactions. The existing session and
kernel stay running, so use `vm-install` to verify boot, login, partitioning
or installer changes. `vm-smoke` checks the original installation and still
requires a matching source tree.

Keep `artifacts/vm-gnome` private. It contains test credentials, guest
memory, installed disks and a Nix result link. Remove it only when no test
is running. The plain and LUKS release commands above remain separate.
