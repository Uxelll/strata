//! `strata-install` — StrataOS Standalone Installer Binary.

use std::env;
use std::path::PathBuf;
use std::process;
use strata_cli::config::{CliConfig, FlagOverrides};
use strata_cli::installer::{cmd_install, print_install_help};
use strata_cli::term::ColorMode;
use strata_cli::{EXIT_FAILURE, EXIT_OK, VERSION};

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let mut flags = FlagOverrides::default();
    let mut pass_args: Vec<String> = Vec::new();

    let mut i = 0;
    while i < raw_args.len() {
        match raw_args[i].as_str() {
            "--version" | "-V" => {
                println!("strata-install {}", VERSION);
                process::exit(EXIT_OK);
            }
            "--help" | "-h" => {
                print_install_help();
                process::exit(EXIT_OK);
            }
            "--json" => {
                flags.json = Some(true);
                i += 1;
            }
            "--dry-run" => {
                flags.dry_run = Some(true);
                pass_args.push("--dry-run".into());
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
            "--flake" if i + 1 < raw_args.len() => {
                flags.flake_dir = Some(PathBuf::from(&raw_args[i + 1]));
                i += 2;
            }
            other => {
                pass_args.push(other.to_string());
                i += 1;
            }
        }
    }

    let cfg = match CliConfig::resolve(&flags) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {}", e);
            process::exit(EXIT_FAILURE);
        }
    };

    process::exit(cmd_install(&cfg, &pass_args));
}
