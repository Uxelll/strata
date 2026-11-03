//! `strata` — StrataOS Unified Control Plane Binary.

use std::env;
use std::path::PathBuf;
use std::process;
use strata_cli::config::{CliConfig, FlagOverrides};
use strata_cli::doctor::cmd_doctor;
use strata_cli::installer::cmd_install;
use strata_cli::lifecycle::{
    cmd_clean, cmd_passwd, cmd_rebuild, cmd_rollback, cmd_settings, cmd_status, cmd_update,
};
use strata_cli::snapshot::cmd_snapshot;
use strata_cli::state::{
    cmd_display, cmd_feature, cmd_persist, cmd_pkg, cmd_profile, cmd_setup, cmd_ssh,
};
use strata_cli::term::ColorMode;
use strata_cli::theme::cmd_theme;
use strata_cli::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE, VERSION};

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let code = run(&raw_args);
    process::exit(code);
}

fn run(raw_args: &[String]) -> i32 {
    let mut flags = FlagOverrides::default();
    let mut sub_args: Vec<String> = Vec::new();
    let mut show_help = false;
    let mut show_version = false;
    let mut after_sep = false;

    let mut i = 0;
    while i < raw_args.len() {
        let arg = &raw_args[i];
        if after_sep {
            sub_args.push(arg.clone());
            i += 1;
            continue;
        }
        match arg.as_str() {
            "--" => {
                after_sep = true;
                sub_args.push("--".into());
                i += 1;
            }
            "--help" | "-h" => {
                show_help = true;
                i += 1;
            }
            "--version" | "-V" => {
                show_version = true;
                i += 1;
            }
            "--json" => {
                flags.json = Some(true);
                i += 1;
            }
            "--dry-run" => {
                flags.dry_run = Some(true);
                i += 1;
            }
            "--verbose" | "-v" => {
                flags.verbose = Some(true);
                i += 1;
            }
            "--quiet" | "-q" => {
                flags.quiet = Some(true);
                i += 1;
            }
            "--yes" | "-y" => {
                flags.yes = Some(true);
                i += 1;
            }
            "--no-color" => {
                flags.color = Some(ColorMode::Never);
                i += 1;
            }
            "--color" if i + 1 < raw_args.len() => {
                if let Some(cm) = ColorMode::parse(&raw_args[i + 1]) {
                    flags.color = Some(cm);
                }
                i += 2;
            }
            s if s.starts_with("--color=") => {
                if let Some(cm) = ColorMode::parse(&s["--color=".len()..]) {
                    flags.color = Some(cm);
                }
                i += 1;
            }
            "--flake" if i + 1 < raw_args.len() => {
                flags.flake_dir = Some(PathBuf::from(&raw_args[i + 1]));
                i += 2;
            }
            "--manifest" if i + 1 < raw_args.len() => {
                flags.manifest_path = Some(PathBuf::from(&raw_args[i + 1]));
                i += 2;
            }
            "--persist-root" if i + 1 < raw_args.len() => {
                flags.persist_root = Some(PathBuf::from(&raw_args[i + 1]));
                i += 2;
            }
            "--lock-file" if i + 1 < raw_args.len() => {
                flags.lock_file = Some(PathBuf::from(&raw_args[i + 1]));
                i += 2;
            }
            "--config" if i + 1 < raw_args.len() => {
                flags.config_file = Some(PathBuf::from(&raw_args[i + 1]));
                i += 2;
            }
            _ => {
                sub_args.push(arg.clone());
                i += 1;
            }
        }
    }

    if show_version {
        println!("strata {}", VERSION);
        return EXIT_OK;
    }

    if show_help && sub_args.is_empty() {
        print_help();
        return EXIT_OK;
    }

    let cfg = match CliConfig::resolve(&flags) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {}", e);
            return EXIT_FAILURE;
        }
    };

    let Some(cmd) = sub_args.first().map(|s| s.as_str()) else {
        print_help();
        return EXIT_OK;
    };
    let rest = &sub_args[1..];

    if show_help {
        print_subcommand_help(cmd);
        return EXIT_OK;
    }

    match cmd {
        "help" => {
            if let Some(target) = rest.first() {
                print_subcommand_help(target);
            } else {
                print_help();
            }
            EXIT_OK
        }
        "version" => {
            println!("strata {}", VERSION);
            EXIT_OK
        }
        "status" => cmd_status(&cfg),
        "rebuild" | "switch" => cmd_rebuild(&cfg, rest, false),
        "boot" => cmd_rebuild(&cfg, rest, true),
        "update" => cmd_update(&cfg, rest),
        "rollback" => cmd_rollback(&cfg, rest),
        "clean" | "gc" => cmd_clean(&cfg, rest),
        "doctor" => cmd_doctor(&cfg, rest, false),
        "audit" => cmd_doctor(&cfg, rest, true),
        "config" => {
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("show");
            if sub != "show" && !sub.starts_with('-') {
                cfg.printer().error(&format!(
                    "unknown config subcommand '{}'. Expected: show",
                    sub
                ));
                return EXIT_USAGE;
            }
            let show_origin = rest.iter().any(|a| a == "--origin");
            cfg.print_show(show_origin);
            EXIT_OK
        }
        "pkg" => cmd_pkg(&cfg, rest),
        "persist" => cmd_persist(&cfg, rest),
        "feature" => cmd_feature(&cfg, rest),
        "profile" => cmd_profile(&cfg, rest),
        "ssh" => cmd_ssh(&cfg, rest),
        "display" => cmd_display(&cfg, rest),
        "snapshot" => cmd_snapshot(&cfg, rest),
        "theme" => cmd_theme(&cfg, rest),
        "setup" => cmd_setup(&cfg, rest),
        "settings" | "edit" => cmd_settings(&cfg),
        "passwd" => cmd_passwd(&cfg, rest),
        "install" => cmd_install(&cfg, rest),
        _ => {
            cfg.printer().error(&format!(
                "unknown command '{}'. Run 'strata --help' for usage.",
                cmd
            ));
            EXIT_USAGE
        }
    }
}

