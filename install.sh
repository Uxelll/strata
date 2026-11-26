#!/usr/bin/env bash
# StrataOS 2.0 One-Command Graphical Installer Launcher (`./install.sh`).
# - Auto-enables Nix flakes on stock NixOS LiveCDs
# - Builds `strata-desktop` (bundling `disko`, `mkpasswd`, and GTK 4 wrappers)
# - Throttles Nix build parallelism according to host RAM and reclaims build-time
#   compiler cache on RAM-backed LiveCDs to prevent OOM freezes
# - Keeps the GTK 4 GUI unprivileged in the native Wayland/X11 session while
#   elevating only the headless partitioning & `nixos-install` backend automatically
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if ! command -v nix >/dev/null 2>&1; then
  echo "error: 'nix' is required to build or launch the StrataOS 2.0 installer." >&2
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

if [[ -n "${XDG_RUNTIME_DIR:-}" && -d "${XDG_RUNTIME_DIR}" && -w "${XDG_RUNTIME_DIR}" ]]; then
  LINK_DIR="${XDG_RUNTIME_DIR}/strata-installer"
  mkdir -p "$LINK_DIR"
  chmod 0700 "$LINK_DIR"
else
  LINK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/strata-installer.XXXXXX")"
  chmod 0700 "$LINK_DIR"
fi

# Throttle Nix build parallelism safely on low-RAM LiveCDs to prevent freezes
MEM_KB="$(awk '/^MemTotal:/ { print $2; exit }' /proc/meminfo 2>/dev/null || echo 8388608)"
MEM_GIB="$(( (MEM_KB + 524288) / 1048576 ))"
CPU_COUNT="$(nproc 2>/dev/null || echo 2)"
if [[ "$MEM_GIB" -le 4 ]]; then
  SAFE_JOBS="${STRATA_MAX_JOBS:-1}"
  SAFE_CORES="$(( CPU_COUNT < 2 ? CPU_COUNT : 2 ))"
  SAFE_SUBS="4"
elif [[ "$MEM_GIB" -le 8 ]]; then
  SAFE_JOBS="${STRATA_MAX_JOBS:-1}"
  SAFE_CORES="$(( CPU_COUNT < 3 ? CPU_COUNT : 3 ))"
  SAFE_SUBS="8"
else
  SAFE_JOBS="${STRATA_MAX_JOBS:-2}"
  SAFE_CORES="$(( CPU_COUNT < 6 ? CPU_COUNT : 6 ))"
  SAFE_SUBS="16"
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
if command -v strata-desktop >/dev/null 2>&1; then
  INSTALL_BIN="$(command -v strata-desktop)"
elif [[ -x "$LINK_DIR/strata-desktop/bin/strata-desktop" ]]; then
  INSTALL_BIN="$LINK_DIR/strata-desktop/bin/strata-desktop"
else
  echo ":: Preparing StrataOS 2.0 Installer (${MEM_GIB} GiB RAM; max-jobs=${SAFE_JOBS}, cores=${SAFE_CORES}, subs=${SAFE_SUBS})..." >&2
  OUT_PATH="$(
    nix --extra-experimental-features "nix-command flakes" build \
      --max-jobs "$SAFE_JOBS" \
      --cores "$SAFE_CORES" \
      --option max-substitution-jobs "$SAFE_SUBS" \
      --option eval-cache true \
      --option warn-dirty false \
      --out-link "$LINK_DIR/strata-desktop" \
      --print-out-paths \
      "path:$REPO_DIR#strata-desktop" | head -n 1
  )"
  INSTALL_BIN="$OUT_PATH/bin/strata-desktop"
  BUILT_LOCALLY=1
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
