//! StrataOS Installer Engine (`strata-install`): Interactive TUI Wizard & Unattended Preseed
//! Provisioner with Live-Media/Ventoy Protection, Hardware Auto-Detection, Secret Isolation,
//! and Bounded Retry Installation.

use crate::config::CliConfig;
use crate::doctor::{detect_battery, detect_live_gpus};
use crate::json::JsonValue;
use crate::schema::{normalize_to_v2, validate_manifest, validate_preseed};
use crate::term::{confirm, prompt_line};
use crate::{EXIT_CANCELLED, EXIT_FAILURE, EXIT_OK};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct LuksKeyGuard {
    path: PathBuf,
}

impl Drop for LuksKeyGuard {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = fs::write(&self.path, vec![0u8; 64]);
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub fn pci_bdf_to_decimal_bus_id(bdf: &str) -> Option<String> {
    // Accepts "0000:01:00.0" or "01:00.0" -> "PCI:1:0:0"
    let trimmed = bdf.trim();
    let without_domain = if trimmed.matches(':').count() == 2 {
        trimmed.split_once(':')?.1
    } else {
        trimmed
    };
    let (bus_hex, dev_fn) = without_domain.split_once(':')?;
    let (dev_hex, fn_hex) = dev_fn.split_once('.')?;
    let bus = u32::from_str_radix(bus_hex, 16).ok()?;
    let dev = u32::from_str_radix(dev_hex, 16).ok()?;
    let func = u32::from_str_radix(fn_hex, 16).ok()?;
    Some(format!("PCI:{}:{}:{}", bus, dev, func))
}

pub fn is_whole_disk_path(disk: &str) -> bool {
    if !disk.starts_with("/dev/") || disk.len() <= 5 || disk.contains("..") {
        return false;
    }
    let name = &disk[5..];
    if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("dm-") || name.starts_with("sr") {
        return false;
    }
    // Reject nvme0n1p1 / mmcblk0p1 partitions
    if (name.starts_with("nvme") || name.starts_with("mmcblk")) && name.contains('p') {
        let after_n = name.rsplit_once('p').map(|(_, s)| s).unwrap_or("");
        if !after_n.is_empty() && after_n.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    // Reject sda1 / vda2 partitions
    if (name.starts_with("sd") || name.starts_with("vd") || name.starts_with("hd") || name.starts_with("xvd"))
        && name.bytes().last().map(|b| b.is_ascii_digit()).unwrap_or(false)
    {
        return false;
    }
    true
}

pub fn is_live_or_backing_disk(disk: &str, mounts_content: &str) -> bool {
    let protected_mounts = ["/", "/iso", "/nix/.ro-store", "/run/archiso/bootmnt", "/Ventoy"];
    for line in mounts_content.lines() {
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mp) = parts.next() else { continue };
        if protected_mounts.contains(&mp) && (dev == disk || dev.starts_with(disk)) {
            return true;
        }
    }
    false
}

pub fn sanitize_manifest_for_target(preseed_or_v2: &JsonValue) -> JsonValue {
    let mut clean = normalize_to_v2(preseed_or_v2);
    clean.remove("password");
    clean.remove("passwordHash");
    if let Some(storage) = clean.get_mut("storage") {
        storage.remove("luksKeyFile");
    }
    clean.remove("luksKeyFile");
    clean
}

pub fn cmd_install(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let mut preseed_path: Option<PathBuf> = env::var("STRATA_PRESEED")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut target_root = env::var("STRATA_INSTALL_ROOT")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/mnt"));
    let mut validate_only = false;
    let mut dry_run = cfg.dry_run.value;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--preseed" if i + 1 < args.len() => {
                preseed_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--root" | "--target-root" if i + 1 < args.len() => {
                target_root = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--validate-only" => {
                validate_only = true;
                i += 1;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            "--help" | "-h" => {
                print_install_help();
                return EXIT_OK;
            }
            _ => i += 1,
        }
    }

    let raw_doc = if let Some(ps_path) = &preseed_path {
        let Ok(raw) = fs::read_to_string(ps_path) else {
            p.error(&format!(
                "failed to read preseed file {}",
                ps_path.display()
            ));
            return EXIT_FAILURE;
        };
        let Ok(parsed) = JsonValue::parse(&raw) else {
            p.error(&format!("invalid JSON in preseed file {}", ps_path.display()));
            return EXIT_FAILURE;
        };
        if let Err(errs) = validate_preseed(&parsed) {
            p.error("preseed validation failed:");
            for e in errs {
                eprintln!("  - {}", e);
            }
            return EXIT_FAILURE;
        }
        parsed
    } else {
        match run_interactive_wizard(cfg) {
            Ok(doc) => doc,
            Err(rc) => return rc,
        }
    };

    let clean_manifest = sanitize_manifest_for_target(&raw_doc);
    if let Err(errs) = validate_manifest(&clean_manifest) {
        p.error("normalized manifest failed Schema v2 validation:");
        for e in errs {
            eprintln!("  - {}", e);
        }
        return EXIT_FAILURE;
    }

    let disk = clean_manifest
        .get_path(&["storage", "disk"])
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !is_whole_disk_path(disk) {
        p.error(&format!(
            "target disk '{}' must be a whole-disk block device (not a partition or loop device)",
            disk
        ));
        return EXIT_FAILURE;
    }

    let mounts_content = fs::read_to_string("/proc/mounts").unwrap_or_default();
    if !validate_only && !dry_run && is_live_or_backing_disk(disk, &mounts_content) {
        p.error(&format!(
            "safety guard triggered: '{}' backs the running system or live media",
            disk
        ));
        return EXIT_FAILURE;
    }

    if validate_only {
        if cfg.json.value {
            println!("{}", clean_manifest.to_string_pretty());
        } else {
            p.ok("Preseed and target manifest validated (Schema v2).");
        }
        return EXIT_OK;
    }

    let luks_guard = LuksKeyGuard {
        path: env::temp_dir().join(format!("strata-luks-{}.key", std::process::id())),
    };

    let username = clean_manifest
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("user");
    let passwd_hash = raw_doc
        .get("passwordHash")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "!".to_string());

    if dry_run {
        // Materialize the staging layout under target_root if target_root is a custom staging path
        let staged_etc = target_root.join("persist/etc/nixos");
        let staged_secrets = target_root.join("persist/secrets");
        if target_root != Path::new("/mnt") {
            let _ = fs::create_dir_all(&staged_etc);
            let _ = fs::create_dir_all(&staged_secrets);
            let _ = fs::set_permissions(&staged_secrets, fs::Permissions::from_mode(0o700));
            let pw_file = staged_secrets.join(format!("{}.passwd", username));
            let _ = fs::write(&pw_file, format!("{}\n", passwd_hash));
            let _ = fs::set_permissions(&pw_file, fs::Permissions::from_mode(0o600));
            let mf_file = staged_etc.join("manifest.json");
            let _ = fs::write(&mf_file, format!("{}\n", clean_manifest.to_string_pretty()));
            let _ = fs::set_permissions(&mf_file, fs::Permissions::from_mode(0o644));
        }

        if cfg.json.value {
            let out = JsonValue::Object(vec![
                ("status".into(), JsonValue::String("dry_run_ok".into())),
                ("target_disk".into(), JsonValue::String(disk.into())),
                (
                    "target_root".into(),
                    JsonValue::String(target_root.display().to_string()),
                ),
                ("manifest".into(), clean_manifest),
            ]);
            println!("{}", out.to_string_pretty());
        } else {
            p.ok(&format!(
                "[dry-run] Validated StrataOS installation plan for {} -> {}",
                disk,
                target_root.display()
            ));
        }
        drop(luks_guard);
        return EXIT_OK;
    }

    // Real installation pipeline
    let encryption = clean_manifest
        .get_path(&["storage", "encryption"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if encryption {
        if let Some(pw) = raw_doc.get("password").and_then(|v| v.as_str()) {
            let _ = fs::write(&luks_guard.path, pw);
            let _ = fs::set_permissions(&luks_guard.path, fs::Permissions::from_mode(0o600));
        }
    }

    p.header("Step 1/4: Partitioning & Formatting with Disko");
    let disko_st = Command::new("disko")
        .args(["--mode", "destroy,format,mount", "--flake"])
        .arg(format!("{}#strata", cfg.flake_dir.value.display()))
        .status();
    if !disko_st.map(|s| s.success()).unwrap_or(false) {
        p.error("disko partitioning/mounting failed");
        return EXIT_FAILURE;
    }

    p.header("Step 2/4: Provisioning Persistent Secrets (0600)");
    let secrets_dir = target_root.join("persist/secrets");
    if let Err(e) = fs::create_dir_all(&secrets_dir) {
        p.error(&format!("failed to create {}: {}", secrets_dir.display(), e));
        return EXIT_FAILURE;
    }
    let _ = fs::set_permissions(&secrets_dir, fs::Permissions::from_mode(0o700));
    let pw_file = secrets_dir.join(format!("{}.passwd", username));
    if let Err(e) = fs::write(&pw_file, format!("{}\n", passwd_hash)) {
        p.error(&format!("failed to write {}: {}", pw_file.display(), e));
        return EXIT_FAILURE;
    }
    let _ = fs::set_permissions(&pw_file, fs::Permissions::from_mode(0o600));

    p.header("Step 3/4: Writing Target Flake & Schema v2 Manifest");
    let target_etc = target_root.join("persist/etc/nixos");
    let _ = fs::create_dir_all(&target_etc);
    let _ = Command::new("cp")
        .args(["-a"])
        .arg(format!("{}/.", cfg.flake_dir.value.display()))
        .arg(&target_etc)
        .status();
    let mf_file = target_etc.join("manifest.json");
    if let Err(e) = fs::write(&mf_file, format!("{}\n", clean_manifest.to_string_pretty())) {
        p.error(&format!("failed to write {}: {}", mf_file.display(), e));
        return EXIT_FAILURE;
    }
    let _ = fs::set_permissions(&mf_file, fs::Permissions::from_mode(0o644));

    if let Ok(hw_out) = Command::new("nixos-generate-config")
        .args(["--no-filesystems", "--show-hardware-config", "--root"])
        .arg(&target_root)
        .output()
    {
        if hw_out.status.success() {
            let _ = fs::write(
                target_etc.join("hardware-configuration.nix"),
                &hw_out.stdout,
            );
        }
    }

    p.header("Step 4/4: Installing StrataOS Closure (Bounded Retry)");
    let flake_uri = format!("{}#strata", target_etc.display());
    let mut installed = false;
    for attempt in 1..=3 {
        p.info(&format!("Running nixos-install (attempt {}/3)...", attempt));
        let st = Command::new("nixos-install")
            .args(["--no-root-passwd", "--root"])
            .arg(&target_root)
            .args(["--flake", &flake_uri])
            .status();
        if st.map(|s| s.success()).unwrap_or(false) {
            installed = true;
            break;
        }
    }

    if !installed {
        p.error("nixos-install failed after 3 attempts");
        return EXIT_FAILURE;
    }

    p.ok("StrataOS installation completed successfully.");
    EXIT_OK
}

fn run_interactive_wizard(cfg: &CliConfig) -> Result<JsonValue, i32> {
    let p = cfg.printer();
    p.header("StrataOS Interactive Installation Wizard");

    let default_profile = if detect_battery() { "laptop" } else { "desktop" };
    let gpus = detect_live_gpus();

    let disk = prompt_line("Target whole disk (e.g. /dev/nvme0n1 or /dev/vda)", Some("/dev/vda"))
        .map_err(|_| EXIT_FAILURE)?;
    let hostname = prompt_line("System hostname", Some("strata")).map_err(|_| EXIT_FAILURE)?;
    let username = prompt_line("Primary username", Some("user")).map_err(|_| EXIT_FAILURE)?;
    let profile = prompt_line(
        "Hardware profile (desktop/laptop/gaming/workstation/server/powersave)",
        Some(default_profile),
    )
    .map_err(|_| EXIT_FAILURE)?;
    let palette = prompt_line(
        "Design palette (obsidian-cyan/nordic-aurora/carbon-violet/evergreen-mist/titanium-amber/alabaster-ink/solar-parchment)",
        Some("obsidian-cyan"),
    )
    .map_err(|_| EXIT_FAILURE)?;
    let encryption = confirm("Enable LUKS2 full-disk encryption?", true, cfg.yes.value);

    if !confirm(
        &format!("Proceed with StrataOS installation onto {}?", disk),
        false,
        cfg.yes.value,
    ) {
        return Err(EXIT_CANCELLED);
    }

    let doc = JsonValue::Object(vec![
        ("schemaVersion".into(), JsonValue::Number(2.0)),
        ("hostname".into(), JsonValue::String(hostname)),
        ("username".into(), JsonValue::String(username)),
        ("profile".into(), JsonValue::String(profile)),
        (
            "theme".into(),
            JsonValue::Object(vec![("palette".into(), JsonValue::String(palette))]),
        ),
        (
            "storage".into(),
            JsonValue::Object(vec![
                ("disk".into(), JsonValue::String(disk)),
                ("encryption".into(), JsonValue::Bool(encryption)),
            ]),
        ),
        (
            "hardware".into(),
            JsonValue::Object(vec![(
                "gpu".into(),
                JsonValue::Array(gpus.into_iter().map(JsonValue::String).collect()),
            )]),
        ),
    ]);
    Ok(doc)
}

pub fn print_install_help() {
    println!(
        "strata-install — StrataOS Interactive & Unattended System Installer

USAGE:
  strata-install [OPTIONS]

OPTIONS:
  --preseed <FILE>       Unattended installation from a JSON preseed file (or STRATA_PRESEED)
  --root <DIR>           Target mount root (default: /mnt or STRATA_INSTALL_ROOT)
  --validate-only        Validate preseed and normalized Schema v2 manifest without installing
  --dry-run              Simulate installation and stage target manifest without formatting
  --json                 Emit structured JSON output
  --yes, -y              Accept confirmation prompts non-interactively
  --help, -h             Show this help message"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pci_bdf_conversion() {
        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:00:02.0"),
            Some("PCI:0:2:0".into())
        );
        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:01:00.0"),
            Some("PCI:1:0:0".into())
        );
        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:0a:1f.3"),
            Some("PCI:10:31:3".into())
        );
    }

    #[test]
    fn test_whole_disk_validation() {
        assert!(is_whole_disk_path("/dev/vda"));
        assert!(is_whole_disk_path("/dev/sda"));
        assert!(is_whole_disk_path("/dev/nvme0n1"));
        assert!(!is_whole_disk_path("/dev/sda1"));
        assert!(!is_whole_disk_path("/dev/nvme0n1p1"));
        assert!(!is_whole_disk_path("/dev/loop0"));
    }

    #[test]
    fn test_live_disk_guard() {
        let mounts = "/dev/sda2 / btrfs rw 0 0\n/dev/sdb1 /iso iso9660 ro 0 0\n";
        assert!(is_live_or_backing_disk("/dev/sda", mounts));
        assert!(is_live_or_backing_disk("/dev/sdb", mounts));
        assert!(!is_live_or_backing_disk("/dev/nvme0n1", mounts));
    }

    #[test]
    fn test_sanitize_strips_passwords() {
        let ps = JsonValue::parse(
            r#"{
              "hostname": "strata",
              "username": "alice",
              "password": "secret",
              "passwordHash": "$y$j9T$...",
              "disk": "/dev/vda"
            }"#,
        )
        .unwrap();
        let clean = sanitize_manifest_for_target(&ps);
        assert!(clean.get("password").is_none());
        assert!(clean.get("passwordHash").is_none());
        assert_eq!(
            clean.get_path(&["storage", "disk"]).and_then(|v| v.as_str()),
            Some("/dev/vda")
        );
    }
}