fn print_help() {
    println!(
        "strata {version} — StrataOS Declarative Control Plane & System Manager

USAGE:
  strata [GLOBAL OPTIONS] <COMMAND> [ARGS...]

LIFECYCLE COMMANDS:
  status                 Display active OS profile, palette, generation, and manifest status
  rebuild [--ask]        Validate manifest and activate a new system generation
  boot [--ask]           Build and stage a system generation for the next reboot
  update [--commit]      Update flake.lock inputs with backup rotation and diff summary
  rollback [GEN]         Atomically roll back to the previous or specified generation
  clean [--keep N]       Prune old generations (always preserving current) and collect garbage

DECLARATIVE STATE COMMANDS:
  pkg <list|add|remove>          Manage declarative system packages in manifest.json
  persist <status|add|remove>    Manage selective /persist bind mounts and user paths
  feature <list|enable|disable>  Toggle OS subsystems (gaming, containers, flatpak, printing, bluetooth, shell)
  profile <show|set>             Inspect or switch hardware profile (desktop, laptop, gaming, workstation, server, powersave)
  ssh <list|enable|disable|...>  Manage OpenSSH server and authorized public keys
  display <list|set-monitor|...> Manage declarative Wayland monitor topology and VRR
  theme <list|current|apply|...> Switch WCAG-verified multi-toolkit palettes
  snapshot <list|create|prune>   Manage read-only Btrfs snapshots in /persist/.snapshots
  setup                          Initialize or update manifest.json declaratively
  settings                       Edit manifest.json in $EDITOR with transactional validation
  passwd [USER]                  Update persistent yescrypt password hash in /persist/secrets

DIAGNOSTICS & CONFIGURATION:
  doctor [--check] [--suggest]   Run comprehensive system health and hardware alignment checks
  audit [--strict]               Audit stateless ephemeral root, secret modes, and $HOME drift
  config show [--origin]         Inspect effective CLI configuration and layer provenance

GLOBAL OPTIONS:
  --flake <DIR>          Override flake directory (default: /persist/etc/nixos)
  --manifest <FILE>      Override manifest path (default: <flake>/manifest.json)
  --persist-root <DIR>   Override persistent storage root (default: /persist)
  --lock-file <FILE>     Override concurrency lock file (default: /run/lock/strata.lock)
  --config <FILE>        Override user config file ($XDG_CONFIG_HOME/strata/config.yaml)
  --json                 Emit machine-readable JSON output
  --dry-run              Preview mutations and commands without modifying state
  --yes, -y              Assume yes for interactive confirmation prompts
  --color <MODE>         Color output policy: auto, always, never (respects NO_COLOR)
  --no-color             Disable ANSI color sequences
  --verbose, -v          Enable verbose diagnostic logging
  --quiet, -q            Suppress informational banners
  --version, -V          Print version information
  --help, -h             Print help information",
        version = VERSION
    );
}

fn print_subcommand_help(cmd: &str) {
    match cmd {
        "rebuild" | "switch" | "boot" => println!(
            "strata {cmd} — Build and activate StrataOS system configuration

USAGE:
  strata {cmd} [--ask] [--boot] [--dry-run] [-- <EXTRA_NIXOS_REBUILD_ARGS>]"
        ),
        "clean" | "gc" => println!(
            "strata clean — Prune old generations and run Nix store garbage collection

USAGE:
  strata clean [--keep <N> | --keep-since <DURATION>] [--optimise] [--dry-run]"
        ),
        "doctor" | "audit" => println!(
            "strata {cmd} — System diagnostics, stateless drift auditing, and hardware alignment

USAGE:
  strata {cmd} [--check] [--suggest] [--strict] [--json]"
        ),
        "pkg" => println!(
            "strata pkg — Manage declarative extraPackages in manifest.json

USAGE:
  strata pkg list [--json]
  strata pkg add <PACKAGE...>
  strata pkg remove <PACKAGE...>"
        ),
        "persist" => println!(
            "strata persist — Manage selective persistence paths on /persist

USAGE:
  strata persist status [--json]
  strata persist add [--system|--user] [--file] <PATH>
  strata persist remove [--system|--user] [--file] <PATH>"
        ),
        _ => print_help(),
    }
}
