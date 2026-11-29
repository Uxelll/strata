#!/usr/bin/env bash
# StrataOS Origin One-Command Graphical Installer Launcher (`./install.sh`).
# - Auto-enables Nix flakes on stock NixOS LiveCDs
# - Launches the StrataOS Origin Installer by default (`STRATA_EDITION=origin`;
#   override with `STRATA_EDITION=standard` for the full autonomous workstation suite)
# - Builds or reuses `strata-desktop` (Native GPUI 0.2.2 Control Center & Installer
#   bundling `disko`, `mkpasswd`, and `strata-priv-helper` with identical store hash
#   to `nixosConfigurations.strata` so `nixos-install` never recompiles it)
# - Scales Nix build parallelism safely according to host RAM and reclaims build-time
#   cache on RAM-backed LiveCDs only when store headroom is low
# - Keeps the GPUI interface unprivileged in the native Wayland/X11 session while
#   elevating only the headless partitioning & `nixos-install` backend automatically
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if ! command -v nix >/dev/null 2>&1; then
  echo "error: 'nix' is required to build or launch the StrataOS Origin installer." >&2
  exit 1
fi

# If invoked via `sudo ./install.sh`, recover Wayland/X11 session variables when stripped.
if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" && -z "${WAYLAND_DISPLAY:-}" && -z "${DISPLAY:-}" ]]; then
  SUDO_UID_VAL="$(id -u "$SUDO_USER" 2>/dev/null || true)"
  if [[ -n "$SUDO_UID_VAL" && -d "/run/user/$SUDO_UID_VAL" ]]; then
    export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$SUDO_UID_VAL}"
    for sock in "/run/user/$SUDO_UID_VAL"/wayland-*; do
      if [[ -S "$sock" ]]; then
        export WAYLAND_DISPLAY
        WAYLAND_DISPLAY="$(basename "$sock")"
        break
      fi
    done
  fi
fi

if [[ "${STRATA_SELF_TEST:-0}" != "1" && -z "${WAYLAND_DISPLAY:-}" && -z "${DISPLAY:-}" ]]; then
  echo "error: no Wayland or X11 display server detected (WAYLAND_DISPLAY / DISPLAY unset)." >&2
  echo "Run ./install.sh directly from your graphical LiveCD session (without sudo)." >&2
  exit 1
fi

export NIX_CONFIG="${NIX_CONFIG:+$NIX_CONFIG$'\n'}extra-experimental-features = nix-command flakes"
export STRATA_FLAKE_DIR="${STRATA_FLAKE_DIR:-$REPO_DIR}"
export STRATA_INSTALLER_MODE="1"
export STRATA_EDITION="${STRATA_EDITION:-origin}"

# Use a deterministic cache directory for the GC-root out-link so repeated runs
# (including via `sudo ./install.sh`) reuse the store path instead of leaking temp dirs.
if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
  LINK_DIR="/var/cache/strata-installer"
  mkdir -p "$LINK_DIR"
  chmod 0755 "$LINK_DIR"
elif [[ -n "${XDG_CACHE_HOME:-}" ]]; then
  LINK_DIR="${XDG_CACHE_HOME}/strata-installer"
  mkdir -p "$LINK_DIR"
  chmod 0700 "$LINK_DIR"
elif [[ -n "${HOME:-}" && -d "${HOME}" && -w "${HOME}" ]]; then
  LINK_DIR="${HOME}/.cache/strata-installer"
  mkdir -p "$LINK_DIR"
  chmod 0700 "$LINK_DIR"
else
  LINK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/strata-installer.XXXXXX")"
  chmod 0700 "$LINK_DIR"
fi

# Scale Nix parallelism safely according to host RAM while maximizing CPU utilization.
MEM_KB="$(awk '/^MemTotal:/ { print $2; exit }' /proc/meminfo 2>/dev/null || echo 8388608)"
MEM_GIB="$(( (MEM_KB + 524288) / 1048576 ))"
CPU_COUNT="$(nproc 2>/dev/null || echo 2)"
if [[ "$MEM_GIB" -le 4 ]]; then
  SAFE_JOBS="${STRATA_MAX_JOBS:-1}"
  SAFE_CORES="$(( CPU_COUNT < 2 ? CPU_COUNT : 2 ))"
  SAFE_SUBS="6"
  HTTP_CONNS="16"
elif [[ "$MEM_GIB" -le 8 ]]; then
  SAFE_JOBS="${STRATA_MAX_JOBS:-1}"
  SAFE_CORES="$(( CPU_COUNT < 4 ? CPU_COUNT : 4 ))"
  SAFE_SUBS="12"
  HTTP_CONNS="24"
elif [[ "$MEM_GIB" -le 16 ]]; then
  SAFE_JOBS="${STRATA_MAX_JOBS:-2}"
  SAFE_CORES="$(( CPU_COUNT < 8 ? CPU_COUNT : 8 ))"
  SAFE_SUBS="24"
  HTTP_CONNS="48"
