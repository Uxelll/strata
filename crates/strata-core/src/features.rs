//! Feature catalog metadata and effective per-profile defaults.

use crate::contract::features;
use crate::json::JsonValue;

#[derive(Clone, Debug)]
pub struct FeatureStatus {
    pub name: &'static str,
    pub enabled: bool,
    pub default_enabled: bool,
    pub is_override: bool,
    pub category: &'static str,
    pub description: &'static str,
    pub packages: &'static [&'static str],
    pub services: &'static [&'static str],
    pub persisted_paths: &'static [&'static str],
    pub notes: &'static str,
    pub requires_desktop: bool,
}

pub fn feature_default_for_profile(feat: &str, profile: &str) -> bool {
    match feat {
        "gaming" => profile == "gaming",
        "flatpak" | "bluetooth" | "shell" => true,
        _ => false,
    }
}

pub fn list_features(doc: &JsonValue) -> Vec<FeatureStatus> {
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    features()
        .iter()
        .map(|&feat| {
            let default_enabled = feature_default_for_profile(feat, profile);
            let explicit = doc.bool_at(&["features", feat]);
            let enabled = explicit.unwrap_or(default_enabled);
            let is_override = explicit.is_some_and(|v| v != default_enabled);
            let (category, description, packages, services, persisted_paths, notes, requires_desktop) =
                match feat {
                    "gaming" => (
                        "Desktop & Media",
                        "Steam, Proton/Wine ntsync module, 32-bit drivers, and gaming sysctls",
                        &["steam", "gamescope"][..],
                        &["gamemode (recommended)"][..],
                        &["~/.local/share/Steam"][..],
                        "Enables ntsync kernel module, vm.max_map_count=2147483642, and Remote Play firewall ports.",
                        true,
                    ),
                    "containers" => (
                        "Dev & Compute",
                        "Podman rootless/rootful container engine with Docker CLI compatibility",
                        &["podman"][..],
                        &["podman.socket"][..],
                        &["/var/lib/containers", "/var/lib/docker"][..],
                        "Adds primary & extra users to the podman group with DNS-enabled default network.",
                        false,
                    ),
                    "virtualization" => (
                        "Dev & Compute",
                        "KVM/QEMU/libvirtd hypervisor with swtpm and virt-manager",
                        &["qemu_kvm", "virt-manager"][..],
                        &["libvirtd"][..],
                        &["/var/lib/libvirt"][..],
                        "Grants libvirtd & kvm group access; enables SPICE USB redirection when desktop is active.",
                        false,
                    ),
                    "waydroid" => (
                        "Desktop & Media",
                        "Waydroid native Linux Android container for running Android apps and games on Wayland",
                        &["waydroid"][..],
                        &["waydroid-container"][..],
                        &["/var/lib/waydroid", "~/.local/share/waydroid"][..],
                        "Requires a Wayland desktop session. Trusts waydroid0 in the firewall; initialize images once with `sudo waydroid init -s GAPPS`.",
                        true,
                    ),
                    "flatpak" => (
                        "Desktop & Media",
                        "Flatpak sandboxed desktop application store and XDG desktop portals",
                        &["flatpak"][..],
                        &["xdg-desktop-portal"][..],
                        &["/var/lib/flatpak"][..],
                        "Requires desktop UI (KDE Plasma 6) for graphical portal integration.",
                        true,
                    ),
                    "printing" => (
                        "Hardware & Peripherals",
                        "CUPS printing daemon with Gutenprint drivers and persistent spools",
                        &["cups", "gutenprint"][..],
                        &["cups"][..],
                        &["/var/lib/cups", "/var/spool/cups"][..],
                        "Adds user to lp group and enables Avahi mDNS discovery by default.",
                        false,
                    ),
                    "scanning" => (
                        "Hardware & Peripherals",
                        "SANE + AirScan document scanning subsystem and Skanpage",
                        &["sane-airscan", "kdePackages.skanpage"][..],
                        &["saned", "udev-rules"][..],
                        &[][..],
                        "Adds user to scanner & lp groups and enables Avahi mDNS discovery by default.",
                        false,
                    ),
                    "bluetooth" => (
                        "Hardware & Peripherals",
                        "BlueZ Bluetooth stack with WirePlumber codecs and paired persistence",
                        &["bluez"][..],
                        &["bluetooth"][..],
                        &["/var/lib/bluetooth"][..],
                        "Enables Bluetooth audio codecs (AAC/LDAC/aptX) via PipeWire on desktop profiles.",
                        false,
                    ),
                    "shell" => (
                        "Dev & Compute",
                        "Curated Zsh & Bash environment ergonomics and aliases",
                        &["zsh"][..],
                        &[][..],
                        &["~/.zshrc", "~/.zsh_history"][..],
                        "Configures interactive aliases (ll, la, strata-app) in environment.shellAliases.",
                        false,
                    ),
                    "projectTools" => (
                        "Dev & Compute",
                        "Developer tools for project environments",
                        &["devenv", "direnv"][..],
                        &[][..],
                        &[][..],
                        "Enables direnv shell integration. Each project requires separate approval.",
                        true,
                    ),
                    "nixLd" => (
                        "Dev & Compute",
                        "programs.nix-ld dynamic linker shim for unpatched Linux ELF binaries",
                        &["nix-ld"][..],
                        &[][..],
                        &[][..],
                        "Provides glibc/zlib/zstd/openssl/libGL runtime libraries for prebuilt third-party binaries.",
                        false,
                    ),
                    _ => ("Other", "", &[][..], &[][..], &[][..], "", false),
                };
            FeatureStatus {
                name: feat,
                enabled,
                default_enabled,
                is_override,
                category,
                description,
                packages,
                services,
                persisted_paths,
                notes,
                requires_desktop,
            }
        })
        .collect()
}
