#!/usr/bin/env bash
# Generates man pages (strata.1, strata-install.1, strata-theme.1) and shell completions
# (Bash, Zsh, Fish) from scripts/spec.tsv.
set -euo pipefail

SPEC_FILE="${1:-scripts/spec.tsv}"
OUT_DIR="${2:-build/assets}"

mkdir -p "$OUT_DIR/man/man1"
mkdir -p "$OUT_DIR/completions/bash"
mkdir -p "$OUT_DIR/completions/zsh"
mkdir -p "$OUT_DIR/completions/fish"

# 1. Generate strata.1 man page
{
  cat <<'EOF'
.TH STRATA 1 "2026-11-04" "StrataOS 2.0.0" "StrataOS System Manager Manual"
.SH NAME
strata \- StrataOS declarative control plane, transactional state mutator, and diagnostics suite
.SH SYNOPSIS
.B strata
[\fIGLOBAL OPTIONS\fR] \fICOMMAND\fR [\fIARGS...\fR]
.SH DESCRIPTION
\fBstrata\fR is the unified native Rust control plane for StrataOS. It manages system generations,
transactional Schema v2 manifest mutations (\fBpkg\fR, \fBpersist\fR, \fBfeature\fR, \fBprofile\fR,
\fBssh\fR, \fBdisplay\fR, \fBtheme\fR), read-only Btrfs snapshots of \fI/persist\fR, and stateless
drift auditing (\fBdoctor\fR, \fBaudit\fR).
.SH GLOBAL OPTIONS
EOF
  while IFS=$'\t' read -r kind _cmd name arg desc; do
    [[ "$kind" == "global" ]] || continue
    if [[ "$arg" != "-" ]]; then
      printf '.TP\n.B %s %s\n%s\n' "$name" "$arg" "$desc"
    else
      printf '.TP\n.B %s\n%s\n' "$name" "$desc"
    fi
  done < "$SPEC_FILE"

  printf '.SH COMMANDS\n'
  while IFS=$'\t' read -r kind cmd _name arg desc; do
    [[ "$kind" == "sub" ]] || continue
    if [[ "$arg" != "-" ]]; then
      printf '.TP\n.B %s %s\n%s\n' "$cmd" "$arg" "$desc"
    else
      printf '.TP\n.B %s\n%s\n' "$cmd" "$desc"
    fi
  done < "$SPEC_FILE"

  cat <<'EOF'
.SH EXIT STATUS
.TP
.B 0
Success.
.TP
.B 1
General operational or validation failure.
.TP
.B 2
Invalid command-line arguments or usage error.
.TP
.B 4
Another strata operation holds the concurrency lock (/run/lock/strata.lock).
.TP
.B 130
Operation cancelled by user.
EOF
} > "$OUT_DIR/man/man1/strata.1"

# 2. Generate strata-install.1 man page
cat <<'EOF' > "$OUT_DIR/man/man1/strata-install.1"
.TH STRATA-INSTALL 1 "2026-11-04" "StrataOS 2.0.0" "StrataOS Installer Manual"
.SH NAME
strata-install \- StrataOS interactive TUI and unattended preseed installer
.SH SYNOPSIS
.B strata-install
[\fB\-\-preseed\fR \fIFILE\fR] [\fB\-\-root\fR \fIDIR\fR] [\fB\-\-validate\-only\fR] [\fB\-\-dry\-run\fR] [\fB\-\-json\fR]
.SH DESCRIPTION
\fBstrata-install\fR provisions a target whole-disk block device using Disko (GPT + 1G ESP +
optional LUKS2 + Btrfs subvolumes for \fI/nix\fR, \fI/persist\fR, and \fI/persist/.snapshots\fR),
writes isolated 0600 password hashes to \fI/persist/secrets\fR, and installs the StrataOS closure.
EOF

# 3. Generate strata-theme.1 man page
cat <<'EOF' > "$OUT_DIR/man/man1/strata-theme.1"
.TH STRATA-THEME 1 "2026-11-04" "StrataOS 2.0.0" "StrataOS Theme Engine Manual"
.SH NAME
strata-theme \- StrataOS WCAG-verified multi-toolkit runtime theme switcher
.SH SYNOPSIS
.B strata-theme
<\fBlist\fR|\fBcurrent\fR|\fBpreview\fR|\fBapply\fR> [\fIPALETTE\fR] [\fB\-\-persist\fR] [\fB\-\-json\fR]
.SH DESCRIPTION
\fBstrata-theme\fR switches active color schemes across KDE Plasma 6, GTK 3/4, Kitty, btop,
and Neovim using StrataOS's 7 WCAG 2.1 AA/AAA verified palettes.
EOF

# 4. Generate Bash completion
SUBS="$(awk -F'\t' '$1 == "sub" { printf "%s ", $2 }' "$SPEC_FILE")"
FLAGS="$(awk -F'\t' '$1 == "global" { printf "%s ", $3 }' "$SPEC_FILE")"

cat <<EOF > "$OUT_DIR/completions/bash/strata"
_strata_completions() {
  local cur prev subcommands flags
  COMPREPLY=()
  cur="\${COMP_WORDS[COMP_CWORD]}"
  prev="\${COMP_WORDS[COMP_CWORD-1]}"
  subcommands="${SUBS}"
  flags="${FLAGS}"

  case "\$prev" in
    profile)
      COMPREPLY=( \$(compgen -W "show set desktop laptop gaming workstation server powersave" -- "\$cur") )
      return 0
      ;;
    theme)
      COMPREPLY=( \$(compgen -W "list current preview apply obsidian-cyan nordic-aurora carbon-violet evergreen-mist titanium-amber alabaster-ink solar-parchment" -- "\$cur") )
      return 0
      ;;
    feature)
      COMPREPLY=( \$(compgen -W "list enable disable gaming containers flatpak printing bluetooth shell" -- "\$cur") )
      return 0
      ;;
  esac

  if [[ "\$cur" == -* ]]; then
    COMPREPLY=( \$(compgen -W "\$flags" -- "\$cur") )
  else
    COMPREPLY=( \$(compgen -W "\$subcommands" -- "\$cur") )
  fi
}
complete -F _strata_completions strata
EOF

# 5. Generate Zsh completion
{
  printf '#compdef strata\n_strata() {\n  local -a subcommands\n  subcommands=(\n'
  while IFS=$'\t' read -r kind cmd _name _arg desc; do
    [[ "$kind" == "sub" ]] || continue
    printf "    '%s:%s'\n" "$cmd" "$desc"
  done < "$SPEC_FILE"
  printf '  )\n  _describe "subcommand" subcommands\n}\n_strata "$@"\n'
} > "$OUT_DIR/completions/zsh/_strata"

# 6. Generate Fish completion
{
  printf '# Fish completions for strata\n'
  while IFS=$'\t' read -r kind cmd name _arg desc; do
    if [[ "$kind" == "sub" ]]; then
      printf "complete -c strata -f -n '__fish_use_subcommand' -a '%s' -d '%s'\n" "$cmd" "$desc"
    elif [[ "$kind" == "global" ]]; then
      flag="${name#--}"
      printf "complete -c strata -l '%s' -d '%s'\n" "$flag" "$desc"
    fi
  done < "$SPEC_FILE"
} > "$OUT_DIR/completions/fish/strata.fish"