else
  HALF_CPUS="$(( CPU_COUNT / 2 ))"
  if [[ "$HALF_CPUS" -lt 2 ]]; then
    HALF_CPUS="2"
  elif [[ "$HALF_CPUS" -gt 6 ]]; then
    HALF_CPUS="6"
  fi
  SAFE_JOBS="${STRATA_MAX_JOBS:-$HALF_CPUS}"
  SAFE_CORES="$(( CPU_COUNT < 12 ? CPU_COUNT : 12 ))"
  SAFE_SUBS="32"
  HTTP_CONNS="64"
fi
SAFE_CORES="${STRATA_BUILD_CORES:-$SAFE_CORES}"

IS_LIVE_CD=0
if awk '$2 == "/nix/.rw-store" || $2 == "/nix/.ro-store" || $2 == "/iso" { found=1 } END { exit(found ? 0 : 1) }' /proc/mounts 2>/dev/null; then
  IS_LIVE_CD=1
elif [[ ! -d /persist/etc/nixos ]] && awk '$2 == "/" && ($3 == "tmpfs" || $3 == "overlay") { found=1 } END { exit(found ? 0 : 1) }' /proc/mounts 2>/dev/null; then
  IS_LIVE_CD=1
fi

INSTALL_BIN=""
BUILT_LOCALLY=0

# On StrataOS Live ISO or installed systems where `strata-desktop` is preinstalled
# and matches the bundled flake (or when explicitly requested), launch immediately.
if [[ "${STRATA_FORCE_REBUILD:-0}" != "1" ]] && command -v strata-desktop >/dev/null 2>&1; then
  if [[ "$REPO_DIR" == "/etc/strata/flake" || "$REPO_DIR" == /nix/store/* || "${STRATA_USE_SYSTEM_BIN:-0}" == "1" ]]; then
    INSTALL_BIN="$(command -v strata-desktop)"
  fi
fi

if [[ -z "$INSTALL_BIN" ]]; then
  # Choose `git+file://` on clean Git repositories to avoid copying untracked `target/`
  # build artifacts into `/nix/store`; fall back to `path:` when dirty or non-Git.
  FLAKE_URI="path:${REPO_DIR}#strata-desktop"
  if [[ -d "$REPO_DIR/.git" ]] && command -v git >/dev/null 2>&1; then
    if git -c "safe.directory=$REPO_DIR" -C "$REPO_DIR" status --porcelain --untracked-files=no 2>/dev/null | grep -q .; then
      FLAKE_URI="path:${REPO_DIR}#strata-desktop"
    elif [[ ! -d "$REPO_DIR/target" ]] || ! git -c "safe.directory=$REPO_DIR" -C "$REPO_DIR" status --porcelain 2>/dev/null | grep -q .; then
      FLAKE_URI="git+file://${REPO_DIR}#strata-desktop"
    fi
  fi

  START_TS="$(date +%s)"
  echo ":: Preparing StrataOS Origin Installer [edition=${STRATA_EDITION}] (${MEM_GIB} GiB RAM; jobs=${SAFE_JOBS}, cores=${SAFE_CORES}, subs=${SAFE_SUBS})..." >&2
  OUT_PATH="$(
    nix --extra-experimental-features "nix-command flakes" build \
      --max-jobs "$SAFE_JOBS" \
      --cores "$SAFE_CORES" \
      --option max-substitution-jobs "$SAFE_SUBS" \
      --option http-connections "$HTTP_CONNS" \
      --option eval-cache true \
      --option substitute true \
      --option fallback true \
      --option warn-dirty false \
      --out-link "$LINK_DIR/strata-desktop" \
      --print-out-paths \
      "$FLAKE_URI" | head -n 1
  )"
  INSTALL_BIN="$OUT_PATH/bin/strata-desktop"
  BUILT_LOCALLY=1
  END_TS="$(date +%s)"
  echo ":: Installer ready in $((END_TS - START_TS))s ($INSTALL_BIN)." >&2
fi

# On RAM-backed LiveCDs, reclaim unreferenced build-time compilers only when store headroom is low.
if [[ "$BUILT_LOCALLY" -eq 1 && "$IS_LIVE_CD" -eq 1 && "${STRATA_SKIP_LIVE_GC:-0}" != "1" ]]; then
  FREE_TARGET="/nix"
  if [[ -d /nix/.rw-store ]]; then
    FREE_TARGET="/nix/.rw-store"
  fi
  AVAIL_MIB="$(df -Pm "$FREE_TARGET" 2>/dev/null | awk 'NR==2 { print $4 }' || echo 4096)"
  if [[ "$AVAIL_MIB" -lt 2048 ]]; then
    echo ":: Low LiveCD store headroom (${AVAIL_MIB} MiB free); reclaiming build-time cache..." >&2
    nix-store --gc >/dev/null 2>&1 || true
  fi
fi

exec "$INSTALL_BIN" "$@"
